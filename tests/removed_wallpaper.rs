//! "Remove image" under Appearance: Solmu's copy of the wallpaper goes. It
//! used to stay on disk, and the next start found it and showed it again.

use std::time::{Duration, Instant};

use solmu::backend::beeper::BeeperConfig;
use solmu::backend::{Backend, Command, Waker};
use solmu::paths::AppDirs;

#[test]
fn a_removed_wallpaper_does_not_stay_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let copies = ["png", "jpg"].map(|extension| dirs.wallpaper_file(extension));
    std::fs::create_dir_all(copies[0].parent().unwrap()).unwrap();
    for copy in &copies {
        std::fs::write(copy, "a made-up picture").unwrap();
    }
    let config = BeeperConfig {
        // Nothing answers here, and nothing has to.
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let mut backend = Backend::spawn_beeper(dirs, Waker::default(), config);
    backend.send(Command::RemoveWallpaperImage);

    let start = Instant::now();
    let left = || copies.iter().filter(|copy| copy.exists()).count();
    while left() > 0 && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(left(), 0, "the picture is still on disk");
    backend.shutdown();
}
