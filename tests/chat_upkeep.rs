//! What keeps an open chat right after its first page: a chat that Beeper did
//! not know for a moment, a message somebody deletes, and a file too many.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Refusal, Waker};
use solmu::paths::AppDirs;

/// What the made-up Beeper does about its one chat, "club".
#[derive(Clone, Copy, Default)]
struct Club {
    unknown: bool,
    deleted: bool,
    /// Answers nothing until this is off again.
    busy: bool,
    /// The chat has older messages.
    longer: bool,
    /// Solmu waits for those older messages.
    asked: bool,
}

struct Solmu {
    club: Arc<Mutex<Club>>,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    events: Receiver<Event>,
    _folder: tempfile::TempDir,
}

impl Solmu {
    fn new(club: Club) -> Self {
        let club = Arc::new(Mutex::new(club));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = BeeperConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            token: "made-up".into(),
        };
        let state = club.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let state = state.clone();
                std::thread::spawn(move || answer(stream.unwrap(), &state));
            }
        });
        let folder = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(folder.path()).as_account();
        let (event_tx, events) = channel();
        let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            beeper::run(config, dirs, event_tx, command_rx, Waker::default());
        });
        Self {
            club,
            commands,
            events,
            _folder: folder,
        }
    }

    fn send(&self, command: Command) {
        self.commands.send(command).unwrap();
    }

    /// The first thing `find` takes from an event, within `seconds`.
    fn hears<T>(&self, seconds: u64, find: impl Fn(Event) -> Option<T>) -> Option<T> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            let left = until.checked_duration_since(Instant::now())?;
            if let Some(found) = self.events.recv_timeout(left).ok().and_then(&find) {
                return Some(found);
            }
        }
    }
}

impl Drop for Solmu {
    fn drop(&mut self) {
        if let Ok(mut club) = self.club.lock() {
            club.busy = false;
            club.longer = false;
        }
        let _ = self.commands.send(Command::Shutdown);
    }
}

fn answer(mut stream: std::net::TcpStream, state: &Mutex<Club>) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    while state.lock().unwrap().busy {
        std::thread::sleep(Duration::from_millis(20));
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
    if path.contains("/club/messages") && path.contains("cursor=") {
        state.lock().unwrap().asked = true;
        while state.lock().unwrap().longer {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let club = *state.lock().unwrap();
    let (status, body) = if path.starts_with("/v1/accounts") {
        ("200 OK", "[]".to_owned())
    } else if path.starts_with("/v1/ws") || (path.contains("/club/") && club.unknown) {
        ("404 Not Found", "{}".to_owned())
    } else if path.contains("/club/messages") && !path.contains("cursor=") {
        let message = serde_json::json!({
            "id": "m1", "chatID": "club", "accountID": "made-up", "senderID": "@ada:local",
            "senderName": "Ada", "timestamp": "2026-06-01T00:00:00Z", "sortKey": "1",
            "text": "hello", "type": "TEXT", "isSender": false, "isDeleted": club.deleted
        });
        let page = serde_json::json!({
            "items": [message], "hasMore": club.longer, "oldestCursor": "1", "newestCursor": "1"
        });
        ("200 OK", page.to_string())
    } else if path.starts_with("/v1/chats?") || path == "/v1/chats" {
        let chat = serde_json::json!({
            "id": "club", "accountID": "made-up", "network": "Made up", "title": "Club",
            "type": "group", "unreadCount": 0, "lastActivity": "2026-06-01T00:00:00Z"
        });
        let page = serde_json::json!({"items": [chat], "hasMore": false});
        ("200 OK", page.to_string())
    } else {
        ("200 OK", r#"{"items":[],"hasMore":false}"#.to_owned())
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn has_messages(event: Event) -> Option<()> {
    matches!(event, Event::Messages { messages, .. } if !messages.is_empty()).then_some(())
}

/// While Beeper starts it can answer that it has no such chat. Solmu took
/// that as final and never asked for the chat's messages again.
#[test]
fn a_chat_unknown_for_a_moment_is_followed_again() {
    let solmu = Solmu::new(Club {
        unknown: true,
        ..Club::default()
    });
    solmu.send(Command::WatchBeeperChats(vec!["club".into()]));
    solmu.send(Command::LoadLatest("club".into()));
    let unknown = solmu.hears(30, |event| {
        matches!(event, Event::BeeperHistoryState { error: Some(_), .. }).then_some(())
    });
    assert!(unknown.is_some(), "the chat is not known");
    // The reads on a timer hear so too.
    solmu.send(Command::Resumed);
    std::thread::sleep(Duration::from_secs(1));
    solmu.club.lock().unwrap().unknown = false;
    solmu.send(Command::Resumed);
    // The window then asks for the page that did not come.
    let known = solmu.hears(12, |event| {
        matches!(event, Event::BeeperHistoryState { error: None, .. }).then_some(())
    });
    assert!(known.is_some(), "the chat stays unusable");
    let followed = solmu.hears(12, has_messages);
    assert!(followed.is_some(), "new messages never come");
}

#[test]
fn a_message_deleted_by_someone_leaves_the_open_chat() {
    let solmu = Solmu::new(Club::default());
    solmu.send(Command::LoadChat {
        chat: "club".into(),
        before: None,
    });
    assert!(solmu.hears(30, has_messages).is_some(), "the first page");
    solmu.club.lock().unwrap().deleted = true;
    // As the timer does every half a minute.
    solmu.send(Command::Resumed);
    let gone = solmu.hears(10, |event| match event {
        Event::MessageDeleted { chat, id } => Some((chat, id)),
        _ => None,
    });
    assert_eq!(gone, Some(("club".into(), "m1".into())));
}

/// The read that notices a deletion does not run beside another read of the
/// same chat. It has to come soon after it, not half a minute later.
#[test]
fn a_deletion_is_noticed_after_a_slow_page_of_the_same_chat() {
    let solmu = Solmu::new(Club {
        longer: true,
        ..Club::default()
    });
    let load = |before| Command::LoadChat {
        chat: "club".into(),
        before,
    };
    solmu.send(load(None));
    assert!(solmu.hears(30, has_messages).is_some(), "the first page");
    solmu.send(load(Some((0, "m1".to_owned()))));
    let until = Instant::now() + Duration::from_secs(30);
    while !solmu.club.lock().unwrap().asked {
        assert!(Instant::now() < until, "older messages are not asked for");
        std::thread::sleep(Duration::from_millis(20));
    }
    solmu.club.lock().unwrap().deleted = true;
    solmu.send(Command::Resumed);
    std::thread::sleep(Duration::from_secs(2));
    solmu.club.lock().unwrap().longer = false;
    let gone = solmu.hears(12, |event| match event {
        Event::MessageDeleted { chat, id } => Some((chat, id)),
        _ => None,
    });
    assert_eq!(gone, Some(("club".into(), "m1".into())));
}

/// Only so many files wait to be sent. One too many is given back, and the
/// reason is not the connection.
#[test]
fn a_voice_note_too_many_is_not_blamed_on_the_connection() {
    let solmu = Solmu::new(Club::default());
    let listed = solmu.hears(30, |event| matches!(event, Event::Chats(_)).then_some(()));
    assert!(listed.is_some(), "connected");
    solmu.club.lock().unwrap().busy = true;
    for _ in 0..5 {
        solmu.send(Command::SendVoice {
            chat: "club".into(),
            samples: vec![0.1; 16_000],
            quoting: None,
        });
    }
    let reason = solmu.hears(30, |event| match event {
        Event::SendRefused { reason, .. } => Some(reason),
        _ => None,
    });
    assert_ne!(reason.expect("one does not fit"), Refusal::Offline);
}
