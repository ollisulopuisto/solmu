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
/// The narrowest the list's search field may get beside the chip.
const MIN_SEARCH: f32 = 120.0;
/// How much wider the search field is than its editor: the magnifier on the
/// left and the clear button on the right (`widgets::search_field_sized`).
const SEARCH_EDITOR_INSET: f32 = 64.0;
/// WCAG AA for the chip's 12 pt label.
const AA: f32 = 4.5;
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
    shapes: Vec<Shape>,
    /// The actions the interface queued this frame, before they ran.
    actions: Vec<crate::model::Action>,
}

impl Frame {
    fn chip(&self) -> Option<&Node> {
        self.nodes.iter().find(|node| node.label == NAME)
    }

    /// The chip's painted fill and label colour, as drawn.
    fn chip_colours(&self) -> (egui::Color32, egui::Color32) {
        let chip = self.chip().expect("the chip").rect;
        let fill = self
            .shapes
            .iter()
            .find_map(|shape| match shape {
                Shape::Rect(rect)
                    if rect.rect.distance_to_pos(chip.center()) == 0.0
                        && (rect.rect.width() - chip.width()).abs() < 1.0
                        && (rect.rect.height() - chip.height()).abs() < 1.0
                        && rect.fill != egui::Color32::TRANSPARENT =>
                {
                    Some(rect.fill)
                }
                _ => None,
            })
            .expect("the chip's fill");
        let text = self
            .shapes
            .iter()
            .find_map(|shape| match shape {
                Shape::Text(text)
                    if chip
                        .expand(0.5)
                        .contains_rect(text.galley.rect.translate(text.pos.to_vec2())) =>
                {
                    let section = text.galley.job.sections.first()?.format.color;
                    Some(text.override_text_color.unwrap_or(
                        if section == egui::Color32::PLACEHOLDER {
                            text.fallback_color
                        } else {
                            section
                        },
                    ))
                }
                _ => None,
            })
            .expect("the chip's label");
        (fill, text)
    }

    /// The chip's painted label, whatever it says.
    fn chip_label(&self) -> Option<(String, egui::Rect)> {
        let chip = self.chip()?.rect;
        self.texts
            .iter()
            .find(|(_, rect)| chip.expand(0.5).contains_rect(*rect))
            .cloned()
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
        self.run(events, false)
    }

    /// One frame that keeps the actions the interface queued: it runs the
    /// interface and then those actions, as `frame_ui` does, and returns
    /// them with what it drew.
    fn actions_frame(&mut self, events: Vec<egui::Event>) -> Frame {
        self.run(events, true)
    }

    fn run(&mut self, events: Vec<egui::Event>, keep_actions: bool) -> Frame {
        let mut actions = Vec::new();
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
                if keep_actions {
                    crate::ui::show(&mut self.app, ui);
                    actions = self.app.actions.clone();
                    self.app.apply_queued_for_test(&ctx);
                } else {
                    self.app.frame_ui(ui);
                }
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
        let mut shapes = Vec::new();
        for clipped in &output.shapes {
            painted(&clipped.shape, &mut texts);
            flatten(&clipped.shape, &mut shapes);
        }
        Frame {
            nodes,
            texts,
            shapes,
            actions,
        }
    }

    fn settled(&mut self) -> Frame {
        self.frame(Vec::new());
        self.frame(Vec::new())
    }

    /// Clicks at `at`; returns the actions the press and release queued.
    fn click(&mut self, at: egui::Pos2) -> Vec<crate::model::Action> {
        let press = |down| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        let mut actions = self.actions_frame(vec![press(true)]).actions;
        actions.extend(self.actions_frame(vec![press(false)]).actions);
        actions
    }

    /// Presses and releases `key`; returns the actions the two frames queued.
    fn key(&mut self, key: egui::Key) -> Vec<crate::model::Action> {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = self.actions_frame(vec![event(true)]).actions;
        actions.extend(self.actions_frame(vec![event(false)]).actions);
        actions
    }

    /// Shows `palette` as the app's theme, the way a chosen custom theme is.
    fn use_palette(&mut self, name: &str, palette: crate::theme::Palette) {
        let theme = crate::theme::CustomTheme {
            filename: format!("{name}.json"),
            palette,
        };
        self.app.settings.custom_theme = Some(theme.filename.clone());
        self.app.settings.custom_theme_cache = Some(theme.clone());
        self.app.custom_themes = crate::theme::Catalog::preview(vec![theme], false);
        for _ in 0..3 {
            self.frame(vec![egui::Event::PointerGone]);
        }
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

fn flatten(shape: &Shape, out: &mut Vec<Shape>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| flatten(shape, out)),
        shape => out.push(shape.clone()),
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
    let actions = bench.click(chip.center());
    assert!(
        !bench.app.settings.beeper.incognito,
        "a click turns Incognito off"
    );
    assert!(
        actions.contains(&crate::model::Action::SettingsChanged),
        "the change is saved, as the setting's own toggle saves it: {actions:?}"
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
    let actions = bench.key(egui::Key::Enter);
    assert!(
        !bench.app.settings.beeper.incognito,
        "Enter on the chip turns Incognito off"
    );
    assert!(
        actions.contains(&crate::model::Action::SettingsChanged),
        "the change is saved, as the setting's own toggle saves it: {actions:?}"
    );
    assert!(bench.settled().chip().is_none());
    assert_eq!(
        bench.focused_stop(),
        Some(Stop::Search),
        "focus goes back to the search field the chip followed, not nowhere"
    );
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

/// How wide the list's search field is, from its editor.
fn search_width(bench: &Bench) -> f32 {
    search_rect(bench).width() + SEARCH_EDITOR_INSET
}

/// `color`, as it shows over the opaque `under`.
fn over(color: egui::Color32, under: egui::Color32) -> egui::Color32 {
    let keep = 1.0 - f32::from(color.a()) / 255.0;
    let channel = |top: u8, bottom: u8| {
        (f32::from(top) + f32::from(bottom) * keep)
            .round()
            .min(255.0) as u8
    };
    egui::Color32::from_rgb(
        channel(color.r(), under.r()),
        channel(color.g(), under.g()),
        channel(color.b(), under.b()),
    )
}

/// The chip's label reaches AA on its own fill over the list header's
/// background, at rest, under the pointer and with keyboard focus, in the
/// built-in themes and every bundled palette.
#[test]
fn the_chip_label_reaches_aa_in_every_palette() {
    use crate::theme::{Palette, contrast, presets};
    let palettes = [
        ("dark", Palette::dark()),
        ("light", Palette::light()),
        ("messages", Palette::messages()),
        ("messages light", Palette::messages_light()),
    ]
    .into_iter()
    .map(|(name, palette)| (name.to_owned(), palette))
    .chain(presets().map(|theme| {
        (
            theme.filename.trim_end_matches(".json").to_owned(),
            theme.palette,
        )
    }));
    let mut failures = Vec::new();
    let mut lowest = f32::INFINITY;
    let mut lowest_at = String::new();
    let mut bench = Bench::new(1180.0, true);
    for (name, palette) in palettes {
        bench.use_palette(&name, palette);
        let shown = bench.app.palette;
        // The list header is painted on the chat list's background, which
        // is the panel's colour unless it lets a window material through.
        let header = over(shown.sidebar(), shown.window);
        bench.app.focus_search = true;
        let rest = bench.settled();
        let chip = rest.chip().expect("the chip").rect;
        let hovered = {
            bench.frame(vec![egui::Event::PointerMoved(chip.center())]);
            bench.frame(vec![egui::Event::PointerMoved(chip.center())])
        };
        bench.frame(vec![egui::Event::PointerGone]);
        bench.key(egui::Key::Tab);
        let focused = bench.settled();
        assert_eq!(
            bench.focused_stop(),
            Some(crate::ui::focus::Stop::Incognito),
            "{name}: Tab reaches the chip"
        );
        for (state, frame) in [
            ("at rest", &rest),
            ("hovered", &hovered),
            ("focused", &focused),
        ] {
            let (fill, text) = frame.chip_colours();
            let ratio = contrast(over(text, over(fill, header)), over(fill, header));
            if ratio < lowest {
                lowest = ratio;
                lowest_at = format!("{name} {state}");
            }
            println!("{name} {state}: {ratio:.2}:1");
            if ratio < AA {
                failures.push(format!("{name} {state}: {ratio:.2}:1"));
            }
        }
    }
    assert!(failures.is_empty(), "below {AA}:1: {failures:?}");
    println!("lowest chip label contrast: {lowest:.2}:1, {lowest_at}");
}

/// A narrow chat list keeps the search field usable beside the chip.
#[test]
fn the_narrowest_list_keeps_the_search_field_usable() {
    let mut bench = Bench::new(1180.0, true);
    bench.app.settings.sidebar_width = 260.0;
    let frame = bench.settled();
    let (label, _) = frame.chip_label().expect("the chip's label");
    assert_eq!(
        label, LABEL,
        "the English label fits whole at the narrowest list"
    );
    assert!(
        search_width(&bench) >= MIN_SEARCH,
        "the search field keeps {MIN_SEARCH} pt: {}",
        search_width(&bench)
    );
}

/// A long translation of "Incognito" is cut short with an ellipsis instead
/// of squeezing the search field; the accessible name and the tooltip keep
/// the whole text.
#[test]
fn a_long_translated_label_is_elided_and_the_search_field_stays_usable() {
    let long = "Incognito".repeat(3);
    crate::ui::chats::INCOGNITO_LABEL.with(|label| *label.borrow_mut() = Some(long.clone()));
    // The narrowest list a wide window allows, where the long label must be
    // cut short, and the list across the narrowest window, which is wide
    // enough to keep it whole beside a usable search field.
    for (window, sidebar, cut) in [(1180.0, 260.0, true), (400.0, 0.0, false)] {
        let mut bench = Bench::new(window, true);
        if sidebar > 0.0 {
            bench.app.settings.sidebar_width = sidebar;
        }
        let frame = bench.settled();
        let chip = frame.chip().expect("the chip").rect;
        let list_right = if sidebar > 0.0 {
            bench
                .ctx
                .data(|data| data.get_temp::<f32>(crate::ui::rail::width_id()))
                .unwrap()
                + sidebar
        } else {
            window
        };
        assert!(
            search_width(&bench) >= MIN_SEARCH,
            "{window} pt window: the search field keeps {MIN_SEARCH} pt, has {}",
            search_width(&bench)
        );
        assert!(
            chip.right() <= list_right,
            "{window} pt window: the chip stays inside the list: {chip:?}"
        );
        let (shown, rect) = frame.chip_label().expect("the chip's label");
        if cut {
            assert!(
                shown.ends_with('…') && shown.len() < long.len(),
                "{window} pt window: the long label is elided: {shown:?}"
            );
        } else {
            assert_eq!(shown, long, "{window} pt window: room for the whole label");
        }
        assert!(
            chip.expand(0.5).contains_rect(rect),
            "the elided label fits the chip"
        );
        assert!(
            frame.chip().is_some_and(|node| node.label == NAME),
            "the accessible name keeps the whole text"
        );
    }
    crate::ui::chats::INCOGNITO_LABEL.with(|label| *label.borrow_mut() = None);
}
