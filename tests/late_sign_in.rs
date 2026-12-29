//! Solmu started before the computer that runs Beeper answers: it opens
//! offline and connects by itself when the sign-in arrives.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, LinkStatus, Waker};
use solmu::i18n::Locale;
use solmu::paths::AppDirs;

/// Answers every request with an empty list and writes down its head.
fn made_up_beeper() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let heads = Arc::new(Mutex::new(Vec::new()));
    let seen = heads.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
            let body = if head.starts_with("get /v1/accounts") {
                "[]"
            } else {
                r#"{"items":[],"hasMore":false}"#
            };
            seen.lock().unwrap().push(head);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (url, heads)
}

/// The next link state that `want` accepts, or what came instead.
fn link(events: &Receiver<Event>, want: fn(&LinkStatus) -> bool) -> Result<LinkStatus, String> {
    let start = Instant::now();
    let mut seen = Vec::new();
    // A start says "connecting" for ten seconds before it says offline.
    while start.elapsed() < Duration::from_secs(20) {
        match events.recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Link(status)) if want(&status) => return Ok(status),
            Ok(Event::Link(status)) => seen.push(status),
            _ => {}
        }
    }
    Err(format!("{seen:?}"))
}

#[test]
fn solmu_opens_offline_and_connects_when_the_sign_in_arrives() {
    let (base_url, heads) = made_up_beeper();
    let (input, mut launcher) = std::io::pipe().unwrap();
    BeeperConfig::expect_token(input);
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url,
        token: String::new(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });

    let offline = link(&events, |status| {
        matches!(status, LinkStatus::Disconnected { .. })
    })
    .expect("offline, not failed");
    let cause = offline.cause().expect("the user learns why");
    assert!(
        cause
            .copy(Locale::English)
            .contains("can’t reach the computer that runs Beeper"),
        "{}",
        cause.copy(Locale::English)
    );
    assert_eq!(
        *heads.lock().unwrap(),
        Vec::<String>::new(),
        "nothing asked"
    );

    launcher.write_all(b"made-up\n").unwrap();
    link(&events, LinkStatus::is_connected).expect("connects by itself");
    let heads = heads.lock().unwrap();
    assert!(!heads.is_empty());
    for head in heads
        .iter()
        .filter(|head| !head.contains("upgrade: websocket"))
    {
        assert!(head.contains("authorization: bearer made-up"), "{head}");
    }
    drop(heads);
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}
