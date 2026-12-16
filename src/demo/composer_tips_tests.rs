//! Hover tooltips on the composer stay off where the user types: the reply
//! line's ("Replying to ...", the whole quoted message) and the edit line's
//! ("Editing message: ...") open above the line, over the transcript the
//! line refers to, never over the text field or the composer's buttons
//! (owner's report, 2026-12-16: the reply line's tooltip covered four lines
//! of the field). Synthetic content only.

use super::tests::{app, frame_labels_sized, messages_viewport};
use super::*;
use crate::ui::conversation::{composer_pill_id, composer_tools_id, edit_strip_id, reply_strip_id};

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

fn recorded(ctx: &egui::Context, id: egui::Id, what: &str) -> egui::Rect {
    ctx.data(|d| d.get_temp::<egui::Rect>(id))
        .unwrap_or_else(|| panic!("{what} is drawn"))
}

/// Rests the pointer on `at` long enough for the tooltip delay and returns
/// the one tooltip then shown.
fn rest_on(app: &mut App, ctx: &egui::Context, at: egui::Pos2) -> egui::Rect {
    for i in 0..40 {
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

/// Hovering the composer's top line (reply or edit) opens its tooltip above
/// the line: off the text field, the line's own cancel cross and the row of
/// buttons, and inside the window.
fn assert_top_line_tip_clear(page: &str, strip: egui::Id) {
    let _clock = super::tests::connector_clock();
    let (mut app, ctx) = page_app(page);
    let line = recorded(&ctx, strip, "the composer's top line");
    let pill = recorded(&ctx, composer_pill_id(), "the composer");
    let tools = recorded(&ctx, composer_tools_id(), "the composer's buttons");
    // Everything in the composer under the top line: the field, then the
    // buttons.
    let field = egui::Rect::from_min_max(
        egui::pos2(pill.left(), line.bottom()),
        egui::pos2(pill.right(), tools.top()),
    );
    // On the quoted text, clear of the cancel cross at the line's end.
    let tooltip = rest_on(
        &mut app,
        &ctx,
        egui::pos2(line.left() + 80.0, line.center().y),
    );
    assert!(
        !tooltip.intersects(field),
        "{page}: the top line's tooltip {tooltip:?} covers the text field {field:?}"
    );
    assert!(
        !tooltip.intersects(tools),
        "{page}: the top line's tooltip {tooltip:?} covers the composer's buttons {tools:?}"
    );
    assert!(
        tooltip.bottom() <= line.top(),
        "{page}: the top line's tooltip {tooltip:?} opens above the line {line:?}"
    );
    let viewport = messages_viewport(&app);
    assert!(
        viewport.contains_rect(tooltip),
        "{page}: the top line's tooltip {tooltip:?} stays over the transcript {viewport:?}"
    );
    // Wrapped at egui's tooltip width, as the transcript's tooltips are.
    let wrap = ctx.global_style().spacing.tooltip_width;
    assert!(
        tooltip.width() <= wrap + 40.0,
        "{page}: the top line's tooltip {tooltip:?} wraps at the tooltip width {wrap}"
    );
}

/// The owner's case: a reply to a long incoming group message.
#[test]
fn the_reply_line_tooltip_stays_off_the_text_field() {
    for page in ["reply-long", "reply-long,light"] {
        assert_top_line_tip_clear(page, reply_strip_id());
    }
}

/// A short quote, whose tooltip is one line.
#[test]
fn a_short_reply_line_tooltip_stays_off_the_text_field() {
    assert_top_line_tip_clear("reply-group", reply_strip_id());
}

/// Editing a sent message: the edit line's tooltip.
#[test]
fn the_edit_line_tooltip_stays_off_the_text_field() {
    assert_top_line_tip_clear("edit-group", edit_strip_id());
}

/// Rests the pointer at each of `points` in turn and returns every tooltip
/// shown, with where the pointer was.
fn sweep(
    app: &mut App,
    ctx: &egui::Context,
    points: &[egui::Pos2],
) -> Vec<(egui::Pos2, egui::Rect)> {
    let mut seen = Vec::new();
    for &at in points {
        for i in 0..40 {
            let events = if i == 0 {
                vec![egui::Event::PointerMoved(at)]
            } else {
                Vec::new()
            };
            frame_labels_sized(app, ctx, WINDOW, events);
        }
        seen.extend(tooltips(ctx).into_iter().map(|tip| (at, tip)));
        // Away again, so the next control starts from no tooltip.
        frame_labels_sized(app, ctx, WINDOW, vec![egui::Event::PointerGone]);
        for _ in 0..10 {
            frame_labels_sized(app, ctx, WINDOW, Vec::new());
        }
    }
    seen
}

/// The composer's other controls: the top line's cancel cross and every
/// button in the row under the field (Attach, Emoji, More, Send options,
/// the microphone or Send). Each tooltip opens above the composer, off the
/// field and the buttons, as the top line's does; on main they opened over
/// the field.
#[test]
fn no_composer_control_tooltip_covers_the_text_field() {
    let _clock = super::tests::connector_clock();
    // Empty (the microphone) and with a draft (Send).
    for draft in ["", "Synthetic draft about the walk"] {
        let (mut app, ctx) = page_app("reply-long");
        app.composer = draft.to_owned();
        for _ in 0..8 {
            frame_labels_sized(&mut app, &ctx, WINDOW, Vec::new());
        }
        let line = recorded(&ctx, reply_strip_id(), "the reply line");
        let pill = recorded(&ctx, composer_pill_id(), "the composer");
        let tools = recorded(&ctx, composer_tools_id(), "the composer's buttons");
        let field = egui::Rect::from_min_max(
            egui::pos2(pill.left(), line.bottom()),
            egui::pos2(pill.right(), tools.top()),
        );
        let mut points: Vec<egui::Pos2> = (0..)
            .map(|step| tools.left() + 6.0 + step as f32 * 12.0)
            .take_while(|x| *x < tools.right())
            .map(|x| egui::pos2(x, tools.center().y))
            .collect();
        // The cancel cross, centred over the row's last control.
        points.push(egui::pos2(line.right() - 22.0, line.center().y));
        let seen = sweep(&mut app, &ctx, &points);
        assert!(
            seen.len() >= 6,
            "{draft:?}: the cross and the buttons show tooltips: {seen:?}"
        );
        for (at, tooltip) in seen {
            assert!(
                !tooltip.intersects(field),
                "{draft:?}: the tooltip {tooltip:?} of the control at {at:?} covers the text field {field:?}"
            );
            assert!(
                !tooltip.intersects(tools),
                "{draft:?}: the tooltip {tooltip:?} of the control at {at:?} covers the buttons {tools:?}"
            );
            assert!(
                tooltip.bottom() <= pill.top(),
                "{draft:?}: the tooltip {tooltip:?} of the control at {at:?} opens above the composer {pill:?}"
            );
        }
    }
}
