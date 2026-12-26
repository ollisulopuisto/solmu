//! "Message info" on our own message in a group: who has read it and who only
//! has it. The question went nowhere, so the window said "Loading…" for ever.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::model::MessageReceipts;
use solmu::paths::AppDirs;

/// A message of ours: Ada read it at a known time and Boris at some time.
/// Clara only has it, and Dan has said nothing.
const OURS: &str = r#"{
    "id": "ours", "chatID": "trip", "accountID": "made-up", "senderID": "@me",
    "isSender": true, "timestamp": "2025-12-17T10:00:00Z", "text": "Hello",
    "seen": {
        "@me": true, "@ada": "2025-12-17T19:33:20Z", "@boris": true, "@dan": false
    },
    "sendStatus": {
        "status": "SUCCESS", "deliveredToUsers": ["@me", "@ada", "@clara"]
    }
}"#;

fn made_up_beeper() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let (status, body) = if head.starts_with("GET /v1/chats/trip/messages/ours ") {
                ("200 OK", OURS)
            } else if head.starts_with("GET /v1/chats/trip/messages/") {
                ("404 Not Found", "{}")
            } else if head.starts_with("GET /v1/accounts") {
                ("200 OK", "[]")
            } else {
                ("200 OK", r#"{"items":[],"hasMore":false}"#)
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

/// The next answer about readers, or `None` when none comes.
fn answer(events: &Receiver<Event>) -> Option<MessageReceipts> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Ok(Event::Receipts(receipts)) = events.recv_timeout(Duration::from_millis(100)) {
            return Some(receipts);
        }
    }
    None
}

#[test]
fn a_group_message_says_who_has_read_it() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url: made_up_beeper(),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });

    commands
        .send(Command::WatchReceipts(Some(("trip".into(), "ours".into()))))
        .unwrap();
    let receipts = answer(&events).expect("an answer about the message");
    assert_eq!(
        (receipts.chat.as_str(), receipts.message.as_str()),
        ("trip", "ours")
    );
    let readers: Vec<_> = receipts
        .read()
        .iter()
        .map(|person| (person.id.clone(), person.read_at))
        .collect();
    assert_eq!(
        readers,
        [
            ("@ada".to_owned(), Some(1_766_000_000)),
            // Zero is a time nobody told.
            ("@boris".to_owned(), Some(0)),
        ]
    );
    let waiting: Vec<_> = receipts
        .delivered()
        .iter()
        .map(|person| person.id.clone())
        .collect();
    assert_eq!(waiting, ["@clara"]);

    // Without an answer about people the window still stops loading.
    commands
        .send(Command::WatchReceipts(Some(("trip".into(), "gone".into()))))
        .unwrap();
    let receipts = answer(&events).expect("an answer for a message that is gone");
    assert_eq!(receipts.message, "gone");
    assert!(receipts.recipients.is_empty());

    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}

/// The window can be opened on a chat saved from the last run, before Solmu has
/// a connection. It said "Loading…" for ever there too.
#[test]
fn without_a_connection_nobody_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    commands
        .send(Command::WatchReceipts(Some(("trip".into(), "ours".into()))))
        .unwrap();
    commands.send(Command::WatchReceipts(None)).unwrap();
    // The info panel's list waits for an answer in the same way.
    commands
        .send(Command::ListChatShared {
            chat: "trip".into(),
            request: 7,
        })
        .unwrap();
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    let events: Vec<_> = events.try_iter().collect();
    let answers: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Receipts(receipts) => {
                Some((receipts.message.as_str(), receipts.recipients.len()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(answers, [("ours", 0)]);
    let listed = events.iter().filter(|event| {
        matches!(
            event,
            Event::ChatShared {
                request: 7,
                result: Err(_)
            }
        )
    });
    assert_eq!(listed.count(), 1, "the panel stops waiting too");
    let told = events.iter().filter(|e| matches!(e, Event::Info(_)));
    assert_eq!(told.count(), 0, "the user asked for nothing that failed");
}
