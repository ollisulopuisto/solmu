//! The lines from each original to its replies, drawn under the bubbles
//! while the user is on a thread mark.
use egui::{Color32, Pos2, Rect, Shape, Stroke, Vec2, pos2};

/// Width of a line.
const WIDTH: f32 = 2.0;
/// How round a line's corner is.
const CORNER: f32 = 8.0;
/// How far above a reply a line turns towards it when the bubbles leave no
/// other way.
const ABOVE: f32 = 4.0;
/// How far a line spreads to each side under another message, and how dense
/// it still is in the middle there: a 2 pt line blurred by 4 pt.
const SPREAD: f32 = 10.0;
const SOFT: f32 = 0.2;
const SIGMA: f32 = 4.0;

/// A thread message in the transcript.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub mark: Pos2,
    pub body: Rect,
}

impl Stop {
    /// Whether a level line between these two places at the first line's
    /// height would run behind the bubble. A picture's mark is on the bubble
    /// itself, so its line always does.
    fn blocks(&self, from: f32, to: f32) -> bool {
        !self.body.contains(self.mark)
            && self.body.left() < from.max(to)
            && self.body.right() > from.min(to)
    }
}

/// The corners of the line from an original to its reply, mark to mark.
/// `None` when the reply is not below the original.
fn corners(original: Stop, reply: Stop) -> Option<Vec<Pos2>> {
    let (from, to) = (original.mark, reply.mark);
    if to.y <= from.y {
        return None;
    }
    Some(if !reply.blocks(from.x, to.x) {
        vec![from, pos2(from.x, to.y), to]
    } else if !original.blocks(from.x, to.x) {
        vec![from, pos2(to.x, from.y), to]
    } else {
        let turn = (reply.body.top() - ABOVE).max(from.y);
        vec![from, pos2(from.x, turn), pos2(to.x, turn), to]
    })
}

/// The same line with its corners rounded.
fn rounded(corners: &[Pos2]) -> Vec<Pos2> {
    const STEPS: usize = 6;
    let mut out = vec![corners[0]];
    for corner in corners.windows(3) {
        let [before, at, after] = [corner[0], corner[1], corner[2]];
        let (back, on) = (before - at, after - at);
        let radius = CORNER.min(back.length() / 2.0).min(on.length() / 2.0);
        if radius < 0.5 {
            out.push(at);
            continue;
        }
        let (start, end) = (
            at + back.normalized() * radius,
            at + on.normalized() * radius,
        );
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            let a = start + (at - start) * t;
            let b = at + (end - at) * t;
            out.push(a + (b - a) * t);
        }
    }
    out.push(corners[corners.len() - 1]);
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Look {
    Sharp,
    /// Under a dimmed message, whose text stays readable over it.
    Soft,
    Hidden,
}

/// The line cut where it passes under `hidden` and `soft` places.
fn pieces(line: &[Pos2], hidden: &[Rect], soft: &[Rect]) -> Vec<(Look, Vec<Pos2>)> {
    let mut out: Vec<(Look, Vec<Pos2>)> = Vec::new();
    for ends in line.windows(2) {
        let (from, along) = (ends[0], ends[1] - ends[0]);
        if along.length() < 0.01 {
            continue;
        }
        let mut cuts = vec![0.0, 1.0];
        for rect in hidden.iter().chain(soft) {
            if along.x.abs() > 0.01 {
                cuts.extend([rect.left(), rect.right()].map(|x| (x - from.x) / along.x));
            }
            if along.y.abs() > 0.01 {
                cuts.extend([rect.top(), rect.bottom()].map(|y| (y - from.y) / along.y));
            }
        }
        cuts.retain(|cut| (0.0..=1.0).contains(cut));
        cuts.sort_by(f32::total_cmp);
        for cut in cuts.windows(2) {
            if cut[1] - cut[0] < 1e-4 {
                continue;
            }
            let middle = from + along * ((cut[0] + cut[1]) / 2.0);
            let under = |rects: &[Rect]| rects.iter().any(|rect| rect.contains(middle));
            let look = if under(hidden) {
                Look::Hidden
            } else if under(soft) {
                Look::Soft
            } else {
                Look::Sharp
            };
            let (a, b) = (from + along * cut[0], from + along * cut[1]);
            match out.last_mut() {
                Some((last, points)) if *last == look => points.push(b),
                _ => out.push((look, vec![a, b])),
            }
        }
    }
    out
}

/// A line blurred across its width, cut off square at its ends.
fn soft_line(points: &[Pos2], color: Color32) -> Shape {
    const SIDE: i32 = 5;
    const COLUMNS: u32 = 2 * SIDE as u32 + 1;
    let mut mesh = egui::Mesh::default();
    for (i, at) in points.iter().enumerate() {
        let before = points[i.saturating_sub(1)];
        let after = points[(i + 1).min(points.len() - 1)];
        let along = (after - before).normalized();
        let across = Vec2::new(-along.y, along.x);
        for column in -SIDE..=SIDE {
            let off = SPREAD * column as f32 / SIDE as f32;
            let density = if column.abs() == SIDE {
                0.0
            } else {
                SOFT * (-off * off / (2.0 * SIGMA * SIGMA)).exp()
            };
            mesh.colored_vertex(*at + across * off, color.gamma_multiply(density));
        }
        if i > 0 {
            let row = i as u32 * COLUMNS;
            for column in row..row + COLUMNS - 1 {
                let above = column - COLUMNS;
                mesh.add_triangle(above, above + 1, column);
                mesh.add_triangle(above + 1, column + 1, column);
            }
        }
    }
    Shape::mesh(mesh)
}

/// The lines of a thread, from each original to its reply. They hide behind
/// `hidden` places, the thread's own bubbles and marks, and go soft under
/// `soft` ones, the dimmed bubbles.
pub fn shape(pairs: &[(Stop, Stop)], hidden: &[Rect], soft: &[Rect], color: Color32) -> Shape {
    let mut shapes = Vec::new();
    for (original, reply) in pairs {
        let Some(corners) = corners(*original, *reply) else {
            continue;
        };
        for (look, points) in pieces(&rounded(&corners), hidden, soft) {
            match look {
                Look::Sharp => shapes.push(Shape::line(points, Stroke::new(WIDTH, color))),
                Look::Soft => shapes.push(soft_line(&points, color)),
                Look::Hidden => {}
            }
        }
    }
    Shape::Vec(shapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(left: f32, right: f32, top: f32, own: bool) -> Stop {
        let body = Rect::from_min_max(pos2(left, top), pos2(right, top + 36.0));
        Stop {
            mark: crate::ui::reply_tail::mark_beside(body, own).center(),
            body,
        }
    }

    /// Every way a line can take ends at both marks and crosses neither
    /// message.
    #[test]
    fn a_line_goes_round_the_messages_it_joins() {
        let wide = stop(400.0, 700.0, 100.0, true);
        for (what, original, reply) in [
            ("apart", stop(10.0, 200.0, 0.0, false), wide),
            ("overlapping", stop(10.0, 600.0, 0.0, false), wide),
            (
                "a wider reply on one side",
                stop(10.0, 200.0, 0.0, false),
                stop(10.0, 400.0, 100.0, false),
            ),
            (
                "a narrower reply on one side",
                stop(10.0, 400.0, 0.0, false),
                stop(10.0, 200.0, 100.0, false),
            ),
        ] {
            let line = corners(original, reply).unwrap();
            assert_eq!(line[0], original.mark, "{what}");
            assert_eq!(*line.last().unwrap(), reply.mark, "{what}");
            for ends in line.windows(2) {
                let part = Rect::from_two_pos(ends[0], ends[1]);
                assert!(!part.intersects(original.body), "{what}: {line:?}");
                assert!(!part.intersects(reply.body), "{what}: {line:?}");
            }
        }
        let above = stop(10.0, 200.0, 0.0, false);
        assert!(corners(wide, above).is_none(), "a reply above its original");
    }

    #[test]
    fn a_line_is_cut_at_the_edges_of_what_it_passes_under() {
        let line = [pos2(50.0, 0.0), pos2(50.0, 100.0)];
        let place = |top, bottom| Rect::from_min_max(pos2(0.0, top), pos2(99.0, bottom));
        let cut = pieces(&line, &[place(10.0, 20.0)], &[place(15.0, 40.0)]);
        let cut: Vec<_> = cut
            .iter()
            .map(|(look, points)| {
                (
                    *look,
                    points[0].y.round(),
                    points[points.len() - 1].y.round(),
                )
            })
            .collect();
        assert_eq!(
            cut,
            [
                (Look::Sharp, 0.0, 10.0),
                (Look::Hidden, 10.0, 20.0),
                (Look::Soft, 20.0, 40.0),
                (Look::Sharp, 40.0, 100.0),
            ]
        );
    }
}
