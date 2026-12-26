//! Limits for media files other people send, before and while they decode.
//!
//! A broken file fails by itself and nothing else: [`guarded`] turns a
//! decoder's panic into `None`. Anywhere else a panic still ends the app, as
//! [`abort_outside`] sees to: a worker that died silently would leave a
//! window that no longer receives messages.
//!
//! A small file can also unpack to more than the computer has. The sizes a
//! file declares are read first, and what is too large is not decoded.

use egui::ColorImage;
use std::cell::Cell;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[cfg(not(panic = "unwind"))]
compile_error!("a decoder's panic must unwind: set `panic = \"unwind\"` in Cargo.toml");

/// The most pixels one picture may have: a 48-megapixel photo fits. Four
/// bytes each once decoded.
pub const MOST_PIXELS: u64 = 64_000_000;

/// The most pixels all frames of an animation may have together, for every
/// frame is kept: 400 MB, or 400 frames of 500 by 500.
pub const MOST_ANIMATED_PIXELS: u64 = 100_000_000;

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

/// Runs a decoder, and gives `None` when it panics.
pub fn guarded<T>(decode: impl FnOnce() -> T) -> Option<T> {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            GUARDED.set(self.0);
        }
    }
    let restore = Restore(GUARDED.replace(true));
    let result = catch_unwind(AssertUnwindSafe(decode)).ok();
    drop(restore);
    result
}

/// The picture `decode` makes, or why there is none: a decoder that panics on
/// a broken file is an error like any other.
pub fn picture<T>(decode: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    guarded(decode).unwrap_or_else(|| Err("the picture is broken".into()))
}

/// Ends the process on a panic outside [`guarded`], after the hook already
/// installed has recorded it. Call it once that hook is in place.
pub fn abort_outside() {
    let record = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        record(info);
        // A thread that is ending has no flag left, and guards nothing.
        if !GUARDED.try_with(Cell::get).unwrap_or(false) {
            std::process::abort();
        }
    }));
}

/// The width and height the picture in `bytes` declares.
fn declared(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

fn pixels((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height)
}

/// Whether one picture, or one frame, is small enough to decode.
pub fn picture_fits(bytes: &[u8]) -> bool {
    declared(bytes).is_some_and(|size| pixels(size) <= MOST_PIXELS)
}

/// [`picture_fits`] for a file, of which only the start is read.
pub fn picture_file_fits(path: &std::path::Path) -> bool {
    image::ImageReader::open(path)
        .and_then(image::ImageReader::with_guessed_format)
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .is_some_and(|size| pixels(size) <= MOST_PIXELS)
}

/// Whether a GIF or WebP can be decoded whole and drawn, with no side longer
/// than `side`.
pub fn animation_fits(bytes: &[u8], side: usize) -> bool {
    let Some(size) = declared(bytes) else {
        return false;
    };
    let frames = if bytes.starts_with(b"GIF8") {
        gif_frames(bytes)
    } else {
        webp_frames(bytes)
    };
    size.0.max(size.1) as usize <= side
        && pixels(size)
            .checked_mul(frames.max(1))
            .is_some_and(|all| all <= MOST_ANIMATED_PIXELS)
}

/// How many frames a GIF holds, up to where it breaks off.
fn gif_frames(bytes: &[u8]) -> u64 {
    fn table(flags: u8) -> usize {
        if flags & 0x80 == 0 {
            0
        } else {
            3 << ((flags & 7) + 1)
        }
    }
    let mut frames = 0;
    let count = || -> Option<()> {
        let mut at = 13 + table(*bytes.get(10)?);
        loop {
            match *bytes.get(at)? {
                // An extension: its label, then its data.
                0x21 => at += 2,
                // A frame: its place, its colours and the code size.
                0x2c => {
                    frames += 1;
                    at += 11 + table(*bytes.get(at + 9)?);
                }
                _ => return None,
            }
            // Data comes in blocks, each led by its length; a zero ends it.
            loop {
                let length = usize::from(*bytes.get(at)?);
                at += 1 + length;
                if length == 0 {
                    break;
                }
            }
        }
    };
    let mut count = count;
    let _ = count();
    frames
}

/// How many frames an animated WebP holds; none for a still.
fn webp_frames(bytes: &[u8]) -> u64 {
    let mut frames = 0;
    let mut at = 12;
    while let Some(head) = bytes.get(at..at + 8) {
        if &head[..4] == b"ANMF" {
            frames += 1;
        }
        let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        // Chunks are padded to an even length.
        let Some(next) = at
            .checked_add(8)
            .and_then(|at| at.checked_add(length))
            .and_then(|at| at.checked_add(length % 2))
        else {
            break;
        };
        at = next;
    }
    frames
}

/// `image` with no side longer than `side`: the graphics driver has a longest
/// side, and the painter stops the app over a picture beyond it.
pub fn shrunk(image: ColorImage, side: usize) -> ColorImage {
    let [width, height] = image.size;
    let longest = width.max(height);
    if longest <= side || side == 0 {
        return image;
    }
    let fit = |length: usize| (length * side / longest).max(1);
    let size = [fit(width), fit(height)];
    let bytes = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    let Some(picture) = image::RgbaImage::from_raw(width as u32, height as u32, bytes) else {
        return ColorImage::filled([1, 1], egui::Color32::TRANSPARENT);
    };
    // The colours are premultiplied, so averaging them keeps edges clean.
    let small = image::imageops::thumbnail(&picture, size[0] as u32, size[1] as u32);
    ColorImage::from_rgba_premultiplied(size, small.as_raw())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A GIF of `frames` one-pixel frames on a canvas of `width` by `height`.
    pub(crate) fn gif(width: u16, height: u16, frames: usize) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend(width.to_le_bytes());
        bytes.extend(height.to_le_bytes());
        bytes.extend([0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        for _ in 0..frames {
            bytes.extend([0x21, 0xf9, 4, 0, 2, 0, 0, 0]);
            bytes.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
            bytes.extend([2, 2, 0x44, 1, 0]);
        }
        bytes.push(0x3b);
        bytes
    }

    #[test]
    fn a_decoder_that_panics_gives_nothing_and_the_thread_goes_on() {
        assert_eq!(guarded(|| 7), Some(7));
        assert_eq!(guarded(|| -> u8 { panic!("synthetic") }), None);
        assert_eq!(picture(|| Ok(7)), Ok(7));
        assert_eq!(
            picture::<u8>(|| Err("unreadable".into())),
            Err("unreadable".into())
        );
        assert!(picture(|| -> Result<u8, String> { panic!("synthetic") }).is_err());
        assert!(!GUARDED.get(), "the next panic is no decoder's");
        assert_eq!(
            guarded(|| {
                let inner = guarded(|| -> u8 { panic!("synthetic") });
                (inner, GUARDED.get())
            }),
            Some((None, true)),
            "one decoder inside another"
        );
    }

    /// Runs this test again as its own process, which panics where it is told.
    #[test]
    fn a_panic_outside_a_decoder_still_ends_the_app() {
        const WHERE: &str = "SOLMU_TEST_PANIC";
        match std::env::var(WHERE).as_deref() {
            Ok("decoder") => {
                abort_outside();
                assert_eq!(guarded(|| -> u8 { panic!("synthetic") }), None);
                return;
            }
            Ok("worker") => {
                abort_outside();
                let _ = std::thread::spawn(|| panic!("synthetic")).join();
                return;
            }
            _ => {}
        }
        let ends_well = |place: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "decode_guard::tests::a_panic_outside_a_decoder_still_ends_the_app",
                ])
                .env(WHERE, place)
                .output()
                .unwrap()
                .status
                .success()
        };
        assert!(ends_well("decoder"), "a broken file ends nothing");
        assert!(!ends_well("worker"), "a worker does not die silently");
    }

    #[test]
    fn frames_are_counted_without_decoding_them() {
        assert_eq!(gif_frames(&gif(10, 10, 3)), 3);
        let decoded = image::codecs::gif::GifDecoder::new(Cursor::new(gif(10, 10, 3))).unwrap();
        let decoded = image::AnimationDecoder::into_frames(decoded);
        assert_eq!(decoded.filter(Result::is_ok).count(), 3, "a real GIF");
        let cut = gif(10, 10, 3);
        assert_eq!(gif_frames(&cut[..cut.len() - 20]), 2, "one breaks off");
        assert_eq!(gif_frames(b"GIF89a"), 0);

        let mut encoder = webp_animation::Encoder::new((8, 8)).unwrap();
        for frame in 0..4u8 {
            encoder
                .add_frame(&[frame * 60; 8 * 8 * 4], i32::from(frame) * 100)
                .unwrap();
        }
        let webp = encoder.finalize(400).unwrap();
        assert_eq!(webp_frames(&webp), 4);
        assert!(animation_fits(&webp, 2048));
    }

    #[test]
    fn an_animation_is_judged_by_all_its_frames() {
        assert!(animation_fits(&gif(500, 500, 100), 2048), "an ordinary one");
        assert!(!animation_fits(&gif(2000, 2000, 1000), 2048), "too much");
        assert!(!animation_fits(&gif(4000, 10, 2), 2048), "too long a side");
        assert!(!animation_fits(b"GIF89a", 2048), "broken");
    }

    #[test]
    fn a_file_is_judged_by_the_size_it_declares() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picture");
        for (bytes, fits) in [
            (gif(4000, 3000, 1), true),
            (gif(60_000, 60_000, 1), false),
            (b"nothing".to_vec(), false),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(picture_file_fits(&path), fits);
            assert_eq!(picture_fits(&bytes), fits);
        }
    }

    #[test]
    fn a_long_picture_shrinks_to_the_longest_side_and_keeps_its_colour() {
        let red = egui::Color32::from_rgb(200, 0, 0);
        let small = shrunk(ColorImage::filled([4000, 200], red), 1000);
        assert_eq!(small.size, [1000, 50]);
        assert!(small.pixels.iter().all(|pixel| *pixel == red));
        assert_eq!(
            shrunk(ColorImage::filled([4000, 2], red), 1000).size,
            [1000, 1]
        );
        assert_eq!(
            shrunk(ColorImage::filled([10, 20], red), 1000).size,
            [10, 20]
        );
    }
}
