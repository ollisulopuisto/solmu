//! One exact-reply tail and hit target. No timeline or sender-run inference.
use egui::{Color32, Painter, Rect, Stroke, pos2, vec2};

pub fn geometry(body: Rect, own: bool) -> Rect {
    let x = if own {
        body.right()
    } else {
        body.left() - super::widgets::TAIL_WIDTH
    };
    Rect::from_min_size(
        pos2(x, body.top()),
        vec2(super::widgets::TAIL_WIDTH, super::widgets::TAIL_HEIGHT),
    )
}

pub const SLOT_HEIGHT: f32 = 48.0;

/// The chain target above a reply, centred over the tip of its tail, where
/// a drawn line lands: the icon hangs there with nothing beside it. It is
/// separate from the filled tail and never covers its message.
pub fn chain_geometry(body: Rect, own: bool) -> Rect {
    let x = tail_tip(body, own).x;
    Rect::from_min_size(pos2(x - 15.0, body.top() - 36.0), vec2(30.0, 30.0))
}

/// An album tile's chain: albums have no filled tail and tiles stand only
/// 3 pt apart, so the chain stays inside its own tile's column.
pub fn album_chain_geometry(body: Rect, own: bool) -> Rect {
    let x = if own {
        body.right() - 30.0
    } else {
        body.left()
    };
    Rect::from_min_size(pos2(x, body.top() - 36.0), vec2(30.0, 30.0))
}

/// How far above and below its centre the drawn chain icon reaches, with a
/// hair of air: a drawn line stops this far from the icon's centre.
pub const CHAIN_ICON_HALF: f32 = 10.0;

/// Source handles point down from the right edge, opposite the incoming reply cue.
/// Kept inside the body's horizontal span so narrow chats need no new gutter.
pub fn source_chain_geometry(body: Rect) -> Rect {
    Rect::from_min_size(
        pos2(body.right() - 30.0, body.bottom() + 18.0),
        vec2(30.0, 30.0),
    )
}

/// Radius of the round badge that carries the chain on a source handle.
pub const SOURCE_BADGE_RADIUS: f32 = 10.0;

/// Badge centre inside the source target, lifted a little to leave room for
/// the chevron under it. Everything stays inside the target and its slot.
pub fn source_badge_centre(anchor: Rect) -> egui::Pos2 {
    let target = source_chain_geometry(anchor);
    pos2(target.center().x, target.center().y - 2.0)
}

/// The downward chevron's tip, still above the end of the 48 px slot.
pub fn source_chevron_tip(anchor: Rect) -> egui::Pos2 {
    let centre = source_badge_centre(anchor);
    pos2(centre.x, centre.y + SOURCE_BADGE_RADIUS + 5.0)
}

/// A dotted stem drops from the bubble into a round accent badge holding the
/// chain, with a small chevron pointing at the next message.
pub fn paint_source(painter: &Painter, anchor: Rect, badge: Color32, glyph: Color32) {
    let centre = source_badge_centre(anchor);
    let mut y = anchor.bottom() + 3.0;
    while y + 1.2 < centre.y - SOURCE_BADGE_RADIUS - 2.0 {
        painter.circle_filled(pos2(centre.x, y), 1.2, badge);
        y += 4.0;
    }
    painter.circle_filled(centre, SOURCE_BADGE_RADIUS, badge);
    paint_chain_scaled(painter, centre, glyph, 0.7, 1.4);
    let tip = source_chevron_tip(anchor);
    let stroke = Stroke::new(1.8, badge);
    painter.line_segment([pos2(tip.x - 4.0, tip.y - 3.0), tip], stroke);
    painter.line_segment([pos2(tip.x + 4.0, tip.y - 3.0), tip], stroke);
}

/// Albums connect straight to their own tile top, with no filled side tail.
pub fn album_connector(body: Rect, own: bool) -> [egui::Pos2; 2] {
    let chain = album_chain_geometry(body, own);
    [
        pos2(chain.center().x, chain.bottom()),
        pos2(chain.center().x, body.top()),
    ]
}

/// Paints a resting stub: solid line first, then fading dots.
fn paint_stub(painter: &Painter, stub: &Stub, ink: Color32) {
    painter.line_segment(stub.solid, Stroke::new(1.8, ink));
    for (at, strength) in &stub.dots {
        painter.circle_filled(*at, 1.2, ink.gamma_multiply(*strength));
    }
}

pub fn paint_resting_stub(painter: &Painter, body: Rect, own: bool, album: bool, ink: Color32) {
    let stub = if album {
        album_reply_stub(body, own)
    } else {
        reply_stub(body, own)
    };
    paint_stub(painter, &stub, ink);
}

pub fn paint_source_stub(painter: &Painter, body: Rect, ink: Color32) {
    paint_stub(painter, &source_stub(body), ink);
}

/// The chain icon in a reply's chain slot: two interlocking links. The
/// bubble renderer owns the filled tail; this adds no second one.
pub fn paint_chain_in(painter: &Painter, chain: Rect, ink: Color32) {
    paint_chain(painter, chain.center(), ink);
}

/// How far the parent-end chain icon pushes a drawn line's start out of the
/// source's right edge: a short solid piece, the icon, then the line.
pub const PARENT_ICON_REACH: f32 = 22.0;
/// The solid piece between the source's edge and the parent-end icon.
const PARENT_ICON_LEAD: f32 = 6.0;

/// The room a source needs between its right edge and the viewport's edge
/// for a drawn line (owner's decision, #636): the parent-end icon, the
/// router's clearance beyond it, and a rail held `EDGE_INSET` inside the
/// viewport. An own bubble's right margin is at least this wide.
pub const SOURCE_RAIL_ROOM: f32 =
    PARENT_ICON_REACH + crate::reply_router::CLEARANCE + crate::reply_router::EDGE_INSET;

/// Centre of the chain icon at a source's end of a drawn line: level with
/// its stub, just beyond its right edge.
pub fn parent_icon_centre(body: Rect) -> egui::Pos2 {
    let stub = source_stub(body);
    pos2(stub.solid[0].x + PARENT_ICON_REACH - 8.0, stub.solid[0].y)
}

/// The reply end's chain icon at the source's end of a drawn line, with the
/// short solid piece joining it to the source's edge.
pub fn paint_parent_icon(painter: &Painter, body: Rect, ink: Color32, line: Color32) {
    let centre = parent_icon_centre(body);
    let edge = source_stub(body).solid[0].x;
    painter.line_segment(
        [
            pos2(edge, centre.y),
            pos2(edge + PARENT_ICON_LEAD, centre.y),
        ],
        Stroke::new(1.8, line),
    );
    paint_chain(painter, centre, ink);
}

fn paint_chain(painter: &Painter, centre: egui::Pos2, ink: Color32) {
    paint_chain_scaled(painter, centre, ink.gamma_multiply(0.85), 1.0, 1.6);
}

fn paint_chain_scaled(painter: &Painter, centre: egui::Pos2, ink: Color32, scale: f32, width: f32) {
    let stroke = Stroke::new(width, ink);
    for offset in [-3.5, 3.5] {
        let link = Rect::from_center_size(
            centre + vec2(offset, -offset * 0.6) * scale,
            vec2(9.0, 13.0) * scale,
        );
        painter.rect_stroke(link, 4.0 * scale, stroke, egui::StrokeKind::Inside);
    }
}

/// Stable exact-source identity keeps keyboard focus and click dispatch on
/// the reply even when another reply is inserted before it.
pub fn interact(ui: &mut egui::Ui, rect: Rect, id: egui::Id) -> egui::Response {
    ui.interact(rect, id, egui::Sense::click())
}

/// A resting stub: a short solid line that turns into dots and fades out.
/// The same shape marks a reply (up from its tail) and a source (out of its
/// right edge); hover, not this, carries the link icon.
#[derive(Default, Clone, Debug)]
pub struct Stub {
    pub solid: [egui::Pos2; 2],
    pub dots: Vec<(egui::Pos2, f32)>,
}

/// Rises from the tip of a reply's tail, under its chain.
pub fn reply_stub(body: Rect, own: bool) -> Stub {
    rising_stub(chain_geometry(body, own).center().x, body.top())
}

/// Rises from the top edge of an album tile, under its chain.
pub fn album_reply_stub(body: Rect, own: bool) -> Stub {
    rising_stub(album_chain_geometry(body, own).center().x, body.top())
}

fn rising_stub(x: f32, top: f32) -> Stub {
    Stub {
        solid: [pos2(x, top), pos2(x, top - STUB_SOLID)],
        dots: stub_dots(|d| pos2(x, top - STUB_SOLID - d)),
    }
}

/// Leaves the right edge of a source, own or incoming, level with its
/// first line.
pub fn source_stub(body: Rect) -> Stub {
    // The router starts its line here too (`reply_router::STUB_DROP`).
    let y = (body.top() + 22.0).min(body.center().y);
    let edge = body.right();
    Stub {
        solid: [pos2(edge, y), pos2(edge + STUB_SOLID, y)],
        dots: stub_dots(|d| pos2(edge + STUB_SOLID + d, y)),
    }
}

/// The hover and click target of a source's stub: the stub plus a margin
/// that stays inside the margin it points into.
pub fn source_stub_target(body: Rect) -> Rect {
    let y = source_stub(body).solid[0].y;
    Rect::from_min_max(
        pos2(body.right() + 0.5, y - 10.0),
        pos2(body.right() + 24.0, y + 10.0),
    )
}

/// The tip of a reply's tail: where a drawn line lands (the sketch's end
/// point), at the top of the bubble, one tail width outside its edge.
pub fn tail_tip(body: Rect, own: bool) -> egui::Pos2 {
    let tail = geometry(body, own);
    pos2(if own { tail.right() } else { tail.left() }, tail.top())
}

/// Length of the solid piece before the dots start.
const STUB_SOLID: f32 = 8.0;

/// Four dots, 3.5 px apart, each fainter than the one before. `at` maps the
/// distance from the end of the solid piece to a position.
fn stub_dots(at: impl Fn(f32) -> egui::Pos2) -> Vec<(egui::Pos2, f32)> {
    (0..4)
        .map(|i| (at(3.0 + 3.5 * i as f32), 0.85 - 0.2 * i as f32))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fades(stub: &Stub) -> bool {
        !stub.dots.is_empty()
            && stub.dots.iter().all(|d| d.1 > 0.0 && d.1 < 1.0)
            && stub.dots.windows(2).all(|pair| pair[0].1 > pair[1].1)
    }

    #[test]
    fn reply_stub_is_a_solid_line_that_turns_into_fading_dots_going_up() {
        let body = Rect::from_min_size(pos2(80., 100.), vec2(180., 100.));
        for own in [false, true] {
            let stub = reply_stub(body, own);
            let x = chain_geometry(body, own).center().x;
            assert_eq!(stub.solid[0], pos2(x, body.top()));
            assert!(stub.solid[1].y <= body.top() - 6.0, "a visible solid piece");
            assert_eq!(stub.solid[1].x, x);
            assert!(fades(&stub), "dots must fade out");
            let mut y = stub.solid[1].y;
            for (dot, _) in &stub.dots {
                assert_eq!(dot.x, x);
                assert!(dot.y < y, "dots continue upward, never back into the line");
                y = dot.y;
            }
            assert!(
                body.top() - y <= 40.0,
                "stays inside the 36 px slot plus a margin"
            );
        }
    }

    #[test]
    fn source_stub_leaves_the_right_edge_and_fits_the_pane_margin() {
        for width in [40.0, 180.0] {
            let body = Rect::from_min_size(pos2(80., 100.), vec2(width, 100.));
            let stub = source_stub(body);
            assert_eq!(stub.solid[0].x, body.right());
            assert!(
                stub.solid[1].x >= body.right() + 6.0,
                "a visible solid piece"
            );
            assert_eq!(stub.solid[0].y, stub.solid[1].y);
            let y = stub.solid[0].y;
            assert!(
                y >= body.top() + 12.0 && y <= body.top() + 32.0,
                "level with the first line"
            );
            assert!(fades(&stub), "dots must fade out");
            let mut x = stub.solid[1].x;
            for (dot, _) in &stub.dots {
                assert_eq!(dot.y, y);
                assert!(dot.x > x, "dots continue outward");
                x = dot.x;
            }
            assert!(
                x - body.right() <= 24.0,
                "fits the right margin of the pane"
            );
        }
    }
    #[test]
    fn source_stub_target_covers_the_whole_stub_and_stays_outside_the_body() {
        for width in [40.0, 180.0] {
            let body = Rect::from_min_size(pos2(80., 100.), vec2(width, 100.));
            let target = source_stub_target(body);
            let stub = source_stub(body);
            assert!(target.contains(stub.solid[0] + vec2(1.0, 0.0)));
            assert!(target.contains(stub.solid[1]));
            for (dot, _) in &stub.dots {
                assert!(target.contains(*dot), "dot {dot:?} outside {target:?}");
            }
            assert!(!target.intersects(body));
            assert!(target.height() >= 16.0, "a hand-sized target");
            assert!(
                target.right() - body.right() <= 28.0,
                "fits the pane margin"
            );
        }
    }

    /// Owner's decision (#636): a source's stub, icon and line leave its
    /// right edge whether it is one's own or incoming, toward the right
    /// rail, and the margin an own bubble keeps holds the icon and the rail.
    #[test]
    fn a_sources_stub_and_icon_leave_its_right_edge_within_the_rail_room() {
        let body = Rect::from_min_size(pos2(300., 100.), vec2(180., 100.));
        let stub = source_stub(body);
        assert_eq!(stub.solid[0].x, body.right());
        assert!(stub.solid[1].x > body.right());
        let target = source_stub_target(body);
        assert!(!target.intersects(body));
        assert!(
            target.left() >= body.right(),
            "the target is right of the body"
        );
        assert!(target.contains(stub.solid[1]));
        let icon = parent_icon_centre(body);
        assert!(icon.x > body.right() && icon.x < body.right() + PARENT_ICON_REACH);
        assert!(
            target.contains(icon),
            "the icon sits inside the stub's target"
        );
        // The icon's far side, the router's clearance, then a rail held
        // EDGE_INSET from the viewport's edge.
        assert_eq!(
            SOURCE_RAIL_ROOM,
            PARENT_ICON_REACH + crate::reply_router::CLEARANCE + crate::reply_router::EDGE_INSET
        );
        assert!(target.right() - body.right() < SOURCE_RAIL_ROOM - crate::reply_router::EDGE_INSET);
    }

    /// Owner (#709): the line aligns with the stub. The reply end's chain
    /// icon hangs over the reply's resting stub, which rises from the top
    /// edge 15 pt inside the corner on the tail's side, not over the tip.
    #[test]
    fn the_reply_end_icon_hangs_over_the_resting_stub() {
        let body = Rect::from_min_size(pos2(300., 100.), vec2(180., 100.));
        for (own, x) in [(false, body.left() + 15.0), (true, body.right() - 15.0)] {
            let chain = chain_geometry(body, own);
            assert_eq!(chain.center().x, x, "own: {own}");
            assert!(chain.bottom() < body.top(), "above the bubble (own: {own})");
            let stub = reply_stub(body, own);
            assert_eq!(
                stub.solid[0],
                pos2(x, body.top()),
                "the resting stub rises from the top edge under the icon (own: {own})"
            );
        }
    }

    #[test]
    fn the_tail_tip_is_where_the_tail_ends_outside_the_top_corner() {
        let body = Rect::from_min_size(pos2(300., 100.), vec2(180., 100.));
        assert_eq!(tail_tip(body, true), pos2(body.right() + 8.0, body.top()));
        assert_eq!(tail_tip(body, false), pos2(body.left() - 8.0, body.top()));
    }

    #[test]
    fn source_handle_points_down_at_right_without_covering_body_or_next_row() {
        for width in [40.0, 180.0] {
            let body = Rect::from_min_size(pos2(80., 100.), vec2(width, 100.));
            let source = source_chain_geometry(body);
            assert_eq!(source.right(), body.right());
            assert!(source.left() >= body.left());
            assert!(source.top() > body.bottom());
            assert!(source.bottom() <= body.bottom() + SLOT_HEIGHT);
            assert!(!source.intersects(body));
            assert!(!source.intersects(chain_geometry(body, false)));
        }
    }

    #[test]
    fn source_badge_and_chevron_stay_in_target_and_slot() {
        for width in [40.0, 180.0] {
            let body = Rect::from_min_size(pos2(80., 100.), vec2(width, 100.));
            let target = source_chain_geometry(body);
            let centre = source_badge_centre(body);
            let badge = Rect::from_center_size(centre, vec2(2.0, 2.0) * SOURCE_BADGE_RADIUS);
            assert!(target.contains_rect(badge));
            assert!(
                badge.top() > body.bottom() + 8.0,
                "room for the dotted stem"
            );
            let tip = source_chevron_tip(body);
            assert!(tip.y > badge.bottom());
            assert!(tip.y <= body.bottom() + SLOT_HEIGHT);
            assert_eq!(centre.x, target.center().x);
        }
    }
    #[test]
    fn chain_is_above_and_disjoint_from_body_tail_and_album_sibling() {
        let body = Rect::from_min_size(pos2(80.0, 80.0), vec2(180.0, 132.0));
        for own in [false, true] {
            let chain = chain_geometry(body, own);
            let tail = geometry(body, own);
            assert_eq!(chain.bottom() + 6.0, tail.top());
            assert!(!chain.intersects(body));
            assert!(!chain.intersects(tail));
            let sibling = body.translate(vec2(0.0, 66.0));
            assert!(!chain_geometry(sibling, own).shrink(0.01).intersects(tail));
            assert!(!geometry(sibling, own).intersects(chain));
        }
    }
    #[test]
    fn album_row_slot_keeps_later_chain_out_of_previous_media() {
        let body = Rect::from_min_size(pos2(80., 80.), vec2(180., 132.));
        let next = body.translate(vec2(0., body.height() + SLOT_HEIGHT + 3.));
        for own in [false, true] {
            assert!(!album_chain_geometry(next, own).intersects(body));
            assert!(!album_chain_geometry(body, own).intersects(next));
        }
    }
    #[test]
    fn same_row_album_chains_use_separate_tile_columns_not_vertical_offsets() {
        let first = Rect::from_min_size(pos2(80., 80.), vec2(180., 132.));
        let second = first.translate(vec2(first.width() + 3., 0.));
        for own in [false, true] {
            for chain in [
                album_chain_geometry(first, own),
                album_chain_geometry(second, own),
            ] {
                assert!(!chain.intersects(first));
                assert!(!chain.intersects(second));
            }
            assert!(
                !album_chain_geometry(first, own).intersects(album_chain_geometry(second, own))
            );
        }
    }
    #[test]
    fn album_connector_never_enters_neighbour_media_or_side_gap() {
        let first = Rect::from_min_size(pos2(80., 80.), vec2(180., 132.));
        let second = first.translate(vec2(first.width() + 3., 0.));
        for own in [false, true] {
            for (body, neighbour) in [(first, second), (second, first)] {
                let [start, end] = album_connector(body, own);
                assert_eq!(start.x, end.x);
                assert_eq!(end.y, body.top());
                assert!(start.x >= body.left() && start.x <= body.right());
                assert!(!Rect::from_two_pos(start, end).intersects(neighbour));
            }
        }
    }
    #[test]
    fn each_tail_is_outside_its_own_body_and_mirrors_without_reflow() {
        let body = Rect::from_min_size(pos2(80.0, 50.0), vec2(180.0, 80.0));
        for own in [false, true] {
            let target = geometry(body, own);
            assert!(!target.shrink(0.01).intersects(body));
            assert_eq!(target.top(), body.top());
            assert_eq!(
                target.size(),
                vec2(
                    super::super::widgets::TAIL_WIDTH,
                    super::super::widgets::TAIL_HEIGHT
                )
            );
        }
    }
    #[test]
    fn chain_paint_does_not_add_a_second_filled_tail() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_chain_in(
                ui.painter(),
                chain_geometry(
                    Rect::from_min_size(pos2(80.0, 80.0), vec2(180.0, 80.0)),
                    true,
                ),
                Color32::WHITE,
            );
        });
        output.textures_delta.clear();
        assert!(
            !output
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Path(_))),
            "regular bubble renderer owns the filled tail, chain painter must not add its old polygon"
        );
    }
    #[test]
    fn pointer_and_keyboard_keep_each_reply_target_independent() {
        let ctx = egui::Context::default();
        let ids = [
            egui::Id::new(("reply-a", "original-one")),
            egui::Id::new(("reply-b", "original-one")),
            egui::Id::new(("reply-c", "original-two")),
        ];
        let mut clicked = Vec::new();
        let mut frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(500.0, 400.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    for (i, id) in ids.iter().enumerate() {
                        let body = Rect::from_min_size(
                            pos2(50.0, 50.0 + i as f32 * 110.0),
                            vec2(200.0, 60.0),
                        );
                        // Register an earlier broad body hit area, as the app does.
                        ui.interact(body, id.with("body"), egui::Sense::click());
                        if interact(ui, chain_geometry(body, true), *id).clicked() {
                            clicked.push(i);
                        }
                    }
                },
            );
            output.textures_delta.clear();
        };
        frame(vec![]);
        for index in 0..3 {
            let body =
                Rect::from_min_size(pos2(50.0, 50.0 + index as f32 * 110.0), vec2(200.0, 60.0));
            let pos = chain_geometry(body, true).center();
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        ctx.memory_mut(|m| m.request_focus(ids[1]));
        frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_eq!(clicked, vec![0, 1, 2, 1]);
    }
}
