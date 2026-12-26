//! Opening a chat again after more messages came than one page of history
//! holds. Solmu reads the newest page only, and showed it right after the old
//! messages it still had, as if nothing was missing between them.

use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const PAGE: usize = 20;

/// A made-up Beeper without a feed. The chat "club" has as many messages as
/// `count` says, "quiet" has one.
fn made_up_beeper(count: Arc<AtomicUsize>) -> crate::backend::beeper::BeeperConfig {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let count = count.clone();
            std::thread::spawn(move || answer(stream.unwrap(), count.load(Ordering::SeqCst)));
        }
    });
    crate::backend::beeper::BeeperConfig {
        base_url,
        token: "made-up".into(),
    }
}

fn message(chat: &str, number: usize) -> serde_json::Value {
    let at = jiff::Timestamp::from_second(1_780_000_000 + 60 * number as i64).unwrap();
    serde_json::json!({
        "id": format!("m{number}"), "chatID": chat, "accountID": "made-up",
        "senderID": "@ada:local", "senderName": "Ada", "timestamp": at.to_string(),
        "sortKey": number.to_string(), "text": format!("message {number}"),
        "type": "TEXT", "isSender": false
    })
}

fn answer(mut stream: TcpStream, count: usize) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
    let asked = |key: &str| {
        let mut parts = path.split(['?', '&']);
        parts.find_map(|part| part.strip_prefix(key).map(str::to_owned))
    };
    let chat = |id: &str, last: usize| {
        let last = message(id, last);
        serde_json::json!({
            "id": id, "accountID": "made-up", "network": "Made up", "title": id,
            "type": "single", "unreadCount": 0, "lastActivity": last["timestamp"],
            "participants": {"items": [], "hasMore": false, "total": 0}, "preview": last
        })
    };
    let body = if path.starts_with("/v1/accounts") {
        serde_json::json!([])
    } else if path.contains("/messages") {
        let (id, count) = match path.contains("/club/") {
            true => ("club", count),
            false => ("quiet", 1),
        };
        // A cursor is the number of a message.
        let cursor = asked("cursor=").and_then(|cursor| cursor.parse::<usize>().ok());
        let (first, last) = match (cursor, asked("direction=").as_deref()) {
            (Some(cursor), Some("after")) => (cursor + 1, count.min(cursor + PAGE)),
            (cursor, _) => {
                let last = cursor.map_or(count, |cursor| cursor - 1);
                (last.saturating_sub(PAGE) + 1, last)
            }
        };
        let after = asked("direction=").as_deref() == Some("after");
        serde_json::json!({
            "items": (first..=last).map(|number| message(id, number)).collect::<Vec<_>>(),
            "hasMore": if after { last < count } else { first > 1 },
            "oldestCursor": first.to_string(),
            "newestCursor": last.max(first - 1).to_string()
        })
    } else if path.starts_with("/v1/chats?") || path == "/v1/chats" {
        serde_json::json!({"items": [chat("club", count), chat("quiet", 1)], "hasMore": false})
    } else {
        serde_json::json!({"items": [], "hasMore": false})
    };
    let (status, body) = match path.starts_with("/v1/ws") {
        true => ("404 Not Found", String::new()),
        false => ("200 OK", body.to_string()),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

struct Window {
    app: App,
    count: Arc<AtomicUsize>,
    _folder: tempfile::TempDir,
}

impl Window {
    /// Solmu that has shown the club's first page and then another chat.
    fn that_left_the_club() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(folder.path());
        let account = dirs.as_account();
        let (mut app, _) = App::headless(dirs, Settings::default());
        let count = Arc::new(AtomicUsize::new(PAGE));
        let beeper = made_up_beeper(count.clone());
        app.accounts[0].backend = Backend::spawn_beeper(account, Waker::default(), beeper);
        let mut window = Self {
            app,
            count,
            _folder: folder,
        };
        window.until("the chat list", |app| app.chat("club").is_some());
        window.app.open_chat("club".into());
        window.until("the first page", |app| held(app).len() == PAGE);
        window.app.open_chat("quiet".into());
        window.until("the other chat", |app| {
            let quiet = app.conversations.get("quiet");
            quiet.is_some_and(|quiet| !quiet.messages.is_empty())
        });
        window
    }

    fn until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !done(&self.app) {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waited for {what}"
            );
            self.app.handle_events();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The numbers of the club's messages that the window has, in its order.
fn held(app: &App) -> Vec<usize> {
    let club = app.conversations.get("club");
    let messages = club.map_or(&[][..], |club| &club.messages);
    messages
        .iter()
        .map(|message| message.id[1..].parse().unwrap())
        .collect()
}

/// Whether the window has `last` and nothing is missing before it.
fn whole_from(app: &App, first: usize, last: usize) -> bool {
    held(app) == (first..=last).collect::<Vec<_>>()
}

#[test]
fn a_chat_opened_again_after_many_messages_has_no_hole() {
    let mut window = Window::that_left_the_club();
    window.count.store(3 * PAGE, Ordering::SeqCst);
    window.app.open_chat("club".into());
    window.until("the newest page", |app| held(app).contains(&60));
    let shown = held(&window.app);
    let missing = shown.windows(2).find(|pair| pair[1] != pair[0] + 1);
    assert_eq!(missing, None, "messages are missing between these");

    // Scrolling up brings the rest, in order, down to the first message.
    let start = Instant::now();
    while held(&window.app)[0] > 1 && start.elapsed() < Duration::from_secs(30) {
        window.app.load_older("club", true);
        window.app.handle_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(whole_from(&window.app, 1, 60), "{:?}", held(&window.app));
}

/// A search result among the old messages: what came after them is read too.
#[test]
fn a_jump_to_an_old_message_leaves_no_hole_either() {
    let mut window = Window::that_left_the_club();
    window.count.store(3 * PAGE, Ordering::SeqCst);
    let (chat, message) = ("club".into(), "m5".into());
    let jump = Action::OpenMessage { chat, message };
    window.app.apply(jump, &egui::Context::default());
    window.until("the newest page", |app| held(app).contains(&60));
    window.until("everything from the result on", |app| {
        let held = held(app);
        held.contains(&5) && whole_from(app, held[0], 60)
    });
}

/// One page is enough when it reaches the messages that the window has.
#[test]
fn a_chat_with_few_new_messages_keeps_what_it_had() {
    let mut window = Window::that_left_the_club();
    window.count.store(PAGE + 5, Ordering::SeqCst);
    window.app.open_chat("club".into());
    window.until("the newest page", |app| held(app).contains(&25));
    assert!(whole_from(&window.app, 1, 25), "{:?}", held(&window.app));
}
