//! Solmu asks for new messages every few seconds. An answer with nothing new
//! must not wake the window: each wake draws it again.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

/// How the made-up Beeper answers when asked for a chat's messages.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Nothing,
    Failure,
}

/// A Beeper with one quiet chat, and how often its messages were asked for.
fn made_up_beeper(answer: Arc<Mutex<Answer>>) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let messages = head.starts_with("GET /v1/chats/quiet/messages");
            let failure = messages && *answer.lock().unwrap() == Answer::Failure;
            let status = if failure { "400 Bad Request" } else { "200 OK" };
            let body = if head.starts_with("GET /v1/accounts") {
                "[]"
            } else {
                r#"{"items":[],"hasMore":false}"#
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            if messages {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    (url, asked)
}

#[test]
fn asking_again_tells_the_window_only_what_changed() {
    let answer = Arc::new(Mutex::new(Answer::Nothing));
    let (base_url, asked) = made_up_beeper(answer.clone());
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url,
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    commands
        .send(Command::WatchBeeperChats(vec!["quiet".into()]))
        .unwrap();

    // What the window hears about the chat while it is asked for `times` more.
    let hears = |times: usize| {
        let until = asked.load(Ordering::SeqCst) + times;
        let start = Instant::now();
        while asked.load(Ordering::SeqCst) < until {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "it stopped asking"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // The last answer is on its way through the worker.
        std::thread::sleep(Duration::from_millis(500));
        events
            .try_iter()
            .filter_map(|event| match event {
                Event::BeeperLiveState { chat, error } if chat == "quiet" => Some(error.is_some()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(hears(2), [false], "one word that all is well");
    *answer.lock().unwrap() = Answer::Failure;
    assert_eq!(hears(1), [true], "one word that it is not");
    *answer.lock().unwrap() = Answer::Nothing;
    assert_eq!(hears(1), [false], "and one when it is again");

    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}
