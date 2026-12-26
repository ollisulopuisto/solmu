//! Sticker files on disk: the favorites this computer keeps.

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

/// Keeps a copy of a sticker in `dir`, named after the content of the file it
/// came from, which is how a favorite is recognised in a chat. A sticker that
/// is not WebP is kept as one, since the picker and sending expect that.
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
        let picture = super::linked_media::decode(&bytes)?;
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

/// Writes the whole file or none of it, readable by this user only.
fn write(dir: &Path, target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::private_files::own_folder(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut file, bytes)?;
    file.persist(target)?;
    Ok(())
}

/// Deletes a favorite. A file outside `dir` is left alone.
pub(super) fn forget(dir: &Path, path: &Path) -> Result<(), String> {
    if path.parent() != Some(dir) {
        return Err("it is not a favorite".into());
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}
