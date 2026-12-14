//! A reply's thread line stays inside the transcript. With the reply at
//! the very top of the conversation and its original above it, hovering
//! the reply (its chain icon or its bubble) draws the line towards the
//! original; no part of that line, nor the chain icons at its ends, may be
//! painted above the transcript, over the chat header.

use super::tests::{
    connector_clock, frame_labels_sized, loaded_replies, messages_viewport, quotes_app, rect_of,
};
use super::*;
use egui::epaint::{ClippedShape, Shape};

/// Short enough for the transcript's first replies to reach the top.
const WINDOW: egui::Vec2 = egui::vec2(1180.0, 480.0);

/// A painted piece of a thread line: a 1.8 pt line segment or curve, or a
/// link of a chain icon (a 1.6 pt rounded rect stroke).
fn line_piece(shape: &Shape) -> bool {
    match shape {
        Shape::LineSegment { stroke, .. } => (stroke.width - 1.8).abs() < 0.01,
        Shape::CubicBezier(curve) => (curve.stroke.width - 1.8).abs() < 0.01,
        Shape::Rect(rect) => {
            (rect.stroke.width - 1.6).abs() < 0.01
                && (rect.rect.size() - egui::vec2(9.0, 13.0)).length() < 0.01
        }
        _ => false,
    }
}

/// The visible part of every thread-line piece painted this frame: its
/// bounds cut to the clip rect it was painted with.
fn visible_pieces(shapes: &[ClippedShape]) -> Vec<egui::Rect> {
    fn walk(shape: &Shape, clip: egui::Rect, out: &mut Vec<egui::Rect>) {
        if let Shape::Vec(shapes) = shape {
            shapes.iter().for_each(|s| walk(s, clip, out));
        } else if line_piece(shape) {
            let seen = shape.visual_bounding_rect().intersect(clip);
            if seen.is_positive() {
                out.push(seen);
            }
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

/// The demo's reply sample with the first `own` (or incoming) reply whose
/// original is loaded scrolled up until its chain icon is at the top of
/// the conversation, its original above it, behind the header.
fn reply_at_top(own: bool) -> (App, egui::Context, String) {
    let (mut app, ctx) = quotes_app(true, WINDOW);
    let chat = app.open_chat.clone().unwrap();
    let viewport = messages_viewport(&app);
    // Away from any bubble, so the wheel scrolls the list.
    let wheel_at = egui::pos2(viewport.center().x, viewport.top() + 10.0);
    let wheel = |app: &mut App, delta: f32| {
        frame_labels_sized(
            app,
            &ctx,
            WINDOW,
            vec![
                egui::Event::PointerMoved(wheel_at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0.0, delta),
                    modifiers: Default::default(),
                },
            ],
        );
        for _ in 0..30 {
            frame_labels_sized(app, &ctx, WINDOW, Vec::new());
        }
    };
    let reply = loaded_replies(&app, own)
        .into_iter()
        .next()
        .expect("a reply with its original");
    let drawn = |app: &App| {
        let pass = ctx.cumulative_pass_nr() - 1;
        ctx.data(|d| {
            let id = crate::ui::conversation::bubble_id(&chat, &reply);
            (d.get_temp::<u64>(id.with("quote-pass")) == Some(pass))
                .then(|| d.get_temp::<egui::Rect>(id.with("quote")))
                .flatten()
        })
        .filter(|chain| messages_viewport(app).contains_rect(*chain))
    };
    wheel(&mut app, 20000.0);
    for _ in 0..40 {
        if drawn(&app).is_some() {
            break;
        }
        wheel(&mut app, -200.0);
    }
    // The wheel's glide carries the list on further than the wheel turned
    // it, so this closes in by halves.
    for _ in 0..16 {
        let chain = rect_of(&ctx, &chat, &reply, "quote").unwrap();
        let off = chain.top() - messages_viewport(&app).top() - 2.0;
        if off.abs() < 2.0 {
            break;
        }
        wheel(&mut app, -off / 2.0);
    }
    let chain = rect_of(&ctx, &chat, &reply, "quote").unwrap();
    let top = messages_viewport(&app).top();
    assert!(
        (chain.top() - top).abs() < 6.0,
        "the chain icon {chain:?} of {reply} is at the top {top} of the conversation"
    );
    (app, ctx, reply)
}

/// Hovers `at` and returns every thread-line piece painted once the hover
/// has settled, with the conversation's viewport.
fn hover_pieces(app: &mut App, ctx: &egui::Context, at: egui::Pos2) -> Vec<egui::Rect> {
    let mut shapes = Vec::new();
    for i in 0..12 {
        let events = if i == 0 {
            vec![egui::Event::PointerMoved(at)]
        } else {
            Vec::new()
        };
        shapes = frame_labels_sized(app, ctx, WINDOW, events).0;
    }
    visible_pieces(&shapes)
}

fn assert_inside(pieces: &[egui::Rect], viewport: egui::Rect, what: &str) {
    assert!(
        !pieces.is_empty(),
        "hovering {what} draws its thread line or chain icon"
    );
    for piece in pieces {
        assert!(
            piece.top() >= viewport.top() - 0.5,
            "a piece of the thread line {piece:?} shows above the transcript {viewport:?}, \
             over the chat header ({what})"
        );
    }
}

/// Hovering the chain icon of a reply at the top of the conversation: the
/// line towards its original ends at the transcript's top edge.
#[test]
fn a_reply_line_from_the_top_of_the_transcript_stays_out_of_the_header() {
    let _clock = connector_clock();
    for own in [true, false] {
        let (mut app, ctx, reply) = reply_at_top(own);
        let chat = app.open_chat.clone().unwrap();
        let chain = rect_of(&ctx, &chat, &reply, "quote").unwrap();
        let pieces = hover_pieces(&mut app, &ctx, chain.center());
        assert_inside(
            &pieces,
            messages_viewport(&app),
            &format!(
                "the chain icon of the {} reply {reply}",
                if own { "own" } else { "incoming" }
            ),
        );
    }
}

/// Hovering the bubble of that reply draws the same line (and the lines
/// down to its own replies): none of it shows over the header either.
#[test]
fn a_hovered_reply_bubble_at_the_top_keeps_its_line_out_of_the_header() {
    let _clock = connector_clock();
    for own in [true, false] {
        let (mut app, ctx, reply) = reply_at_top(own);
        let chat = app.open_chat.clone().unwrap();
        let body = rect_of(&ctx, &chat, &reply, "rect").unwrap();
        let viewport = messages_viewport(&app);
        let at = egui::pos2(body.center().x, body.top().max(viewport.top()) + 6.0);
        let pieces = hover_pieces(&mut app, &ctx, at);
        assert_inside(
            &pieces,
            viewport,
            &format!(
                "the bubble of the {} reply {reply}",
                if own { "own" } else { "incoming" }
            ),
        );
    }
}
