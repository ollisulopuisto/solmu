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
        x: start.x + sign * (PAD + 1.0),
        y: start.y,
    };
    let b = Point {
        x: end.x - sign * (PAD + 1.0),
        y: end.y,
    };
    route_ports(source, target, others, viewport, start, end, a, b)
}

/// Route to the top of the reply's chain, not a guessed body midpoint.
pub fn route_to_chain(
    source: Box2,
    target: Box2,
    chain: Box2,
    others: &[Box2],
    viewport: Box2,
) -> Option<Vec<Point>> {
    if [source, target, chain]
        .iter()
        .any(|r| r.l < viewport.l || r.r > viewport.r || r.t < viewport.t || r.b > viewport.b)
    {
        return None;
    }
    let end = Point {
        x: (chain.l + chain.r) / 2.0,
        y: chain.t,
    };
    // Always the right edge, level with the source's stub: the stub says
    // "there are replies" there, and the line grows out of it.
    let start = Point {
        x: source.r,
        y: (source.t + STUB_DROP).min((source.t + source.b) / 2.0),
    };
    // A source in the right-hand column leaves only a narrow margin to its
    // right: the first corridor then runs just inside the viewport instead
    // of giving up, or nothing would be drawn from such a source at all.
    let a = Point {
        x: (start.x + PAD + 1.0).min(viewport.r - 2.0).max(start.x),
        y: start.y,
    };
    let b = Point {
        x: end.x,
        y: end.y - PAD - 1.0,
    };
    if [start, end, a, b]
        .iter()
        .any(|p| p.x < viewport.l || p.x > viewport.r || p.y < viewport.t || p.y > viewport.b)
    {
        return None;
    }
    // The box the line must keep clear of ends a padding short of its first
    // corridor, which a narrow margin may have squeezed against the edge.
    let source = Box2 {
        r: source.r.min(a.x - PAD - 1.0),
        ..source
    };
    route_ports(source, target, others, viewport, start, end, a, b).or_else(|| {
        // A nearby bubble may leave room for the chain but not for the
        // extra eight-pixel approach above it. End at the same visible
        // chain port rather than silently dropping an otherwise safe route.
        route_ports(source, target, others, viewport, start, end, a, end)
    })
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

#[allow(clippy::too_many_arguments)]
fn route_ports(
    source: Box2,
    target: Box2,
    others: &[Box2],
    viewport: Box2,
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
    path.dedup();
    let mut simplified = vec![path[0]];
    for i in 1..path.len() - 1 {
        let a = *simplified.last().unwrap();
        let b = path[i];
        let c = path[i + 1];
        if !((a.x == b.x && b.x == c.x) || (a.y == b.y && b.y == c.y)) {
            simplified.push(b);
        }
    }
    simplified.push(end);
    Some(simplified)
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
    #[test]
    fn chain_port_is_exact_and_outer_route_avoids_reply_body() {
        let source = r(350., 20., 600., 90.);
        let target = r(90., 300., 400., 410.);
        let chain = r(60., 264., 90., 294.);
        let p = route_to_chain(source, target, chain, &[], view()).unwrap();
        assert_eq!(*p.last().unwrap(), Point { x: 75., y: 264. });
        assert!(p.windows(2).all(|p| p[0].x == p[1].x || p[0].y == p[1].y));
        assert!(p.windows(2).all(|p| !blocked(p[0], p[1], &[target])));
    }
    #[test]
    fn a_line_always_leaves_the_right_edge_even_when_both_ends_are_on_the_left() {
        // Both bubbles on the left, the reply's chain at its left edge.
        let source = r(70., 100., 320., 200.);
        let target = r(70., 260., 320., 340.);
        let chain = r(70., 224., 100., 254.);
        let path = route_to_chain(source, target, chain, &[], view()).expect("a route");
        assert_eq!(path[0].x, source.r, "leaves the source's right edge");
        assert_eq!(path.last(), Some(&Point { x: 85., y: 224. }));
        assert!(
            path.windows(2)
                .all(|p| p[0].x == p[1].x || p[0].y == p[1].y)
        );
        assert!(
            path.windows(2)
                .all(|p| !blocked(p[0], p[1], &[source, target]))
        );
    }
    #[test]
    fn a_right_side_parent_with_a_left_side_reply_also_leaves_its_right_edge() {
        let source = r(350., 20., 600., 90.);
        let target = r(90., 300., 400., 410.);
        let chain = r(60., 264., 90., 294.);
        let path = route_to_chain(source, target, chain, &[], view()).expect("a route");
        assert_eq!(path[0].x, source.r);
    }
    #[test]
    fn the_line_starts_level_with_the_stub_not_at_the_middle() {
        // Level with the stub: 22 px below the top, or the middle of a short bubble.
        let tall = r(70., 100., 320., 300.);
        let short = r(70., 100., 320., 130.);
        let target = r(70., 400., 320., 480.);
        let chain = r(70., 364., 100., 394.);
        let from_tall = route_to_chain(tall, target, chain, &[], view()).unwrap();
        let from_short = route_to_chain(short, target, chain, &[], view()).unwrap();
        assert_eq!(from_tall[0], Point { x: tall.r, y: 122. });
        assert_eq!(
            from_short[0],
            Point {
                x: short.r,
                y: 115.
            }
        );
    }
    #[test]
    fn tight_reply_stack_can_reach_the_chain_without_extra_approach_space() {
        let source = r(50., 50., 350., 100.);
        let target = r(300., 300., 500., 350.);
        let chain = r(470., 264., 500., 294.);
        let previous = r(300., 210., 500., 251.);
        let path = route_to_chain(source, target, chain, &[previous], view())
            .expect("the visible chain has a clear route around the preceding reply");
        assert_eq!(path.last(), Some(&Point { x: 485., y: 264. }));
        assert!(
            path.windows(2)
                .all(|p| !blocked(p[0], p[1], &[previous.inflate(PAD), target]))
        );
    }

    #[test]
    fn fallback_never_crosses_a_bubble_covering_the_chain() {
        assert!(
            route_to_chain(
                r(50., 50., 350., 100.),
                r(300., 300., 500., 350.),
                r(470., 264., 500., 294.),
                &[r(300., 210., 500., 270.)],
                view()
            )
            .is_none()
        );
    }

    #[test]
    fn a_source_in_the_right_margin_still_routes_down_to_its_reply() {
        // The parent-end icon leaves only 4 px before the edge of the view.
        let source = r(1000., 200., 1176., 260.);
        let target = r(414., 500., 700., 560.);
        let chain = r(414., 464., 444., 494.);
        let path = route_to_chain(source, target, chain, &[], r(0., 0., 1180., 800.))
            .expect("a route through the margin");
        assert_eq!(path.last(), Some(&Point { x: 429., y: 464. }));
        assert!(path.iter().all(|p| p.x <= 1180.));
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
    fn chain_outside_viewport_is_not_routed_to() {
        assert!(
            route_to_chain(
                r(100., 10., 300., 50.),
                r(100., 100., 300., 200.),
                r(-40., 64., -10., 94.),
                &[],
                view()
            )
            .is_none()
        );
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
