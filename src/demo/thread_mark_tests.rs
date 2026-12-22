//! A message of a loaded thread has one mark, beside its bubble. Pointing
//! at the mark, or focusing it, keeps the thread bright and dims the other
//! messages; pointing at the bubble does nothing to the thread.

use super::tests::{app, connector_clock, frame_labels_sized, messages_viewport, rect_of};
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

    /// The controls that open a thread nearest to this message: level with
    /// its bubble, or in the space over it.
    fn marks_of(&self, id: &str) -> Vec<egui::Pos2> {
        let body = self.bubble(id);
        self.marks()
            .into_iter()
            .filter(|at| at.y > body.top() - 48.0 && at.y < body.bottom())
            .collect()
    }

    /// The message's own mark: the one level with its bubble.
    fn mark(&self, id: &str) -> egui::Pos2 {
        let body = self.bubble(id);
        self.marks()
            .into_iter()
            .find(|at| body.y_range().contains(at.y))
            .unwrap_or_else(|| panic!("{id} has a mark level with its bubble {body:?}"))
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
        let tips: Vec<egui::Rect> = self.ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|layer| layer.order == egui::Order::Tooltip)
                .filter_map(|layer| m.area_rect(layer.id))
                .collect()
        });
        let mut out = Vec::new();
        for tip in tips {
            for clipped in &self.shapes {
                walk(&clipped.shape, tip, &mut out);
            }
        }
        out
    }
}

/// Lines and dots of the kind that used to join replies to originals.
fn lines(shapes: &[ClippedShape]) -> usize {
    fn walk(shape: &Shape) -> usize {
        match shape {
            Shape::Vec(shapes) => shapes.iter().map(walk).sum(),
            Shape::LineSegment { stroke, .. } => usize::from((stroke.width - 1.8).abs() < 0.01),
            Shape::CubicBezier(curve) => usize::from((curve.stroke.width - 1.8).abs() < 0.01),
            Shape::Circle(circle) => usize::from((circle.radius - 1.2).abs() < 0.01),
            _ => 0,
        }
    }
    shapes.iter().map(|clipped| walk(&clipped.shape)).sum()
}

#[test]
fn each_thread_message_has_one_mark_beside_its_first_line() {
    let _clock = connector_clock();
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
            let body = page.bubble(id);
            assert!(
                !marks.iter().any(|at| body.y_range().contains(at.y)),
                "{id} is in no thread: {marks:?}"
            );
        }
        assert_eq!(page.marks().len(), LONG.len() + SHORT.len());
    }
}

#[test]
fn a_reply_keeps_no_empty_space_above_it() {
    let _clock = connector_clock();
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
    let _clock = connector_clock();
    let mut page = Page::open("thread-marks", WINDOW);
    assert_eq!(lines(&page.shapes), 0, "nothing is drawn at rest");
    for id in ["mark-1", "mark-4"] {
        let at = page.bubble(id).center();
        page.point_at(at, 4);
        assert_eq!(lines(&page.shapes), 0, "no line leaves {id}");
        page.run(Vec::new(), 30);
        page.assert_bright(&PLAIN, &format!("while the pointer is on {id}"));
    }
}

#[test]
fn resting_on_a_mark_dims_the_messages_outside_its_thread() {
    let _clock = connector_clock();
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
        assert_eq!(lines(&page.shapes), 0, "no line is drawn");
        page.point_at(
            messages_viewport(&page.app).left_top() + egui::vec2(6.0, 6.0),
            3,
        );
        page.assert_all_bright("once the pointer has left");
    }
}

#[test]
fn focusing_a_mark_dims_the_messages_outside_its_thread() {
    let _clock = connector_clock();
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
    let _clock = connector_clock();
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
    let _clock = connector_clock();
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

/// The tip says what the thread view cannot show from here: the original
/// that is scrolled out of view. With the original in view there is none.
#[test]
fn a_mark_names_the_original_only_when_it_is_out_of_view() {
    let _clock = connector_clock();
    let mut page = Page::open("thread-marks", egui::vec2(1180.0, 440.0));
    let view = messages_viewport(&page.app);
    let rows = page.app.conversations[&page.chat].messages.clone();
    let seen = |page: &Page, id: &str| {
        rect_of(&page.ctx, &page.chat, id, "rect").is_some_and(|rect| rect.intersects(view))
    };
    let reply = rows
        .iter()
        .find(|row| {
            row.quoted
                .as_ref()
                .is_some_and(|quote| !seen(&page, &quote.id))
                && rect_of(&page.ctx, &page.chat, &row.id, "rect")
                    .is_some_and(|rect| view.contains_rect(rect))
        })
        .expect("a reply is in view and its original is not");
    let at = page.mark(&reply.id);
    page.point_at(at, 40);
    let tips = page.tips();
    let original = reply.quoted.as_ref().unwrap();
    assert!(
        tips.len() == 1 && tips[0].contains(&original.summary) && tips[0].contains(": "),
        "the tip names the sender and the first line of {:?}: {tips:?}",
        original.summary
    );

    let mut page = Page::open("thread-marks", WINDOW);
    let at = page.mark("mark-4");
    page.point_at(at, 40);
    assert_eq!(page.tips(), Vec::<String>::new(), "the original is in view");
}

/// The grid of quick reactions opens beside the bubble, where the mark is:
/// it leaves the mark visible and free to point at.
#[test]
fn the_quick_actions_leave_the_mark_free() {
    let _clock = connector_clock();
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
    let _clock = connector_clock();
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
