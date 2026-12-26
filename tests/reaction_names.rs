//! A reaction that is a picture of the network's own, as on Slack and Discord,
//! shows by its name. It used to be left out of the message.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

type Writes = Arc<Mutex<Vec<String>>>;

/// A made-up Beeper with one message that people reacted to. It keeps what it
/// is told to change.
fn made_up_beeper(writes: &Writes) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let writes = writes.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let writes = writes.clone();
            std::thread::spawn(move || answer(stream.unwrap(), &writes));
        }
    });
    url
}

fn answer(mut stream: TcpStream, writes: &Writes) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, length)| length.trim().parse().unwrap());
    let mut sent = vec![0; length];
    stream.read_exact(&mut sent).unwrap();
    let target = head.split(' ').nth(1).unwrap_or_default();
    if target.contains("/reactions") {
        let method = head.split(' ').next().unwrap();
        let body = String::from_utf8(sent).unwrap();
        writes
            .lock()
            .unwrap()
            .push(format!("{method} {target} {body}"));
    }
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let reaction = |who: &str, key: &str, emoji: bool| {
        json!({"id": format!("{who}{key}"), "participantID": who, "reactionKey": key,
               "emoji": emoji, "imgURL": "https://example.com/picture.png"})
    };
    let body = match path {
        "/v1/accounts" => json!([]),
        "/v1/chats/team" => json!({
            "id": "team", "accountID": "made-up", "network": "Slack", "title": "Team",
            "participants": {"items": [{"id": "@me", "isSelf": true}]}
        }),
        "/v1/chats/team/messages/m1" => json!({
            "id": "m1", "chatID": "team", "accountID": "made-up", "senderID": "@ada",
            "timestamp": "2025-12-17T10:00:00Z", "text": "Shipped",
            "reactions": [
                reaction("@ada", "👍", true),
                reaction("@boris", "party_parrot", false),
                reaction("@clara", ":ship_it:", false),
                reaction("@me", "wave:123456", false),
                reaction("@dan", "mxc://example.com/AbCd", false),
            ]
        }),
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

#[test]
fn a_reaction_that_is_a_picture_shows_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let writes = Writes::default();
    let config = BeeperConfig {
        base_url: made_up_beeper(&writes),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let (chat, message) = ("team".to_owned(), "m1".to_owned());
    // The message is read again after each of these.
    for command in [
        Command::React {
            chat: chat.clone(),
            message: message.clone(),
            emoji: "👍".into(),
        },
        Command::React {
            chat: chat.clone(),
            message: message.clone(),
            emoji: ":ship_it:".into(),
        },
        Command::Unreact {
            chat,
            message,
            emoji: ":wave:".into(),
        },
    ] {
        commands.send(command).unwrap();
    }
    let (start, limit) = (Instant::now(), Duration::from_secs(30));
    let mut shown = Vec::new();
    while let (true, Some(left)) = (shown.len() < 3, limit.checked_sub(start.elapsed())) {
        match events.recv_timeout(left) {
            Ok(Event::MessageUpdated(message)) => {
                let names: Vec<_> = message.reactions.into_iter().map(|r| r.emoji).collect();
                shown.push(names);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    // The last one has only an address, which is not a name.
    let names = ["👍", ":party_parrot:", ":ship_it:", ":wave:"].map(str::to_owned);
    assert_eq!(shown, vec![names.to_vec(); 3]);
    // The network gets its own key back, not the name.
    let path = "/v1/chats/team/messages/m1/reactions";
    assert_eq!(
        *writes.lock().unwrap(),
        [
            format!("POST {path} {{\"reactionKey\":\"👍\"}}"),
            format!("POST {path} {{\"reactionKey\":\":ship_it:\"}}"),
            format!("DELETE {path}/wave%3A123456 "),
        ]
    );
}
