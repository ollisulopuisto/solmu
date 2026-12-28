//! A sticker that was sent is offered again under Recent, newest first, until
//! it is removed there. Everything here is made up.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, MediaKind, Waker};
use solmu::paths::AppDirs;

/// A made-up Beeper that takes every send to "team" and none to "gone".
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
                    "/v1/ws" | "/v1/chats/gone/messages" => ("404 Not Found", json!({})),
                    "/v1/accounts" => ("200 OK", json!([])),
                    "/v1/assets/upload" => ("200 OK", json!({"uploadID": "u1"})),
                    "/v1/chats/team/messages" if head.starts_with("post ") => (
                        "200 OK",
                        json!({"chatID": "team", "pendingMessageID": "p1"}),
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

struct Adapter {
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    events: Receiver<Event>,
    worker: Option<std::thread::JoinHandle<()>>,
    _dir: tempfile::TempDir,
    folder: PathBuf,
}

impl Adapter {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(&dir.path().join("app")).as_account();
        let folder = dir.path().join("made");
        std::fs::create_dir_all(&folder).unwrap();
        let (event_tx, events) = channel();
        let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
        let config = BeeperConfig {
            base_url: made_up_beeper(),
            token: "made-up".into(),
        };
        let worker = std::thread::spawn(move || {
            beeper::run(config, dirs, event_tx, command_rx, Waker::default());
        });
        let adapter = Self {
            commands,
            events,
            worker: Some(worker),
            _dir: dir,
            folder,
        };
        // The list comes once unasked at the start. Left in the channel, it
        // would answer the first question and put every answer one behind.
        adapter.next_recent();
        adapter
    }

    /// A still sticker of one colour.
    fn sticker(&self, name: &str, shade: u8) -> PathBuf {
        let path = self.folder.join(format!("{name}.webp"));
        image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, 90, 40, 255]))
            .save(&path)
            .unwrap();
        path
    }

    fn send(&self, chat: &str, path: &Path) {
        self.commands
            .send(Command::SendTypedMedia {
                chat: chat.into(),
                path: path.to_owned(),
                kind: MediaKind::Sticker,
                caption: None,
                quoting: None,
            })
            .unwrap();
    }

    fn recent(&self) -> Vec<PathBuf> {
        self.commands.send(Command::RecentStickers).unwrap();
        self.next_recent()
    }

    fn next_recent(&self) -> Vec<PathBuf> {
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(60), "no answer");
            if let Ok(Event::Stickers { recent, .. }) =
                self.events.recv_timeout(Duration::from_secs(1))
            {
                return recent;
            }
        }
    }

    /// The pictures under Recent once `done` holds for them.
    fn recent_when(&self, done: impl Fn(&[Vec<u8>]) -> bool) -> Vec<Vec<u8>> {
        let start = Instant::now();
        loop {
            let shown = self
                .recent()
                .iter()
                .map(|path| {
                    std::fs::read(path)
                        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
                })
                .collect::<Vec<_>>();
            if done(&shown) {
                return shown;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{} stickers under Recent",
                shown.len()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn a_sent_sticker_is_offered_again_newest_first() {
    let adapter = Adapter::start();
    let (wave, heart) = (adapter.sticker("wave", 10), adapter.sticker("heart", 200));
    let picture = |path: &Path| std::fs::read(path).unwrap();
    let (wave_picture, heart_picture) = (picture(&wave), picture(&heart));

    adapter.send("team", &wave);
    adapter.recent_when(|shown| shown.len() == 1);
    // What was sent may leave the disk: a received sticker is only cached.
    std::fs::remove_file(&wave).unwrap();
    adapter.send("team", &heart);
    let shown = adapter.recent_when(|shown| shown.len() == 2);
    assert_eq!(shown, [heart_picture.clone(), wave_picture.clone()]);

    // Sent again from Recent: moved to the front, not listed twice.
    let again = adapter.recent().pop().unwrap();
    adapter.send("team", &again);
    let shown = adapter.recent_when(|shown| shown.first() == Some(&wave_picture));
    assert_eq!(shown, [wave_picture, heart_picture.clone()]);

    let first = adapter.recent().remove(0);
    adapter
        .commands
        .send(Command::RemoveRecentSticker { path: first })
        .unwrap();
    let shown = adapter.recent_when(|shown| shown.len() == 1);
    assert_eq!(shown, [heart_picture]);
}

/// Recent holds what went out, and removing takes nothing but its own copy.
#[test]
fn a_sticker_that_was_not_sent_is_not_under_recent() {
    let adapter = Adapter::start();
    let (lost, kept) = (adapter.sticker("lost", 10), adapter.sticker("kept", 200));
    adapter.send("gone", &lost);
    adapter.send("team", &kept);
    let shown = adapter.recent_when(|shown| !shown.is_empty());
    assert_eq!(shown, [std::fs::read(&kept).unwrap()]);

    adapter
        .commands
        .send(Command::RemoveRecentSticker { path: kept.clone() })
        .unwrap();
    assert_eq!(adapter.recent().len(), 1);
    assert!(kept.exists(), "a file outside Recent stays");
}
