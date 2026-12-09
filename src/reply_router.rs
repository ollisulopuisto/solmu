//! Orthogonal visibility-grid routing between fixed bubble border ports.
//! Expanded rectangles include corner radius, so rounding keeps clearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Box2 {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}
impl Box2 {
    fn inflate(self, n: f32) -> Self {
        Self {
            l: self.l - n,
            t: self.t - n,
            r: self.r + n,
            b: self.b + n,
        }
    }
}
const PAD: f32 = 7.0;
/// How far below a source's top its stub (and so its line) sits.
const STUB_DROP: f32 = 22.0;
fn blocked(a: Point, b: Point, obstacles: &[Box2]) -> bool {
    obstacles.iter().any(|r| {
        if (a.x - b.x).abs() < 0.01 {
            a.x > r.l && a.x < r.r && a.y.min(b.y) < r.b && a.y.max(b.y) > r.t
        } else {
            a.y > r.t && a.y < r.b && a.x.min(b.x) < r.r && a.x.max(b.x) > r.l
        }
    })
}
#[cfg(test)]
pub fn route(source: Box2, target: Box2, others: &[Box2], viewport: Box2) -> Option<Vec<Point>> {
    if [source, target]
        .iter()
        .any(|r| r.l < viewport.l || r.r > viewport.r || r.t < viewport.t || r.b > viewport.b)
    {
        return None;
    }
    let right = (source.l + source.r) <= (target.l + target.r);
    let sign = if right { 1.0 } else { -1.0 };
    let start = Point {
        x: if right { source.r } else { source.l },
        y: (source.t + source.b) / 2.0,
    };
    let end = Point {
        x: if right { target.l } else { target.r },
        y: (target.t + target.b) / 2.0,
    };
    let a = Point {
        x: start.x + sign * CLEARANCE,
        y: start.y,
    };
    let b = Point {
        x: end.x - sign * CLEARANCE,
        y: end.y,
    };
    route_ports(source, target, others, viewport, 0.0, start, end, a, b)
}

/// How far from either side of the viewport a line may run vertically: a
/// column nearer the edge than this is hard to see.
pub const EDGE_INSET: f32 = 24.0;

/// How far the line runs out of the box it leaves before it may turn, and
/// how far above its end it may last turn: the router's clearance plus one.
pub const CLEARANCE: f32 = PAD + 1.0;

/// Route from a source's stub to the reply's end of the line: the top of the
/// chain icon hanging over the reply's resting stub, so the line comes down
/// the stub's column (owner, #709). `exit_left` says which edge the line
/// leaves (the one away from the source's tail); `source` already includes
/// the room for the icon beyond it. The routes tried, in order: the owner's
/// sketch (straight out to the end's column and down it, when that column
/// lies beyond the source), then the rail beside the source (down to just
/// above the end, across, and down onto it), then the cheapest route that
/// keeps clear. No long vertical run comes within `EDGE_INSET` of either
/// side of the viewport; only the last short drop onto the end may. `None`
/// when no route keeps clear of the other bubbles.
pub fn route_to_tip(
    source: Box2,
    exit_left: bool,
    target: Box2,
    end: Point,
    others: &[Box2],
    viewport: Box2,
) -> Option<Vec<Point>> {
    if [source, target]
        .iter()
        .any(|r| r.l < viewport.l || r.r > viewport.r || r.t < viewport.t || r.b > viewport.b)
    {
        return None;
    }
    let sign = if exit_left { -1.0 } else { 1.0 };
    let start = Point {
        x: if exit_left { source.l } else { source.r },
        y: (source.t + STUB_DROP).min((source.t + source.b) / 2.0),
    };
    let a = Point {
        x: (start.x + sign * CLEARANCE).clamp(viewport.l + 2.0, viewport.r - 2.0),
        y: start.y,
    };
    let b = Point {
        x: end.x,
        y: end.y - CLEARANCE,
    };
    if [start, end, a, b]
        .iter()
        .any(|p| p.x < viewport.l || p.x > viewport.r || p.y < viewport.t || p.y > viewport.b)
    {
        return None;
    }
    // The box the line must keep clear of ends a padding short of its first
    // corridor, which a narrow margin may have squeezed against the edge.
    let source = if exit_left {
        Box2 {
            l: source.l.max(a.x + CLEARANCE),
            ..source
        }
    } else {
        Box2 {
            r: source.r.min(a.x - CLEARANCE),
            ..source
        }
    };
    let near: Vec<_> = others.iter().copied().map(|r| r.inflate(PAD)).collect();
    let with = |extra: &[Box2]| {
        let mut obs = near.clone();
        obs.extend(extra.iter().map(|r| r.inflate(PAD)));
        obs
    };
    let (leaving, landing, between) = (with(&[target]), with(&[source]), with(&[source, target]));
    let column = |x: f32| x >= viewport.l + EDGE_INSET && x <= viewport.r - EDGE_INSET;
    // No piece crosses another bubble. The first piece may touch the
    // source's padding and the last the target's; the rest keep clear of
    // both.
    let clear = |path: &[Point]| {
        let n = path.len();
        path.windows(2).enumerate().all(|(i, s)| {
            let obs = if i == 0 {
                &leaving
            } else if i == n - 2 {
                &landing
            } else {
                &between
            };
            !blocked(s[0], s[1], obs)
        })
    };
    let sketch = tidy(vec![
        start,
        Point {
            x: end.x,
            y: start.y,
        },
        end,
    ]);
    let rail = tidy(vec![start, a, Point { x: a.x, y: b.y }, b, end]);
    let beyond = if exit_left {
        end.x <= a.x
    } else {
        end.x >= a.x
    };
    if beyond && column(end.x) && clear(&sketch) {
        return Some(sketch);
    }
    if column(a.x) && clear(&rail) {
        return Some(rail);
    }
    route_ports(
        source, target, others, viewport, EDGE_INSET, start, end, a, b,
    )
    .or_else(|| {
        // A nearby bubble may leave room for the end but not for the
        // eight-pixel approach above it.
        route_ports(
            source, target, others, viewport, EDGE_INSET, start, end, a, end,
        )
    })
}

/// How far the line down the outer gutter keeps from the bubbles it
/// passes: the gutter beside own bubbles is narrow, so a little less than
/// the router's padding.
const GUTTER_PAD: f32 = 5.0;

/// Route from the parent-end icon of an own source, which sits in the outer
/// gutter beside it, to the reply's end of the line (owner's pick for issue
/// 3 on #709): straight down the gutter from the icon's bottom `icon`, across
/// just above the end, and down onto it. The gutter column is the icon's, so
/// it may run nearer the window's edge than `EDGE_INSET`. `None` when a
/// piece would pass within `GUTTER_PAD` of another bubble, or when the end
/// is not below the icon.
pub fn route_down_gutter(
    icon: Point,
    end: Point,
    others: &[Box2],
    viewport: Box2,
) -> Option<Vec<Point>> {
    let across = end.y - CLEARANCE;
    if across <= icon.y {
        return None;
    }
    let path = tidy(vec![
        icon,
        Point {
            x: icon.x,
            y: across,
        },
        Point {
            x: end.x,
            y: across,
        },
        end,
    ]);
    let inside = |p: &Point| {
        p.x >= viewport.l && p.x <= viewport.r && p.y >= viewport.t && p.y <= viewport.b
    };
    let walls: Vec<_> = others.iter().map(|r| r.inflate(GUTTER_PAD)).collect();
    (path.iter().all(inside) && path.windows(2).all(|s| !blocked(s[0], s[1], &walls)))
        .then_some(path)
}

/// Clearance kept between the line up to the edge and the bubbles it passes.
const EDGE_PAD: f32 = 6.0;

/// A line from the top of a reply's chain icon up to the top of the view that
/// touches no other bubble: straight up when that is clear, otherwise a short
/// step sideways and up the nearest free column (the gutter beside the
/// bubbles). When no column is free it climbs only as far as the first bubble
/// in its way, and `None` means not even a few points are free. The result
/// starts at the chain and ends at the top of the view or just below the
/// bubble that stops it.
pub fn route_to_edge(chain: Box2, others: &[Box2], viewport: Box2) -> Option<Vec<Point>> {
    let end = Point {
        x: (chain.l + chain.r) / 2.0,
        y: chain.t,
    };
    let top = viewport.t;
    if end.y - top < 4.0 || end.x < viewport.l || end.x > viewport.r {
        return None;
    }
    let obs: Vec<_> = others
        .iter()
        .copied()
        .map(|r| r.inflate(EDGE_PAD))
        .collect();
    let level = Point {
        x: end.x,
        y: end.y - 2.0,
    };
    let mut columns = vec![end.x, viewport.l + 2.0, viewport.r - 2.0];
    for r in &obs {
        columns.extend([r.l - 1.0, r.r + 1.0]);
    }
    columns.retain(|x| *x >= viewport.l && *x <= viewport.r);
    columns.sort_by(|a, b| (a - end.x).abs().total_cmp(&(b - end.x).abs()));
    for x in columns {
        let mut path = vec![end];
        if (x - end.x).abs() > 0.01 {
            path.extend([level, Point { x, y: level.y }]);
        }
        path.push(Point { x, y: top });
        if path.windows(2).all(|s| !blocked(s[0], s[1], &obs)) {
            path.dedup();
            return Some(path);
        }
    }
    // No free column: climb to the first bubble above and stop there.
    let stop = obs
        .iter()
        .filter(|r| end.x > r.l && end.x < r.r && r.t < end.y)
        .map(|r| r.b)
        .fold(top, f32::max);
    (end.y - stop >= 4.0).then(|| vec![end, Point { x: end.x, y: stop }])
}

/// `inset` keeps vertical runs that far from both sides of the viewport.
#[allow(clippy::too_many_arguments)]
fn route_ports(
    source: Box2,
    target: Box2,
    others: &[Box2],
    viewport: Box2,
    inset: f32,
    start: Point,
    end: Point,
    a: Point,
    b: Point,
) -> Option<Vec<Point>> {
    let mut obs: Vec<_> = others.iter().copied().map(|r| r.inflate(PAD)).collect();
    if blocked(start, a, &obs) || blocked(b, end, &obs) {
        return None;
    }
    obs.extend([source.inflate(PAD), target.inflate(PAD)]);
    let mut xs = vec![a.x, b.x, viewport.l + 2.0, viewport.r - 2.0];
    let mut ys = vec![a.y, b.y, viewport.t + 2.0, viewport.b - 2.0];
    for r in &obs {
        xs.extend([r.l - 1.0, r.r + 1.0]);
        ys.extend([r.t - 1.0, r.b + 1.0]);
    }
    xs.retain(|x| *x >= viewport.l && *x <= viewport.r);
    ys.retain(|y| *y >= viewport.t && *y <= viewport.b);
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    xs.dedup();
    ys.dedup();
    if xs.len() * ys.len() > 10000 {
        return None;
    }
    let locate = |p: Point| {
        Some(ys.iter().position(|y| *y == p.y)? * xs.len() + xs.iter().position(|x| *x == p.x)?)
    };
    let begin = locate(a)?;
    let goal = locate(b)?;
    let n = xs.len() * ys.len();
    let point = |i: usize| Point {
        x: xs[i % xs.len()],
        y: ys[i / xs.len()],
    };
    let mut dist = vec![f32::INFINITY; n * 2];
    let mut prev = vec![None; n * 2];
    let mut heap = std::collections::BinaryHeap::new();
    dist[begin * 2] = 0.0;
    heap.push((std::cmp::Reverse(0u64), begin * 2));
    let mut found = None;
    while let Some((std::cmp::Reverse(cost), state)) = heap.pop() {
        let cost = f64::from_bits(cost) as f32;
        if cost > dist[state] {
            continue;
        }
        let i = state / 2;
        let dir = state % 2;
        if i == goal {
            found = Some(state);
            break;
        }
        let x = i % xs.len();
        let y = i / xs.len();
        let mut next = vec![];
        if x > 0 {
            next.push((i - 1, 0));
        }
        if x + 1 < xs.len() {
            next.push((i + 1, 0));
        }
        if y > 0 {
            next.push((i - xs.len(), 1));
        }
        if y + 1 < ys.len() {
            next.push((i + xs.len(), 1));
        }
        for (j, nd) in next {
            let p = point(i);
            let q = point(j);
            if blocked(p, q, &obs) {
                continue;
            }
            if nd == 1 && (p.x < viewport.l + inset || p.x > viewport.r - inset) {
                continue;
            }
            let cost =
                cost + (p.x - q.x).abs() + (p.y - q.y).abs() + if dir != nd { 16.0 } else { 0.0 };
            let ns = j * 2 + nd;
            if cost < dist[ns] {
                dist[ns] = cost;
                prev[ns] = Some(state);
                heap.push((std::cmp::Reverse((cost as f64).to_bits()), ns));
            }
        }
    }
    let mut state = found?;
    let mut path = vec![end, b];
    while state != begin * 2 {
        path.push(point(state / 2));
        state = prev[state]?;
    }
    path.push(a);
    path.push(start);
    path.reverse();
    Some(tidy(path))
}

/// The path without repeated points or points in the middle of a straight
/// piece, so every point left is an end or a corner.
fn tidy(mut path: Vec<Point>) -> Vec<Point> {
    path.dedup();
    if path.len() < 3 {
        return path;
    }
    let mut simplified = vec![path[0]];
    for i in 1..path.len() - 1 {
        let a = *simplified.last().unwrap();
        let b = path[i];
        let c = path[i + 1];
        if !((a.x == b.x && b.x == c.x) || (a.y == b.y && b.y == c.y)) {
            simplified.push(b);
        }
    }
    simplified.push(*path.last().unwrap());
    simplified
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(l: f32, t: f32, rr: f32, b: f32) -> Box2 {
        Box2 { l, t, r: rr, b }
    }
    fn view() -> Box2 {
        r(0., 0., 800., 800.)
    }
    fn tip_of(target: Box2, own: bool) -> Point {
        Point {
            x: if own { target.r + 8.0 } else { target.l - 8.0 },
            y: target.t,
        }
    }
    fn orthogonal(p: &[Point]) -> bool {
        p.windows(2).all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
    }
    fn verticals(p: &[Point]) -> Vec<(f32, f32, f32)> {
        p.windows(2)
            .filter(|p| p[0].x == p[1].x)
            .map(|p| (p[0].x, p[0].y, p[1].y))
            .collect()
    }

    /// The top of the chain icon over a reply's resting stub, 15 pt inside
    /// its corner on the tail's side: where a drawn line ends (#709).
    fn stub_end(target: Box2, own: bool) -> Point {
        Point {
            x: if own {
                target.r - 15.0
            } else {
                target.l + 15.0
            },
            y: target.t - 31.0,
        }
    }

    /// The owner's sketch: an incoming source above, an own reply below
    /// to the right. Out of the source and down one column, the reply's
    /// stub column, onto the chain icon over the stub.
    #[test]
    fn the_sketch_route_is_out_and_down_the_stubs_column() {
        let source = r(186., 170., 470., 400.);
        let target = r(340., 480., 620., 670.);
        let end = stub_end(target, true);
        let path = route_to_tip(
            Box2 {
                r: source.r + 22.,
                ..source
            },
            false,
            target,
            end,
            &[],
            view(),
        )
        .expect("a route");
        assert_eq!(
            path[0],
            Point { x: 492., y: 192. },
            "out of the stub's height"
        );
        assert_eq!(path.last(), Some(&end), "ends on the icon");
        assert!(orthogonal(&path));
        assert_eq!(path.len(), 3, "out, down: {path:?}");
        assert_eq!(verticals(&path), vec![(605., 192., end.y)]);
    }

    /// With own bubbles kept at their place there is no room right of an
    /// own source (right column): its line leaves its left edge and comes
    /// down the stub column of an incoming reply (left column), never
    /// across either bubble.
    #[test]
    fn an_own_source_leaves_its_left_edge_for_a_left_reply() {
        let source = r(300., 100., 700., 200.);
        let target = r(150., 300., 500., 360.);
        let end = stub_end(target, false);
        let path = route_to_tip(
            Box2 {
                l: source.l - 22.,
                ..source
            },
            true,
            target,
            end,
            &[],
            view(),
        )
        .expect("a route");
        assert_eq!(path[0], Point { x: 278., y: 122. }, "out of the left edge");
        assert_eq!(path.last(), Some(&end));
        assert!(orthogonal(&path));
        assert_eq!(verticals(&path), vec![(165., 122., end.y)], "{path:?}");
        assert!(
            path.windows(2)
                .all(|p| !blocked(p[0], p[1], &[source, target]))
        );
    }

    /// An incoming source and an incoming reply in one column: the reply's
    /// stub column lies under the source, so the line runs down the rail
    /// right of the source to just above the reply, across, and drops onto
    /// the icon down the stub's column.
    #[test]
    fn a_stub_column_under_the_source_is_reached_from_the_rail() {
        let source = r(150., 100., 450., 160.);
        let target = r(150., 300., 500., 360.);
        let end = stub_end(target, false);
        let path = route_to_tip(
            Box2 {
                r: source.r + 22.,
                ..source
            },
            false,
            target,
            end,
            &[],
            view(),
        )
        .expect("a route");
        assert_eq!(path.last(), Some(&end));
        assert!(orthogonal(&path));
        let n = path.len();
        assert_eq!(
            path[n - 2].x,
            end.x,
            "the last piece drops down the stub column"
        );
        let long: Vec<_> = verticals(&path)
            .into_iter()
            .filter(|(_, a, b)| (a - b).abs() > PAD + 1.)
            .collect();
        assert_eq!(long.len(), 1, "one rail: {path:?}");
        assert!(
            long[0].0 > source.r + 22.,
            "the rail is right of the source"
        );
    }

    /// A column never sits within the inset of the viewport's edge: an end
    /// too near it is reached by a horizontal approach and a short drop.
    #[test]
    fn the_column_keeps_its_distance_from_the_viewport_edge() {
        let source = r(100., 100., 400., 200.);
        let target = r(500., 300., 770., 380.);
        let tip = tip_of(target, true);
        assert!(tip.x > 800. - EDGE_INSET);
        let end = Point {
            x: tip.x,
            y: tip.y - 31.,
        };
        let path = route_to_tip(
            Box2 {
                r: source.r + 22.,
                ..source
            },
            false,
            target,
            end,
            &[],
            view(),
        )
        .expect("a route");
        assert_eq!(path.last(), Some(&end));
        assert!(orthogonal(&path));
        let n = path.len();
        assert_eq!(path[n - 2].x, end.x, "the last piece drops onto the end");
        assert!(end.y - path[n - 2].y <= PAD + 1., "a short drop: {path:?}");
        for (x, _, _) in verticals(&path[..n - 1]) {
            assert!(
                (EDGE_INSET..=800. - EDGE_INSET).contains(&x),
                "column at {x}"
            );
        }
    }

    #[test]
    fn a_route_to_a_tip_crosses_no_other_bubble() {
        let source = r(100., 100., 400., 160.);
        let target = r(100., 420., 400., 480.);
        let between = r(100., 220., 600., 300.);
        let tip = tip_of(target, false);
        let path = route_to_tip(
            Box2 {
                r: source.r + 22.,
                ..source
            },
            false,
            target,
            tip,
            &[between],
            view(),
        )
        .expect("a route around");
        assert_eq!(path.last(), Some(&tip));
        assert!(path.windows(2).all(|p| !blocked(p[0], p[1], &[between])));
        assert!(
            route_to_tip(
                Box2 {
                    r: source.r + 22.,
                    ..source
                },
                false,
                target,
                tip,
                &[r(0., 220., 800., 300.)],
                view()
            )
            .is_none(),
            "a wall across the view seals it"
        );
    }

    #[test]
    fn a_tip_outside_the_viewport_is_not_routed_to() {
        assert!(
            route_to_tip(
                r(100., 10., 300., 50.),
                false,
                r(100., 100., 300., 200.),
                Point { x: -8., y: 100. },
                &[],
                view()
            )
            .is_none()
        );
    }

    #[test]
    fn the_line_to_the_edge_goes_up_the_gutter_past_bubbles() {
        let chain = r(414., 500., 444., 530.);
        let above = r(414., 300., 760., 400.);
        let path = route_to_edge(chain, &[above], view()).expect("a gutter");
        assert_eq!(path[0], Point { x: 429., y: 500. });
        assert_eq!(path.last().unwrap().y, 0.);
        assert!(
            path.windows(2)
                .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
        );
        assert!(path.windows(2).all(|p| !blocked(p[0], p[1], &[above])));
    }

    #[test]
    fn the_line_to_the_edge_is_straight_when_nothing_is_in_the_way() {
        let path = route_to_edge(r(414., 500., 444., 530.), &[], view()).unwrap();
        assert_eq!(
            path,
            vec![Point { x: 429., y: 500. }, Point { x: 429., y: 0. }]
        );
    }

    #[test]
    fn with_no_free_column_the_line_stops_below_the_bubble_in_its_way() {
        let wall = r(0., 300., 800., 400.);
        let path = route_to_edge(r(414., 500., 444., 530.), &[wall], view()).unwrap();
        assert!(path.iter().all(|p| p.y >= wall.b));
        assert!(path.windows(2).all(|p| !blocked(p[0], p[1], &[wall])));
        assert!(route_to_edge(r(414., 402., 444., 432.), &[wall], view()).is_none());
    }

    #[test]
    fn endpoints_touch_inner_borders_and_segments_are_orthogonal() {
        let p = route(
            r(20., 20., 180., 80.),
            r(196., 200., 390., 270.),
            &[],
            view(),
        )
        .unwrap();
        assert_eq!(p[0].x, 180.);
        assert_eq!(p.last().unwrap().x, 196.);
        assert!(p.windows(2).all(|p| p[0].x == p[1].x || p[0].y == p[1].y));
    }
    #[test]
    fn routes_around_intervening_bubble() {
        let obstacle = r(160., 100., 350., 180.);
        let p = route(
            r(20., 20., 180., 80.),
            r(196., 220., 390., 290.),
            &[obstacle],
            view(),
        )
        .unwrap();
        assert!(
            p.windows(2)
                .all(|s| !blocked(s[0], s[1], &[obstacle.inflate(3.)]))
        );
    }
    /// Issue 3 on #709: from an own source's icon in the outer gutter, the
    /// line runs down the gutter past the run below it, across just above
    /// the reply's icon and onto it; a bubble in the way, or an end that is
    /// not below the icon, gives no route.
    #[test]
    fn the_gutter_route_runs_down_past_the_run_then_across_onto_the_end() {
        let icon = Point { x: 786., y: 130. };
        let end = Point { x: 60., y: 300. };
        let run = r(500., 150., 772., 190.);
        let p = route_down_gutter(icon, end, &[run], view()).unwrap();
        assert_eq!(
            p,
            vec![
                icon,
                Point { x: 786., y: 292. },
                Point { x: 60., y: 292. },
                end
            ]
        );
        let across = r(30., 280., 200., 295.);
        assert!(route_down_gutter(icon, end, &[run, across], view()).is_none());
        let in_gutter = r(500., 200., 790., 240.);
        assert!(route_down_gutter(icon, end, &[in_gutter], view()).is_none());
        assert!(route_down_gutter(icon, Point { x: 60., y: 120. }, &[], view()).is_none());
    }
    #[test]
    fn offscreen_or_sealed_route_returns_none() {
        assert!(
            route(
                r(-10., 0., 100., 50.),
                r(200., 200., 300., 250.),
                &[],
                view()
            )
            .is_none()
        );
        assert!(
            route(
                r(20., 20., 180., 80.),
                r(196., 220., 390., 290.),
                &[r(0., 90., 800., 200.)],
                view()
            )
            .is_none()
        );
    }
}
