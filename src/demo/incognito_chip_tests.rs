//! Incognito stays visible while it is on: a chip named after the mode
//! beside the chat list's search field. Clicking it, or Enter on it from
//! the keyboard, turns Incognito off as the setting does, and the chip goes.
//! With Incognito off nothing is drawn in its place.

use super::tests::app;
use super::*;
use egui::accesskit::Role;
use egui::epaint::Shape;

const HEIGHT: f32 = 780.0;
/// The chip's painted label.
const LABEL: &str = "Incognito";
/// The chip's accessible name: what activating it does, with its label.
const NAME: &str = "Turn off Incognito";
const TOOLTIP: &str =
    "Opening a chat leaves it unread, and others don't see you typing. Click to turn off.";

struct Node {
    label: String,
    role: Role,
    rect: egui::Rect,
}

struct Frame {
    nodes: Vec<Node>,
    texts: Vec<(String, egui::Rect)>,
}

impl Frame {
    fn chip(&self) -> Option<&Node> {
        self.nodes.iter().find(|node| node.label == NAME)
    }

    fn painted(&self, text: &str) -> Option<egui::Rect> {
        self.texts
            .iter()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| *rect)
    }
}

struct Bench {
    app: App,
    ctx: egui::Context,
    width: f32,
    time: f64,
}

impl Bench {
    fn new(width: f32, incognito: bool) -> Self {
        let mut app = app();
        app.settings.beeper.incognito = incognito;
        if width < 600.0 {
            // A narrow window shows the list across the window until a
            // chat opens.
            app.open_chat = None;
        }
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let mut bench = Self {
            app,
            ctx,
            width,
            time: 10.0,
        };
        for _ in 0..4 {
            bench.frame(vec![egui::Event::PointerGone]);
        }
        bench
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Frame {
        self.time += 0.1;
        self.ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(self.width, HEIGHT),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                self.app.background_frame(&ctx);
                self.app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        let scale = self.ctx.pixels_per_point() as f64;
        let nodes = output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        let b = node.bounds()?;
                        Some(Node {
                            label: node.label().unwrap_or_default().to_owned(),
                            role: node.role(),
                            rect: egui::Rect::from_min_max(
                                egui::pos2((b.x0 / scale) as f32, (b.y0 / scale) as f32),
                                egui::pos2((b.x1 / scale) as f32, (b.y1 / scale) as f32),
                            ),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            painted(&clipped.shape, &mut texts);
        }
        Frame { nodes, texts }
    }

    fn settled(&mut self) -> Frame {
        self.frame(Vec::new());
        self.frame(Vec::new())
    }

    fn click(&mut self, at: egui::Pos2) {
        let press = |down| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
    }

    fn key(&mut self, key: egui::Key) -> Frame {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)])
    }

    /// Where the list-mode buttons under the search field were drawn.
    fn list_modes(&self) -> Vec<egui::Rect> {
        crate::model::ListMode::EVERY
            .iter()
            .map(|mode| {
                self.ctx
                    .data(|data| {
                        data.get_temp::<egui::Rect>(egui::Id::new(("list-mode", mode.key())))
                    })
                    .expect("the list header draws its list modes")
            })
            .collect()
    }

    fn focused_stop(&self) -> Option<crate::ui::focus::Stop> {
        let focused = self.ctx.memory(|memory| memory.focused())?;
        crate::ui::focus::stops(&self.ctx)
            .into_iter()
            .find(|(_, id)| *id == focused)
            .map(|(stop, _)| stop)
    }

    /// Where the widget with keyboard focus was drawn.
    fn focused_rect(&self) -> Option<egui::Rect> {
        let focused = self.ctx.memory(|memory| memory.focused())?;
        self.ctx
            .read_response(focused)
            .map(|response| response.rect)
    }
}

fn painted(shape: &Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        Shape::Text(text) => out.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted(shape, out)),
        _ => {}
    }
}

/// Where the list header's search field editor was drawn, found by its
/// Tab stop so the lookup holds in every platform's chrome.
fn search_rect(bench: &Bench) -> egui::Rect {
    crate::ui::focus::control(&bench.ctx, crate::ui::focus::Stop::Search)
        .and_then(|id| bench.ctx.read_response(id))
        .map(|response| response.rect)
        .expect("the list header's search field")
}

#[test]
fn incognito_off_draws_no_chip() {
    let mut bench = Bench::new(1180.0, false);
    let frame = bench.settled();
    assert!(frame.chip().is_none(), "no indicator for the normal state");
    assert!(
        frame.painted(LABEL).is_none(),
        "nothing says Incognito while it is off"
    );
}

#[test]
fn incognito_on_shows_a_chip_beside_the_list_search() {
    let mut bench = Bench::new(1180.0, true);
    let frame = bench.settled();
    let chip = frame.chip().expect("a chip while Incognito is on");
    assert_eq!(chip.role, Role::Button, "the chip is a button");
    let label = frame.painted(LABEL).expect("the chip names the mode");
    assert!(
        chip.rect.expand(0.5).contains_rect(label),
        "the label sits inside the chip: {label:?} in {:?}",
        chip.rect
    );
    let search = search_rect(&bench);
    let rail = bench
        .ctx
        .data(|data| data.get_temp::<f32>(crate::ui::rail::width_id()))
        .unwrap();
    let list_right = rail + bench.app.settings.sidebar_width;
    assert!(
        chip.rect.left() >= search.right()
            && chip.rect.right() <= list_right
            && chip.rect.center().y > search.top()
            && chip.rect.center().y < search.bottom(),
        "the chip follows the search field on its row, inside the list: chip {:?}, search {:?}, list ends at {list_right}",
        chip.rect,
        search
    );
    for mode in bench.list_modes() {
        assert!(
            !chip.rect.intersects(mode),
            "the chip stays clear of the list modes: {:?} {mode:?}",
            chip.rect
        );
    }
}

#[test]
fn hovering_the_chip_says_what_incognito_means() {
    let mut bench = Bench::new(1180.0, true);
    bench.ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let chip = bench.settled().chip().expect("the chip").rect;
    bench.frame(vec![egui::Event::PointerMoved(chip.center())]);
    let mut shown = false;
    for _ in 0..12 {
        let frame = bench.frame(vec![egui::Event::PointerMoved(chip.center())]);
        if frame.painted(TOOLTIP).is_some() {
            shown = true;
            break;
        }
    }
    assert!(shown, "the tooltip explains the mode and the click");
}

#[test]
fn clicking_the_chip_turns_incognito_off_and_removes_it() {
    let mut bench = Bench::new(1180.0, true);
    let chip = bench.settled().chip().expect("the chip").rect;
    bench.click(chip.center());
    assert!(
        !bench.app.settings.beeper.incognito,
        "a click turns Incognito off"
    );
    let frame = bench.settled();
    assert!(frame.chip().is_none(), "the chip goes with the mode");
    assert!(frame.painted(LABEL).is_none());
}

#[test]
fn tab_from_the_search_field_reaches_the_chip_and_enter_turns_incognito_off() {
    use crate::ui::focus::Stop;
    let mut bench = Bench::new(1180.0, true);
    bench.app.focus_search = true;
    bench.settled();
    assert_eq!(bench.focused_stop(), Some(Stop::Search));
    bench.key(egui::Key::Tab);
    let chip = bench.settled().chip().expect("the chip").rect;
    let focused = bench.focused_rect().expect("a focused widget");
    assert!(
        focused.expand(1.0).contains_rect(chip) && chip.expand(1.0).contains_rect(focused),
        "Tab moves from the search field to the chip beside it: focus on {focused:?}, chip {chip:?}"
    );
    bench.key(egui::Key::Enter);
    assert!(
        !bench.app.settings.beeper.incognito,
        "Enter on the chip turns Incognito off"
    );
    assert!(bench.settled().chip().is_none());
}

#[test]
fn a_narrow_window_keeps_the_chip_whole_and_clear_of_the_header() {
    let mut bench = Bench::new(400.0, true);
    let frame = bench.settled();
    let chip = frame.chip().expect("the chip in a 400 pt window");
    let label = frame
        .painted(LABEL)
        .expect("the chip's label in a narrow window");
    assert!(
        chip.rect.expand(0.5).contains_rect(label),
        "the label is not cut: {label:?} in {:?}",
        chip.rect
    );
    let search = search_rect(&bench);
    assert!(
        !chip.rect.intersects(search) && chip.rect.right() <= 400.0 - 8.0,
        "the chip fits beside the search field: chip {:?}, search {:?}",
        chip.rect,
        search
    );
    if let Some(hint) = frame.painted("Search") {
        assert!(!chip.rect.intersects(hint), "chip over the search hint");
    }
    for mode in bench.list_modes() {
        assert!(
            !chip.rect.intersects(mode),
            "the chip stays clear of the list modes: {:?} {mode:?}",
            chip.rect
        );
    }
}
