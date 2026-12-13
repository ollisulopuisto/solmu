//! The keyboard focus ring's geometry (Selkeä S-24): two points wide, two
//! points outside the control's edge, its corners following the control's
//! radius, and never cut off by the scroll area or bar the control sits in.
//! Full-width list rows, whose neighbours touch them, ring the row's card
//! inside its edge instead.

use egui::epaint::{ClippedShape, RectShape, Shape};

use super::tests::{app, render};
use crate::app::App;
use crate::settings::ThemeChoice;

/// The ring's width and its gap from the control's edge.
const WIDTH: f32 = 2.0;
const OFFSET: f32 = 2.0;

fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<ClippedShape> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 780.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    output.shapes
}

fn tab() -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

/// Tab, then frames enough for focus, scrolling and the ring to settle.
/// Returns the last frame's shapes.
fn tab_and_settle(app: &mut App, ctx: &egui::Context) -> Vec<ClippedShape> {
    frame(app, ctx, tab());
    frame(app, ctx, Vec::new());
    frame(app, ctx, Vec::new())
}

/// Every stroked, unfilled rect painted this frame, with its clip.
fn strokes(shapes: &[ClippedShape]) -> Vec<(RectShape, egui::Rect)> {
    fn walk(shape: &Shape, clip: egui::Rect, out: &mut Vec<(RectShape, egui::Rect)>) {
        match shape {
            Shape::Rect(rect)
                if rect.stroke.width > 0.0 && rect.fill == egui::Color32::TRANSPARENT =>
            {
                out.push((rect.clone(), clip));
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

fn near(a: egui::Rect, b: egui::Rect) -> bool {
    (a.min - b.min).length() < 0.01 && (a.max - b.max).length() < 0.01
}

/// The element the focus ring goes around this frame.
fn ringed(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|data| data.get_temp::<egui::Rect>(crate::ui::focus_ring_id()))
}

/// The corner radius the focused element registered, or the one egui's
/// own widgets are drawn with.
fn element_radius(ctx: &egui::Context, focused: egui::Id) -> f32 {
    ctx.data(|data| data.get_temp::<crate::theme::FocusOutline>(focused.with("focus-outline")))
        .filter(|outline| outline.frame == ctx.cumulative_frame_nr())
        .map_or_else(
            || {
                ctx.global_style()
                    .visuals
                    .widgets
                    .inactive
                    .corner_radius
                    .average()
            },
            |outline| outline.radius,
        )
}

/// Asserts the outside ring around `element`: accent, two points wide, two
/// points out, corners at the element's radius plus the gap, and a clip
/// that leaves all of it showing.
fn assert_outside_ring(
    what: &str,
    shapes: &[ClippedShape],
    element: egui::Rect,
    radius: f32,
    accent: egui::Color32,
) {
    let expected = element.expand(OFFSET);
    let found: Vec<_> = strokes(shapes)
        .into_iter()
        .filter(|(shape, _)| shape.stroke.color == accent)
        .collect();
    let ring = found
        .iter()
        .find(|(shape, _)| near(shape.rect, expected))
        .unwrap_or_else(|| {
            panic!(
                "{what}: no ring at {expected:?} around {element:?}; accent strokes: {:?}",
                found
                    .iter()
                    .map(|(shape, _)| (shape.rect, shape.stroke.width, shape.stroke_kind))
                    .collect::<Vec<_>>()
            )
        });
    let (shape, clip) = ring;
    assert_eq!(shape.stroke.width, WIDTH, "{what}: ring width");
    assert_eq!(
        shape.stroke_kind,
        egui::StrokeKind::Outside,
        "{what}: the stroke lies outside its rect"
    );
    assert_eq!(
        shape.corner_radius,
        egui::CornerRadius::from(radius + OFFSET),
        "{what}: corners follow the element's radius {radius}"
    );
    let outer = element.expand(OFFSET + WIDTH);
    assert!(
        clip.contains_rect(outer),
        "{what}: the ring {outer:?} is cut by its clip {clip:?}"
    );
}

/// A toolbar icon button in the chat's header bar: the ring sits two points
/// outside the button, follows its corners, and the bar does not clip it.
#[test]
fn a_toolbar_icon_button_rings_two_points_outside_its_edge() {
    let mut app = app();
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    let mut shapes = Vec::new();
    let mut found = None;
    for _ in 0..30 {
        shapes = tab_and_settle(&mut app, &ctx);
        let Some(focused) = ctx.memory(|memory| memory.focused()) else {
            continue;
        };
        let rect = ctx.read_response(focused).map(|response| response.rect);
        if let Some(rect) = rect
            && rect.top() < crate::theme::TOP_BAR_HEIGHT
            && rect.left() > 352.0
        {
            found = Some(focused);
            break;
        }
    }
    let focused = found.expect("Tab reaches a button in the chat's header bar");
    let element = ringed(&ctx).expect("the header button is ringed");
    let radius = element_radius(&ctx, focused);
    assert_outside_ring(
        "header button",
        &shapes,
        element,
        radius,
        app.palette.accent,
    );
}

/// Every Tab stop on the main screen, from the composer's buttons and field
/// to the rail, the chat search field and the message list's bubble inside
/// its scroll area, wears the same outside ring, never clipped.
#[test]
fn every_tab_stop_on_the_main_screen_rings_two_points_outside() {
    for theme in [ThemeChoice::Dark, ThemeChoice::Light] {
        let mut app = app();
        app.settings.theme = theme;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        app.attach(&ctx);
        render(&mut app, &ctx);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..25 {
            let shapes = tab_and_settle(&mut app, &ctx);
            let Some(focused) = ctx.memory(|memory| memory.focused()) else {
                continue;
            };
            let Some(element) = ringed(&ctx) else {
                panic!("{theme:?}: {focused:?} has keyboard focus but no ring");
            };
            seen.insert(focused);
            let radius = element_radius(&ctx, focused);
            assert_outside_ring(
                &format!("{theme:?} {focused:?}"),
                &shapes,
                element,
                radius,
                app.palette.accent,
            );
        }
        assert!(
            seen.len() > 10,
            "{theme:?}: Tab visited {} stops",
            seen.len()
        );
        assert!(
            seen.contains(&egui::Id::new("chat-search")),
            "{theme:?}: the chat search field was among them"
        );
        assert!(
            seen.contains(&egui::Id::new("composer-text")),
            "{theme:?}: the composer was among them"
        );
    }
}

/// A chat list row fills the list edge to edge, its neighbours touching
/// it, so its ring goes inside the row's card (the shape a selected or
/// hovered row shows) instead: two points wide, the card's corners, and at
/// least 3:1 against the selected row's fill in every built-in theme.
#[test]
fn a_focused_chat_row_rings_its_card_inside_with_three_to_one_contrast() {
    for (theme, dark) in [
        (ThemeChoice::Dark, true),
        (ThemeChoice::Light, false),
        (ThemeChoice::Messages, true),
        (ThemeChoice::Messages, false),
    ] {
        let mut app = app();
        app.settings.theme = theme;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.options_mut(|options| {
            options.fallback_theme = if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            };
        });
        app.attach(&ctx);
        render(&mut app, &ctx);
        let chat = app.open_chat.clone().expect("a chat is open");
        let widget = ctx
            .data(|data| {
                data.get_temp::<egui::Id>(crate::ui::chats::chat_row_id(&chat).with("widget"))
            })
            .expect("the open chat's row is drawn");
        ctx.data_mut(|data| data.insert_temp(crate::theme::keyboard_focus_id(), true));
        ctx.memory_mut(|memory| memory.request_focus(widget));
        frame(&mut app, &ctx, Vec::new());
        let shapes = frame(&mut app, &ctx, Vec::new());
        let palette = app.palette;
        let what = format!("{theme:?} dark={dark}");
        assert_eq!(palette.dark, dark, "{what}: the palette follows the theme");
        let row = ctx
            .data(|data| data.get_temp::<egui::Rect>(crate::ui::chats::chat_row_id(&chat)))
            .expect("the row's rect is kept");
        let card = row.shrink2(egui::vec2(8.0, 2.0));
        let ring = strokes(&shapes)
            .into_iter()
            .find(|(shape, _)| near(shape.rect, card) && shape.stroke.width == WIDTH)
            .unwrap_or_else(|| {
                panic!(
                    "{what}: no two-point ring on the row's card {card:?}; strokes: {:?}",
                    strokes(&shapes)
                        .iter()
                        .map(|(shape, _)| (shape.rect, shape.stroke.width))
                        .collect::<Vec<_>>()
                )
            });
        let (shape, clip) = ring;
        assert_eq!(shape.stroke_kind, egui::StrokeKind::Inside, "{what}");
        assert_eq!(
            shape.corner_radius,
            egui::CornerRadius::same(crate::theme::RADIUS + 2),
            "{what}: the card's corners"
        );
        assert!(clip.contains_rect(card), "{what}: {card:?} cut by {clip:?}");
        if !palette.vibrant() {
            let ratio = crate::theme::contrast(shape.stroke.color, palette.surface_active);
            assert!(
                ratio >= 3.0,
                "{what}: ring {:?} on the selected row {:?} is {ratio:.2}:1",
                shape.stroke.color,
                palette.surface_active
            );
        }
    }
}
