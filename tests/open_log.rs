//! "Open" beside the log in Settings: the log opens, or the user learns why
//! it does not. It used to do nothing at all.

use std::time::{Duration, Instant};

use solmu::backend::beeper::BeeperConfig;
use solmu::backend::{Backend, Command, Event, Waker};
use solmu::paths::AppDirs;

#[test]
fn a_log_that_cannot_be_opened_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    // Neither the file nor its folder exists, so there is nothing to show.
    let log = dir.path().join("gone").join("made-up.log");
    let config = BeeperConfig {
        // Nothing answers here: the log matters most without a connection.
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let mut backend = Backend::spawn_beeper(dirs, Waker::default(), config);
    backend.send(Command::OpenLog(log));

    let start = Instant::now();
    let mut told = None;
    while told.is_none() && start.elapsed() < Duration::from_secs(30) {
        told = backend
            .poll(None)
            .into_iter()
            .find_map(|event| match event {
                Event::Error(text) if text.contains("made-up.log") => Some(text),
                _ => None,
            });
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(told.is_some(), "the user learns that the log did not open");
    backend.shutdown();
}
