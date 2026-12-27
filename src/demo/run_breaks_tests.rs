//! A line between two messages of one sender, such as "3 unread messages",
//! ends the group they form: the message under it says again who sent it.

use super::tests::{app, frame_labels_sized, midday_clock};
use super::*;
use crate::settings::ThemeChoice;
use egui::epaint::Shape;

const NAME: &str = "Grace Tester";

fn collect(shape: &Shape, texts: &mut Vec<(String, f32)>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, texts)),
        Shape::Text(text) => texts.push((text.galley.text().to_owned(), text.pos.y)),
        _ => {}
    }
}

/// How high each text stands in a group where one person wrote twice, an
/// hour apart, after `prepare` has put something between the two.
fn painted(theme: ThemeChoice, prepare: impl FnOnce(&mut App, &Message)) -> Vec<(String, f32)> {
    let _clock = midday_clock();
    let mut app = app();
    app.settings.theme = theme;
    let group = SAMPLES[1].id.to_owned();
    app.open_chat = Some(group.clone());
    app.chat_pins.remove(&group);
    let now = crate::util::now();
    let history = app.conversations.get_mut(&group).unwrap();
    let template = history.messages.iter().find(|message| !message.from_me);
    let template = template.unwrap().clone();
    let said = |id: &str, words: &str, ago: i64| {
        let mut message = template.clone();
        message.id = id.into();
        message.sender = "4915550009999@s.whatsapp.net".into();
        message.sender_name = Some(NAME.into());
        message.content = crate::model::Content::text(words);
        message.timestamp = now - ago;
        message.quoted = None;
        message.reactions.clear();
        message
    };
    history.messages = vec![said("early", "Before", 7200), said("late", "After", 3600)];
    let late = history.messages[1].clone();
    prepare(&mut app, &late);
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let mut shapes = Vec::new();
    for _ in 0..6 {
        shapes = frame_labels_sized(&mut app, &ctx, egui::vec2(1180.0, 780.0), Vec::new()).0;
    }
    let mut texts = Vec::new();
    shapes
        .iter()
        .for_each(|clipped| collect(&clipped.shape, &mut texts));
    texts
}

fn heights(texts: &[(String, f32)], words: &str) -> Vec<f32> {
    let found = texts.iter().filter(|(text, _)| text.contains(words));
    found.map(|(_, y)| *y).collect()
}

fn names_again_under(texts: &[(String, f32)], line: &str) {
    let line = heights(texts, line);
    assert_eq!(line.len(), 1, "the line between them: {texts:?}");
    let names = heights(texts, NAME);
    assert_eq!(names.len(), 2, "who sent the message under the line?");
    assert!(names[0] < line[0] && line[0] < names[1]);
    assert!(names[1] < heights(texts, "After")[0]);
}

#[test]
fn the_message_under_the_unread_line_says_who_sent_it() {
    for theme in [ThemeChoice::Dark, ThemeChoice::Messages] {
        let joined = painted(theme, |_, _| {});
        assert_eq!(
            heights(&joined, NAME).len(),
            1,
            "one group, one name: {joined:?}"
        );
        let texts = painted(theme, |app, late| {
            app.unread_divider = Some(crate::app::UnreadDivider {
                chat: late.chat.clone(),
                count: 1,
                placed: false,
            });
        });
        names_again_under(&texts, "1 unread message");
    }
}

#[test]
fn the_message_under_a_pin_notice_says_who_sent_it() {
    let texts = painted(ThemeChoice::Dark, |app, late| {
        let pinned = crate::archive::Pinned {
            id: "early".into(),
            pinned_at: late.timestamp - 60,
            expires_at: late.timestamp + 864_000,
            text: "Before".into(),
            pinner: crate::archive::Pinner {
                by_me: true,
                sender: String::new(),
            },
        };
        app.chat_pins.insert(late.chat.clone(), vec![pinned]);
    });
    names_again_under(&texts, "pinned a message");
}
