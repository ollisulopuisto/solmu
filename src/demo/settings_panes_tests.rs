//! Settings in seven panes (owner-approved sketch, 2026-12-19): a toolbar of
//! panes, one pane at a time, every setting of the former long page in
//! exactly one pane, checkboxes on the Forms grid, search across panes, the
//! last pane remembered, and About outside Settings. Synthetic demo content
//! only.

use super::tests::app;
use super::*;
use crate::paths::AppDirs;
use crate::settings::Settings;
use egui::accesskit::Role;

/// The default window, as `main` opens it.
const WINDOW: egui::Vec2 = egui::vec2(1180.0, 780.0);

/// The panes, left to right.
const PANES: [&str; 7] = [
    "General",
    "Appearance",
    "Chats",
    "Notifications",
    "Privacy",
    "Accounts",
    "Advanced",
];

/// An accessibility node of the last frame.
#[derive(Debug, Clone)]
struct Node {
    label: String,
    role: Role,
    rect: egui::Rect,
    selected: Option<bool>,
}

/// A text the last frame painted.
#[derive(Debug, Clone)]
struct Painted {
    text: String,
    rect: egui::Rect,
    size: f32,
    /// Whether the text's lines were stretched to the full wrap width.
    justify: bool,
}

/// What a frame showed.
struct Shown {
    nodes: Vec<Node>,
    texts: Vec<Painted>,
    fills: Vec<(egui::Rect, egui::Color32)>,
    corners: Vec<(egui::Rect, u8)>,
}

impl Shown {
    /// The pane buttons, left to right.
    fn tabs(&self) -> Vec<&Node> {
        let mut tabs: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|node| node.role == Role::Tab)
            .collect();
        tabs.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        tabs
    }

    /// The name of the pane the toolbar shows as chosen.
    fn selected(&self) -> Option<String> {
        let chosen: Vec<_> = self
            .tabs()
            .into_iter()
            .filter(|tab| tab.selected == Some(true))
            .map(|tab| tab.label.clone())
            .collect();
        assert!(chosen.len() <= 1, "one pane at a time: {chosen:?}");
        chosen.into_iter().next()
    }

    fn texts_named(&self, text: &str) -> Vec<&Painted> {
        self.texts.iter().filter(|t| t.text == text).collect()
    }
}

fn collect_shape(shape: &egui::Shape, shown: &mut Shown) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect_shape(s, shown)),
        egui::Shape::Text(text) => {
            let size = text
                .galley
                .job
                .sections
                .first()
                .map_or(0.0, |section| section.format.font_id.size);
            shown.texts.push(Painted {
                text: text.galley.text().to_owned(),
                rect: text.galley.rect.translate(text.pos.to_vec2()),
                size,
                justify: text.galley.job.justify,
            });
        }
        egui::Shape::Rect(rect) => {
            shown.fills.push((rect.rect, rect.fill));
            shown.corners.push((rect.rect, rect.corner_radius.nw));
        }
        _ => {}
    }
}

/// One frame of the whole window with `events`.
fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Shown {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    let scale = ctx.pixels_per_point() as f64;
    let mut shown = Shown {
        nodes: Vec::new(),
        texts: Vec::new(),
        fills: Vec::new(),
        corners: Vec::new(),
    };
    if let Some(tree) = output.platform_output.accesskit_update {
        for (_, node) in &tree.nodes {
            let Some(bounds) = node.bounds() else {
                continue;
            };
            shown.nodes.push(Node {
                label: node
                    .label()
                    .or_else(|| node.value())
                    .unwrap_or_default()
                    .to_owned(),
                role: node.role(),
                rect: egui::Rect::from_min_max(
                    egui::pos2((bounds.x0 / scale) as f32, (bounds.y0 / scale) as f32),
                    egui::pos2((bounds.x1 / scale) as f32, (bounds.y1 / scale) as f32),
                ),
                selected: node.is_selected(),
            });
        }
    }
    for clipped in &output.shapes {
        collect_shape(&clipped.shape, &mut shown);
    }
    shown
}

/// A frame with `events`, then frames until the layout settles.
fn settle(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Shown {
    frame(app, ctx, events);
    frame(app, ctx, Vec::new());
    frame(app, ctx, Vec::new());
    frame(app, ctx, Vec::new())
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }]
}

fn click(at: egui::Pos2) -> Vec<egui::Event> {
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![egui::Event::PointerMoved(at), press(true), press(false)]
}

const DIGITS: [egui::Key; 7] = [
    egui::Key::Num1,
    egui::Key::Num2,
    egui::Key::Num3,
    egui::Key::Num4,
    egui::Key::Num5,
    egui::Key::Num6,
    egui::Key::Num7,
];

/// Command+digit (Ctrl+digit off the Mac) for the pane at `index`.
fn choose(app: &mut App, ctx: &egui::Context, index: usize) -> Shown {
    settle(app, ctx, key(DIGITS[index], egui::Modifiers::COMMAND))
}

/// The demo on Settings with every conditional row of the former long page
/// present: Beeper accounts, notifications on, an app lock password and a
/// start-at-login choice.
fn fixture(app: &mut App) {
    networks_sample(app);
    app.start_with_system = Some(false);
    app.settings.app_lock_hash = Some(crate::app_lock::verifier("demo-password"));
    app.account_mut().settings.notifications = true;
    app.page = Page::Settings;
}

fn settings_app() -> (App, egui::Context) {
    let mut app = app();
    fixture(&mut app);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    settle(&mut app, &ctx, Vec::new());
    (app, ctx)
}

/// Every setting of the long Settings page on main (25a1ba5), by its title
/// there, with the text that shows it now and the pane that holds it. Built
/// from main's `sections()`, so none is lost; the About section left
/// Settings and is checked by `about_is_not_a_pane`.
fn inventory() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut rows = vec![
        // Beeper view, dissolved.
        (
            "Incognito mode",
            "Read without marking chats read",
            "Privacy",
        ),
        ("Compact chat list", "Compact chat list", "Appearance"),
        (
            "Show message previews",
            "Show message previews",
            "Appearance",
        ),
        (
            "Show unread message counts",
            "Show unread counts",
            "Appearance",
        ),
        (
            "Show network and account labels",
            "Show network and account labels",
            "Appearance",
        ),
        (
            "Notify for focused chat",
            "Notify while the chat is open",
            "Notifications",
        ),
        (
            "Notify for group messages",
            "Notify for group messages",
            "Notifications",
        ),
        (
            "Debug mode",
            "Show action results above the chat list",
            "Advanced",
        ),
        // Accounts.
        ("Accounts", "Inbox", "Accounts"),
        // Local AI translation and Try it.
        ("Local AI translation", "Translation", "Advanced"),
        // Media tools and Voice notes.
        ("Media tools", "Media tools", "Advanced"),
        ("Voice notes", "Voice notes", "Advanced"),
        // Appearance.
        ("Theme", "Theme", "Appearance"),
        ("Chat background", "Background", "Accounts"),
        ("Font", "Font", "Appearance"),
        ("Wallpaper", "Wallpaper", "Appearance"),
        ("Zoom", "Zoom", "Appearance"),
        ("Reduce motion", "Reduce motion", "Appearance"),
        ("Language", "Language", "General"),
        // Quick reactions: six slots, one row.
        ("Quick reaction 1", "Quick reactions", "Chats"),
        // Chats.
        ("Enter sends", "Enter sends", "Chats"),
        ("Proofreading", "Proofreading", "Chats"),
        (
            "Download files automatically",
            "Download files automatically",
            "Chats",
        ),
        // Notifications.
        (
            "Desktop notifications",
            "Desktop notifications",
            "Notifications",
        ),
        (
            "Show message content in notifications",
            "Show message content",
            "Notifications",
        ),
        ("Message sound", "Message sound", "Notifications"),
        (
            "Limit repeat notifications",
            "Limit repeat notifications",
            "Notifications",
        ),
        (
            "Play sounds for group messages",
            "Play sounds for group messages",
            "Notifications",
        ),
        ("Mention sound", "Mention sound", "Notifications"),
        // Privacy.
        ("Send read receipts", "Send read receipts", "Privacy"),
        (
            "Show when you are typing",
            "Show when you are typing",
            "Privacy",
        ),
        (
            "Automatically fetch link previews",
            "Fetch link previews",
            "Privacy",
        ),
        (
            "Remove tracking parameters when opening, copying and fetching links",
            "Remove tracking from links",
            "Privacy",
        ),
        ("Cached link previews", "Clear previews", "Privacy"),
        ("App lock", "App lock", "Privacy"),
        ("Lock after", "Lock after", "Privacy"),
        // System.
        (
            "Keep running when the window closes",
            "Keep running when the window closes",
            "General",
        ),
        ("Start at login", "Start at login", "General"),
        ("Check for updates", "Check for updates", "General"),
        (
            "Download updates automatically",
            "Download updates automatically",
            "General",
        ),
        (
            "Get trial versions",
            "Get trial versions, which can have faults",
            "General",
        ),
        ("Proxy", "Proxy", "General"),
        ("GIPHY API key", "GIPHY key", "Advanced"),
        // Files.
        ("Local app data", "App data", "General"),
        ("Downloads", "Downloads", "General"),
        ("Storage used", "Storage used", "General"),
        ("Log", "Log", "Advanced"),
    ];
    if cfg!(any(windows, target_os = "linux")) {
        rows.push(("Custom title bar", "Custom title bar", "Appearance"));
    }
    if crate::media_pause::SUPPORTED {
        rows.push((
            "Pause other media while recording or playing",
            "Pause other media while recording or playing",
            "Chats",
        ));
    }
    if crate::biometrics::supported() {
        rows.push(("Allow App Nap", "Allow App Nap", "General"));
        rows.push(("Unlock with Touch ID", "Unlock with Touch ID", "Privacy"));
    }
    rows
}

/// The toolbar shows the seven panes left to right on one line, one chosen,
/// and the title above it is the chosen pane's name.
#[test]
fn the_toolbar_shows_seven_panes_in_order_and_the_title_names_the_pane() {
    let (mut app, ctx) = settings_app();
    let shown = settle(&mut app, &ctx, Vec::new());
    let tabs = shown.tabs();
    let names: Vec<&str> = tabs.iter().map(|tab| tab.label.as_str()).collect();
    assert_eq!(names, PANES, "the pane toolbar");
    for pair in tabs.windows(2) {
        assert!(
            (pair[0].rect.center().y - pair[1].rect.center().y).abs() < 0.5,
            "one toolbar line: {pair:?}"
        );
    }
    let chosen = shown.selected().expect("a pane is chosen");
    let title = shown
        .texts_named(&chosen)
        .into_iter()
        .find(|text| text.size >= 18.0)
        .unwrap_or_else(|| panic!("the title names the pane {chosen:?}"));
    assert!(
        title.rect.bottom() <= tabs[0].rect.top() + 0.5,
        "the title sits above the toolbar: {title:?} {:?}",
        tabs[0]
    );
    for (index, pane) in PANES.iter().enumerate() {
        let shown = choose(&mut app, &ctx, index);
        assert_eq!(shown.selected().as_deref(), Some(*pane));
        assert!(
            shown.texts_named(pane).iter().any(|text| text.size >= 18.0),
            "the title follows the pane"
        );
    }
}

/// Every setting the long page had is in exactly one pane, the one it was
/// given, and shows there without scrolling in the default window.
#[test]
fn every_setting_of_the_long_page_is_in_exactly_one_pane_and_fits() {
    let (mut app, ctx) = settings_app();
    let panes: Vec<Shown> = (0..PANES.len())
        .map(|index| choose(&mut app, &ctx, index))
        .collect();
    for (index, shown) in panes.iter().enumerate() {
        assert_eq!(shown.selected().as_deref(), Some(PANES[index]));
    }
    let mut problems = Vec::new();
    // Nothing in a pane, help included, needs scrolling.
    let column = ctx
        .data(|data| data.get_temp::<egui::Rangef>(crate::ui::settings::column_id()))
        .expect("the settings column is laid out");
    for (index, shown) in panes.iter().enumerate() {
        // Macs have one more row in General, "Allow App Nap". Its room is kept
        // everywhere, so that a page too long there fails on every system.
        let bottom = if PANES[index] == "General" && !crate::biometrics::supported() {
            WINDOW.y - 47.0
        } else {
            WINDOW.y
        };
        for painted in shown
            .texts
            .iter()
            .filter(|painted| column.contains(painted.rect.left()))
        {
            if painted.rect.bottom() > bottom {
                problems.push(format!(
                    "{:?} needs scrolling in {}: {:?}",
                    painted.text, PANES[index], painted.rect
                ));
            }
        }
    }
    for (source, text, pane) in inventory() {
        let found: Vec<&str> = panes
            .iter()
            .enumerate()
            .filter(|(_, shown)| !shown.texts_named(text).is_empty())
            .map(|(index, _)| PANES[index])
            .collect();
        if found != [pane] {
            problems.push(format!(
                "{source:?} ({text:?}) in {found:?}, expected [{pane}]"
            ));
            continue;
        }
        let index = PANES.iter().position(|name| *name == pane).unwrap();
        for painted in panes[index].texts_named(text) {
            if painted.rect.bottom() > WINDOW.y || painted.rect.top() < 0.0 {
                problems.push(format!(
                    "{text:?} needs scrolling in {pane}: {:?}",
                    painted.rect
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// A yes-or-no setting is a checkbox with its sentence after the box, on
/// the Forms grid's field column: every checkbox of every pane starts at
/// the same x, and the box's clickable area holds its text.
#[test]
fn boolean_settings_are_checkboxes_on_the_field_column() {
    let (mut app, ctx) = settings_app();
    let mut lefts = Vec::new();
    for (index, pane) in PANES.iter().enumerate() {
        let shown = choose(&mut app, &ctx, index);
        // The settings column, not the chat list beside it.
        let column = ctx
            .data(|data| data.get_temp::<egui::Rangef>(crate::ui::settings::column_id()))
            .expect("the settings column is laid out");
        for node in shown.nodes.iter().filter(|node| {
            node.role == Role::CheckBox
                && !node.label.is_empty()
                && column.contains(node.rect.center().x)
        }) {
            let text = shown.texts_named(&node.label);
            assert!(
                text.iter()
                    .any(|text| node.rect.expand(0.5).contains_rect(text.rect)),
                "{pane}: {:?} is a checkbox with its sentence after the box: {node:?} {text:?}",
                node.label
            );
            lefts.push((node.label.clone(), node.rect.left()));
        }
    }
    for name in ["Desktop notifications", "Enter sends", "Compact chat list"] {
        assert!(
            lefts.iter().any(|(label, _)| label == name),
            "{name} is a checkbox: {lefts:?}"
        );
    }
    let first = lefts[0].1;
    for (label, left) in &lefts {
        assert!(
            (left - first).abs() < 0.5,
            "{label} starts on the field column ({left} vs {first})"
        );
    }
}

/// Typing in the search opens the first pane with a match and marks the
/// matching rows; nothing found says so in the pane's place.
#[test]
fn search_opens_the_pane_with_the_match_and_marks_the_row() {
    let (mut app, ctx) = settings_app();
    let mark = app.palette.accent.gamma_multiply(0.18);
    for (query, pane, row) in [
        ("proxy", "General", "Proxy"),
        ("compact", "Appearance", "Compact chat list"),
        ("enter sends", "Chats", "Enter sends"),
        ("mention sound", "Notifications", "Mention sound"),
        ("incognito", "Privacy", "Read without marking chats read"),
        ("ffmpeg", "Advanced", "Media tools"),
        ("themes", "Appearance", "Theme"),
    ] {
        app.settings_search = query.into();
        let shown = settle(&mut app, &ctx, Vec::new());
        assert_eq!(shown.selected().as_deref(), Some(pane), "{query}");
        let texts = shown.texts_named(row);
        assert!(!texts.is_empty(), "{query}: {row} shows");
        assert!(
            texts.iter().any(|text| shown
                .fills
                .iter()
                .any(|(rect, fill)| *fill == mark && rect.contains_rect(text.rect))),
            "{query}: the {row} row is marked"
        );
    }
    app.settings_search = "zzqx".into();
    let shown = settle(&mut app, &ctx, Vec::new());
    assert!(
        !shown
            .texts_named("No setting matches \u{201c}zzqx\u{201d}.")
            .is_empty(),
        "no match says so"
    );
}

/// Settings reopens on the pane it showed last, also after a restart, and
/// the arrow keys move along the toolbar while it has focus.
#[test]
fn the_last_pane_is_remembered_and_arrows_move_along_the_toolbar() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 3);
    assert_eq!(shown.selected().as_deref(), Some("Notifications"));
    let saved = serde_json::to_value(&app.settings).unwrap();
    assert_eq!(
        saved.get("settings_pane").and_then(|pane| pane.as_str()),
        Some("notifications"),
        "the pane is saved with the settings"
    );
    // A restart: new settings read back from what was saved.
    let mut settings: Settings = serde_json::from_value(saved).unwrap();
    // With a password saved, Solmu starts locked; the fixture sets it again.
    settings.app_lock_hash = None;
    let root = tempfile::tempdir().unwrap();
    let (mut again, _events) = App::headless(AppDirs::under(root.path()), settings);
    populate(&mut again);
    fixture(&mut again);
    let ctx2 = egui::Context::default();
    ctx2.enable_accesskit();
    again.attach(&ctx2);
    let shown = settle(&mut again, &ctx2, Vec::new());
    assert_eq!(shown.selected().as_deref(), Some("Notifications"));

    // A click gives the Chats button focus; → and ← then move along.
    let chats = shown
        .tabs()
        .into_iter()
        .find(|tab| tab.label == "Chats")
        .expect("the Chats pane button")
        .rect
        .center();
    let shown = settle(&mut again, &ctx2, click(chats));
    assert_eq!(shown.selected().as_deref(), Some("Chats"));
    let shown = settle(
        &mut again,
        &ctx2,
        key(egui::Key::ArrowRight, egui::Modifiers::NONE),
    );
    assert_eq!(shown.selected().as_deref(), Some("Notifications"));
    settle(
        &mut again,
        &ctx2,
        key(egui::Key::ArrowLeft, egui::Modifiers::NONE),
    );
    let shown = settle(
        &mut again,
        &ctx2,
        key(egui::Key::ArrowLeft, egui::Modifiers::NONE),
    );
    assert_eq!(shown.selected().as_deref(), Some("Appearance"));
}

/// About is not a pane and no pane carries the old About rows; About Solmu
/// is reachable from the command palette on every platform (and from the
/// app menu on the Mac).
#[test]
fn about_is_not_a_pane() {
    let (mut app, ctx) = settings_app();
    for (index, pane) in PANES.iter().enumerate() {
        let shown = choose(&mut app, &ctx, index);
        assert!(
            shown.tabs().iter().all(|tab| tab.label != "About"),
            "no About pane"
        );
        for gone in ["Source code", "whatsapp-rust", "Keyboard shortcuts"] {
            assert!(
                shown
                    .nodes
                    .iter()
                    .all(|node| !(node.role == Role::Button && node.label == gone)),
                "{pane}: {gone} left Settings with About"
            );
        }
    }
    assert!(
        crate::ui::palette::entries(&app, "about")
            .iter()
            .any(|entry| entry.title == "About Solmu"),
        "the command palette offers About Solmu"
    );
}

/// The Accounts pane fits the settings column (owner report, 2026-12-20):
/// a long account name wraps onto plain, unstretched lines, and no
/// account choice or column title runs past the column's right edge.
#[test]
fn the_accounts_pane_fits_its_column_with_a_long_account_name() {
    let (mut app, ctx) = settings_app();
    for accounts in app.beeper_accounts.values_mut() {
        accounts.push(crate::backend::BeeperAccountInfo {
            id: "example-long".into(),
            name: "Example Person With A Long Name".into(),
            network: "Facebook/Messenger".into(),
            status: "connected".into(),
            own_user_id: None,
        });
    }
    let index = PANES.iter().position(|name| *name == "Accounts").unwrap();
    let shown = choose(&mut app, &ctx, index);
    let column = ctx
        .data(|data| data.get_temp::<egui::Rangef>(crate::ui::settings::column_id()))
        .expect("the settings column is laid out");
    let mut problems = Vec::new();
    for painted in shown
        .texts
        .iter()
        .filter(|painted| column.contains(painted.rect.left()))
    {
        if painted.rect.right() > column.max + 0.5 {
            problems.push(format!(
                "{:?} runs past the column ({column:?}): {:?}",
                painted.text, painted.rect
            ));
        }
    }
    let names: Vec<&Painted> = shown
        .texts
        .iter()
        .filter(|painted| painted.text.contains("Example Person"))
        .collect();
    assert!(!names.is_empty(), "the long account name is shown");
    for painted in names {
        if painted.justify {
            problems.push(format!("{:?} is stretched to its wrap width", painted.text));
        }
        if painted.text.contains('\u{2026}') {
            problems.push(format!("{:?} is cut short", painted.text));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// General > Updates has a button that checks now (owner request,
/// 2026-12-20).
#[test]
fn general_has_a_check_now_button_under_updates() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 0);
    assert!(
        shown
            .nodes
            .iter()
            .any(|node| node.role == Role::Button && node.label == "Check Now"),
        "no Check Now button in General"
    );
}

/// A setting that does nothing because of another one says so in its own row,
/// and only then.
#[test]
fn a_setting_held_back_by_another_one_says_so() {
    type Hold = fn(&mut App, bool);
    let cases: [(usize, &str, &str, Hold); 5] = [
        (
            0,
            "Download updates automatically",
            "Nothing downloads while \u{201c}Check for updates\u{201d} is off.",
            |app, held| app.settings.check_for_updates = !held,
        ),
        (
            3,
            "Notify for group messages",
            "Nothing notifies while \u{201c}Desktop notifications\u{201d} is off.",
            |app, held| app.account_mut().settings.notifications = !held,
        ),
        (
            3,
            "Notify while the chat is open",
            "Nothing notifies while \u{201c}Desktop notifications\u{201d} is off.",
            |app, held| app.account_mut().settings.notifications = !held,
        ),
        (
            4,
            "Send read receipts",
            "While Incognito is on, only when you mark a chat read yourself.",
            |app, held| app.settings.beeper.incognito = held,
        ),
        (
            4,
            "Show when you are typing",
            "Not shown while Incognito is on.",
            |app, held| app.settings.beeper.incognito = held,
        ),
    ];
    let (mut app, ctx) = settings_app();
    let mut silent = Vec::new();
    for (pane, name, hint, hold) in cases {
        for held in [false, true] {
            hold(&mut app, held);
            let shown = choose(&mut app, &ctx, pane);
            assert!(!shown.texts_named(name).is_empty(), "{name} is on the page");
            if shown.texts_named(hint).is_empty() == held {
                silent.push(format!("{name}, held back: {held}"));
            }
        }
        hold(&mut app, false);
    }
    assert_eq!(silent, Vec::<String>::new());
}

/// Where the settings column was laid out.
fn column(ctx: &egui::Context) -> egui::Rangef {
    ctx.data(|data| data.get_temp::<egui::Rangef>(crate::ui::settings::column_id()))
        .expect("the settings column is laid out")
}

/// The controls of a pane with `role`: under the toolbar, in the column.
fn controls<'a>(shown: &'a Shown, column: egui::Rangef, role: Role) -> Vec<&'a Node> {
    let under = shown.tabs()[0].rect.bottom();
    shown
        .nodes
        .iter()
        .filter(|node| {
            node.role == role && column.contains(node.rect.center().x) && node.rect.top() > under
        })
        .collect()
}

/// Selkeä, Forms: one control height. Every text field and every button with
/// a name on it is as tall as the menus beside it, so a row has one line.
#[test]
fn fields_and_buttons_of_every_pane_share_one_height() {
    let (mut app, ctx) = settings_app();
    app.app_lock.form = Some(crate::app_lock::Form::new(
        crate::app_lock::FormMode::Change,
    ));
    let mut fields = 0;
    let mut problems = Vec::new();
    for (index, pane) in PANES.iter().enumerate() {
        let shown = choose(&mut app, &ctx, index);
        let column = column(&ctx);
        for role in [Role::TextInput, Role::PasswordInput, Role::Button] {
            for node in controls(&shown, column, role) {
                let named = shown
                    .texts
                    .iter()
                    .any(|text| node.rect.expand(0.5).contains_rect(text.rect));
                // The account list's rows have two lines each.
                let row = *pane == "Accounts" && node.label.contains(" · ");
                if role == Role::Button && (!named || row) {
                    continue;
                }
                fields += usize::from(role != Role::Button);
                if (node.rect.height() - 32.0).abs() > 0.5 {
                    problems.push(format!("{pane}: {role:?} {:?} {:?}", node.label, node.rect));
                }
            }
        }
    }
    assert!(fields >= 5, "the panes have text fields: {fields}");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Selkeä, Settings: buttons in a pane have one shape. The corners of a
/// button with an icon are those of the button without one.
#[test]
fn buttons_of_every_pane_have_the_same_corners() {
    let (mut app, ctx) = settings_app();
    let mut problems = Vec::new();
    for (index, pane) in PANES.iter().enumerate() {
        let shown = choose(&mut app, &ctx, index);
        let column = column(&ctx);
        for node in controls(&shown, column, Role::Button) {
            let named = shown
                .texts
                .iter()
                .any(|text| node.rect.expand(0.5).contains_rect(text.rect));
            let round = shown
                .corners
                .iter()
                .any(|(rect, radius)| node.rect.expand(1.5).contains_rect(*rect) && *radius > 8);
            if named && round {
                problems.push(format!("{pane}: {:?} is a pill", node.label));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Selkeä, Settings: a choice of three is a menu, not a row of buttons.
#[test]
fn voice_notes_is_a_menu_that_names_the_choice() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 6);
    let label = shown.texts_named("Voice notes")[0].rect;
    let menu = controls(&shown, column(&ctx), Role::ComboBox)
        .into_iter()
        .find(|node| node.rect.y_range().contains(label.center().y))
        .expect("Voice notes is a menu")
        .rect;
    assert!(
        shown
            .texts_named("Off")
            .iter()
            .any(|text| menu.contains_rect(text.rect)),
        "the menu shows the choice"
    );
    assert!(shown.texts_named("My server").is_empty(), "closed");
    let shown = settle(&mut app, &ctx, click(menu.center()));
    let server = shown
        .texts_named("My server")
        .first()
        .expect("the open menu offers it")
        .rect
        .center();
    let shown = settle(&mut app, &ctx, click(server));
    assert_eq!(
        app.settings.transcription_engine(),
        crate::settings::TranscriptionEngine::Wyoming
    );
    assert!(!shown.texts_named("Service address").is_empty());
}

/// The media tools are one row that says whether they work and what for, not
/// one row for each program and its path.
#[test]
fn the_media_tools_are_one_row() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 6);
    for program in ["ffmpeg", "ffprobe"] {
        assert!(
            shown.texts_named(program).is_empty(),
            "{program} is not a setting"
        );
    }
    let line = shown.texts_named("Media tools")[0].rect.center().y;
    for name in ["Recheck", "Choose file\u{2026}"] {
        let button = shown.texts_named(name)[0].rect.center().y;
        assert!(
            (button - line).abs() < 2.0,
            "{name} is on the row's line: {button} vs {line}"
        );
    }
}

/// One Theme row holds the menu, the themes folder and the guide.
#[test]
fn the_theme_row_holds_its_folder_and_guide() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 1);
    assert!(shown.texts_named("Themes").is_empty(), "no second row");
    let line = shown.texts_named("Theme")[0].rect.center().y;
    for name in ["Open folder", "How to"] {
        let button = shown.texts_named(name)[0].rect.center().y;
        assert!(
            (button - line).abs() < 2.0,
            "{name} is on the Theme row: {button} vs {line}"
        );
    }
}

/// The wallpaper row says what is chosen, and its button, which opens more,
/// ends in an ellipsis.
#[test]
fn the_wallpaper_button_says_it_opens_more() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 1);
    let line = shown.texts_named("Wallpaper")[0].rect.center().y;
    let button = controls(&shown, column(&ctx), Role::Button)
        .into_iter()
        .find(|node| (node.rect.center().y - line).abs() < 2.0)
        .expect("the wallpaper button");
    assert_eq!(button.label, "Choose\u{2026}");
    settle(&mut app, &ctx, click(button.rect.center()));
    assert_eq!(app.page, Page::Wallpaper);
}

/// Selkeä, Settings: ↓ and ↑ step through the panes with a match while the
/// search has the keyboard, round from the last to the first.
#[test]
fn down_and_up_step_through_the_panes_with_a_match() {
    let (mut app, ctx) = settings_app();
    let shown = settle(&mut app, &ctx, Vec::new());
    let field = shown
        .texts_named("Search settings")
        .first()
        .expect("the search field")
        .rect
        .center();
    settle(&mut app, &ctx, click(field));
    let shown = settle(&mut app, &ctx, vec![egui::Event::Text("message".into())]);
    let first = shown.selected().expect("a pane with a match");
    let mut seen = vec![first.clone()];
    loop {
        let shown = settle(
            &mut app,
            &ctx,
            key(egui::Key::ArrowDown, egui::Modifiers::NONE),
        );
        let next = shown.selected().expect("a pane with a match");
        if next == first {
            break;
        }
        assert!(!seen.contains(&next), "each pane once: {seen:?}, {next}");
        seen.push(next);
    }
    assert!(seen.len() > 1, "↓ reaches another pane: {seen:?}");
    let shown = settle(
        &mut app,
        &ctx,
        key(egui::Key::ArrowUp, egui::Modifiers::NONE),
    );
    assert_eq!(shown.selected().as_ref(), seen.last(), "↑ goes back");
    assert_eq!(app.settings_search, "message", "stepping keeps the search");
    // A new search starts from its own first match.
    let shown = settle(&mut app, &ctx, vec![egui::Event::Text(" content".into())]);
    assert_eq!(shown.selected().as_deref(), Some("Notifications"));
}

/// The count on the queue buttons left with the buttons, and so did its
/// setting.
#[test]
fn no_setting_is_offered_for_counts_nothing_shows() {
    let (mut app, ctx) = settings_app();
    let shown = choose(&mut app, &ctx, 2);
    assert!(shown.texts_named("Show queue counts").is_empty());
}
