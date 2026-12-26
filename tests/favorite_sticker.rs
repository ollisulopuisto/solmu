//! "Add to favorites" on a sticker: Solmu keeps its own copy, and "Remove
//! from favorites" deletes it. It used to say "Added to favorites" and keep
//! nothing.

use std::time::{Duration, Instant};

use solmu::backend::beeper::BeeperConfig;
use solmu::backend::{Backend, Command, Event, Waker};
use solmu::paths::AppDirs;

#[test]
fn a_favorite_sticker_is_kept_until_it_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let kept = dirs.saved_sticker_dir();
    // Networks send stickers as other kinds of pictures too.
    let received = dir.path().join("received");
    image::RgbaImage::from_pixel(8, 6, image::Rgba([30, 80, 150, 0]))
        .save_with_format(&received, image::ImageFormat::Png)
        .unwrap();
    let config = BeeperConfig {
        // Nothing answers here, and nothing has to.
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let mut backend = Backend::spawn_beeper(dirs.clone(), Waker::default(), config.clone());
    let copies = || {
        std::fs::read_dir(&kept)
            .into_iter()
            .flatten()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ending| ending == "webp"))
            .collect::<Vec<_>>()
    };
    let settles = |count: usize| {
        let start = Instant::now();
        while copies().len() != count && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        copies()
    };

    backend.send(Command::SaveSticker {
        path: received.clone(),
    });
    let first = settles(1);
    assert_eq!(first.len(), 1, "the sticker is kept");
    let picture = image::open(&first[0]).unwrap().to_rgba8();
    assert_eq!(picture.dimensions(), (8, 6));
    assert_eq!(picture.get_pixel(0, 0)[3], 0, "and stays see-through");

    // Kept again, from the file it came in and from the copy.
    for path in [&received, &first[0]] {
        backend.send(Command::SaveSticker { path: path.clone() });
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(copies(), first, "the same sticker is kept once");
    // The received file can go from the cache, and the copy stays.
    std::fs::remove_file(&received).unwrap();
    assert_eq!(copies(), first);

    // The next start knows it, with the service out of reach.
    let mut later = Backend::spawn_beeper(dirs, Waker::default(), config);
    let start = Instant::now();
    let mut known = None;
    while known.is_none() && start.elapsed() < Duration::from_secs(10) {
        known = later.poll(None).into_iter().find_map(|event| match event {
            Event::Stickers { favorites, .. } => Some(favorites),
            _ => None,
        });
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(known.as_ref(), Some(&first), "a favorite after a restart");
    later.shutdown();

    // Only favorites can be removed this way.
    let other = dir.path().join("other.webp");
    std::fs::copy(&first[0], &other).unwrap();
    backend.send(Command::ForgetSticker {
        path: other.clone(),
    });
    backend.send(Command::ForgetSticker {
        path: first[0].clone(),
    });
    assert_eq!(settles(0), Vec::<std::path::PathBuf>::new());
    assert!(other.exists(), "a file elsewhere is left alone");
    backend.shutdown();
}

/// Two frames of `size` square, as a moving GIF.
fn moving_gif(size: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let frames = [30u8, 200].map(|shade| {
        image::Frame::new(image::RgbaImage::from_pixel(
            size,
            size,
            image::Rgba([shade, 80, 150, 255]),
        ))
    });
    image::codecs::gif::GifEncoder::new(&mut bytes)
        .encode_frames(frames)
        .unwrap();
    bytes
}

/// Two frames of `size` square, as a moving PNG.
fn moving_png(size: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    for shade in [30u8, 200] {
        let frame = [shade, 80, 150, 255].repeat((size * size) as usize);
        writer.write_image_data(&frame).unwrap();
    }
    writer.finish().unwrap();
    bytes
}

/// Solmu keeps favorites as WebP and writes only still ones, so a moving GIF
/// was kept as its first picture and "Added to favorites" was said.
#[test]
fn a_moving_picture_is_refused_and_not_kept_as_a_still_one() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let kept = dirs.saved_sticker_dir();
    let config = BeeperConfig {
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let mut backend = Backend::spawn_beeper(dirs, Waker::default(), config);
    let mut answer = |bytes: Vec<u8>| {
        let path = dir.path().join("received");
        std::fs::write(&path, bytes).unwrap();
        backend.send(Command::SaveSticker { path });
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let heard = backend
                .poll(None)
                .into_iter()
                .find_map(|event| match event {
                    Event::FavoriteStickers { result, .. } => Some(result),
                    _ => None,
                });
            if let Some(result) = heard {
                return result.map(|files| files.len());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no answer about the sticker");
    };
    for moving in [moving_gif(8), moving_png(8)] {
        assert_eq!(answer(moving), Err("it is a moving picture".to_owned()));
    }
    let files = std::fs::read_dir(&kept).into_iter().flatten().count();
    assert_eq!(files, 0, "and nothing is kept");
    // A GIF of one picture does not move.
    let mut still = Vec::new();
    image::codecs::gif::GifEncoder::new(&mut still)
        .encode_frame(image::Frame::new(image::RgbaImage::new(8, 8)))
        .unwrap();
    assert_eq!(answer(still), Ok(1));
}
