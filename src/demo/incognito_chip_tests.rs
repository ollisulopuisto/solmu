//! While the open chat's account sends neither read receipts nor typing,
//! the chat header says so: an "Incognito" chip on its second line, after
//! the status ("online", "last seen …"). Clicking it, or Enter on it, turns
//! both back on for that account. Nothing is drawn while either is on,
//! with no chat open, or in the chat list's search row.

use super::tests::app;
use super::*;
use egui::accesskit::Role;
use egui::epaint::Shape;

const HEIGHT: f32 = 780.0;
/// The chip's painted label.
const LABEL: &str = "Incognito";
/// The chip's accessible name: the mode, what it means and what
/// activating it does.
const NAME: &str = "Incognito: others don't see when you read their messages or when you're typing. Turn both back on.";
const TOOLTIP: &str = "Others don't see when you read their messages or when you're typing. Click to turn both back on.";
/// WCAG AA for the chip's small label.
const AA: f32 = 4.5;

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

    /// Where `text` was painted, if it was.
    fn painted(&self, text: &str) -> Option<egui::Rect> {
        self.texts
            .iter()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| *rect)
    }

    /// Where `text` was painted inside `area`, if it was.
    fn painted_in(&self, text: &str, area: egui::Rect) -> Option<egui::Rect> {
        self.texts
            .iter()
            .find(|(painted, rect)| painted == text && area.contains_rect(*rect))
            .map(|(_, rect)| *rect)
    }

    /// The chip's painted fill and label colour, as drawn.
    fn chip_colours(&self) -> (egui::Color32, egui::Color32) {
        let chip = self.chip().expect("the chip").rect;
        let fill = self
            .shapes
            .iter()
            .rev()
            .find_map(|shape| match shape {
                Shape::Rect(rect)
                    if rect.rect.contains(chip.center())
                        && rect.rect.width() >= chip.width() - 1.0
                        && rect.rect.width() <= chip.width() + 1.0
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
                    if text.galley.text() == LABEL
                        && chip
                            .expand(1.0)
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
}

struct Bench {
    app: App,
    ctx: egui::Context,
    width: f32,
    time: f64,
}

impl Bench {
    /// The demo with its sample chat open, at `width` points, with the
    /// account's read receipts and typing as given.
    fn new(width: f32, receipts: bool, typing: bool) -> Self {
        Self::on_page(width, receipts, typing, None)
    }

    /// As [`Bench::new`], on the demo `page`.
    fn on_page(width: f32, receipts: bool, typing: bool, page: Option<&str>) -> Self {
        let mut app = app();
        apply_flags(&mut app, page);
        app.account_mut().settings.send_read_receipts = receipts;
        app.account_mut().settings.send_typing = typing;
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

    fn quiet(width: f32) -> Self {
        Self::new(width, false, false)
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Frame {
        self.run(events, false)
    }

    /// One frame that keeps the actions the interface queued: it runs the
    /// interface and then those actions, as `frame_ui` does.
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

    fn focused_stop(&self) -> Option<crate::ui::focus::Stop> {
        let focused = self.ctx.memory(|memory| memory.focused())?;
        crate::ui::focus::stops(&self.ctx)
            .into_iter()
            .find(|(_, id)| *id == focused)
            .map(|(stop, _)| stop)
    }

    /// Tabs from the composer until focus is on the chip; returns whether
    /// it got there within a full cycle of the main view's stops.
    fn tab_to_chip(&mut self) -> bool {
        self.app.focus_composer = true;
        self.settled();
        for _ in 0..60 {
            self.key(egui::Key::Tab);
            self.frame(Vec::new());
            if self.focused_stop() == Some(crate::ui::focus::Stop::Incognito) {
                return true;
            }
        }
        false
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

    /// The open chat's header row.
    fn header(&self) -> egui::Rect {
        self.ctx
            .data(|data| data.get_temp::<egui::Rect>(crate::ui::conversation::header_row_id()))
            .expect("the open chat's header")
    }

    /// The header's buttons on the right: Search, and Back in a narrow
    /// window.
    fn header_buttons(&self) -> Vec<egui::Rect> {
        let mut buttons = Vec::new();
        if let Some(search) =
            crate::ui::focus::control(&self.ctx, crate::ui::focus::Stop::ChatSearch)
                .and_then(|id| self.ctx.read_response(id))
        {
            buttons.push(search.rect);
        }
        if let Some(back) = self
            .ctx
            .data(|data| data.get_temp::<egui::Rect>(crate::ui::conversation::back_button_id()))
        {
            buttons.push(back);
        }
        buttons
    }

    /// The open chat's id.
    fn open(&self) -> String {
        self.app.open_chat.clone().expect("a chat is open")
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

/// The chip sits in the open chat's header, on the status line, after
/// "online".
#[test]
fn the_header_shows_the_chip_when_the_account_sends_neither_receipts_nor_typing() {
    let mut bench = Bench::quiet(1180.0);
    let frame = bench.settled();
    let chip = frame.chip().expect("a chip in the chat header");
    assert_eq!(chip.role, Role::Button, "the chip is a button");
    let label = frame
        .chip()
        .and_then(|_| frame.painted(LABEL))
        .expect("the chip names the mode");
    assert!(
        chip.rect.expand(1.0).contains_rect(label),
        "the label sits inside the chip: {label:?} in {:?}",
        chip.rect
    );
    let header = bench.header();
    assert!(
        header.expand(1.0).contains_rect(chip.rect),
        "the chip is in the chat header: {:?} in {header:?}",
        chip.rect
    );
    let status = frame.painted("online").expect("the status line");
    assert!(
        chip.rect.left() >= status.right()
            && chip.rect.center().y > status.top()
            && chip.rect.center().y < status.bottom(),
        "the chip follows the status on its line: chip {:?}, status {status:?}",
        chip.rect
    );
    for button in bench.header_buttons() {
        assert!(!chip.rect.intersects(button), "clear of the header buttons");
    }
}

/// Only the account's own settings decide: the window-wide copies are what
/// new accounts start from, not what this one sends.
#[test]
fn the_window_wide_settings_alone_show_no_chip() {
    let mut bench = Bench::new(1180.0, true, true);
    bench.app.settings.send_read_receipts = false;
    bench.app.settings.send_typing = false;
    let frame = bench.settled();
    assert!(
        frame.chip().is_none() && frame.painted(LABEL).is_none(),
        "this account still sends receipts and typing"
    );
}

#[test]
fn no_chip_while_either_setting_is_on() {
    for (receipts, typing) in [(true, false), (false, true), (true, true)] {
        let mut bench = Bench::new(1180.0, receipts, typing);
        let frame = bench.settled();
        assert!(
            frame.chip().is_none() && frame.painted(LABEL).is_none(),
            "receipts {receipts}, typing {typing}: nothing to point out"
        );
    }
}

#[test]
fn no_chip_without_an_open_chat() {
    let mut bench = Bench::quiet(1180.0);
    bench.app.open_chat = None;
    let frame = bench.settled();
    assert!(frame.chip().is_none() && frame.painted(LABEL).is_none());
}

/// The chat list's search row is as it was: no chip there for either
/// mode, and the field as wide as the list allows.
#[test]
fn the_search_row_has_no_chip() {
    let mut bench = Bench::quiet(1180.0);
    bench.app.settings.beeper.incognito = true;
    let frame = bench.settled();
    let rail = bench
        .ctx
        .data(|data| data.get_temp::<f32>(crate::ui::rail::width_id()))
        .unwrap();
    let list_right = rail + bench.app.settings.sidebar_width;
    for node in frame
        .nodes
        .iter()
        .filter(|node| node.rect.right() <= list_right)
    {
        assert!(
            !node.label.starts_with("Incognito") && !node.label.contains("Turn off Incognito"),
            "nothing about Incognito in the chat list: {:?}",
            node.label
        );
    }
    assert!(
        frame
            .texts
            .iter()
            .all(|(text, rect)| text != LABEL || rect.left() > list_right),
        "no Incognito label in the chat list"
    );
    let search = crate::ui::focus::control(&bench.ctx, crate::ui::focus::Stop::Search)
        .and_then(|id| bench.ctx.read_response(id))
        .expect("the search field")
        .rect;
    let options = crate::ui::focus::control(&bench.ctx, crate::ui::focus::Stop::ListOptions)
        .and_then(|id| bench.ctx.read_response(id))
        .expect("the list's menu")
        .rect;
    assert!(
        (list_right - 14.0 - options.right()).abs() < 2.0,
        "the list's menu ends the row: {options:?}, list at {list_right}"
    );
    // The editor ends where the field's clear button begins, 30 pt before
    // the field's end, and the list's menu follows.
    assert!(
        (options.left() - 30.0 - search.right()).abs() < 12.0,
        "the search field fills the row up to the menu: {search:?}, {options:?}"
    );
}

#[test]
fn hovering_the_chip_explains_it() {
    let mut bench = Bench::quiet(1180.0);
    bench.ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let chip = bench.settled().chip().expect("the chip").rect;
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
fn clicking_the_chip_turns_receipts_and_typing_back_on_for_the_account() {
    let mut bench = Bench::quiet(1180.0);
    bench.app.settings.send_read_receipts = false;
    bench.app.settings.send_typing = false;
    let chip = bench.settled().chip().expect("the chip").rect;
    let actions = bench.click(chip.center());
    let account = &bench.app.account().settings;
    assert!(
        account.send_read_receipts && account.send_typing,
        "a click turns both back on for this account"
    );
    assert!(
        actions.contains(&crate::model::Action::SettingsChanged),
        "the change is saved: {actions:?}"
    );
    assert!(
        !bench.app.settings.send_read_receipts && !bench.app.settings.send_typing,
        "the window-wide defaults for new accounts stay as they were"
    );
    assert!(bench.settled().chip().is_none(), "the chip goes");
}

#[test]
fn tab_reaches_the_chip_and_enter_turns_both_on_and_focuses_the_composer() {
    use crate::ui::focus::Stop;
    let mut bench = Bench::quiet(1180.0);
    assert!(bench.tab_to_chip(), "Tab reaches the chip");
    let actions = bench.key(egui::Key::Enter);
    let account = &bench.app.account().settings;
    assert!(
        account.send_read_receipts && account.send_typing,
        "Enter turns both back on"
    );
    assert!(
        actions.contains(&crate::model::Action::SettingsChanged),
        "the change is saved: {actions:?}"
    );
    assert!(bench.settled().chip().is_none());
    assert_eq!(
        bench.focused_stop(),
        Some(Stop::Composer),
        "focus goes to the composer, where typing now shows, not nowhere"
    );
}

/// The label reaches AA on the chip at rest, under the pointer and with
/// keyboard focus, in the four built-in themes and every bundled palette.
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
    let mut bench = Bench::quiet(1180.0);
    let mut count = 0;
    for (name, palette) in palettes {
        count += 1;
        bench.use_palette(&name, palette);
        let rest = bench.settled();
        let chip = rest.chip().expect("the chip").rect;
        let hovered = {
            bench.frame(vec![egui::Event::PointerMoved(chip.center())]);
            bench.frame(vec![egui::Event::PointerMoved(chip.center())])
        };
        bench.frame(vec![egui::Event::PointerGone]);
        assert!(bench.tab_to_chip(), "{name}: Tab reaches the chip");
        let focused = bench.settled();
        for (state, frame) in [
            ("at rest", &rest),
            ("hovered", &hovered),
            ("focused", &focused),
        ] {
            let (fill, text) = frame.chip_colours();
            assert_eq!(
                fill.a(),
                255,
                "{name} {state}: the chip has its own opaque fill"
            );
            let ratio = contrast(text, fill);
            println!("{name} {state}: {ratio:.2}:1");
            if ratio < lowest {
                lowest = ratio;
                lowest_at = format!("{name} {state}");
            }
            if ratio < AA {
                failures.push(format!("{name} {state}: {ratio:.2}:1"));
            }
        }
    }
    // Four built-in themes and every bundled palette (eight today).
    assert_eq!(count, 4 + presets().count(), "every palette was checked");
    assert!(count >= 12, "the bundled palettes are there: {count}");
    assert!(failures.is_empty(), "below {AA}:1: {failures:?}");
    println!("lowest chip label contrast: {lowest:.2}:1, {lowest_at}");
}

/// The status shown with or without the chip, and the header's frame.
struct StatusLine {
    header: egui::Rect,
    title: egui::Rect,
    status: Option<egui::Rect>,
    chip: Option<egui::Rect>,
    nodes: Vec<String>,
}

/// The open chat at `width` with its status set to `status` (online, or
/// last seen at `seen`), with and without the chip.
fn status_line(width: f32, seen: Option<i64>, quiet: bool) -> (StatusLine, String) {
    let mut bench = Bench::new(width, !quiet, !quiet);
    let open = bench.open();
    bench.app.presence.insert(
        open,
        crate::app::Presence {
            online: seen.is_none(),
            last_seen: seen,
        },
    );
    let status = match seen {
        Some(seen) => crate::util::last_seen(bench.app.locale, seen),
        None => "online".to_owned(),
    };
    let frame = bench.settled();
    let title = frame.painted("Ada Lovelace").expect("the chat's name");
    for button in bench.header_buttons() {
        if let Some(chip) = frame.chip() {
            assert!(
                !chip.rect.intersects(button),
                "{width} pt: the chip stays clear of the header buttons: {:?} {button:?}",
                chip.rect
            );
        }
    }
    (
        StatusLine {
            header: bench.header(),
            title,
            status: frame.painted(&status),
            chip: frame.chip().map(|chip| chip.rect),
            nodes: frame.nodes.iter().map(|node| node.label.clone()).collect(),
        },
        status,
    )
}

/// A day long ago: "last seen" with a date, the longest status.
const SEEN: i64 = 1_700_000_000;

/// In the narrowest window there is no room for even the status's first
/// word before the chip: the status is left out, the chip takes its place
/// with no gap, and the status is still in the header's accessible text.
#[test]
fn at_400_pt_the_status_gives_way_to_the_chip() {
    for seen in [None, Some(SEEN)] {
        let (plain, status) = status_line(400.0, seen, false);
        let (quiet, _) = status_line(400.0, seen, true);
        let chip = quiet.chip.expect("the chip");
        assert!(
            quiet.status.is_none(),
            "400 pt: no {status:?} cut down to an ellipsis beside the chip"
        );
        assert!(
            (chip.left() - quiet.title.left()).abs() < 1.0,
            "400 pt: the chip starts the line, with no gap left for the status: chip {chip:?}, name {:?}",
            quiet.title
        );
        assert!(
            quiet.nodes.iter().any(|label| label.contains(&status)),
            "400 pt: {status:?} stays in the header's accessible text: {:?}",
            quiet.nodes
        );
        assert!(
            (plain.header.height() - quiet.header.height()).abs() < 0.5,
            "400 pt: the header keeps its height: {:?} then {:?}",
            plain.header,
            quiet.header
        );
        let plain_status = plain.status.expect("the status without the chip");
        assert!(
            chip.center().y > plain_status.top() && chip.center().y < plain_status.bottom(),
            "400 pt: the chip sits on the status line: {chip:?} {plain_status:?}"
        );
    }
}

/// Where the first word and an ellipsis fit, the status is cut short
/// before the chip, and keeps its place and height. Where that starts
/// depends on the platform's fonts and title bar (macOS leaves room for
/// its window buttons), so the window widens from 400 pt until the status
/// comes back, and it must come back shortened there.
#[test]
fn a_shortened_status_keeps_its_start_before_the_chip() {
    let mut first = 400.0;
    while status_line(first, Some(SEEN), true).0.status.is_none() {
        first += 10.0;
        assert!(first <= 900.0, "the status comes back before 900 pt");
    }
    for width in [first, 1180.0] {
        let (plain, status) = status_line(width, Some(SEEN), false);
        let (quiet, _) = status_line(width, Some(SEEN), true);
        let whole = plain.status.expect("the whole status");
        let shown = quiet
            .status
            .unwrap_or_else(|| panic!("{width} pt: the status is kept, shortened"));
        let chip = quiet.chip.expect("the chip");
        if width == first {
            assert!(
                shown.width() < whole.width() - 1.0,
                "{width} pt: the status is shortened: {shown:?} of {whole:?}"
            );
        }
        assert!(
            shown.right() <= chip.left() + 0.5,
            "{width} pt: the status ends before the chip: {shown:?} {chip:?}"
        );
        assert!(
            (shown.top() - whole.top()).abs() < 0.5
                && (shown.height() - whole.height()).abs() < 0.5,
            "{width} pt: the status line stays put and on one line: {whole:?} then {shown:?}"
        );
        assert!(
            (plain.header.height() - quiet.header.height()).abs() < 0.5,
            "{width} pt: the header keeps its height"
        );
        let _ = status;
    }
}

/// A linked person's header follows the same rule for the account that
/// sends from the chat in focus: the chip after "2 linked chats".
#[test]
fn the_linked_person_header_shows_the_chip() {
    let mut bench = Bench::on_page(1180.0, false, false, Some("linked"));
    let frame = bench.settled();
    let tail = frame
        .painted("2 linked chats")
        .expect("the linked person's header");
    let chip = frame
        .chip()
        .expect("the chip in the linked person's header");
    assert_eq!(chip.role, Role::Button);
    assert!(
        chip.rect.left() >= tail.right()
            && chip.rect.center().y > tail.top()
            && chip.rect.center().y < tail.bottom(),
        "the chip follows the linked chats line: chip {:?}, line {tail:?}",
        chip.rect
    );
    let actions = bench.click(chip.rect.center());
    let account = &bench.app.account().settings;
    assert!(account.send_read_receipts && account.send_typing);
    assert!(actions.contains(&crate::model::Action::SettingsChanged));
    assert!(bench.settled().chip().is_none(), "the chip goes");
}

#[test]
fn the_linked_person_header_has_no_chip_while_either_is_on() {
    for (receipts, typing) in [(true, false), (false, true), (true, true)] {
        let mut bench = Bench::on_page(1180.0, receipts, typing, Some("linked"));
        let frame = bench.settled();
        assert!(
            frame.painted("2 linked chats").is_some(),
            "the linked person's header"
        );
        assert!(
            frame.chip().is_none() && frame.painted(LABEL).is_none(),
            "receipts {receipts}, typing {typing}: no chip"
        );
    }
}

/// The second line of a header in `area`: the status as drawn, the chip,
/// or both.
fn second_line(frame: &Frame, status: &str, area: egui::Rect) -> egui::Rect {
    let line = frame
        .painted_in(status, area)
        .unwrap_or(egui::Rect::NOTHING);
    frame.chip().map_or(line, |chip| line.union(chip.rect))
}

/// The name and the second line sit as one block centred on the avatar
/// and the header's buttons, and the second line keeps its height whether
/// it holds the status, the chip, or both: in a wide window, and at 400 pt
/// where the chip takes the status's place, in a plain and a vibrant theme.
#[test]
fn the_header_lines_stay_centred_on_the_avatar_with_the_chip() {
    use crate::theme::Palette;
    for (name, palette) in [("dark", Palette::dark()), ("messages", Palette::messages())] {
        for width in [1180.0, 400.0] {
            let mut lines = Vec::new();
            for quiet in [false, true] {
                let mut bench = Bench::new(width, !quiet, !quiet);
                bench.use_palette(name, palette);
                let frame = bench.settled();
                let header = bench.header().expand(1.0);
                let title = frame
                    .painted_in("Ada Lovelace", header)
                    .expect("the chat's name in the header");
                let line = second_line(&frame, "online", header);
                assert!(line.is_positive(), "{name} {width} pt: a second line");
                let middle = bench
                    .header_buttons()
                    .first()
                    .expect("the header's Search button")
                    .center()
                    .y;
                let block = title.union(line);
                println!(
                    "{name} {width} pt, chip {quiet}: name {title:?}, line {line:?}, buttons at y {middle}"
                );
                assert!(
                    (block.center().y - middle).abs() < 1.0,
                    "{name} {width} pt, chip {quiet}: the name and second line ({block:?}) \
                     centre on the avatar and buttons at y {middle}"
                );
                lines.push(line);
            }
            assert!(
                (lines[0].center().y - lines[1].center().y).abs() < 0.5,
                "{name} {width} pt: the second line keeps its height with the chip: \
                 {:?} then {:?}",
                lines[0],
                lines[1]
            );
        }
    }
}

/// Without a status or the chip, the name alone centres on the avatar and
/// the header's buttons.
#[test]
fn a_lone_name_centres_on_the_avatar() {
    use crate::theme::Palette;
    for (name, palette) in [("dark", Palette::dark()), ("messages", Palette::messages())] {
        let mut bench = Bench::new(1180.0, true, true);
        bench.use_palette(name, palette);
        let open = bench.open();
        // The Messages look scrolls the messages behind the header's glass;
        // only the header's own text counts here.
        bench
            .app
            .conversations
            .get_mut(&open)
            .expect("the open chat")
            .messages
            .clear();
        // No presence, and a saved contact shows no number either.
        bench.app.presence.remove(&open);
        bench.app.contacts.insert(
            open.clone(),
            crate::model::Contact {
                id: open.clone(),
                full_name: Some("Ada Lovelace".to_owned()),
                first_name: None,
                push_name: None,
            },
        );
        let frame = bench.settled();
        let header = bench.header().expand(1.0);
        let title = frame
            .painted_in("Ada Lovelace", header)
            .expect("the chat's name in the header");
        let others: Vec<_> = frame
            .texts
            .iter()
            .filter(|(text, rect)| {
                header.contains_rect(*rect)
                    && rect.left() >= title.left() - 0.5
                    && rect.right() <= title.right() + 200.0
                    && text != "Ada Lovelace"
                    && !text.trim().is_empty()
            })
            .collect();
        let middle = bench
            .header_buttons()
            .first()
            .expect("the header's Search button")
            .center()
            .y;
        println!("{name} lone name: {title:?}, buttons at y {middle}, other text {others:?}");
        assert!(others.is_empty(), "{name}: the name alone: {others:?}");
        assert!(
            (title.center().y - middle).abs() < 1.0,
            "{name}: the lone name ({title:?}) centres on the avatar and buttons at y {middle}"
        );
    }
}

/// The linked person's header keeps "2 linked chats" where it was with the
/// chip after it, and the two lines stay centred on the header's buttons.
#[test]
fn the_linked_person_header_lines_stay_put_with_the_chip() {
    let mut lines = Vec::new();
    let mut names = Vec::new();
    for quiet in [false, true] {
        let mut bench = Bench::on_page(1180.0, !quiet, !quiet, Some("linked"));
        let frame = bench.settled();
        let tail = frame
            .painted("2 linked chats")
            .expect("the linked person's header");
        let line = second_line(&frame, "2 linked chats", egui::Rect::EVERYTHING);
        let title = frame
            .texts
            .iter()
            .map(|(_, rect)| *rect)
            .filter(|rect| rect.bottom() <= tail.top() + 0.5 && rect.top() >= tail.top() - 40.0)
            .find(|rect| (rect.left() - tail.left()).abs() < 0.5)
            .expect("the linked person's name above the line");
        let middle = frame
            .nodes
            .iter()
            .filter(|node| {
                node.role == Role::Button
                    && node.label != NAME
                    && node.rect.left() > line.right()
                    && node.rect.center().y > title.top() - 20.0
                    && node.rect.center().y < line.bottom() + 20.0
            })
            .map(|node| node.rect.center().y)
            .next()
            .expect("a button in the linked person's header");
        let block = title.union(line);
        println!("linked, chip {quiet}: name {title:?}, line {line:?}, buttons at y {middle}");
        assert!(
            (block.center().y - middle).abs() < 1.0,
            "chip {quiet}: the name and line ({block:?}) centre on the buttons at y {middle}"
        );
        lines.push(line);
        names.push(title);
    }
    assert!(
        (names[0].center().y - names[1].center().y).abs() < 0.5
            && (lines[0].center().y - lines[1].center().y).abs() < 0.5,
        "the name and the linked chats line stay put with the chip: {:?} {:?} then {:?} {:?}",
        names[0],
        lines[0],
        names[1],
        lines[1]
    );
}

/// "Incognito" in Settings keeps chats unread and hides typing as well, and
/// nothing outside Settings told that it was on.
#[test]
fn clicking_the_chip_turns_the_incognito_setting_off() {
    const OFF: &str = "Turn Incognito off.";
    let mut bench = Bench::new(1180.0, true, true);
    bench.app.settings.beeper.incognito = true;
    let frame = bench.settled();
    let chip = frame
        .nodes
        .iter()
        .find(|node| node.label == OFF)
        .expect("the chat header says so")
        .rect;
    assert!(frame.painted_in(LABEL, chip.expand(1.0)).is_some());
    assert!(bench.header().expand(1.0).contains_rect(chip));
    let actions = bench.click(chip.center());
    assert!(!bench.app.settings.beeper.incognito, "it is off");
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, crate::model::Action::SettingsChanged)),
        "and is saved: {actions:?}"
    );
    let settings = &bench.app.account().settings;
    assert!(settings.send_read_receipts && settings.send_typing);
    let frame = bench.settled();
    assert!(frame.painted(LABEL).is_none(), "nothing to say any more");
}
