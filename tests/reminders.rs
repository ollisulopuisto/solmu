//! A reminder that goes away if someone writes first, as Beeper is asked for it.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Waker};
use solmu::paths::AppDirs;

/// Answers every request with an empty list and passes on what is written.
fn made_up_beeper(writes: Sender<(String, String)>) -> String {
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
            let length = head
                .lines()
                .filter_map(|line| line.split_once(": "))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, length)| length.trim().parse().unwrap());
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let request = head.lines().next().unwrap_or_default();
            if !request.starts_with("GET") {
                let _ = writes.send((request.to_owned(), String::from_utf8(body).unwrap()));
            }
            let answer = if request.starts_with("GET /v1/accounts") {
                "[]"
            } else {
                r#"{"items":[],"hasMore":false}"#
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    url
}

#[test]
fn a_reminder_tells_beeper_whether_a_reply_cancels_it() {
    let (writes_tx, writes) = channel();
    let config = BeeperConfig {
        base_url: made_up_beeper(writes_tx),
        token: "made-up".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, _events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    for unless_reply in [true, false] {
        commands
            .send(Command::SetBeeperReminder {
                chat: "made-up".into(),
                at: Some("2026-10-28T14:00:00Z".into()),
                unless_reply,
            })
            .unwrap();
        let (request, body) = writes.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(request.starts_with("POST /v1/chats/made-up/reminders "));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"reminder": {
                "remindAt": "2026-10-28T14:00:00Z",
                "dismissOnIncomingMessage": unless_reply,
            }})
        );
    }
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}
