//! Ctrl+K: recent chats without a query; matching chat names first, then
//! chat titles and loaded group-member names when typing.

use std::collections::HashSet;

use egui::{Key, Modifiers, Sense, vec2};

use super::{theme, widgets};
use crate::app::App;
use crate::model::{Action, ChatId};

/// One rendered row: a chat, or a linked person's chats taken together.
pub struct SwitcherEntry {
    pub title: String,
    pub detail: String,
    /// The networks of the row's chats, each once.
    pub networks: Vec<String>,
    /// The chat the row opens. Any chat of a linked person opens them all.
    pub id: ChatId,
}

/// The recent chats matching a query, most recent last. Pure over app
/// state, so the matching is testable without a frame.
///
/// Tabs whose chat is not loaded (or is gone) stay out: they cannot be opened from here either.
/// A linked person is one row, where the first of their chats would be.
pub fn entries(app: &App, query: &str) -> Vec<SwitcherEntry> {
    let needle = crate::util::search_key(query.trim());
    let mut out = Vec::new();
    let mut listed = HashSet::new();
    let all: Vec<_> = app.chats.iter().map(|chat| chat.id.clone()).collect();
    let ids = if needle.is_empty() {
        &app.open_tabs
    } else {
        &all
    };
    for id in ids {
        let Some(chat) = app.chat(id) else {
            continue;
        };
        if listed.contains(id)
            || (!needle.is_empty() && !keyword_match(&app.chat_search_names(chat), &needle))
        {
            continue;
        }
        let mut chats = app.linked_chats(chat);
        if chats.is_empty() {
            chats.push(chat);
        }
        listed.extend(chats.iter().map(|chat| &chat.id));
        let mut networks: Vec<String> = Vec::new();
        for network in chats.iter().filter_map(|chat| chat.network.as_ref()) {
            if !networks.contains(network) {
                networks.push(network.clone());
            }
        }
        let current = chats
            .iter()
            .find(|chat| app.open_chat.as_ref() == Some(&chat.id));
        let mut detail = networks.join(", ");
        if current.is_some() {
            if !detail.is_empty() {
                detail.push_str(" · ");
            }
            detail.push_str(&crate::i18n::gettext(app.locale, "current"));
        }
        out.push(SwitcherEntry {
            title: app.chat_title(chat),
            detail,
            networks,
            id: current.map_or(id, |chat| &chat.id).clone(),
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

/// Where the highlight starts: the row after the current one, wrapping,
/// so Enter alone alternates the two most recent chats. Falls back to the
/// first row when the current chat is not in the list.
pub fn default_selected(app: &App, entries: &[SwitcherEntry]) -> usize {
    entries
        .iter()
        .position(|entry| app.open_chat.as_ref() == Some(&entry.id))
        .map_or(0, |current| (current + 1) % entries.len())
}

/// The marks of a row's networks: one at full size, or up to four small ones
/// in two columns. The row's text names them all.
fn paint_networks(ui: &egui::Ui, networks: &[String], center: egui::Pos2, other: egui::Color32) {
    let shown = &networks[..networks.len().min(4)];
    let (cell, size) = if shown.len() > 1 {
        (11.0, 10.0)
    } else {
        (20.0, 19.0)
    };
    let rows = shown.chunks(2);
    let top = center.y - cell * (rows.len() as f32 - 1.0) / 2.0;
    for (line, row) in rows.enumerate() {
        let left = center.x - cell * (row.len() as f32 - 1.0) / 2.0;
        for (column, network) in row.iter().enumerate() {
            let at = egui::pos2(left + cell * column as f32, top + cell * line as f32);
            theme::paint_network_mark(
                ui,
                theme::network_icon(network),
                egui::Rect::from_center_size(at, egui::Vec2::splat(cell)),
                size,
                theme::network_tint(network).unwrap_or(other),
            );
        }
    }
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
                paint_networks(
                    ui,
                    &entry.networks,
                    rect.left_center() + vec2(20.0, 0.0),
                    palette.secondary,
                );
                ui.painter().text(
                    rect.left_center() + vec2(40.0, -8.0),
                    egui::Align2::LEFT_CENTER,
                    &entry.title,
                    theme::regular(14.0),
                    palette.text,
                );
                // Many networks stop short of the key at the right.
                let detail = widgets::line(
                    ui,
                    &entry.detail,
                    theme::regular(11.0),
                    palette.secondary,
                    rect.width() - 40.0 - 60.0,
                    1,
                );
                detail.paint(
                    ui,
                    rect.left_center() + vec2(40.0, 9.0 - detail.size().y / 2.0),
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
    fn group_member_names_match_switcher_and_global_search_not_action_palette() {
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
        assert!(
            super::super::palette::entries(&app, "Lauri Ojanen").is_empty(),
            "Cmd+P searches actions/filters, not chat members"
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
        let mut message = crate::model::tests::message("public", "hit", 1000, false);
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
        assert!(!rows[0].detail.contains("current"));
        assert_eq!(rows[1].detail, "IRC · current");
    }

    /// Ada on three networks as one linked person, and Boris.
    fn linked_ada(app: &mut App) {
        for (id, name, network) in [
            ("ada-wa", "Ada Aalto", "WhatsApp"),
            ("boris", "Boris", "IRC"),
            ("ada-ig", "ada.pics", "Instagram"),
            ("ada-fb", "Ada A", "Messenger"),
        ] {
            chat(app, id, name, network);
            let chat = app.chats.last_mut().unwrap();
            chat.backend_origin = Some("origin".into());
            chat.backend_account = Some(network.to_lowercase());
            chat.backend_network = Some(network.into());
        }
        let members = ["ada-wa", "ada-ig", "ada-fb"]
            .map(|id| crate::merged::Member::of(app.chat(id).unwrap()).unwrap());
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Ada Aalto".into(),
            members: members.into(),
            primary: None,
            other_names: Vec::new(),
        });
    }

    fn ids(rows: &[SwitcherEntry]) -> Vec<&str> {
        rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn a_linked_person_is_one_row_that_names_every_network() {
        let (_root, mut app) = app();
        linked_ada(&mut app);
        for query in ["", "ada"] {
            let rows = entries(&app, query);
            let ada: Vec<_> = rows.iter().filter(|row| row.title == "Ada Aalto").collect();
            assert_eq!(ada.len(), 1, "query {query:?}: {:?}", ids(&rows));
            assert_eq!(ada[0].detail, "WhatsApp, Instagram, Messenger");
        }
        assert_eq!(ids(&entries(&app, "")), ["ada-wa", "boris"]);
    }

    #[test]
    fn a_linked_person_is_found_by_the_name_of_any_of_their_chats() {
        let (_root, mut app) = app();
        linked_ada(&mut app);
        let rows = entries(&app, "pics");
        assert_eq!(ids(&rows), ["ada-ig"]);
        assert_eq!(rows[0].title, "Ada Aalto");
        assert_eq!(rows[0].detail, "WhatsApp, Instagram, Messenger");
    }

    #[test]
    fn chats_with_the_same_name_that_are_not_linked_stay_apart() {
        let (_root, mut app) = app();
        linked_ada(&mut app);
        app.settings.beeper.people.clear();
        assert_eq!(entries(&app, "ada").len(), 3);
    }

    #[test]
    fn the_row_of_the_open_linked_person_is_current_whichever_chat_is_open() {
        let (_root, mut app) = app();
        linked_ada(&mut app);
        app.open_chat = Some("ada-fb".into());
        let rows = entries(&app, "");
        assert_eq!(ids(&rows), ["ada-fb", "boris"]);
        assert_eq!(rows[0].detail, "WhatsApp, Instagram, Messenger · current");
        assert_eq!(default_selected(&app, &rows), 1, "Enter goes to Boris");
        app.open_chat = Some("boris".into());
        let rows = entries(&app, "");
        assert_eq!(default_selected(&app, &rows), 0, "and back to Ada");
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
