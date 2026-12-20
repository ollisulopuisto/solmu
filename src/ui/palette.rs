//! The command palette (Ctrl+P): keyboard-first access to quick
//! filters and common actions. Message search stays in the existing
//! search fields; the palette finds and acts, Alfred-style.

use egui::{Key, Modifiers, Sense, vec2};

use super::{keys, theme, widgets};
use crate::app::App;
use crate::model::{Action, ChatFilter, ChatId, Dialog, Page};

/// One executable palette row.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteRow {
    /// Opens the chat.
    Chat(ChatId),
    /// Applies a chat-list filter and shows the list.
    Filter(ChatFilter),
    /// Runs a fixed command.
    Command(PaletteCommand),
}

/// The fixed commands the palette offers. Each maps onto an existing
/// action, so the palette adds no new behavior of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteCommand {
    SearchChats,
    JumpToChat,
    NewChat,
    Unreplied,
    ReplyLater,
    Settings,
    Shortcuts,
    WhatsNew,
    ScheduledQueue,
    SendLater,
    CheckForUpdates,
    About,
}

impl PaletteCommand {
    const EVERY: [Self; 12] = [
        Self::SearchChats,
        Self::JumpToChat,
        Self::NewChat,
        Self::Unreplied,
        Self::ReplyLater,
        Self::Settings,
        Self::Shortcuts,
        Self::WhatsNew,
        Self::ScheduledQueue,
        Self::SendLater,
        Self::CheckForUpdates,
        Self::About,
    ];

    fn title(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        use crate::i18n::gettext;
        match self {
            Self::SearchChats => gettext(locale, "Search chats"),
            Self::JumpToChat => gettext(locale, "Jump to open chat"),
            Self::NewChat => gettext(locale, "New chat"),
            Self::Unreplied => gettext(locale, "Show unreplied chats"),
            Self::ReplyLater => gettext(locale, "Show reply-later queue"),
            Self::Settings => gettext(locale, "Open settings"),
            Self::Shortcuts => gettext(locale, "Keyboard shortcuts"),
            Self::WhatsNew => gettext(locale, "What's New"),
            Self::ScheduledQueue => gettext(locale, "Send Later queue"),
            Self::SendLater => gettext(locale, "Schedule this message"),
            Self::CheckForUpdates => gettext(locale, "Check for updates"),
            Self::About => gettext(locale, "About Solmu"),
        }
    }

    /// Commands whose action is `ShowDialog`, which replaces the palette.
    fn opens_dialog(self) -> bool {
        matches!(
            self,
            Self::JumpToChat
                | Self::NewChat
                | Self::Shortcuts
                | Self::WhatsNew
                | Self::ScheduledQueue
                | Self::SendLater
                | Self::About
        )
    }

    /// The registry id of the key that does the same thing, so the row can
    /// show it. Commands with no key of their own show none.
    fn shortcut_id(self) -> Option<&'static str> {
        match self {
            Self::SearchChats => Some("search-chats"),
            Self::JumpToChat => Some("jump-to-chat"),
            Self::NewChat => Some("new-chat"),
            Self::Settings => Some("settings"),
            Self::Shortcuts => Some("shortcuts"),
            _ => None,
        }
    }
}

/// A rendered row: what it says and what it does.
pub struct PaletteEntry {
    pub title: String,
    pub detail: String,
    /// The key that does the same thing, in the platform's own notation.
    pub keys: Option<String>,
    pub row: PaletteRow,
}

impl PaletteRow {
    /// Whether picking this row queues `CloseDialog`. Filters keep the palette
    /// open so several can be tried in a row. A command that opens another
    /// dialog replaces the palette by itself: a `CloseDialog` queued after it
    /// would run second and close that dialog again.
    fn queues_close(&self) -> bool {
        match self {
            Self::Chat(_) => true,
            Self::Filter(_) => false,
            Self::Command(command) => !command.opens_dialog(),
        }
    }
}

/// Computes the palette rows for a query. Pure over app state, so the
/// ordering and matching are testable without a frame.
///
/// Order: filters, then commands. Chat jumping belongs to Cmd+K.
pub fn entries(app: &App, query: &str) -> Vec<PaletteEntry> {
    let needle = crate::util::search_needle(query);
    let mut out = Vec::new();
    for filter in ChatFilter::EVERY {
        let title = filter.label(app.locale).into_owned();
        if !needle.is_empty() && !crate::util::search_key(&title).contains(&needle) {
            continue;
        }
        out.push(PaletteEntry {
            detail: crate::i18n::gettext(app.locale, "Filter").into_owned(),
            title,
            keys: None,
            row: PaletteRow::Filter(filter),
        });
    }
    for command in PaletteCommand::EVERY {
        if matches!(
            command,
            PaletteCommand::Unreplied | PaletteCommand::ReplyLater
        ) && app.beeper_browse_networks().is_empty()
        {
            // The Beeper-only filters only make sense with Beeper chats.
            continue;
        }
        let title = command.title(app.locale).into_owned();
        if !needle.is_empty() && !crate::util::search_key(&title).contains(&needle) {
            continue;
        }
        out.push(PaletteEntry {
            detail: crate::i18n::gettext(app.locale, "Action").into_owned(),
            title,
            keys: command
                .shortcut_id()
                .and_then(|id| keys::shortcut(id).label)
                .map(keys::label),
            row: PaletteRow::Command(command),
        });
    }
    out
}

/// Executes a row: the matching existing action, then close.
fn execute(app: &mut App, row: &PaletteRow) {
    match row {
        PaletteRow::Chat(id) => {
            app.actions.push(Action::OpenChat(id.clone()));
        }
        PaletteRow::Filter(filter) => {
            app.beeper_unreplied = false;
            app.actions.push(Action::SetChatFilter(*filter));
            if app.page != Page::Chats {
                // Opening a page clears the dialog, so bring the palette back.
                app.actions.push(Action::Open(Page::Chats));
                app.palette_restore = true;
                app.actions.push(Action::ShowDialog(Dialog::Palette));
            }
        }
        PaletteRow::Command(command) => match command {
            PaletteCommand::SearchChats => app.actions.push(Action::FocusSearch),
            PaletteCommand::JumpToChat => app.actions.push(Action::ShowDialog(Dialog::JumpToChat)),
            PaletteCommand::NewChat => app.actions.push(Action::ShowDialog(Dialog::NewChat)),
            PaletteCommand::Unreplied => {
                app.beeper_unreplied = true;
                app.actions.push(Action::SetChatFilter(ChatFilter::All));
                app.actions.push(Action::Open(Page::Chats));
            }
            PaletteCommand::ReplyLater => {
                app.beeper_unreplied = false;
                app.actions
                    .push(Action::SetChatFilter(ChatFilter::ReplyLater));
                app.actions.push(Action::Open(Page::Chats));
            }
            PaletteCommand::Settings => app.actions.push(Action::ToggleSettings),
            PaletteCommand::Shortcuts => app.actions.push(Action::ShowDialog(Dialog::Shortcuts)),
            PaletteCommand::WhatsNew => app.actions.push(Action::ShowDialog(Dialog::WhatsNew)),
            PaletteCommand::ScheduledQueue => {
                app.actions.push(Action::ShowDialog(Dialog::ScheduledList))
            }
            PaletteCommand::SendLater => app.actions.push(Action::ShowDialog(Dialog::SendLater)),
            PaletteCommand::CheckForUpdates => app.actions.push(Action::CheckForUpdates),
            PaletteCommand::About => app.actions.push(Action::ShowDialog(Dialog::About)),
        },
    }
    if row.queues_close() {
        app.actions.push(Action::CloseDialog);
    }
}

/// Renders the palette dialog.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let entries = entries(app, &app.palette_query);
    if entries.is_empty() {
        app.palette_selected = 0;
    } else if app.palette_selected >= entries.len() {
        app.palette_selected = entries.len() - 1;
    }

    // Consume navigation before the query field can move its caret.
    let down = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));
    let up = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp));
    let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
    // Option+digits can also produce Text (for example @ on Finnish Macs).
    // Consume the physical chord and its text before the search edit sees it.
    let position = ui.input_mut(|input| {
        let keys = [
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        let picked = keys
            .into_iter()
            .enumerate()
            .find_map(|(index, key)| input.consume_key(Modifiers::ALT, key).then_some(index + 1));
        if picked.is_some() {
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Text(_)));
        }
        picked
    });
    if down && !entries.is_empty() {
        app.palette_selected = (app.palette_selected + 1) % entries.len();
    }
    if up && !entries.is_empty() {
        app.palette_selected = (app.palette_selected + entries.len() - 1) % entries.len();
    }
    let chosen = if let Some(index) = position.filter(|index| *index < entries.len()) {
        app.palette_selected = index;
        Some(entries[index].row.clone())
    } else if enter && !entries.is_empty() {
        Some(entries[app.palette_selected].row.clone())
    } else {
        None
    };

    let width = ui.available_width();
    let hint = crate::i18n::gettext(app.locale, "Filters, actions");
    let search = widgets::search_field(
        ui,
        &palette,
        egui::Id::new("command-palette-query"),
        &mut app.palette_query,
        &hint,
        width,
    );
    if ui.memory(|memory| memory.focused().is_none()) {
        search.request_focus();
    }
    if search.changed() {
        app.palette_selected = 0;
    }

    ui.add_space(6.0);
    if entries.is_empty() {
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "No matches"),
            theme::regular(13.0),
            palette.secondary,
        );
        return;
    }
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt("command-palette-rows")
        .max_height((ui.ctx().content_rect().height() - 280.0).clamp(120.0, 380.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                if index == app.palette_selected || response.hovered() {
                    widgets::row_highlight(ui, &palette, rect, palette.surface_active);
                }
                if response.hovered() {
                    app.palette_selected = index;
                }
                ui.painter().text(
                    rect.left_center() + vec2(10.0, -8.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.title,
                    theme::regular(14.0),
                    palette.text,
                );
                ui.painter().text(
                    rect.left_center() + vec2(10.0, 9.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.detail,
                    theme::regular(11.0),
                    palette.secondary,
                );
                let key_width = entry.keys.as_ref().map_or(0.0, |hint| {
                    let galley = ui.painter().layout_no_wrap(
                        hint.clone(),
                        theme::regular(12.0),
                        palette.secondary,
                    );
                    let width = galley.size().x;
                    ui.painter().galley(
                        egui::pos2(
                            rect.right() - 10.0 - width,
                            rect.center().y - galley.size().y / 2.0,
                        ),
                        galley,
                        palette.secondary,
                    );
                    width + 10.0
                });
                if index < 9 {
                    let label = if index == 0 {
                        "⏎".to_owned()
                    } else {
                        format!("⌥{}", index + 1)
                    };
                    let text =
                        ui.painter()
                            .layout_no_wrap(label, theme::regular(11.0), palette.secondary);
                    let pill = egui::Rect::from_center_size(
                        egui::pos2(
                            rect.right() - 10.0 - key_width - (text.size().x + 10.0) / 2.0,
                            rect.center().y,
                        ),
                        text.size() + vec2(10.0, 4.0),
                    );
                    ui.painter().rect_stroke(
                        pill,
                        4.0,
                        egui::Stroke::new(1.0, palette.secondary.gamma_multiply(0.45)),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter()
                        .galley(pill.center() - text.size() / 2.0, text, palette.secondary);
                }
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        index == app.palette_selected,
                        format!("{}, {}", entry.title, entry.detail),
                    )
                });
                if response.clicked() {
                    clicked = Some(entry.row.clone());
                }
            }
        });
    if let Some(row) = clicked.or(chosen) {
        execute(app, &row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let (app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        (root, app)
    }

    #[test]
    fn empty_query_lists_filters_and_commands() {
        let (_root, app) = app();
        let rows = entries(&app, "");
        assert!(
            rows.iter()
                .any(|e| matches!(e.row, PaletteRow::Filter(ChatFilter::Unread)))
        );
        assert!(
            rows.iter()
                .any(|e| matches!(e.row, PaletteRow::Command(PaletteCommand::Settings)))
        );
        // The Beeper-only commands hide without Beeper networks.
        assert!(
            !rows
                .iter()
                .any(|e| matches!(e.row, PaletteRow::Command(PaletteCommand::Unreplied)))
        );
    }

    #[test]
    fn palette_titles_match_ignoring_accents() {
        let (_root, app) = app();
        assert!(
            entries(&app, "séttings")
                .iter()
                .any(|e| matches!(e.row, PaletteRow::Command(PaletteCommand::Settings)))
        );
        assert!(
            entries(&app, "SETTINGS")
                .iter()
                .any(|e| matches!(e.row, PaletteRow::Command(PaletteCommand::Settings)))
        );
    }

    #[test]
    fn palette_does_not_search_chats() {
        let (_root, mut app) = app();
        app.chats
            .push(crate::model::Chat::new("1@example".into(), "Mikael".into()));
        assert!(entries(&app, "mik").is_empty());
        assert!(
            entries(&app, "")
                .iter()
                .all(|entry| !matches!(entry.row, PaletteRow::Chat(_)))
        );
    }

    #[test]
    fn commands_show_their_keys_and_chats_do_not() {
        let (_root, app) = app();
        let rows = entries(&app, "");
        let keys_of = |wanted: PaletteCommand| {
            rows.iter()
                .find(|e| e.row == PaletteRow::Command(wanted))
                .and_then(|e| e.keys.clone())
        };
        assert_eq!(
            keys_of(PaletteCommand::JumpToChat),
            Some(keys::label("Ctrl+K"))
        );
        assert_eq!(
            keys_of(PaletteCommand::Settings),
            Some(keys::label("Ctrl+,"))
        );
        assert_eq!(keys_of(PaletteCommand::WhatsNew), None);
    }

    /// Picks a row the way the palette does, then runs the queued actions.
    fn pick(app: &mut App, row: &PaletteRow) {
        let ctx = egui::Context::default();
        app.actions.push(Action::ShowDialog(Dialog::Palette));
        app.apply_queued_for_test(&ctx);
        execute(app, row);
        app.apply_queued_for_test(&ctx);
    }

    #[test]
    fn jump_to_chat_is_listed_by_name() {
        let (_root, app) = app();
        assert!(
            entries(&app, "jump")
                .iter()
                .any(|e| e.row == PaletteRow::Command(PaletteCommand::JumpToChat))
        );
    }

    #[test]
    fn a_filter_keeps_the_palette_open_from_any_page() {
        for page in [Page::Chats, Page::Settings] {
            let (_root, mut app) = app();
            app.page = page.clone();
            pick(&mut app, &PaletteRow::Filter(ChatFilter::Unread));
            assert_eq!(app.dialog, Some(Dialog::Palette), "from {page:?}");
            assert_eq!(app.page, Page::Chats);
            assert_eq!(app.chat_filter, ChatFilter::Unread);
        }
    }

    #[test]
    fn a_filter_picked_from_another_page_keeps_the_typed_query() {
        let (_root, mut app) = app();
        app.page = Page::Settings;
        let ctx = egui::Context::default();
        app.actions.push(Action::ShowDialog(Dialog::Palette));
        app.apply_queued_for_test(&ctx);
        app.palette_query = "unread".into();
        app.palette_selected = 1;
        execute(&mut app, &PaletteRow::Filter(ChatFilter::Unread));
        app.apply_queued_for_test(&ctx);
        assert_eq!(app.dialog, Some(Dialog::Palette));
        assert_eq!(app.page, Page::Chats);
        assert_eq!(app.palette_query, "unread");
        assert_eq!(app.palette_selected, 1);
        assert!(!app.palette_restore, "the restore flag is used up");
        // A genuinely new opening still starts empty.
        app.actions.push(Action::CloseDialog);
        app.actions.push(Action::ShowDialog(Dialog::Palette));
        app.apply_queued_for_test(&ctx);
        assert_eq!(app.palette_query, "");
        assert_eq!(app.palette_selected, 0);
    }

    #[test]
    fn commands_that_open_a_dialog_leave_that_dialog_open() {
        let cases = [
            (PaletteCommand::JumpToChat, Dialog::JumpToChat),
            (PaletteCommand::NewChat, Dialog::NewChat),
            (PaletteCommand::Shortcuts, Dialog::Shortcuts),
            (PaletteCommand::WhatsNew, Dialog::WhatsNew),
            (PaletteCommand::ScheduledQueue, Dialog::ScheduledList),
            (PaletteCommand::About, Dialog::About),
        ];
        for (command, dialog) in cases {
            let (_root, mut app) = app();
            pick(&mut app, &PaletteRow::Command(command));
            assert_eq!(app.dialog, Some(dialog), "{command:?}");
        }
    }

    #[test]
    fn opening_a_chat_or_settings_closes_the_palette() {
        let (_root, mut app) = app();
        app.chats
            .push(crate::model::Chat::new("1@example".into(), "Ada".into()));
        pick(&mut app, &PaletteRow::Chat("1@example".into()));
        assert_eq!(app.dialog, None);
        pick(&mut app, &PaletteRow::Command(PaletteCommand::Settings));
        assert_eq!(app.dialog, None);
        assert_eq!(app.page, Page::Settings);
    }

    #[test]
    fn search_chats_shows_the_key_that_focuses_the_search() {
        let (_root, app) = app();
        let rows = entries(&app, "");
        let row = rows
            .iter()
            .find(|e| e.row == PaletteRow::Command(PaletteCommand::SearchChats))
            .unwrap();
        assert_eq!(row.keys, Some(keys::label("Ctrl+Shift+F")));
    }

    #[test]
    fn option_row_chord_is_consumed_before_focused_query_text_in_real_frame() {
        let (_root, mut app) = app();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        app.dialog = Some(Dialog::Palette);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(700.0, 600.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input.clone(), |ui| show(&mut app, ui));
        output.textures_delta.clear();
        let expected = entries(&app, "")[1].row.clone();
        let mut keyed = input;
        keyed.events = vec![
            egui::Event::Key {
                key: Key::Num2,
                physical_key: Some(Key::Num2),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            egui::Event::Text("@".into()),
        ];
        let mut output = ctx.run_ui(keyed, |ui| show(&mut app, ui));
        output.textures_delta.clear();
        assert!(
            app.palette_query.is_empty(),
            "Option text must not enter the query"
        );
        assert_eq!(app.palette_selected, 1);
        assert!(matches!(expected, PaletteRow::Filter(_)));
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::SetChatFilter(_))),
            "row activation must queue its filter"
        );
    }

    #[test]
    fn chat_rows_are_absent_even_with_many_chats() {
        let (_root, mut app) = app();
        for i in 0..12 {
            app.chats.push(crate::model::Chat::new(
                format!("{i}@example"),
                format!("Chat {i}"),
            ));
        }
        let chats = entries(&app, "")
            .iter()
            .filter(|e| matches!(e.row, PaletteRow::Chat(_)))
            .count();
        assert_eq!(chats, 0);
    }
}
