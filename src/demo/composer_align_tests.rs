//! The composer lines up with the message column, and nothing at the
//! column's or the composer's right end is cut off. The composer's rounded
//! field starts where an incoming bubble's tail reaches and ends where an
//! outgoing bubble's tail reaches, the outermost edge of the column: a
//! bubble without a tail keeps its body on the column's body edge, a tail's
//! width inside. Every bubble footer (time and ticks) lies inside the
//! transcript's visible area, and every composer control inside the
//! composer's field and the window, at every width down to the narrowest
//! window, with or without a scroll bar, and with the chat list at its
//! default width or dragged as wide as it goes. Synthetic content only.

use super::tests::app;
use super::*;
use crate::ui::conversation::{bubble_id, composer_pill_id, composer_tools_id, footer_id};
use crate::ui::widgets::{Side, TAIL_WIDTH};

/// How far two edges may differ and still line up.
const SLACK: f32 = 0.5;

/// Window widths: wide, medium, the narrowest that keeps the chat list
/// beside the chat (the narrowest chat), and the narrowest window `main`
/// allows, where the chat takes the whole window.
const WIDTHS: [f32; 4] = [1180.0, 760.0, crate::ui::NARROW_WIDTH, 400.0];

/// A window short enough that the transcript scrolls (a scroll bar), and
/// one tall enough that it all fits (none).
const SCROLLING: f32 = 640.0;
const FITTING: f32 = 6000.0;

/// The skins: WhatsApp's dark and light, and Messages.
const SKINS: [&str; 3] = ["photos", "photos,light", "photos,messages"];

/// The chat list's width: the default, and as wide as a drag takes it.
const LISTS: [Option<f32>; 2] = [None, Some(520.0)];

/// The rows added after the photo sample, oldest first: single-message runs
/// from alternating sides, each one with a tail and its own footer. Ours
/// end in a large captionless picture, right above the composer.
const ROWS: [(&str, bool); 4] = [
    ("align-in-text", false),
    ("align-out-text", true),
    ("align-in-text-2", false),
    ("align-out-picture", true),
];

/// The photo sample with `ROWS` after it, in `flags` (a skin), the chat
/// list `list` wide when given.
fn sample(flags: &str, list: Option<f32>) -> App {
    let mut app = app();
    apply_flags(&mut app, Some(flags));
    if let Some(list) = list {
        app.settings.sidebar_width = list;
    }
    let chat = SAMPLES[0].id;
    let now = crate::util::now();
    let dir = app.dirs.media_cache_dir();
    let wide = stock::save_photo(&dir, stock::DUSK);
    let rows = &mut app.conversations.get_mut(chat).unwrap().messages;
    for (index, (id, from_me)) in ROWS.into_iter().enumerate() {
        let content = if id == "align-out-picture" {
            let mut media = media(
                "image/jpeg",
                stock::DUSK.bytes.len() as u64,
                Some(stock::DUSK.width),
                Some(stock::DUSK.height),
            );
            media.path = Some(wide.clone());
            Content::Image {
                motion: None,
                caption: None,
                media,
            }
        } else if from_me {
            Content::text("Synthetic reply about the shared calendar")
        } else {
            Content::text("Synthetic note about the summer rota")
        };
        let mut row = message(chat, id, from_me, now - 60 + index as i64 * 10, content);
        if from_me {
            row.status = Delivery::Read;
        }
        rows.push(row);
    }
    app.scroll_to_bottom = true;
    app
}

/// Lays out frames of a `size` window until the transcript has settled at
/// its bottom.
fn settle(app: &mut App, ctx: &egui::Context, size: egui::Vec2) {
    for _ in 0..8 {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.background_frame(&ctx);
                app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
    }
}

fn rect(ctx: &egui::Context, id: egui::Id) -> Option<egui::Rect> {
    ctx.data(|data| data.get_temp::<egui::Rect>(id))
}

fn inside(outer: egui::Rect, inner: egui::Rect) -> bool {
    outer.expand(SLACK).contains_rect(inner)
}

/// Runs `check` in each skin, at each width, with and without a scroll
/// bar, beside each list width, and fails with every problem it reports,
/// in every layout at once.
fn each_layout(mut check: impl FnMut(&egui::Context, &mut Vec<String>)) {
    let chat: crate::model::ChatId = SAMPLES[0].id.into();
    let mut problems = Vec::new();
    for (flags, list, width, height) in SKINS.into_iter().flat_map(|flags| {
        LISTS.into_iter().flat_map(move |list| {
            WIDTHS.into_iter().flat_map(move |width| {
                [SCROLLING, FITTING].map(move |height| (flags, list, width, height))
            })
        })
    }) {
        let mut app = sample(flags, list);
        let ctx = egui::Context::default();
        app.attach(&ctx);
        settle(&mut app, &ctx, egui::vec2(width, height));
        let (offset, _) = ctx
            .data(|data| {
                data.get_temp::<(f32, f32)>(crate::ui::conversation::scroll_metrics_id(&chat))
            })
            .expect("the transcript was laid out");
        let mut found = Vec::new();
        if (offset > 0.0) != (height == SCROLLING) {
            found.push(format!(
                "the transcript scrolls only in the short window (offset {offset})"
            ));
        }
        check(&ctx, &mut found);
        problems.extend(
            found
                .into_iter()
                .map(|problem| format!("{flags} {width}x{height}, list {list:?}: {problem}")),
        );
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// The composer's field ends where an outgoing bubble's tail does and
/// starts where an incoming one's does, text and picture alike.
#[test]
fn the_composer_lines_up_with_the_outermost_edges_of_the_bubbles() {
    let chat = SAMPLES[0].id;
    each_layout(|ctx, problems| {
        let pill = rect(ctx, composer_pill_id()).expect("the composer was drawn");
        for (id, from_me) in ROWS {
            let bubble = bubble_id(chat, id);
            let body = rect(ctx, bubble.with("rect")).expect("the bubble was drawn");
            let painted = rect(ctx, bubble.with("painted-rect")).expect("the bubble was painted");
            let tail = ctx
                .data(|data| data.get_temp::<Option<Side>>(bubble.with("tail")))
                .flatten();
            // The outermost edge: the tail's tip, or a tailless body a
            // tail's width inside it.
            let (edge, column) = if from_me {
                let edge = if tail == Some(Side::Right) {
                    painted.right()
                } else {
                    body.right() + TAIL_WIDTH
                };
                (edge, pill.right())
            } else {
                let edge = if tail == Some(Side::Left) {
                    painted.left()
                } else {
                    body.left() - TAIL_WIDTH
                };
                (edge, pill.left())
            };
            if (edge - column).abs() > SLACK {
                problems.push(format!(
                    "{id}: the bubble's outer edge {edge} is not the composer's {column} \
                     (body {body:?}, tail {tail:?}, composer {pill:?})"
                ));
            }
        }
    });
}

/// The time and ticks under or on each bubble lie wholly inside the
/// transcript's visible area and the window.
#[test]
fn every_bubble_footer_lies_inside_the_visible_transcript() {
    let chat = SAMPLES[0].id;
    each_layout(|ctx, problems| {
        let viewport = ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("message-actions-viewport")))
            .expect("the transcript was drawn");
        let window = ctx.content_rect();
        for (id, from_me) in ROWS {
            let Some(footer) = rect(ctx, footer_id(chat, id)) else {
                problems.push(format!("{id}: no footer was drawn"));
                continue;
            };
            if from_me && footer.width() <= 19.0 {
                problems.push(format!(
                    "{id}: our footer {footer:?} holds both the time and the ticks"
                ));
            }
            if !(inside(viewport, footer) && inside(window, footer)) {
                problems.push(format!(
                    "{id}: the footer {footer:?} is cut off by the transcript {viewport:?} \
                     or the window {window:?}"
                ));
            }
        }
    });
}

/// Every control in the composer's row lies wholly inside its field and the
/// window: nothing at its right end (More, the microphone) is cut off.
#[test]
fn every_composer_control_lies_inside_the_composer_and_the_window() {
    each_layout(|ctx, problems| {
        let pill = rect(ctx, composer_pill_id()).expect("the composer was drawn");
        let row = rect(ctx, composer_tools_id()).expect("the composer's controls were drawn");
        let window = ctx.content_rect();
        if !inside(window, pill) {
            problems.push(format!(
                "the composer {pill:?} is cut off by the window {window:?}"
            ));
        }
        // The row's clickable controls: as tall as the row, beside the
        // composer's start, the chat list's controls left out.
        let controls: Vec<egui::Rect> = ctx.viewport(|viewport| {
            viewport
                .prev_pass
                .widgets
                .layers()
                .flat_map(|(_, widgets)| widgets.iter())
                .filter(|widget| {
                    widget.sense.senses_click()
                        && widget.rect.is_positive()
                        && widget.rect.center().x > pill.left()
                        && widget.rect.width() < row.width() / 2.0
                        && (row.top()..=row.bottom()).contains(&widget.rect.center().y)
                })
                .map(|widget| widget.rect)
                .collect()
        });
        if controls.len() < 4 {
            problems.push(format!(
                "only {} of the row's controls were found: {controls:?}",
                controls.len()
            ));
        }
        for control in controls {
            if !(inside(pill, control) && inside(window, control)) {
                problems.push(format!(
                    "the control {control:?} is cut off by the composer {pill:?} or the \
                     window {window:?}"
                ));
            }
        }
    });
}
