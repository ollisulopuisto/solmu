//! Settings: a toolbar of seven panes, one shown at a time, each a Forms
//! grid of rows (a right-aligned label column, then the field column).

use std::borrow::Cow;

use egui::{Align, CornerRadius, Layout, Rect, Sense, Stroke, Vec2, pos2, vec2};

use crate::app::App;
use crate::i18n::Locale;
use crate::model::{Action, Dialog, Page};
use crate::privacy::{PrivacyChoice, PrivacyKind};
use crate::settings::{Settings, SettingsPane, ThemeChoice, WallpaperColor};
use crate::theme::{self, Icon, Palette};
use crate::wallpaper;

use super::{settings_grid as grid, widgets};

/// The settings search field, focused by clicking it.
pub const SEARCH_ID: &str = "settings-search";

/// A settings string with its English source, so the search finds a
/// translated setting by either wording.
#[derive(Clone, Debug, Default)]
struct Text {
    shown: Cow<'static, str>,
    source: Cow<'static, str>,
}

impl From<&'static str> for Text {
    fn from(text: &'static str) -> Self {
        Self {
            shown: text.into(),
            source: text.into(),
        }
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self {
            source: text.clone().into(),
            shown: text.into(),
        }
    }
}

/// Translates a settings string and keeps its English source for the search.
fn translated(locale: Locale, source: &'static str) -> Text {
    Text {
        shown: crate::i18n::gettext(locale, source),
        source: source.into(),
    }
}

/// The words a settings row is found by: its label, its sentence and help,
/// and for rows that draw themselves, the labels of what they contain.
#[derive(Debug, Default)]
struct Row {
    /// The label column's text; empty for a row under the group's first.
    label: Text,
    /// A checkbox's sentence.
    title: Text,
    description: Text,
    keywords: Vec<Text>,
    /// The description is a file path, kept to one line.
    path: bool,
}

/// The settings search, folded like chat search so case and accents do not
/// matter.
struct Filter {
    needle: String,
}

impl Filter {
    fn new(query: &str) -> Self {
        Self {
            needle: crate::util::search_key(query.trim()),
        }
    }

    fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }

    fn finds(&self, text: &Text) -> bool {
        crate::util::search_key(&text.shown).contains(&self.needle)
            || crate::util::search_key(&text.source).contains(&self.needle)
    }

    /// Whether the search matches a row.
    fn matches(&self, row: &Row) -> bool {
        !self.is_empty()
            && (self.finds(&row.label)
                || self.finds(&row.title)
                || self.finds(&row.description)
                || row.keywords.iter().any(|keyword| self.finds(keyword)))
    }
}

type Draw = Box<dyn FnOnce(&mut egui::Ui, &mut App)>;

/// Where a checkbox reads and writes its value.
enum Bind {
    /// A setting.
    Setting(fn(&mut Settings) -> &mut bool),
    /// A setting of the active account.
    Account(fn(&mut crate::settings::AccountSettings) -> &mut bool),
    /// A value changed through its action, which does the rest.
    Action(bool, fn(bool) -> Action),
}

enum Control {
    /// The control in the field column.
    Field(Draw),
    /// A checkbox.
    Check(Bind),
    /// A checkbox with a control at the right end of its line, as Check
    /// Now beside Check for updates.
    CheckWith(Bind, Draw),
    /// Something that lays itself out, like the account card.
    Block(Draw),
}

/// Rows that belong together, split from the next group by a thin rule.
#[derive(Default)]
struct Group {
    entries: Vec<(Row, Control)>,
}

impl Group {
    fn field(
        &mut self,
        label: impl Into<Text>,
        description: impl Into<Text>,
        control: impl FnOnce(&mut egui::Ui, &mut App) + 'static,
    ) {
        self.keyed_field(label, description, Vec::new(), control);
    }

    fn keyed_field(
        &mut self,
        label: impl Into<Text>,
        description: impl Into<Text>,
        keywords: Vec<Text>,
        control: impl FnOnce(&mut egui::Ui, &mut App) + 'static,
    ) {
        let row = Row {
            label: label.into(),
            description: description.into(),
            keywords,
            ..Row::default()
        };
        self.entries.push((row, Control::Field(Box::new(control))));
    }

    /// A field whose description is a file path.
    fn path_field(
        &mut self,
        label: impl Into<Text>,
        path: &std::path::Path,
        keywords: Vec<Text>,
        control: impl FnOnce(&mut egui::Ui, &mut App) + 'static,
    ) {
        self.keyed_field(label, path.display().to_string(), keywords, control);
        if let Some((row, _)) = self.entries.last_mut() {
            row.path = true;
        }
    }

    fn check(
        &mut self,
        label: impl Into<Text>,
        title: impl Into<Text>,
        description: impl Into<Text>,
        bind: Bind,
    ) {
        let row = Row {
            label: label.into(),
            title: title.into(),
            description: description.into(),
            ..Row::default()
        };
        self.entries.push((row, Control::Check(bind)));
    }

    fn check_with(
        &mut self,
        label: impl Into<Text>,
        title: impl Into<Text>,
        description: impl Into<Text>,
        keywords: Vec<Text>,
        bind: Bind,
        control: impl FnOnce(&mut egui::Ui, &mut App) + 'static,
    ) {
        let row = Row {
            label: label.into(),
            title: title.into(),
            description: description.into(),
            keywords,
            ..Row::default()
        };
        self.entries
            .push((row, Control::CheckWith(bind, Box::new(control))));
    }

    fn block(&mut self, keywords: Vec<Text>, draw: impl FnOnce(&mut egui::Ui, &mut App) + 'static) {
        let row = Row {
            keywords,
            ..Row::default()
        };
        self.entries.push((row, Control::Block(Box::new(draw))));
    }
}

/// One pane of Settings and its groups of rows.
struct Pane {
    kind: SettingsPane,
    groups: Vec<Group>,
}

impl Pane {
    fn new(kind: SettingsPane, groups: Vec<Group>) -> Self {
        Self {
            kind,
            groups: groups
                .into_iter()
                .filter(|group| !group.entries.is_empty())
                .collect(),
        }
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.groups
            .iter()
            .flat_map(|group| group.entries.iter().map(|(row, _)| row))
    }

    /// Whether the search finds a row of this pane.
    fn matches(&self, filter: &Filter) -> bool {
        self.rows().any(|row| filter.matches(row))
    }

    /// Draws the pane's groups, marking the rows the search finds.
    fn show(self, ui: &mut egui::Ui, app: &mut App, filter: &Filter) {
        let palette = app.palette;
        let mark = mark_color(&palette);
        for (index, group) in self.groups.into_iter().enumerate() {
            if index > 0 {
                grid::rule(ui, &palette);
            }
            for (row, control) in group.entries {
                let hit = filter.matches(&row);
                let behind = ui.painter().add(egui::Shape::Noop);
                let top = ui.cursor().top();
                match control {
                    Control::Field(control) if row.path => {
                        grid::path_row(
                            ui,
                            &palette,
                            &row.label.shown,
                            &row.description.shown,
                            |ui| control(ui, app),
                        );
                    }
                    Control::Field(control) => {
                        grid::row(
                            ui,
                            &palette,
                            &row.label.shown,
                            &row.description.shown,
                            |ui| control(ui, app),
                        );
                    }
                    Control::Check(bind) => {
                        check(ui, app, &row, bind);
                    }
                    Control::CheckWith(bind, control) => {
                        let line = check(ui, app, &row, bind);
                        beside(ui, app, line, control);
                    }
                    Control::Block(draw) => draw(ui, app),
                }
                if hit {
                    let left = ui.max_rect().left();
                    let right = ui.max_rect().right();
                    let bottom = ui.cursor().top() - grid::ROW_GAP;
                    let rect = Rect::from_min_max(pos2(left, top), pos2(right, bottom.max(top)))
                        .expand2(vec2(8.0, 4.0));
                    ui.painter().set(
                        behind,
                        egui::Shape::rect_filled(rect, CornerRadius::same(theme::RADIUS), mark),
                    );
                }
            }
        }
    }
}

/// The tint behind a row the search finds: the accent's subtle tint, as on
/// a chosen filter chip.
fn mark_color(palette: &Palette) -> egui::Color32 {
    palette.accent.gamma_multiply(0.18)
}

/// The narrowest room beside a checkbox that still takes its control;
/// with less, the control goes under the row.
const BESIDE_MIN_WIDTH: f32 = 120.0;

/// Draws `control` at the right end of the checkbox line `line`.
fn beside(ui: &mut egui::Ui, app: &mut App, line: Rect, control: Draw) {
    let left = line.right() + grid::COLUMN_GAP;
    let right = ui.max_rect().right();
    if right - left < BESIDE_MIN_WIDTH {
        ui.horizontal(|ui| {
            ui.add_space(line.left() - ui.max_rect().left());
            control(ui, app);
        });
        ui.add_space(grid::ROW_GAP);
        return;
    }
    let rect = Rect::from_min_max(
        pos2(left, line.center().y - grid::CONTROL_HEIGHT / 2.0),
        pos2(right, line.center().y + grid::CONTROL_HEIGHT / 2.0),
    );
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    control(&mut cell, app);
}

/// A checkbox row, writing its value where `bind` says. Returns the
/// checkbox's line.
fn check(ui: &mut egui::Ui, app: &mut App, row: &Row, bind: Bind) -> Rect {
    let palette = app.palette;
    let mut value = match &bind {
        Bind::Setting(field) => *field(&mut app.settings),
        Bind::Account(field) => *field(&mut app.account_mut().settings),
        Bind::Action(value, _) => *value,
    };
    let (_, response) = grid::check(
        ui,
        &palette,
        &row.label.shown,
        &mut value,
        &row.title.shown,
        &row.description.shown,
    );
    if !response.changed() {
        return response.rect;
    }
    match bind {
        Bind::Setting(field) => {
            *field(&mut app.settings) = value;
            app.actions.push(Action::SettingsChanged);
        }
        Bind::Account(field) => {
            *field(&mut app.account_mut().settings) = value;
            app.account_mut().mark_settings_dirty();
        }
        Bind::Action(_, action) => app.actions.push(action(value)),
    }
    response.rect
}

/// The pane the search opens: one whose name it finds, else the first with
/// a matching row. `None` when nothing matches.
fn searched_pane(panes: &[Pane], filter: &Filter, locale: Locale) -> Option<SettingsPane> {
    panes
        .iter()
        .find(|pane| filter.finds(&translated(locale, pane.kind.name())))
        .or_else(|| panes.iter().find(|pane| pane.matches(filter)))
        .map(|pane| pane.kind)
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // Whether Punakynä is installed is looked up off this thread.
    app.proofread.probe_installed();
    if theme::chrome_in_headers(ui.ctx()) {
        super::banner(app, ui);
    }
    let palette = app.palette;
    let locale = app.locale;
    let filter = Filter::new(&app.settings_search);
    let mut panes = panes(app);
    let found = if filter.is_empty() {
        Some(app.settings.settings_pane)
    } else {
        searched_pane(&panes, &filter, locale)
    };
    let chosen = found.unwrap_or(app.settings.settings_pane);
    choose_by_number(app, ui);

    // The caption buttons Solmu draws, beside the column's title row when
    // it reaches the top-right corner, or above it when the window is narrow.
    let page = ui.max_rect();
    let column_width = (page.width() - 2.0 * SIDE_MARGIN).clamp(0.0, COLUMN_WIDTH);
    let room = super::caption_room(
        ui.ctx(),
        Rect::from_min_size(
            pos2(
                page.center().x - column_width / 2.0,
                page.top() + TOP_MARGIN,
            ),
            vec2(column_width, 32.0),
        ),
        if column_width < grid::NARROW {
            TITLE_MIN_CONTENT
        } else {
            TITLE_MIN_CONTENT + SEARCH_WIDTH + 16.0
        },
    );
    // The column keeps a readable width and sits in the middle of a wide
    // window instead of leaving the space on its right empty.
    let full = ui.available_width();
    let width = column_width.min((full - 2.0 * SIDE_MARGIN).max(0.0));
    let left = ui.cursor().min.x + (full - width) / 2.0;
    ui.ctx()
        .data_mut(|data| data.insert_temp(column_id(), egui::Rangef::new(left, left + width)));
    let header = Rect::from_min_size(
        pos2(left, ui.cursor().min.y + TOP_MARGIN),
        vec2(width, ui.available_height()),
    );
    let header = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(header)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_width(width);
                grid::style(ui);
                ui.add_space(room.top);
                let narrow = width < grid::NARROW;
                ui.horizontal(|ui| {
                    ui.add_space(room.left);
                    if theme::icon_button(
                        ui,
                        Icon::ArrowLeft,
                        20.0,
                        palette.secondary,
                        palette.text,
                        "Back (Esc)",
                    )
                    .clicked()
                    {
                        app.actions.push(Action::Open(Page::Chats));
                    }
                    theme::text(
                        ui,
                        crate::i18n::gettext(locale, chosen.name()),
                        theme::bold(24.0),
                        palette.text,
                    );
                    if !narrow {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(room.right);
                            search(app, ui, SEARCH_WIDTH);
                        });
                    }
                });
                if narrow {
                    ui.add_space(8.0);
                    search(app, ui, width);
                }
                ui.add_space(12.0);
                toolbar(app, ui, chosen);
                ui.add_space(4.0);
                let (rule, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                ui.painter().hline(
                    rule.x_range(),
                    rule.center().y,
                    egui::Stroke::new(1.0, palette.outline.gamma_multiply(0.5)),
                );
            },
        )
        .response
        .rect;
    // The pane under the toolbar. It fits the default window; a scroll
    // area only catches a window made smaller than that.
    let body = Rect::from_min_max(
        pos2(page.left(), header.bottom()),
        pos2(page.right(), page.bottom()),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("settings", chosen))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let full = ui.available_width();
                    let column = Rect::from_min_size(
                        ui.cursor().min + vec2((full - width) / 2.0, grid::GROUP_GAP + 4.0),
                        vec2(width, ui.available_height()),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(column)
                            .layout(Layout::top_down(Align::Min)),
                        |ui| {
                            ui.set_width(width);
                            grid::style(ui);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            match found {
                                Some(kind) => {
                                    let index = panes
                                        .iter()
                                        .position(|pane| pane.kind == kind)
                                        .expect("every pane is built");
                                    panes.swap_remove(index).show(ui, app, &filter);
                                }
                                None => {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        theme::paragraph(
                                            ui,
                                            crate::i18n::gettext(
                                                locale,
                                                "No setting matches “{query}”.",
                                            )
                                            .replace("{query}", app.settings_search.trim()),
                                            theme::regular(14.0),
                                            palette.secondary,
                                        );
                                    });
                                }
                            }
                        },
                    );
                    ui.add_space(TOP_MARGIN);
                });
        },
    );
}

/// Widest the settings column grows.
const COLUMN_WIDTH: f32 = grid::COLUMN_WIDTH;
/// Least space beside the settings column.
const SIDE_MARGIN: f32 = 32.0;
/// Space above the settings column.
const TOP_MARGIN: f32 = 24.0;
/// The search field's width at the right of the title row.
const SEARCH_WIDTH: f32 = 200.0;
/// What the title row needs beside the caption buttons Solmu draws: Back
/// and the title, and the search field when it shares the row.
const TITLE_MIN_CONTENT: f32 = 220.0;
/// A pane button's icon, and its name under it.
const PANE_ICON: f32 = 26.0;
const PANE_NAME: f32 = 11.5;

/// Where the settings column was laid out, for layout tests.
pub fn column_id() -> egui::Id {
    egui::Id::new("settings-column")
}

/// A pane button's id, so the arrow keys can hand focus along the toolbar.
fn pane_button_id(pane: SettingsPane) -> egui::Id {
    egui::Id::new(("settings-pane", pane))
}

/// The icon of a pane's button.
fn pane_icon(pane: SettingsPane) -> Icon {
    match pane {
        SettingsPane::General => Icon::Settings,
        SettingsPane::Appearance => Icon::Sun,
        SettingsPane::Chats => Icon::MessageCircle,
        SettingsPane::Notifications => Icon::Bell,
        SettingsPane::Privacy => Icon::Shield,
        SettingsPane::Accounts => Icon::Users,
        SettingsPane::Advanced => Icon::SlidersHorizontal,
    }
}

/// Shows `pane` from now on, and next time Settings opens. Choosing a pane
/// ends a search.
fn choose(app: &mut App, pane: SettingsPane) {
    if !app.settings_search.is_empty() {
        app.actions.push(Action::SearchSettings(String::new()));
    }
    if app.settings.settings_pane != pane {
        app.settings.settings_pane = pane;
        app.actions.push(Action::SettingsChanged);
    }
}

/// Command+1 to Command+7 (Ctrl off the Mac) choose a pane by its place.
fn choose_by_number(app: &mut App, ui: &egui::Ui) {
    if app.dialog.is_some() {
        return;
    }
    const KEYS: [egui::Key; 7] = [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
        egui::Key::Num6,
        egui::Key::Num7,
    ];
    let pressed = ui.input_mut(|input| {
        KEYS.iter()
            .position(|key| input.consume_key(egui::Modifiers::COMMAND, *key))
    });
    if let Some(index) = pressed {
        choose(app, SettingsPane::ALL[index]);
    }
}

/// The pane buttons, left to right: an icon with the pane's name under it.
/// The chosen one has the active surface behind it and its icon in the
/// accent. ← and → move along the toolbar while a button has focus.
fn toolbar(app: &mut App, ui: &mut egui::Ui, chosen: SettingsPane) {
    let palette = app.palette;
    let locale = app.locale;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
        for (index, pane) in SettingsPane::ALL.into_iter().enumerate() {
            let selected = pane == chosen;
            let name = crate::i18n::gettext(locale, pane.name());
            let text = widgets::line(
                ui,
                &name,
                theme::regular(PANE_NAME),
                palette.text,
                f32::INFINITY,
                1,
            );
            let size = vec2(
                (text.size().x + 16.0).max(64.0),
                5.0 + PANE_ICON + 2.0 + text.size().y + 4.0,
            );
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let id = pane_button_id(pane);
            let response = ui.interact(rect, id, Sense::click());
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            theme::reveal_focus(&response);
            theme::focus_outline(ui, id, rect, f32::from(theme::RADIUS));
            if ui.is_rect_visible(rect) {
                let fill = if selected {
                    palette.surface_active
                } else if response.hovered() {
                    palette.surface_hover
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(theme::RADIUS), fill);
                let (tint, label) = if selected {
                    (palette.accent, palette.text)
                } else {
                    (palette.secondary, palette.secondary)
                };
                let icon = Rect::from_center_size(
                    pos2(rect.center().x, rect.top() + 5.0 + PANE_ICON / 2.0),
                    Vec2::splat(PANE_ICON),
                );
                theme::paint_icon(ui, pane_icon(pane), icon, PANE_ICON, tint);
                text.paint(
                    ui,
                    pos2(rect.center().x - text.size().x / 2.0, icon.bottom() + 2.0),
                    label,
                );
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    selected,
                    name.as_ref(),
                )
            });
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_role(egui::accesskit::Role::Tab);
                node.set_selected(selected);
            });
            let shortcut = super::keys::label(&format!("Ctrl+{}", index + 1));
            let response = response.on_hover_text(format!("{name} ({shortcut})"));
            if response.clicked() {
                choose(app, pane);
                // The arrow keys then move along the toolbar from here.
                response.request_focus();
            }
            if response.has_focus() {
                let step = ui.input_mut(|input| {
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                        1
                    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                        SettingsPane::ALL.len() - 1
                    } else {
                        0
                    }
                });
                if step > 0 {
                    let next = SettingsPane::ALL[(index + step) % SettingsPane::ALL.len()];
                    choose(app, next);
                    ui.memory_mut(|memory| memory.request_focus(pane_button_id(next)));
                }
            }
        }
    });
}

/// The search field at the right of the title row.
fn search(app: &mut App, ui: &mut egui::Ui, width: f32) {
    let palette = app.palette;
    let mut text = app.settings_search.clone();
    let response = widgets::search_field_sized(
        ui,
        &palette,
        egui::Id::new(SEARCH_ID),
        &mut text,
        &crate::i18n::gettext(app.locale, "Search settings"),
        width,
        32.0,
        8.0,
    );
    if text != app.settings_search {
        app.actions.push(Action::SearchSettings(text));
    }
    if app.focus_settings_search {
        app.focus_settings_search = false;
        response.request_focus();
    }
}

/// The translation set-up Advanced opens: where the model runs, which one,
/// the language, and a place to try it.
pub fn translation_dialog(app: &mut App, ui: &mut egui::Ui) {
    grid::style(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    local_ai_settings(ui, app);
    grid::rule(ui, &app.palette.clone());
    local_ai_try(ui, app);
}

/// Who sees what of the account, as the phone keeps it: one menu per kind,
/// editable while connected with a fresh reading.
pub fn account_privacy_dialog(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let palette = app.palette;
    grid::style(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
    let editable = app.is_connected() && app.account_privacy.editable();
    let note = if app.account_privacy.fetch_failed {
        Some(crate::i18n::gettext(
            locale,
            "Could not load your account privacy. Trying again when Solmu reconnects.",
        ))
    } else if !app.is_connected() {
        Some(crate::i18n::gettext(
            locale,
            "Connect to WhatsApp to change your account privacy.",
        ))
    } else if !app.account_privacy.loaded {
        Some(crate::i18n::gettext(
            locale,
            "Loading your account privacy…",
        ))
    } else {
        None
    };
    if let Some(note) = note {
        widgets::rich_text(ui, &note, theme::regular(13.0), palette.secondary);
        ui.add_space(12.0);
    }
    for kind in PrivacyKind::ALL {
        let Some(current) = app.account_privacy.get(kind) else {
            continue;
        };
        let mut description = kind.hint(locale).into_owned();
        // The people an Except list leaves out are chosen on the phone.
        if current == PrivacyChoice::Except {
            let note = crate::i18n::gettext(locale, "Change who is excluded on your phone.");
            description = if description.is_empty() {
                note.into_owned()
            } else {
                format!("{description} {note}")
            };
        }
        widgets::setting_row(ui, &palette, &kind.label(locale), &description, |ui| {
            ui.add_enabled_ui(editable, |ui| privacy_control(ui, app, kind));
        });
    }
}

/// Inventory is authoritative for identity/status; chat rows provide a fallback
/// network label for older APIs that omit it. Never infer a connected status.
/// An account panel widget's rect key, so interaction tests can find the
/// theme combo and its items without depending on egui's id chain.
pub(crate) fn beeper_account_widget_id(account: &str, widget: &str) -> egui::Id {
    egui::Id::new(("beeper-account-widget", account, widget))
}

fn beeper_account_rows(
    app: &App,
) -> std::collections::BTreeMap<String, (String, String, String, String)> {
    let mut rows = std::collections::BTreeMap::new();
    for (origin, accounts) in &app.beeper_accounts {
        for account in accounts {
            let key =
                serde_json::to_string(&(origin, &account.id)).expect("string pair serializes");
            let network = if account.network.is_empty() {
                "Network not supplied"
            } else {
                &account.network
            };
            rows.insert(
                key,
                (
                    format!("{network} · {}", account.name),
                    account.id.clone(),
                    origin.clone(),
                    account.status.clone(),
                ),
            );
        }
    }
    for chat in &app.chats {
        if let Some(key) = chat.backend_settings_key() {
            rows.entry(key).or_insert_with(|| {
                (
                    chat.network
                        .clone()
                        .unwrap_or_else(|| "Network not supplied".into()),
                    chat.backend_account.clone().unwrap_or_default(),
                    chat.backend_origin.clone().unwrap_or_default(),
                    "Not supplied".into(),
                )
            });
        }
    }
    rows
}

/// Every pane, in toolbar order, with the rows this setup offers.
fn panes(app: &App) -> Vec<Pane> {
    let beeper = !app.backend.is_offline() || !app.beeper_accounts.is_empty();
    vec![
        Pane::new(SettingsPane::General, general(app)),
        Pane::new(SettingsPane::Appearance, appearance(app, beeper)),
        Pane::new(SettingsPane::Chats, chats(app)),
        Pane::new(SettingsPane::Notifications, notifications(app, beeper)),
        Pane::new(SettingsPane::Privacy, privacy(app, beeper)),
        Pane::new(SettingsPane::Accounts, accounts(app, beeper)),
        Pane::new(SettingsPane::Advanced, advanced(app, beeper)),
    ]
}

/// Starting and running, language, updates, the network and files.
fn general(app: &App) -> Vec<Group> {
    let locale = app.locale;
    let palette = app.palette;
    let mut startup = Group::default();
    let startup_label = translated(locale, "Startup");
    if let Some(enabled) = app.start_with_system {
        startup.check(
            startup_label.clone(),
            translated(locale, "Start at login"),
            translated(locale, "Starts in the tray, without a window."),
            Bind::Action(enabled, Action::SetStartWithSystem),
        );
    }
    startup.check(
        if app.start_with_system.is_some() {
            Text::default()
        } else {
            startup_label
        },
        translated(locale, "Keep running when the window closes"),
        keyed(translated(locale, "Quit from the tray or with Ctrl+Q.")),
        Bind::Setting(|settings| &mut settings.keep_running_in_background),
    );
    if crate::biometrics::supported() {
        startup.check(
            Text::default(),
            translated(locale, "Allow App Nap"),
            translated(
                locale,
                "Saves battery. macOS may pause Solmu, and new messages can arrive late.",
            ),
            Bind::Action(app.settings.allow_app_nap, Action::SetAllowAppNap),
        );
    }

    whatsapp_links(app, &mut startup);

    let mut language = Group::default();
    language.field(translated(locale, "Language"), "", language_picker);

    let mut updates = Group::default();
    let check_now = translated(locale, "Check Now");
    updates.check_with(
        translated(locale, "Updates"),
        translated(locale, "Check for updates"),
        translated(locale, "Once a day."),
        vec![check_now.clone()],
        Bind::Setting(|settings| &mut settings.check_for_updates),
        move |ui, app| {
            if let Some(update) = &app.update {
                let label = crate::i18n::gettext(app.locale, "Update to {version}")
                    .replace("{version}", &update.version);
                if ui.button(label).clicked() {
                    app.actions.push(Action::ShowUpdate);
                }
                return;
            }
            let checking = app.update_check_asked;
            let text = if checking {
                crate::i18n::gettext(app.locale, "Checking\u{2026}").into_owned()
            } else {
                check_now.shown.to_string()
            };
            if ui.add_enabled(!checking, egui::Button::new(text)).clicked() {
                app.actions.push(Action::CheckForUpdates);
            }
        },
    );
    updates.check(
        Text::default(),
        translated(locale, "Download updates automatically"),
        translated(locale, "Restarting stays your choice."),
        Bind::Setting(|settings| &mut settings.download_updates_automatically),
    );

    let mut network = Group::default();
    let environment = app
        .settings
        .proxy
        .is_empty()
        .then(crate::proxy::for_downloads)
        .flatten();
    let description = match environment {
        Some(proxy) => {
            let redacted = proxy.redacted();
            let text = translated(locale, "Using {proxy} from the environment.");
            Text {
                shown: text.shown.replace("{proxy}", &redacted).into(),
                source: text.source.replace("{proxy}", &redacted).into(),
            }
        }
        None => translated(
            locale,
            "For messages, media and updates. Empty uses ALL_PROXY or HTTPS_PROXY.",
        ),
    };
    network.field(translated(locale, "Proxy"), description, move |ui, app| {
        let id = egui::Id::new("settings-proxy-draft");
        let mut draft = ui
            .data(|data| data.get_temp::<String>(id))
            .unwrap_or_else(|| app.settings.proxy.clone());
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft)
                .hint_text("socks5h://127.0.0.1:9050")
                .font(theme::regular(13.0))
                .text_color(palette.text)
                .desired_width(grid::TEXT_WIDTH.min(ui.available_width())),
        );
        if response.lost_focus() {
            app.actions.push(Action::SetProxy(draft.clone()));
            ui.data_mut(|data| data.remove::<String>(id));
        } else if response.has_focus() {
            ui.data_mut(|data| data.insert_temp(id, draft));
        }
    });

    let mut files = Group::default();
    let open_folder = crate::i18n::gettext(locale, "Open folder");
    let custom = app.settings.download_folder.clone();
    let media = custom
        .clone()
        .unwrap_or_else(|| app.account().dirs.media_cache_dir());
    files.path_field(
        translated(locale, "Downloads"),
        &media.clone(),
        vec![
            translated(locale, "Media cache (default download location)"),
            translated(locale, "Change…"),
        ],
        {
            let open_folder = open_folder.clone();
            move |ui, app| {
                if theme::soft_button(ui, &palette, Some(Icon::ExternalLink), &open_folder, false)
                    .clicked()
                {
                    let _ = std::fs::create_dir_all(&media);
                    app.actions.push(Action::OpenFolder(media.clone()));
                }
                if theme::soft_button(
                    ui,
                    &palette,
                    None,
                    &crate::i18n::gettext(app.locale, "Change…"),
                    false,
                )
                .clicked()
                {
                    app.actions.push(Action::PickDownloadFolder);
                }
                if custom.is_some()
                    && theme::soft_button(
                        ui,
                        &palette,
                        None,
                        &crate::i18n::gettext(app.locale, "Use default"),
                        false,
                    )
                    .clicked()
                {
                    app.actions.push(Action::SetDownloadFolder(None));
                }
            }
        },
    );
    // The account on screen: each number keeps its own archive and media.
    let state = app.account().dirs.state.clone();
    files.keyed_field(
        translated(locale, "App data"),
        translated(
            locale,
            "Settings and encrypted drafts. Message history stays in Beeper.",
        ),
        vec![translated(locale, "Local app data")],
        move |ui, app| {
            if theme::soft_button(ui, &palette, Some(Icon::ExternalLink), &open_folder, false)
                .clicked()
            {
                app.actions.push(Action::OpenFolder(state));
            }
        },
    );
    files.block(
        vec![
            translated(locale, "Storage used"),
            "Disposable".into(),
            translated(locale, "Cache limit"),
            "Budget".into(),
            translated(locale, "Media cache"),
            translated(locale, "Images"),
            translated(locale, "Videos and GIFs"),
            translated(locale, "Stickers"),
            translated(locale, "Other"),
            translated(locale, "Clear…"),
        ],
        storage_usage,
    );
    // As in the sketch, the proxy shares a group with the folders.
    network.entries.append(&mut files.entries);
    vec![startup, language, updates, network]
}

/// How Solmu looks: theme, type, size, motion and the chat list.
/// Which app opens WhatsApp links, with the button that moves them to Solmu
/// or back. Only where Solmu can open them: an installed copy on a Mac.
fn whatsapp_links(app: &App, group: &mut Group) {
    let locale = app.locale;
    let palette = app.palette;
    let Some(found) = &app.link_handler.found else {
        return;
    };
    let named = |text: Text, name: &str| Text {
        shown: text.shown.replace("{app}", name).into(),
        source: text.source.replace("{app}", name).into(),
    };
    let current = match &found.current {
        Some(app) => app.name.clone(),
        None => crate::i18n::gettext(locale, "No app").into_owned(),
    };
    let asks = translated(locale, "macOS asks you before it changes this.");
    let open_in = translated(locale, "Open in {app}");
    let before = app.settings.whatsapp_links_before.as_ref();
    let (description, button) = match before {
        _ if !found.ours => (asks, Some(named(open_in, "Solmu"))),
        Some(before) if found.before_installed => (asks, Some(named(open_in, &before.name))),
        Some(before) => (
            named(
                translated(
                    locale,
                    "{app}, which opened them before, is no longer installed.",
                ),
                &before.name,
            ),
            None,
        ),
        None => (Text::default(), None),
    };
    let take = !found.ours;
    group.keyed_field(
        translated(locale, "WhatsApp links"),
        description,
        button.iter().cloned().collect(),
        move |ui, app| {
            ui.label(
                egui::RichText::new(current)
                    .font(theme::medium(14.0))
                    .color(palette.text),
            );
            let Some(button) = button else {
                return;
            };
            let clicked = ui
                .add_enabled_ui(!app.link_handler.asking(), |ui| {
                    theme::soft_button(ui, &palette, None, &button.shown, false).clicked()
                })
                .inner;
            if clicked {
                app.actions.push(Action::SetWhatsappLinks(take));
            }
        },
    );
}

fn appearance(app: &App, beeper: bool) -> Vec<Group> {
    let locale = app.locale;
    let palette = app.palette;
    let mut look = Group::default();
    let status = app
        .custom_themes
        .status(app.settings.custom_theme.as_deref());
    let detail = if let Some(status) = status {
        theme::theme_status(status).to_owned().into()
    } else if app.custom_themes.follows_omarchy() {
        translated(locale, "Follow system uses your Omarchy colours.")
    } else {
        Text::default()
    };
    look.field(translated(locale, "Theme"), detail, theme_picker);
    look.field(translated(locale, "Themes"), "", |ui, app| {
        if ui
            .button(crate::i18n::gettext(app.locale, "Open folder"))
            .clicked()
        {
            app.actions.push(Action::OpenThemesFolder);
        }
        if ui
            .button(crate::i18n::gettext(app.locale, "How to"))
            .clicked()
        {
            app.actions.push(Action::OpenUrl(THEMES_GUIDE.to_owned()));
        }
    });
    look.field(
        translated(locale, "Font"),
        translated(
            locale,
            "System is your desktop's interface font. Inter looks the same on every computer.",
        ),
        font_picker,
    );
    look.field(
        translated(locale, "Wallpaper"),
        Text::default(),
        move |ui, app| {
            let label = if app.account().settings.wallpaper_image.is_some() {
                crate::i18n::gettext(app.locale, "Image").into_owned()
            } else {
                wallpaper_label(app.locale, app.settings.wallpaper_color_for(palette.dark))
            };
            if theme::soft_button(ui, &palette, Some(Icon::ChevronRight), &label, false).clicked() {
                app.actions.push(Action::Open(Page::Wallpaper));
            }
        },
    );

    let mut size = Group::default();
    size.field(
        translated(locale, "Zoom"),
        keyed(translated(
            locale,
            "Ctrl+Plus and Ctrl+Minus work anywhere, and Ctrl+0 resets it.",
        )),
        move |ui, app| {
            if ui.button(crate::i18n::gettext(locale, "Smaller")).clicked() {
                app.actions.push(Action::ZoomBy(-0.1));
            }
            theme::text(
                ui,
                format!("{:.0}%", app.settings.zoom * 100.0),
                theme::medium(14.0),
                palette.text,
            );
            if ui.button(crate::i18n::gettext(locale, "Larger")).clicked() {
                app.actions.push(Action::ZoomBy(0.1));
            }
        },
    );
    size.check(
        translated(locale, "Motion"),
        translated(locale, "Reduce motion"),
        translated(locale, "Show bubble size changes instantly."),
        Bind::Setting(|settings| &mut settings.reduce_motion),
    );
    // macOS keeps its own traffic lights over Solmu's headers.
    if cfg!(any(windows, target_os = "linux")) {
        size.check(
            translated(locale, "Window"),
            translated(locale, "Custom title bar"),
            translated(
                locale,
                "Draw Solmu's own title bar and window buttons instead of the desktop's.",
            ),
            Bind::Action(app.settings.custom_titlebar, Action::SetCustomTitlebar),
        );
    }

    let mut list = Group::default();
    if beeper {
        list.check(
            translated(locale, "Chat list"),
            translated(locale, "Compact chat list"),
            translated(locale, "Smaller rows."),
            Bind::Setting(|settings| &mut settings.beeper.compact_list),
        );
        list.check(
            Text::default(),
            translated(locale, "Show message previews"),
            translated(locale, "The latest message under each chat."),
            Bind::Setting(|settings| &mut settings.beeper.show_previews),
        );
        list.check(
            Text::default(),
            translated(locale, "Show unread counts"),
            translated(locale, "Off keeps a dot without the number."),
            Bind::Setting(|settings| &mut settings.beeper.show_unread_counts),
        );
        list.check(
            Text::default(),
            translated(locale, "Show network and account labels"),
            translated(locale, "The chat header always shows them."),
            Bind::Setting(|settings| &mut settings.beeper.show_network_labels),
        );
    }
    vec![look, size, list]
}

/// The work itself: queues, writing, media, history and quick reactions.
fn chats(app: &App) -> Vec<Group> {
    let locale = app.locale;
    let mut queues = Group::default();
    queues.check(
        translated(locale, "Queues"),
        translated(locale, "Show queue counts"),
        translated(
            locale,
            "Count chats in All, Unread, Reply later and Read later, within the current search and filters. Linked people count once.",
        ),
        Bind::Setting(|settings| &mut settings.beeper.show_queue_counts),
    );

    let mut writing = Group::default();
    writing.check(
        translated(locale, "Writing"),
        translated(locale, "Enter sends"),
        keyed(translated(locale, "When off, Ctrl+Enter sends.")),
        Bind::Setting(|settings| &mut settings.enter_sends),
    );
    writing.check(
        Text::default(),
        translated(locale, "Proofreading"),
        proofreading_description(locale, app.proofread.installed()),
        Bind::Setting(|settings| &mut settings.proofreading),
    );

    let mut media = Group::default();
    media.check(
        translated(locale, "Media"),
        translated(locale, "Download files automatically"),
        translated(
            locale,
            "Incoming images up to 64 MiB download as soon as received. Other files download as they come into view.",
        ),
        Bind::Account(|settings| &mut settings.auto_download),
    );
    // macOS has no public API to pause other apps' media.
    if crate::media_pause::SUPPORTED {
        media.check(
            Text::default(),
            translated(locale, "Pause other media while recording or playing"),
            translated(locale, "Music and videos in other apps resume afterwards."),
            Bind::Setting(|settings| &mut settings.pause_other_media),
        );
    }

    let mut history = Group::default();
    history.check(
        translated(locale, "History"),
        translated(locale, "Fetch older history"),
        translated(
            locale,
            "Asks your phone in the background for older messages in the open, pinned and ten most recent chats.",
        ),
        Bind::Account(|settings| &mut settings.history_prefetch),
    );
    history.check(
        Text::default(),
        translated(locale, "Keep chats archived"),
        translated(
            locale,
            "When off, a new message brings an archived chat back to the list.",
        ),
        Bind::Action(
            app.settings.keep_chats_archived,
            Action::SetKeepChatsArchived,
        ),
    );

    let mut reactions = Group::default();
    let mut keywords: Vec<Text> = (1..=Settings::QUICK_REACTION_SLOTS)
        .map(|slot| format!("Quick reaction {slot}").into())
        .collect();
    keywords.push(translated(locale, "Pinned"));
    keywords.push(translated(locale, "Choose emoji"));
    reactions.keyed_field(
        translated(locale, "Quick reactions"),
        translated(
            locale,
            "Shown first when you react to a message. An empty slot fills with your most-used reaction.",
        ),
        keywords,
        |ui, app| {
            for slot in 0..Settings::QUICK_REACTION_SLOTS {
                quick_reaction_slot(ui, app, slot);
            }
        },
    );
    vec![queues, writing, media, history, reactions]
}

/// Everything that decides when and how Solmu alerts.
fn notifications(app: &App, beeper: bool) -> Vec<Group> {
    let locale = app.locale;
    let on = app.account().settings.notifications;
    let mut notify = Group::default();
    notify.check(
        translated(locale, "Notify me"),
        translated(locale, "Desktop notifications"),
        translated(
            locale,
            "For chats you are not looking at. Muted chats stay quiet.",
        ),
        Bind::Account(|settings| &mut settings.notifications),
    );
    let mut sounds = Group::default();
    if on {
        notify.check(
            Text::default(),
            translated(locale, "Show message content"),
            translated(locale, "When off, they say only “New message”."),
            Bind::Setting(|settings| &mut settings.notification_content),
        );
        notify.field(
            translated(locale, "Limit repeat notifications"),
            translated(
                locale,
                "After one notification, a chat stays quiet for 10 minutes. Opening the chat resets this. In groups, mentions and replies to you still notify.",
            ),
            |ui, app| {
                let palette = app.palette;
                let locale = app.locale;
                let selected = app.account().settings.limit_notifications;
                let response = egui::ComboBox::from_id_salt("limit_notifications")
                    .selected_text(selected.label(locale))
                    .width(grid::MENU_WIDTH.min(ui.available_width()))
                    .show_ui(ui, |ui| {
                        for limit in crate::settings::NotificationLimit::ALL {
                            if theme_option(
                                ui,
                                &palette,
                                limit.label(locale).as_ref(),
                                limit == selected,
                            ) {
                                app.account_mut().settings.limit_notifications = limit;
                                app.account_mut().mark_settings_dirty();
                            }
                        }
                    });
                theme::reveal_focus(&response.response);
            },
        );
        let (title, description) = sound_text(locale, false);
        sounds.field(title, description, |ui, app| sound_control(ui, app, false));
        let (title, description) = sound_text(locale, true);
        sounds.field(title, description, |ui, app| sound_control(ui, app, true));
    }
    let mut groups = Group::default();
    let groups_label = translated(locale, "Group chats");
    if beeper {
        groups.check(
            groups_label.clone(),
            translated(locale, "Notify for group messages"),
            translated(locale, "Mentions and replies to you still notify."),
            Bind::Setting(|settings| &mut settings.beeper.notify_group_messages),
        );
    }
    if on {
        groups.check(
            if beeper {
                Text::default()
            } else {
                groups_label
            },
            translated(locale, "Play sounds for group messages"),
            translated(
                locale,
                "When off, only mentions and replies to you make a sound.",
            ),
            Bind::Setting(|settings| &mut settings.group_sounds),
        );
    }
    let mut open = Group::default();
    if beeper {
        open.check(
            translated(locale, "Open chat"),
            translated(locale, "Notify while the chat is open"),
            Text::default(),
            Bind::Setting(|settings| &mut settings.beeper.notify_focused_chat),
        );
    }
    vec![notify, sounds, groups, open]
}

/// What others see, what is fetched, and locks.
fn privacy(app: &App, beeper: bool) -> Vec<Group> {
    let locale = app.locale;
    let palette = app.palette;
    let mut others = Group::default();
    let receipts_note = if app.account_receipts_off {
        translated(locale, "Off for your account, so only groups get them.")
    } else {
        Text::default()
    };
    others.check(
        translated(locale, "Others see"),
        translated(locale, "Send read receipts"),
        receipts_note,
        Bind::Account(|settings| &mut settings.send_read_receipts),
    );
    others.check(
        Text::default(),
        translated(locale, "Show when you are typing"),
        Text::default(),
        Bind::Account(|settings| &mut settings.send_typing),
    );
    let mut keywords = vec![translated(locale, "Account privacy")];
    for kind in PrivacyKind::ALL {
        keywords.push(Text {
            shown: kind.label(locale),
            source: kind.label(Locale::English),
        });
    }
    others.keyed_field(
        translated(locale, "Account privacy"),
        translated(
            locale,
            "Who sees your last seen, profile photo and About, as your phone keeps it.",
        ),
        keywords,
        |ui, app| {
            if ui
                .button(crate::i18n::gettext(app.locale, "Edit…"))
                .clicked()
            {
                app.actions.push(Action::ShowDialog(Dialog::AccountPrivacy));
            }
        },
    );

    let mut incognito = Group::default();
    if beeper {
        incognito.check(
            translated(locale, "Incognito"),
            translated(locale, "Read without marking chats read"),
            translated(locale, "Mark read still works."),
            Bind::Setting(|settings| &mut settings.beeper.incognito),
        );
    }

    let mut links = Group::default();
    links.check(
        translated(locale, "Links"),
        translated(locale, "Fetch link previews"),
        Text::default(),
        Bind::Setting(|settings| &mut settings.auto_link_previews),
    );
    links.check(
        Text::default(),
        translated(locale, "Remove tracking from links"),
        translated(
            locale,
            "When you open, copy or preview a link. Messages stay as they are; a few links may need what is removed.",
        ),
        Bind::Setting(|settings| &mut settings.remove_link_tracking),
    );
    links.keyed_field(
        Text::default(),
        translated(locale, "Kept until Solmu closes."),
        vec![
            translated(locale, "Clear previews"),
            "Cached link previews".into(),
        ],
        move |ui, app| {
            if ui
                .button(crate::i18n::gettext(locale, "Clear previews"))
                .clicked()
            {
                app.actions.push(Action::ClearLinkPreviews);
            }
        },
    );

    let mut locks = Group::default();
    app_lock_rows(app, &mut locks);
    locks.field(
        translated(locale, "Locked chats"),
        translated(
            locale,
            "The code opens the Locked tab on this computer. It hides chats, it does not encrypt them.",
        ),
        move |ui, app| {
            // The buffer lives in egui memory: the hash is the only
            // stored form, so there is nothing to read it back from.
            let code_id = egui::Id::new("settings-chat-lock-code");
            let mut code: String = ui.data_mut(|data| data.get_temp(code_id).unwrap_or_default());
            let response = ui.add(
                egui::TextEdit::singleline(&mut code)
                    .font(theme::regular(13.0))
                    .text_color(palette.text)
                    .desired_width(grid::MENU_WIDTH.min(ui.available_width()))
                    .hint_text(crate::i18n::gettext(app.locale, "Secret code"))
                    .password(true),
            );
            if response.changed() {
                let trimmed = code.trim().to_owned();
                app.actions.push(Action::SetChatLockCode(Some(trimmed)));
            }
            if app.settings.chat_lock_code_hash.is_some()
                && ui
                    .button(crate::i18n::gettext(app.locale, "Clear"))
                    .clicked()
            {
                code.clear();
                app.actions.push(Action::SetChatLockCode(None));
            }
            ui.data_mut(|data| data.insert_temp(code_id, code));
        },
    );
    vec![others, incognito, links, locks]
}

/// Signed-in accounts and their own choices.
fn accounts(app: &App, beeper: bool) -> Vec<Group> {
    let locale = app.locale;
    let mut table = Group::default();
    if beeper {
        table.block(
            vec![
                translated(locale, "Accounts"),
                translated(locale, "Inbox"),
                translated(locale, "Notifications"),
                translated(locale, "Chat theme"),
                translated(locale, "Background"),
                translated(locale, "Chat background"),
            ],
            accounts_table,
        );
    }
    let mut card = Group::default();
    card.block(
        vec![
            translated(locale, "Your name"),
            Text {
                shown: crate::i18n::pgettext(locale, "profile", "About"),
                source: "About".into(),
            },
            translated(locale, "Change profile picture"),
            translated(locale, "Unlink this computer"),
            translated(locale, "Add account"),
            translated(locale, "Remove this account"),
        ],
        |ui, app| account(app, ui),
    );
    vec![table, card]
}

/// Optional tools and troubleshooting.
fn advanced(app: &App, beeper: bool) -> Vec<Group> {
    let locale = app.locale;
    let palette = app.palette;
    let mut tools = Group::default();
    if beeper {
        tools.keyed_field(
            translated(locale, "Translation"),
            translated(
                locale,
                "Translates text you select with a model you run. Only that text is sent.",
            ),
            vec![
                translated(locale, "Local AI translation"),
                "Local AI".into(),
                "Translate locally".into(),
                "llama.cpp".into(),
                translated(locale, "Model"),
                translated(locale, "Translate into"),
                translated(locale, "Allow private LAN address"),
                translated(locale, "Try it"),
            ],
            |ui, app| {
                if ui
                    .button(crate::i18n::gettext(app.locale, "Set up…"))
                    .clicked()
                {
                    app.actions.push(Action::ShowDialog(Dialog::Translation));
                }
            },
        );
    }
    tools.field(
        translated(locale, "GIPHY key"),
        if crate::settings::BUILT_IN_GIPHY_KEY.is_some() {
            translated(
                locale,
                "For GIF search. Replaces the key this build includes.",
            )
        } else {
            translated(
                locale,
                "For GIF search. Get a free key at developers.giphy.com.",
            )
        },
        move |ui, app| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.settings.giphy_key)
                    .font(theme::regular(13.0))
                    .text_color(palette.text)
                    .desired_width(grid::TEXT_WIDTH.min(ui.available_width())),
            );
            if response.changed() {
                app.actions.push(Action::SettingsChanged);
            }
        },
    );

    // Voice-note transcription is not Beeper-specific: every mode that can
    // play a voice note reaches these controls.
    let mut voice = Group::default();
    voice.block(
        vec![
            translated(locale, "Voice notes"),
            translated(locale, "Transcription"),
            "Wyoming".into(),
            "Whisper".into(),
            translated(locale, "Saved transcripts"),
        ],
        voice_settings,
    );

    let mut media = Group::default();
    media.block(
        vec![
            "ffmpeg".into(),
            "ffprobe".into(),
            translated(locale, "Media tools"),
        ],
        |ui, app| super::media_tools::show(app, ui),
    );

    let mut trouble = Group::default();
    let trouble_label = translated(locale, "Troubleshooting");
    if beeper {
        trouble.check(
            trouble_label.clone(),
            translated(locale, "Show action results above the chat list"),
            translated(locale, "Failures are always written to the log."),
            Bind::Setting(|settings| &mut settings.beeper.debug_mode),
        );
    }
    let log = app.dirs.log_file();
    trouble.path_field(
        translated(locale, "Log"),
        &log.clone(),
        vec![trouble_label, "Debug mode".into()],
        move |ui, app| {
            if theme::soft_button(
                ui,
                &palette,
                Some(Icon::FileText),
                &crate::i18n::gettext(app.locale, "Open"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::OpenLog(log));
            }
        },
    );
    vec![tools, voice, media, trouble]
}

/// The account list's width beside the chosen account's choices.
const ACCOUNT_LIST_WIDTH: f32 = 200.0;
/// The label column of the chosen account's choices.
const ACCOUNT_LABEL_WIDTH: f32 = 96.0;

/// Signed-in accounts as a list with the chosen account's own choices
/// beside it (under it in a narrow window), so every choice fits the
/// settings column whatever the account names are.
fn accounts_table(ui: &mut egui::Ui, app: &mut App) {
    use crate::i18n::gettext;
    let locale = app.locale;
    let palette = app.palette;
    let accounts = beeper_account_rows(app);
    if accounts.is_empty() {
        ui.label(gettext(locale, "Waiting for account inventory."));
        return;
    }
    let chosen_id = egui::Id::new("preferences-account-chosen");
    let mut chosen = ui
        .data(|data| data.get_temp::<String>(chosen_id))
        .filter(|id| accounts.contains_key(id))
        .unwrap_or_else(|| accounts.keys().next().cloned().unwrap_or_default());
    let width = ui.available_width();
    let narrow = width < grid::NARROW;
    let list_width = if narrow {
        width
    } else {
        ACCOUNT_LIST_WIDTH.min(width / 2.0)
    };
    let list = |ui: &mut egui::Ui, chosen: &mut String| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (id, (label, raw_id, origin, status)) in &accounts {
            let selected = *chosen == *id;
            let (network, name) = label.split_once(" · ").unwrap_or((label, ""));
            let frame = egui::Frame::new()
                .fill(if selected {
                    palette.surface_active
                } else {
                    egui::Color32::TRANSPARENT
                })
                .corner_radius(CornerRadius::same(theme::RADIUS))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(list_width - 20.0);
                    ui.set_min_height(grid::CONTROL_HEIGHT - 12.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(network)
                                .font(theme::medium(14.0))
                                .color(palette.text),
                        )
                        .wrap()
                        .selectable(false),
                    );
                    if !name.is_empty() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(name)
                                    .font(theme::regular(12.5))
                                    .color(palette.secondary),
                            )
                            .wrap()
                            .selectable(false),
                        );
                    }
                });
            let response = frame
                .response
                .interact(Sense::click())
                .on_hover_text(format!("{raw_id}\n{origin}\n{status}"));
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    selected,
                    label.as_str(),
                )
            });
            if response.clicked() {
                *chosen = id.clone();
            }
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    beeper_account_widget_id(id, "Account identity"),
                    response.rect,
                )
            });
        }
    };
    if narrow {
        list(ui, &mut chosen);
        ui.add_space(grid::GROUP_GAP);
        account_choices(ui, app, &chosen);
    } else {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list_width);
                list(ui, &mut chosen);
            });
            ui.add_space(grid::GROUP_GAP);
            ui.vertical(|ui| account_choices(ui, app, &chosen));
        });
    }
    ui.data_mut(|data| data.insert_temp(chosen_id, chosen));
}

/// A right-aligned label in the chosen account's label column.
fn detail_label(ui: &mut egui::Ui, palette: &Palette, label: &str) {
    ui.allocate_ui_with_layout(
        vec2(ACCOUNT_LABEL_WIDTH, grid::CONTROL_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.set_min_size(vec2(ACCOUNT_LABEL_WIDTH, grid::CONTROL_HEIGHT));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(label)
                        .font(theme::regular(14.0))
                        .color(palette.text),
                )
                .selectable(false),
            );
        },
    );
}

/// The chosen account's own choices, on a small Forms grid.
fn account_choices(ui: &mut egui::Ui, app: &mut App, id: &str) {
    use crate::i18n::gettext;
    let locale = app.locale;
    let palette = app.palette;
    let id = id.to_owned();
    let settings = app.settings.beeper.accounts.entry(id.clone()).or_default();
    let before = settings.clone();
    egui::Grid::new(("preferences-account-choices", &id))
        .num_columns(2)
        .spacing(vec2(grid::COLUMN_GAP, 6.0))
        .min_row_height(grid::CONTROL_HEIGHT)
        .show(ui, |ui| {
            detail_label(ui, &palette, &gettext(locale, "Notify"));
            ui.push_id(("notifications", &id), |ui| {
                ui.checkbox(&mut settings.notifications, "")
                    .on_hover_text(gettext(locale, "Notify"))
            });
            ui.end_row();
            detail_label(ui, &palette, &gettext(locale, "Previews"));
            ui.push_id(("previews", &id), |ui| {
                ui.checkbox(&mut settings.previews, "")
                    .on_hover_text(gettext(locale, "Previews"))
            });
            ui.end_row();
            detail_label(ui, &palette, &gettext(locale, "Inbox"));
            egui::ComboBox::from_id_salt(("inbox", &id))
                .width(grid::MENU_WIDTH.min(ui.available_width()))
                .selected_text(match settings.inbox {
                    crate::settings::BeeperInbox::All => gettext(locale, "All messages"),
                    crate::settings::BeeperInbox::Unread => gettext(locale, "Unread messages"),
                    crate::settings::BeeperInbox::None => {
                        gettext(locale, "Hidden from Inbox (search still finds chats)")
                    }
                })
                .show_ui(ui, |ui| {
                    for (value, text) in [
                        (
                            crate::settings::BeeperInbox::All,
                            gettext(locale, "All messages"),
                        ),
                        (
                            crate::settings::BeeperInbox::Unread,
                            gettext(locale, "Unread messages"),
                        ),
                        (
                            crate::settings::BeeperInbox::None,
                            gettext(locale, "Hidden from Inbox (search still finds chats)"),
                        ),
                    ] {
                        ui.selectable_value(&mut settings.inbox, value, text);
                    }
                });
            ui.end_row();
            detail_label(ui, &palette, &gettext(locale, "Sound"));
            egui::ComboBox::from_id_salt(("sound", &id))
                .width(grid::MENU_WIDTH.min(ui.available_width()))
                .selected_text(match &settings.sound {
                    None => gettext(locale, "Global"),
                    Some(crate::settings::NotificationSound::None) => gettext(locale, "Silent"),
                    Some(crate::settings::NotificationSound::Receive) => gettext(locale, "Pidgin"),
                    Some(crate::settings::NotificationSound::Alert) => {
                        gettext(locale, "Pidgin alert")
                    }
                    Some(crate::settings::NotificationSound::System) => {
                        gettext(locale, "System default")
                    }
                    _ => gettext(locale, "Custom sound"),
                })
                .show_ui(ui, |ui| {
                    for (value, text) in [
                        (None, gettext(locale, "Follow global setting")),
                        (
                            Some(crate::settings::NotificationSound::None),
                            gettext(locale, "Silent"),
                        ),
                        (
                            Some(crate::settings::NotificationSound::Receive),
                            gettext(locale, "Pidgin"),
                        ),
                        (
                            Some(crate::settings::NotificationSound::Alert),
                            gettext(locale, "Pidgin alert"),
                        ),
                        (
                            Some(crate::settings::NotificationSound::System),
                            gettext(locale, "System default"),
                        ),
                    ] {
                        ui.selectable_value(&mut settings.sound, value, text);
                    }
                });
            ui.end_row();
            detail_label(ui, &palette, &gettext(locale, "Chat theme"));
            let combo = egui::ComboBox::from_id_salt(("theme", &id))
                .width(grid::MENU_WIDTH.min(ui.available_width()))
                .selected_text(
                    settings
                        .theme
                        .map(|choice| choice.label().to_owned())
                        .unwrap_or_else(|| gettext(locale, "Global").into_owned()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.theme,
                        None,
                        gettext(locale, "Follow global theme"),
                    );
                    for choice in crate::settings::ThemeChoice::ALL.iter().copied() {
                        if choice == crate::settings::ThemeChoice::System {
                            continue;
                        }
                        let item =
                            ui.selectable_value(&mut settings.theme, Some(choice), choice.label());
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                beeper_account_widget_id(&id, choice.label()),
                                item.rect,
                            )
                        });
                    }
                });
            ui.ctx().data_mut(|data| {
                data.insert_temp(
                    beeper_account_widget_id(&id, "Conversation theme"),
                    combo.response.rect,
                )
            });
            ui.end_row();
            detail_label(ui, &palette, &gettext(locale, "Background"));
            let pick = if palette.dark {
                &mut settings.dark_background
            } else {
                &mut settings.background
            };
            egui::ComboBox::from_id_salt(("account-background", &id))
                .width(grid::MENU_WIDTH.min(ui.available_width()))
                .selected_text(
                    (*pick)
                        .map(|color| wallpaper_label(locale, color))
                        .unwrap_or_else(|| gettext(locale, "Global").into_owned()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(pick, None, gettext(locale, "Follow global setting"));
                    for color in WallpaperColor::choices(palette.dark).iter().copied() {
                        ui.selectable_value(pick, Some(color), wallpaper_label(locale, color));
                    }
                });
            ui.end_row();
        });
    if before != *settings {
        app.actions.push(Action::SettingsChanged);
    }
}

fn local_ai_settings(ui: &mut egui::Ui, app: &mut App) {
    use crate::i18n::gettext;
    let locale = app.locale;
    let palette = app.palette;
    app.local_ai.poll();
    let before = app.settings.beeper.clone();
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Server"),
        &gettext(locale, "Root or /v1 URL, no credentials."),
        |ui| {
            grid::text(
                ui,
                &mut app.settings.beeper.local_ai_endpoint,
                grid::TEXT_WIDTH,
            );
        },
    );
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Model"),
        &gettext(locale, "Already loaded, no download."),
        |ui| {
            grid::text(
                ui,
                &mut app.settings.beeper.local_ai_model,
                grid::TEXT_WIDTH,
            );
        },
    );
    widgets::setting_row(ui, &palette, &gettext(locale, "Translate into"), "", |ui| {
        grid::text(
            ui,
            &mut app.settings.beeper.local_ai_language,
            grid::TEXT_WIDTH,
        );
    });
    grid::check(
        ui,
        &palette,
        "",
        &mut app.settings.beeper.local_ai_allow_lan,
        &gettext(locale, "Allow private LAN address"),
        &gettext(locale, "Selected text leaves this computer."),
    );
    if before != app.settings.beeper {
        app.actions.push(Action::SettingsChanged);
    }
}

fn local_ai_try(ui: &mut egui::Ui, app: &mut App) {
    use crate::i18n::gettext;
    let locale = app.locale;
    let palette = app.palette;
    ui.add_sized(
        vec2(ui.available_width(), 96.0),
        egui::TextEdit::multiline(&mut app.local_ai.input),
    );
    let ready = !app.local_ai.input.trim().is_empty() && !app.local_ai.busy();
    let status = if app.local_ai.status.is_empty() {
        gettext(locale, "Only this test text is sent.").into_owned()
    } else {
        app.local_ai.status.clone()
    };
    widgets::setting_row(ui, &palette, &status, "", |ui| {
        if ui
            .add_enabled(ready, egui::Button::new(gettext(locale, "Translate")))
            .clicked()
        {
            app.local_ai.start(
                app.settings.beeper.local_ai_endpoint.clone(),
                app.settings.beeper.local_ai_model.clone(),
                app.settings.beeper.local_ai_language.clone(),
                app.settings.beeper.local_ai_allow_lan,
            );
        }
        if app.local_ai.busy() {
            theme::spinner(ui, 14.0, palette.accent);
        }
    });
    if !app.local_ai.output.is_empty() {
        let mut output = app.local_ai.output.as_str();
        ui.add_sized(
            vec2(ui.available_width(), 96.0),
            egui::TextEdit::multiline(&mut output),
        );
        widgets::setting_row(ui, &palette, "", "", |ui| {
            if ui.button(gettext(locale, "Copy translation")).clicked() {
                crate::transcript::copy_literal(ui.ctx(), app.local_ai.output.clone());
            }
        });
    }
}

fn voice_settings(ui: &mut egui::Ui, app: &mut App) {
    use crate::i18n::gettext;
    use crate::settings::TranscriptionEngine;
    let locale = app.locale;
    let palette = app.palette;
    let before = (
        app.settings.transcription_engine(),
        app.settings.transcription_wyoming.clone(),
        app.settings.transcription_language.clone(),
    );
    let mut choice = before.0;
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Voice notes"),
        &gettext(locale, "Turn voice notes into text."),
        |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().button_padding = vec2(4.0, 6.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    for (engine, label) in [
                        (TranscriptionEngine::Off, gettext(locale, "Off")),
                        (
                            TranscriptionEngine::Local,
                            gettext(locale, "On this computer"),
                        ),
                        (TranscriptionEngine::Wyoming, gettext(locale, "My server")),
                    ] {
                        let enabled = engine != TranscriptionEngine::Local
                            || crate::whisper_runtime::artifact().is_some();
                        let response = ui.add_enabled(
                            enabled,
                            egui::Button::new(
                                egui::RichText::new(label).font(theme::regular(12.0)),
                            )
                            .selected(choice == engine)
                            .min_size(vec2(0.0, grid::CONTROL_HEIGHT)),
                        );
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                egui::Id::new(("transcription-choice", engine as u8)),
                                response.rect,
                            )
                        });
                        if response.clicked() {
                            choice = engine;
                        }
                    }
                });
            });
        },
    );
    if choice != before.0 {
        app.settings.transcription_engine = Some(choice);
    }
    if choice == TranscriptionEngine::Local {
        widgets::setting_row(
            ui,
            &palette,
            &gettext(locale, "Engine and model"),
            &gettext(
                locale,
                "151 MB download; 260 MB free space. Audio stays here.",
            ),
            |ui| {
                let runtime = crate::whisper_runtime::artifact().is_some();
                let installed = app.local_whisper_presence.get() == Some(true);
                if let Some(download) = &app.local_whisper_download {
                    if ui
                        .add_enabled(
                            !download.cancellation_requested(),
                            egui::Button::new(gettext(locale, "Cancel download")),
                        )
                        .clicked()
                    {
                        app.actions.push(Action::CancelLocalWhisperDownload);
                    }
                    if let crate::local_whisper::DownloadState::Downloading { received, total } =
                        download.state()
                    {
                        ui.add(
                            egui::ProgressBar::new(if total == 0 {
                                0.0
                            } else {
                                received as f32 / total as f32
                            })
                            .desired_width(ui.available_width())
                            .show_percentage(),
                        );
                    }
                } else if app.local_whisper_removal.is_some() {
                    theme::spinner(ui, 14.0, palette.accent);
                } else if installed {
                    if ui.button(gettext(locale, "Remove")).clicked() {
                        app.actions.push(Action::RemoveLocalWhisperModel);
                    }
                    if ui
                        .add_enabled(runtime, egui::Button::new(gettext(locale, "Verify")))
                        .clicked()
                    {
                        app.actions.push(Action::DownloadLocalWhisper);
                    }
                } else if ui
                    .add_enabled(runtime, egui::Button::new(gettext(locale, "Download")))
                    .clicked()
                {
                    app.actions.push(Action::DownloadLocalWhisper);
                }
            },
        );
        if app.local_whisper_presence.get() == Some(true) {
            ui.label(gettext(locale, "Model installed."));
        }
        if app.local_whisper_presence.get().is_none() {
            ui.label(gettext(locale, "Checking downloaded model…"));
        }
        if crate::whisper_runtime::artifact().is_none() {
            ui.label(gettext(locale, "A verified runtime download is not available in this draft yet. No engine is bundled with Solmu."));
        }
        if let Some(download) = &app.local_whisper_download
            && download.cancellation_requested()
        {
            ui.label(gettext(locale, "Cancelling download..."));
        }
        match &app.local_whisper_status {
            Some(crate::local_whisper::DownloadState::Failed(error)) => {
                theme::text(ui, error, theme::regular(13.0), palette.danger);
            }
            Some(crate::local_whisper::DownloadState::Cancelled) => {
                ui.label(gettext(
                    locale,
                    "Download cancelled. No partial model was kept.",
                ));
            }
            _ => {}
        }
    }
    if choice == TranscriptionEngine::Wyoming {
        widgets::setting_row(
            ui,
            &palette,
            &gettext(locale, "Service address"),
            "",
            |ui| {
                grid::text(
                    ui,
                    &mut app.settings.transcription_wyoming,
                    grid::TEXT_WIDTH,
                );
            },
        );
    }
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Spoken language"),
        &gettext(locale, "Empty detects automatically."),
        |ui| {
            grid::text(
                ui,
                &mut app.settings.transcription_language,
                grid::SHORT_WIDTH,
            );
        },
    );
    if before
        != (
            choice,
            app.settings.transcription_wyoming.clone(),
            app.settings.transcription_language.clone(),
        )
    {
        app.actions.push(Action::SettingsChanged);
    }
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Saved transcripts"),
        "",
        |ui| {
            if ui
                .add_enabled(
                    app.transcript_reader().is_some(),
                    egui::Button::new(gettext(locale, "Delete all")),
                )
                .clicked()
                && let Some(worker) = app.transcript_reader()
            {
                if worker.clear().is_err() {
                    app.toast_error(gettext(locale, "Could not delete every saved transcript. Some encrypted archives may still contain them.").into_owned());
                }
                app.settings.transcription_language_overrides.clear();
                app.actions.push(Action::SettingsChanged);
            }
        },
    );
}

/// The app lock: a password, how long Solmu may go unused, and the form
/// that sets, changes, or removes the password.
fn app_lock_rows(app: &App, locks: &mut Group) {
    use crate::app_lock::FormMode;
    let locale = app.locale;
    let palette = app.palette;
    let enabled = app.settings.app_lock_hash.is_some();
    locks.field(
        translated(locale, "App lock"),
        // Once set, the rows under it say when it asks; the warnings stay.
        if enabled {
            translated(
                locale,
                "It does not encrypt your chats. A forgotten password means unlinking.",
            )
        } else {
            translated(
                locale,
                "Asks for a password at start and after a while unused. It keeps people using this computer out of your chats and encrypts nothing more. A forgotten password means unlinking.",
            )
        },
        move |ui, app| {
            use crate::i18n::gettext;
            let modes = if enabled {
                vec![
                    (FormMode::Change, gettext(app.locale, "Change password…")),
                    (FormMode::TurnOff, gettext(app.locale, "Turn off…")),
                ]
            } else {
                vec![(FormMode::Set, gettext(app.locale, "Set password…"))]
            };
            for (mode, label) in modes {
                if theme::soft_button(ui, &palette, None, &label, false).clicked() {
                    app.actions.push(Action::AppLockForm(Some(mode)));
                }
            }
        },
    );
    if app.app_lock.form.is_some() {
        // Found by the same words as its row, so a search keeps them together.
        locks.block(
            vec![
                translated(locale, "App lock"),
                translated(locale, "Lock after"),
            ],
            |ui, app| {
                let offset = grid::field_offset(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_space(offset);
                    ui.vertical(|ui| app_lock_form(ui, app));
                });
                ui.add_space(grid::ROW_GAP);
            },
        );
    }
    if enabled {
        locks.field(
            translated(locale, "Lock after"),
            keyed(translated(
                locale,
                "Time without using Solmu, also in the tray. Ctrl+Alt+Shift+L locks at once.",
            )),
            move |ui, app| {
                let selected = app.settings.app_lock_after;
                let response = egui::ComboBox::from_id_salt("app_lock_after")
                    .selected_text(selected.label(app.locale))
                    .width(grid::MENU_WIDTH.min(ui.available_width()))
                    .show_ui(ui, |ui| {
                        for after in crate::settings::AutoLock::ALL {
                            if theme_option(
                                ui,
                                &palette,
                                after.label(app.locale).as_ref(),
                                after == selected,
                            ) {
                                app.actions.push(Action::SetAutoLock(after));
                            }
                        }
                    });
                theme::reveal_focus(&response.response);
            },
        );
        if crate::biometrics::supported() {
            locks.check(
                Text::default(),
                translated(locale, "Unlock with Touch ID"),
                translated(locale, "Starts after your next password unlock."),
                Bind::Action(app.settings.app_lock_touch_id, Action::SetAppLockTouchId),
            );
        }
    }
}

/// The password form under the app lock row. Its fields belong to the view;
/// the passwords leave them only for the checking thread.
fn app_lock_form(ui: &mut egui::Ui, app: &mut App) {
    use crate::app_lock::{FormError, FormMode, MIN_PASSWORD_CHARS};
    use crate::i18n::gettext;
    let palette = app.palette;
    let locale = app.locale;
    let Some(form) = app.app_lock.form.as_mut() else {
        return;
    };
    let mode = form.mode;
    let busy = form.busy;
    let mut submit = false;
    ui.add_space(4.0);
    theme::text(
        ui,
        match mode {
            FormMode::Set => gettext(locale, "Set an app lock password"),
            FormMode::Change => gettext(locale, "Change the app lock password"),
            FormMode::TurnOff => gettext(locale, "Turn off the app lock"),
        },
        theme::semibold(14.0),
        palette.text,
    );
    let count = MIN_PASSWORD_CHARS.to_string();
    let mut fields: Vec<(&mut String, String, &'static str)> = Vec::new();
    if mode != FormMode::Set {
        fields.push((
            &mut form.current,
            gettext(locale, "Current password").into_owned(),
            "app-lock-current",
        ));
    }
    if mode != FormMode::TurnOff {
        fields.push((
            &mut form.new,
            gettext(locale, "New password, at least {count} characters").replace("{count}", &count),
            "app-lock-new",
        ));
        fields.push((
            &mut form.confirm,
            gettext(locale, "Type the new password again").into_owned(),
            "app-lock-confirm",
        ));
    }
    let focus_first = ui.memory(|memory| memory.focused().is_none());
    for (index, (text, hint, id)) in fields.into_iter().enumerate() {
        let id = egui::Id::new(id);
        // TextEdit surrenders focus on Enter; take the key before drawing it.
        submit |= ui.memory(|memory| memory.has_focus(id))
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let response = ui.add_enabled(
            !busy,
            egui::TextEdit::singleline(text)
                .id(id)
                .password(true)
                .hint_text(hint)
                .font(theme::regular(13.0))
                .desired_width(320.0_f32.min(ui.available_width())),
        );
        if index == 0 && focus_first && !busy {
            response.request_focus();
        }
    }
    let error = form.error.map(|error| match error {
        FormError::TooShort => gettext(locale, "The password needs at least {count} characters.")
            .replace("{count}", &count),
        FormError::Mismatch => gettext(locale, "The two new passwords are different.").into_owned(),
        FormError::WrongCurrent => gettext(locale, "Wrong password. Try again.").into_owned(),
    });
    if let Some(error) = error {
        widgets::rich_text(ui, &error, theme::regular(13.0), palette.danger);
    }
    ui.horizontal(|ui| {
        let confirm = match mode {
            FormMode::Set => gettext(locale, "Turn on"),
            FormMode::Change => gettext(locale, "Change password"),
            FormMode::TurnOff => gettext(locale, "Turn off"),
        };
        submit |= ui
            .add_enabled_ui(!busy, |ui| theme::pill_button(ui, &palette, &confirm, true))
            .inner
            .clicked();
        if busy {
            theme::spinner(ui, 16.0, palette.accent);
        } else if theme::pill_button(ui, &palette, &gettext(locale, "Cancel"), false).clicked() {
            app.actions.push(Action::AppLockForm(None));
        }
    });
    ui.add_space(8.0);
    if submit && !busy {
        app.actions.push(Action::SubmitAppLockForm);
    }
}

/// What the proofreading switch does, and whether Punakynä is missing.
fn proofreading_description(locale: Locale, installed: Option<bool>) -> Text {
    let does = translated(locale, "Check Finnish spelling and grammar with Punakynä.");
    if installed != Some(false) {
        return does;
    }
    let missing = translated(locale, "Punakynä is not installed.");
    Text {
        shown: format!("{} {}", does.shown, missing.shown).into(),
        source: format!("{} {}", does.source, missing.source).into(),
    }
}

/// A translated description that names keys, with Cmd and Option on macOS.
/// The search still finds it by its English source.
fn keyed(text: Text) -> Text {
    Text {
        shown: super::keys::label(&text.shown).into(),
        source: text.source,
    }
}

/// The theme menu and the button that opens the themes folder.
fn theme_picker(ui: &mut egui::Ui, app: &mut App) {
    let palette = app.palette;
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        let selected = app
            .settings
            .custom_theme
            .as_deref()
            .map(fastframe_theme::display_name)
            .unwrap_or_else(|| app.settings.theme.label());
        let response = egui::ComboBox::from_id_salt("appearance_theme")
            .selected_text(" ")
            .width(200.0_f32.min(ui.available_width()))
            .height(320.0)
            .show_ui(ui, |ui| {
                for &choice in ThemeChoice::ALL {
                    if theme_option(
                        ui,
                        &palette,
                        choice.label(),
                        app.settings.custom_theme.is_none() && app.settings.theme == choice,
                    ) {
                        app.actions.push(Action::SetTheme(choice));
                    }
                }
                if app.custom_themes.picker_themes().next().is_some() {
                    ui.separator();
                }
                for custom in app.custom_themes.picker_themes() {
                    if theme_option(
                        ui,
                        &palette,
                        fastframe_theme::display_name(&custom.filename),
                        app.settings.custom_theme.as_deref() == Some(custom.filename.as_str()),
                    ) {
                        app.actions
                            .push(Action::SetCustomTheme(custom.filename.clone()));
                    }
                }
            });
        theme::reveal_focus(&response.response);
        let rect = response.response.rect;
        let text = widgets::line(
            ui,
            selected,
            theme::regular(14.0),
            palette.text,
            rect.width() - 36.0,
            1,
        );
        text.paint(
            ui,
            egui::pos2(rect.left() + 8.0, rect.center().y - text.size().y / 2.0),
            palette.text,
        );
        response.response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(
                egui::WidgetType::ComboBox,
                ui.is_enabled(),
                crate::i18n::gettext(app.locale, "Theme"),
            );
            info.current_text_value = Some(selected.to_owned());
            info
        });
    });
}

/// The website's page on writing a theme.
const THEMES_GUIDE: &str = "https://zapfast.rocks/themes/";

/// The interface language menu.
fn font_picker(ui: &mut egui::Ui, app: &mut App) {
    use crate::settings::FontChoice;
    let palette = app.palette;
    let selected = app.settings.font;
    // "Inter" is a name; "System" is a word.
    let label = |choice: FontChoice| match choice {
        FontChoice::System => crate::i18n::gettext(app.locale, choice.label()).into_owned(),
        FontChoice::Inter => choice.label().to_owned(),
    };
    let response = egui::ComboBox::from_id_salt("interface_font")
        .selected_text(label(selected))
        .width(200.0_f32.min(ui.available_width()))
        .show_ui(ui, |ui| {
            for choice in FontChoice::ALL {
                if theme_option(ui, &palette, &label(choice), selected == choice) {
                    app.actions.push(Action::SetFont(choice));
                }
            }
        });
    theme::reveal_focus(&response.response);
}

/// One quick-reaction slot as a button showing its pinned emoji (or "Auto"
/// when the slot fills itself); its menu frees or moves it and picks an
/// emoji.
fn quick_reaction_slot(ui: &mut egui::Ui, app: &mut App, slot: usize) {
    let palette = app.palette;
    let locale = app.locale;
    let pinned = app
        .settings
        .pinned_reactions
        .get(slot)
        .filter(|emoji| emojis::get(emoji).is_some())
        .cloned();
    let choose_label = crate::i18n::gettext(locale, "Choose emoji").into_owned();
    let auto = crate::i18n::gettext(locale, "Auto");
    let response = ui.add(egui::Button::new(" ").min_size(vec2(48.0, grid::CONTROL_HEIGHT)));
    let (text, font) = match &pinned {
        Some(emoji) => (emoji.as_str(), theme::regular(20.0)),
        None => (auto.as_ref(), theme::regular(12.0)),
    };
    let line = widgets::line(ui, text, font, palette.secondary, 44.0, 1);
    if ui.is_rect_visible(response.rect) {
        line.paint(
            ui,
            pos2(
                response.rect.center().x - line.size().x / 2.0,
                response.rect.center().y - line.size().y / 2.0,
            ),
            if pinned.is_some() {
                palette.text
            } else {
                palette.secondary
            },
        );
    }
    let name = crate::i18n::gettext(locale, "Quick reaction {slot}")
        .replace("{slot}", &(slot + 1).to_string());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.as_str()));
    theme::reveal_focus(&response);
    let response = response.on_hover_text(match &pinned {
        Some(_) => crate::i18n::gettext(locale, "Pinned"),
        None => crate::i18n::gettext(locale, "Automatic, from your most-used reactions"),
    });
    egui::Popup::menu(&response)
        .width(320.0)
        .frame(widgets::menu_frame(&palette))
        .show(|ui| {
            ui.horizontal(|ui| {
                theme::text(ui, &choose_label, theme::medium(13.0), palette.secondary);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (down, arrow, label) in [
                        (true, "\u{2192}", "Move right"),
                        (false, "\u{2190}", "Move left"),
                    ] {
                        let enabled = if down {
                            slot + 1 < Settings::QUICK_REACTION_SLOTS
                        } else {
                            slot > 0
                        };
                        let response = ui.add_enabled(enabled, egui::Button::new(arrow));
                        let label = crate::i18n::gettext(locale, label);
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                enabled,
                                label.as_ref(),
                            )
                        });
                        if response.clicked() {
                            app.actions.push(Action::MoveQuickReaction { slot, down });
                        }
                    }
                    if pinned.is_some()
                        && ui.button(crate::i18n::gettext(locale, "Unpin")).clicked()
                    {
                        app.actions.push(Action::SetQuickReaction {
                            slot,
                            emoji: String::new(),
                        });
                    }
                });
            });
            quick_reaction_choices(ui, app, &palette, slot);
        });
}

/// The emoji a slot can be pinned to, as a scrolling grid.
fn quick_reaction_choices(ui: &mut egui::Ui, app: &mut App, palette: &Palette, slot: usize) {
    const COLUMNS: usize = 8;
    const CELL: f32 = 36.0;
    let all: Vec<&'static str> = emojis::iter()
        .filter(|emoji| matches!(emoji.skin_tone(), None | Some(emojis::SkinTone::Default)))
        .map(|emoji| emoji.as_str())
        .collect();
    let rows = all.len().div_ceil(COLUMNS);
    egui::ScrollArea::vertical()
        .max_height(CELL * 7.0)
        .show_rows(ui, CELL, rows, |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for row in range {
                ui.horizontal(|ui| {
                    let start = row * COLUMNS;
                    for emoji in &all[start..(start + COLUMNS).min(all.len())] {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                        if response.hovered() {
                            ui.painter().rect_filled(
                                rect.shrink(1.0),
                                CornerRadius::same(6),
                                ui.visuals().widgets.hovered.bg_fill,
                            );
                        }
                        let line =
                            widgets::line(ui, emoji, theme::regular(20.0), palette.text, 40.0, 1);
                        line.paint(
                            ui,
                            pos2(
                                rect.center().x - line.size().x / 2.0,
                                rect.center().y - line.size().y / 2.0,
                            ),
                            palette.text,
                        );
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, *emoji)
                        });
                        if response.clicked() {
                            app.actions.push(Action::SetQuickReaction {
                                slot,
                                emoji: (*emoji).to_owned(),
                            });
                        }
                    }
                });
            }
        });
}

fn language_picker(ui: &mut egui::Ui, app: &mut App) {
    let palette = app.palette;
    let selected = app.settings.interface_language;
    let label = match selected {
        Some(locale) => locale.label().to_owned(),
        None => crate::i18n::gettext(app.locale, "Auto").into_owned(),
    };
    let response = egui::ComboBox::from_id_salt("interface_language")
        .selected_text(label)
        .width(200.0_f32.min(ui.available_width()))
        .show_ui(ui, |ui| {
            if theme_option(
                ui,
                &palette,
                crate::i18n::gettext(app.locale, "Auto").as_ref(),
                selected.is_none(),
            ) {
                app.actions.push(Action::SetInterfaceLanguage(None));
            }
            for locale in Locale::ALL {
                if theme_option(ui, &palette, locale.label(), selected == Some(locale)) {
                    app.actions.push(Action::SetInterfaceLanguage(Some(locale)));
                }
            }
        });
    theme::reveal_focus(&response.response);
}

/// Wallpaper colour picker and live preview.
pub fn wallpaper_show(app: &mut App, ui: &mut egui::Ui) {
    if theme::chrome_in_headers(ui.ctx()) {
        super::banner(app, ui);
    }
    let palette = app.palette;
    let body_height = ui.available_height().max(0.0);
    ui.with_layout(
        Layout::left_to_right(Align::Min).with_main_align(Align::Min),
        |ui| {
            const HEADER_HEIGHT: f32 = 52.0;
            const MIN_PREVIEW_WIDTH: f32 = 180.0;
            let total_width = ui.available_width();
            let left_width = (total_width * 0.42)
                .clamp(220.0, 520.0)
                .min((total_width - MIN_PREVIEW_WIDTH).max(0.0));
            let palette_width = (left_width - 40.0).max(0.0);
            let preview_width = (total_width - left_width).max(0.0);
            ui.allocate_ui_with_layout(
                vec2(left_width, body_height),
                Layout::top_down(Align::Min).with_main_align(Align::Min),
                |ui| {
                    let section = ui.max_rect();
                    let header = Rect::from_min_size(
                        section.left_top(),
                        vec2(left_width, HEADER_HEIGHT),
                    );
                    ui.painter().rect_filled(header, 0.0, palette.panel);
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(header)
                            .layout(
                                Layout::left_to_right(Align::Center)
                                    .with_main_align(Align::Min),
                            ),
                        |ui| {
                            ui.add_space(24.0);
                            if theme::icon_button(
                                ui,
                                Icon::ArrowLeft,
                                20.0,
                                palette.secondary,
                                palette.text,
                                "Back to settings",
                            )
                            .clicked()
                            {
                                app.actions.push(Action::Open(Page::Settings));
                            }
                            theme::text(ui, "Set chat wallpaper", theme::bold(18.0), palette.text);
                        },
                    );

                    let palette_rect = Rect::from_min_size(
                        pos2(section.left() + 20.0, header.bottom() + 20.0),
                        vec2(palette_width, (body_height - HEADER_HEIGHT - 20.0).max(0.0)),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(palette_rect)
                            .layout(Layout::top_down(Align::Min).with_main_align(Align::Min)),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("wallpaper-palette")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.allocate_ui_with_layout(
                                        vec2(palette_width, 28.0),
                                        Layout::top_down(Align::Center),
                                        |ui| {
                                            let mut doodles = app.settings.show_wallpaper;
                                            let checkbox = ui.checkbox(
                                                &mut doodles,
                                                crate::i18n::gettext(app.locale, "Add doodles"),
                                            );
                                            checkbox.on_hover_text(crate::i18n::gettext(
                                                app.locale,
                                                "Show the default doodles over the selected colour.",
                                            ));
                                            if doodles != app.settings.show_wallpaper {
                                                app.actions.push(Action::SetWallpaperDoodles(doodles));
                                            }
                                        },
                                    );
                                    ui.add_space(12.0);
                                    image_buttons(app, ui, palette_width);
                                    ui.add_space(18.0);
                                    let button_width = 80.0;
                                    let item_spacing = ui.spacing().item_spacing.x;
                                    let columns = ((palette_width + item_spacing)
                                        / (button_width + item_spacing))
                                        .floor()
                                        .max(1.0)
                                        as usize;
                                    let grid_width = button_width * columns as f32
                                        + item_spacing * columns.saturating_sub(1) as f32;
                                    ui.horizontal(|ui| {
                                        ui.add_space((palette_width - grid_width).max(0.0) / 2.0);
                                        ui.horizontal_wrapped(|ui| {
                                            let selected =
                                                app.settings.wallpaper_color_for(palette.dark);
                                            for color in WallpaperColor::choices(palette.dark) {
                                                if wallpaper_color_button(
                                                    ui,
                                                    &palette,
                                                    app.locale,
                                                    *color,
                                                    selected,
                                                ) {
                                                    app.actions.push(Action::SetWallpaperColor(*color));
                                                }
                                            }
                                        });
                                    });
                                });
                        },
                    );
                },
            );
            let divider_x = ui.cursor().left();
            let divider_top = ui.cursor().top();
            ui.allocate_ui_with_layout(
                vec2(preview_width, body_height),
                Layout::top_down(Align::Min).with_main_align(Align::Min),
                |ui| {
                    let section = ui.max_rect();
                    let header = Rect::from_min_size(
                        section.left_top(),
                        vec2(preview_width, HEADER_HEIGHT),
                    );
                    ui.painter().rect_filled(header, 0.0, palette.panel);
                    ui.painter().text(
                        header.center(),
                        egui::Align2::CENTER_CENTER,
                        "Wallpaper preview",
                        theme::bold(18.0),
                        palette.text,
                    );
                    let preview = Rect::from_min_size(
                        header.left_bottom(),
                        vec2(preview_width, (body_height - HEADER_HEIGHT).max(0.0)),
                    );
                    // The same look the chat draws, image and theme colour included.
                    wallpaper::paint_rect(ui, preview, &app.wallpaper());
                },
            );
            ui.painter().line_segment(
                [
                    pos2(divider_x, divider_top),
                    pos2(divider_x, divider_top + body_height),
                ],
                Stroke::new(1.0, palette.outline),
            );
        },
    );
}

/// "Choose image…", and "Remove image" while one is set, centred over the
/// colours. An image replaces the colour and doodles in the chat.
fn image_buttons(app: &mut App, ui: &mut egui::Ui, width: f32) {
    let palette = app.palette;
    let choose = crate::i18n::gettext(app.locale, "Choose image…");
    let remove = crate::i18n::gettext(app.locale, "Remove image");
    let has_image = app.account().settings.wallpaper_image.is_some();
    let spacing = ui.spacing().item_spacing.x;
    let mut row_width = theme::soft_button_width(ui, &choose, true);
    if has_image {
        row_width += spacing + theme::soft_button_width(ui, &remove, true);
    }
    ui.allocate_ui_with_layout(
        vec2(width, 32.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(((width - row_width) / 2.0).max(0.0));
            if theme::soft_button(ui, &palette, Some(Icon::Image), &choose, false).clicked() {
                app.actions.push(Action::PickWallpaperImage);
            }
            if has_image
                && theme::soft_button(ui, &palette, Some(Icon::Trash), &remove, false).clicked()
            {
                app.actions.push(Action::RemoveWallpaperImage);
            }
        },
    );
}

/// A wallpaper colour's name in the interface language.
fn wallpaper_label(locale: Locale, color: WallpaperColor) -> String {
    match color {
        WallpaperColor::Theme => {
            crate::i18n::pgettext(locale, "wallpaper colour", "Theme").into_owned()
        }
        color => color.label().to_owned(),
    }
}

fn wallpaper_color_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: Locale,
    color: WallpaperColor,
    selected: WallpaperColor,
) -> bool {
    let fill = color.color32(palette);
    let label = wallpaper_label(locale, color);
    // Theme follows the palette, so its swatch names itself.
    let text = if color == WallpaperColor::Theme {
        egui::RichText::new(label.as_str())
            .font(theme::medium(13.0))
            .color(palette.text)
    } else {
        egui::RichText::new(" ")
    };
    let button = egui::Button::new(text)
        .min_size(Vec2::splat(80.0))
        .fill(fill)
        .stroke(if color == selected {
            Stroke::new(4.0, fill.gamma_multiply(0.5))
        } else if color == WallpaperColor::Theme {
            // Otherwise the swatch vanishes into a panel of the same colour.
            Stroke::new(1.0, palette.outline)
        } else {
            Stroke::NONE
        })
        .corner_radius(CornerRadius::ZERO);
    let response = ui.add(button).on_hover_text(label.as_str());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            color == selected,
            label.as_str(),
        )
    });
    response.clicked()
}

/// The space this account's media cache takes, split by kind, with the
/// button that empties it.
fn storage_usage(ui: &mut egui::Ui, app: &mut App) {
    let palette = app.palette;
    let locale = app.locale;
    if crate::backend::beeper::BeeperConfig::from_env().is_some() {
        let dirs = app.account().dirs.clone();
        let mut mib = crate::backend::beeper::cache_budget(&dirs) / (1024 * 1024);
        let before = mib;
        widgets::setting_row(
            ui,
            &palette,
            &crate::i18n::gettext(locale, "Cache limit"),
            "",
            |ui| {
                egui::ComboBox::from_id_salt("beeper-cache-budget")
                    .width(grid::SHORT_WIDTH.min(ui.available_width()))
                    .selected_text(format!("{mib} MiB"))
                    .show_ui(ui, |ui| {
                        for value in [16, 64, 128, 256, 512, 1024, 4096] {
                            ui.selectable_value(&mut mib, value, format!("{value} MiB"));
                        }
                    });
            },
        );
        if before != mib {
            if let Err(e) = crate::backend::beeper::set_cache_budget(&dirs, mib) {
                app.toast(format!("Could not save cache limit: {e}"));
            }
            app.backend.send(crate::backend::Command::LoadStorageStats {
                token: app.storage_token,
            });
        }
    }
    let stats = app.storage_stats.unwrap_or_default();
    let measured = app.storage_stats.is_some();
    let total = stats.bytes_total();
    // Other only shows when there is something in it.
    let kinds: Vec<String> = [
        (
            crate::i18n::gettext(locale, "Images"),
            stats.images,
            stats.image_bytes,
            true,
        ),
        (
            crate::i18n::gettext(locale, "Videos and GIFs"),
            stats.videos,
            stats.video_bytes,
            true,
        ),
        (
            crate::i18n::gettext(locale, "Stickers"),
            stats.stickers,
            stats.sticker_bytes,
            true,
        ),
        (
            crate::i18n::gettext(locale, "Other"),
            stats.other,
            stats.other_bytes,
            false,
        ),
    ]
    .into_iter()
    .filter(|(_, count, _, always)| *always || *count > 0)
    .map(|(label, _, bytes, _)| format!("{label} {}", crate::util::bytes(bytes)))
    .collect();
    // A reading that never arrived shows no size rather than zero.
    let breakdown = if measured {
        kinds.join(", ")
    } else {
        String::new()
    };
    widgets::setting_row(
        ui,
        &palette,
        &crate::i18n::gettext(locale, "Storage used"),
        &breakdown,
        |ui| {
            if measured {
                theme::text(
                    ui,
                    crate::util::bytes(total),
                    theme::semibold(14.0),
                    palette.text,
                );
            }
            let clearing = app.storage_clearing;
            let label = crate::i18n::gettext(locale, "Clear…");
            let clear = ui
                .add_enabled_ui(measured && total > 0 && !clearing, |ui| {
                    theme::soft_button(ui, &palette, Some(Icon::Trash), &label, false)
                })
                .inner;
            if clear.clicked() {
                let id = app.account().id.clone();
                app.actions
                    .push(Action::ShowDialog(Dialog::ConfirmClearMediaCache(id)));
            }
        },
    );
}

/// Our WhatsApp profile, which can be edited in place, and unlinking.
fn account(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let name = app.me_name.clone().unwrap_or_default();
    let me = app.me.clone().unwrap_or_default();
    let phone = crate::model::phone_of(&me)
        .map(crate::util::phone)
        .unwrap_or_else(|| me.clone());
    // The name and About being edited; `None` while not editing.
    let draft_id = ui.id().with("profile_draft");
    let mut draft: Option<(String, String)> = ui.data_mut(|data| data.get_temp(draft_id));
    let mut submitted = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let picture = app.avatar_full(&me).or_else(|| app.avatar(&me));
        let change_picture = crate::i18n::gettext(app.locale, "Change profile picture");
        if widgets::clickable_avatar(
            ui,
            &palette,
            &name,
            &me,
            56.0,
            picture.as_deref(),
            &change_picture,
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(change_picture.as_ref())
        .clicked()
        {
            app.actions.push(Action::PickProfilePicture);
        }
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 380.0).max(160.0));
            if let Some((draft_name, draft_about)) = &mut draft {
                submitted |= profile_field(
                    ui,
                    &palette,
                    draft_name,
                    &crate::i18n::gettext(app.locale, "Your name"),
                    25,
                );
                ui.add_space(6.0);
                submitted |= profile_field(
                    ui,
                    &palette,
                    draft_about,
                    &crate::i18n::pgettext(app.locale, "profile", "About"),
                    139,
                );
                return;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let shown = if name.is_empty() {
                    crate::i18n::gettext(app.locale, "Linked device")
                } else {
                    name.clone().into()
                };
                theme::text(ui, shown, theme::semibold(16.0), palette.text);
                if theme::icon_button(
                    ui,
                    Icon::Pencil,
                    15.0,
                    palette.secondary,
                    palette.text,
                    &crate::i18n::gettext(app.locale, "Edit your name and About"),
                )
                .clicked()
                {
                    draft = Some((name.clone(), app.me_about.clone().unwrap_or_default()));
                }
            });
            theme::text(ui, &phone, theme::regular(13.0), palette.secondary);
            if let Some(about) = &app.me_about {
                theme::paragraph(ui, about, theme::regular(13.0), palette.secondary);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // With other numbers here, unlinking this one also takes it off
            // the switcher; the last one stays, waiting to be linked again.
            if app.has_several_accounts() {
                if theme::soft_button(
                    ui,
                    &palette,
                    Some(Icon::LogOut),
                    &crate::i18n::gettext(app.locale, "Remove this account"),
                    false,
                )
                .clicked()
                {
                    let id = app.account().id.clone();
                    app.actions
                        .push(Action::ShowDialog(Dialog::ConfirmRemoveAccount(id)));
                }
            } else if theme::soft_button(
                ui,
                &palette,
                Some(Icon::LogOut),
                &crate::i18n::gettext(app.locale, "Unlink this computer"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::ShowDialog(Dialog::ConfirmUnlink));
            }
            if theme::soft_button(
                ui,
                &palette,
                Some(Icon::Plus),
                &crate::i18n::gettext(app.locale, "Add account"),
                false,
            )
            .clicked()
            {
                app.actions.push(Action::AddAccount);
            }
        });
    });
    if let Some((draft_name, draft_about)) = &draft {
        ui.add_space(10.0);
        let mut done = false;
        ui.horizontal(|ui| {
            ui.add_space(56.0 + 14.0);
            let name = draft_name.trim();
            let about = draft_about.trim();
            let changed_name =
                (!name.is_empty() && app.me_name.as_deref() != Some(name)).then(|| name.to_owned());
            let changed_about =
                (app.me_about.as_deref().unwrap_or_default() != about).then(|| about.to_owned());
            let save = crate::i18n::gettext(app.locale, "Save");
            if theme::pill_button(ui, &palette, &save, true).clicked() || submitted {
                if changed_name.is_some() || changed_about.is_some() {
                    app.actions.push(Action::SetProfile {
                        name: changed_name,
                        about: changed_about,
                    });
                }
                done = true;
            }
            let cancel = crate::i18n::gettext(app.locale, "Cancel");
            if theme::pill_button(ui, &palette, &cancel, false).clicked() {
                done = true;
            }
        });
        if done {
            draft = None;
        }
    }
    ui.add_space(10.0);
    ui.data_mut(|data| {
        if let Some(draft) = draft {
            data.insert_temp(draft_id, draft);
        } else {
            data.remove::<(String, String)>(draft_id);
        }
    });
}

/// A single-line profile text field with its caption above it. Returns
/// whether Enter submitted it.
fn profile_field(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut String,
    label: &str,
    limit: usize,
) -> bool {
    theme::text(ui, label, theme::medium(12.5), palette.secondary);
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .font(theme::regular(14.0))
            .text_color(palette.text)
            .char_limit(limit)
            .desired_width(ui.available_width()),
    );
    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
}

/// Title and description of the sound for new messages or for mentions and
/// replies to us, as Pidgin plays one sound for messages and alerts when a
/// chat says your name.
fn sound_text(locale: Locale, mention: bool) -> (Text, Text) {
    if mention {
        (
            translated(locale, "Mention sound"),
            translated(locale, "When a group mentions you or replies to you."),
        )
    } else {
        (translated(locale, "Message sound"), Text::default())
    }
}

/// The sound menu, with a button that plays the current choice.
fn sound_control(ui: &mut egui::Ui, app: &mut App, mention: bool) {
    use crate::i18n::{gettext, pgettext};
    use crate::settings::NotificationSound;
    let palette = app.palette;
    let locale = app.locale;
    let current = if mention {
        app.settings.mention_sound.clone()
    } else {
        app.settings.message_sound.clone()
    };
    let choices = [
        (NotificationSound::Receive, "Pidgin".into()),
        (NotificationSound::Alert, gettext(locale, "Pidgin alert")),
        (NotificationSound::System, gettext(locale, "System default")),
        // Translators: no notification sound.
        (NotificationSound::None, pgettext(locale, "sound", "None")),
    ];
    let selected = match &current {
        NotificationSound::Custom(path) => path.file_name().map_or_else(
            || "Custom".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        ),
        sound => choices
            .iter()
            .find(|(choice, _)| choice == sound)
            .map(|(_, name)| name.to_string())
            .unwrap_or_default(),
    };
    let response = egui::ComboBox::from_id_salt(("notification-sound", mention))
        .selected_text(selected)
        .width(grid::MENU_WIDTH.min(ui.available_width()))
        .show_ui(ui, |ui| {
            for (sound, name) in choices {
                if ui.selectable_label(current == sound, name).clicked() {
                    app.actions
                        .push(Action::SetNotificationSound { mention, sound });
                }
            }
            if ui
                .selectable_label(false, gettext(locale, "Choose a file…"))
                .clicked()
            {
                app.actions.push(Action::PickNotificationSound { mention });
            }
        });
    theme::reveal_focus(&response.response);
    if !matches!(current, NotificationSound::System | NotificationSound::None)
        && theme::icon_button(
            ui,
            Icon::Play,
            16.0,
            palette.secondary,
            palette.text,
            &gettext(locale, "Play"),
        )
        .clicked()
    {
        app.actions.push(Action::PreviewSound(current.clone()));
    }
}

/// One account privacy category's picker: what the phone holds, and the
/// values it takes. While a write is in flight it is disabled, so a second
/// pick cannot race the first.
fn privacy_control(ui: &mut egui::Ui, app: &mut App, kind: PrivacyKind) {
    let palette = app.palette;
    let current = app.account_privacy.get(kind);
    let locale = app.locale;
    let selected = current.map_or(Cow::Borrowed("\u{2014}"), |choice| choice.label(locale));
    let pending = app.account_privacy.pending(kind);
    ui.add_enabled_ui(!pending, |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            let salt = format!("privacy_{}", kind.wire_name());
            let response = egui::ComboBox::from_id_salt(salt)
                .selected_text(" ")
                .width(grid::MENU_WIDTH.min(ui.available_width()))
                .show_ui(ui, |ui| {
                    for choice in kind.choices() {
                        if theme_option(
                            ui,
                            &palette,
                            &choice.label(locale),
                            current == Some(*choice),
                        ) {
                            app.actions.push(Action::SetAccountPrivacy {
                                kind,
                                choice: *choice,
                            });
                        }
                    }
                });
            theme::reveal_focus(&response.response);
            let rect = response.response.rect;
            let text = widgets::line(
                ui,
                &selected,
                theme::regular(14.0),
                palette.text,
                rect.width() - 36.0,
                1,
            );
            text.paint(
                ui,
                egui::pos2(rect.left() + 8.0, rect.center().y - text.size().y / 2.0),
                palette.text,
            );
            response.response.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(
                    egui::WidgetType::ComboBox,
                    ui.is_enabled(),
                    kind.label(locale),
                );
                info.current_text_value = Some(selected.to_string());
                info
            });
        });
    });
}

/// Theme filenames can contain emoji, so paint them through the shared line renderer.
fn theme_option(ui: &mut egui::Ui, palette: &theme::Palette, text: &str, selected: bool) -> bool {
    let response = ui.add(
        egui::Button::selectable(selected, " ").min_size(egui::vec2(ui.available_width(), 28.0)),
    );
    let rect = response.rect;
    let line = widgets::line(
        ui,
        text,
        theme::regular(14.0),
        palette.text,
        rect.width() - 16.0,
        1,
    );
    if ui.is_rect_visible(rect) {
        line.paint(
            ui,
            egui::pos2(rect.left() + 8.0, rect.center().y - line.size().y / 2.0),
            palette.text,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            text,
        )
    });
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_engine_segments_are_inline_and_pick_server_directly() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let draw = |app: &mut App, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(600.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(560.0);
                    grid::style(ui);
                    grid::begin_card(ui);
                    voice_settings(ui, app);
                },
            );
            output.textures_delta.clear();
        };
        draw(&mut app, vec![]);
        let rect = |engine: crate::settings::TranscriptionEngine| {
            ctx.data(|data| {
                data.get_temp::<egui::Rect>(egui::Id::new(("transcription-choice", engine as u8)))
            })
            .expect("visible segment")
        };
        let off = rect(crate::settings::TranscriptionEngine::Off);
        let local = rect(crate::settings::TranscriptionEngine::Local);
        let server = rect(crate::settings::TranscriptionEngine::Wyoming);
        assert!((off.top() - local.top()).abs() < 1.0 && (local.top() - server.top()).abs() < 1.0);
        assert!(off.right() <= local.left() + 1.0 && local.right() <= server.left() + 1.0);
        let at = server.center();
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
        assert_eq!(
            app.settings.transcription_engine(),
            crate::settings::TranscriptionEngine::Wyoming
        );
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::SettingsChanged))
        );
    }

    #[test]
    fn a_narrow_account_list_keeps_identity_readable() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.beeper_accounts.insert(
            "http://127.0.0.1:23373".into(),
            vec![crate::backend::BeeperAccountInfo {
                id: "wa-personal".into(),
                name: "Personal".into(),
                network: "WhatsApp".into(),
                status: "connected".into(),
                own_user_id: None,
            }],
        );
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(600.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| {
                ui.set_width(560.0);
                grid::style(ui);
                accounts_table(ui, &mut app);
            },
        );
        output.textures_delta.clear();
        let account = serde_json::to_string(&("http://127.0.0.1:23373", "wa-personal")).unwrap();
        let identity = ctx
            .data(|data| {
                data.get_temp::<egui::Rect>(beeper_account_widget_id(&account, "Account identity"))
            })
            .expect("identity exposes its allocated rect");
        assert!(
            identity.width() >= 140.0,
            "identity must not collapse into Dis..."
        );
        assert!(identity.height() >= grid::CONTROL_HEIGHT);
    }

    /// The account panel's theme combo is reachable by clicks alone: the
    /// header expanded by egui's everything-visible memory, the combo by a
    /// click, the item by another. No production default changes.
    #[test]
    fn the_account_theme_combo_picks_a_conversation_theme() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.beeper_accounts.insert(
            "http://127.0.0.1:23373".into(),
            vec![crate::backend::BeeperAccountInfo {
                id: "wa-personal".into(),
                name: "Personal".into(),
                network: "WhatsApp".into(),
                status: "connected".into(),
                own_user_id: None,
            }],
        );
        app.settings_search = "Accounts".into();
        let ctx = egui::Context::default();
        app.attach(&ctx);
        // Note: no everything_is_visible here - it reports every popup as
        // open, which stacks all four account combos on top of each other
        // and poisons their open/close tracking. The table is always
        // expanded; use real input to open only the tested combo.
        // Animations are off for deterministic harness frames.
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let painted = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, egui::Rect)>::new()));
        let collect = std::rc::Rc::clone(&painted);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let collect = std::rc::Rc::clone(&collect);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 780.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    show(app, ui);
                    // Read the shapes inside the pass: the context drains
                    // them when run_ui returns.
                    collect.borrow_mut().clear();
                    let ctx = ui.ctx();
                    for layer in ctx.memory(|memory| memory.layer_ids().collect::<Vec<_>>()) {
                        ctx.graphics(|graphics| {
                            if let Some(list) = graphics.get(layer) {
                                for clipped in list.all_entries() {
                                    if let egui::Shape::Text(text) = &clipped.shape {
                                        collect.borrow_mut().push((
                                            text.galley.text().to_owned(),
                                            egui::Rect::from_min_size(text.pos, text.galley.size()),
                                        ));
                                    }
                                }
                            }
                        });
                    }
                },
            );
            output.textures_delta.clear();
        };
        let click = |at: egui::Pos2| {
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(at), press(true), press(false)]
        };
        let rect_of = |widget: &str| {
            ctx.data_mut(|data| {
                data.get_temp::<egui::Rect>(beeper_account_widget_id(
                    &serde_json::to_string(&("http://127.0.0.1:23373", "wa-personal")).unwrap(),
                    widget,
                ))
            })
        };
        frame(&mut app, vec![]);
        let combo = rect_of("Conversation theme").unwrap_or_else(|| {
            panic!(
                "the theme combo registers its rect; painted: {:?}",
                painted.borrow()
            )
        });
        frame(&mut app, click(combo.center()));
        frame(&mut app, vec![]);
        let dark = rect_of("Dark").expect("the open popup registers the Dark item");
        frame(&mut app, click(dark.center()));
        frame(&mut app, vec![]);
        let account = serde_json::to_string(&("http://127.0.0.1:23373", "wa-personal")).unwrap();
        assert_eq!(
            app.settings.beeper.accounts[&account].theme,
            Some(crate::settings::ThemeChoice::Dark)
        );
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::SettingsChanged)),
            "picking a theme marks the settings changed"
        );
    }

    #[test]
    fn beeper_inventory_settings_include_chatless_accounts_and_isolate_origins() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        for origin in ["http://127.0.0.1:23373", "http://127.0.0.1:8077"] {
            app.beeper_accounts.insert(
                origin.into(),
                vec![crate::backend::BeeperAccountInfo {
                    id: "same-id".into(),
                    name: "Work".into(),
                    network: "Signal".into(),
                    status: "disconnected".into(),
                    own_user_id: None,
                }],
            );
        }
        assert!(app.chats.is_empty());
        let rows = beeper_account_rows(&app);
        assert_eq!(rows.len(), 2);
        let first = serde_json::to_string(&("http://127.0.0.1:23373", "same-id")).unwrap();
        let second = serde_json::to_string(&("http://127.0.0.1:8077", "same-id")).unwrap();
        assert_eq!(rows[&first].3, "disconnected");
        assert!(rows[&first].0.contains("Work"));
        // The technical account ID stays in the panel's Advanced details,
        // not the row title.
        assert!(!rows[&first].0.contains("same-id"));
        app.settings
            .beeper
            .accounts
            .entry(first.clone())
            .or_default()
            .notifications = false;
        assert!(app.settings.beeper.account(Some(&second)).notifications);
        // New authoritative inventory replaces old entries; persisted preference
        // choices are kept in case the account returns. No remote effect.
        app.beeper_accounts
            .insert("http://127.0.0.1:23373".into(), vec![]);
        assert!(!beeper_account_rows(&app).contains_key(&first));
        assert!(app.settings.beeper.accounts.contains_key(&first));
    }

    /// The rows of `pane` the search finds.
    fn found(app: &App, kind: SettingsPane, query: &str) -> Vec<String> {
        let filter = Filter::new(query);
        panes(app)
            .into_iter()
            .find(|pane| pane.kind == kind)
            .unwrap()
            .rows()
            .filter(|row| filter.matches(row))
            .map(|row| {
                if row.title.shown.is_empty() {
                    row.label.shown.to_string()
                } else {
                    row.title.shown.to_string()
                }
            })
            .collect()
    }

    #[test]
    fn quick_reaction_slots_are_searchable_offline() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            Settings::default(),
        );
        assert_eq!(
            found(&app, SettingsPane::Chats, "quick reaction 6"),
            ["Quick reactions"]
        );
    }

    #[test]
    fn queue_count_control_is_searchable_offline_and_changes_only_its_preference() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            Settings::default(),
        );
        let filter = Filter::new("queue");
        let pane = panes(&app)
            .into_iter()
            .find(|pane| pane.kind == SettingsPane::Chats)
            .unwrap();
        let (_, control) = pane
            .groups
            .into_iter()
            .flat_map(|group| group.entries)
            .find(|(row, _)| filter.matches(row) && row.title.source == "Show queue counts")
            .expect("searchable offline");
        let Control::Check(Bind::Setting(setting)) = control else {
            panic!("queue counts is a preference checkbox")
        };
        *setting(&mut app.settings) = false;
        assert!(!app.settings.beeper.show_queue_counts);
        assert!(app.settings.beeper.show_unread_counts);
    }

    fn titles(group: &Group, filter: &Filter) -> Vec<String> {
        group
            .entries
            .iter()
            .filter(|(row, _)| filter.matches(row))
            .map(|(row, _)| {
                if row.title.shown.is_empty() {
                    row.label.shown.to_string()
                } else {
                    row.title.shown.to_string()
                }
            })
            .collect()
    }

    fn window(locale: Locale) -> Group {
        let mut window = Group::default();
        window.check(
            "",
            "Check for updates",
            "Ask GitHub once a day.",
            Bind::Setting(|settings| &mut settings.check_for_updates),
        );
        let (title, description) = sound_text(locale, false);
        window.field(title, description, |_, _| {});
        window.check(
            "",
            translated(locale, "Play sounds for group messages"),
            "",
            Bind::Setting(|settings| &mut settings.group_sounds),
        );
        window
    }

    #[test]
    fn an_empty_search_marks_no_row() {
        let filter = Filter::new("  ");
        assert!(filter.is_empty());
        assert!(titles(&window(Locale::English), &filter).is_empty());
    }

    #[test]
    fn the_search_matches_titles_and_descriptions_ignoring_case_and_accents() {
        let rows = |query| titles(&window(Locale::English), &Filter::new(query));
        assert_eq!(
            rows("SOUND"),
            ["Message sound", "Play sounds for group messages"]
        );
        assert_eq!(rows("github"), ["Check for updates"]);
        assert!(rows("proxy").is_empty());
        // Ö is a letter of its own, as in Finnish: "TÖNE" finds "Töne" and
        // "tone" does not.
        let german = |query| titles(&window(Locale::German), &Filter::new(query));
        assert_eq!(german("TÖNE"), ["Töne für Gruppennachrichten abspielen"]);
        assert!(german("tone").is_empty());
    }

    #[test]
    fn a_translated_setting_is_found_in_english_too() {
        let german = |query| titles(&window(Locale::German), &Filter::new(query));
        assert_eq!(german("Nachrichtenton"), ["Nachrichtenton"]);
        assert_eq!(german("message sound"), ["Nachrichtenton"]);
    }

    /// A pane's name finds the pane, in English and translated, before any
    /// row that mentions the word.
    #[test]
    fn a_pane_name_opens_its_pane() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            Settings::default(),
        );
        let panes = panes(&app);
        assert_eq!(
            searched_pane(&panes, &Filter::new("notifications"), Locale::English),
            Some(SettingsPane::Notifications)
        );
        app.locale = Locale::German;
        let panes = super::panes(&app);
        assert_eq!(
            searched_pane(&panes, &Filter::new("benachrichtigungen"), Locale::German),
            Some(SettingsPane::Notifications)
        );
        assert_eq!(
            searched_pane(&panes, &Filter::new("zzqx"), Locale::German),
            None
        );
    }

    #[test]
    fn blocks_are_found_by_their_keywords() {
        let mut account = Group::default();
        account.block(
            vec![translated(Locale::English, "Unlink this computer")],
            |_, _| {},
        );
        assert_eq!(titles(&account, &Filter::new("unlink")).len(), 1);
        let mut account = Group::default();
        account.block(Vec::new(), |_, _| {});
        assert!(titles(&account, &Filter::new("unlink")).is_empty());
    }
}
