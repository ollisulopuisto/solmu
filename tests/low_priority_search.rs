//! Beeper leaves the chats marked Low Priority out of a search that does not
//! ask for them. Solmu did not ask, so a message in one was reported missing.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;
use solmu::scheduler::{Reconcile, ScheduledMessage, Send};
use solmu::scheduler_api::ServerSender;

const DUE: i64 = 1_762_000_000;

/// A made-up Beeper with one message of ours, in a Low Priority chat.
fn made_up_beeper() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            std::thread::spawn(move || answer(stream.unwrap()));
        }
    });
    url
}

fn answer(mut stream: TcpStream) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let target = head.split(' ').nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let asked = query
        .split('&')
        .any(|pair| pair == "excludeLowPriority=false");
    let body = match path {
        "/v1/accounts" => json!([]),
        "/v1/messages/search" if asked => json!({"items": [ours()], "hasMore": false}),
        _ => json!({"items": [], "hasMore": false}),
    }
    .to_string();
    let status = match path {
        "/v1/ws" => "404 Not Found",
        _ => "200 OK",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn ours() -> serde_json::Value {
    let sent = jiff::Timestamp::from_second(DUE + 1).unwrap();
    json!({
        "id": "m1", "chatID": "quiet", "accountID": "made-up", "senderID": "@me:local",
        "senderName": "Me", "timestamp": sent.to_string(), "sortKey": "1",
        "text": "hello later", "type": "TEXT", "isSender": true
    })
}

/// "Not found" lets a scheduled message be sent a second time.
#[test]
fn a_scheduled_message_that_arrived_in_a_low_priority_chat_is_found() {
    let mut sender = ServerSender::new(made_up_beeper(), "made-up").unwrap();
    let item = ScheduledMessage::new(
        "s1".into(),
        "made-up".into(),
        "quiet".into(),
        "hello later".into(),
        None,
        DUE,
        DUE - 60,
    );
    assert_eq!(sender.reconcile(&item), Reconcile::Found);
}

#[test]
fn a_search_in_every_chat_finds_a_message_in_a_low_priority_chat() {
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
    let query = "hello".to_owned();
    commands.send(Command::SearchMessages { query }).unwrap();

    let (start, limit) = (Instant::now(), Duration::from_secs(30));
    let mut found = None;
    while let (None, Some(left)) = (&found, limit.checked_sub(start.elapsed())) {
        match events.recv_timeout(left) {
            Ok(Event::SearchHits { messages, .. }) => {
                found = Some(messages.into_iter().map(|m| m.id).collect::<Vec<_>>());
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    assert_eq!(found, Some(vec!["m1".to_owned()]));
}

/// The reader for other programs on this computer.
#[test]
fn the_reader_searches_low_priority_chats_too() {
    let (_, target) = solmu::read_api::route("GET", "/v1/messages/search?query=hello").unwrap();
    let (path, query) = target.split_once('?').unwrap();
    assert_eq!(path, "/v1/messages/search");
    let asked = query
        .split('&')
        .any(|pair| pair == "excludeLowPriority=false");
    assert!(asked, "{target}");
}

/// Beeper takes at most 20 matches a page and refuses to be asked for more.
#[test]
fn the_reader_asks_for_no_more_matches_than_beeper_gives() {
    let limit = |target: &str| {
        let (_, asked) = solmu::read_api::route("GET", target).unwrap();
        let (_, query) = asked.split_once('?').unwrap();
        let limit = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("limit="));
        limit.expect("a limit").parse::<u32>().unwrap()
    };
    assert_eq!(limit("/v1/messages/search?query=hello"), 20);
    assert_eq!(limit("/v1/messages/search?query=hello&limit=100"), 20);
    assert_eq!(limit("/v1/messages/search?query=hello&limit=5"), 5);
    assert_eq!(limit("/v1/chats?limit=100"), 100, "chats have more");
}
