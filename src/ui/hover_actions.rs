//! One row of quick actions on a message's top edge: six reactions and the
//! picker. Reply and Star are in the message's menu.
use egui::{Color32, Rect, Stroke, pos2, vec2};
/// One registry owns both visible corner hints and modified-key dispatch.
pub const BAR_KEYS: [(egui::Key, &str); CELLS] = [
    (egui::Key::Num1, "⌥1"),
    (egui::Key::Num2, "⌥2"),
    (egui::Key::Num3, "⌥3"),
    (egui::Key::Num4, "⌥4"),
    (egui::Key::Num5, "⌥5"),
    (egui::Key::Num6, "⌥6"),
    (egui::Key::Num7, "⌥7"),
];
/// Option/Alt plus the digit, however the bar was opened. Cmd/Ctrl+digit
/// stays the favourites bar's and a plain digit types.
pub fn bar_key(key: egui::Key, modifiers: egui::Modifiers) -> Option<usize> {
    if !modifiers.alt || modifiers.ctrl || modifiers.command || modifiers.mac_cmd || modifiers.shift
    {
        return None;
    }
    BAR_KEYS.iter().position(|(candidate, _)| *candidate == key)
}
/// A modifier pressed on its own. egui-winit reports it as a key event next
/// to `ModifiersChanged`, but it only starts a chord: it must not end the bar
/// or count as the key that does.
pub fn is_modifier_key(key: egui::Key) -> bool {
    use egui::Key;
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
    )
}
pub fn click_feedback(age: f64, reduced: bool) -> f32 {
    if reduced {
        return 0.0;
    }
    (1.0 - (age / 0.16).clamp(0.0, 1.0)) as f32
}
/// The six reactions and the picker.
pub const CELLS: usize = 7;
/// The picker's place in the row.
pub const PICKER: usize = 6;
pub const CELL: f32 = 44.0;
/// Cells shrink to this in a view too narrow for the whole row.
const MIN_CELL: f32 = 28.0;
const GAP: f32 = 4.0;
/// Room the bar leaves round its cells.
const PAD: f32 = 6.0;
/// As a dialog's corner; a cell inside takes the step below.
pub const RADIUS: f32 = (crate::theme::RADIUS + 2) as f32;
pub const CELL_RADIUS: f32 = (crate::theme::RADIUS_SMALL + 2) as f32;
/// How far the bar comes over the bubble it belongs to: short of its text.
const OVERLAP: f32 = 6.0;
/// How dense the bar is over the blurred messages, and where they cannot be
/// blurred.
const OPACITY: f32 = 0.60;
const OPACITY_SHARP: f32 = 0.75;
/// How long the pointer rests on a message before its bar opens.
pub const REST_DELAY: f64 = 0.3;
/// How long the bar outlasts the pointer.
pub const CLOSE_DELAY: f64 = 0.25;
/// A hand holding still moves the pointer this much.
const REST_SLOP: f32 = 3.0;
pub const HIT_PADDING: f32 = 12.0;

/// How long the pointer has rested. A press, a scroll or typing stops it,
/// and it starts again when the pointer moves: messages moving under a still
/// pointer are not pointed at.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rest {
    at: Option<egui::Pos2>,
    since: Option<f64>,
}
impl Rest {
    pub fn moved(&mut self, to: egui::Pos2, now: f64) {
        if self.at.is_some_and(|at| at.distance(to) <= REST_SLOP) {
            return;
        }
        self.at = Some(to);
        self.since = Some(now);
    }
    pub fn stop(&mut self) {
        self.since = None;
    }
    /// Whether the user is pointing, resting or not.
    pub fn pointing(self) -> bool {
        self.since.is_some()
    }
    /// Seconds until the pointer has rested; 0 once it has.
    pub fn left(self, now: f64) -> Option<f64> {
        self.since
            .map(|since| (REST_DELAY - (now - since)).max(0.0))
    }
}

pub fn focus_order(bubble: egui::Id) -> Vec<egui::Id> {
    let area = bubble.with("hover-actions");
    let mut order = vec![bubble];
    order.extend((0..PICKER).map(|i| area.with(("emoji", i))));
    order.push(area.with("picker"));
    order.push(bubble.with("react-keyboard"));
    order
}
pub fn next_focus(
    order: &[egui::Id],
    focused: Option<egui::Id>,
    reverse: bool,
) -> Option<egui::Id> {
    let at = order.iter().position(|id| Some(*id) == focused)?;
    let next = if reverse { at.checked_sub(1)? } else { at + 1 };
    order.get(next).copied()
}
/// Exit is driven by real input, never a layout-only hit-test change.
#[derive(Clone, Copy, Debug, Default)]
pub struct ExitGrace {
    pub since: Option<f64>,
}
impl ExitGrace {
    pub fn update(&mut self, moved: bool, in_reach: bool, now: f64) -> bool {
        if moved {
            if in_reach {
                self.since = None;
            } else if self.since.is_none() {
                self.since = Some(now);
            }
        }
        self.since.is_some_and(|since| now - since >= CLOSE_DELAY)
    }
}
/// A separate foreground layer keeps all target edges above later message
/// rows. The edge a newer bubble lies over is left out of the stroke instead
/// of being drawn over that bubble.
pub fn target_outline_layer(bubble: egui::Id) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, bubble.with("hover-target-outline"))
}
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    bar: Rect,
    cell: f32,
}
impl Geometry {
    /// The bar on the bubble's top edge, a little over it, at the end that
    /// faces the middle of the chat. Without room above, on its bottom edge.
    /// It comes over the bubble only as far as it leaves the thread mark
    /// beside a short one free.
    pub fn place(bubble: Rect, bounds: Rect, own: bool, mark: Option<Rect>) -> Option<Self> {
        let gaps = (CELLS - 1) as f32 * GAP + 2.0 * PAD;
        let cell = ((bounds.width() - gaps) / CELLS as f32).min(CELL);
        let size = vec2(CELLS as f32 * cell + gaps, cell + 2.0 * PAD);
        if cell < MIN_CELL || bounds.height() < size.y {
            return None;
        }
        let x = if own {
            bubble.left()
        } else {
            bubble.right() - size.x
        };
        let x = x.clamp(bounds.left(), bounds.right() - size.x);
        let mark = mark.filter(|mark| mark.left() < x + size.x && mark.right() > x);
        let over = |room: f32| room.clamp(0.0, OVERLAP);
        let top = mark.map_or(OVERLAP, |mark| over(mark.top() - bubble.top()));
        let bottom = mark.map_or(OVERLAP, |mark| over(bubble.bottom() - mark.bottom()));
        let above = bubble.top() - size.y + top;
        let y = if above >= bounds.top() {
            above
        } else {
            bubble.bottom() - bottom
        };
        let at = pos2(x, y.clamp(bounds.top(), bounds.bottom() - size.y));
        Some(Self {
            bar: Rect::from_min_size(at, size),
            cell,
        })
    }
    pub fn bounds(self) -> Rect {
        self.bar
    }
    pub fn cell(self, index: usize) -> Rect {
        Rect::from_min_size(
            self.bar.min + vec2(PAD + index as f32 * (self.cell + GAP), PAD),
            egui::Vec2::splat(self.cell),
        )
    }
    /// Invisible tolerance round the bar. It captures no input.
    pub fn reach(self) -> Rect {
        self.bar.expand(HIT_PADDING)
    }
}
/// The bar without its cells: the messages under it blurred, and grey over
/// them, or a solid grey where the system asks for reduced transparency.
pub fn paint(p: &egui::Painter, g: Geometry, palette: &crate::theme::Palette, outline: Color32) {
    let blurred = !palette.solid && super::glass::available();
    if blurred {
        p.add(super::glass::pane(g.bar, RADIUS));
    }
    let opacity = if blurred { OPACITY } else { OPACITY_SHARP };
    p.rect(
        g.bar,
        RADIUS,
        palette.see_through(palette.surface_active, opacity),
        Stroke::new(1.0, outline),
        egui::StrokeKind::Inside,
    );
}
pub fn paint_hover(painter: &egui::Painter, rect: Rect, fill: Color32, accent: Color32) {
    painter.rect(
        rect.shrink(3.0),
        CELL_RADIUS,
        fill,
        Stroke::new(2.0, accent),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(700.0, 700.0),
    };

    #[test]
    fn a_rest_is_counted_from_the_last_real_movement() {
        let mut rest = Rest::default();
        assert_eq!(rest.left(1.0), None, "nothing is pointed at yet");
        rest.moved(pos2(10., 10.), 1.0);
        assert!(rest.left(1.29).unwrap() > 0.0);
        rest.moved(pos2(40., 10.), 1.29);
        assert!(rest.left(1.5).unwrap() > 0.0, "moving starts it over");
        rest.moved(pos2(41., 11.), 1.5);
        assert_eq!(rest.left(1.6), Some(0.0), "a shaking hand does not");
        rest.stop();
        rest.moved(pos2(41., 11.), 2.0);
        assert!(!rest.pointing(), "nor does it start one");
        rest.moved(pos2(60., 11.), 3.0);
        assert!(rest.pointing());
    }

    #[test]
    fn leaving_closes_after_a_grace_that_returning_cancels() {
        let mut exit = ExitGrace::default();
        assert!(!exit.update(false, false, 1.0), "layout is not an exit");
        assert!(!exit.update(false, false, 20.0));
        assert!(!exit.update(true, false, 21.0));
        assert!(!exit.update(false, false, 21.24));
        assert!(!exit.update(true, true, 21.24));
        assert!(!exit.update(false, false, 30.0), "back in reach");
        assert!(!exit.update(true, false, 31.0));
        assert!(exit.update(false, false, 31.26));
    }

    #[test]
    fn the_bar_is_on_the_bubbles_top_edge_towards_the_middle() {
        let theirs = Rect::from_min_max(pos2(20., 300.), pos2(500., 340.));
        let g = Geometry::place(theirs, BOUNDS, false, None).unwrap();
        assert_eq!(g.bounds().size(), vec2(344., 56.));
        assert_eq!(g.bounds().bottom(), theirs.top() + OVERLAP);
        assert_eq!(g.bounds().right(), theirs.right());
        let own = Rect::from_min_max(pos2(200., 300.), pos2(680., 340.));
        let g = Geometry::place(own, BOUNDS, true, None).unwrap();
        assert_eq!(g.bounds().left(), own.left());
        // A short message at either edge: the bar stays in view.
        for (left, own) in [(20., false), (650., true)] {
            let short = Rect::from_min_size(pos2(left, 300.), vec2(30., 33.));
            let g = Geometry::place(short, BOUNDS, own, None).unwrap();
            assert!(BOUNDS.contains_rect(g.bounds()));
            assert_eq!(g.bounds().bottom(), short.top() + OVERLAP);
        }
    }

    #[test]
    fn the_bar_leaves_the_thread_mark_of_a_short_message_free() {
        let short = Rect::from_min_size(pos2(20., 300.), vec2(120., 33.));
        let mark = Rect::from_center_size(pos2(160., 316.5), vec2(26., 26.));
        let g = Geometry::place(short, BOUNDS, false, Some(mark)).unwrap();
        assert_eq!(g.bounds().bottom(), mark.top());
        let wide = Rect::from_min_size(pos2(20., 300.), vec2(500., 33.));
        let beside = mark.translate(vec2(380., 0.));
        let g = Geometry::place(wide, BOUNDS, false, Some(beside)).unwrap();
        assert_eq!(g.bounds().bottom(), wide.top() + OVERLAP);
    }

    #[test]
    fn without_room_above_the_bar_is_below_or_inside() {
        let top = Rect::from_min_max(pos2(20., 10.), pos2(500., 50.));
        let g = Geometry::place(top, BOUNDS, false, None).unwrap();
        assert_eq!(g.bounds().top(), top.bottom() - OVERLAP);
        let tall = Rect::from_min_max(pos2(20., -300.), pos2(500., 900.));
        let g = Geometry::place(tall, BOUNDS, false, None).unwrap();
        assert!(BOUNDS.contains_rect(g.bounds()));
    }

    #[test]
    fn cells_are_apart_and_shrink_in_a_narrow_view() {
        let bubble = Rect::from_min_max(pos2(10., 300.), pos2(200., 340.));
        for (width, cell) in [(700., CELL), (300., (300. - 36.) / 7.)] {
            let bounds = Rect::from_min_size(pos2(0., 0.), vec2(width, 700.));
            let g = Geometry::place(bubble, bounds, false, None).unwrap();
            for i in 0..CELLS {
                assert!((g.cell(i).width() - cell).abs() < 0.01);
                assert!(g.bounds().contains_rect(g.cell(i)));
                assert!(i == 0 || g.cell(i).left() > g.cell(i - 1).right());
            }
        }
        let sliver = Rect::from_min_size(pos2(0., 0.), vec2(200., 700.));
        assert!(Geometry::place(bubble, sliver, false, None).is_none());
    }

    #[test]
    fn focus_goes_along_the_bar_and_leaves_at_its_ends() {
        let bubble = egui::Id::new("owner");
        let area = bubble.with("hover-actions");
        let order = focus_order(bubble);
        assert_eq!(order.len(), 9);
        assert_eq!(
            next_focus(&order, Some(order[6]), false),
            Some(area.with("picker"))
        );
        assert_eq!(next_focus(&order, Some(order[0]), true), None);
        assert_eq!(next_focus(&order, order.last().copied(), false), None);
        assert_eq!(next_focus(&order, Some(order[1]), true), Some(bubble));
    }

    #[test]
    fn click_feedback_fades_and_respects_reduced_motion() {
        assert!(click_feedback(0., false) > click_feedback(0.1, false));
        assert_eq!(click_feedback(0., true), 0.);
        assert_eq!(click_feedback(0.16, false), 0.);
    }

    #[test]
    fn lone_modifier_keys_are_not_bar_keys_and_ordinary_keys_are() {
        for key in [
            egui::Key::ShiftLeft,
            egui::Key::ShiftRight,
            egui::Key::ControlLeft,
            egui::Key::ControlRight,
            egui::Key::AltLeft,
            egui::Key::AltRight,
            egui::Key::SuperLeft,
            egui::Key::SuperRight,
        ] {
            assert!(is_modifier_key(key), "{key:?} is a modifier");
        }
        for key in [
            egui::Key::Num1,
            egui::Key::A,
            egui::Key::Enter,
            egui::Key::Escape,
        ] {
            assert!(!is_modifier_key(key), "{key:?} is not a modifier");
        }
    }

    #[test]
    fn bar_keys_are_option_plus_digit_and_nothing_else() {
        let alt = egui::Modifiers::ALT;
        for (cell, (key, label)) in BAR_KEYS.iter().enumerate() {
            assert_eq!(*label, format!("⌥{}", cell + 1));
            assert_eq!(bar_key(*key, alt), Some(cell));
            for other in [
                egui::Modifiers::NONE,
                egui::Modifiers::CTRL,
                egui::Modifiers::COMMAND,
                alt | egui::Modifiers::SHIFT,
            ] {
                assert_eq!(bar_key(*key, other), None, "{other:?} is not the bar's");
            }
        }
        assert_eq!(bar_key(egui::Key::Num8, alt), None);
    }

    /// The messages under the bar show faintly, and the bar still reads.
    #[test]
    fn the_bar_is_see_through() {
        let bubble = Rect::from_min_size(pos2(300.0, 300.0), vec2(200.0, 40.0));
        let g = Geometry::place(bubble, BOUNDS, false, None).unwrap();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(BOUNDS),
                ..Default::default()
            },
            |ui| {
                paint(
                    ui.painter(),
                    g,
                    &crate::theme::Palette::dark(),
                    Color32::from_rgb(70, 90, 100),
                );
            },
        );
        out.textures_delta.clear();
        let bar = out
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Rect(rect) => Some(rect.clone()),
                _ => None,
            })
            .expect("the bar is painted");
        assert_eq!(bar.rect, g.bounds());
        assert_eq!(bar.fill.a(), 153, "60 %");
    }
}
