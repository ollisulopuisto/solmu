//! "Add to favorites" on a sticker: Solmu keeps its own copy, and "Remove
//! from favorites" deletes it. It used to say "Added to favorites" and keep
//! nothing.

use std::time::{Duration, Instant};

use solmu::backend::beeper::BeeperConfig;
use solmu::backend::{Backend, Command, Waker};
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
    let mut backend = Backend::spawn_beeper(dirs, Waker::default(), config);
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

    // The received file can go from the cache, and the copy stays.
    std::fs::remove_file(&received).unwrap();
    backend.send(Command::SaveSticker {
        path: first[0].clone(),
    });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(copies(), first, "the same sticker is kept once");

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
