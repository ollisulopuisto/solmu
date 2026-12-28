//! Files and forwards handed over before Beeper answers, or many at once.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use serde_json::json;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::composed_forward::{Item, State as Forward};
use solmu::merged::Member;
use solmu::paths::AppDirs;
use solmu::pending_media::{Job, Payload, State};

/// A made-up Beeper with one chat, that takes a moment for each file.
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
                let length = head
                    .to_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.trim().parse().ok())
                    .unwrap_or(0);
                let _ = stream.read_exact(&mut vec![0; length]);
                let target = head.split(' ').nth(1).unwrap_or_default();
                let path = target.split_once('?').map_or(target, |(path, _)| path);
                let body = match path {
                    "/v1/assets/upload" => {
                        std::thread::sleep(Duration::from_millis(50));
                        json!({"uploadID": "u1"})
                    }
                    "/v1/chats/team/messages" if head.starts_with("POST ") => {
                        json!({"chatID": "team", "pendingMessageID": "p1"})
                    }
                    // Some networks never say whether a message arrived.
                    "/v1/chats/team/messages/p1" => json!({
                        "id": "final", "chatID": "team", "accountID": "made-up",
                        "senderID": "@me", "isSender": true, "text": "Synthetic",
                        "timestamp": "2025-12-17T10:00:00Z"
                    }),
                    "/v1/accounts" => json!([]),
                    "/v1/chats/team" => json!({
                        "id": "team", "accountID": "made-up", "network": "Slack",
                        "title": "Team",
                        "participants": {"items": [{"id": "@me", "isSelf": true}]}
                    }),
                    _ => json!({"items": [], "hasMore": false}),
                }
                .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    url
}

/// An address where nothing answers.
fn no_beeper() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

/// Hands `commands` over at once and gathers what `wanted` picks from the
/// events, until there are `count` or ten seconds have passed.
fn answers<T>(
    base_url: String,
    commands: Vec<Command>,
    count: usize,
    wanted: fn(Event) -> Option<T>,
) -> Vec<T> {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (command_tx, command_rx) = tokio::sync::mpsc::unbounded_channel();
    for command in commands {
        command_tx.send(command).unwrap();
    }
    let config = BeeperConfig {
        base_url,
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let start = Instant::now();
    let mut found = Vec::new();
    while found.len() < count && start.elapsed() < Duration::from_secs(10) {
        if let Ok(event) = events.recv_timeout(Duration::from_millis(100)) {
            found.extend(wanted(event));
        }
    }
    command_tx.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
    found
}

fn file(origin: &str, folder: &std::path::Path, number: usize) -> Command {
    let path = folder.join(format!("{number}.txt"));
    std::fs::write(&path, "synthetic").unwrap();
    Command::BeeperMedia(Job {
        temporary: false,
        local: format!("local-{number}"),
        member: Member {
            origin: origin.into(),
            account: "made-up".into(),
            chat: "team".into(),
        },
        payload: Payload::File {
            path,
            document: true,
        },
        caption: None,
        mentions: Vec::new(),
        quoting: None,
    })
}

fn outcome(event: Event) -> Option<State> {
    match event {
        Event::BeeperMediaProgress { state, .. } if state != State::Sending => Some(state),
        _ => None,
    }
}

#[test]
fn every_file_of_a_large_batch_is_sent() {
    let folder = tempfile::tempdir().unwrap();
    let url = made_up_beeper();
    let batch = (0..20).map(|n| file(&url, folder.path(), n)).collect();
    let outcomes = answers(url, batch, 20, outcome);
    let sent = outcomes
        .iter()
        .filter(|state| matches!(state, State::Accepted { .. }))
        .count();
    assert_eq!((outcomes.len(), sent), (20, 20), "{outcomes:?}");
}

#[test]
fn a_file_given_before_beeper_answers_can_be_sent_again() {
    let folder = tempfile::tempdir().unwrap();
    let url = no_beeper();
    let job = file(&url, folder.path(), 1);
    let outcomes = answers(url, vec![job], 1, outcome);
    assert!(
        matches!(&outcomes[..], [State::NotSubmitted(_)]),
        "{outcomes:?}"
    );
}

#[test]
fn a_forward_given_before_beeper_answers_does_not_wait_for_good() {
    let url = no_beeper();
    let item = Item {
        origin: url.clone(),
        planned: true,
        source_chat: "team".into(),
        source_message: "m1".into(),
        source_account: "made-up".into(),
        destination_account: "made-up".into(),
        attachment: None,
        destination: "other".into(),
        text: "Synthetic".into(),
        state: Forward::Waiting,
    };
    let forward = Command::BeeperForward {
        generation: 7,
        prepared: true,
        append_at: 0,
        items: vec![(0, item.clone()), (1, item)],
    };
    let outcomes = answers(url, vec![forward], 2, |event| match event {
        Event::BeeperForwardProgress {
            generation: 7,
            index,
            state,
        } => Some((index, state)),
        _ => None,
    });
    assert!(
        matches!(
            &outcomes[..],
            [
                (0, Forward::FailedBeforeSend(_)),
                (1, Forward::FailedBeforeSend(_))
            ]
        ),
        "{outcomes:?}"
    );
}

#[test]
fn a_forward_that_is_in_the_chat_is_not_followed_for_good() {
    let url = made_up_beeper();
    let mark = solmu::composed_forward::ForwardedMessage {
        member: Member {
            origin: url.clone(),
            account: "made-up".into(),
            chat: "team".into(),
        },
        message: "p1".into(),
        pending: true,
    };
    let resolved = answers(
        url,
        vec![Command::BeeperResumeForwards(vec![mark])],
        1,
        |event| match event {
            Event::BeeperForwardResolved {
                pending, final_id, ..
            } => Some((pending, final_id)),
            _ => None,
        },
    );
    assert_eq!(resolved, [("p1".to_owned(), "final".to_owned())]);
}

#[test]
fn a_text_that_was_not_sent_brings_its_reply_and_mentions_back() {
    let url = no_beeper();
    let text = Command::SendText {
        draft: None,
        chat: "team".into(),
        text: "Yes, @Grace".into(),
        quoting: Some("quoted-message".to_owned().into()),
        mentions: vec![solmu::model::MentionRef {
            user: "Grace".into(),
            id: "@grace:made-up".into(),
        }],
    };
    let returned = answers(url, vec![text], 1, |event| match event {
        Event::BeeperSendUncertain { .. } => Some(format!("{event:?}")),
        _ => None,
    });
    for part in ["Yes, @Grace", "quoted-message", "@grace:made-up"] {
        assert!(returned[0].contains(part), "{part}: {returned:?}");
    }
}
