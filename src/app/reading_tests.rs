//! What reading a chat does: its unread marks, its notifications, and the way
//! to a message the reader is taken to.

use super::*;

const CHAT: &str = "ada";

fn message(id: &str, ago: i64) -> Message {
    Message {
        id: id.into(),
        chat: CHAT.into(),
        sender: "@ada:local".into(),
        sender_name: Some("Ada".into()),
        from_me: false,
        timestamp: crate::util::now() - ago,
        content: Content::text(id),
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

/// The chat as the list tells it, with `unread` messages nobody has read.
fn listed(unread: u32) -> Chat {
    let mut chat = Chat::new(CHAT.into(), "Ada".into());
    chat.unread = unread;
    chat.last_activity = crate::util::now();
    chat
}

struct Bench {
    app: App,
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    ctx: egui::Context,
    _root: tempfile::TempDir,
}

impl Bench {
    /// Solmu connected, with the chat, two messages of it, and none opened.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(root.path()), Settings::default());
        let (backend, commands) = Backend::recording();
        app.backend = backend;
        app.link = LinkStatus::Connected;
        app.chats = vec![listed(0)];
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let mut bench = Self {
            app,
            commands,
            ctx,
            _root: root,
        };
        bench.page(vec![message("m1", 200), message("m2", 100)]);
        bench
    }

    /// The newest page of the chat, or messages that came after it.
    fn page(&mut self, messages: Vec<Message>) {
        self.tell(Event::Messages {
            chat: CHAT.into(),
            messages,
            older: false,
            complete: false,
        });
    }

    fn tell(&mut self, event: Event) {
        self.app.apply_backend_event(event, true);
    }

    fn list(&mut self, unread: u32) {
        self.tell(Event::Chats(vec![listed(unread)]));
    }

    /// A new message comes.
    fn comes(&mut self, id: &str) {
        let message = message(id, 0);
        self.page(vec![message.clone()]);
        self.tell(Event::Incoming {
            chat: CHAT.into(),
            message: Box::new(message),
        });
    }

    fn sent(&mut self) -> Vec<Command> {
        std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
    }
}

/// A deleted message was searched for with every new one: through the chat's
/// whole history, or up to the page limit, again and again.
#[test]
fn a_message_that_is_gone_is_not_searched_for_again() {
    let mut bench = Bench::new();
    let searches = |bench: &mut Bench| {
        let sent = bench.sent().into_iter();
        sent.filter(|command| matches!(command, Command::LoadUntil { id, .. } if id == "gone"))
            .count()
    };
    let jump = |bench: &mut Bench| {
        let (chat, message) = (CHAT.into(), "gone".into());
        let ctx = bench.ctx.clone();
        bench.app.apply(Action::OpenMessage { chat, message }, &ctx);
    };
    // How the search ends when no page holds the message.
    let ends = |bench: &mut Bench| {
        bench.tell(Event::Messages {
            chat: CHAT.into(),
            messages: vec![message("m0", 300)],
            older: true,
            complete: false,
        });
        bench.tell(Event::BeeperHistoryState {
            chat: CHAT.into(),
            error: Some("not reached".into()),
        });
    };
    jump(&mut bench);
    assert_eq!(searches(&mut bench), 1, "the jump looks for it");
    ends(&mut bench);
    bench.comes("m3");
    bench.comes("m4");
    assert_eq!(searches(&mut bench), 0, "and gives up");

    jump(&mut bench);
    assert_eq!(searches(&mut bench), 1, "until the reader asks again");
}

/// The page with the mention comes after the chat has opened. The reader is
/// taken to it then, and not again by what comes later.
#[test]
fn a_chat_opens_at_its_mention_once() {
    let mut bench = Bench::new();
    let to_us = |id: &str, ago: i64| Message {
        mentions: vec![crate::mentions::everyone_ref()],
        ..message(id, ago)
    };
    let mut group = listed(3);
    group.kind = crate::model::ChatKind::Group;
    group.unread_mention = std::num::NonZeroU32::new(2);
    bench.app.chats = vec![group];
    let ctx = bench.ctx.clone();
    bench.app.apply(Action::OpenChat(CHAT.into()), &ctx);
    assert_eq!(bench.app.scroll_anchor, None, "the page is not here yet");

    // An older mention was read before, and the first unread one counts.
    bench.page(vec![
        to_us("read", 50),
        message("m3", 40),
        to_us("first", 30),
        to_us("second", 20),
    ]);
    bench.app.apply_actions(&ctx);
    assert_eq!(bench.app.scroll_anchor.as_deref(), Some("first"));

    bench.app.scroll_anchor = None;
    bench.page(vec![to_us("later", 0)]);
    bench.app.apply_actions(&ctx);
    assert_eq!(bench.app.scroll_anchor, None);
}

/// A busy group with 6 unread messages, opened: a mention is among them, and
/// the first page holds the newest two.
fn busy_group() -> Bench {
    let mut bench = Bench::new();
    bench.app.conversations.clear();
    let mut group = listed(6);
    group.kind = crate::model::ChatKind::Group;
    group.unread_mention = std::num::NonZeroU32::new(1);
    bench.app.chats = vec![group];
    let ctx = bench.ctx.clone();
    bench.app.apply(Action::OpenChat(CHAT.into()), &ctx);
    bench.sent();
    bench.page(vec![message("u5", 20), message("u6", 10)]);
    bench.app.apply_actions(&ctx);
    bench
}

/// The messages that older pages were asked from.
fn older_asked(bench: &mut Bench) -> Vec<String> {
    let sent = bench.sent().into_iter();
    sent.filter_map(|command| match command {
        Command::LoadChat {
            before: Some((_, id)),
            ..
        } => Some(id),
        _ => None,
    })
    .collect()
}

fn older_page(bench: &mut Bench, messages: Vec<Message>) {
    bench.tell(Event::Messages {
        chat: CHAT.into(),
        messages,
        older: true,
        complete: false,
    });
    let ctx = bench.ctx.clone();
    bench.app.apply_actions(&ctx);
}

/// Someone mentioned the reader before the newest page began: the chat opened
/// at its end, and the mention was marked as read unseen.
#[test]
fn a_chat_opens_at_a_mention_further_back_than_its_first_page() {
    let mut bench = busy_group();
    assert_eq!(older_asked(&mut bench), ["u5"], "the mention is not here");
    older_page(&mut bench, vec![message("u3", 40), message("u4", 30)]);
    assert_eq!(older_asked(&mut bench), ["u3"], "nor here");
    let mut to_us = message("u2", 50);
    to_us.mentions = vec![crate::mentions::everyone_ref()];
    older_page(&mut bench, vec![message("u1", 60), to_us]);
    assert_eq!(bench.app.scroll_anchor.as_deref(), Some("u2"));
    assert_eq!(older_asked(&mut bench), Vec::<String>::new());
}

/// The way to a mention further back does not take the chat from a reader who
/// has begun to read, and it ends with the unread messages.
#[test]
fn the_way_to_a_mention_ends_at_the_unread_messages_or_the_reader() {
    let mut bench = busy_group();
    assert_eq!(older_asked(&mut bench).len(), 1);
    bench.app.at_bottom = false;
    let mut to_us = message("u4", 30);
    to_us.mentions = vec![crate::mentions::everyone_ref()];
    older_page(&mut bench, vec![message("u3", 40), to_us]);
    assert_eq!(bench.app.scroll_anchor, None, "the reader scrolls");
    assert_eq!(older_asked(&mut bench), Vec::<String>::new());

    let mut bench = busy_group();
    assert_eq!(older_asked(&mut bench).len(), 1);
    let read = (1..=4).map(|n| message(&format!("u{n}"), 70 - n * 10));
    older_page(&mut bench, read.collect());
    assert_eq!(bench.app.scroll_anchor, None);
    assert_eq!(older_asked(&mut bench), Vec::<String>::new());
}

/// The open chat has nothing unread, and a chat with nothing unread did not
/// notify, so "Notify while the chat is open" did nothing.
#[test]
fn the_open_chat_notifies_from_its_first_message_when_asked() {
    let mut bench = Bench::new();
    bench.app.open_chat(CHAT.into());
    bench.app.window_focused = true;
    bench.comes("m3");
    assert_eq!(bench.app.notifications.shown.len(), 0, "off by default");
    bench.app.settings.beeper.notify_focused_chat = true;
    bench.comes("m4");
    assert_eq!(bench.app.notifications.shown.len(), 1);
}

impl Bench {
    /// Draws the window and says which chats were marked read, and whether
    /// their senders are told.
    fn marked_read(&mut self) -> Vec<(ChatId, bool)> {
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180.0, 780.0),
                )),
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                self.app.background_frame(ui.ctx());
                self.app.frame_ui(ui);
            });
            output.textures_delta.clear();
        }
        self.sent_reads()
    }

    fn sent_reads(&mut self) -> Vec<(ChatId, bool)> {
        let sent = self.sent().into_iter();
        sent.filter_map(|command| match command {
            Command::MarkRead { chat, receipts } => Some((chat, receipts)),
            _ => None,
        })
        .collect()
    }
}

/// Only opening a chat, or coming back to the window, marked it read. What
/// came while the reader was in it stayed unread on every other device.
#[test]
fn a_message_read_as_it_comes_is_marked_read() {
    let mut bench = Bench::new();
    bench.app.open_chat(CHAT.into());
    assert_eq!(bench.marked_read(), [], "nothing is unread");

    bench.comes("m3");
    assert_eq!(bench.marked_read(), [(CHAT.into(), true)]);
    assert_eq!(bench.marked_read(), [], "once");

    // Nobody has seen a message that did not load.
    bench.tell(Event::BeeperHistoryState {
        chat: CHAT.into(),
        error: Some("not loaded".into()),
    });
    bench.comes("m4");
    assert_eq!(bench.marked_read(), []);
    bench.tell(Event::BeeperHistoryState {
        chat: CHAT.into(),
        error: None,
    });
    assert_eq!(bench.marked_read(), [(CHAT.into(), true)]);

    // Neither has anybody who reads unseen.
    bench.app.settings.beeper.incognito = true;
    bench.comes("m5");
    assert_eq!(bench.marked_read(), []);
}

/// With "Send read receipts" off nothing tells Beeper what was read, and its
/// next list made the chat unread again.
#[test]
fn a_chat_read_without_receipts_stays_read() {
    let mut bench = Bench::new();
    bench.app.account_mut().settings.send_read_receipts = false;
    bench.list(3);
    assert_eq!(bench.app.chats[0].unread, 3);
    bench.app.mark_read(CHAT);
    bench.list(3);
    assert_eq!(bench.app.chats[0].unread, 0, "it was read here");
    bench.list(5);
    assert_eq!(bench.app.chats[0].unread, 2, "what came since is new");

    // Read on another device, which Beeper does hear of.
    bench.list(0);
    bench.list(1);
    assert_eq!(bench.app.chats[0].unread, 1);
}

/// A chat that notifies once and then waits starts anew when it is read. Read
/// on another device, it kept waiting.
#[test]
fn a_chat_read_on_another_device_notifies_at_once() {
    let mut bench = Bench::new();
    bench.app.account_mut().settings.limit_notifications =
        crate::settings::NotificationLimit::Direct;
    bench.app.window_focused = false;
    let shown = |bench: &mut Bench, id: &str| {
        bench.comes(id);
        std::mem::take(&mut bench.app.notifications.shown).len()
    };
    assert_eq!(shown(&mut bench, "m3"), 1);
    bench.list(1);
    assert_eq!(shown(&mut bench, "m4"), 0, "still unread, so it waits");
    bench.list(0);
    assert_eq!(shown(&mut bench, "m5"), 1);
}

/// A reader further up has not seen what came below, and is told how much.
#[test]
fn a_message_below_the_view_is_read_once_the_reader_gets_there() {
    let mut bench = Bench::new();
    bench.app.open_chat(CHAT.into());
    bench.marked_read();
    bench.app.at_bottom = false;
    bench.comes("m3");
    bench.app.mark_arrivals_read();
    assert_eq!(bench.sent_reads(), []);
    bench.app.at_bottom = true;
    bench.app.mark_arrivals_read();
    assert_eq!(bench.sent_reads(), [(CHAT.into(), true)]);
}

/// Beeper may refuse a read mark. The chat then stays unread, and is not
/// marked again with every list.
#[test]
fn a_refused_read_mark_is_not_sent_with_every_list() {
    let mut bench = Bench::new();
    bench.app.open_chat(CHAT.into());
    bench.marked_read();
    let mut told = listed(1);
    told.last_activity += 60;
    bench.tell(Event::Chats(vec![told.clone()]));
    assert_eq!(bench.marked_read(), [(CHAT.into(), true)]);
    bench.tell(Event::Chats(vec![told]));
    assert_eq!(bench.marked_read(), []);
    assert_eq!(bench.app.chats[0].unread, 1);
}

/// The same for what comes while the chat is read, for a mark made by hand,
/// and after a restart.
#[test]
fn reading_without_receipts_is_remembered() {
    let mut bench = Bench::new();
    bench.app.account_mut().settings.send_read_receipts = false;
    bench.app.open_chat(CHAT.into());
    bench.marked_read();
    let list = |bench: &mut Bench, unread: u32, marked: bool| {
        let mut chat = listed(unread);
        chat.marked_unread = marked;
        bench.tell(Event::Chats(vec![chat]));
        bench.marked_read();
        let chat = &bench.app.chats[0];
        (chat.unread, chat.marked_unread)
    };
    assert_eq!(list(&mut bench, 1, false), (0, false), "read as it came");

    bench.app.open_chat = None;
    assert_eq!(list(&mut bench, 1, true), (0, true));
    bench.app.mark_read(CHAT);
    assert_eq!(list(&mut bench, 1, true), (0, false));

    let file = tempfile::tempdir().unwrap();
    let file = file.path().join("settings.json");
    bench.app.account().settings.save(&file).unwrap();
    let mut bench = Bench::new();
    bench.app.account_mut().settings = crate::settings::AccountSettings::load(&file);
    assert_eq!(list(&mut bench, 1, true), (0, false), "after a restart");

    bench.app.mark_unread(CHAT);
    assert_eq!(list(&mut bench, 1, true), (0, true), "marked again here");
}
