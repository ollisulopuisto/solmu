//! Wrong passwords for the app lock count across restarts: closing Solmu and
//! opening it again does not give more tries without a wait.

use super::*;
use crate::app_lock::Outcome;

fn start(dirs: &crate::paths::AppDirs) -> App {
    App::headless(dirs.clone(), crate::settings_start::load(dirs)).0
}

fn close(app: App) {
    assert!(app.files.flush(Duration::from_secs(10)));
}

#[test]
fn wrong_passwords_count_across_a_restart_until_the_right_one() {
    let root = tempfile::tempdir().unwrap();
    let dirs = crate::paths::AppDirs::under(root.path());
    let mut app = start(&dirs);
    app.settings.app_lock_hash = Some(crate::app_lock::verifier("secret"));
    app.save_app_lock();
    close(app);

    let mut app = start(&dirs);
    assert!(app.app_lock.is_locked());
    assert_eq!(app.app_lock.wait_left(), None, "nothing was tried yet");
    for _ in 0..4 {
        app.app_lock_outcome(Outcome::Unlock(false));
    }
    assert!(app.app_lock.wait_left().is_some());
    close(app);

    let mut app = start(&dirs);
    assert!(
        app.app_lock.wait_left().is_some(),
        "the next try waits after a restart too"
    );
    app.app_lock_outcome(Outcome::Unlock(true));
    close(app);

    let app = start(&dirs);
    assert_eq!(app.app_lock.wait_left(), None, "the right one starts over");
}
