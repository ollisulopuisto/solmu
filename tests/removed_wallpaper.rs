//! "Remove image" under Appearance: Solmu's copy of the wallpaper goes. It
//! used to stay on disk, and the next start found it and showed it again.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use solmu::backend::beeper::BeeperConfig;
use solmu::backend::{Backend, Command, Event, Waker};
use solmu::paths::AppDirs;

/// A backend in a folder of its own, where nothing answers, and the wallpaper
/// copies with these endings.
fn backend(endings: [&str; 2]) -> (tempfile::TempDir, Backend, [PathBuf; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let copies = endings.map(|extension| dirs.wallpaper_file(extension));
    std::fs::create_dir_all(copies[0].parent().unwrap()).unwrap();
    let config = BeeperConfig {
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let backend = Backend::spawn_beeper(dirs, Waker::default(), config);
    (dir, backend, copies)
}

#[test]
fn a_removed_wallpaper_does_not_stay_on_disk() {
    let (_dir, mut backend, copies) = backend(["png", "jpg"]);
    for copy in &copies {
        std::fs::write(copy, "a made-up picture").unwrap();
    }
    backend.send(Command::RemoveWallpaperImage);

    let start = Instant::now();
    let left = || copies.iter().filter(|copy| copy.exists()).count();
    while left() > 0 && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(left(), 0, "the picture is still on disk");
    backend.shutdown();
}

/// The copy that stays is shown again at the next start.
#[test]
fn a_wallpaper_that_cannot_be_deleted_is_told() {
    let (_dir, mut backend, [stuck, other]) = backend(["png", "gif"]);
    // A folder in its place cannot be deleted as a file; the other copy can.
    std::fs::create_dir(&stuck).unwrap();
    std::fs::write(&other, "a made-up picture").unwrap();
    backend.send(Command::RemoveWallpaperImage);

    let start = Instant::now();
    let mut told = false;
    while !told && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
        told = backend.poll(None).iter().any(|event| {
            matches!(event, Event::Error(text) if text.contains("Could not delete the wallpaper"))
        });
    }
    assert!(told, "nothing said that the picture is still there");
    assert!(!other.exists(), "the other copy goes all the same");
    backend.shutdown();
}
