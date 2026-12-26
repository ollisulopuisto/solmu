//! Issue #688: the user's own name for a chat ("Name in Solmu") and the
//! other names it is found by ("Also find by"). Synthetic chats only.

use super::*;
use crate::model::{ChatKind, Content, Delivery};

const GROUP: &str = "vikasietotila@discord.test.invalid";
const REAL: &str = "#vikasietotila";
const OWN: &str = "vikis";

fn group(name: &str) -> Chat {
    let mut chat = Chat::new(GROUP.into(), name.into());
    chat.kind = ChatKind::Group;
    chat.group_subject_known = true;
    chat
}

/// An app in its own folder, holding the one group and a quieter chat.
fn app() -> (App, std::sync::mpsc::Sender<Event>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let (mut app, events) = App::headless(AppDirs::under(folder.path()), Settings::default());
    app.chats = vec![
        group(REAL),
        Chat::new("other@s.whatsapp.net".into(), "Grace Hopper".into()),
    ];
    (app, events, folder)
}

fn chat(app: &App) -> Chat {
    app.chat(GROUP).cloned().expect("the group is loaded")
}

/// Whether the chat list, with `query` typed into its search, shows the group.
fn listed(app: &mut App, query: &str) -> bool {
    app.search = query.into();
    let found = app.visible_chats().iter().any(|chat| chat.id == GROUP);
    app.search.clear();
    found
}

/// The quick switcher's entry for the group under `query`, by its title.
fn switcher_title(app: &App, query: &str) -> Option<String> {
    crate::ui::switcher::entries(app, query)
        .into_iter()
        .find(|entry| entry.id == GROUP)
        .map(|entry| entry.title)
}

fn incoming(text: &str) -> Message {
    Message {
        id: "m1".into(),
        chat: GROUP.into(),
        sender: "ada@s.whatsapp.net".into(),
        sender_name: Some("Ada".into()),
        from_me: false,
        timestamp: crate::util::now(),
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

/// An own name replaces the real name in the chat list row, the header and
/// a notification's title, which all read `chat_title`; clearing the name
/// restores the real one.
#[test]
fn an_own_name_replaces_the_real_name_until_it_is_cleared() {
    let (mut app, _events, _folder) = app();
    let ctx = egui::Context::default();
    app.apply(
        Action::SetChatName {
            chat: GROUP.into(),
            name: format!("  {OWN} "),
        },
        &ctx,
    );
    assert_eq!(app.chat_title(&chat(&app)), OWN, "the row and the header");
    assert_eq!(
        app.chat_title_of(GROUP),
        OWN,
        "places that hold only the id"
    );
    assert_eq!(
        app.chat_real_title(&chat(&app)),
        REAL,
        "the real name stays"
    );
    assert_eq!(app.chat_own_name(&chat(&app)).as_deref(), Some(OWN));

    if let Some(known) = app.chat_mut(GROUP) {
        known.unread = 1;
    }
    app.maybe_notify(GROUP, &incoming("Kuka ottaa illan vuoron?"));
    let shown = app
        .notifications
        .shown
        .last()
        .expect("the message notifies")
        .clone();
    assert_eq!(shown.title, OWN, "the notification's title");

    app.apply(
        Action::SetChatName {
            chat: GROUP.into(),
            name: "   ".into(),
        },
        &ctx,
    );
    assert_eq!(app.chat_title(&chat(&app)), REAL, "cleared: the real name");
    assert_eq!(app.chat_own_name(&chat(&app)), None);
}

/// A new group subject from the server changes the real name, which the
/// info panel shows under the title, and leaves the own name alone.
#[test]
fn a_server_rename_changes_the_real_name_and_keeps_the_own_name() {
    let (mut app, events, _folder) = app();
    app.set_chat_name(GROUP, OWN);
    events
        .send(Event::Chats(vec![group("#turvasatama")]))
        .unwrap();
    app.handle_events();
    let renamed = chat(&app);
    assert_eq!(renamed.name, "#turvasatama", "the subject arrived");
    assert_eq!(app.chat_real_title(&renamed), "#turvasatama");
    assert_eq!(app.chat_title(&renamed), OWN, "the own name is kept");
    assert_eq!(
        app.settings
            .beeper
            .chat_names
            .get(GROUP)
            .map(String::as_str),
        Some(OWN)
    );
}

/// The chat list search, the quick switcher and the pickers find the chat
/// by an other name, its own name and its real name, folding case like
/// every search. Finnish ä and ö are letters of their own: "HAIRIOTILA" is
/// another word and finds nothing. The row keeps its displayed name.
#[test]
fn search_finds_the_chat_by_every_name_folding_case_and_diacritics() {
    let (mut app, _events, _folder) = app();
    app.set_chat_name(GROUP, OWN);
    app.add_chat_other_name(GROUP, "Häiriötilanne");
    app.add_chat_other_name(GROUP, "turvatila");
    assert_eq!(
        app.chat_other_names(&chat(&app)),
        ["Häiriötilanne", "turvatila"]
    );
    for query in [
        "HÄIRIÖTILA",
        "ha\u{308}irio\u{308}",
        "häiriö",
        "Turvatila",
        "VIKIS",
        "vikasieto",
        "#VIKASIETOTILA",
    ] {
        assert!(listed(&mut app, query), "the chat list finds {query:?}");
        assert!(
            app.chat_name_matches(&chat(&app), query),
            "the pickers find {query:?}"
        );
        assert_eq!(
            switcher_title(&app, query).as_deref(),
            Some(OWN),
            "the switcher finds {query:?} and titles the row with the own name"
        );
    }
    for query in ["satama", "HAIRIOTILA", "hairio"] {
        assert!(!listed(&mut app, query), "{query:?} finds nothing");
        assert!(!app.chat_name_matches(&chat(&app), query), "{query:?}");
        assert!(switcher_title(&app, query).is_none(), "{query:?}");
    }
}

/// Removing an other name stops it matching; the others still match.
#[test]
fn a_removed_other_name_stops_matching() {
    let (mut app, _events, _folder) = app();
    app.add_chat_other_name(GROUP, "turvatila");
    app.add_chat_other_name(GROUP, "Häiriötilanne");
    assert!(listed(&mut app, "turvatila"), "added names match");
    let ctx = egui::Context::default();
    app.apply(
        Action::RemoveChatOtherName {
            chat: GROUP.into(),
            name: "turvatila".into(),
        },
        &ctx,
    );
    assert_eq!(app.chat_other_names(&chat(&app)), ["Häiriötilanne"]);
    assert!(!listed(&mut app, "turvatila"), "the removed name is gone");
    assert!(!app.chat_name_matches(&chat(&app), "turvatila"));
    assert!(switcher_title(&app, "turvatila").is_none());
    assert!(listed(&mut app, "häiriötilanne"), "the other name stays");
}

/// An other name is kept once, however it is cased or accented, and blank
/// names are not kept at all.
#[test]
fn other_names_are_kept_once_and_never_blank() {
    let (mut app, _events, _folder) = app();
    app.add_chat_other_name(GROUP, " turvatila ");
    app.add_chat_other_name(GROUP, "TURVATILA");
    app.add_chat_other_name(GROUP, "   ");
    assert_eq!(app.chat_other_names(&chat(&app)), ["turvatila"]);
}

/// Both names are saved with the rest of the per-chat settings, next to
/// sections, and come back when Solmu starts again.
#[test]
fn names_survive_a_restart() {
    let (mut app, _events, folder) = app();
    app.set_chat_name(GROUP, OWN);
    app.add_chat_other_name(GROUP, "turvatila");
    let file = folder.path().join("settings-names.json");
    app.settings.save(&file).unwrap();

    let again = tempfile::tempdir().unwrap();
    let (mut restarted, _) = App::headless(AppDirs::under(again.path()), Settings::load(&file));
    restarted.chats = vec![group(REAL)];
    assert_eq!(restarted.chat_title(&chat(&restarted)), OWN);
    assert!(listed(&mut restarted, "turvatila"));
}

/// Names are this computer's only: setting, adding and removing them sends
/// nothing to the backend, and nothing about the group changes there.
#[test]
fn naming_a_chat_sends_nothing_to_the_backend() {
    let (mut app, _events, _folder) = app();
    let (backend, mut commands) = Backend::recording();
    app.backend = backend;
    let ctx = egui::Context::default();
    for action in [
        Action::SetChatName {
            chat: GROUP.into(),
            name: OWN.into(),
        },
        Action::AddChatOtherName {
            chat: GROUP.into(),
            name: "turvatila".into(),
        },
        Action::AddChatOtherName {
            chat: GROUP.into(),
            name: "Häiriötilanne".into(),
        },
        Action::RemoveChatOtherName {
            chat: GROUP.into(),
            name: "Häiriötilanne".into(),
        },
    ] {
        app.apply(action, &ctx);
    }
    app.apply_actions(&ctx);
    assert_eq!(app.chat_title(&chat(&app)), OWN, "the names took effect");
    assert_eq!(app.chat_other_names(&chat(&app)), ["turvatila"]);
    assert_eq!(chat(&app).name, REAL, "the group keeps its subject");
    let sent: Vec<_> = std::iter::from_fn(|| commands.try_recv().ok()).collect();
    assert!(sent.is_empty(), "no backend call: {sent:?}");
}

/// A name given to a linked view belongs to the view: it is the linked
/// person's name, and its other names are the person's, not its member
/// chats'.
#[test]
fn a_linked_views_names_belong_to_the_view_not_its_members() {
    let (mut app, _events, _folder) = app();
    let mut whatsapp = Chat::new("ada@wa".into(), "Ada Lovelace".into());
    whatsapp.backend_account = Some("wa".into());
    whatsapp.backend_origin = Some("http://fixture.invalid".into());
    let mut signal = Chat::new("ada@signal".into(), "Ada L".into());
    signal.backend_account = Some("signal".into());
    signal.backend_origin = Some("http://fixture.invalid".into());
    app.settings.beeper.people.push(crate::merged::Person {
        name: "Ada".into(),
        members: vec![
            crate::merged::Member::of(&whatsapp).unwrap(),
            crate::merged::Member::of(&signal).unwrap(),
        ],
        primary: None,
        other_names: Vec::new(),
    });
    app.chats = vec![whatsapp.clone(), signal.clone()];

    app.set_chat_name("ada@wa", "Ada (studio)");
    app.add_chat_other_name("ada@wa", "Countess");
    let person = &app.settings.beeper.people[0];
    assert_eq!(person.name, "Ada (studio)", "the view's name");
    assert_eq!(person.other_names, ["Countess"], "the view's other names");
    assert!(
        app.settings.beeper.chat_names.is_empty(),
        "no member's name"
    );
    assert!(
        app.settings.beeper.chat_other_names.is_empty(),
        "no member's other names"
    );
    assert_eq!(app.chat_title(&signal), "Ada (studio)", "both members");
    assert!(app.chat_name_matches(&signal, "countess"));
}

/// We have an id of our own on every account. Only the first account's was
/// known, so elsewhere we were listed, and offered for a mention, as someone
/// else.
#[test]
fn we_are_you_in_a_group_on_every_account() {
    const OURS: &str = "@me-second:local";
    let (mut app, _events, _folder) = app();
    let account = |id: &str, own: &str| crate::backend::BeeperAccountInfo {
        id: id.into(),
        name: id.into(),
        network: id.into(),
        status: "connected".into(),
        own_user_id: Some(own.into()),
    };
    app.me = Some("@me-first:local".into());
    app.beeper_accounts.insert(
        "origin".into(),
        vec![account("first", "@me-first:local"), account("second", OURS)],
    );
    app.roster_names.insert(OURS.into(), "Alan Turing".into());
    app.roster_names
        .insert("@grace:local".into(), "Grace Hopper".into());
    let known = app.chat_mut(GROUP).unwrap();
    known.backend_origin = Some("origin".into());
    known.backend_account = Some("second".into());
    known.participants = vec![OURS.into(), "@grace:local".into()];

    let chat = chat(&app);
    let names = |list: Vec<(String, String)>| -> Vec<String> {
        list.into_iter().map(|(_, name)| name).collect()
    };
    assert_eq!(names(app.participant_list(&chat)), ["Grace Hopper", "You"]);
    // Everyone at once can be mentioned too.
    let offered = names(app.mention_candidates(&chat, ""));
    assert_eq!(offered, ["all", "Grace Hopper"]);
    assert_eq!(app.participant_names(&chat), "Grace, You");
    assert_eq!(app.display_name_or(OURS, Some("Alan Turing")), "You");
}
