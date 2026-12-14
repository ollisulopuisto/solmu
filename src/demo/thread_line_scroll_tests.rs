//! A reply and its original that are both in view are joined the same way
//! wherever the list is scrolled. Hovering one of them draws the line
//! between them, even when the other is partly scrolled under the chat
//! header or the composer; only an end that is out of view leaves its
//! resting stub (a reply's line then fades out at the edge).

use super::tests::{app, connector_clock, frame_labels_sized, messages_viewport, rect_of};
use super::*;
use egui::epaint::{ClippedShape, Shape};

/// Short enough for a reply and its original to be cut by the edges.
const WINDOW: egui::Vec2 = egui::vec2(1180.0, 480.0);

/// Every 1.8 pt line segment painted this frame that shows inside its clip.
fn segments(shapes: &[ClippedShape]) -> Vec<[egui::Pos2; 2]> {
    fn walk(shape: &Shape, clip: egui::Rect, out: &mut Vec<[egui::Pos2; 2]>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, out)),
            Shape::LineSegment { points, stroke }
                if (stroke.width - 1.8).abs() < 0.01
                    && stroke.color.a() > 0
                    && clip.intersects(egui::Rect::from_two_pos(points[0], points[1])) =>
            {
                out.push(*points)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

fn painted(segments: &[[egui::Pos2; 2]], piece: [egui::Pos2; 2]) -> bool {
    segments
        .iter()
        .any(|s| s[0].distance(piece[0]) < 0.6 && s[1].distance(piece[1]) < 0.6)
}

/// The `reply-threads` page in the short window, settled.
fn threads_app() -> (App, egui::Context) {
    let mut app = app();
    apply_flags(&mut app, Some("reply-threads"));
    let ctx = egui::Context::default();
    app.attach(&ctx);
    for _ in 0..8 {
        frame_labels_sized(&mut app, &ctx, WINDOW, Vec::new());
    }
    (app, ctx)
}

/// The loaded (original, reply) pairs of the open chat, in order.
fn pairs(app: &App) -> Vec<(String, String)> {
    let chat = app.open_chat.clone().unwrap();
    let rows = &app.conversations[&chat].messages;
    rows.iter()
        .filter_map(|row| {
            let quoted = row.quoted.as_ref().filter(|q| q.chat.is_none())?;
            rows.iter()
                .any(|other| other.id == quoted.id)
                .then(|| (quoted.id.clone(), row.id.clone()))
        })
        .collect()
}

/// Turns the wheel away from any bubble and lets the list settle.
fn wheel(app: &mut App, ctx: &egui::Context, delta: f32) {
    let viewport = messages_viewport(app);
    let at = egui::pos2(viewport.center().x, viewport.top() + 4.0);
    frame_labels_sized(
        app,
        ctx,
        WINDOW,
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0.0, delta),
                modifiers: Default::default(),
            },
        ],
    );
    for _ in 0..30 {
        frame_labels_sized(app, ctx, WINDOW, Vec::new());
    }
}

/// Scrolls until `edge` of the message `id`'s bubble is `offset` from
/// the matching edge of the transcript (`top`: its top from the
/// transcript's top, else its bottom from the transcript's bottom).
/// `false` when the list cannot get there.
fn scroll_to(app: &mut App, ctx: &egui::Context, id: &str, top: bool, offset: f32) -> bool {
    let chat = app.open_chat.clone().unwrap();
    // From the top of the list, down until the bubble is laid out.
    wheel(app, ctx, 20000.0);
    for _ in 0..60 {
        if rect_of(ctx, &chat, id, "rect")
            .is_some_and(|rect| rect.intersects(messages_viewport(app)))
        {
            break;
        }
        wheel(app, ctx, -200.0);
    }
    // The wheel's glide carries the list further than it turned, so this
    // closes in by halves.
    for _ in 0..20 {
        let Some(body) = rect_of(ctx, &chat, id, "rect") else {
            return false;
        };
        let viewport = messages_viewport(app);
        let off = if top {
            body.top() - (viewport.top() + offset)
        } else {
            body.bottom() - (viewport.bottom() + offset)
        };
        if off.abs() < 1.5 {
            return true;
        }
        wheel(app, ctx, -off / 2.0);
    }
    false
}

/// Hovers `at` and returns the segments painted once the hover settled.
fn hover(app: &mut App, ctx: &egui::Context, at: egui::Pos2) -> Vec<[egui::Pos2; 2]> {
    let mut shapes = Vec::new();
    for i in 0..8 {
        let events = if i == 0 {
            vec![egui::Event::PointerMoved(at)]
        } else {
            Vec::new()
        };
        shapes = frame_labels_sized(app, ctx, WINDOW, events).0;
    }
    segments(&shapes)
}

/// Whether the line joins `original` and `reply`: the short piece from the
/// original's edge to its chain icon is drawn and the reply's resting stub
/// is gone.
fn joined(
    app: &App,
    ctx: &egui::Context,
    segments: &[[egui::Pos2; 2]],
    pair: &(String, String),
) -> bool {
    let chat = app.open_chat.clone().unwrap();
    let original = rect_of(ctx, &chat, &pair.0, "rect").unwrap();
    let reply = rect_of(ctx, &chat, &pair.1, "rect").unwrap();
    let own = app.conversations[&chat]
        .messages
        .iter()
        .any(|row| row.id == pair.1 && row.from_me);
    let lead = {
        let centre = crate::ui::reply_tail::parent_icon_centre(original);
        let edge = crate::ui::reply_tail::source_stub(original).solid[0].x;
        [egui::pos2(edge, centre.y), egui::pos2(edge + 6.0, centre.y)]
    };
    let stub = crate::ui::reply_tail::reply_stub(reply, own).solid;
    painted(segments, lead) && !painted(segments, stub)
}

/// Where both ends are on screen, the pair is joined whether each bubble is
/// whole in view or partly under the header or the composer, hovered from
/// either end.
#[test]
fn a_pair_in_view_is_joined_wherever_the_list_is_scrolled() {
    let _clock = connector_clock();
    let mut failures = Vec::new();
    let mut checked = 0;
    let (mut app, ctx) = threads_app();
    let chat = app.open_chat.clone().unwrap();
    for pair in pairs(&app) {
        let own = app.conversations[&chat]
            .messages
            .iter()
            .any(|row| row.id == pair.1 && row.from_me);
        // (which end is placed, top edge or bottom edge, offset, what)
        let cases = [
            (&pair.0, true, 8.0, "the original whole at the top"),
            (&pair.0, true, -8.0, "the original's top under the header"),
            (&pair.1, false, -8.0, "the reply whole at the bottom"),
            (&pair.1, false, 8.0, "the reply's bottom under the composer"),
        ];
        for (id, top, offset, what) in cases {
            if !scroll_to(&mut app, &ctx, id, top, offset) {
                continue;
            }
            let viewport = messages_viewport(&app);
            let original = rect_of(&ctx, &chat, &pair.0, "rect").unwrap();
            let reply = rect_of(&ctx, &chat, &pair.1, "rect").unwrap();
            let lead_y = crate::ui::reply_tail::parent_icon_centre(original).y;
            let stub = crate::ui::reply_tail::reply_stub(reply, own).solid;
            // Both ends in view: the original's chain icon and the
            // reply's stub, where the line starts and ends.
            if !(lead_y > viewport.top() + 2.0
                && lead_y < viewport.bottom() - 2.0
                && stub[1].y > viewport.top() + 2.0
                && stub[0].y < viewport.bottom() - 2.0)
            {
                continue;
            }
            for (end, from) in [(&pair.1, "the reply"), (&pair.0, "the original")] {
                let body = rect_of(&ctx, &chat, end, "rect").unwrap();
                let visible = body.intersect(viewport);
                let at = egui::pos2(visible.center().x, visible.center().y);
                let drawn = hover(&mut app, &ctx, at);
                checked += 1;
                if !joined(&app, &ctx, &drawn, &pair) {
                    failures.push(format!(
                        "{} reply {} to {}: {what}, hovering {from}: original \
                         {original:?}, reply {reply:?}, transcript {viewport:?}",
                        if own { "own" } else { "incoming" },
                        pair.1,
                        pair.0
                    ));
                }
                // Off the bubbles again before the next case.
                hover(
                    &mut app,
                    &ctx,
                    egui::pos2(viewport.center().x, viewport.top() + 4.0),
                );
            }
        }
    }
    assert!(checked >= 24, "too few cases in view: {checked}");
    assert!(
        failures.is_empty(),
        "a pair whose two ends are in view is drawn as stubs instead of a line \
         ({} of {checked}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The chain icon's tooltip over an incoming reply that starts right under
/// the icon, in the owner's one-to-one layout: wherever the list is
/// scrolled, at a wide and a narrow window, it covers no bubble in view.
#[test]
fn the_chain_tooltip_over_an_incoming_reply_covers_no_bubble() {
    let _clock = connector_clock();
    let mut failures = Vec::new();
    let mut checked = 0;
    for size in [egui::vec2(1180.0, 780.0), egui::vec2(700.0, 560.0)] {
        let mut app = app();
        apply_flags(&mut app, Some("reply-threads"));
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let frame = |app: &mut App, events| frame_labels_sized(app, &ctx, size, events);
        for _ in 0..8 {
            frame(&mut app, Vec::new());
        }
        let chat = app.open_chat.clone().unwrap();
        let replies: Vec<String> = pairs(&app)
            .into_iter()
            .map(|(_, reply)| reply)
            .filter(|reply| {
                app.conversations[&chat]
                    .messages
                    .iter()
                    .any(|row| &row.id == reply && !row.from_me)
            })
            .collect();
        for reply in replies {
            for offset in [4.0, 60.0, 160.0] {
                // The chain icon `offset` below the transcript's top.
                let viewport = messages_viewport(&app);
                let at = egui::pos2(viewport.center().x, viewport.top() + 4.0);
                for _ in 0..20 {
                    let Some(chain) = rect_of(&ctx, &chat, &reply, "quote") else {
                        break;
                    };
                    let off = chain.top() - (messages_viewport(&app).top() + offset);
                    if off.abs() < 1.5 {
                        break;
                    }
                    frame(
                        &mut app,
                        vec![
                            egui::Event::PointerMoved(at),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                phase: egui::TouchPhase::Move,
                                delta: egui::vec2(0.0, -off / 2.0),
                                modifiers: Default::default(),
                            },
                        ],
                    );
                    for _ in 0..30 {
                        frame(&mut app, Vec::new());
                    }
                }
                let Some(chain) = rect_of(&ctx, &chat, &reply, "quote") else {
                    continue;
                };
                let viewport = messages_viewport(&app);
                if !viewport.contains_rect(chain) {
                    continue;
                }
                for i in 0..40 {
                    let events = if i == 0 {
                        vec![egui::Event::PointerMoved(chain.center())]
                    } else {
                        Vec::new()
                    };
                    frame(&mut app, events);
                }
                let widget =
                    crate::ui::conversation::bubble_id(&chat, &reply).with("chain-open-thread");
                let Some(tooltip) =
                    ctx.memory(|m| m.area_rect(egui::Tooltip::tooltip_id(widget, 0)))
                else {
                    failures.push(format!("{reply} at {offset} in {size:?}: no tooltip"));
                    continue;
                };
                checked += 1;
                for row in &app.conversations[&chat].messages {
                    if let Some(bubble) = rect_of(&ctx, &chat, &row.id, "rect")
                        && bubble.intersects(viewport)
                        && tooltip.intersects(bubble)
                    {
                        failures.push(format!(
                            "{reply}'s chain {chain:?} {offset} below the top in {size:?}: \
                             the tooltip {tooltip:?} covers {} {bubble:?}",
                            row.id
                        ));
                    }
                }
                frame(&mut app, vec![egui::Event::PointerMoved(at)]);
            }
        }
    }
    assert!(checked >= 6, "too few tooltips: {checked}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
