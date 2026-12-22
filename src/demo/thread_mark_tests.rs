//! A message of a loaded thread has one mark, beside its bubble. Pointing
//! at the mark, or focusing it, keeps the thread bright and dims the other
//! messages; pointing at the bubble does nothing to the thread.

use super::tests::{app, frame_labels_sized, messages_viewport, midday_clock, rect_of};
use super::*;
use egui::epaint::{ClippedShape, Shape};

/// Tall enough for the whole `thread-marks` page.
const WINDOW: egui::Vec2 = egui::vec2(1180.0, 1000.0);
/// The rows of the `thread-marks` page: its thread of four, its thread of
/// two and the rest.
const LONG: [&str; 4] = ["mark-0", "mark-1", "mark-4", "mark-6"];
const SHORT: [&str; 2] = ["mark-5", "mark-9"];
const PLAIN: [&str; 4] = ["mark-2", "mark-3", "mark-7", "mark-8"];
/// Half the side of a mark's target.
const HALF: f32 = 13.0;

struct Page {
    app: App,
    ctx: egui::Context,
    chat: String,
    size: egui::Vec2,
    shapes: Vec<ClippedShape>,
    labels: Vec<(String, egui::Pos2)>,
}

impl Page {
    fn open(page: &str, size: egui::Vec2) -> Self {
        let mut app = app();
        apply_flags(&mut app, Some(page));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let chat = app.open_chat.clone().unwrap();
        let mut page = Self {
            app,
            ctx,
            chat,
            size,
            shapes: Vec::new(),
            labels: Vec::new(),
        };
        page.run(Vec::new(), 8);
        page
    }

    /// `frames` frames of 1/60 s, the first with `events`.
    fn run(&mut self, mut events: Vec<egui::Event>, frames: usize) {
        for _ in 0..frames {
            (self.shapes, self.labels) = frame_labels_sized(
                &mut self.app,
                &self.ctx,
                self.size,
                std::mem::take(&mut events),
            );
        }
    }

    fn point_at(&mut self, at: egui::Pos2, frames: usize) {
        self.run(vec![egui::Event::PointerMoved(at)], frames);
    }

    fn bubble(&self, id: &str) -> egui::Rect {
        rect_of(&self.ctx, &self.chat, id, "rect").unwrap_or_else(|| panic!("{id} is drawn"))
    }

    /// The centre of every control that opens a thread.
    fn marks(&self) -> Vec<egui::Pos2> {
        self.labels
            .iter()
            .filter(|(label, _)| label.starts_with("Open thread"))
            .map(|(_, at)| *at)
            .collect()
    }

    /// The controls that open a thread, level with this message's bubble.
    fn marks_of(&self, id: &str) -> Vec<egui::Pos2> {
        let body = self.bubble(id).y_range();
        let level = |at: &egui::Pos2| body.contains(at.y);
        self.marks().into_iter().filter(level).collect()
    }

    fn mark(&self, id: &str) -> egui::Pos2 {
        let marks = self.marks_of(id);
        *marks
            .first()
            .unwrap_or_else(|| panic!("{id} has a mark level with its bubble"))
    }

    /// The most opaque text painted in this message's bubble, 0 to 1.
    fn ink(&self, id: &str) -> f32 {
        fn walk(shape: &Shape, body: egui::Rect, most: &mut u8) {
            match shape {
                Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, body, most)),
                Shape::Text(text) if body.contains(shape.visual_bounding_rect().center()) => {
                    let fallback = text.override_text_color.unwrap_or(text.fallback_color);
                    for row in &text.galley.rows {
                        for vertex in &row.visuals.mesh.vertices {
                            let color = if vertex.color == egui::Color32::PLACEHOLDER
                                || text.override_text_color.is_some()
                            {
                                fallback
                            } else {
                                vertex.color
                            };
                            *most = (*most).max(color.a());
                        }
                    }
                }
                _ => {}
            }
        }
        let body = self.bubble(id);
        let mut most = 0;
        for clipped in &self.shapes {
            walk(&clipped.shape, body, &mut most);
        }
        f32::from(most) / 255.0
    }

    fn assert_bright(&self, ids: &[&str], what: &str) {
        for id in ids {
            let ink = self.ink(id);
            assert!(ink > 0.95, "{id} stays bright {what}: {ink}");
        }
    }

    fn assert_dimmed(&self, ids: &[&str], what: &str) {
        for id in ids {
            let ink = self.ink(id);
            assert!((0.38..0.52).contains(&ink), "{id} is dimmed {what}: {ink}");
        }
    }

    fn assert_all_bright(&self, what: &str) {
        for ids in [&LONG[..], &SHORT, &PLAIN] {
            self.assert_bright(ids, what);
        }
    }

    /// Where the tooltips now shown are.
    fn tip_rects(&self) -> Vec<egui::Rect> {
        self.ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|layer| layer.order == egui::Order::Tooltip)
                .filter_map(|layer| m.area_rect(layer.id))
                .collect()
        })
    }

    /// The text of the tooltips now shown.
    fn tips(&self) -> Vec<String> {
        fn walk(shape: &Shape, tip: egui::Rect, out: &mut Vec<String>) {
            match shape {
                Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, tip, out)),
                Shape::Text(text) if tip.contains(shape.visual_bounding_rect().center()) => {
                    out.push(text.galley.text().to_owned());
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for tip in self.tip_rects() {
            for clipped in &self.shapes {
                walk(&clipped.shape, tip, &mut out);
            }
        }
        out
    }
}

/// The sharp lines that join originals to their replies: open 2 pt paths in
/// the accent colour.
fn lines(page: &Page) -> Vec<Vec<egui::Pos2>> {
    fn walk(shape: &Shape, accent: egui::Color32, out: &mut Vec<Vec<egui::Pos2>>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, accent, out)),
            Shape::LineSegment { points, stroke }
                if stroke.width == 2.0 && stroke.color == accent =>
            {
                out.push(points.to_vec());
            }
            Shape::Path(path)
                if !path.closed
                    && path.stroke.width == 2.0
                    && path.stroke.color == egui::epaint::ColorMode::Solid(accent) =>
            {
                out.push(path.points.clone());
            }
            _ => {}
        }
    }
    let accent = page.app.conversation_palette().accent;
    let mut out = Vec::new();
    for clipped in &page.shapes {
        walk(&clipped.shape, accent, &mut out);
    }
    // The sidebar has controls in the same colour.
    let messages = messages_viewport(&page.app);
    out.retain(|line| line.iter().all(|at| messages.contains(*at)));
    out
}

/// The places of the lines gone soft: see-through meshes in the green of the
/// accent.
fn soft_lines(page: &Page) -> Vec<egui::Rect> {
    fn walk(shape: &Shape, out: &mut Vec<egui::Rect>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            Shape::Mesh(mesh)
                if mesh.vertices.iter().any(|vertex| vertex.color.g() > 20)
                    && mesh.vertices.iter().all(|vertex| {
                        let [r, g, b, a] = vertex.color.to_array();
                        a < 80 && (a == 0 || (r == 0 && g >= b))
                    }) =>
            {
                out.push(mesh.calc_bounds());
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &page.shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Whether a sharp line comes up to this place.
fn reaches(lines: &[Vec<egui::Pos2>], at: egui::Pos2) -> bool {
    lines.iter().flatten().any(|p| p.distance(at) < 18.0)
}

#[test]
fn each_thread_message_has_one_mark_beside_its_first_line() {
    let _clock = midday_clock();
    for size in [WINDOW, egui::vec2(560.0, 1000.0)] {
        let page = Page::open("thread-marks", size);
        for id in LONG.iter().chain(&SHORT) {
            let body = page.bubble(id);
            let marks = page.marks_of(id);
            assert_eq!(marks.len(), 1, "{id} has one mark at {size:?}: {marks:?}");
            let at = marks[0];
            assert!(
                at.y > body.top() && at.y < body.top() + 24.0,
                "{id}'s mark {at:?} is level with the first line of {body:?}"
            );
            let own = page.app.conversations[&page.chat]
                .message(id)
                .unwrap()
                .from_me;
            let off = if own {
                body.left() - at.x
            } else {
                at.x - body.right()
            };
            assert!(
                off > HALF && off < 24.0,
                "{id}'s mark {at:?} is beside the inner side of {body:?}"
            );
            let target = egui::Rect::from_center_size(at, egui::Vec2::splat(2.0 * HALF));
            assert!(
                messages_viewport(&page.app).contains_rect(target),
                "{id}'s mark {target:?} fits the conversation at {size:?}"
            );
        }
        for id in PLAIN {
            let marks = page.marks_of(id);
            assert!(marks.is_empty(), "{id} is in no thread: {marks:?}");
        }
        assert_eq!(page.marks().len(), LONG.len() + SHORT.len());
    }
}

#[test]
fn a_reply_keeps_no_empty_space_above_it() {
    let _clock = midday_clock();
    let page = Page::open("thread-marks", WINDOW);
    let gap = |above: &str, below: &str| page.bubble(below).top() - page.bubble(above).bottom();
    let plain = gap("mark-2", "mark-3");
    for (above, below) in [("mark-0", "mark-1"), ("mark-8", "mark-9")] {
        let gap = gap(above, below);
        assert!(
            (gap - plain).abs() < 1.0,
            "the reply {below} is {gap} pt below {above}, other messages {plain} pt"
        );
    }
}

#[test]
fn pointing_at_a_bubble_does_nothing_to_its_thread() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    assert_eq!(lines(&page).len(), 0, "nothing is drawn at rest");
    for id in ["mark-1", "mark-4"] {
        let at = page.bubble(id).center();
        page.point_at(at, 4);
        assert_eq!(lines(&page).len(), 0, "no line leaves {id}");
        page.run(Vec::new(), 30);
        page.assert_bright(&PLAIN, &format!("while the pointer is on {id}"));
    }
}

#[test]
fn resting_on_a_mark_dims_the_messages_outside_its_thread() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    page.assert_all_bright("at rest");
    // From the middle of the thread, both ends of it are found.
    for id in ["mark-0", "mark-4", "mark-6"] {
        let at = page.mark(id);
        page.point_at(at, 4);
        page.assert_all_bright("as the pointer passes a mark");
        page.run(Vec::new(), 16);
        page.assert_bright(&LONG, &format!("with the pointer on {id}'s mark"));
        page.assert_dimmed(&PLAIN, &format!("with the pointer on {id}'s mark"));
        page.assert_dimmed(&SHORT, &format!("with the pointer on {id}'s mark"));
        page.point_at(
            messages_viewport(&page.app).left_top() + egui::vec2(6.0, 6.0),
            3,
        );
        page.assert_all_bright("once the pointer has left");
    }
}

/// Its lines show what each reply answers. In a narrow window, where the
/// bubbles overlap sideways, they reach the same marks.
#[test]
fn resting_on_a_mark_joins_each_reply_to_its_original() {
    let _clock = midday_clock();
    for size in [WINDOW, egui::vec2(560.0, 1000.0)] {
        let mut page = Page::open("thread-marks", size);
        let at = page.mark("mark-4");
        page.point_at(at, 4);
        assert_eq!(lines(&page).len(), 0, "none as the pointer passes");
        page.run(Vec::new(), 16);
        let drawn = lines(&page);
        for id in LONG {
            assert!(
                reaches(&drawn, page.mark(id)),
                "a line reaches {id}'s mark at {size:?}: {drawn:?}"
            );
        }
        for id in SHORT {
            assert!(
                !reaches(&drawn, page.mark(id)),
                "no line reaches {id}'s mark at {size:?}"
            );
        }
        let outside = messages_viewport(&page.app).left_top() + egui::vec2(6.0, 6.0);
        page.point_at(outside, 3);
        assert_eq!(lines(&page).len(), 0, "none once the pointer has left");
    }
}

/// A line stays off every message: the thread's own bubbles hide it, and
/// under a dimmed one it is soft, so the text over it can be read.
#[test]
fn a_line_is_soft_under_a_dimmed_message() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", egui::vec2(560.0, 1000.0));
    assert_eq!(soft_lines(&page).len(), 0, "none at rest");
    let at = page.mark("mark-1");
    page.point_at(at, 20);
    let drawn = lines(&page);
    assert!(!drawn.is_empty(), "the thread has lines");
    for id in LONG.iter().chain(&SHORT).chain(&PLAIN) {
        let body = page.bubble(id).shrink(1.0);
        for ends in drawn.iter().flat_map(|line| line.windows(2)) {
            let crossed = egui::Rect::from_two_pos(ends[0], ends[1]);
            assert!(
                !crossed.intersects(body),
                "a sharp line {ends:?} is on {id}"
            );
        }
    }
    // The line from mark-1 down to mark-4 passes under mark-2.
    let body = page.bubble("mark-2");
    let soft = soft_lines(&page);
    assert!(
        soft.iter()
            .any(|place| (place.top() - body.top()).abs() < 1.0
                && (place.bottom() - body.bottom()).abs() < 1.0),
        "a soft line crosses {body:?}: {soft:?}"
    );
}

/// The lines are under the messages, not over them.
#[test]
fn the_lines_are_painted_before_the_messages() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let at = page.mark("mark-1");
    page.point_at(at, 20);
    let accent = page.app.conversation_palette().accent;
    let messages = messages_viewport(&page.app);
    let body = page.bubble("mark-0");
    let line = page.shapes.iter().position(|clipped| {
        let mut shapes = vec![&clipped.shape];
        if !messages.contains_rect(clipped.shape.visual_bounding_rect()) {
            return false;
        }
        while let Some(shape) = shapes.pop() {
            match shape {
                Shape::Vec(inner) => shapes.extend(inner),
                Shape::Path(path)
                    if path.stroke.color == egui::epaint::ColorMode::Solid(accent) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    });
    let text = page.shapes.iter().position(|clipped| {
        matches!(&clipped.shape, Shape::Text(_))
            && body.contains(clipped.shape.visual_bounding_rect().center())
    });
    assert!(line.is_some(), "the thread has lines");
    assert!(
        line < text,
        "lines at {line:?}, the first message at {text:?}"
    );
}

/// A mark is easy to hit: its target starts at the bubble's edge, is as tall
/// as a one-line bubble, and never takes the next message of the run.
#[test]
fn a_mark_can_be_hit_from_the_bubbles_edge_outwards() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    for (id, own) in [("mark-4", false), ("mark-6", true)] {
        let body = page.bubble(id);
        for out in [1.0, 38.0] {
            for y in [body.top() + 1.0, body.bottom() - 1.0] {
                let x = if own {
                    body.left() - out
                } else {
                    body.right() + out
                };
                page.point_at(egui::pos2(x, y), 20);
                let place = format!("{out} pt beside {id}, at y {y} of {body:?}");
                page.assert_bright(&LONG, &place);
                page.assert_dimmed(&SHORT, &place);
                page.assert_dimmed(&PLAIN, &place);
            }
        }
    }
}

#[test]
fn focusing_a_mark_dims_the_messages_outside_its_thread() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    let mark = crate::ui::conversation::bubble_id(&page.chat, "mark-9").with("chain-open-thread");
    page.ctx.memory_mut(|m| m.request_focus(mark));
    page.run(Vec::new(), 4);
    page.assert_bright(&SHORT, "with its mark focused");
    page.assert_dimmed(&LONG, "with another thread's mark focused");
    page.assert_dimmed(&PLAIN, "with a mark focused");
    page.ctx.memory_mut(|m| m.surrender_focus(mark));
    page.run(Vec::new(), 4);
    page.assert_all_bright("once the focus has left");

    page.ctx.memory_mut(|m| m.request_focus(mark));
    page.run(Vec::new(), 2);
    page.run(
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        1,
    );
    let scope = crate::ui::reply_threads::scope(&page.app, std::slice::from_ref(&page.chat));
    let open = page
        .ctx
        .data(|d| d.get_temp::<crate::ui::reply_threads::Key>(scope));
    assert!(open.is_some(), "Enter on a focused mark opens its thread");
}

/// Where a run's newer bubble meets the older one, the older one is painted
/// again: it keeps its own brightness, not the newer one's.
#[test]
fn the_bubbles_of_a_run_dim_one_by_one() {
    fn fills(shape: &Shape, body: egui::Rect, out: &mut Vec<u8>) {
        let of_body = shape.visual_bounding_rect().expand(1.0).contains_rect(body)
            && body
                .expand(14.0)
                .contains_rect(shape.visual_bounding_rect());
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| fills(s, body, out)),
            Shape::Path(path) if of_body => out.push(path.fill.a()),
            Shape::Rect(rect) if of_body => out.push(rect.fill.a()),
            _ => {}
        }
    }
    let _clock = midday_clock();
    let mut page = Page::open("run-reply-other", WINDOW);
    let fill = |page: &Page, id: &str| {
        let mut out = Vec::new();
        for clipped in &page.shapes {
            fills(&clipped.shape, page.bubble(id), &mut out);
        }
        let most = out.into_iter().max();
        f32::from(most.unwrap_or_else(|| panic!("{id}'s bubble is painted"))) / 255.0
    };
    let rest: Vec<f32> = ["run-1", "run-2", "run-3"].map(|id| fill(&page, id)).into();
    let at = page.mark("run-2");
    page.point_at(at, 20);
    for (index, id) in ["run-1", "run-2", "run-3"].into_iter().enumerate() {
        let share = fill(&page, id) / rest[index];
        if id == "run-2" {
            assert!(share > 0.95, "{id} stays bright: {share}");
        } else {
            assert!((0.38..0.52).contains(&share), "{id} is dimmed: {share}");
        }
    }
}

/// A mark on a picture opens the thread, not the picture.
#[test]
fn a_click_on_a_pictures_mark_opens_its_thread() {
    let _clock = midday_clock();
    let mut page = Page::open("thread-marks-album", WINDOW);
    let tile = crate::ui::conversation::album_tile_id(&page.chat, "album-0");
    let tile = page.ctx.read_response(tile).unwrap().rect;
    let marks = page.marks();
    let at = marks.iter().find(|at| tile.contains(**at));
    let at = *at.unwrap_or_else(|| panic!("a mark on the picture {tile:?}: {marks:?}"));
    page.point_at(at, 2);
    for pressed in [true, false] {
        page.run(
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            1,
        );
    }
    let scope = crate::ui::reply_threads::scope(&page.app, std::slice::from_ref(&page.chat));
    let open = page
        .ctx
        .data(|d| d.get_temp::<crate::ui::reply_threads::Key>(scope));
    assert_eq!(open.map(|key| key.id).as_deref(), Some("album-0"));
}

/// The tip says what the dimmed conversation cannot show: the original
/// that is scrolled out of view. With the original in view there is none.
#[test]
fn a_mark_names_the_original_only_when_it_is_out_of_view() {
    let _clock = midday_clock();
    let mut own = std::collections::HashSet::new();
    for size in [
        egui::vec2(1180.0, 440.0),
        egui::vec2(1180.0, 520.0),
        egui::vec2(560.0, 440.0),
    ] {
        for index in 0..10 {
            let id = format!("mark-{index}");
            let mut page = Page::open("thread-marks", size);
            let view = messages_viewport(&page.app);
            let place = |page: &Page, id: &str| rect_of(&page.ctx, &page.chat, id, "rect");
            let row = page.app.conversations[&page.chat]
                .message(&id)
                .unwrap()
                .clone();
            let Some(original) = &row.quoted else {
                continue;
            };
            if place(&page, &original.id).is_some_and(|rect| rect.intersects(view))
                || !place(&page, &id).is_some_and(|rect| view.contains_rect(rect))
            {
                continue;
            }
            own.insert(row.from_me);
            page.point_at(page.mark(&id), 40);
            let tips = page.tips();
            assert!(
                tips.len() == 1 && tips[0].ends_with(&format!(": {}", original.summary)),
                "the tip of {id} names the sender and the first line of {:?}: {tips:?}",
                original.summary
            );
            let tip = page.tip_rects()[0];
            assert!(view.contains_rect(tip), "{tip:?} stays in {view:?}");
            if size.x < 600.0 {
                // The tip is wider than the space beside the bubbles.
                continue;
            }
            for row in &page.app.conversations[&page.chat].messages {
                if let Some(bubble) = place(&page, &row.id).filter(|b| b.intersects(view)) {
                    assert!(
                        !tip.intersects(bubble),
                        "the tip {tip:?} of {id} covers {} {bubble:?} at {size:?}",
                        row.id
                    );
                }
            }
        }
    }
    assert_eq!(own.len(), 2, "an own reply and an incoming one were read");

    let mut page = Page::open("thread-marks", WINDOW);
    page.point_at(page.mark("mark-4"), 40);
    assert_eq!(page.tips(), Vec::<String>::new(), "the original is in view");
}

/// A run of own messages keeps its spacing when a message in its middle
/// has a reply (issue 3 on #709).
#[test]
fn a_run_stays_together_when_its_middle_message_has_a_reply() {
    let _clock = midday_clock();
    for name in ["run-reply-other", "run-reply-own"] {
        for width in [1180.0, 700.0] {
            let page = Page::open(name, egui::vec2(width, 1000.0));
            let [one, two, three] = ["run-1", "run-2", "run-3"].map(|id| page.bubble(id));
            let above = two.top() - one.bottom();
            let below = three.top() - two.bottom();
            assert!(
                (below - above).abs() < 1.0,
                "{name} at {width}: {above} pt above the middle message, {below} pt below it"
            );
        }
    }
}

/// The thread view shows the thread itself: it has no marks, whether it
/// fills a narrow window or floats over a wide one's conversation.
#[test]
fn the_thread_view_has_no_marks() {
    let _clock = midday_clock();
    for width in [540.0, 1180.0] {
        let mut page = Page::open("thread-marks", egui::vec2(width, 1000.0));
        let at = page.mark("mark-1");
        page.point_at(at, 2);
        for pressed in [true, false] {
            page.run(
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
                1,
            );
        }
        page.run(Vec::new(), 6);
        assert!(crate::ui::reply_threads::active(&page.ctx), "it is open");
        let marks = page
            .labels
            .iter()
            .filter(|(label, _)| label.starts_with("Open thread replying to"))
            .count();
        // The conversation behind the floating thread keeps its own.
        let behind = if width > 600.0 { 4 } else { 0 };
        assert_eq!(marks, behind, "at {width}");
    }
}

/// The grid of quick reactions opens beside the bubble, where the mark is:
/// it leaves the mark visible and free to point at.
#[test]
fn the_quick_actions_leave_the_mark_free() {
    let _clock = midday_clock();
    for id in ["mark-0", "mark-4", "mark-1", "mark-9"] {
        let mut page = Page::open("thread-marks", WINDOW);
        let at = page.mark(id);
        let bubble = page.bubble(id);
        page.point_at(bubble.center(), 30);
        let area = crate::ui::conversation::bubble_id(&page.chat, id).with("hover-actions");
        let grid = page
            .ctx
            .memory(|m| m.area_rect(area))
            .unwrap_or_else(|| panic!("the quick actions of {id} open"));
        let mark = egui::Rect::from_center_size(at, egui::Vec2::splat(2.0 * HALF));
        assert!(
            !grid.intersects(mark),
            "the quick actions {grid:?} of {id} cover its mark {mark:?}"
        );
    }
}

#[test]
fn a_picture_of_an_album_has_its_mark_on_its_own_tile() {
    let _clock = midday_clock();
    let page = Page::open("thread-marks-album", egui::vec2(1180.0, 1000.0));
    let marks = page.marks();
    // The pictures, and the text messages at the other ends.
    assert_eq!(marks.len(), 4, "{marks:?}");
    for (index, marked) in [(0, true), (1, false), (2, false), (3, true)] {
        let tile = crate::ui::conversation::album_tile_id(&page.chat, &format!("album-{index}"));
        let tile = page
            .ctx
            .read_response(tile)
            .expect("the tile is drawn")
            .rect;
        let on_tile = marks.iter().filter(|at| tile.contains(**at)).count();
        assert_eq!(
            on_tile,
            usize::from(marked),
            "marks on picture {index} at {tile:?}: {marks:?}"
        );
    }
}
