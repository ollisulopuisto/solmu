//! Quick Replies from the keyboard, in a dock above the composer, and the
//! shortcut's way to the reaction bar. Targets and choices are snapshots,
//! never positions.
use crate::{
    app::App,
    model::{Action, Content, Message},
};
use egui::{Id, Key, Modifiers};
#[derive(Clone)]
struct Menu {
    account: String,
    owner: String,
    source_identity: Option<crate::merged::Member>,
    chat: String,
    message: String,
    choices: Vec<String>,
    reveal: bool,
}
fn id() -> Id {
    Id::new("message-key-menu")
}
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Menu>(id())).is_some()
}
/// The loaded messages of the open chat, and of every chat linked with it.
pub(crate) fn shown_messages(app: &App) -> impl Iterator<Item = &Message> {
    let chat = app.current_chat();
    let members = chat.and_then(|chat| {
        super::merged::person_for_view(app, chat)
            .map(|p| super::merged::valid_members(app, p, chat))
    });
    app.conversations
        .iter()
        .filter(move |(id, _)| {
            members.as_ref().map_or_else(
                || chat.is_some_and(|chat| *id == &chat.id),
                |m| m.iter().any(|x| &x.chat == *id),
            )
        })
        .flat_map(|(chat, c)| c.messages.iter().filter(move |m| &m.chat == chat))
}
fn target(app: &App) -> Option<(String, String)> {
    shown_messages(app)
        .filter(|m| !m.from_me && !matches!(m.content, Content::Revoked | Content::Call { .. }))
        .max_by_key(|m| (m.timestamp, &m.chat, m.history_order, &m.id))
        .map(|m| (m.chat.clone(), m.id.clone()))
}
fn valid(app: &App, menu: &Menu, own: bool) -> bool {
    app.account().id.0 == menu.account
        && app.open_chat.as_deref() == Some(menu.owner.as_str())
        && app.chat_view()
        && !app.app_lock.is_locked()
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && app.image_preview.is_none()
        && app.sticker_view.is_none()
        && app.picture_edit.is_none()
        && app.pending_picture_preview.is_none()
        && app.local_avatar_editor.is_none()
        && app.selection.is_none()
        && app.chat(&menu.chat).is_some_and(|c| {
            c.can_send()
                && (!c.locked || app.locked_folder_open())
                && crate::merged::Member::of(c) == menu.source_identity
        })
        && app
            .conversations
            .get(&menu.chat)
            .and_then(|c| c.message(&menu.message))
            .is_some_and(|m| {
                (own || !m.from_me) && !matches!(m.content, Content::Revoked | Content::Call { .. })
            })
        && app.current_chat().is_some_and(|chat| {
            chat.id == menu.chat
                || super::merged::person_for_view(app, chat).is_some_and(|p| {
                    super::merged::valid_members(app, p, chat)
                        .iter()
                        .any(|m| m.chat == menu.chat)
                })
        })
}
pub(crate) fn may_open(app: &App, ctx: &egui::Context) -> bool {
    app.chat_view()
        && !app.show_update
        && app.reaction_target.is_none()
        && app.selection.is_none()
        && !super::keys::window_owned(app)
        && !app.app_lock.is_locked()
        && !egui::Popup::is_any_open(ctx)
}
/// The reaction bar for the message with the outline, else for the newest one
/// from someone else.
pub(crate) fn react(app: &mut App, ctx: &egui::Context) {
    if may_open(app, ctx) && !super::conversation::open_bar_on_highlight(app, ctx) {
        open(app, ctx, false);
    }
}
/// The reaction bar, or Quick Replies, for the newest message from someone
/// else.
pub fn open(app: &mut App, ctx: &egui::Context, templates: bool) {
    if !may_open(app, ctx) {
        return;
    }
    let Some((chat, message)) = target(app) else {
        return;
    };
    open_target(app, ctx, chat, message, templates);
}
pub(crate) fn open_target(
    app: &mut App,
    ctx: &egui::Context,
    chat: String,
    message: String,
    templates: bool,
) {
    if app
        .conversations
        .get(&chat)
        .and_then(|c| c.message(&message))
        .is_none()
    {
        return;
    }
    let Some(owner) = app.open_chat.clone() else {
        return;
    };
    let choices = ["Yes", "No", "Later"]
        .iter()
        .map(|s| crate::i18n::gettext(app.locale, s).into_owned())
        .collect();
    let source_identity = app.chat(&chat).and_then(crate::merged::Member::of);
    let menu = Menu {
        source_identity,
        account: app.account().id.0.clone(),
        owner,
        chat,
        message,
        choices,
        reveal: true,
    };
    if !valid(app, &menu, !templates) {
        return;
    }
    let shown = app
        .conversations
        .get(&menu.chat)
        .and_then(|c| c.message(&menu.message))
        .is_some_and(|m| super::conversation::in_full_view(ctx, m));
    if templates || !shown {
        app.scroll_to_bottom = false;
        app.scroll_anchor = Some(menu.message.clone());
    }
    if templates {
        ctx.data_mut(|d| d.insert_temp(id(), menu));
    } else {
        ctx.data_mut(|d| d.remove::<Menu>(id()));
        super::conversation::request_reaction_bar(ctx, menu.chat, menu.message);
    }
}
fn choose(app: &mut App, ctx: &egui::Context, menu: &Menu, index: usize) {
    ctx.data_mut(|d| d.remove::<Menu>(id()));
    if !valid(app, menu, false) {
        return;
    }
    let Some(text) = menu.choices.get(index) else {
        return;
    };
    let Some(chat) = app.chat(&menu.chat) else {
        return;
    };
    app.actions.push(Action::SendQuickReply {
        member: super::flat_groups::member(app, chat),
        message: menu.message.clone(),
        text: text.clone(),
    });
}
/// Runs before background fields. Bare digits cannot leak into the draft.
pub(crate) fn keyboard(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(menu) = ctx.data(|d| d.get_temp::<Menu>(id())) else {
        return false;
    };
    if !valid(app, &menu, false) {
        ctx.data_mut(|d| d.remove::<Menu>(id()));
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Copy
                        | egui::Event::Key { .. }
                )
            })
        });
        return true;
    }
    let mut choice = None;
    let mut close = false;
    ctx.input_mut(|i| {
        i.events.retain(|event| match event {
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Copy => {
                false
            }
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.matches_exact(Modifiers::NONE) => {
                if *key == Key::Escape {
                    close = true;
                }
                if let Some(n) = [Key::Num1, Key::Num2, Key::Num3]
                    .iter()
                    .position(|k| k == key)
                {
                    choice = Some(n);
                }
                false
            }
            egui::Event::Key { .. } => false,
            _ => true,
        })
    });
    if close {
        ctx.data_mut(|d| d.remove::<Menu>(id()));
    } else if let Some(n) = choice {
        choose(app, ctx, &menu, n);
    }
    true
}
/// Reserved composer space. This never creates a foreground message overlay.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let Some(menu) = ctx.data(|d| d.get_temp::<Menu>(id())) else {
        return;
    };
    if !valid(app, &menu, false) {
        ctx.data_mut(|d| d.remove::<Menu>(id()));
        return;
    }
    let mut chosen = None;
    ui.horizontal(|ui| {
        let icon = crate::theme::Icon::MessageCircle;
        let rect = ui
            .allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover())
            .0;
        crate::theme::paint_icon(ui, icon, rect, 20.0, app.palette.secondary);
        if crate::theme::icon_button(
            ui,
            crate::theme::Icon::X,
            18.0,
            app.palette.secondary,
            app.palette.text,
            &crate::i18n::gettext(app.locale, "Close"),
        )
        .clicked()
        {
            ctx.data_mut(|d| d.remove::<Menu>(id()));
        }
    });
    let columns = if ui.available_width() < 340.0 {
        3
    } else {
        menu.choices.len()
    };
    let width = ((ui.available_width() - (columns - 1) as f32 * 4.0) / columns as f32).max(44.0);
    egui::Grid::new(id().with("dock-grid"))
        .num_columns(columns)
        .spacing(egui::vec2(4.0, 4.0))
        .show(ui, |ui| {
            for (n, text) in menu.choices.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 44.0), egui::Sense::click());
                if response.hovered() || response.has_focus() {
                    ui.painter()
                        .rect_filled(rect, 4.0, app.palette.surface_hover);
                }
                let label = format!("{}  {}", n + 1, text);
                let line = super::widgets::line(
                    ui,
                    &label,
                    crate::theme::regular(18.0),
                    app.palette.text,
                    rect.width() - 8.0,
                    1,
                );
                line.paint_decorative(ui, rect.center() - line.size() / 2.0, app.palette.text);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                });
                if response.clicked() {
                    chosen = Some(n);
                }
                if (n + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
    if let Some(n) = chosen {
        choose(app, &ctx, &menu, n);
    }
}
pub(crate) fn buttons_width(ui: &egui::Ui) -> f32 {
    2.0 * (18.0 + crate::theme::ICON_BUTTON_PAD) + ui.spacing().item_spacing.x
}
/// Always visible icon routes, with the same native command and key hints.
pub(crate) fn buttons(app: &mut App, ui: &mut egui::Ui) {
    ui.allocate_ui_with_layout(
        egui::vec2(buttons_width(ui), 18.0 + crate::theme::ICON_BUTTON_PAD),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            for (templates, icon, binding, label) in [
                (
                    false,
                    crate::theme::Icon::Smile,
                    "message-react-menu",
                    "Reactions",
                ),
                (
                    true,
                    crate::theme::Icon::MessageCircle,
                    "message-template-menu",
                    "Quick Replies",
                ),
            ] {
                let hint = super::keys::hint(binding).unwrap_or_default();
                let label = crate::i18n::gettext(app.locale, label);
                let response = crate::theme::icon_button(
                    ui,
                    icon,
                    18.0,
                    app.palette.secondary,
                    app.palette.text,
                    &format!("{label} ({hint})"),
                );
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(id().with(templates), response.rect));
                if response.clicked() {
                    open(app, ui.ctx(), templates);
                }
            }
        },
    );
}

pub(crate) fn target_is(ctx: &egui::Context, chat: &str, message: &str) -> bool {
    ctx.data(|d| d.get_temp::<Menu>(id()))
        .is_some_and(|m| m.chat == chat && m.message == message)
}

pub(crate) fn take_reveal(ctx: &egui::Context, chat: &str, message: &str) -> bool {
    ctx.data_mut(|d| {
        let Some(mut menu) = d.get_temp::<Menu>(id()) else {
            return false;
        };
        if menu.chat != chat || menu.message != message || !menu.reveal {
            return false;
        }
        menu.reveal = false;
        d.insert_temp(id(), menu);
        true
    })
}
