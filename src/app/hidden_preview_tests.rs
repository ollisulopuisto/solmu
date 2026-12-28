//! A message the user has hidden is not shown in the chat list either (owner
//! request, 2026-12-28). Names and texts are made up.

use super::*;
use crate::model::LastMessage;

const CHAT: &str = "room";

fn message(id: &str, timestamp: i64, text: &str) -> Message {
    Message {
        id: id.into(),
        chat: CHAT.into(),
        sender: "ann".into(),
        sender_name: None,
        from_me: false,
        timestamp,
        content: Content::text(text),
        status: Delivery::None,
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        history_order: None,
        edited: false,
        mentions: Vec::new(),
        forwarded: false,
        thumbnail: None,
        refused: false,
    }
}

/// A group whose last message is `m2`, over the older `m1`.
fn app(loaded: bool) -> (tempfile::TempDir, App, Vec<Message>) {
    let root = tempfile::tempdir().unwrap();
    let (mut app, _) = App::headless(
        crate::paths::AppDirs::under(root.path()),
        crate::settings::Settings::default(),
    );
    let messages = vec![
        message("m1", 100, "See you at six"),
        message("m2", 200, "Cheap watches"),
    ];
    let mut chat = Chat::new(CHAT.into(), "Room".into());
    chat.kind = crate::model::ChatKind::Group;
    chat.last_activity = 200;
    chat.last = Some(LastMessage::of(&messages[1]));
    app.chats = vec![chat];
    if loaded {
        app.conversations.insert(
            CHAT.into(),
            Conversation {
                messages: messages.clone(),
                ..Default::default()
            },
        );
    }
    (root, app, messages)
}

fn hide(app: &mut App, message: &str, hidden: bool) {
    app.actions.push(Action::SetMessageHidden {
        chat: CHAT.into(),
        message: message.into(),
        hidden,
    });
    app.apply_queued_for_test(&egui::Context::default());
}

/// What the row says under the chat's name.
fn row(app: &App) -> Option<String> {
    app.shown_last(app.chat(CHAT).unwrap())
        .map(|last| last.summary.clone())
}

fn asked(commands: &mut tokio::sync::mpsc::UnboundedReceiver<Command>) -> Vec<Vec<String>> {
    std::iter::from_fn(|| commands.try_recv().ok())
        .filter_map(|command| match command {
            Command::PreviewBeneath { chat, last, hidden } => {
                assert_eq!((chat.as_str(), last.as_str()), (CHAT, "m2"));
                Some(hidden)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn hiding_the_last_message_shows_the_one_before_it_in_the_list() {
    let (_root, mut app, _) = app(true);
    assert_eq!(row(&app).as_deref(), Some("Cheap watches"));
    hide(&mut app, "m2", true);
    assert_eq!(row(&app).as_deref(), Some("See you at six"));
    hide(&mut app, "m1", true);
    assert_eq!(row(&app), None, "nothing is left to show");
    hide(&mut app, "m2", false);
    assert_eq!(row(&app).as_deref(), Some("Cheap watches"));
}

#[test]
fn the_painted_row_leaves_the_hidden_message_out() {
    let (_root, mut app, _) = app(true);
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let painted = |app: &mut App| {
        let _ = crate::ui::chats::context_menu_key_tests::pane_texts(app, &ctx);
        crate::ui::chats::context_menu_key_tests::pane_texts(app, &ctx).join("|")
    };
    assert!(painted(&mut app).contains("Cheap watches"));
    hide(&mut app, "m2", true);
    let after = painted(&mut app);
    assert!(after.contains("See you at six"), "{after}");
    assert!(!after.contains("Cheap watches"), "{after}");
}

#[test]
fn a_search_does_not_find_a_chat_by_its_hidden_last_message() {
    let (_root, mut app, _) = app(true);
    app.search = "watches".into();
    assert_eq!(app.visible_chats().len(), 1);
    hide(&mut app, "m2", true);
    assert!(app.visible_chats().is_empty());
}

/// After a restart the chat is not loaded: Beeper is asked once.
#[test]
fn a_chat_that_is_not_loaded_asks_what_is_under_the_hidden_message() {
    let (_root, mut app, messages) = app(false);
    let (backend, mut commands) = Backend::recording();
    app.backend = backend;
    app.ask_beneath_hidden();
    assert!(asked(&mut commands).is_empty(), "nothing is hidden");
    hide(&mut app, "m2", true);
    app.ask_beneath_hidden();
    app.ask_beneath_hidden();
    assert_eq!(asked(&mut commands), [["m2".to_owned()]]);
    assert_eq!(row(&app), None, "never the hidden text meanwhile");
    app.apply_backend_event(
        Event::PreviewBeneath {
            chat: CHAT.into(),
            last: "m2".into(),
            shown: Some(LastMessage::of(&messages[0])),
        },
        true,
    );
    assert_eq!(row(&app).as_deref(), Some("See you at six"));
    // A newer message is the last one now, and it is not hidden.
    let newer = message("m3", 300, "Running late");
    app.chat_mut(CHAT).unwrap().last = Some(LastMessage::of(&newer));
    assert_eq!(row(&app).as_deref(), Some("Running late"));
}

/// Beeper's row names a message with two pictures once; they hide one by one.
#[test]
fn a_hidden_picture_of_the_last_message_is_not_what_the_row_shows() {
    let (_root, mut app, _) = app(true);
    let part = crate::model::attachment_part_id("m2", 1);
    hide(&mut app, &part, true);
    let last = app.chat(CHAT).unwrap();
    assert!(app.last_is_hidden(last));
}

/// "Unknown:" before every post of a channel says nothing.
#[test]
fn a_sender_without_a_name_is_left_out_of_the_row() {
    let (_root, app, messages) = app(true);
    let mut last = LastMessage::of(&messages[0]);
    last.sender = "@code:example.invalid".into();
    for (name, shown) in [
        (None, false),
        (Some(crate::model::NO_NAME), false),
        (Some("Ann"), true),
    ] {
        last.sender_name = name.map(str::to_owned);
        assert_eq!(app.has_sender_name(&last), shown, "{name:?}");
    }
}
