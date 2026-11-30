//! Ctrl+K: recent chats without a query; matching chat names first, then
//! chat titles and loaded group-member names when typing.

use egui::{Key, Modifiers, Sense, vec2};

use super::{theme, widgets};
use crate::app::App;
use crate::model::{Action, ChatId};

/// One rendered row: a recent chat.
pub struct SwitcherEntry {
    pub title: String,
    pub detail: String,
    pub id: ChatId,
    pub current: bool,
}

/// The recent chats matching a query, most recent last. Pure over app
/// state, so the matching is testable without a frame.
///
/// Tabs whose chat is not loaded (or is gone) and locked chats outside
/// the unlocked folder stay out: they cannot be opened from here either.
pub fn entries(app: &App, query: &str) -> Vec<SwitcherEntry> {
    let needle = crate::util::search_key(query.trim());
    let mut out = Vec::new();
    let all: Vec<_> = app
        .chats
        .iter()
        .filter(|chat| !chat.locked)
        .map(|chat| chat.id.clone())
        .collect();
    let ids = if needle.is_empty() {
        &app.open_tabs
    } else {
        &all
    };
    for id in ids {
        let Some(chat) = app.chat(id) else {
            continue;
        };
        if chat.locked && !app.locked_folder_open() {
            continue;
        }
        let title = app.chat_title(chat);
        if !needle.is_empty() && !keyword_match(&app.chat_search_names(chat), &needle) {
            continue;
        }
        let current = app.open_chat.as_ref() == Some(id);
        let network = chat.network.clone().unwrap_or_default();
        let detail = if current {
            let current = crate::i18n::gettext(app.locale, "current");
            if network.is_empty() {
                current.into_owned()
            } else {
                format!("{network} · {current}")
            }
        } else {
            network
        };
        out.push(SwitcherEntry {
            title,
            detail,
            id: id.clone(),
            current,
        });
    }
    out
}

/// Literal/word-subsequence matches rank ahead of typo-tolerant subsequences.
fn keyword_match(text: &str, query: &str) -> bool {
    let text = crate::util::search_key(text);
    query.split_whitespace().all(|word| {
        if text.contains(word) {
            return true;
        }
        // Short fuzzy keys are too broad; require at least three characters.
        if word.chars().count() < 3 {
            return false;
        }
        text.split(|character: char| !character.is_alphanumeric())
            .any(|candidate| {
                let mut chars = word.chars();
                let mut next = chars.next();
                for character in candidate.chars() {
                    if next == Some(character) {
                        next = chars.next();
                    }
                    if next.is_none() {
                        return true;
                    }
                }
                false
            })
    })
}

/// Where the highlight starts: the chat after the current one, wrapping,
/// so Enter alone alternates the two most recent chats. Falls back to the
/// first row when the current chat is not in the list.
pub fn default_selected(app: &App, entries: &[SwitcherEntry]) -> usize {
    if entries.is_empty() {
        return 0;
    }
    let Some(current) = &app.open_chat else {
        return 0;
    };
    let Some(pos) = app.open_tabs.iter().position(|tab| tab == current) else {
        return 0;
    };
    if app.open_tabs.len() < 2 {
        return 0;
    }
    let next = (pos + 1) % app.open_tabs.len();
    entries
        .iter()
        .position(|entry| entry.id == app.open_tabs[next])
        .unwrap_or(0)
}

/// Opens the row's chat and closes the switcher.
fn execute(app: &mut App, id: &ChatId) {
    app.actions.push(Action::OpenChat(id.clone()));
    app.actions.push(Action::CloseDialog);
}

/// Renders the switcher dialog.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let entries = entries(app, &app.jump_query);
    let count = entries.len();
    if count == 0 {
        app.jump_selected = 0;
    } else if app.jump_selected >= count {
        app.jump_selected = count - 1;
    }

    // Consume navigation before the query field can move its caret.
    let down = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));
    let up = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp));
    let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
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
    if down && count > 0 {
        app.jump_selected = (app.jump_selected + 1) % count;
    }
    if up && count > 0 {
        app.jump_selected = (app.jump_selected + count - 1) % count;
    }
    let chosen = if let Some(index) = position.filter(|index| *index < count) {
        app.jump_selected = index;
        Some(entries[index].id.clone())
    } else if enter && app.jump_selected < entries.len() {
        Some(entries[app.jump_selected].id.clone())
    } else {
        None
    };
    let width = ui.available_width();
    let hint = crate::i18n::gettext(app.locale, "Chat names");
    let search = widgets::search_field(
        ui,
        &palette,
        egui::Id::new("jump-to-chat-query"),
        &mut app.jump_query,
        &hint,
        width,
    );
    if ui.memory(|memory| memory.focused().is_none()) {
        search.request_focus();
    }
    if search.changed() {
        app.jump_selected = 0;
    }

    ui.add_space(6.0);
    if count == 0 {
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "No open chats match"),
            theme::regular(13.0),
            palette.secondary,
        );
        return;
    }
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt("jump-to-chat-rows")
        .max_height((ui.ctx().content_rect().height() - 280.0).clamp(120.0, 380.0))
        .min_scrolled_height((ui.ctx().content_rect().height() - 280.0).clamp(120.0, 380.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                if index == app.jump_selected || response.hovered() {
                    widgets::row_highlight(ui, &palette, rect, palette.surface_active);
                }
                if index == app.jump_selected && (up || down) {
                    response.scroll_to_me(Some(egui::Align::Center));
                }
                if response.hovered() {
                    app.jump_selected = index;
                }
                if let Some(network) = app.chat(&entry.id).and_then(|chat| chat.network.as_deref())
                {
                    let mark = egui::Rect::from_center_size(
                        rect.left_center() + vec2(20.0, 0.0),
                        vec2(20.0, 20.0),
                    );
                    theme::paint_network_mark(
                        ui,
                        theme::network_icon(network),
                        mark,
                        19.0,
                        theme::network_tint(network).unwrap_or(palette.secondary),
                    );
                }
                ui.painter().text(
                    rect.left_center() + vec2(40.0, -8.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.title,
                    theme::regular(14.0),
                    palette.text,
                );
                ui.painter().text(
                    rect.left_center() + vec2(40.0, 9.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.detail,
                    theme::regular(11.0),
                    palette.secondary,
                );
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
                            rect.right() - 10.0 - (text.size().x + 10.0) / 2.0,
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
                        index == app.jump_selected,
                        format!("{}, {}", entry.title, entry.detail),
                    )
                });
                if response.clicked() {
                    clicked = Some(entry.id.clone());
                }
            }
        });
    if let Some(id) = clicked.or(chosen) {
        execute(app, &id);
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

    fn chat(app: &mut App, id: &str, title: &str, network: &str) {
        let mut chat = crate::model::Chat::new(id.to_string(), title.to_string());
        chat.network = Some(network.to_string());
        app.chats.push(chat);
        app.open_tabs.push(id.to_string());
    }

    #[test]
    fn group_member_names_match_switcher_global_search_and_palette_without_renaming() {
        let (_root, mut app) = app();
        let mut group = crate::model::Chat::new("weekend@g.us".into(), "Weekend plans".into());
        group.participants = vec!["hanna@lid".into(), "lauri@lid".into()];
        group
            .participant_names
            .insert("hanna@lid".into(), "Hanna Mäkinen".into());
        group
            .participant_names
            .insert("lauri@lid".into(), "Lauri Ojanen".into());
        app.chats.push(group);
        let matches = entries(&app, "lauri ojanen");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].title, "Weekend plans");
        app.search = "Hanna Mäkinen".into();
        app.global_search = true;
        assert!(
            app.visible_chats()
                .iter()
                .any(|chat| chat.id == "weekend@g.us")
        );
        assert!(super::super::palette::entries(&app,"Lauri Ojanen").iter().any(|entry|matches!(&entry.row,super::super::palette::PaletteRow::Chat(id) if id=="weekend@g.us")));
        app.chats[0].locked = true;
        assert!(entries(&app, "lauri").is_empty());
        assert!(
            !super::super::palette::entries(&app, "lauri")
                .iter()
                .any(|entry| matches!(&entry.row, super::super::palette::PaletteRow::Chat(_)))
        );
    }

    #[test]
    fn fuzzy_keywords_and_never_opened_chat_names_are_searchable() {
        assert!(keyword_match("Tai kissa kotona", "kssa kot"));
        assert!(!keyword_match("Tai kissa kotona", "koira"));
        let (_root, mut app) = app();
        app.chats.push(crate::model::Chat::new(
            "new@example".into(),
            "Never opened".into(),
        ));
        assert!(entries(&app, "").is_empty());
        assert_eq!(entries(&app, "never")[0].id, "new@example");
    }

    #[test]
    fn fuzzy_keywords_do_not_span_unrelated_words() {
        assert!(keyword_match("Let's have coffee", "cofe"));
        assert!(!keyword_match(
            "check out our vision and values for healthy collaboration",
            "cofe"
        ));
    }

    #[test]
    fn message_only_matches_do_not_enter_the_name_switcher() {
        let (_root, mut app) = app();
        chat(&mut app, "public", "Ada", "WhatsApp");
        let mut message = crate::archive::tests::message("public", "hit", 1000, false);
        message.content = crate::model::Content::text("coffee");
        app.jump_hits.push(message);
        assert!(entries(&app, "coffee").is_empty());
    }

    #[test]
    fn entries_list_recents_in_open_order_only() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        chat(&mut app, "2@example", "Boris", "IRC");
        // A chat that is not open stays out.
        app.chats
            .push(crate::model::Chat::new("3@example".into(), "Carol".into()));
        // A stale entry without a chat stays out too.
        app.open_tabs.push("gone@example".into());
        let rows = entries(&app, "");
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["1@example", "2@example"]);
        assert_eq!(rows[1].detail, "IRC");
    }

    #[test]
    fn option_two_consumes_generated_text_before_query_and_opens_second_chat() {
        let (_root, mut app) = app();
        chat(&mut app, "one", "Ada", "WhatsApp");
        chat(&mut app, "two", "Boris", "Discord");
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(700.0, 600.0),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input.clone(), |ui| show(&mut app, ui));
        output.textures_delta.clear();
        let mut keyed = input;
        keyed.events = vec![
            egui::Event::ModifiersChanged(Modifiers::ALT),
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
        assert!(app.jump_query.is_empty());
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action,Action::OpenChat(id) if id=="two"))
        );
    }

    #[test]
    fn query_matches_titles_case_insensitively() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        chat(&mut app, "2@example", "Boris", "IRC");
        let rows = entries(&app, "ADA");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "1@example");
        assert!(entries(&app, "zzz-no-such-chat").is_empty());
    }

    #[test]
    fn the_current_chat_is_marked() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        chat(&mut app, "2@example", "Boris", "IRC");
        app.open_chat = Some("2@example".into());
        let rows = entries(&app, "");
        assert!(!rows[0].current);
        assert!(rows[1].current);
        assert_eq!(rows[1].detail, "IRC · current");
    }

    #[test]
    fn locked_chats_stay_out_until_the_folder_is_unlocked() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        chat(&mut app, "2@example", "Secret", "WhatsApp");
        app.chats[1].locked = true;
        assert_eq!(entries(&app, "").len(), 1);
    }

    #[test]
    fn the_highlight_starts_on_the_chat_after_the_current_one() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        chat(&mut app, "2@example", "Boris", "IRC");
        chat(&mut app, "3@example", "Carol", "WhatsApp");
        let rows = entries(&app, "");
        // No current chat: the first row.
        assert_eq!(default_selected(&app, &rows), 0);
        // Current in the middle: the next chat.
        app.open_chat = Some("2@example".into());
        assert_eq!(default_selected(&app, &rows), 2);
        // Current last: wraps to the first.
        app.open_chat = Some("3@example".into());
        assert_eq!(default_selected(&app, &rows), 0);
        // A single recent chat cannot alternate.
        app.open_tabs = vec!["1@example".into()];
        app.open_chat = Some("1@example".into());
        let rows = entries(&app, "");
        assert_eq!(default_selected(&app, &rows), 0);
    }

    #[test]
    fn execute_opens_the_chat_and_closes_the_dialog() {
        let (_root, mut app) = app();
        chat(&mut app, "1@example", "Ada", "WhatsApp");
        execute(&mut app, &"1@example".to_string());
        assert!(matches!(
            app.actions.as_slice(),
            [Action::OpenChat(id), Action::CloseDialog] if id == "1@example"
        ));
    }
}
