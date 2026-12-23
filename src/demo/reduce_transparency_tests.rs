//! With the system's Reduce transparency on, nothing in the window is
//! see-through: no frosted header, no glass, no desktop behind the window,
//! and a solid reaction bar.

use super::tests::{app, frame_labels_sized, midday_clock};
use super::*;
use crate::settings::ThemeChoice;
use crate::theme::Palette;
use egui::epaint::{ClippedShape, RectShape, Shape};
use egui::{Event, Key, Modifiers};

const WINDOW: egui::Vec2 = egui::vec2(1180.0, 1000.0);

fn window(theme: ThemeChoice, reduce: bool) -> (App, egui::Context) {
    let mut app = app();
    app.settings.theme = theme;
    app.reduce_transparency = reduce;
    apply_flags(&mut app, Some("thread-marks"));
    let ctx = egui::Context::default();
    app.attach(&ctx);
    frames(&mut app, &ctx, Vec::new(), 8);
    (app, ctx)
}

fn frames(
    app: &mut App,
    ctx: &egui::Context,
    mut events: Vec<Event>,
    count: usize,
) -> Vec<ClippedShape> {
    let mut shapes = Vec::new();
    for _ in 0..count {
        shapes = frame_labels_sized(app, ctx, WINDOW, std::mem::take(&mut events)).0;
    }
    shapes
}

/// Opens the reaction bar from the keyboard.
fn open_bar(app: &mut App, ctx: &egui::Context) -> Vec<ClippedShape> {
    let mut events = vec![Event::ModifiersChanged(Modifiers::COMMAND)];
    for pressed in [true, false] {
        events.push(Event::Key {
            key: Key::T,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });
    }
    frames(app, ctx, events, 1);
    frames(app, ctx, vec![Event::ModifiersChanged(Modifiers::NONE)], 2)
}

fn rects(shape: &Shape, found: &mut Vec<RectShape>) {
    match shape {
        Shape::Rect(rect) => found.push(rect.clone()),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| rects(shape, found)),
        _ => {}
    }
}

fn all_rects(shapes: &[ClippedShape]) -> Vec<RectShape> {
    let mut found = Vec::new();
    shapes
        .iter()
        .for_each(|clipped| rects(&clipped.shape, &mut found));
    found
}

/// How many surfaces blur what is under them.
fn blurs(shapes: &[ClippedShape]) -> usize {
    shapes
        .iter()
        .filter(|clipped| matches!(clipped.shape, Shape::Callback(_)))
        .count()
}

/// The fill of the open reaction bar: seven 44-point cells in one row.
fn bar_fill(shapes: &[ClippedShape]) -> egui::Color32 {
    let size = egui::vec2(7.0 * 44.0 + 6.0 * 4.0 + 12.0, 56.0);
    let bars: Vec<_> = all_rects(shapes)
        .into_iter()
        .filter(|rect| (rect.rect.size() - size).length() < 1.0)
        .collect();
    assert_eq!(bars.len(), 1, "one reaction bar: {bars:?}");
    bars[0].fill
}

#[test]
fn a_solid_palette_has_no_glass() {
    for messages in [Palette::messages(), Palette::messages_light()] {
        let palette = Palette {
            solid: true,
            ..messages
        };
        for (what, fill) in [
            ("the chat", palette.vibrant_chat(palette.chat)),
            ("the header", palette.vibrant_header(palette.chat)),
            ("a pill", palette.vibrant_pill(palette.chat)),
            ("the composer", palette.glass()),
        ] {
            assert_eq!(fill, palette.chat, "{what}, dark {}", palette.dark);
        }
        assert!(!crate::backdrop::wanted(&palette, true), "the desktop");
        assert!(crate::backdrop::wanted(&messages, true));
    }
}

/// The system's setting reaches the window and a chat with its own theme,
/// and turning it off brings the glass back.
#[test]
fn the_palette_follows_the_system() {
    let _clock = midday_clock();
    let (mut app, ctx) = window(ThemeChoice::Messages, false);
    assert!(!app.palette.solid);
    app.reduce_transparency = true;
    frames(&mut app, &ctx, Vec::new(), 1);
    assert!(app.palette.solid, "on");
    let id = app.open_chat.clone().unwrap();
    let account = app
        .chat(&id)
        .and_then(|chat| chat.backend_account.clone())
        .unwrap_or_else(|| "demo-account".into());
    app.chats
        .iter_mut()
        .find(|chat| chat.id == id)
        .unwrap()
        .backend_account = Some(account.clone());
    for theme in [
        ThemeChoice::Light,
        ThemeChoice::Dark,
        ThemeChoice::Messages,
        ThemeChoice::System,
    ] {
        app.settings
            .beeper
            .accounts
            .entry(account.clone())
            .or_default()
            .theme = Some(theme);
        assert!(app.conversation_palette().solid, "{theme:?}");
    }
    app.reduce_transparency = false;
    frames(&mut app, &ctx, Vec::new(), 1);
    assert!(!app.palette.solid, "off again");
}

/// The Messages theme's header blurs the messages under it, and is solid
/// with the setting on.
#[test]
fn the_header_is_solid() {
    let _clock = midday_clock();
    let (mut app, ctx) = window(ThemeChoice::Messages, false);
    let shapes = frames(&mut app, &ctx, Vec::new(), 1);
    assert_eq!(blurs(&shapes), 1, "the frosted header");

    let (mut app, ctx) = window(ThemeChoice::Messages, true);
    let shapes = frames(&mut app, &ctx, Vec::new(), 1);
    assert_eq!(blurs(&shapes), 0);
    let chat = app.palette.chat;
    assert!(
        all_rects(&shapes).iter().any(|rect| {
            rect.fill == chat
                && rect.rect.top() < 1.0
                && rect.rect.width() > 500.0
                && (40.0..90.0).contains(&rect.rect.height())
        }),
        "a solid header across the conversation"
    );
}

/// The reaction bar is 60 % over a blur, and solid with the setting on, in
/// every theme.
#[test]
fn the_reaction_bar_is_solid() {
    let _clock = midday_clock();
    for theme in [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::Messages] {
        let (mut app, ctx) = window(theme, false);
        let before = blurs(&frames(&mut app, &ctx, Vec::new(), 1));
        let shapes = open_bar(&mut app, &ctx);
        assert_eq!(blurs(&shapes), before + 1, "{theme:?}");
        assert!(bar_fill(&shapes).a() < 255, "{theme:?}");

        let (mut app, ctx) = window(theme, true);
        let shapes = open_bar(&mut app, &ctx);
        assert_eq!(blurs(&shapes), 0, "{theme:?}");
        assert_eq!(bar_fill(&shapes), app.palette.surface_active, "{theme:?}");
    }
}
