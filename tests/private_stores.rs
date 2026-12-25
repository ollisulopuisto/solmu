//! The scheduler and the reader keep message texts and access records. The
//! real programs, with empty stores in a temporary folder.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Runs the scheduler until it has written `queue`.
fn schedule(queue: &Path) {
    let before = std::fs::metadata(queue)
        .and_then(|meta| meta.modified())
        .ok();
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_solmu-scheduler"))
        .env("SOLMU_LISTEN", "127.0.0.1:0")
        .env("SOLMU_QUEUE_PATH", queue)
        .env("SOLMU_CONTROL_TOKEN", "fixture-control-not-real")
        .env("BEEPER_ACCESS_TOKEN", "fixture-beeper-not-real")
        .env("BEEPER_BASE_URL", "http://127.0.0.1:9")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut written = false;
    while !written && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
        let now = std::fs::metadata(queue)
            .and_then(|meta| meta.modified())
            .ok();
        written = now.is_some() && now != before;
    }
    let _ = daemon.kill();
    let _ = daemon.wait();
    assert!(written, "the scheduler wrote no queue");
}

#[test]
fn the_scheduler_keeps_its_queue_private_also_one_from_an_earlier_version() {
    let root = tempfile::tempdir().unwrap();
    let queue = root.path().join("solmu/scheduled.json");
    schedule(&queue);
    assert_eq!(mode(&queue), 0o600);
    assert_eq!(mode(queue.parent().unwrap()), 0o700);

    std::fs::set_permissions(&queue, std::fs::Permissions::from_mode(0o644)).unwrap();
    schedule(&queue);
    assert_eq!(mode(&queue), 0o600);
}

#[test]
fn the_reader_makes_a_private_folder_for_its_clients() {
    let root = tempfile::tempdir().unwrap();
    let clients = root.path().join("zapfast/reader-clients.json");
    let added = Command::new(env!("CARGO_BIN_EXE_solmu-reader"))
        .args(["token", "add", "fixture", "--scopes", "chats:read"])
        .env("SOLMU_READER_CLIENTS", &clients)
        .output()
        .unwrap();
    assert!(added.status.success());
    assert_eq!(mode(&clients), 0o600);
    assert_eq!(mode(clients.parent().unwrap()), 0o700);
}
