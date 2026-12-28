//! Sticker files on disk: the favorites this computer keeps, and the ones
//! sent last.

use std::path::{Path, PathBuf};

/// The file's content hash, the name stickers carry on disk so the same
/// picture is one file.
pub fn content_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    // Write lowercase hex straight into a stack buffer instead of 32 per-byte
    // `format!` allocations (same shape as `read_api::hash_token`). Output is
    // identical lowercase hex.
    let mut out = [0u8; 64];
    for (i, byte) in digest.iter().enumerate() {
        out[i * 2] = HEX[(byte >> 4) as usize];
        out[i * 2 + 1] = HEX[(byte & 0x0F) as usize];
    }
    String::from_utf8(out.to_vec()).expect("hex digits are valid UTF-8")
}

/// Most stickers listed from one folder.
const SHELF: usize = 512;

/// The stickers in a folder, newest first, as the picker lists them.
pub(super) fn files(dir: &Path) -> Vec<PathBuf> {
    let mut files = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ending| ending.eq_ignore_ascii_case("webp"))
        })
        .map(|path| {
            let kept = path.metadata().and_then(|file| file.modified()).ok();
            (std::cmp::Reverse(kept), path)
        })
        .collect::<Vec<_>>();
    files.sort();
    files.truncate(SHELF);
    files.into_iter().map(|(_, path)| path).collect()
}

/// Whether the picture has more than one frame, in a format that `save` turns
/// into WebP: only a still picture can be written as one.
fn moves(bytes: &[u8]) -> bool {
    use image::AnimationDecoder;
    let bytes = std::io::Cursor::new(bytes);
    match image::guess_format(bytes.get_ref()) {
        Ok(image::ImageFormat::Gif) => image::codecs::gif::GifDecoder::new(bytes)
            .is_ok_and(|gif| gif.into_frames().take(2).filter(Result::is_ok).count() > 1),
        Ok(image::ImageFormat::Png) => image::codecs::png::PngDecoder::new(bytes)
            .is_ok_and(|png| png.is_apng().unwrap_or(false)),
        _ => false,
    }
}

/// Keeps a copy of a sticker in `dir`, named after the content of the file it
/// came from, which is how a favorite is recognised in a chat. A sticker that
/// is not WebP is kept as one, since the picker and sending expect that. A
/// moving one that is not WebP is refused: it would be kept without moving.
pub(super) fn save(dir: &Path, source: &Path) -> Result<(), String> {
    if source.parent() == Some(dir) {
        return Ok(());
    }
    let bytes = super::linked_media::read(source)?;
    let target = dir.join(format!("{}.webp", content_hash(&bytes)));
    if target.exists() {
        return Ok(());
    }
    let kept = if matches!(image::guess_format(&bytes), Ok(image::ImageFormat::WebP)) {
        bytes
    } else {
        // Too large a picture is refused here, before its frames are read.
        let picture = super::linked_media::decode(&bytes)?;
        if moves(&bytes) {
            return Err("it is a moving picture".into());
        }
        let mut encoded = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut encoded)
            .encode(
                &picture,
                picture.width(),
                picture.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|error| error.to_string())?;
        encoded
    };
    write(dir, &target, &kept).map_err(|error| error.to_string())
}

/// Most stickers kept under Recent.
const RECENT: usize = 48;

/// Keeps a copy of a sticker that was sent, as the newest in `dir`, and drops
/// the ones sent longest ago.
pub(super) fn remember(dir: &Path, sent: &Path) -> Result<(), String> {
    save(dir, sent)?;
    let kept = if sent.parent() == Some(dir) {
        sent.to_owned()
    } else {
        let bytes = super::linked_media::read(sent)?;
        dir.join(format!("{}.webp", content_hash(&bytes)))
    };
    // `files` lists by this time, and a sticker kept before is not rewritten.
    std::fs::File::options()
        .append(true)
        .open(&kept)
        .and_then(|file| file.set_modified(std::time::SystemTime::now()))
        .map_err(|error| error.to_string())?;
    for old in files(dir).into_iter().skip(RECENT) {
        forget(dir, &old)?;
    }
    Ok(())
}

/// Writes the whole file or none of it, readable by this user only.
fn write(dir: &Path, target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::private_files::own_folder(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut file, bytes)?;
    file.persist(target)?;
    Ok(())
}

/// Deletes a sticker kept in `dir`. A file outside it is left alone.
pub(super) fn forget(dir: &Path, path: &Path) -> Result<(), String> {
    if path.parent() != Some(dir) {
        return Err("it is not kept there".into());
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}
