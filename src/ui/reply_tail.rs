//! Where a message's thread mark goes, and the tooltips of the transcript.
use egui::{Rect, Vec2, pos2, vec2};

/// The bubble's filled tail beside its top corner. The bubble renderer
/// paints it; the tests here keep the mark clear of it.
#[cfg(test)]
pub fn geometry(body: Rect, own: bool) -> Rect {
    let x = if own {
        body.right()
    } else {
        body.left() - super::widgets::TAIL_WIDTH
    };
    Rect::from_min_size(
        pos2(x, body.top()),
        egui::vec2(super::widgets::TAIL_WIDTH, super::widgets::TAIL_HEIGHT),
    )
}

/// A thread mark's look: its background when pointed at, and its icon.
pub const MARK: f32 = 28.0;
pub const MARK_ICON: f32 = 17.0;
/// How far from the bubble a mark can be hit, starting at the bubble's own
/// edge: a pointer that leaves the bubble sideways is on it at once.
const TARGET_WIDTH: f32 = 40.0;
/// The bubbles of a run are a point apart, so a target is never taller than
/// its bubble. Beside a tall one it stays with the first line.
const TARGET_HEIGHT: f32 = 36.0;

/// The target of a message's thread mark: beside its bubble on the side
/// without the tail, level with the first line. The mark is in its middle.
pub fn mark_beside(body: Rect, own: bool) -> Rect {
    let left = if own {
        body.left() - TARGET_WIDTH
    } else {
        body.right()
    };
    Rect::from_min_size(
        pos2(left, body.top()),
        vec2(TARGET_WIDTH, body.height().min(TARGET_HEIGHT)),
    )
}

/// The target of a picture's thread mark in an album: the top corner of its
/// own tile, on the side where a bubble has its mark.
pub fn mark_on_picture(tile: Rect, own: bool) -> Rect {
    let left = if own {
        tile.left()
    } else {
        tile.right() - TARGET_HEIGHT
    };
    Rect::from_min_size(pos2(left, tile.top()), Vec2::splat(TARGET_HEIGHT))
}

/// Room between a widget and its tooltip, and between the tooltip and any
/// bubble or the conversation's edge.
const TOOLTIP_GAP: f32 = 4.0;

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

/// Where the tooltip of `size` for a widget at `anchor` goes: off every bubble in `bubbles` and off `keep_off` (the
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_beside_its_own_bubble_and_clear_of_the_tail() {
        for height in [33.0, 180.0] {
            let body = Rect::from_min_size(pos2(80.0, 50.0), vec2(180.0, height));
            for own in [false, true] {
                let mark = mark_beside(body, own);
                assert_eq!(mark.intersect(body).width(), 0.0, "own: {own}");
                assert!(!mark.intersects(geometry(body, own)), "own: {own}");
                assert!(
                    mark.center().y > body.top() && mark.center().y < body.bottom(),
                    "level with the bubble (own: {own})"
                );
            }
        }
    }

    #[test]
    fn a_picture_keeps_its_mark_inside_its_own_tile() {
        let tile = Rect::from_min_size(pos2(80.0, 80.0), vec2(84.0, 84.0));
        for own in [false, true] {
            assert!(tile.contains_rect(mark_on_picture(tile, own)), "own: {own}");
        }
    }
}
