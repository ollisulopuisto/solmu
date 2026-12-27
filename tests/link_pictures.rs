//! The picture of a link card comes from Beeper, like an attachment, and never
//! from the website.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::model::{Content, Message};
use solmu::paths::AppDirs;

const PATIENCE: Duration = Duration::from_secs(30);
/// The place of a card's picture among a message's files.
const LINK_PICTURE: Option<usize> = Some(usize::MAX);

/// A message with one link, whose card has the picture `img`.
fn message(id: &str) -> String {
    let img = match id {
        "website" => "https://example.org/card.png".to_owned(),
        _ => format!("mxc://made.up/{id}"),
    };
    serde_json::json!({
        "id": id, "chatID": "chat", "senderID": "@ada:made.up",
        "timestamp": "2026-12-01T10:00:00.000Z", "sortKey": id,
        "text": "https://example.org/story",
        "links": [{
            "url": "https://example.org/story", "title": "A story",
            "img": img, "imgSize": {"width": 1200, "height": 630}
        }]
    })
    .to_string()
}

fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(12, 6)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn serve(stream: &mut TcpStream, asked: &Mutex<Vec<String>>) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split(' ').nth(1).unwrap_or_default();
    let (kind, body) = if let Some(file) = path.strip_prefix("/v1/assets/serve?url=") {
        asked.lock().unwrap().push(file.to_owned());
        if file.ends_with("drawing") {
            ("image/svg+xml", b"<svg/>".to_vec())
        } else {
            ("image/png", png())
        }
    } else {
        let body = if path.starts_with("/v1/accounts") {
            "[]".to_owned()
        } else if let Some((_, id)) = path.split_once("/messages/") {
            message(id)
        } else if path.contains("/messages") {
            let items = ["picture", "website"].map(message).join(",");
            format!(r#"{{"items":[{items}],"hasMore":false}}"#)
        } else if path.starts_with("/v1/chats?") {
            r#"{"items":[{"id":"chat","accountID":"a","network":"Signal","title":"Made up","type":"group","participants":{"items":[]}}],"hasMore":false}"#.to_owned()
        } else {
            r#"{"items":[],"hasMore":false}"#.to_owned()
        };
        ("application/json", body.into_bytes())
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

struct Client {
    asked: Arc<Mutex<Vec<String>>>,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    events: Receiver<Event>,
    worker: std::thread::JoinHandle<()>,
    _root: tempfile::TempDir,
}

impl Client {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = BeeperConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            token: "made-up".into(),
        };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (seen, mut stream) = (seen.clone(), stream.unwrap());
                std::thread::spawn(move || serve(&mut stream, &seen));
            }
        });
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        let (event_tx, events) = channel();
        let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = std::thread::spawn(move || {
            beeper::run(config, dirs, event_tx, command_rx, Waker::default());
        });
        let client = Self {
            asked,
            commands,
            events,
            worker,
            _root: root,
        };
        client.wait("the chat list", |event| {
            matches!(event, Event::Chats(_)).then_some(())
        });
        client
    }

    fn wait<T>(&self, what: &str, mut wanted: impl FnMut(Event) -> Option<T>) -> T {
        let begun = Instant::now();
        loop {
            let left = PATIENCE.saturating_sub(begun.elapsed());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{what} did not come"));
            if let Some(found) = wanted(event) {
                return found;
            }
        }
    }

    fn picture_of(&self, message: &str) -> Option<PathBuf> {
        self.commands
            .send(Command::Download {
                manual: false,
                card: LINK_PICTURE,
                chat: "chat".into(),
                message: message.into(),
            })
            .unwrap();
        self.wait("the download", |event| match event {
            Event::Media { result, card, .. } => {
                assert_eq!(card, LINK_PICTURE);
                Some(result.ok())
            }
            _ => None,
        })
    }

    fn quit(self) {
        self.commands.send(Command::Shutdown).unwrap();
        self.worker.join().unwrap();
    }
}

/// The card's picture as the message carries it.
fn card_picture(message: &Message) -> serde_json::Value {
    assert!(matches!(message.content, Content::Text { .. }));
    serde_json::to_value(&message.content).unwrap()["preview"]["picture"].clone()
}

#[test]
fn a_card_names_the_picture_beeper_keeps_and_no_other() {
    let client = Client::new();
    client
        .commands
        .send(Command::LoadLatest("chat".into()))
        .unwrap();
    let messages = client.wait("the messages", |event| match event {
        Event::Messages { messages, .. } if !messages.is_empty() => Some(messages),
        _ => None,
    });
    let of = |id: &str| card_picture(messages.iter().find(|m| m.id == id).unwrap());
    assert!(of("website").is_null(), "a website's own picture is left");
    assert_eq!(of("picture")["width"], 1200);
    assert_eq!(of("picture")["height"], 630);
    client.quit();
}

#[test]
fn a_card_picture_comes_through_beeper() {
    let client = Client::new();
    let path = client.picture_of("picture").expect("the picture came");
    assert_eq!(path.extension().unwrap(), "png");
    assert_eq!(std::fs::read(path).unwrap(), png());
    assert_eq!(client.picture_of("website"), None);
    assert_eq!(client.picture_of("drawing"), None, "only a photo is kept");
    let asked = client.asked.lock().unwrap().clone();
    assert!(
        asked.iter().all(|file| file.starts_with("mxc%3A")),
        "{asked:?}"
    );
    client.quit();
}
