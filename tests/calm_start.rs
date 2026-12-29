//! What a start says about the connection while Beeper is still waking up.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, LinkStatus, Waker};
use solmu::paths::AppDirs;

/// A made-up Beeper that answers the first `faults` questions with `status`,
/// and has no accounts and no chats after that.
fn waking_beeper(status: &'static str, faults: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (number, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let accounts = String::from_utf8_lossy(&head).contains("/v1/accounts");
            let (status, body) = match (number < faults, accounts) {
                (true, _) => (status, "{}"),
                (false, true) => ("200 OK", "[]"),
                (false, false) => ("200 OK", r#"{"items":[],"hasMore":false}"#),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

/// What a start says of the connection, up to the first word that is not
/// "connecting", and how long that took.
fn first_word(base_url: String) -> (LinkStatus, Duration) {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (command_tx, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url,
        token: "made-up".into(),
    };
    let start = Instant::now();
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let word = loop {
        let left = Duration::from_secs(40).saturating_sub(start.elapsed());
        match events.recv_timeout(left).expect("a start says how it went") {
            Event::Link(LinkStatus::Starting | LinkStatus::Connecting) => {}
            Event::Link(word) => break word,
            _ => {}
        }
    };
    let took = start.elapsed();
    command_tx.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    (word, took)
}

#[test]
fn one_missed_answer_at_the_start_is_not_called_offline() {
    let (word, _) = first_word(waking_beeper("503 Service Unavailable", 1));
    assert!(matches!(word, LinkStatus::Connected), "{word:?}");
}

#[test]
fn a_beeper_that_stays_away_is_told_of_after_a_while() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let nobody = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let (word, took) = first_word(nobody);
    assert!(matches!(word, LinkStatus::Disconnected { .. }), "{word:?}");
    assert!(took >= Duration::from_secs(8), "told after {took:?}");
}

/// Waiting does not help here: the reader has to sign in again.
#[test]
fn a_refused_sign_in_is_told_of_at_once() {
    let (word, took) = first_word(waking_beeper("401 Unauthorized", usize::MAX));
    assert!(matches!(word, LinkStatus::Disconnected { .. }), "{word:?}");
    assert!(took < Duration::from_secs(5), "told after {took:?}");
}
