//! The settings page.

use std::borrow::Cow;

use egui::{Align, CornerRadius, Frame, Layout, Margin, Rect, Sense, Stroke, Vec2, pos2, vec2};

use crate::app::App;
use crate::i18n::Locale;
use crate::model::{Action, Dialog, Page};
use crate::privacy::{PrivacyChoice, PrivacyKind};
use crate::settings::{Settings, ThemeChoice, WallpaperColor};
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

/// The words a settings row is found by: its title and description, and for
/// rows that draw themselves, the labels of what they contain.
#[derive(Debug, Default)]
struct Row {
    title: Text,
    description: Text,
    keywords: Vec<Text>,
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

    /// Whether a row shows. A match on the section title keeps the whole
    /// section, as a match on the row keeps the row.
    fn shows(&self, section: &Text, row: &Row) -> bool {
        self.is_empty()
            || self.finds(section)
            || self.finds(&row.title)
            || self.finds(&row.description)
            || row.keywords.iter().any(|keyword| self.finds(keyword))
    }
}

type Draw = Box<dyn FnOnce(&mut egui::Ui, &mut App)>;

enum Control {
    /// The control beside a titled row.
    Row(Draw),
    /// A switch bound to a setting.
    Toggle(fn(&mut Settings) -> &mut bool),
    /// A switch bound to the active WhatsApp account.
    AccountToggle(fn(&mut crate::settings::AccountSettings) -> &mut bool),
    /// Something that lays itself out, like the account card.
    Block(Draw),
}

/// A titled card of settings, drawn only when the search leaves a row in it.
struct Section {
    title: Text,
    entries: Vec<(Row, Control)>,
}

impl Section {
    fn new(title: Text) -> Self {
        Self {
            title,
            entries: Vec::new(),
        }
    }

    fn row(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        control: impl FnOnce(&mut egui::Ui, &mut App) + 'static,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            keywords: Vec::new(),
        };
        self.entries.push((row, Control::Row(Box::new(control))));
    }

    fn toggle(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        field: fn(&mut Settings) -> &mut bool,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            keywords: Vec::new(),
        };
        self.entries.push((row, Control::Toggle(field)));
    }

    fn account_toggle(
        &mut self,
        title: impl Into<Text>,
        description: impl Into<Text>,
        field: fn(&mut crate::settings::AccountSettings) -> &mut bool,
    ) {
        let row = Row {
            title: title.into(),
            description: description.into(),
            keywords: Vec::new(),
        };
        self.entries.push((row, Control::AccountToggle(field)));
    }

    fn block(&mut self, keywords: Vec<Text>, draw: impl FnOnce(&mut egui::Ui, &mut App) + 'static) {
        let row = Row {
            keywords,
            ..Row::default()
        };
        self.entries.push((row, Control::Block(Box::new(draw))));
    }

    /// The rows the search leaves, in order.
    fn visible(self, filter: &Filter) -> (Text, Vec<(Row, Control)>) {
        let entries = self
            .entries
            .into_iter()
            .filter(|(row, _)| filter.shows(&self.title, row))
            .collect();
        (self.title, entries)
    }

    /// Draws the section, returning whether anything in it matched.
    fn show(self, ui: &mut egui::Ui, app: &mut App, filter: &Filter) -> bool {
        let (title, entries) = self.visible(filter);
        if entries.is_empty() {
            return false;
        }
        let palette = app.palette;
        section(ui, &palette, &title.shown, |ui| {
            for (row, control) in entries {
                match control {
                    Control::Row(control) => widgets::setting_row(
                        ui,
                        &palette,
                        &row.title.shown,
                        &row.description.shown,
                        |ui| control(ui, app),
                    ),
                    Control::Toggle(field) => {
                        toggle(ui, app, &row.title.shown, &row.description.shown, field);
                    }
                    Control::AccountToggle(field) => {
                        account_toggle(ui, app, &row.title.shown, &row.description.shown, field);
                    }
                    Control::Block(draw) => draw(ui, app),
                }
            }
        });
        true
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // Whether Punakynä is installed is looked up off this thread.
    app.proofread.probe_installed();
    if theme::chrome_in_headers(ui.ctx()) {
        super::banner(app, ui);
    }
    let palette = app.palette;
    let locale = app.locale;
    // The caption buttons Solmu draws, beside the column's title row when
    // it reaches the top-right corner, or above it when the window is narrow.
    // Measured where the row stands unscrolled, so scrolling moves it away.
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
        TITLE_MIN_CONTENT,
    );
    egui::ScrollArea::vertical()
        .id_salt("settings")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The column keeps a readable width and sits in the middle of a
            // wide window instead of leaving the space on its right empty.
            let full = ui.available_width();
            let width = (full - 2.0 * SIDE_MARGIN).clamp(0.0, COLUMN_WIDTH);
            let column = Rect::from_min_size(
                ui.cursor().min + vec2((full - width) / 2.0, TOP_MARGIN),
                vec2(width, ui.available_height()),
            );
            ui.ctx()
                .data_mut(|data| data.insert_temp(column_id(), column.x_range()));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(column)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_width(width);
                    grid::style(ui);
                    ui.add_space(room.top);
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
                            crate::i18n::gettext(locale, "Settings"),
                            theme::bold(24.0),
                            palette.text,
                        );
                    });
                    ui.add_space(16.0);
                    search(app, ui);
                    ui.add_space(8.0);
                    let filter = Filter::new(&app.settings_search);
                    let mut found = false;
                    for section in sections(app) {
                        found |= section.show(ui, app, &filter);
                    }
                    if !found {
                        ui.add_space(24.0);
                        theme::paragraph(
                            ui,
                            crate::i18n::gettext(locale, "No settings match “{query}”.")
                                .replace("{query}", app.settings_search.trim()),
                            theme::regular(14.0),
                            palette.secondary,
                        );
                    }
                },
            );
            ui.add_space(TOP_MARGIN);
        });
}

/// Widest the settings column grows.
const COLUMN_WIDTH: f32 = grid::COLUMN_WIDTH;
/// Least space beside the settings column.
const SIDE_MARGIN: f32 = 32.0;
/// Space above and below the settings column.
const TOP_MARGIN: f32 = 24.0;
/// What the title row needs beside the caption buttons Solmu draws: Back
/// and the title.
const TITLE_MIN_CONTENT: f32 = 220.0;

/// Where the settings column was laid out, for layout tests.
pub fn column_id() -> egui::Id {
    egui::Id::new("settings-column")
}

/// The search field above the settings.
fn search(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let mut text = app.settings_search.clone();
    let response = widgets::search_field_sized(
        ui,
        &palette,
        egui::Id::new(SEARCH_ID),
        &mut text,
        &crate::i18n::gettext(app.locale, "Search settings"),
        ui.available_width(),
        56.0,
        10.0,
    );
    if text != app.settings_search {
        app.actions.push(Action::SearchSettings(text));
    }
    if app.focus_settings_search {
        app.focus_settings_search = false;
        response.request_focus();
        response.scroll_to_me(Some(Align::Min));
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

/// Every settings section, in page order, with the rows this setup offers.
fn sections(app: &App) -> Vec<Section> {
    let locale = app.locale;
    let palette = app.palette;

    let mut beeper = Section::new("Beeper view".into());
    beeper.toggle("Incognito mode", "Keep chats unread on automatic open/focus and suppress typing. Explicit Mark read still works.", |s| &mut s.beeper.incognito);
    beeper.toggle("Compact chat list", "Use smaller chat rows.", |s| {
        &mut s.beeper.compact_list
    });
    beeper.toggle(
        "Show message previews",
        "Show latest message text beneath each chat.",
        |s| &mut s.beeper.show_previews,
    );
    beeper.toggle(
        "Show unread message counts",
        "Off keeps an unread dot without the number.",
        |s| &mut s.beeper.show_unread_counts,
    );
    beeper.toggle(
        "Show network and account labels",
        "Full identity remains available in the conversation header.",
        |s| &mut s.beeper.show_network_labels,
    );
    beeper.toggle(
        "Notify for focused chat",
        "Allow desktop notifications even while reading the chat.",
        |s| &mut s.beeper.notify_focused_chat,
    );
    beeper.toggle("Notify for group messages", "Off suppresses ordinary group notifications. Mentions and replies to you can still notify.", |s| &mut s.beeper.notify_group_messages);
    beeper.toggle("Debug mode", "Show action results and failures above the chat list. Failures are always written to the log.", |s| &mut s.beeper.debug_mode);
    let mut accounts = Section::new(translated(locale, "Accounts"));
    accounts.block(
        vec!["Accounts".into(), "Inbox".into(), "Notifications".into()],
        accounts_table,
    );
    let mut local_ai = Section::new(translated(locale, "Local AI translation"));
    local_ai.block(
        vec![
            "Local AI".into(),
            "Translate locally".into(),
            "llama.cpp".into(),
        ],
        local_ai_settings,
    );
    let mut local_try = Section::new(translated(locale, "Try it"));
    local_try.block(
        vec!["Local AI".into(), "Translate locally".into()],
        local_ai_try,
    );
    // Voice-note transcription is not Beeper-specific: every mode that
    // can play a voice note must reach these controls, so the section is
    // always listed, unlike the Beeper-only one above.
    let mut media_tools = Section::new(translated(locale, "Media tools"));
    media_tools.block(
        vec![
            "ffmpeg".into(),
            "ffprobe".into(),
            "Transcription".into(),
            "Media tools".into(),
        ],
        |ui, app| super::media_tools::show(app, ui),
    );
    let mut transcription = Section::new(translated(locale, "Voice notes"));
    transcription.block(
        vec![
            "Transcription".into(),
            "Voice notes".into(),
            "Wyoming".into(),
            "Whisper".into(),
        ],
        voice_settings,
    );

    let mut appearance = Section::new(translated(locale, "Appearance"));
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
    appearance.row(translated(locale, "Theme"), detail, theme_picker);
    appearance.row(translated(locale, "Themes"), "", |ui, app| {
        if ui
            .button(crate::i18n::gettext(app.locale, "How to"))
            .clicked()
        {
            app.actions.push(Action::OpenUrl(THEMES_GUIDE.to_owned()));
        }
        if ui
            .button(crate::i18n::gettext(app.locale, "Open folder"))
            .clicked()
        {
            app.actions.push(Action::OpenThemesFolder);
        }
    });
    appearance.block(
        vec!["Accounts".into(), "Chat background".into()],
        account_backgrounds,
    );
    appearance.row(
        translated(locale, "Font"),
        translated(
            locale,
            "System is your desktop's interface font. Inter looks the same on every computer.",
        ),
        font_picker,
    );
    appearance.row(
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
    appearance.row(
        translated(locale, "Zoom"),
        keyed(translated(
            locale,
            "Ctrl+Plus and Ctrl+Minus work anywhere, and Ctrl+0 resets it.",
        )),
        move |ui, app| {
            if ui.button(crate::i18n::gettext(locale, "Larger")).clicked() {
                app.actions.push(Action::ZoomBy(0.1));
            }
            theme::text(
                ui,
                format!("{:.0}%", app.settings.zoom * 100.0),
                theme::medium(14.0),
                palette.text,
            );
            if ui.button(crate::i18n::gettext(locale, "Smaller")).clicked() {
                app.actions.push(Action::ZoomBy(-0.1));
            }
        },
    );
    appearance.row(
        translated(locale, "Reduce motion"),
        translated(locale, "Show bubble size changes instantly."),
        |ui, app| {
            let mut value = app.settings.reduce_motion;
            let response = widgets::switch(ui, &app.palette, &mut value);
            theme::reveal_focus(&response);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    ui.is_enabled(),
                    value,
                    &*crate::i18n::gettext(app.locale, "Reduce motion"),
                )
            });
            if response.changed() {
                app.settings.reduce_motion = value;
                app.actions.push(Action::SettingsChanged);
            }
        },
    );
    appearance.row(translated(locale, "Language"), "", language_picker);
    // macOS keeps its own traffic lights over Solmu's headers.
    if cfg!(any(windows, target_os = "linux")) {
        appearance.row(
            translated(locale, "Custom title bar"),
            translated(
                locale,
                "Draw Solmu's own title bar and window buttons instead of the desktop's.",
            ),
            custom_titlebar_switch,
        );
    }

    let mut quick_reactions = Section::new(translated(locale, "Quick reactions"));
    for slot in 0..Settings::QUICK_REACTION_SLOTS {
        let pinned = app
            .settings
            .pinned_reactions
            .get(slot)
            .is_some_and(|emoji| emojis::get(emoji).is_some());
        quick_reactions.row(
            format!("Quick reaction {}", slot + 1),
            if pinned {
                translated(locale, "Pinned")
            } else {
                translated(locale, "Automatic, from your most-used reactions")
            },
            move |ui, app| quick_reaction_slot(ui, app, slot),
        );
    }

    let mut chats = Section::new(translated(locale, "Chats"));
    chats.toggle(
        "Show queue counts",
        "Count chats in All, Unread, Reply later and Read later, within the current search and filters. Linked people count once.",
        |s| &mut s.beeper.show_queue_counts,
    );
    chats.toggle(
        translated(locale, "Enter sends"),
        keyed(translated(locale, "When off, Ctrl+Enter sends.")),
        |settings| &mut settings.enter_sends,
    );
    chats.toggle(
        translated(locale, "Proofreading"),
        proofreading_description(locale, app.proofread.installed()),
        |settings| &mut settings.proofreading,
    );
    chats.account_toggle(
        translated(locale, "Download files automatically"),
        translated(
            locale,
            "Incoming images up to 64 MiB download as soon as received. Other files download as they come into view.",
        ),
        |settings| &mut settings.auto_download,
    );
    chats.account_toggle(
        translated(locale, "Fetch older history"),
        translated(
            locale,
            "Asks your phone in the background for older messages in the open, pinned and ten most recent chats.",
        ),
        |settings| &mut settings.history_prefetch,
    );
    // macOS has no public API to pause other apps' media.
    if crate::media_pause::SUPPORTED {
        chats.toggle(
            translated(locale, "Pause other media while recording or playing"),
            translated(locale, "Music and videos in other apps resume afterwards."),
            |settings| &mut settings.pause_other_media,
        );
    }
    chats.row(
        translated(locale, "Keep chats archived"),
        translated(
            locale,
            "When off, a new message brings an archived chat back to the list.",
        ),
        move |ui, app| {
            let mut keep = app.settings.keep_chats_archived;
            let response = widgets::switch(ui, &palette, &mut keep);
            theme::reveal_focus(&response);
            let label = crate::i18n::gettext(app.locale, "Keep chats archived");
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    ui.is_enabled(),
                    keep,
                    label.as_ref(),
                )
            });
            if response.changed() {
                app.actions.push(Action::SetKeepChatsArchived(keep));
            }
        },
    );
    chats.row(
        translated(locale, "Locked chats code"),
        translated(
            locale,
            "Opens the Locked tab on this computer. It hides chats, it does not encrypt them.",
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
                    .desired_width(grid::TEXT_WIDTH.min(ui.available_width()))
                    .hint_text(crate::i18n::gettext(app.locale, "Secret code"))
                    .password(true),
            );
            if response.changed() {
                let trimmed = code.trim().to_owned();
                app.actions.push(Action::SetChatLockCode(Some(trimmed)));
            }
            if app.settings.chat_lock_code_hash.is_some()
                && ui
                    .small_button(crate::i18n::gettext(app.locale, "Clear"))
                    .clicked()
            {
                code.clear();
                app.actions.push(Action::SetChatLockCode(None));
            }
            ui.data_mut(|data| data.insert_temp(code_id, code));
        },
    );

    let mut notifications = Section::new(translated(locale, "Notifications"));
    notifications.account_toggle(
        translated(locale, "Desktop notifications"),
        translated(
            locale,
            "For chats you are not looking at. Muted chats stay quiet.",
        ),
        |settings| &mut settings.notifications,
    );
    if app.account().settings.notifications {
        let (title, description) = sound_text(locale, false);
        notifications.toggle(
            translated(locale, "Show message content in notifications"),
            translated(locale, "When off, they say only “New message”."),
            |settings| &mut settings.notification_content,
        );
        notifications.row(title, description, |ui, app| sound_control(ui, app, false));
        notifications.row(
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
                    .width(200.0_f32.min(ui.available_width()))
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
        notifications.toggle(
            translated(locale, "Play sounds for group messages"),
            translated(
                locale,
                "When off, only mentions and replies to you make a sound.",
            ),
            |settings| &mut settings.group_sounds,
        );
        let (title, description) = sound_text(locale, true);
        notifications.row(title, description, |ui, app| sound_control(ui, app, true));
    }

    let mut privacy = Section::new(translated(locale, "Privacy"));
    let receipts_note = if app.account_receipts_off {
        translated(locale, "Off for your account, so only groups get them.")
    } else {
        translated(locale, "Let people see when you read their messages.")
    };
    privacy.account_toggle(
        translated(locale, "Send read receipts"),
        receipts_note,
        |settings| &mut settings.send_read_receipts,
    );
    privacy.account_toggle(
        translated(locale, "Show when you are typing"),
        "",
        |settings| &mut settings.send_typing,
    );
    privacy.toggle(
        translated(locale, "Automatically fetch link previews"),
        translated(locale, "Off by default. Visible links contact websites directly, sharing your IP address and the requested URL. No proxy is used."),
        |settings| &mut settings.auto_link_previews,
    );
    privacy.toggle(
        translated(locale, "Remove tracking parameters when opening, copying and fetching links"),
        translated(locale, "Off by default. Removes known tracking keys, keeps recognized signed URLs, and never changes messages. Some links may still need their original parameters."),
        |settings| &mut settings.remove_link_tracking,
    );
    privacy.row(translated(locale, "Cached link previews"), translated(locale, "Kept in memory on this device only, until Solmu closes. Clearing also cancels pending requests."), move |ui, app| {
        if ui.button(crate::i18n::gettext(locale, "Clear cached previews")).clicked() {
            app.actions.push(Action::ClearLinkPreviews);
        }
    });
    app_lock_rows(app, &mut privacy);
    // The account values live on the phone: they are shown once fetched and
    // edited only while connected with a fresh snapshot.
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
        privacy.block(Vec::new(), move |ui, _app| {
            widgets::rich_text(ui, &note, theme::regular(13.0), palette.secondary);
            ui.add_space(8.0);
        });
    }
    for kind in PrivacyKind::ALL {
        let Some(current) = app.account_privacy.get(kind) else {
            continue;
        };
        let title = Text {
            shown: kind.label(locale),
            source: kind.label(Locale::English),
        };
        let mut description = Text {
            shown: kind.hint(locale),
            source: kind.hint(Locale::English),
        };
        // The people an Except list leaves out are chosen on the phone.
        if current == PrivacyChoice::Except {
            let note = translated(locale, "Change who is excluded on your phone.");
            let join = |hint: &str, note: &str| {
                if hint.is_empty() {
                    note.to_owned()
                } else {
                    format!("{hint} {note}")
                }
            };
            description = Text {
                shown: join(&description.shown, &note.shown).into(),
                source: join(&description.source, &note.source).into(),
            };
        }
        privacy.row(title, description, move |ui, app| {
            ui.add_enabled_ui(editable, |ui| privacy_control(ui, app, kind));
        });
    }

    let mut system = Section::new(translated(locale, "System"));
    system.toggle(
        translated(locale, "Keep running when the window closes"),
        keyed(translated(locale, "Quit from the tray or with Ctrl+Q.")),
        |settings| &mut settings.keep_running_in_background,
    );
    if app.start_with_system.is_some() {
        system.row(
            translated(locale, "Start at login"),
            translated(locale, "Starts in the tray, without a window."),
            move |ui, app| {
                let Some(mut enabled) = app.start_with_system else {
                    return;
                };
                let response = widgets::switch(ui, &palette, &mut enabled);
                theme::reveal_focus(&response);
                let label = crate::i18n::gettext(app.locale, "Start at login");
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        ui.is_enabled(),
                        enabled,
                        label.as_ref(),
                    )
                });
                if response.changed() {
                    app.actions.push(Action::SetStartWithSystem(enabled));
                }
            },
        );
    }
    system.toggle(
        translated(locale, "Check for updates"),
        translated(
            locale,
            "Asks GitHub once a day, sending only the Solmu version.",
        ),
        |settings| &mut settings.check_for_updates,
    );
    system.toggle(
        translated(locale, "Download updates automatically"),
        translated(
            locale,
            "You still choose when to restart. Package managers and Flatpak update Solmu themselves.",
        ),
        |settings| &mut settings.download_updates_automatically,
    );
    if crate::biometrics::supported() {
        system.row(
            translated(locale, "Allow App Nap"),
            translated(
                locale,
                "Saves battery by letting macOS pause Solmu even while its window is open. While off, Solmu stays awake only while a window is shown; hidden or minimized, macOS may pause it and new messages can arrive late.",
            ),
            move |ui, app| {
                let mut allow = app.settings.allow_app_nap;
                let response = widgets::switch(ui, &palette, &mut allow);
                theme::reveal_focus(&response);
                let label = crate::i18n::gettext(app.locale, "Allow App Nap");
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        ui.is_enabled(),
                        allow,
                        label.as_ref(),
                    )
                });
                if response.changed() {
                    app.actions.push(Action::SetAllowAppNap(allow));
                }
            },
        );
    }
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
            "For WhatsApp, media, and updates. Empty uses ALL_PROXY or HTTPS_PROXY.",
        ),
    };
    system.row(translated(locale, "Proxy"), description, move |ui, app| {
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
    system.row(
        translated(locale, "GIPHY API key"),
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

    let mut account_section = Section::new(translated(locale, "Account"));
    account_section.block(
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

    let mut files = Section::new(translated(locale, "Files"));
    // The account on screen: each number keeps its own archive and media.
    let state = app.account().dirs.state.clone();
    let archive_description = crate::i18n::gettext(
        locale,
        "Message history stays in Beeper. Local app data includes settings and encrypted drafts.",
    )
    .into_owned();
    let open_folder = crate::i18n::gettext(locale, "Open folder");
    files.row(translated(locale, "Local app data"), archive_description, {
        let open_folder = open_folder.clone();
        move |ui, app| {
            if theme::soft_button(ui, &palette, Some(Icon::ExternalLink), &open_folder, false)
                .clicked()
            {
                app.actions.push(Action::OpenFolder(state));
            }
        }
    });
    let custom = app.settings.download_folder.clone();
    let media = custom
        .clone()
        .unwrap_or_else(|| app.account().dirs.media_cache_dir());
    files.row(
        translated(
            locale,
            if custom.is_none() {
                "Media cache (default download location)"
            } else {
                "Downloads"
            },
        ),
        media.display().to_string(),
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
        },
    );
    files.block(
        vec![
            translated(locale, "Storage used"),
            "Disposable".into(),
            "Cache limit".into(),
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
    let log = app.dirs.log_file();
    files.row(
        translated(locale, "Log"),
        log.display().to_string(),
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

    let mut about_section = Section::new(translated(locale, "About"));
    about_section.block(
        vec![
            "Solmu".into(),
            translated(locale, "Keyboard shortcuts"),
            translated(locale, "Source code"),
            "whatsapp-rust".into(),
        ],
        |ui, app| about(app, ui),
    );

    let mut sections = vec![
        appearance,
        chats,
        quick_reactions,
        media_tools,
        transcription,
        notifications,
        privacy,
        system,
        account_section,
        files,
        about_section,
    ];
    // Live sessions always offer Beeper settings. Offline demos only show
    // them when their seeded account inventory makes them meaningful.
    if !app.backend.is_offline() || !app.beeper_accounts.is_empty() {
        sections.insert(0, local_try);
        sections.insert(0, local_ai);
        sections.insert(0, accounts);
        sections.insert(0, beeper);
    }
    sections
}

fn accounts_table(ui: &mut egui::Ui, app: &mut App) {
    use crate::i18n::gettext;
    let locale = app.locale;
    let palette = app.palette;
    let accounts = beeper_account_rows(app);
    if accounts.is_empty() {
        ui.label(gettext(locale, "Waiting for account inventory."));
        return;
    }
    egui::ScrollArea::horizontal()
        .id_salt("preferences-account-table")
        .show(ui, |ui| {
            // Preserve readable identity and headers. Narrow settings panes
            // scroll this table rather than shrinking names to three letters.
            ui.set_min_width(700.0);
            egui::Grid::new("preferences-accounts")
                .spacing(vec2(12.0, 12.0))
                .min_row_height(44.0)
                .show(ui, |ui| {
                    for title in [
                        gettext(locale, "Account"),
                        gettext(locale, "Notify"),
                        gettext(locale, "Previews"),
                        gettext(locale, "Inbox"),
                        gettext(locale, "Sound"),
                        gettext(locale, "Theme"),
                    ] {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title)
                                    .font(theme::regular(12.0))
                                    .color(palette.secondary),
                            )
                            .extend(),
                        );
                    }
                    ui.end_row();
                    for (id, (label, raw_id, origin, status)) in accounts {
                        let identity = ui
                            .add_sized(
                                vec2(180.0, 44.0),
                                egui::Label::new(
                                    egui::RichText::new(&label)
                                        .font(theme::medium(14.0))
                                        .color(palette.text),
                                )
                                .wrap(),
                            )
                            .on_hover_text(format!("{raw_id}\n{origin}\n{status}"));
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                beeper_account_widget_id(&id, "Account identity"),
                                identity.rect,
                            )
                        });
                        let settings = app.settings.beeper.accounts.entry(id.clone()).or_default();
                        let before = settings.clone();
                        ui.push_id(("notifications", &id), |ui| {
                            widgets::switch(ui, &palette, &mut settings.notifications)
                        });
                        ui.push_id(("previews", &id), |ui| {
                            widgets::switch(ui, &palette, &mut settings.previews)
                        });
                        egui::ComboBox::from_id_salt(("inbox", &id))
                            .width(96.0)
                            .selected_text(match settings.inbox {
                                crate::settings::BeeperInbox::All => {
                                    gettext(locale, "All messages")
                                }
                                crate::settings::BeeperInbox::Unread => {
                                    gettext(locale, "Unread messages")
                                }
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
                                        gettext(
                                            locale,
                                            "Hidden from Inbox (search still finds chats)",
                                        ),
                                    ),
                                ] {
                                    ui.selectable_value(&mut settings.inbox, value, text);
                                }
                            });
                        egui::ComboBox::from_id_salt(("sound", &id))
                            .width(96.0)
                            .selected_text(match &settings.sound {
                                None => gettext(locale, "Global"),
                                Some(crate::settings::NotificationSound::None) => {
                                    gettext(locale, "Silent")
                                }
                                Some(crate::settings::NotificationSound::Receive) => {
                                    gettext(locale, "Pidgin")
                                }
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
                        let combo = egui::ComboBox::from_id_salt(("theme", &id))
                            .width(96.0)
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
                                    let item = ui.selectable_value(
                                        &mut settings.theme,
                                        Some(choice),
                                        choice.label(),
                                    );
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
                        if before != *settings {
                            app.actions.push(Action::SettingsChanged);
                        }
                        ui.end_row();
                    }
                });
        });
}

fn account_backgrounds(ui: &mut egui::Ui, app: &mut App) {
    for (id, (label, _, _, _)) in beeper_account_rows(app) {
        let locale = app.locale;
        let palette = app.palette;
        let dark = palette.dark;
        widgets::setting_row(
            ui,
            &palette,
            &label,
            &crate::i18n::gettext(locale, "Chat background"),
            |ui| {
                let settings = app.settings.beeper.accounts.entry(id.clone()).or_default();
                let pick = if dark {
                    &mut settings.dark_background
                } else {
                    &mut settings.background
                };
                let before = *pick;
                egui::ComboBox::from_id_salt(("account-background", &id))
                    .width(grid::MENU_WIDTH.min(ui.available_width()))
                    .selected_text(
                        (*pick)
                            .map(|color| wallpaper_label(locale, color))
                            .unwrap_or_else(|| {
                                crate::i18n::gettext(locale, "Follow global setting").into_owned()
                            }),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            pick,
                            None,
                            crate::i18n::gettext(locale, "Follow global setting"),
                        );
                        for color in WallpaperColor::choices(dark).iter().copied() {
                            ui.selectable_value(pick, Some(color), wallpaper_label(locale, color));
                        }
                    });
                if before != *pick {
                    app.actions.push(Action::SettingsChanged);
                }
            },
        );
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
    widgets::setting_row(
        ui,
        &palette,
        &gettext(locale, "Allow private LAN address"),
        &gettext(locale, "Selected text leaves this computer."),
        |ui| {
            widgets::switch(ui, &palette, &mut app.settings.beeper.local_ai_allow_lan);
        },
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
    widgets::setting_row(ui, &palette, &gettext(locale, "Transcription"), "", |ui| {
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
                        egui::Button::new(egui::RichText::new(label).font(theme::regular(12.0)))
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
    });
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
        &gettext(locale, "Language"),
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
fn app_lock_rows(app: &App, privacy: &mut Section) {
    use crate::app_lock::FormMode;
    let locale = app.locale;
    let palette = app.palette;
    let enabled = app.settings.app_lock_hash.is_some();
    privacy.row(
        translated(locale, "App lock"),
        translated(
            locale,
            "Asks for a password at start and after a while unused. It keeps people using this computer out of your chats and encrypts nothing more. A forgotten password means unlinking.",
        ),
        move |ui, app| {
            use crate::i18n::gettext;
            // The row lays its controls out from the right.
            let modes = if enabled {
                vec![
                    (FormMode::TurnOff, gettext(app.locale, "Turn off…")),
                    (FormMode::Change, gettext(app.locale, "Change password…")),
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
        privacy.block(
            vec![
                translated(locale, "App lock"),
                translated(locale, "Lock after"),
            ],
            app_lock_form,
        );
    }
    if enabled {
        privacy.row(
            translated(locale, "Lock after"),
            keyed(translated(
                locale,
                "Time without using Solmu, also counted while it is in the tray. Ctrl+Alt+Shift+L locks it at once.",
            )),
            move |ui, app| {
                let selected = app.settings.app_lock_after;
                let response = egui::ComboBox::from_id_salt("app_lock_after")
                    .selected_text(selected.label(app.locale))
                    .width(200.0_f32.min(ui.available_width()))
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
            privacy.row(
                translated(locale, "Unlock with Touch ID"),
                translated(
                    locale,
                    "After the next password unlock, Touch ID can unlock for you. Turning this off or changing the password forgets the saved password.",
                ),
                move |ui, app| {
                    let mut on = app.settings.app_lock_touch_id;
                    let response = widgets::switch(ui, &palette, &mut on);
                    theme::reveal_focus(&response);
                    let label = crate::i18n::gettext(app.locale, "Unlock with Touch ID");
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Checkbox,
                            ui.is_enabled(),
                            on,
                            label.as_ref(),
                        )
                    });
                    if response.changed() {
                        app.actions.push(Action::SetAppLockTouchId(on));
                    }
                },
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
    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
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

/// One quick-reaction slot: choose or change its emoji, free it, move it.
fn quick_reaction_slot(ui: &mut egui::Ui, app: &mut App, slot: usize) {
    let palette = app.palette;
    let locale = app.locale;
    let pinned = app
        .settings
        .pinned_reactions
        .get(slot)
        .filter(|emoji| emojis::get(emoji).is_some())
        .cloned();
    ui.horizontal(|ui| {
        let choose_label = crate::i18n::gettext(locale, "Choose emoji").into_owned();
        let choose = match &pinned {
            Some(emoji) => {
                let response = ui.add(egui::Button::new(" ").min_size(vec2(116.0, 32.0)));
                let line = widgets::line(ui, emoji, theme::regular(20.0), palette.text, 40.0, 1);
                if ui.is_rect_visible(response.rect) {
                    line.paint(
                        ui,
                        pos2(
                            response.rect.center().x - line.size().x / 2.0,
                            response.rect.center().y - line.size().y / 2.0,
                        ),
                        palette.text,
                    );
                }
                response
            }
            None => ui.add(egui::Button::new(choose_label.as_str()).min_size(vec2(116.0, 32.0))),
        };
        choose.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, choose_label.as_str())
        });
        theme::reveal_focus(&choose);
        egui::Popup::menu(&choose)
            .width(320.0)
            .frame(widgets::menu_frame(&palette))
            .show(|ui| quick_reaction_choices(ui, app, &palette, slot));
        let unpin = pinned.is_some() && ui.button(crate::i18n::gettext(locale, "Unpin")).clicked();
        if unpin {
            app.actions.push(Action::SetQuickReaction {
                slot,
                emoji: String::new(),
            });
        }
        for (down, arrow) in [(false, "\u{2191}"), (true, "\u{2193}")] {
            let enabled = if down {
                slot + 1 < Settings::QUICK_REACTION_SLOTS
            } else {
                slot > 0
            };
            let response =
                ui.add_enabled(enabled, egui::Button::new(arrow).min_size(vec2(32.0, 32.0)));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    enabled,
                    if down { "Move down" } else { "Move up" },
                )
            });
            if response.clicked() {
                app.actions.push(Action::MoveQuickReaction { slot, down });
            }
        }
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
    ui.horizontal(|ui| {
        theme::text(
            ui,
            crate::i18n::gettext(locale, "Storage used"),
            theme::medium(14.0),
            palette.text,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
            // A reading that never arrived shows no size rather than zero.
            if measured {
                theme::text(
                    ui,
                    crate::util::bytes(total),
                    theme::semibold(14.0),
                    palette.text,
                );
            }
        });
    });
    ui.add_space(2.0);
    if !measured {
        return;
    }
    ui.add_space(8.0);
    // Other only shows when there is something in it.
    for (label, count, bytes, always) in [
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
    ] {
        if always || count > 0 {
            storage_bar_row(ui, &palette, &label, count, bytes, total);
        }
    }
}

/// One labelled bar: the kind, how many files and how much they weigh, and
/// the share of the total they take.
fn storage_bar_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    count: u64,
    bytes: u64,
    total: u64,
) {
    ui.horizontal(|ui| {
        theme::text(ui, label, theme::medium(14.0), palette.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::text(
                ui,
                format!("{count} · {}", crate::util::bytes(bytes)),
                theme::regular(13.0),
                palette.secondary,
            );
        });
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, rect.height() / 2.0, palette.outline);
        let width = crate::model::StorageStats::bar_width(bytes, total, rect.width());
        if width > 0.5 {
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, vec2(width, rect.height())),
                rect.height() / 2.0,
                palette.accent,
            );
        }
    }
    ui.add_space(8.0);
}

/// A titled group of settings on a rounded card.
fn section(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(24.0);
    theme::text(ui, title, theme::bold(18.0), palette.text);
    ui.add_space(8.0);
    Frame::new()
        .fill(theme::blend(palette.panel, palette.surface, 0.5))
        .stroke(Stroke::new(1.0, palette.outline))
        .corner_radius(CornerRadius::same(theme::RADIUS + 2))
        // Every row ends with its own gap, so the bottom margin is smaller.
        .inner_margin(Margin {
            left: 20,
            right: 20,
            top: 4,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            grid::begin_card(ui);
            add_contents(ui);
        });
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

/// The version, links to more about Solmu, and who made it.
fn about(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    widgets::setting_row(ui, &palette, "Solmu", crate::version::display(), |ui| {
        if let Some(update) = &app.update {
            let label = crate::i18n::gettext(locale, "Update to {version}")
                .replace("{version}", &update.version);
            if ui.button(label).clicked() {
                app.actions.push(Action::ShowUpdate);
            }
        }
    });
    widgets::setting_row(
        ui,
        &palette,
        &crate::i18n::gettext(locale, "Keyboard shortcuts"),
        "",
        |ui| {
            if ui
                .button(crate::i18n::gettext(locale, "Keyboard shortcuts"))
                .clicked()
            {
                app.actions.push(Action::ShowDialog(Dialog::Shortcuts));
            }
        },
    );
    widgets::setting_row(
        ui,
        &palette,
        &crate::i18n::gettext(locale, "Source code"),
        "",
        |ui| {
            if ui
                .button(crate::i18n::gettext(locale, "Source code"))
                .clicked()
            {
                app.actions
                    .push(Action::OpenUrl(env!("CARGO_PKG_REPOSITORY").to_owned()));
            }
            if ui.button("whatsapp-rust").clicked() {
                app.actions.push(Action::OpenUrl(
                    "https://github.com/oxidezap/whatsapp-rust".to_owned(),
                ));
            }
        },
    );
    widgets::setting_row(ui, &palette, "ZapFast", "", |ui| {
        if widgets::credit(ui, &palette, locale) {
            app.actions
                .push(Action::OpenUrl(widgets::AUTHOR_URL.to_owned()));
        }
    });
}

/// The Custom title bar switch. Turning it over replaces the window, so it
/// goes through its action rather than straight into the settings.
fn custom_titlebar_switch(ui: &mut egui::Ui, app: &mut App) {
    let palette = app.palette;
    let label = crate::i18n::gettext(app.locale, "Custom title bar");
    let mut value = app.settings.custom_titlebar;
    let response = widgets::switch(ui, &palette, &mut value);
    theme::reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), value, &label)
    });
    if response.changed() {
        app.actions.push(Action::SetCustomTitlebar(value));
    }
}

fn toggle(
    ui: &mut egui::Ui,
    app: &mut App,
    label: &str,
    description: &str,
    field: impl Fn(&mut crate::settings::Settings) -> &mut bool,
) {
    let palette = app.palette;
    let mut value = *field(&mut app.settings);
    let mut changed = false;
    widgets::setting_row(ui, &palette, label, description, |ui| {
        let response = widgets::switch(ui, &palette, &mut value);
        theme::reveal_focus(&response);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), value, label)
        });
        changed = response.changed();
    });
    if changed {
        *field(&mut app.settings) = value;
        app.actions.push(Action::SettingsChanged);
    }
}

fn account_toggle(
    ui: &mut egui::Ui,
    app: &mut App,
    label: &str,
    description: &str,
    field: impl Fn(&mut crate::settings::AccountSettings) -> &mut bool,
) {
    let palette = app.palette;
    let mut value = *field(&mut app.account_mut().settings);
    let mut changed = false;
    widgets::setting_row(ui, &palette, label, description, |ui| {
        let response = widgets::switch(ui, &palette, &mut value);
        theme::reveal_focus(&response);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), value, label)
        });
        changed = response.changed();
    });
    if changed {
        *field(&mut app.account_mut().settings) = value;
        app.account_mut().mark_settings_dirty();
    }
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
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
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

    /// The About section links to shortcuts and source; an About chip inside
    /// it would only reopen the dialog already on screen, so none exists.
    #[test]
    fn the_about_section_does_not_offer_a_second_about_dialog() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        app.attach(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            about(&mut app, ui);
        });
        output.textures_delta.clear();
        let tree = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        let buttons: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == egui::accesskit::Role::Button)
            .filter_map(|(_, node)| node.label().or_else(|| node.value()))
            .collect();
        for expected in ["Keyboard shortcuts", "Source code", "whatsapp-rust"] {
            assert!(buttons.contains(&expected), "missing chip: {expected}");
        }
        assert!(
            !buttons.contains(&"About"),
            "the About section must not open a second About dialog"
        );
    }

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
    fn narrow_account_table_keeps_identity_readable_and_scrolls_controls() {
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
            identity.width() >= 180.0,
            "identity must not collapse into Dis..."
        );
        assert!(identity.height() >= 44.0);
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

    #[test]
    fn quick_reaction_slots_are_searchable_offline() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            Settings::default(),
        );
        let section = sections(&app)
            .into_iter()
            .find(|section| section.title.source == "Quick reactions")
            .unwrap();
        let (_, rows) = section.visible(&Filter::new("quick reaction 6"));
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn queue_count_control_is_searchable_offline_and_changes_only_its_preference() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            Settings::default(),
        );
        let filter = Filter::new("queue");
        let section = sections(&app)
            .into_iter()
            .find(|section| section.title.source == "Chats")
            .unwrap();
        let (_, rows) = section.visible(&filter);
        let (_, control) = rows
            .into_iter()
            .find(|(row, _)| row.title.source == "Show queue counts")
            .expect("searchable offline");
        let Control::Toggle(setting) = control else {
            panic!("queue counts is a preference toggle")
        };
        *setting(&mut app.settings) = false;
        assert!(!app.settings.beeper.show_queue_counts);
        assert!(app.settings.beeper.show_unread_counts);
    }

    fn titles(section: Section, filter: &Filter) -> Vec<String> {
        let (_, rows) = section.visible(filter);
        rows.into_iter()
            .map(|(row, _)| row.title.shown.into_owned())
            .collect()
    }

    fn window(locale: Locale) -> Section {
        let mut window = Section::new(translated(locale, "Notifications"));
        window.toggle("Check for updates", "Ask GitHub once a day.", |settings| {
            &mut settings.check_for_updates
        });
        let (title, description) = sound_text(locale, false);
        window.row(title, description, |_, _| {});
        window.toggle(
            translated(locale, "Play sounds for group messages"),
            "",
            |settings| &mut settings.group_sounds,
        );
        window
    }

    #[test]
    fn an_empty_search_shows_every_row() {
        let filter = Filter::new("  ");
        assert!(filter.is_empty());
        assert_eq!(window(Locale::English).visible(&filter).1.len(), 3);
    }

    #[test]
    fn the_search_matches_titles_and_descriptions_ignoring_case_and_accents() {
        let rows = |query| titles(window(Locale::English), &Filter::new(query));
        assert_eq!(
            rows("SOUND"),
            ["Message sound", "Play sounds for group messages"]
        );
        assert_eq!(rows("github"), ["Check for updates"]);
        assert!(rows("proxy").is_empty(), "an empty section is left out");
        // Ö is a letter of its own, as in Finnish: "TÖNE" finds "Töne" and
        // "tone" does not.
        let german = |query| titles(window(Locale::German), &Filter::new(query));
        assert_eq!(german("TÖNE"), ["Töne für Gruppennachrichten abspielen"]);
        assert!(german("tone").is_empty());
    }

    #[test]
    fn a_translated_setting_is_found_in_english_too() {
        let german = |query| titles(window(Locale::German), &Filter::new(query));
        assert_eq!(german("Nachrichtenton"), ["Nachrichtenton"]);
        assert_eq!(german("message sound"), ["Nachrichtenton"]);
    }

    #[test]
    fn a_matching_section_title_keeps_all_its_rows() {
        let rows = titles(window(Locale::German), &Filter::new("notifications"));
        assert_eq!(rows.len(), 3);
        let rows = titles(window(Locale::German), &Filter::new("benachrichtigungen"));
        assert_eq!(rows.len(), 3);
        let rows = titles(window(Locale::Turkish), &Filter::new("bildirimler"));
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn blocks_are_found_by_their_keywords() {
        let mut account = Section::new(translated(Locale::English, "Account"));
        account.block(
            vec![translated(Locale::English, "Unlink this computer")],
            |_, _| {},
        );
        assert_eq!(account.visible(&Filter::new("unlink")).1.len(), 1);
        let mut account = Section::new(translated(Locale::English, "Account"));
        account.block(Vec::new(), |_, _| {});
        assert!(account.visible(&Filter::new("unlink")).1.is_empty());
    }

    /// Searching the protocol library's name keeps the section whose chip
    /// links it: the keyword list names every chip the section draws.
    #[test]
    fn settings_search_finds_the_protocol_library_chip() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let about = sections(&app)
            .into_iter()
            .find(|section| section.title.shown == "About")
            .expect("About section");
        assert!(
            !about.visible(&Filter::new("whatsapp-rust")).1.is_empty(),
            "searching whatsapp-rust must keep the About section"
        );
    }
}
