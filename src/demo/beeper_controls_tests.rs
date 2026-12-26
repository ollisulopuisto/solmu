//! What cannot be done for a chat connected through Beeper is not offered: no
//! menu, page, shortcut or settings search leads to a control that does
//! nothing. Synthetic demo content only.

use super::tests::{accessible_nodes, app, open_more, render};
use super::*;
use crate::backend::Command;
use crate::model::Action;
use egui::accesskit::Role;

type Nodes = Vec<(String, Role, egui::Pos2)>;

/// The number the demo's `phone-menu` message holds, as a chat lists it.
const NUMBER: &str = "+15550102040";

/// The demo with every chat on a connected network, at `flags`.
fn at(flags: &str) -> (App, egui::Context) {
    let mut app = app();
    app.settings.interface_language = Some(crate::i18n::Locale::English);
    app.locale = crate::i18n::Locale::English;
    apply_flags(&mut app, Some(&format!("networks,{flags}")));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    app.backend.record_demo_commands();
    render(&mut app, &ctx);
    (app, ctx)
}

/// What the next frame shows, without the text fields.
fn shown(app: &mut App, ctx: &egui::Context) -> Nodes {
    let mut nodes = accessible_nodes(app, ctx, Vec::new());
    nodes.retain(|(_, role, _)| !matches!(role, Role::TextInput | Role::MultilineTextInput));
    nodes
}

/// Clicks the control named `label`; whether there was one.
fn click(app: &mut App, ctx: &egui::Context, nodes: &Nodes, label: &str) -> bool {
    let Some((_, _, pos)) = nodes.iter().find(|(name, _, _)| name == label) else {
        return false;
    };
    let button = |pressed| egui::Event::PointerButton {
        pos: *pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    accessible_nodes(
        app,
        ctx,
        vec![egui::Event::PointerMoved(*pos), button(true)],
    );
    accessible_nodes(app, ctx, vec![button(false)]);
    render(app, ctx);
    true
}

fn sample(ending: &str) -> &'static str {
    SAMPLES
        .iter()
        .find(|sample| sample.id.ends_with(ending))
        .expect("a sample chat")
        .id
}

#[test]
fn no_menu_page_or_shortcut_offers_what_does_nothing() {
    let group = sample("@g.us");
    let channel = sample("@newsletter");
    let walk: Vec<(&str, String, &[&str])> = vec![
        (
            "a group's header menu",
            format!("{group},chat-header-menu"),
            &["Leave group", "Clear chat"],
        ),
        (
            "a channel's header menu",
            format!("{channel},chat-header-menu"),
            &["Leave channel", "Clear chat"],
        ),
        ("a group's info", format!("{group},info"), &["Leave group"]),
        ("the message menu", "react-menu".into(), &["Star"]),
        (
            "the attach menu",
            "composer-tools".into(),
            &["Send location"],
        ),
        (
            "New message",
            "new-chat".into(),
            &["New group", "Add contact"],
        ),
        ("the rail", "chat-menu".into(), &["Starred messages"]),
        (
            "Settings, General",
            "settings-pane=general".into(),
            &["Change…", "Use default"],
        ),
        (
            "Settings, Chats",
            "settings-pane=chats".into(),
            &["Fetch older history", "Keep chats archived"],
        ),
        (
            "Settings, Privacy",
            "settings-pane=privacy".into(),
            &["Account privacy"],
        ),
        (
            "Settings, Accounts",
            "settings-pane=accounts".into(),
            &["Change profile picture", "Edit your name and About"],
        ),
    ];
    let mut dead = Vec::new();
    let mut look = |place: &str, nodes: &Nodes, controls: &[&str]| {
        for control in controls {
            if nodes.iter().any(|(label, _, _)| label == control) {
                dead.push(format!("{place}: {control}"));
            }
        }
    };
    for (place, flags, controls) in &walk {
        let (mut app, ctx) = at(flags);
        look(place, &shown(&mut app, &ctx), controls);
    }

    let (mut app, ctx) = at("react-menu");
    let more = open_more(&mut app, &ctx);
    look(
        "the message menu's More…",
        &more,
        &["Reload earlier messages"],
    );

    let (mut app, ctx) = at("");
    app.open_chat_menu = Some(group.to_owned());
    render(&mut app, &ctx);
    look(
        "the chat list's menu",
        &shown(&mut app, &ctx),
        &["Leave group", "Clear chat"],
    );

    let (mut app, ctx) = at("");
    app.show_saved = true;
    render(&mut app, &ctx);
    look("Saved messages", &shown(&mut app, &ctx), &["Starred"]);

    for search in ["last seen", "profile photo", "older history", "your name"] {
        let (mut app, ctx) = at("settings");
        app.settings_search = search.into();
        render(&mut app, &ctx);
        look(
            &format!("the settings search for “{search}”"),
            &shown(&mut app, &ctx),
            &[
                "Account privacy",
                "Fetch older history",
                "Edit your name and About",
            ],
        );
    }

    for (keys, what) in crate::ui::keys::help_rows() {
        if what.contains("Star or unstar") {
            dead.push(format!("the shortcuts: {keys}"));
        }
    }
    for id in ["go-starred", "chat-clear", "chat-leave"] {
        if crate::ui::keys::MENU_COMMANDS.contains(&id) {
            dead.push(format!("the macOS menu bar: {id}"));
        }
    }
    assert!(dead.is_empty(), "these do nothing: {dead:#?}");
}

/// Leaving marked the group as left at once, and the next chat list undid it.
#[test]
fn a_group_that_cannot_be_left_here_stays_as_it_is() {
    let group = sample("@g.us");
    let (mut app, ctx) = at(group);
    let before = app.chat(group).expect("the group").clone();
    app.actions.push(Action::LeaveGroup {
        chat: group.to_owned(),
        archive: true,
    });
    render(&mut app, &ctx);
    let after = app.chat(group).expect("the group");
    assert!(!after.left, "the group is not marked as left");
    assert_eq!(after.read_only, before.read_only);
    assert_eq!(after.participants, before.participants);
    assert!(
        !app.backend
            .take_demo_commands()
            .iter()
            .any(|command| matches!(command, Command::LeaveGroup { .. })),
        "nothing is asked for that cannot be done"
    );
}

/// Asking for earlier messages from a message's menu waited for an answer
/// that never came, and the chat then loaded no older history at all.
#[test]
fn older_history_keeps_loading_after_the_message_menu() {
    let (mut app, ctx) = at("react-menu");
    let chat = app.open_chat.clone().expect("an open chat");
    // The demo's chats have no older history; this one does.
    app.conversations
        .get_mut(&chat)
        .expect("its messages")
        .phone_exhausted = false;
    let more = open_more(&mut app, &ctx);
    click(&mut app, &ctx, &more, "Reload earlier messages");
    app.backend.take_demo_commands();
    app.fetch_older(&chat, true);
    render(&mut app, &ctx);
    assert!(
        app.backend.take_demo_commands().iter().any(
            |command| matches!(command, Command::FetchOlder { chat: asked, .. } if *asked == chat)
        ),
        "older messages are asked for"
    );
}

/// Message on a group member's page opened an empty chat that nothing could
/// be sent to. It now opens the chat we have with them, and is not there
/// without one.
#[test]
fn a_member_can_be_messaged_only_in_a_chat_we_have() {
    let group = sample("@g.us");
    let member = "@member:demo.example";
    let (mut app, ctx) = at(group);
    app.actions.push(Action::OpenInfo(member.into()));
    render(&mut app, &ctx);
    let offers = |nodes: &Nodes| nodes.iter().any(|(label, _, _)| label == "Message");
    assert!(
        !offers(&shown(&mut app, &ctx)),
        "no chat with them, nothing to open"
    );

    let mut direct = Chat::new("!direct:demo.example".into(), "Member".into());
    let there = app.chat(group).expect("the group").clone();
    direct.kind = crate::model::ChatKind::Direct;
    direct.backend_network = there.backend_network;
    direct.backend_account = there.backend_account;
    direct.backend_origin = there.backend_origin;
    direct.participants = vec!["@me:demo.example".into(), member.into()];
    app.chats.push(direct);
    let chats = app.chats.len();
    render(&mut app, &ctx);
    let nodes = shown(&mut app, &ctx);
    assert!(click(&mut app, &ctx, &nodes, "Message"), "their chat opens");
    assert_eq!(app.open_chat.as_deref(), Some("!direct:demo.example"));
    assert_eq!(app.chats.len(), chats, "no chat is made up");
}

/// The same for a phone number in a message.
#[test]
fn a_number_can_be_messaged_only_in_a_chat_we_have() {
    let popup = |app: &mut App, ctx: &egui::Context| {
        egui::Popup::open_id(ctx, phone_menu_popup_id());
        render(app, ctx);
        egui::Popup::open_id(ctx, phone_menu_popup_id());
        shown(app, ctx)
    };
    let (mut app, ctx) = at("phone-menu");
    let nodes = popup(&mut app, &ctx);
    let offers = |nodes: &Nodes, name: &str| nodes.iter().any(|(label, _, _)| label == name);
    assert!(offers(&nodes, "Copy number"), "the number's menu is open");
    assert!(
        !offers(&nodes, "Message"),
        "no chat with that number, nothing to open"
    );

    let mut direct = Chat::new("!number:demo.example".into(), "Number".into());
    direct.kind = crate::model::ChatKind::Direct;
    direct.backend_network = Some("WhatsApp".into());
    direct.backend_account = Some("wa-personal".into());
    direct.backend_origin = app.chats[0].backend_origin.clone();
    direct.handles = vec![NUMBER.into()];
    app.chats.push(direct);
    let nodes = popup(&mut app, &ctx);
    assert!(click(&mut app, &ctx, &nodes, "Message"), "their chat opens");
    assert_eq!(app.open_chat.as_deref(), Some("!number:demo.example"));
}

/// Both were offered only in the chats of the old WhatsApp backend, so nobody
/// could choose them. A linked person is one row: the choice holds for each of
/// their chats, whichever of them a message comes to.
#[test]
fn a_chats_own_sound_and_voice_speed_can_be_chosen_from_its_menu() {
    let choose = |app: &mut App, ctx: &egui::Context, chat: &str, menu: &str, item: &str| {
        app.open_chat_menu = Some(chat.to_owned());
        render(app, ctx);
        let nodes = shown(app, ctx);
        assert!(click(app, ctx, &nodes, menu), "{menu} is offered");
        let nodes = shown(app, ctx);
        assert!(click(app, ctx, &nodes, item), "{item} is offered");
    };
    let ada = sample("@s.whatsapp.net");
    for (flags, chats) in [
        ("", vec![ada]),
        ("linked", vec![ada, "393331234567@signal"]),
    ] {
        let (mut app, ctx) = at(flags);
        app.beeper_network_filter = None;
        choose(&mut app, &ctx, ada, "Notification sound", "Pidgin alert");
        choose(&mut app, &ctx, ada, "Voice message speed", "1.5x");
        for id in chats {
            let chat = app.chat(id).expect("a listed chat");
            assert_eq!(
                (chat.notification_sound.clone(), chat.voice_speed),
                (Some(crate::settings::NotificationSound::Alert), Some(1.5)),
                "{flags}: {id}"
            );
        }
        let others = app.chats.iter().filter(|c| !c.id.starts_with("39333123"));
        assert!(others.clone().count() > 0, "positive control: other chats");
        for other in others {
            assert_eq!(
                (&other.notification_sound, other.voice_speed),
                (&None, None)
            );
        }
    }
}

/// Until the chat list is in, and for as long as Solmu is offline, the window
/// shows the chats it saved last. Their menu offers what a live chat's menu
/// does: a lock chosen from the old one was forgotten when the list came.
#[test]
fn a_saved_chat_offers_what_a_live_one_does() {
    let ada = sample("@s.whatsapp.net");
    let (mut live, _) = at(ada);
    let account = live.chat(ada).unwrap().backend_account.clone();
    assert!(account.is_some(), "positive control: a connected network");
    live.maybe_save_snapshot(std::time::Instant::now(), crate::util::now(), true);
    let saved = live
        .backend
        .take_demo_commands()
        .into_iter()
        .find_map(|command| match command {
            Command::SaveSnapshot(snapshot) => Some(snapshot),
            _ => None,
        })
        .expect("the open chat is saved");

    let (mut app, ctx) = at("");
    app.chats.clear();
    app.conversations.clear();
    app.open_chat = None;
    app.beeper_network_filter = None;
    app.apply_backend_event(crate::backend::Event::Snapshot(saved), true);
    assert!(app.showing_saved_view());
    app.open_chat_menu = Some(ada.to_owned());
    render(&mut app, &ctx);
    let nodes = shown(&mut app, &ctx);
    let offers = |label: &str| nodes.iter().any(|(name, _, _)| name == label);
    assert!(offers("Mute"), "positive control: the menu is open");
    let dead: Vec<_> = ["Lock chat", "Labels", "Clear chat", "Delete chat"]
        .into_iter()
        .filter(|control| offers(control))
        .collect();
    assert!(dead.is_empty(), "these do nothing: {dead:?}");
    assert!(offers("Remind me"), "a live chat's menu has it");
    assert_eq!(app.chat(ada).unwrap().backend_account, account);
}

/// A shortcut or the command palette can filter the list, and nothing said so:
/// chats were just missing.
#[test]
fn a_filtered_list_names_its_filters_and_offers_every_chat() {
    use crate::model::{Action, ChatFilter};
    let (mut app, ctx) = at("");
    app.beeper_network_filter = None;
    let names = |app: &mut App| -> Vec<String> {
        let nodes = shown(app, &ctx);
        nodes.into_iter().map(|(name, _, _)| name).collect()
    };
    let button = "Show all chats".to_owned();
    assert!(!names(&mut app).contains(&button), "nothing is filtered");
    let every = app.visible_chats().len();

    app.apply(Action::SetChatFilter(ChatFilter::Groups), &ctx);
    app.apply(Action::SetChatFilter(ChatFilter::Unread), &ctx);
    app.beeper_unreplied = true;
    assert!(app.visible_chats().len() < every, "positive control");
    let nodes = shown(&mut app, &ctx);
    let named = |name: &str| nodes.iter().any(|(label, _, _)| label == name);
    assert!(named("Unread, Groups, Unreplied"), "{nodes:?}");
    assert!(click(&mut app, &ctx, &nodes, &button), "a way back");
    assert_eq!(app.visible_chats().len(), every);
    assert!(!names(&mut app).contains(&button));

    // A chosen network is lit in the sidebar, and stays chosen.
    app.beeper_network_filter = Some("Signal".into());
    assert!(!names(&mut app).contains(&button));
    app.apply(Action::SetChatFilter(ChatFilter::Favorites), &ctx);
    let nodes = shown(&mut app, &ctx);
    assert!(click(&mut app, &ctx, &nodes, &button));
    assert_eq!(app.beeper_network_filter.as_deref(), Some("Signal"));
}

/// Reply later and Read later were two lists with a filter each. Needs me took
/// their place, and what was on either of them is in it.
#[test]
fn the_older_lists_are_one_that_needs_me() {
    let (mut app, ctx) = at("");
    let row = |chat: &Chat| {
        serde_json::json!({
            "origin": chat.backend_origin,
            "account": chat.backend_account,
            "chat": chat.id,
        })
    };
    let (ada, group) = (sample("@s.whatsapp.net"), sample("@g.us"));
    let (reply, read) = (row(app.chat(ada).unwrap()), row(app.chat(group).unwrap()));
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.json");
    let mut old = serde_json::to_value(&app.settings).unwrap();
    old["beeper"]["reply_later"] = serde_json::json!([reply]);
    old["beeper"]["read_later"] = serde_json::json!([reply, read]);
    std::fs::write(&file, old.to_string()).unwrap();

    app.settings = crate::settings::Settings::load(&file);
    for chat in &mut app.chats {
        chat.muted_until = None;
    }
    for id in [ada, group] {
        assert!(app.needs_me_marked(app.chat(id).unwrap()), "{id}");
    }
    app.settings.save(&file).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        saved["beeper"]["reply_later"],
        serde_json::json!([reply, read]),
        "one list, each chat once"
    );
    assert_eq!(saved["beeper"].get("read_later"), None);

    app.apply(Action::SetNeedsMe(group.into(), false), &ctx);
    assert!(!app.needs_me_marked(app.chat(group).unwrap()));
    let offered = crate::ui::palette::entries(&app, "later");
    let offered: Vec<_> = offered.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(offered, ["Send Later queue"]);
}

/// No chat of a connected network can be locked, so the code for locked chats
/// protected nothing. Settings with one still open, and forget it.
#[test]
fn no_code_is_asked_for_chats_that_cannot_be_locked() {
    let (mut app, ctx) = at("settings-pane=privacy");
    let nodes = accessible_nodes(&mut app, &ctx, Vec::new());
    let named = |name: &str| nodes.iter().any(|(label, _, _)| label.contains(name));
    assert!(named("Remove tracking"), "positive control: the pane");
    assert!(!named("Locked chats"), "{nodes:?}");

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("settings.json");
    let mut old = serde_json::to_value(&app.settings).unwrap();
    old["chat_lock_code"] = "0001".into();
    old["reduce_motion"] = true.into();
    std::fs::write(&file, old.to_string()).unwrap();
    let settings = crate::settings::Settings::load(&file);
    settings.save(&file).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("chat_lock"), "the code is forgotten");
}
