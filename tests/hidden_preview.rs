//! The chat list asks what is under a hidden last message when the chat is not
//! loaded, such as after a restart. Everything here is made up.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

fn said(id: &str, time: &str, text: &str) -> Value {
    json!({
        "id": id, "chatID": "room", "accountID": "a", "senderID": "ann",
        "senderName": "Ann", "timestamp": format!("2026-12-01T{time}:00Z"),
        "sortKey": id, "isSender": false, "type": "TEXT", "text": text,
    })
}

/// A made-up Beeper with one chat of three messages.
fn made_up_beeper() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .and_then(|length| length.trim().parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0; length];
                let _ = stream.read_exact(&mut body);
                let target = head.split(' ').nth(1).unwrap_or_default();
                let path = target.split_once('?').map_or(target, |(path, _)| path);
                let (status, body) = match path {
                    "/v1/ws" => ("404 Not Found", json!({})),
                    "/v1/accounts" => ("200 OK", json!([])),
                    "/v1/chats/room/messages" => (
                        "200 OK",
                        json!({"items": [
                            said("m1", "10:00", "See you at six"),
                            said("m2", "10:01", "Cheap watches"),
                            said("m3", "10:02", "Cheaper watches"),
                        ], "hasMore": false}),
                    ),
                    _ => ("200 OK", json!({"items": [], "hasMore": false})),
                };
                let body = body.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    url
}

#[test]
fn the_newest_message_that_is_not_hidden_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(&dir.path().join("app")).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url: made_up_beeper(),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let shown = |hidden: &[&str]| {
        // Asked again until an answer comes: before the list is in, the
        // question is passed over.
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(60), "no answer");
            commands
                .send(Command::PreviewBeneath {
                    chat: "room".into(),
                    last: hidden.join("+"),
                    hidden: hidden.iter().map(|id| (*id).to_owned()).collect(),
                })
                .unwrap();
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_secs(2) {
                if let Ok(Event::PreviewBeneath { chat, last, shown }) =
                    events.recv_timeout(Duration::from_millis(200))
                    && last == hidden.join("+")
                {
                    assert_eq!(chat, "room");
                    return shown.map(|last| (last.id, last.summary));
                }
            }
        }
    };
    let line = |id: &str, text: &str| Some((id.to_owned(), text.to_owned()));
    assert_eq!(shown(&["m3"]), line("m2", "Cheap watches"));
    assert_eq!(shown(&["m3", "m2"]), line("m1", "See you at six"));
    assert_eq!(shown(&["m3", "m2", "m1"]), None);
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}
