//! A search in a chat saved from the last run, before Solmu has a connection.
//! Nothing answered it, so it looked as if it was searching for ever.

use std::sync::mpsc::channel;

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::AppDirs;

#[test]
fn a_search_in_a_chat_before_the_first_connection_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(dir.path()).as_account();
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let config = BeeperConfig {
        base_url: "http://127.0.0.1:9".into(),
        token: "made-up".into(),
    };
    let worker = std::thread::spawn(move || {
        beeper::run(config, dirs, event_tx, command_rx, Waker::default());
    });
    let (chat, query) = ("trip".to_owned(), "hello".to_owned());
    for command in [
        Command::StopLinkedSearch,
        Command::SearchChatMessages {
            chat: chat.clone(),
            query: query.clone(),
            from: Some(1),
            until: Some(2),
        },
        Command::StopLinkedSearch,
        Command::SearchLinkedMessages {
            request: 7,
            members: Vec::new(),
            query: query.clone(),
            from: None,
            until: None,
        },
        Command::Shutdown,
    ] {
        commands.send(command).unwrap();
    }
    worker.join().unwrap();
    let events: Vec<_> = events.try_iter().collect();
    let one_chat = events.iter().filter(|event| {
        matches!(
            event,
            Event::BeeperChatSearchError { chat: c, query: q, from: Some(1), until: Some(2), .. }
                if *c == chat && *q == query
        )
    });
    assert_eq!(one_chat.count(), 1, "the search of one chat");
    let linked = events.iter().filter(|event| {
        matches!(
            event,
            Event::LinkedSearch {
                request: 7,
                running: false,
                partial: true,
                error: Some(_),
                ..
            }
        )
    });
    assert_eq!(linked.count(), 1, "the search of a person's chats");
    let told = events.iter().filter(|e| matches!(e, Event::Info(_)));
    assert_eq!(told.count(), 0, "and no message about anything else");
}
