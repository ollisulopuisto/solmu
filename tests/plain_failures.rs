//! What the window says when a reaction or a search in a linked person's
//! chats fails: what failed and what to do, not what the server answered.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::app::App;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::merged::{Member, Person};
use solmu::model::{Chat, ChatKind};
use solmu::paths::AppDirs;

/// Words of the server's or of the code's that say nothing to a reader.
const INTERNAL: [&str; 7] = ["API", "50", "42", "HTTP", "/v1", "source", "identif"];

/// A made-up Beeper with one message, that refuses every reaction, search,
/// edit, reply and read mark.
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
                let head = String::from_utf8_lossy(&head).into_owned();
                let target = head.split(' ').nth(1).unwrap_or_default();
                let path = target.split_once('?').map_or(target, |(path, _)| path);
                let (status, body) = match path {
                    _ if head.starts_with("PUT ") => ("422 Unprocessable", json!({})),
                    _ if head.starts_with("POST ")
                        && ["/read", "/unread", "/messages"]
                            .iter()
                            .any(|end| path.ends_with(end)) =>
                    {
                        ("500 Internal Server Error", json!({}))
                    }
                    "/v1/ws" => ("404 Not Found", json!({})),
                    "/v1/messages/search" => ("429 Too Many Requests", json!({})),
                    path if path.contains("/reactions") => ("422 Unprocessable", json!({})),
                    "/v1/accounts" => ("200 OK", json!([])),
                    "/v1/chats/team" => (
                        "200 OK",
                        json!({
                            "id": "team", "accountID": "made-up", "network": "Slack",
                            "title": "Team",
                            "participants": {"items": [{"id": "@me", "isSelf": true}]}
                        }),
                    ),
                    "/v1/chats/team/messages/m1" => (
                        "200 OK",
                        json!({
                            "id": "m1", "chatID": "team", "accountID": "made-up",
                            "senderID": "@ada", "timestamp": "2025-12-17T10:00:00Z",
                            "text": "Shipped",
                            "reactions": [{"id": "r", "participantID": "@me",
                                           "reactionKey": "👍", "emoji": true}]
                        }),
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

/// Has the adapter do `command`, and returns the first event `wanted` picks.
fn answer(command: impl FnOnce(&str) -> Command, wanted: fn(&Event) -> bool) -> Event {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let base_url = made_up_beeper();
    commands.send(command(&base_url)).unwrap();
    let config = BeeperConfig {
        base_url,
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let start = Instant::now();
    let event = loop {
        assert!(start.elapsed() < Duration::from_secs(60), "no answer");
        match events.recv_timeout(Duration::from_secs(1)) {
            Ok(event) if wanted(&event) => break event,
            _ => {}
        }
    };
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    event
}

fn window() -> (tempfile::TempDir, App, Sender<Event>) {
    let root = tempfile::tempdir().unwrap();
    let (app, events) = App::headless(AppDirs::under(root.path()), Default::default());
    (root, app, events)
}

fn tell(app: &mut App, events: &Sender<Event>, event: Event) {
    let ctx = egui::Context::default();
    app.attach(&ctx);
    events.send(event).unwrap();
    app.background_frame(&ctx);
}

fn assert_plain(told: &str) {
    for word in INTERNAL {
        assert!(!told.contains(word), "“{word}” in “{told}”");
    }
}

#[test]
fn a_reaction_that_failed_is_told_of_in_plain_words() {
    let told = |command: Command| {
        let event = answer(|_| command, |event| matches!(event, Event::Info(_)));
        let (_root, mut app, events) = window();
        tell(&mut app, &events, event);
        app.toasts
            .last()
            .expect("the window says so")
            .message
            .clone()
    };
    let (chat, message) = ("team".to_owned(), "m1".to_owned());
    let added = told(Command::React {
        chat: chat.clone(),
        message: message.clone(),
        emoji: "🎉".into(),
    });
    assert_plain(&added);
    let removed = told(Command::Unreact {
        chat: chat.clone(),
        message: message.clone(),
        emoji: "👍".into(),
    });
    assert_plain(&removed);
    let not_mine = told(Command::Unreact {
        chat,
        message,
        emoji: "🎉".into(),
    });
    assert_plain(&not_mine);
    assert!(added.contains("reaction") && removed.contains("reaction"));
    assert_ne!(added, removed);
}

#[test]
fn a_search_in_linked_chats_that_failed_is_told_of_in_plain_words() {
    // The first of a person's two chats is searched, or cannot be opened.
    for pair in [["team", "zulu"], ["gone", "team"]] {
        let member = |base: &str, chat: &str| Member {
            origin: base.into(),
            account: "made-up".into(),
            chat: chat.into(),
        };
        let event = answer(
            |base| Command::SearchLinkedMessages {
                request: 1,
                members: pair.map(|chat| member(base, chat)).to_vec(),
                query: "trip".into(),
                from: None,
                until: None,
            },
            |event| matches!(event, Event::LinkedSearch { running: false, .. }),
        );
        let Event::LinkedSearch { members, .. } = &event else {
            unreachable!()
        };
        // The window takes only the answer for the chats it asked about.
        let (_root, mut app, events) = window();
        app.chats = members
            .iter()
            .map(|member| {
                let mut chat = Chat::new(member.chat.clone(), "Synthetic".into());
                chat.kind = ChatKind::Direct;
                chat.backend_origin = Some(member.origin.clone());
                chat.backend_account = Some(member.account.clone());
                chat
            })
            .collect();
        app.settings.beeper.people = vec![Person {
            name: "Ada".into(),
            members: members.clone(),
            primary: None,
            other_names: Vec::new(),
        }];
        app.open_chat = Some(pair[0].into());
        app.linked_search_request = 1;
        app.linked_search_members = members.clone();
        tell(&mut app, &events, event);
        let told = app.beeper_chat_search_error.expect("the pane says so");
        assert_plain(&told);
    }
}

#[test]
fn an_edit_that_failed_is_told_of_in_plain_words() {
    let event = answer(
        |_| Command::EditText {
            chat: "team".into(),
            id: "m1".into(),
            text: "Shipped today".into(),
            mentions: Vec::new(),
        },
        |event| matches!(event, Event::BeeperEditUncertain { .. }),
    );
    // Beside another draft the message says what the edit was.
    let (_root, mut app, events) = window();
    app.composer = "Another draft".into();
    tell(&mut app, &events, event);
    let told = &app.toasts.last().expect("the window says so").message;
    assert!(told.contains("Shipped today"), "{told}");
    for word in ["m1", "Beeper", "refused"].iter().chain(&INTERNAL) {
        assert!(!told.contains(word), "“{word}” in “{told}”");
    }
}

/// The first toast the window shows when the adapter does `command`.
fn toast_for(command: Command) -> String {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, answers) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    commands.send(command).unwrap();
    let config = BeeperConfig {
        base_url: made_up_beeper(),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let (_root, mut app, events) = window();
    let start = Instant::now();
    while app.toasts.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(60), "no toast");
        if let Ok(event) = answers.recv_timeout(Duration::from_secs(1)) {
            tell(&mut app, &events, event);
        }
    }
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    app.toasts[0].message.clone()
}

#[test]
fn a_read_or_unread_mark_that_failed_is_told_of_in_plain_words() {
    let read = toast_for(Command::MarkRead {
        chat: "team".into(),
        receipts: true,
    });
    let unread = toast_for(Command::MarkUnread("team".into()));
    for told in [&read, &unread] {
        assert_plain(told);
        assert!(!told.contains("Beeper"), "{told}");
    }
    assert!(read.contains("as read"), "{read}");
    assert!(unread.contains("as unread"), "{unread}");
}

/// A reply written in a notification has no composer to go back to: the
/// message keeps its text and does not claim that it was put back.
#[test]
fn a_quick_reply_that_failed_is_told_of_in_plain_words() {
    let told = toast_for(Command::SendQuickReply {
        chat: "team".into(),
        text: "On my way".into(),
        quoting: "m1".to_owned().into(),
    });
    assert_plain(&told);
    assert!(told.contains("On my way"), "{told}");
    assert!(!told.contains("restored"), "{told}");
}

#[test]
fn an_action_that_beeper_chats_lack_is_told_of_in_plain_words() {
    let told = toast_for(Command::RefreshPoll {
        chat: "team".into(),
        message: "m1".into(),
    });
    assert_plain(&told);
    assert!(!told.contains("client"), "{told}");
}
