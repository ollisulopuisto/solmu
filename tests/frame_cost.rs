//! What a frame costs. Memory allocations are counted instead of time: the
//! count is the same on every computer.

use solmu::{app::App, merged::Member, model::Chat, paths::AppDirs, settings::Settings};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call goes to `System` unchanged; this only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn chat(id: &str, account: Option<&str>, origin: Option<&str>) -> Chat {
    let mut chat = Chat::new(id.into(), "Synthetic chat".into());
    chat.backend_account = account.map(Into::into);
    chat.backend_origin = origin.map(Into::into);
    chat
}

/// The chat list asks for every chat whether it belongs to a linked person,
/// on every frame. The answer is a comparison and must not copy the names.
#[test]
fn matching_a_linked_person_copies_nothing() {
    let same = chat("chat-1", Some("signal"), Some("http://synthetic.invalid"));
    let member = Member::of(&same).unwrap();
    let others = [
        chat("chat-2", Some("signal"), Some("http://synthetic.invalid")),
        chat("chat-1", Some("telegram"), Some("http://synthetic.invalid")),
        chat("chat-1", Some("signal"), Some("http://other.invalid")),
        chat("chat-1", None, Some("http://synthetic.invalid")),
        chat("chat-1", Some("signal"), None),
    ];
    let before = ALLOCATIONS.with(Cell::get);
    let matched = member.matches(&same);
    let mistaken = others.iter().filter(|other| member.matches(other)).count();
    let copies = ALLOCATIONS.with(Cell::get) - before;
    assert!(matched, "the same chat on the same account matches");
    assert_eq!(mistaken, 0, "another chat, account or server does not");
    assert_eq!(copies, 0, "comparing allocates nothing");
}

/// Allocations in one frame of a still window with `count` chats, the first
/// ten of them linked in pairs and half of the others in a section. Every
/// chat matches `search`.
fn still_frame(count: usize, flat: bool, search: &str) -> usize {
    let root = tempfile::tempdir().unwrap();
    let mut settings = Settings::default();
    let chats: Vec<Chat> = (0..count)
        .map(|index| {
            let mut chat = chat(
                &format!("chat-{index}"),
                Some(["signal", "telegram"][index % 2]),
                Some("http://synthetic.invalid"),
            );
            chat.last_activity = 1_700_000_000 - index as i64;
            chat
        })
        .collect();
    for pair in chats[..10].chunks(2) {
        settings.beeper.people.push(solmu::merged::Person {
            name: "Synthetic person".into(),
            members: pair.iter().filter_map(Member::of).collect(),
            ..Default::default()
        });
    }
    let (mut app, _events) = App::headless(AppDirs::under(root.path()), settings);
    app.chats = chats;
    let section = app
        .settings
        .flat_groups
        .create("Synthetic section")
        .unwrap();
    let account = app.account().id.0.clone();
    for chat in app.chats.clone()[10..].iter().step_by(2) {
        let member = solmu::flat_groups::Member {
            account: account.clone(),
            origin: chat.backend_origin.clone(),
            bridge_account: chat.backend_account.clone(),
            chat: chat.id.clone(),
        };
        let own = std::slice::from_ref(&member);
        app.settings
            .flat_groups
            .assign_linked(&member, own, &[section]);
    }
    if app.list_is_flat() != flat {
        app.actions.push(solmu::model::Action::ToggleListLayout);
    }
    assert_eq!(app.visible_chats().len(), count - 5, "a pair is one row");
    app.search = search.into();
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let mut frame = || {
        let before = ALLOCATIONS.with(Cell::get);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180.0, 780.0),
                )),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.background_frame(&ctx);
                app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        ALLOCATIONS.with(Cell::get) - before
    };
    for _ in 0..12 {
        frame();
    }
    frame()
}

/// A long chat list shows as many rows as a short one, so the chats out of
/// view must not be copied, looked up in the settings or measured again.
#[test]
fn a_chat_out_of_view_costs_almost_nothing() {
    for flat in [false, true] {
        let few = still_frame(100, flat, "");
        let many = still_frame(500, flat, "");
        let each = many.saturating_sub(few) as f64 / 400.0;
        assert!(
            each < 6.0,
            "flat list: {flat}, {few} allocations with 100 chats and {many} \
             with 500, {each:.1} for each chat out of view"
        );
    }
}

/// Search results are a list like any other: a match out of view costs a look
/// at its names, not a row.
#[test]
fn a_search_result_out_of_view_costs_only_the_look_at_its_names() {
    let few = still_frame(100, false, "synthetic");
    let many = still_frame(500, false, "synthetic");
    let each = many.saturating_sub(few) as f64 / 400.0;
    assert!(
        each < 15.0,
        "{few} allocations with 100 matches and {many} with 500, {each:.1} \
         for each match out of view"
    );
}

/// Allocations in the frame that draws an open chat of `count` messages in a
/// window that just became narrower.
fn narrower_frame(count: usize) -> usize {
    use solmu::model::{Content, Delivery, Message};
    let root = tempfile::tempdir().unwrap();
    let (mut app, _events) = App::headless(AppDirs::under(root.path()), Settings::default());
    app.chats = vec![chat("long", None, None)];
    let messages = (0..count)
        .map(|index| Message {
            id: format!("message-{index}"),
            chat: "long".into(),
            sender: "sender".into(),
            sender_name: None,
            from_me: index % 7 < 3,
            timestamp: 1_700_000_000 + index as i64 * 600,
            history_order: None,
            content: Content::text(format!(
                "Synthetic line {index} {}",
                "of some length ".repeat(index % 5)
            )),
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        })
        .collect();
    let conversation = app.conversations.entry("long".into()).or_default();
    conversation.messages = messages;
    conversation.complete = true;
    conversation.requested = true;
    app.open_chat = Some("long".into());
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let mut frame = |width: f32| {
        let before = ALLOCATIONS.with(Cell::get);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 780.0),
                )),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.background_frame(&ctx);
                app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        ALLOCATIONS.with(Cell::get) - before
    };
    for _ in 0..12 {
        frame(1180.0);
    }
    frame(900.0)
}

/// A window that changes width lays out what it shows, however long the chat.
#[test]
fn a_message_out_of_view_costs_nothing() {
    let few = narrower_frame(350);
    let many = narrower_frame(1400);
    let each = many.saturating_sub(few) as f64 / 1050.0;
    assert!(
        each < 30.0,
        "{few} allocations with 350 messages and {many} with 1400, {each:.1} \
         for each message out of view"
    );
}
