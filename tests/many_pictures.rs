//! A list full of people asks for all their pictures at once. Those past the
//! eighth were answered "no picture" without having been asked for.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

const PEOPLE: usize = 30;

/// A made-up Beeper with a chat, and a picture, for each of the people.
fn made_up_beeper() -> String {
    let mut png = Vec::new();
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let chats: Vec<_> = (0..PEOPLE)
        .map(|n| {
            json!({
                "id": format!("chat-{n}"), "accountID": "made-up", "network": "Signal",
                "type": "single", "title": format!("Person {n}"),
                "imgURL": format!("mxc://made.up/{n}")
            })
        })
        .collect();
    let chats = json!({"items": chats, "hasMore": false}).to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (png, chats) = (png.clone(), chats.clone());
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let target = head.split(' ').nth(1).unwrap_or_default();
                let path = target.split_once('?').map_or(target, |(path, _)| path);
                let (status, body) = match path {
                    "/v1/assets/serve" => {
                        // Slow enough that the requests pile up.
                        std::thread::sleep(Duration::from_millis(20));
                        ("200 OK", png)
                    }
                    "/v1/ws" => ("404 Not Found", Vec::new()),
                    "/v1/accounts" => ("200 OK", b"[]".to_vec()),
                    "/v1/chats" => ("200 OK", chats.into_bytes()),
                    _ => ("200 OK", br#"{"items":[],"hasMore":false}"#.to_vec()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            });
        }
    });
    url
}

#[test]
fn every_picture_of_a_long_list_is_fetched() {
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
    let (start, limit) = (Instant::now(), Duration::from_secs(60));
    let (mut asked, mut answered, mut missing) = (false, BTreeSet::new(), Vec::new());
    while answered.len() < PEOPLE {
        assert!(start.elapsed() < limit, "only {answered:?} were answered");
        match events.recv_timeout(Duration::from_secs(1)) {
            Ok(Event::Chats(chats)) if chats.len() == PEOPLE && !asked => {
                asked = true;
                for chat in chats {
                    let full = true;
                    commands
                        .send(Command::FetchAvatar { id: chat.id, full })
                        .unwrap();
                }
            }
            Ok(Event::Avatar { id, path, .. }) => {
                if path.is_none() {
                    missing.push(id.clone());
                }
                answered.insert(id);
            }
            _ => {}
        }
    }
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    assert!(missing.is_empty(), "said to have no picture: {missing:?}");
}
