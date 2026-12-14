//! One exact-reply tail and hit target. No timeline or sender-run inference.
use egui::{Color32, Painter, Rect, Stroke, pos2, vec2};

/// The bubble's filled tail beside its top corner. The bubble renderer
/// paints it; the tests here keep the chain and its stub clear of it.
#[cfg(test)]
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

/// The chain is separate from the filled tail and never covers its message.
pub fn chain_geometry(body: Rect, own: bool) -> Rect {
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

/// Albums connect straight to their own tile top, with no filled side tail.
pub fn album_connector(body: Rect, own: bool) -> [egui::Pos2; 2] {
    let chain = chain_geometry(body, own);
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

pub fn paint_resting_stub(painter: &Painter, body: Rect, own: bool, ink: Color32) {
    paint_stub(painter, &reply_stub(body, own), ink);
}

pub fn paint_source_stub(painter: &Painter, body: Rect, ink: Color32) {
    paint_stub(painter, &source_stub(body), ink);
}

pub fn paint(painter: &Painter, body: Rect, own: bool, ink: Color32) {
    // The bubble renderer owns the regular filled tail. Do not paint a
    // second, differently shaped extension here.
    // Two interlocking links above the tail, with their own exact-source target.
    let centre = chain_geometry(body, own).center();
    paint_chain(painter, centre, ink);
}

/// The chain icon in a reply's chain slot, for a line that arrives from the
/// parent's side while the pointer is not on the icon itself.
pub fn paint_chain_in(painter: &Painter, chain: Rect, ink: Color32) {
    paint_chain(painter, chain.center(), ink);
}

/// How far the parent-end chain icon pushes a drawn line's start out of the
/// source's right edge: a short solid piece, the icon, then the line.
pub const PARENT_ICON_REACH: f32 = 22.0;
/// The solid piece between the source's edge and the parent-end icon.
const PARENT_ICON_LEAD: f32 = 6.0;

/// Centre of the chain icon at a source's end of a drawn line: level with
/// its stub, just beyond its right edge. Beside an own bubble that is the
/// outer gutter, where its line then runs down (owner's pick for issue 3
/// on #709).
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
    let stroke = Stroke::new(1.6, ink.gamma_multiply(0.85));
    for offset in [-3.5, 3.5] {
        let link = Rect::from_center_size(centre + vec2(offset, -offset * 0.6), vec2(9.0, 13.0));
        painter.rect_stroke(link, 4.0, stroke, egui::StrokeKind::Inside);
    }
}

/// Room between the chain icon (or another widget) and its tooltip, and
/// between the tooltip and any bubble or the conversation's edge.
const TOOLTIP_GAP: f32 = 4.0;

/// Where the chain icon's tooltip of `size` goes: next to the icon on the
/// side away from the reply's text, inside `viewport` and clear of every
/// bubble in `bubbles` (the reply's own included) and of the icon itself.
/// egui would put it below and right of the pointer, over the reply.
///
/// Tried in order: in the slot above the reply, reaching over it (left of
/// an own reply's icon, right of an incoming one's), then the other way,
/// then above the icon; for a reply at the top of the conversation, where
/// that slot is out of view, beside the reply on its open side (left of an
/// own bubble, right of an incoming one), then under it. Each is pushed
/// back inside the viewport. When none is clear, the one that covers the
/// least bubble wins.
pub fn tooltip_rect(
    chain: Rect,
    body: Rect,
    own: bool,
    size: egui::Vec2,
    viewport: Rect,
    bubbles: &[Rect],
) -> Rect {
    let gap = TOOLTIP_GAP;
    // Horizontal spans: ending at the icon's inner side, starting at its
    // outer side, and lined up with the icon over or under it.
    let left_of = chain.left() - gap - size.x;
    let right_of = chain.right() + gap;
    let (first, second) = if own {
        (left_of, right_of)
    } else {
        (right_of, left_of)
    };
    let (over_inner, over_outer) = if own {
        (chain.right() - size.x, chain.left())
    } else {
        (chain.left(), chain.right() - size.x)
    };
    // Beside the reply, in the open space next to it.
    let open_side = if own {
        body.left() - gap - size.x
    } else {
        body.right() + gap
    };
    // Vertical spans beside the icon: level with its bottom (the reply's top
    // edge lies just below), then with its middle; above it: over its top.
    let beside = [chain.bottom() - size.y, chain.center().y - size.y / 2.0];
    let above = chain.top() - gap - size.y;
    let mut candidates = Vec::new();
    for x in [first, second] {
        for y in beside {
            candidates.push(pos2(x, y));
        }
    }
    for x in [over_inner, over_outer] {
        candidates.push(pos2(x, above));
    }
    for y in [body.top(), chain.top()] {
        candidates.push(pos2(open_side, y));
    }
    for x in [over_inner, over_outer] {
        candidates.push(pos2(x, body.bottom() + gap));
    }
    clear_spot(&candidates, size, viewport, bubbles, chain)
}

/// The first of `candidates` (a tooltip's top-left corners, in order of
/// preference), each pushed back inside `viewport`, whose tooltip of `size`
/// keeps clear of every bubble in `bubbles` and of `keep_off` (the widget
/// it belongs to). When none is clear, the one that covers the least wins.
pub fn clear_spot(
    candidates: &[egui::Pos2],
    size: egui::Vec2,
    viewport: Rect,
    bubbles: &[Rect],
    keep_off: Rect,
) -> Rect {
    let gap = TOOLTIP_GAP;
    let inside = viewport.shrink(gap);
    let fit = |at: egui::Pos2| {
        let max = (inside.max - size).max(inside.min);
        Rect::from_min_size(at.clamp(inside.min, max), size)
    };
    // How much bubble (and widget) a place covers, with the gap around it.
    let clear = |rect: &Rect| -> f32 {
        let room = rect.expand(gap);
        let own = rect.shrink(0.5);
        bubbles
            .iter()
            .filter(|bubble| room.intersects(**bubble))
            .map(|bubble| room.intersect(*bubble).area().max(1.0))
            .chain(
                own.intersects(keep_off)
                    .then(|| own.intersect(keep_off).area().max(1.0)),
            )
            .sum()
    };
    let candidates: Vec<Rect> = candidates.iter().copied().map(fit).collect();
    candidates
        .iter()
        .find(|rect| clear(rect) == 0.0)
        .or_else(|| {
            candidates
                .iter()
                .min_by(|a, b| clear(a).total_cmp(&clear(b)))
        })
        .copied()
        .unwrap_or_else(|| fit(keep_off.left_bottom()))
}

/// Where the tooltip of `size` for a widget at `anchor` goes, other than
/// the chain icon's: off every bubble in `bubbles` and off `keep_off` (the
/// widget, or the panel it sits in), inside `viewport`. `body` is the
/// bubble the widget belongs to and whether it is the user's own.
///
/// Tried in order: where egui puts a tooltip, under the widget, then
/// shifted to end at its right edge, then under the panel's either end;
/// the same above; beside it, right then left; beside its bubble on the
/// open side (right of an incoming bubble, left of an own one), level
/// with the widget, the bubble's top or its bottom; above and under the
/// bubble. See [`clear_spot`].
pub fn tooltip_beside(
    anchor: Rect,
    keep_off: Rect,
    body: Option<(Rect, bool)>,
    size: egui::Vec2,
    viewport: Rect,
    bubbles: &[Rect],
) -> Rect {
    let gap = TOOLTIP_GAP;
    let xs = [
        anchor.left(),
        anchor.right() - size.x,
        keep_off.left(),
        keep_off.right() - size.x,
    ];
    let mut candidates = Vec::new();
    for y in [keep_off.bottom() + gap, keep_off.top() - gap - size.y] {
        for x in xs {
            candidates.push(pos2(x, y));
        }
    }
    let level = anchor.center().y - size.y / 2.0;
    candidates.push(pos2(keep_off.right() + gap, level));
    candidates.push(pos2(keep_off.left() - gap - size.x, level));
    if let Some((body, own)) = body {
        let open_side = if own {
            body.left() - gap - size.x
        } else {
            body.right() + gap
        };
        for y in [level, body.top(), body.bottom() - size.y] {
            candidates.push(pos2(open_side, y));
        }
        for y in [body.top() - gap - size.y, body.bottom() + gap] {
            for x in [anchor.left(), anchor.right() - size.x] {
                candidates.push(pos2(x, y));
            }
        }
    }
    clear_spot(&candidates, size, viewport, bubbles, keep_off)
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

/// Rises from the top edge of a reply, in the chain's column.
pub fn reply_stub(body: Rect, own: bool) -> Stub {
    let x = chain_geometry(body, own).center().x;
    let top = body.top();
    Stub {
        solid: [pos2(x, top), pos2(x, top - STUB_SOLID)],
        dots: stub_dots(|d| pos2(x, top - STUB_SOLID - d)),
    }
}

/// Leaves the right edge of a source, level with its first line: beside
/// an incoming bubble into the space next to it, beside an own one into
/// the outer gutter (owner's pick for issue 3 on #709).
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
/// that stays inside the margin it points into: beside an own bubble, whose
/// gutter is 26 pt, it ends 4 pt short of the window's edge. It is also the
/// source's thread entry for the keyboard.
pub fn source_stub_target(body: Rect) -> Rect {
    let y = source_stub(body).solid[0].y;
    Rect::from_min_max(
        pos2(body.right() + 0.5, y - 10.0),
        pos2(body.right() + 22.0, y + 10.0),
    )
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

    /// Owner's pick for issue 3 on #709: every source's icon sits in the
    /// stub's target, just right of the bubble, and with its half-height
    /// of air fits the 26 pt gutter beside an own bubble.
    #[test]
    fn the_parent_icon_sits_in_the_stubs_target_inside_the_gutter() {
        let body = Rect::from_min_size(pos2(300., 100.), vec2(180., 100.));
        let icon = parent_icon_centre(body);
        let target = source_stub_target(body);
        assert!(
            target.contains(icon),
            "the icon sits inside the stub's target"
        );
        assert_eq!(icon.y, source_stub(body).solid[0].y);
        assert!(icon.x - CHAIN_ICON_HALF > body.right());
        assert!(icon.x + CHAIN_ICON_HALF <= body.right() + 26.0);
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
            assert!(!chain_geometry(next, own).intersects(body));
            assert!(!chain_geometry(body, own).intersects(next));
        }
    }
    #[test]
    fn same_row_album_chains_use_separate_tile_columns_not_vertical_offsets() {
        let first = Rect::from_min_size(pos2(80., 80.), vec2(180., 132.));
        let second = first.translate(vec2(first.width() + 3., 0.));
        for own in [false, true] {
            for chain in [chain_geometry(first, own), chain_geometry(second, own)] {
                assert!(!chain.intersects(first));
                assert!(!chain.intersects(second));
            }
            assert!(!chain_geometry(first, own).intersects(chain_geometry(second, own)));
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
            paint(
                ui.painter(),
                Rect::from_min_size(pos2(80.0, 80.0), vec2(180.0, 80.0)),
                true,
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
