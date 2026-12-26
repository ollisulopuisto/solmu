//! One row of quick reactions on the top edge of the message it belongs to.
//! It opens for the pointed-at message once the pointer has rested there, or
//! at once with Cmd/Ctrl+T, and Option+1 to 7 work whenever it is open.

use super::tests::{app, frame_labels_sized, messages_viewport, midday_clock, rect_of};
use super::*;
use egui::epaint::{ClippedShape, ColorMode, Shape};
use egui::{Event, Key, Modifiers};

const WINDOW: egui::Vec2 = egui::vec2(1180.0, 1000.0);
/// The newest message of the `thread-marks` page that is not the user's.
const NEWEST_INCOMING: &str = "mark-8";

struct Page {
    app: App,
    ctx: egui::Context,
    chat: String,
    size: egui::Vec2,
    shapes: Vec<ClippedShape>,
    labels: Vec<(String, egui::Pos2)>,
}

impl Page {
    fn open(page: &str, size: egui::Vec2) -> Self {
        let mut app = app();
        app.backend.record_demo_commands();
        apply_flags(&mut app, Some(page));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let chat = app.open_chat.clone().unwrap();
        let mut page = Self {
            app,
            ctx,
            chat,
            size,
            shapes: Vec::new(),
            labels: Vec::new(),
        };
        page.run(Vec::new(), 8);
        page
    }

    /// `frames` frames of 1/60 s, the first with `events`.
    fn run(&mut self, mut events: Vec<Event>, frames: usize) {
        for _ in 0..frames {
            (self.shapes, self.labels) = frame_labels_sized(
                &mut self.app,
                &self.ctx,
                self.size,
                std::mem::take(&mut events),
            );
        }
    }

    fn point_at(&mut self, at: egui::Pos2, frames: usize) {
        self.run(vec![Event::PointerMoved(at)], frames);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers, text: Option<&str>) {
        self.key_at(key, None, modifiers, text);
    }

    /// The key at `physical_key`, on a layout that calls it `key`.
    fn key_at(
        &mut self,
        key: Key,
        physical_key: Option<Key>,
        modifiers: Modifiers,
        text: Option<&str>,
    ) {
        let mut events = vec![Event::ModifiersChanged(modifiers)];
        for pressed in [true, false] {
            events.push(Event::Key {
                key,
                physical_key,
                pressed,
                repeat: false,
                modifiers,
            });
        }
        events.extend(text.map(|text| Event::Text(text.to_owned())));
        self.run(events, 1);
        self.run(vec![Event::ModifiersChanged(Modifiers::NONE)], 2);
    }

    fn bubble(&self, id: &str) -> egui::Rect {
        rect_of(&self.ctx, &self.chat, id, "rect").unwrap_or_else(|| panic!("{id} is drawn"))
    }

    /// The centres of the bar's emoji, left to right.
    fn emoji(&self) -> Vec<egui::Pos2> {
        let mut found: Vec<_> = self
            .labels
            .iter()
            .filter(|(label, _)| {
                label.starts_with("React to ")
                    && label
                        .chars()
                        .last()
                        .is_some_and(|last| !last.is_ascii() && last != '’')
            })
            .map(|(_, at)| *at)
            .collect();
        found.sort_by(|a: &egui::Pos2, b| a.x.total_cmp(&b.x));
        found
    }

    /// The bar's middle is on the top edge of this message's bubble.
    fn assert_bar_on(&self, id: &str, what: &str) {
        let emoji = self.emoji();
        assert_eq!(emoji.len(), 6, "{what}: six emoji: {emoji:?}");
        let body = self.bubble(id);
        for at in &emoji {
            assert!(
                (20.0..=28.0).contains(&(body.top() - at.y).round()),
                "{what}: the bar is on {id}'s top edge {body:?}: {emoji:?}"
            );
        }
        for pair in emoji.windows(2) {
            assert!(
                (pair[1].x - pair[0].x - 48.0).abs() < 0.5,
                "{what}: one row of 44-point cells: {emoji:?}"
            );
        }
    }

    /// The width and colour of the lines traced round this message, each
    /// once: a line can be drawn in parts.
    fn outline(&self, id: &str) -> Vec<(f32, egui::Color32)> {
        // The tail reaches 9 points out.
        let near = self.bubble(id).expand(12.0);
        let body = self.bubble(id);
        let mut found = Vec::new();
        for clipped in &self.shapes {
            if let Shape::Path(path) = &clipped.shape
                && path.fill == egui::Color32::TRANSPARENT
                && let ColorMode::Solid(color) = path.stroke.color
                && path.points.iter().all(|point| near.contains(*point))
                && egui::Rect::from_points(&path.points).width() > body.width() * 0.9
                && !found.contains(&(path.stroke.width, color))
            {
                found.push((path.stroke.width, color));
            }
        }
        found
    }

    fn reactions(&mut self) -> Vec<(String, String)> {
        self.app
            .backend
            .take_demo_commands()
            .into_iter()
            .filter_map(|command| match command {
                crate::backend::Command::React { message, emoji, .. } => Some((message, emoji)),
                _ => None,
            })
            .collect()
    }

    fn quick(&self, id: &str) -> Vec<String> {
        crate::ui::conversation::quick_reactions(
            self.app.conversations[&self.chat].message(id).unwrap(),
            &self.app.settings.reaction_emoji,
            &self.app.settings.pinned_reactions,
        )
        .into_iter()
        .map(str::to_owned)
        .collect()
    }
}

/// The bar waits for the pointer to rest: not while it moves inside the
/// message, and not before 0.3 s.
#[test]
fn the_bar_opens_once_the_pointer_rests_on_a_message() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let at = page.bubble("mark-2").center();
    for step in 0..30 {
        let side = if step % 2 == 0 { -20.0 } else { 20.0 };
        page.point_at(at + egui::vec2(side, 0.0), 1);
    }
    assert_eq!(page.emoji().len(), 0, "none while the pointer moves");
    page.point_at(at, 15);
    assert_eq!(page.emoji().len(), 0, "none after 0.25 s");
    page.run(Vec::new(), 8);
    page.assert_bar_on("mark-2", "after a rest");
}

/// On either side, and in a narrow window, the bar is on its own message and
/// inside the messages.
#[test]
fn the_bar_is_on_the_top_edge_of_its_own_message() {
    let _clock = midday_clock();
    for size in [WINDOW, egui::vec2(560.0, 1000.0)] {
        for id in ["mark-2", "mark-3", "mark-5", "mark-8"] {
            let mut page = Page::open("thread-marks", size);
            let at = page.bubble(id).center();
            page.point_at(at, 30);
            page.assert_bar_on(id, &format!("{size:?}"));
            let messages = messages_viewport(&page.app);
            for at in page.emoji() {
                let cell = egui::Rect::from_center_size(at, egui::Vec2::splat(44.0));
                assert!(messages.contains_rect(cell), "{id} at {size:?}: {cell:?}");
            }
        }
    }
}

/// The pointed-at message has a thin quiet outline at once, and the accent
/// one with the bar.
#[test]
fn the_outline_is_quiet_until_the_bar_opens() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    assert_eq!(page.outline("mark-2"), [], "none at rest");
    let at = page.bubble("mark-2").center();
    page.point_at(at, 2);
    let palette = page.app.conversation_palette();
    let accent = crate::theme::readable_on(palette.bubble_in, palette.accent, palette.text, 3.0);
    let quiet = page.outline("mark-2");
    assert!(
        quiet.len() == 1 && quiet[0].0 <= 1.0 && quiet[0].1 != accent,
        "a thin quiet line at once: {quiet:?}"
    );
    page.run(Vec::new(), 30);
    assert_eq!(page.outline("mark-2"), [(2.0, accent)], "with the bar");
    let outside = messages_viewport(&page.app).left_top() + egui::vec2(6.0, 6.0);
    page.point_at(outside, 30);
    assert_eq!(page.outline("mark-2"), [], "none once the pointer has left");
    assert_eq!(page.emoji().len(), 0);
}

/// Cmd/Ctrl+T opens the same bar, at once, for the outlined message, and
/// Option+digit picks the same emoji there as in the pointed-at bar.
#[test]
fn command_t_opens_the_bar_on_the_pointed_at_message() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let at = page.bubble("mark-3").center();
    page.point_at(at, 2);
    page.key(Key::T, Modifiers::COMMAND, None);
    page.assert_bar_on("mark-3", "Cmd+T");
    let second = page.quick("mark-3")[1].clone();
    page.key(Key::Num2, Modifiers::ALT, Some("@"));
    assert_eq!(page.reactions(), [("mark-3".to_owned(), second)]);
    assert_eq!(page.app.composer, "", "the chord types nothing");
    assert_eq!(page.emoji().len(), 0, "the choice closes the bar");
}

/// With nothing pointed at, Cmd/Ctrl+T is for the newest message from
/// someone else, and the bar is on that message, not over the composer.
#[test]
fn command_t_without_a_pointer_opens_the_bar_on_the_newest_incoming() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    page.key(Key::T, Modifiers::COMMAND, None);
    page.assert_bar_on(NEWEST_INCOMING, "Cmd+T");
    page.run(Vec::new(), 60);
    page.assert_bar_on(NEWEST_INCOMING, "it stays open");
    page.key(Key::Escape, Modifiers::NONE, None);
    assert_eq!(page.emoji().len(), 0, "Escape closes it");
    assert_eq!(page.reactions(), []);
}

/// Option+digit reacts in the pointed-at bar too, and does not before it is
/// open: until then the keys type.
#[test]
fn option_digits_work_whenever_the_bar_is_open() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    page.app.focus_composer = true;
    page.run(Vec::new(), 2);
    let at = page.bubble("mark-2").center();
    page.point_at(at, 6);
    page.key(Key::Num2, Modifiers::ALT, Some("@"));
    assert_eq!(page.reactions(), [], "no bar yet");
    assert_eq!(page.app.composer, "@");
    page.app.composer.clear();
    page.point_at(at + egui::vec2(12.0, 0.0), 30);
    page.assert_bar_on("mark-2", "the pointer moved and rested");
    let second = page.quick("mark-2")[1].clone();
    page.key(Key::Num2, Modifiers::ALT, Some("@"));
    assert_eq!(page.reactions(), [("mark-2".to_owned(), second)]);
    assert_eq!(page.app.composer, "");
}

/// Option+7 types `|` on a Finnish Mac, a key with a name of its own. It opens
/// the picker all the same and leaves nothing in the message.
#[test]
fn option_7_opens_the_picker_where_it_types_a_pipe() {
    let _clock = midday_clock();
    for command_t in [true, false] {
        let mut page = Page::open("thread-marks", WINDOW);
        page.app.focus_composer = true;
        page.run(Vec::new(), 2);
        let id = if command_t {
            page.key(Key::T, Modifiers::COMMAND, None);
            NEWEST_INCOMING
        } else {
            let at = page.bubble("mark-2").center();
            page.point_at(at, 30);
            "mark-2"
        };
        page.assert_bar_on(id, "open");
        page.key_at(Key::Pipe, Some(Key::Num7), Modifiers::ALT, Some("|"));
        assert_eq!(page.app.composer, "", "nothing typed, Cmd+T: {command_t}");
        assert_eq!(
            page.app.reaction_target,
            Some((page.chat.clone(), id.to_owned())),
            "the picker is open, Cmd+T: {command_t}"
        );
        assert_eq!(page.reactions(), []);
    }
}

/// The keys are under the pictures, where both can be read.
#[test]
fn the_keys_are_clear_of_the_pictures() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    page.key(Key::T, Modifiers::COMMAND, None);
    let emoji = page.emoji();
    assert_eq!(emoji.len(), 6);
    let mut keys = 0;
    for clipped in &page.shapes {
        if let Shape::Text(text) = &clipped.shape
            && text.galley.text().starts_with('⌥')
        {
            let key = text.visual_bounding_rect();
            assert!(clipped.clip_rect.contains_rect(key), "{key:?}");
            assert!(
                key.top() >= emoji[0].y + 11.0,
                "{key:?} is over the pictures at {}",
                emoji[0].y
            );
            // Inside the bar, whose cells are 44 points in a 6-point margin.
            assert!(key.bottom() <= emoji[0].y + 26.0, "{key:?}");
            keys += 1;
        }
    }
    assert_eq!(keys, 7);
}

/// Typing closes the bar and keeps the text, and the bar stays closed until
/// the pointer moves.
#[test]
fn typing_closes_the_bar() {
    let _clock = midday_clock();
    for command_t in [false, true] {
        let mut page = Page::open("thread-marks", WINDOW);
        page.app.focus_composer = true;
        page.run(Vec::new(), 2);
        if command_t {
            page.key(Key::T, Modifiers::COMMAND, None);
        } else {
            let at = page.bubble("mark-2").center();
            page.point_at(at, 30);
        }
        assert_eq!(page.emoji().len(), 6, "open, Cmd+T: {command_t}");
        page.key(Key::H, Modifiers::NONE, Some("h"));
        page.run(Vec::new(), 60);
        assert_eq!(page.emoji().len(), 0, "closed, Cmd+T: {command_t}");
        assert_eq!(page.app.composer, "h");
        assert_eq!(page.reactions(), []);
    }
}

/// The bar holds the six emoji and the picker. Reply and Star are in the
/// message's menu.
#[test]
fn the_bar_has_no_reply_or_star() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let count = |page: &Page, name: &str| page.labels.iter().filter(|(l, _)| l == name).count();
    let before = ["Reply", "Star", "React"].map(|name| count(&page, name));
    let at = page.bubble("mark-2").center();
    page.point_at(at, 30);
    let after = ["Reply", "Star", "React"].map(|name| count(&page, name));
    assert_eq!(after, [before[0], before[1], before[2] + 1]);
}

/// A dialog is over the messages: neither the outline nor the bar shows on
/// top of it, whether it opens before or after the message is pointed at.
#[test]
fn a_dialog_ends_the_outline_and_the_bar() {
    fn open(app: &mut App, dialog: &str) {
        match dialog {
            "update" => apply_flags(app, Some("update-downloading")),
            _ => app.dialog = Some(crate::model::Dialog::About),
        }
    }
    let _clock = midday_clock();
    for dialog in ["update", "about"] {
        for (rest, what) in [(2, "outline"), (30, "bar")] {
            let mut page = Page::open("thread-marks", WINDOW);
            let at = page.bubble("mark-2").center();
            page.point_at(at, rest);
            assert_eq!(page.outline("mark-2").len(), 1, "{what} before {dialog}");
            assert_eq!(page.emoji().len(), if rest > 2 { 6 } else { 0 });
            open(&mut page.app, dialog);
            page.run(Vec::new(), 2);
            assert_eq!(page.outline("mark-2"), [], "{what}, then {dialog}");
            assert_eq!(page.emoji().len(), 0, "{what}, then {dialog}");
        }

        let mut page = Page::open("thread-marks", WINDOW);
        let at = page.bubble("mark-2").center();
        open(&mut page.app, dialog);
        page.run(Vec::new(), 2);
        page.point_at(at, 30);
        assert_eq!(page.outline("mark-2"), [], "{dialog}, then pointed at");
        assert_eq!(page.emoji().len(), 0, "{dialog}, then pointed at");

        page.app.show_update = false;
        page.app.dialog = None;
        page.run(Vec::new(), 2);
        page.point_at(at + egui::vec2(20.0, 0.0), 30);
        page.assert_bar_on("mark-2", &format!("after {dialog} closed"));
    }
}

/// Slack and Discord let one person react to a message more than once. A
/// click on one of them is about that one, not about the first in the list.
#[test]
fn a_click_on_one_of_our_reactions_takes_back_that_one() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let chat = page.chat.clone();
    let message = page.app.conversations.get_mut(&chat).unwrap();
    message.message_mut("mark-2").unwrap().reactions = ["👍", "🎉"]
        .map(|emoji| crate::model::Reaction {
            sender: ME.into(),
            from_me: true,
            emoji: emoji.into(),
        })
        .to_vec();
    page.run(Vec::new(), 10);
    page.app.backend.take_demo_commands();
    let chip = crate::ui::conversation::bubble_id(&chat, "mark-2").with(("reaction", "🎉"));
    let at = page
        .ctx
        .data(|data| data.get_temp::<egui::Rect>(chip))
        .expect("the second reaction is drawn")
        .center();
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    page.point_at(at, 1);
    page.run(vec![press(true)], 1);
    page.run(vec![press(false)], 2);
    let sent: Vec<_> = page
        .app
        .backend
        .take_demo_commands()
        .iter()
        .map(|command| format!("{command:?}"))
        .filter(|command| command.contains("React {") || command.contains("Unreact {"))
        .collect();
    assert_eq!(sent.len(), 1, "one click, one command: {sent:?}");
    assert!(
        sent[0].contains("🎉"),
        "it names what was clicked: {sent:?}"
    );
}
