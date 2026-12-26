//! A message notifies whichever chat it is in. Solmu announced only the
//! messages of the chat that was open, so the rest came without a sound.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

/// A made-up Beeper: its chat list, and what it pushes when it has a feed.
struct MadeUp {
    url: String,
    chats: Arc<Mutex<Vec<Value>>>,
    push: Sender<String>,
}

fn made_up_beeper(feed: bool, chats: Vec<Value>) -> MadeUp {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let chats = Arc::new(Mutex::new(chats));
    let (push, pushed) = channel::<String>();
    let (listed, pushed) = (chats.clone(), Arc::new(Mutex::new(pushed)));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (listed, pushed) = (listed.clone(), pushed.clone());
            std::thread::spawn(move || answer(stream.unwrap(), feed, &listed, &pushed));
        }
    });
    MadeUp { url, chats, push }
}

fn answer(
    mut stream: TcpStream,
    feed: bool,
    chats: &Mutex<Vec<Value>>,
    pushed: &Mutex<Receiver<String>>,
) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    if head.starts_with("GET /v1/ws") && feed {
        let _ = stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n");
        for text in pushed.lock().unwrap().iter() {
            let mut frame = vec![0x81, 126];
            frame.extend((text.len() as u16).to_be_bytes());
            frame.extend(text.as_bytes());
            let _ = stream.write_all(&frame);
        }
        return;
    }
    let (status, body) = if head.starts_with("GET /v1/ws") {
        ("404 Not Found", "{}".to_owned())
    } else if head.starts_with("GET /v1/accounts") {
        ("200 OK", "[]".to_owned())
    } else if head.starts_with("GET /v1/chats?") || head.starts_with("GET /v1/chats ") {
        let items = chats.lock().unwrap().clone();
        (
            "200 OK",
            json!({"items": items, "hasMore": false}).to_string(),
        )
    } else {
        ("200 OK", r#"{"items":[],"hasMore":false}"#.to_owned())
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// A message in `chat`, `ago` seconds old.
fn message(chat: &str, id: &str, ago: i64, ours: bool) -> Value {
    let at = jiff::Timestamp::now() - jiff::SignedDuration::from_secs(ago);
    json!({
        "id": id, "chatID": chat, "accountID": "made-up", "senderID": "@ada:local",
        "senderName": "Ada", "timestamp": at.to_string(), "sortKey": id,
        "text": format!("text of {id}"), "type": "TEXT", "isSender": ours
    })
}

/// A chat whose newest message is `last`.
fn chat(id: &str, unread: u32, last: Value) -> Value {
    json!({
        "id": id, "accountID": "made-up", "network": "Made up", "title": id,
        "type": "single", "unreadCount": unread, "lastActivity": last["timestamp"],
        "participants": {"items": [], "hasMore": false, "total": 0}, "preview": last
    })
}

/// Solmu connected to `beeper`, with no chat open.
struct Connected {
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    events: Receiver<Event>,
    worker: std::thread::JoinHandle<()>,
    announced: Vec<(String, String)>,
    _dir: tempfile::TempDir,
}

impl Connected {
    fn to(beeper: &MadeUp) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path()).as_account();
        let (event_tx, events) = channel();
        let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
        let config = BeeperConfig {
            base_url: beeper.url.clone(),
            token: "made-up".into(),
        };
        let worker = std::thread::spawn(move || {
            beeper::run(config, dirs, event_tx, command_rx, Waker::default());
        });
        let mut connected = Self {
            commands,
            events,
            worker,
            announced: Vec::new(),
            _dir: dir,
        };
        connected.hear_a_list();
        connected
    }

    /// Notes what is announced until `done`, or for `limit`.
    fn hear(&mut self, limit: Duration, done: impl Fn(&Event) -> bool) -> bool {
        let start = Instant::now();
        while let Some(left) = limit.checked_sub(start.elapsed()) {
            let Ok(event) = self.events.recv_timeout(left) else {
                break;
            };
            if let Event::Incoming { chat, message } = &event {
                self.announced.push((chat.clone(), message.id.clone()));
            }
            if done(&event) {
                return true;
            }
        }
        false
    }

    fn hear_a_list(&mut self) {
        let list = |event: &Event| matches!(event, Event::Chats(_));
        assert!(self.hear(Duration::from_secs(30), list), "the chat list");
    }

    /// Everything announced once the list has been read again.
    fn after_another_list(&mut self) -> Vec<(String, String)> {
        // A list may already be on its way, from before the change.
        for _ in 0..2 {
            self.commands.send(Command::Resumed).unwrap();
            self.hear_a_list();
        }
        self.hear(Duration::from_millis(500), |_| false);
        std::mem::take(&mut self.announced)
    }

    fn end(self) {
        self.commands.send(Command::Shutdown).unwrap();
        self.worker.join().unwrap();
    }
}

fn told(chat: &str, message: &str) -> (String, String) {
    (chat.into(), message.into())
}

#[test]
fn a_pushed_message_is_announced_once_in_a_chat_that_is_not_open() {
    let beeper = made_up_beeper(true, vec![chat("ada", 0, message("ada", "m1", 600, false))]);
    let mut solmu = Connected::to(&beeper);
    let push = |entry: &Value| {
        let event = json!({
            "type": "message.upserted", "chatID": "ada", "entries": [entry]
        });
        beeper.push.send(event.to_string()).unwrap();
    };
    let new = message("ada", "m2", 0, false);
    push(&new);
    let heard = |event: &Event| matches!(event, Event::Incoming { .. });
    solmu.hear(Duration::from_secs(10), heard);
    assert_eq!(solmu.announced, [told("ada", "m2")], "it is announced");
    solmu.announced.clear();

    // An edit sends the message again, and so does the list; an old message
    // is sent when somebody reacts to it, and ours when it is delivered.
    push(&new);
    push(&message("ada", "m1", 600, false));
    push(&message("ada", "m3", 0, true));
    *beeper.chats.lock().unwrap() = vec![chat("ada", 1, new)];
    assert_eq!(solmu.after_another_list(), [], "and only once");
    solmu.end();
}

#[test]
fn without_a_feed_the_chat_list_tells_what_is_new() {
    let old = |id: &str| chat(id, 1, message(id, "m1", 5, false));
    let beeper = made_up_beeper(false, vec![old("ada"), old("grace"), old("linus")]);
    let mut solmu = Connected::to(&beeper);
    assert_eq!(
        solmu.after_another_list(),
        [],
        "nothing is new at the start"
    );

    *beeper.chats.lock().unwrap() = vec![
        chat("new", 1, message("new", "m1", 0, false)),
        chat("ada", 2, message("ada", "m2", 0, false)),
        chat("grace", 0, message("grace", "m2", 0, true)),
        old("linus"),
    ];
    let mut announced = solmu.after_another_list();
    announced.sort();
    assert_eq!(announced, [told("ada", "m2"), told("new", "m1")]);
    assert_eq!(solmu.after_another_list(), [], "each is announced once");
    solmu.end();
}
