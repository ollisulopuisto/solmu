//! A list of chats names at most 20 members of each. A larger group used to
//! look as if it had only them.

use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

const LISTED: usize = 20;
const MEMBERS: usize = 25;

/// A made-up Beeper with one group, whose members are all told only when
/// everyone is asked for.
fn made_up_beeper() -> crate::backend::beeper::BeeperConfig {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            std::thread::spawn(move || answer(stream.unwrap()));
        }
    });
    crate::backend::beeper::BeeperConfig {
        base_url,
        token: "made-up".into(),
    }
}

fn club(shown: usize) -> serde_json::Value {
    let member = |n: usize| {
        serde_json::json!({
            "id": format!("@member{n}:local"), "fullName": format!("Member {n:02}")
        })
    };
    serde_json::json!({
        "id": "club", "accountID": "made-up", "network": "Made up", "title": "Club",
        "type": "group", "unreadCount": 0, "lastActivity": "2026-06-01T00:00:00Z",
        "participants": {
            "items": (1..=shown).map(member).collect::<Vec<_>>(),
            "hasMore": shown < MEMBERS, "total": MEMBERS
        }
    })
}

fn answer(mut stream: TcpStream) {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
    let body = if path.starts_with("/v1/accounts") {
        serde_json::json!([])
    } else if path == "/v1/chats/club?maxParticipantCount=-1" {
        club(MEMBERS)
    } else if path.starts_with("/v1/chats?") || path == "/v1/chats" {
        serde_json::json!({"items": [club(LISTED)], "hasMore": false})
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

/// Takes in what the backend tells until `done`, or for `limit`.
fn wait(app: &mut App, limit: Duration, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(app) && start.elapsed() < limit {
        app.handle_events();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Solmu with the group open.
fn window() -> (App, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(folder.path());
    let account = dirs.as_account();
    let (mut app, _) = App::headless(dirs, Settings::default());
    app.accounts[0].backend = Backend::spawn_beeper(account, Waker::default(), made_up_beeper());
    let listed = |app: &App| app.chat("club").is_some();
    wait(&mut app, Duration::from_secs(30), listed);
    app.open_chat("club".into());
    (app, folder)
}

fn members(app: &App) -> usize {
    let chat = app.chat("club").expect("the group is listed");
    app.participant_list(chat).len()
}

#[test]
fn opening_the_panel_asks_who_is_there_now() {
    let (mut app, _folder) = window();
    app.apply(Action::OpenInfo("club".into()), &egui::Context::default());
    wait(&mut app, Duration::from_secs(5), |app| {
        members(app) == MEMBERS
    });
    assert_eq!(members(&app), MEMBERS, "everyone is in the member list");
    // The next list of chats names only some of them again.
    app.backend.send(Command::Resumed);
    wait(&mut app, Duration::from_secs(1), |_| false);
    assert_eq!(members(&app), MEMBERS, "and stays there");
    assert_eq!(app.display_name("@member25:local"), "Member 25");
}

#[test]
fn message_info_asks_for_everyone_who_may_have_read_it() {
    let (mut app, _folder) = window();
    app.dialog = Some(Dialog::MessageInfo {
        chat: "club".into(),
        message: "m1".into(),
    });
    app.follow_receipts();
    wait(&mut app, Duration::from_secs(5), |app| {
        members(app) == MEMBERS
    });
    assert_eq!(app.display_name("@member25:local"), "Member 25");
}
