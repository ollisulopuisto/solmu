//! Hover tooltips in the transcript open off the bubbles: the source
//! stub's, the hover grid's Reply, Star and React buttons' and the
//! reaction chips'. Like the chain icon's (#741), none may cover a bubble
//! the user is reading, and each stays inside the conversation.

use super::tests::{app, frame_labels_sized, messages_viewport, rect_of};
use super::*;

const WINDOW: egui::Vec2 = egui::vec2(1180.0, 780.0);

/// The rects of the tooltips shown in the last frame.
fn tooltips(ctx: &egui::Context) -> Vec<egui::Rect> {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order == egui::Order::Tooltip)
            .filter_map(|layer| m.area_rect(layer.id))
            .collect()
    })
}

/// The demo's `page` in the window, settled.
fn page_app(page: &str) -> (App, egui::Context) {
    let mut app = app();
    apply_flags(&mut app, Some(page));
    let ctx = egui::Context::default();
    app.attach(&ctx);
    for _ in 0..8 {
        frame_labels_sized(&mut app, &ctx, WINDOW, Vec::new());
    }
    (app, ctx)
}

/// Every bubble of the open chat in view.
fn bubbles(app: &App, ctx: &egui::Context) -> Vec<(String, egui::Rect)> {
    let chat = app.open_chat.clone().unwrap();
    let viewport = messages_viewport(app);
    app.conversations[&chat]
        .messages
        .iter()
        .filter_map(|row| Some((row.id.clone(), rect_of(ctx, &chat, &row.id, "rect")?)))
        .filter(|(_, rect)| rect.intersects(viewport))
        .collect()
}

/// Rests the pointer on `at` for `frames` frames (40 outlast the tooltip
/// delay) and returns the one tooltip then shown.
fn rest_on(app: &mut App, ctx: &egui::Context, at: egui::Pos2, frames: usize) -> egui::Rect {
    for i in 0..frames {
        let events = if i == 0 {
            vec![egui::Event::PointerMoved(at)]
        } else {
            Vec::new()
        };
        frame_labels_sized(app, ctx, WINDOW, events);
    }
    let shown = tooltips(ctx);
    assert_eq!(shown.len(), 1, "one tooltip shows at {at:?}: {shown:?}");
    shown[0]
}

fn assert_clear(app: &App, ctx: &egui::Context, tooltip: egui::Rect, what: &str) {
    for (id, bubble) in bubbles(app, ctx) {
        assert!(
            !tooltip.intersects(bubble),
            "the {what} tooltip {tooltip:?} covers bubble {id} {bubble:?}"
        );
    }
    let viewport = messages_viewport(app);
    assert!(
        viewport.contains_rect(tooltip),
        "the {what} tooltip {tooltip:?} stays in the conversation {viewport:?}"
    );
}

/// Hovering a source's stub ("Open thread") shows its tooltip off every
/// bubble: own and incoming sources.
#[test]
fn the_source_stub_tooltip_covers_no_bubble() {
    let _clock = super::tests::connector_clock();
    for own in [true, false] {
        // An own original replied to by the other side, or theirs by you.
        let (mut app, ctx) = page_app(if own {
            "regular-tail-incoming"
        } else {
            "regular-tail-outgoing"
        });
        let chat = app.open_chat.clone().unwrap();
        let viewport = messages_viewport(&app);
        let source = app.conversations[&chat]
            .messages
            .iter()
            .filter(|row| row.from_me == own)
            .find_map(|row| {
                let stub = rect_of(&ctx, &chat, &row.id, "source-stub")?;
                viewport
                    .shrink2(egui::vec2(0.0, 40.0))
                    .contains_rect(stub)
                    .then(|| (row.id.clone(), stub))
            });
        let Some((source, stub)) = source else {
            panic!(
                "an {} source with a stub in view",
                if own { "own" } else { "incoming" }
            );
        };
        let tooltip = rest_on(&mut app, &ctx, stub.center(), 40);
        assert_clear(
            &app,
            &ctx,
            tooltip,
            &format!(
                "source stub ({} source {source})",
                if own { "own" } else { "incoming" }
            ),
        );
    }
}

/// Hovering a reaction chip under a bubble shows who reacted off every
/// bubble, the one the chip belongs to included.
#[test]
fn a_reaction_chip_tooltip_covers_no_bubble() {
    let _clock = super::tests::connector_clock();
    let (mut app, ctx) = page_app("reaction-clearance");
    let chat = app.open_chat.clone().unwrap();
    let viewport = messages_viewport(&app);
    let chips: Vec<(String, egui::Rect)> = app.conversations[&chat]
        .messages
        .iter()
        .flat_map(|row| {
            row.reactions
                .iter()
                .filter_map(|reaction| {
                    let rect = ctx.data(|d| {
                        d.get_temp::<egui::Rect>(
                            crate::ui::conversation::bubble_id(&chat, &row.id)
                                .with(("reaction", &reaction.emoji)),
                        )
                    })?;
                    Some((row.id.clone(), rect))
                })
                .collect::<Vec<_>>()
        })
        .filter(|(_, rect)| viewport.shrink(40.0).contains_rect(*rect))
        .collect();
    assert!(!chips.is_empty(), "a reaction chip in view");
    for (row, chip) in chips {
        let tooltip = rest_on(&mut app, &ctx, chip.center(), 40);
        assert_clear(&app, &ctx, tooltip, &format!("reaction chip of {row}"));
        // Away again, so the next chip starts from no tooltip.
        rest_on_nothing(&mut app, &ctx);
    }
}

fn rest_on_nothing(app: &mut App, ctx: &egui::Context) {
    frame_labels_sized(app, ctx, WINDOW, vec![egui::Event::PointerGone]);
    for _ in 0..20 {
        frame_labels_sized(app, ctx, WINDOW, Vec::new());
    }
}

/// The hover grid's Reply, Star and React buttons (actions 0, 1 and 2):
/// each one's tooltip covers no bubble and none of the grid's cells.
#[test]
fn the_hover_grid_button_tooltips_cover_no_bubble() {
    let _clock = super::tests::connector_clock();
    // Star first: its tooltip lies over the next bubble's text on main.
    for index in [1, 0, 2] {
        let (mut app, ctx) = page_app("hover-actions");
        let chat = app.open_chat.clone().unwrap();
        let target = "hover-actions-target";
        let bubble = rect_of(&ctx, &chat, target, "rect").expect("the target bubble");
        frame_labels_sized(
            &mut app,
            &ctx,
            WINDOW,
            vec![egui::Event::PointerMoved(bubble.center())],
        );
        for _ in 0..30 {
            frame_labels_sized(&mut app, &ctx, WINDOW, Vec::new());
        }
        assert!(
            crate::ui::conversation::hover_grid_open(&ctx),
            "hovering the target opens its grid"
        );
        let button = crate::ui::conversation::bubble_id(&chat, target)
            .with("hover-actions")
            .with(("action", index));
        let rect = ctx
            .read_response(button)
            .map(|response| response.rect)
            .expect("the grid's button is drawn");
        let tooltip = rest_on(&mut app, &ctx, rect.center(), 40);
        assert!(
            crate::ui::conversation::hover_grid_open(&ctx),
            "the grid stays open under the pointer"
        );
        assert_clear(&app, &ctx, tooltip, &format!("grid button {index}"));
        // Nor does it cover the grid's other buttons, where the pointer
        // goes next.
        let area = crate::ui::conversation::bubble_id(&chat, target).with("hover-actions");
        let cells = (0..6).map(|cell| area.with(("emoji", cell))).chain(
            (0..3)
                .filter(|i| *i != index)
                .map(|i| area.with(("action", i))),
        );
        for cell in cells {
            let cell = ctx
                .read_response(cell)
                .map(|response| response.rect)
                .expect("the grid's cell is drawn");
            assert!(
                !tooltip.intersects(cell),
                "the grid button {index} tooltip {tooltip:?} covers the grid's cell {cell:?}"
            );
        }
    }
}
