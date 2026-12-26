//! New message: a click or Enter on a row opens that chat; several chats
//! picked with their round checks, or Space, receive one message each.
use super::widgets;
use crate::{
    app::App,
    flat_groups::Member,
    i18n::{gettext, ngettext},
    model::{Action, Chat, Dialog},
    theme::{self, Icon, Palette},
};
use egui::{Rect, Sense, Vec2, pos2, vec2};
use std::{collections::HashSet, sync::mpsc};

/// One row of the list: its avatar and name over its networks.
const ROW_HEIGHT: f32 = 60.0;
/// The avatar in a row.
const AVATAR: f32 = 40.0;
/// The avatar in a recipient chip, and the chip's height.
const CHIP_AVATAR: f32 = 20.0;
const CHIP_HEIGHT: f32 = 28.0;
/// Lines of chips the To field shows before it scrolls, and their gap.
const TO_LINES: f32 = 3.0;
const TO_GAP: f32 = 6.0;
/// The round check at a selectable row's right edge.
const CHECK: f32 = 22.0;

/// One person, chat or contact in the list.
struct Row {
    /// Stable for the row while the dialog is open: its first chat's id.
    key: String,
    title: String,
    /// The id the avatar is drawn for.
    avatar: String,
    /// The chat whose network badges the avatar carries.
    badges: Option<Chat>,
    /// The second line, when the row has no choice of networks.
    detail: String,
    /// The chats a click opens or a check selects, with their network: one
    /// per linked network, the default first. Empty for a WhatsApp contact
    /// or chat, which only opens.
    choices: Vec<(Member, String)>,
    /// What a row without choices starts: the WhatsApp id and name.
    start: Option<(String, String)>,
    activity: i64,
}

impl Row {
    fn selected(&self, members: &[Member]) -> bool {
        self.choices
            .iter()
            .any(|(member, _)| members.contains(member))
    }
}

/// What the person did to the list this frame.
enum Act {
    Open(usize),
    Toggle(usize),
    Choose(usize, usize),
}

/// The list's id, which keyboard focus and the screen reader's ListBox use.
fn list_id() -> egui::Id {
    egui::Id::new("new-message-list")
}

fn field_id() -> egui::Id {
    egui::Id::new("new-message-to")
}

fn message_id() -> egui::Id {
    egui::Id::new("new-message-text")
}

/// The network a linked row's check and Enter use, as an index into its
/// choices.
fn choice_id(key: &str) -> egui::Id {
    egui::Id::new(("new-message-choice", key))
}

/// Chats a message can go to from here: a bridge chat of this account that
/// is not locked and accepts messages.
fn sendable(chat: &Chat) -> bool {
    chat.can_send()
        && !chat.locked
        && chat.backend_origin.is_some()
        && chat.backend_account.is_some()
}

/// The rows matching `needle`: chats, most recent first, then contacts with
/// no chat yet. A linked person is one row over all their sendable chats.
fn rows(app: &App, needle: &str) -> (Vec<Row>, Vec<Row>) {
    let matches = |text: &str| needle.is_empty() || crate::util::search_key(text).contains(needle);
    let candidates: Vec<&Chat> = app.chats.iter().filter(|chat| sendable(chat)).collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut chats = Vec::new();
    for chat in &candidates {
        if placed.contains(chat.id.as_str()) {
            continue;
        }
        let person = crate::merged::Member::of(chat).and_then(|own| {
            app.settings
                .beeper
                .people
                .iter()
                .find(|person| person.members.contains(&own))
        });
        // The person's default chat first, then their saved order.
        let mut members: Vec<&Chat> = Vec::new();
        if let Some(person) = person {
            for member in person.primary.iter().chain(&person.members) {
                if let Some(found) = candidates.iter().find(|chat| member.matches(chat))
                    && !members.iter().any(|known| known.id == found.id)
                {
                    members.push(found);
                }
            }
        }
        if members.is_empty() {
            members.push(chat);
        }
        placed.extend(members.iter().map(|member| member.id.as_str()));
        let title = app.chat_title(chat);
        // The names the person gave the chat count too, as in the chat
        // list's search.
        if !matches(&title)
            && !members.iter().any(|member| matches(&member.name))
            && !app.chat_other_names(chat).iter().any(|name| matches(name))
        {
            continue;
        }
        let first = members[0];
        chats.push(Row {
            key: first.id.clone(),
            title,
            avatar: first.id.clone(),
            badges: Some(first.clone()),
            detail: super::merged::network_label(first).to_owned(),
            choices: members
                .iter()
                .map(|member| {
                    (
                        super::flat_groups::member(app, member),
                        super::merged::network_label(member).to_owned(),
                    )
                })
                .collect(),
            start: None,
            activity: members
                .iter()
                .map(|member| member.last_activity)
                .max()
                .unwrap_or_default(),
        });
    }
    let mut contacts = Vec::new();
    for contact in super::dialogs::contact_choices(app, needle) {
        if placed.contains(contact.id.as_str()) {
            continue;
        }
        let name = app.display_name(&contact.id);
        let existing = app.chat(&contact.id);
        let row = Row {
            key: contact.id.clone(),
            title: name.clone(),
            avatar: contact.id.clone(),
            badges: None,
            detail: crate::model::phone_of(&contact.id)
                .map(crate::util::phone)
                .unwrap_or_default(),
            choices: Vec::new(),
            start: Some((contact.id.clone(), name)),
            activity: existing.map_or(0, |chat| chat.last_activity),
        };
        if existing.is_some() {
            chats.push(row);
        } else {
            contacts.push(row);
        }
    }
    chats.sort_by_key(|row| std::cmp::Reverse(row.activity));
    (chats, contacts)
}

/// The network the row's check and Enter use: the selected one, else the
/// one last picked, else the default.
fn chosen(ctx: &egui::Context, row: &Row, members: &[Member]) -> usize {
    row.choices
        .iter()
        .position(|(member, _)| members.contains(member))
        .or_else(|| ctx.data(|data| data.get_temp::<usize>(choice_id(&row.key))))
        .filter(|index| *index < row.choices.len())
        .unwrap_or(0)
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let palette = app.palette;
    let mut draft = std::mem::take(&mut app.new_message);
    if let Some(rx) = &draft.picker {
        match rx.try_recv() {
            Ok(files) => {
                draft.files.extend(files);
                draft.picker = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => draft.picker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    // One height whatever the list holds, which the list fills.
    let height = ui.ctx().content_rect().height();
    ui.set_height(
        (height * 0.8)
            .clamp(300.0, 800.0)
            .min((height - 48.0).max(1.0)),
    );
    super::dialogs::title(ui, app, &gettext(locale, "New message"));

    let needle = crate::util::search_key(&app.new_chat_search);
    let (chats, contacts) = rows(app, &needle);
    let all: Vec<&Row> = chats.iter().chain(&contacts).collect();
    let count = all.len();
    let list = list_id();
    let cursor_id = list.with("cursor");
    let needle_id = list.with("needle");
    // A new search starts the cursor at its best match.
    let searched = ui.data(|data| data.get_temp::<String>(needle_id)) != Some(needle.clone());
    let mut cursor = if searched {
        0
    } else {
        ui.data(|data| data.get_temp::<usize>(cursor_id))
            .unwrap_or_default()
    }
    .min(count.saturating_sub(1));
    let mut moved = false;
    let mut act = None;

    // In the To field the arrows walk the list and Enter opens the current
    // row, so a search ends with one key; Backspace in the empty field takes
    // the last recipient back.
    let field_focused = ui.memory(|memory| memory.has_focus(field_id()));
    if field_focused {
        // Only the arrows: Home and End stay with the caret.
        for (key, step) in [
            (egui::Key::ArrowDown, super::list_nav::Step::Next),
            (egui::Key::ArrowUp, super::list_nav::Step::Previous),
        ] {
            if ui.input_mut(|input| super::keys::take_plain(input, key))
                && let Some(next) = super::list_nav::step(Some(cursor), count, step)
            {
                ui.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                moved = true;
                cursor = next;
            }
        }
        if app.new_chat_search.is_empty()
            && !draft.members.is_empty()
            && ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Backspace))
        {
            draft.members.pop();
        }
        if count > 0
            && !needle.is_empty()
            && ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Enter))
        {
            act = Some(Act::Open(cursor));
        }
    }
    let field = to_field(app, ui, &palette, &mut draft);
    if ui.memory(|memory| memory.focused().is_none()) {
        field.request_focus();
    }

    // The Beeper Server API can neither create a group nor add a contact.
    let starts = !app.on_beeper();
    let note = app.offers_self("");
    ui.add_space(8.0);
    if starts || note {
        ui.horizontal_wrapped(|ui| {
            if starts {
                if theme::pill_button(ui, &palette, &gettext(locale, "New group"), false).clicked()
                {
                    app.actions.push(Action::StartNewGroup);
                }
                if theme::pill_button(ui, &palette, &gettext(locale, "Add contact"), false)
                    .clicked()
                {
                    app.actions.push(Action::ShowDialog(Dialog::NewContact));
                }
            }
            if note
                && theme::pill_button(ui, &palette, &gettext(locale, "Note to self"), false)
                    .clicked()
            {
                app.actions.push(Action::MessageYourself);
            }
        });
        ui.add_space(4.0);
    }

    // The footer's height comes from the last frame, so the list takes the
    // rest of the dialog and the footer never falls off its foot.
    let footer_id = list.with("footer-height");
    let footer_height = ui
        .data(|data| data.get_temp::<f32>(footer_id))
        .unwrap_or_default();
    let list_height = (ui.available_height() - footer_height).max(ROW_HEIGHT);
    let list_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), list_height));
    let container = super::list_nav::container(
        ui,
        list,
        list_rect,
        || gettext(locale, "Chats and contacts").into_owned(),
        count,
    );
    let list_focused = container.has_focus();
    if list_focused && count > 0 {
        let page = (list_height / ROW_HEIGHT).floor() as usize;
        if let Some(step) = super::list_nav::take_step(ui.ctx(), || page)
            && let Some(next) = super::list_nav::step(Some(cursor), count, step)
        {
            moved = true;
            cursor = next;
        }
        let row = all[cursor];
        if ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Enter)) {
            act = Some(Act::Open(cursor));
        } else if ui.input_mut(|input| super::keys::take_plain(input, egui::Key::Space)) {
            if !row.choices.is_empty() {
                act = Some(Act::Toggle(cursor));
            }
        } else if row.choices.len() > 1 {
            let current = chosen(ui.ctx(), row, &draft.members);
            let last = row.choices.len() - 1;
            if ui.input_mut(|input| super::keys::take_plain(input, egui::Key::ArrowRight)) {
                act = Some(Act::Choose(cursor, (current + 1).min(last)));
            } else if ui.input_mut(|input| super::keys::take_plain(input, egui::Key::ArrowLeft)) {
                act = Some(Act::Choose(cursor, current.saturating_sub(1)));
            }
        }
    }
    // The row Enter acts on is marked while a search or the list has the
    // keyboard.
    let marked = (list_focused || (field_focused && !needle.is_empty())).then_some(cursor);

    let mut active = None;
    egui::ScrollArea::vertical()
        .id_salt("new-message-list")
        .max_height(list_height)
        .min_scrolled_height(list_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if count == 0 {
                ui.add_space(12.0);
                theme::text(
                    ui,
                    gettext(locale, "No chats or contacts found"),
                    theme::regular(13.5),
                    palette.secondary,
                );
            }
            for (index, row) in all.iter().enumerate() {
                if index == 0 && !chats.is_empty() {
                    super::chats::section(ui, &palette, &gettext(locale, "Chats"));
                }
                if index == chats.len() {
                    super::chats::section(ui, &palette, &gettext(locale, "Contacts, no chat yet"));
                }
                let builder = super::list_nav::row_builder(ui, ("new-message-row", &row.key), list);
                let drawn = ui.scope_builder(builder, |ui| {
                    let current = marked == Some(index);
                    let (rect, row_act) = draw_row(app, ui, &palette, row, &draft.members, current);
                    if current && list_focused {
                        theme::focus_outline(
                            ui,
                            list,
                            rect.shrink2(vec2(0.0, 2.0)),
                            f32::from(widgets::BUBBLE_RADIUS),
                        );
                    }
                    if current && moved {
                        ui.scroll_to_rect(rect, None);
                    }
                    (ui.unique_id(), row_act)
                });
                let (node, row_act) = drawn.inner;
                if let Some(row_act) = row_act {
                    act = Some(match row_act {
                        Act::Open(_) => Act::Open(index),
                        Act::Toggle(_) => Act::Toggle(index),
                        Act::Choose(_, choice) => Act::Choose(index, choice),
                    });
                }
                super::list_nav::mark_row(
                    ui.ctx(),
                    node,
                    row.title.clone(),
                    index,
                    count,
                    drawn.response.rect,
                    (!row.choices.is_empty()).then(|| row.selected(&draft.members)),
                );
                if index == cursor {
                    active = Some(node);
                }
            }
        });
    super::list_nav::set_active(ui.ctx(), list, active);

    match act {
        Some(Act::Open(index)) => open(app, &mut draft, all[index], ui.ctx()),
        Some(Act::Toggle(index)) => {
            cursor = index;
            toggle(&mut draft, all[index], ui.ctx());
        }
        Some(Act::Choose(index, choice)) => {
            cursor = index;
            choose(&mut draft, all[index], choice, ui.ctx());
        }
        None => {}
    }
    ui.data_mut(|data| {
        data.insert_temp(cursor_id, cursor);
        data.insert_temp(needle_id, needle);
    });

    let top = ui.cursor().top();
    let mut done = false;
    if let Some(notice) = &draft.notice {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(notice)
                    .font(theme::regular(13.0))
                    .color(ui.visuals().warn_fg_color),
            )
            .wrap(),
        );
    }
    if draft.members.len() > 1 {
        done = several(app, ui, &palette, &mut draft);
    }
    let measured = ui.cursor().top() - top;
    ui.data_mut(|data| data.insert_temp(footer_id, measured));
    if (measured - footer_height).abs() > 0.5 {
        ui.ctx()
            .request_discard("new message footer changed height");
    }
    if !done {
        app.new_message = draft;
    }
}

/// The To field: the chosen recipients as removable chips, then the search.
fn to_field(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    draft: &mut crate::audience_queue::Draft,
) -> egui::Response {
    let locale = app.locale;
    let mut remove = None;
    let mut field = None;
    super::conversation::text_field(
        ui,
        palette,
        field_id(),
        egui::Margin {
            left: 16,
            right: 12,
            top: 6,
            bottom: 6,
        },
        |ui| {
            ui.set_width(ui.available_width());
            // Many recipients scroll inside the field, which keeps its
            // search line in view, rather than push the list away.
            egui::ScrollArea::vertical()
                .id_salt("new-message-recipients")
                .max_height(TO_LINES * CHIP_HEIGHT + (TO_LINES - 1.0) * TO_GAP)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, TO_GAP);
                        ui.set_min_height(CHIP_HEIGHT);
                        let to = theme::text(
                            ui,
                            gettext(locale, "To"),
                            theme::regular(14.5),
                            palette.secondary,
                        );
                        let (icon, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        Icon::Search
                            .image(palette.secondary, 16.0)
                            .paint_at(ui, icon);
                        for (index, member) in draft.members.iter().enumerate() {
                            if chip(app, ui, palette, member) {
                                remove = Some(index);
                            }
                        }
                        let hint = if draft.members.is_empty() {
                            gettext(locale, "Search names or numbers")
                        } else {
                            gettext(locale, "Add more…")
                        };
                        let width = ui.available_width().max(120.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut app.new_chat_search)
                                .id(field_id())
                                .frame(egui::Frame::NONE)
                                .font(theme::regular(15.0))
                                .hint_text(hint)
                                .desired_width(width),
                        );
                        field = Some(response.labelled_by(to.id));
                    });
                });
        },
    );
    if let Some(index) = remove {
        draft.members.remove(index);
    }
    field.expect("the To field is drawn")
}

/// A chosen recipient in the To field. True when it was clicked away.
fn chip(app: &mut App, ui: &mut egui::Ui, palette: &Palette, member: &Member) -> bool {
    let locale = app.locale;
    let chat = app
        .chats
        .iter()
        .find(|chat| !chat.locked && super::flat_groups::member(app, chat) == *member)
        .cloned();
    let name = match &chat {
        Some(chat) if super::merged::linked_count(app, chat) > 1 => format!(
            "{} · {}",
            app.chat_title(chat),
            super::merged::network_label(chat)
        ),
        Some(chat) => app.chat_title(chat),
        None => gettext(locale, "Unavailable chat").into_owned(),
    };
    let line = widgets::line(ui, &name, theme::regular(13.5), palette.text, 180.0, 1);
    let size = vec2(
        4.0 + CHIP_AVATAR + 6.0 + line.size().x + 6.0 + 12.0 + 8.0,
        CHIP_HEIGHT,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    theme::reveal_focus(&response);
    let label = gettext(locale, "Remove {name}").replace("{name}", &name);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    theme::focus_outline(ui, response.id, rect, CHIP_HEIGHT / 2.0);
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() {
            palette.surface_hover
        } else {
            palette.surface
        };
        ui.painter().rect_filled(rect, CHIP_HEIGHT / 2.0, fill);
        let avatar = Rect::from_center_size(
            pos2(rect.left() + 4.0 + CHIP_AVATAR / 2.0, rect.center().y),
            Vec2::splat(CHIP_AVATAR),
        );
        if let Some(chat) = &chat {
            let picture = app.avatar(&chat.id);
            widgets::paint_avatar(ui, palette, avatar, &name, &chat.id, picture.as_deref());
        }
        line.paint(
            ui,
            pos2(avatar.right() + 6.0, rect.center().y - line.size().y / 2.0),
            palette.text,
        );
        let x = Rect::from_center_size(
            pos2(rect.right() - 14.0, rect.center().y),
            Vec2::splat(12.0),
        );
        theme::paint_icon(ui, Icon::X, x, 12.0, palette.secondary);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(gettext(locale, "Remove recipient"))
        .clicked()
}

/// Draws one row; what a click on it, its check or a network did.
fn draw_row(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    row: &Row,
    members: &[Member],
    current: bool,
) -> (Rect, Option<Act>) {
    // The row reacts to the pointer only: the list is the keyboard's one
    // stop, and its cursor stands for the row.
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::CLICK);
    let selected = row.selected(members);
    let choice = chosen(ui.ctx(), row, members);
    let mut act = None;
    let selectable = !row.choices.is_empty();
    let check_rect = Rect::from_center_size(
        pos2(rect.right() - 12.0 - CHECK / 2.0, rect.center().y),
        Vec2::splat(CHECK),
    );
    let check = selectable.then(|| ui.interact(check_rect, ui.id().with("check"), Sense::CLICK));
    if ui.is_rect_visible(rect) {
        if response.hovered() || current {
            widgets::dialog_row_highlight(ui, rect, palette.surface_hover);
        }
        let avatar = Rect::from_center_size(
            pos2(rect.left() + 8.0 + AVATAR / 2.0, rect.center().y),
            Vec2::splat(AVATAR),
        );
        let picture = app.avatar(&row.avatar);
        widgets::paint_avatar(
            ui,
            palette,
            avatar,
            &row.title,
            &row.avatar,
            picture.as_deref(),
        );
        if let Some(chat) = &row.badges {
            super::chats::network_badges(app, ui, palette, avatar, chat);
        }
        let left = avatar.right() + 12.0;
        let right = if selectable {
            check_rect.left() - 12.0
        } else {
            rect.right() - 12.0
        };
        let width = (right - left).max(1.0);
        let name = widgets::line(ui, &row.title, theme::medium(14.5), palette.text, width, 1);
        name.paint(ui, pos2(left, rect.top() + 10.0), palette.text);
        let second = rect.top() + 33.0;
        if row.choices.len() > 1 {
            let mut x = left;
            for (index, (_, network)) in row.choices.iter().enumerate() {
                let on = index == choice;
                let color = if on {
                    palette.on_accent
                } else {
                    palette.secondary
                };
                let text = widgets::line(ui, network, theme::medium(12.0), color, 120.0, 1);
                let pill =
                    Rect::from_min_size(pos2(x, second - 1.0), vec2(text.size().x + 16.0, 18.0));
                if pill.right() > right {
                    break;
                }
                let hit = ui.interact(pill, ui.id().with(("network", index)), Sense::CLICK);
                hit.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, network)
                });
                if on {
                    ui.painter().rect_filled(pill, 9.0, palette.accent);
                } else {
                    ui.painter().rect_stroke(
                        pill,
                        9.0,
                        egui::Stroke::new(1.0, palette.outline),
                        egui::StrokeKind::Inside,
                    );
                }
                text.paint(
                    ui,
                    pos2(pill.left() + 8.0, pill.center().y - text.size().y / 2.0),
                    color,
                );
                if hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    act = Some(Act::Choose(0, index));
                }
                x = pill.right() + 6.0;
            }
        } else if !row.detail.is_empty() {
            let detail = widgets::line(
                ui,
                &row.detail,
                theme::regular(13.0),
                palette.secondary,
                width,
                1,
            );
            detail.paint(ui, pos2(left, second), palette.secondary);
        }
        if let Some(check) = &check {
            widgets::paint_round_check(ui, palette, check_rect, selected, check.hovered());
        }
    }
    if let Some(check) = check
        && check
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        act = Some(Act::Toggle(0));
    }
    if act.is_none()
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        act = Some(Act::Open(0));
    }
    (rect, act)
}

/// Opens the row's chat: prepared with any text or files for a chat this
/// dialog can send to, or started for a WhatsApp contact.
fn open(app: &mut App, draft: &mut crate::audience_queue::Draft, row: &Row, ctx: &egui::Context) {
    if let Some((member, _)) = row.choices.get(chosen(ctx, row, &draft.members)) {
        if member.account != app.account().id.0
            || !app.chats.iter().any(|chat| {
                super::flat_groups::member(app, chat) == *member && chat.can_send() && !chat.locked
            })
        {
            draft.notice = Some(
                gettext(
                    app.locale,
                    "Selected chat unavailable. Nothing was changed.",
                )
                .into_owned(),
            );
        } else {
            app.actions.push(Action::PrepareNewMessage {
                member: member.clone(),
                text: draft.text.clone(),
                files: draft.files.clone(),
            });
        }
    } else if let Some((id, name)) = &row.start {
        app.actions.push(Action::StartChat {
            id: id.clone(),
            name: name.clone(),
            dismiss_dialog: true,
        });
    }
}

/// Selects the row's chat, or clears every chat of the row from the
/// selection. A full selection takes no more.
fn toggle(draft: &mut crate::audience_queue::Draft, row: &Row, ctx: &egui::Context) {
    if row.selected(&draft.members) {
        draft
            .members
            .retain(|member| !row.choices.iter().any(|(choice, _)| choice == member));
    } else if draft.members.len() < crate::ghost_groups::MAX_MEMBERS
        && let Some((member, _)) = row.choices.get(chosen(ctx, row, &draft.members))
    {
        draft.members.push(member.clone());
    }
}

/// Picks which of a linked person's chats the row stands for; a selected
/// row's recipient changes with it.
fn choose(draft: &mut crate::audience_queue::Draft, row: &Row, choice: usize, ctx: &egui::Context) {
    let Some((member, _)) = row.choices.get(choice) else {
        return;
    };
    if let Some(place) = draft
        .members
        .iter_mut()
        .find(|known| row.choices.iter().any(|(choice, _)| choice == *known))
    {
        *place = member.clone();
    }
    ctx.data_mut(|data| data.insert_temp(choice_id(&row.key), choice));
}

/// The message, its attachments and the send button, shown once two or
/// more chats are chosen. True once the message was handed to the queue.
fn several(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    draft: &mut crate::audience_queue::Draft,
) -> bool {
    let locale = app.locale;
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(gettext(
                locale,
                "Each person gets their own copy. No group is made.",
            ))
            .font(theme::regular(13.0))
            .color(palette.secondary),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    let mut remove = None;
    super::conversation::text_field(
        ui,
        palette,
        message_id(),
        egui::Margin {
            left: 14,
            right: 6,
            top: 10,
            bottom: 4,
        },
        |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::multiline(&mut draft.text)
                    .id(message_id())
                    .frame(egui::Frame::NONE)
                    .font(theme::regular(15.0))
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(gettext(locale, "Write a message…")),
            );
            if !draft.files.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("new-message-files")
                    .max_height(96.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (index, path) in draft.files.iter().enumerate() {
                                if attachment(ui, palette, locale, path) {
                                    remove = Some(index);
                                }
                            }
                        });
                    });
            }
            ui.add_enabled_ui(draft.picker.is_none(), |ui| {
                if theme::icon_button(
                    ui,
                    Icon::Paperclip,
                    20.0,
                    palette.secondary,
                    palette.text,
                    &gettext(locale, "Add attachments…"),
                )
                .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    let ctx = ui.ctx().clone();
                    let title = gettext(locale, "Choose attachments").into_owned();
                    if std::thread::Builder::new()
                        .name("audience-file-picker".into())
                        .spawn(move || {
                            let paths = rfd::FileDialog::new()
                                .set_title(title)
                                .pick_files()
                                .unwrap_or_default();
                            let _ = tx.send(paths);
                            ctx.request_repaint();
                        })
                        .is_ok()
                    {
                        draft.picker = Some(rx);
                    }
                }
            });
        },
    );
    if let Some(index) = remove {
        draft.files.remove(index);
    }
    ui.add_space(8.0);
    let mut done = false;
    ui.horizontal(|ui| {
        ui.checkbox(
            &mut draft.keep,
            gettext(locale, "Keep as audience for 7 days"),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let count = draft.members.len();
            let label = ngettext(
                locale,
                "Send to {count} chat",
                "Send to {count} chats",
                count as u32,
            )
            .replace("{count}", &count.to_string());
            let ready = draft.picker.is_none()
                && (!draft.text.trim().is_empty() || !draft.files.is_empty());
            let send = ui
                .add_enabled_ui(ready, |ui| theme::pill_button(ui, palette, &label, true))
                .inner;
            if send.clicked() {
                let mut compose = super::ghost_groups::Compose {
                    group: None,
                    members: draft.members.clone(),
                    name: draft.name.clone(),
                    keep: draft.keep,
                    text: draft.text.clone(),
                    files: draft.files.clone(),
                    notice: None,
                    from_selection: false,
                };
                if super::ghost_groups::submit(app, &mut compose) {
                    done = true;
                    app.actions.push(Action::CloseDialog);
                } else {
                    draft.notice = compose.notice;
                }
            }
        });
    });
    if draft.keep {
        ui.add_space(6.0);
        let id = egui::Id::new("new-message-audience-name");
        super::conversation::text_field(ui, palette, id, egui::Margin::symmetric(14, 8), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .font(theme::regular(14.5))
                    .desired_width(f32::INFINITY)
                    .hint_text(gettext(locale, "Audience name")),
            );
        });
    }
    done
}

/// One attached file: its picture or name, with a remove button. True when
/// it was removed.
fn attachment(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    path: &std::path::Path,
) -> bool {
    let mut removed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if crate::app::Pending::is_picture_file(path) {
            let image = widgets::file_image(ui, path);
            ui.add(image.fit_to_exact_size(vec2(40.0, 30.0)));
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        theme::text(ui, name, theme::regular(12.5), palette.text);
        removed = theme::icon_button(
            ui,
            Icon::X,
            12.0,
            palette.secondary,
            palette.text,
            &gettext(locale, "Remove"),
        )
        .clicked();
    });
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merged::{Member as Linked, Person};
    use crate::model::{Chat, ChatKind};
    use egui::accesskit::{self, Role};

    struct Node {
        id: accesskit::NodeId,
        label: String,
        role: Role,
        rect: egui::Rect,
    }

    fn chat(id: &str, name: &str, network: &str, activity: i64) -> Chat {
        Chat {
            kind: ChatKind::Direct,
            backend_origin: Some("local".into()),
            backend_account: Some(network.to_lowercase()),
            backend_network: Some(network.into()),
            network: Some(network.into()),
            last_activity: activity,
            ..Chat::new(id.into(), name.into())
        }
    }

    /// Ada is linked across WhatsApp and Telegram; Bob has one chat.
    fn dialog() -> (tempfile::TempDir, App, egui::Context) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let wa = chat("ada-wa", "Ada Lovelace", "WhatsApp", 300);
        let tg = chat("ada-tg", "Ada L", "Telegram", 250);
        let bob = chat("bob-wa", "Bob Byron", "WhatsApp", 200);
        app.settings.beeper.people = vec![Person {
            name: "Ada".into(),
            members: vec![Linked::of(&wa).unwrap(), Linked::of(&tg).unwrap()],
            primary: None,
            other_names: Vec::new(),
        }];
        app.chats = vec![wa, tg, bob];
        app.dialog = Some(Dialog::NewChat);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        (directory, app, ctx)
    }

    fn member(app: &App, id: &str) -> crate::flat_groups::Member {
        let chat = app.chats.iter().find(|chat| chat.id == id).unwrap();
        crate::ui::flat_groups::member(app, chat)
    }

    /// One frame of the dialog; the labelled accessibility nodes it made.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<Node> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ui| show(app, ui),
        );
        output.textures_delta.clear();
        let scale = f64::from(ctx.pixels_per_point());
        output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(id, node)| {
                        let label = node.label().or_else(|| node.value())?.to_owned();
                        let bounds = node.bounds()?;
                        let rect = egui::Rect::from_min_max(
                            egui::pos2((bounds.x0 / scale) as f32, (bounds.y0 / scale) as f32),
                            egui::pos2((bounds.x1 / scale) as f32, (bounds.y1 / scale) as f32),
                        );
                        Some(Node {
                            id: *id,
                            label,
                            role: node.role(),
                            rect,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn settle(app: &mut App, ctx: &egui::Context) -> Vec<Node> {
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = frame(app, ctx, Vec::new());
        }
        nodes
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Gives keyboard focus to the list of chats, as Tab or a screen reader
    /// would.
    fn focus_list(app: &mut App, ctx: &egui::Context) {
        let nodes = settle(app, ctx);
        let list = nodes
            .iter()
            .find(|node| node.role == Role::ListBox)
            .unwrap_or_else(|| {
                panic!(
                    "no list of chats to focus in {:?}",
                    nodes
                        .iter()
                        .map(|node| (&node.label, node.role))
                        .collect::<Vec<_>>()
                )
            })
            .id;
        frame(
            app,
            ctx,
            vec![egui::Event::AccessKitActionRequest(
                accesskit::ActionRequest {
                    action: accesskit::Action::Focus,
                    target_node: list,
                    target_tree: accesskit::TreeId::ROOT,
                    data: None,
                },
            )],
        );
        settle(app, ctx);
    }

    fn opened(app: &App) -> Vec<String> {
        app.actions
            .iter()
            .filter_map(|action| match action {
                Action::PrepareNewMessage { member, .. } => Some(member.chat.clone()),
                _ => None,
            })
            .collect()
    }

    /// A person linked across two networks is one row, not one per network.
    #[test]
    fn a_linked_person_is_one_row() {
        let (_dir, mut app, ctx) = dialog();
        let nodes = settle(&mut app, &ctx);
        let rows: Vec<_> = nodes
            .iter()
            .filter(|node| {
                node.label.contains("Ada")
                    && matches!(node.role, Role::ListBoxOption | Role::CheckBox)
            })
            .map(|node| (&node.label, node.role))
            .collect();
        assert_eq!(rows.len(), 1, "Ada's rows: {rows:?}");
        assert!(
            nodes
                .iter()
                .any(|node| node.role == Role::ListBoxOption && node.label.contains("Bob")),
            "Bob has his own row"
        );
    }

    /// A click on a row opens that chat; nothing is selected.
    #[test]
    fn a_click_on_a_row_opens_its_chat() {
        let (_dir, mut app, ctx) = dialog();
        let nodes = settle(&mut app, &ctx);
        let row = nodes
            .iter()
            .find(|node| node.role == Role::ListBoxOption && node.label.contains("Bob"))
            .map(|node| node.rect);
        assert!(row.is_some(), "Bob's row is drawn");
        let row = row.unwrap();
        let pos = egui::pos2(row.left() + row.width() * 0.6, row.center().y);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert_eq!(opened(&app), ["bob-wa"]);
        assert!(app.new_message.members.is_empty());
    }

    /// Enter opens the row under the list's cursor; the arrows move it.
    #[test]
    fn enter_opens_the_current_row() {
        let (_dir, mut app, ctx) = dialog();
        focus_list(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Enter)]);
        assert_eq!(opened(&app), ["ada-wa"], "the first row is Ada's");
        app.actions.clear();
        frame(&mut app, &ctx, vec![key(egui::Key::ArrowDown)]);
        frame(&mut app, &ctx, vec![key(egui::Key::Enter)]);
        assert_eq!(opened(&app), ["bob-wa"]);
        assert!(app.new_message.members.is_empty());
    }

    /// Space selects the current row and, pressed again, clears it, without
    /// opening anything.
    #[test]
    fn space_toggles_the_selection() {
        let (_dir, mut app, ctx) = dialog();
        focus_list(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Space)]);
        let ada = member(&app, "ada-wa");
        assert_eq!(app.new_message.members, [ada]);
        settle(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Space)]);
        assert!(app.new_message.members.is_empty());
        assert!(opened(&app).is_empty(), "Space never opens a chat");
    }

    /// The message field, and the note on separate copies, appear only once
    /// two or more recipients are selected.
    #[test]
    fn the_message_area_waits_for_two_recipients() {
        let (_dir, mut app, ctx) = dialog();
        for count in 0..=2 {
            app.new_message.members = ["ada-wa", "bob-wa"][..count]
                .iter()
                .map(|id| member(&app, id))
                .collect();
            let nodes = settle(&mut app, &ctx);
            let field = nodes
                .iter()
                .any(|node| node.role == Role::MultilineTextInput);
            let note = nodes.iter().any(|node| node.label.contains("own copy"));
            assert_eq!(field, count >= 2, "message field with {count} selected");
            assert_eq!(
                note,
                count >= 2,
                "separate-copies note with {count} selected"
            );
        }
    }

    /// A row says which network its chat is on, or two of the same name look
    /// alike.
    #[test]
    fn a_chat_row_names_its_network() {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
                _ => {}
            }
        }
        let (_directory, mut app, ctx) = dialog();
        app.settings.beeper.people.clear();
        app.chats.retain(|chat| chat.id != "ada-wa");
        settle(&mut app, &ctx);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                ..Default::default()
            },
            |ui| show(&mut app, ui),
        );
        output.textures_delta.clear();
        let mut drawn = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut drawn);
        }
        for network in ["WhatsApp", "Telegram"] {
            assert!(drawn.iter().any(|text| text == network), "{drawn:?}");
        }
    }
}
