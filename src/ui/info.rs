//! The info panel beside the open chat: a contact's, group's or channel's
//! picture, name and actions, its members, and the pictures, videos,
//! documents and links shared in it. It takes a column at the right, and
//! the conversation narrows beside it; when the chat list leaves too little
//! room, the list steps aside. In the narrow window mode it is a page of its
//! own over the chat, with Back.

use egui::{Align, Align2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, Vec2};
use egui::{pos2, vec2};

use crate::app::{App, InfoFocus};
use crate::model::{Action, ChatMedia, Content, Dialog, InfoView, MediaTab, Message};
use crate::theme::{self, Icon};

use super::focus::{Stop, TabStop};
use super::pane::{self, Docking};
use super::widgets;

/// The panel's side margin: two units, the gutter of the one grid.
const MARGIN: f32 = 16.0;
/// The grid's one unit: tiles, rows and fields sit 8 px apart, sections 16.
pub(super) const UNIT: f32 = 8.0;
/// A labelled row's height: five units.
pub(super) const ROW: f32 = 40.0;
/// The corner radius shared by tiles and rows.
const TILE_RADIUS: u8 = 10;
/// The height of an action tile.
const TILE_HEIGHT: f32 = 56.0;
/// The hero picture's edge.
const HERO_AVATAR: f32 = 104.0;
/// The pencil badge on the picture.
const BADGE: f32 = 28.0;
/// Space between the cells of the picture grid and strip.
const GAP: f32 = 4.0;
/// A document or link row.
const ROW_HEIGHT: f32 = 60.0;
/// The panel's Tab stops after its close button, in reading order: the
/// group photo, the rename pencil, the name editor's check, the action
/// buttons, the media row, the group's permissions row, the "Name in Solmu"
/// field, the "Add a name" field, Add members, the invite link's buttons,
/// the media view's tabs (or the permission switches), Leave, and Try
/// again. The other names' remove buttons are pointer and accessibility
/// targets, like the members.
const PHOTO_STOP: u8 = 0;
const PENCIL_STOP: u8 = 2;
const NAME_CHECK_STOP: u8 = 3;
const ACTION_STOP: u8 = 4;
pub const MEDIA_ROW_STOP: u8 = 10;
const PERMISSIONS_STOP: u8 = 11;
const OWN_NAME_STOP: u8 = 12;
const ADD_NAME_STOP: u8 = 13;
const ADD_MEMBERS_STOP: u8 = 14;
const COPY_LINK_STOP: u8 = 15;
const RESET_LINK_STOP: u8 = 16;
const TAB_STOP: u8 = 20;
const LEAVE_STOP: u8 = 31;
pub(crate) const RETRY_STOP: u8 = 32;

/// The media view's title, and the overview row that opens it.
fn media_title(app: &App) -> String {
    crate::i18n::gettext(app.locale, "Media, links and docs").into_owned()
}

/// The texture name a listed picture's preview is drawn under: the panel's
/// own, so freeing it when the panel closes leaves the bubbles' alone.
pub(crate) fn thumbnail_uri(chat: &str, id: &str) -> String {
    format!(
        "bytes://info-{}-{}",
        chat.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>(),
        id
    )
}

/// Frees the pictures the panel no longer lists. Called on every frame,
/// the lock and login screens included, so a closed panel's pictures do
/// not wait for the chats to be drawn again.
pub fn release_thumbnails(app: &mut App, ctx: &egui::Context) {
    for uri in std::mem::take(&mut app.info_released) {
        app.info_textures.remove(&uri);
        crate::image_cache::forget(ctx, &uri);
    }
}

/// Docks the panel when there is room, before the conversation is laid out.
/// Otherwise returns the conversation's rect for [`show_overlay`], drawn
/// after the conversation so it lies on top.
pub fn show(app: &mut App, ui: &mut egui::Ui) -> Option<Rect> {
    if !app.info_visible() {
        ui.ctx().data_mut(|data| data.remove::<bool>(docked_id()));
        // The thumbnails go with the panel, not with the resident window.
        for uri in std::mem::take(&mut app.info_textures) {
            crate::image_cache::forget(ui.ctx(), &uri);
        }
        return None;
    }
    // A narrow window shows the panel as a page of its own over the chat.
    if super::narrow(ui.ctx()) {
        return Some(ui.available_rect_before_wrap());
    }
    // Otherwise it takes a column beside the conversation, which narrows.
    let wanted = app.settings.info_pane_width;
    match pane::docked(
        app,
        ui,
        "chat-info-pane",
        wanted,
        pane::INFO_MIN,
        pane::INFO_CONVERSATION_MIN,
        |app, ui| contents(app, ui, false),
    ) {
        Docking::Docked { width, wanted } => {
            // Only a drag moves the edge off the width asked for.
            if (width - wanted).abs() > 1.0 {
                app.settings.info_pane_width = width;
                app.actions.push(Action::SettingsChanged);
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(docked_id(), true));
            None
        }
        Docking::Overlay(region) => Some(region),
    }
}

/// The panel as a page over the whole conversation in a narrow window.
pub fn show_overlay(app: &mut App, ctx: &egui::Context, region: Rect) {
    let width = region.width();
    pane::overlay(app, ctx, "chat-info-overlay", width, region, |app, ui| {
        contents(app, ui, true)
    });
    ctx.data_mut(|data| data.insert_temp(docked_id(), false));
}

/// Whether the panel was docked (`true`) or laid over the chat (`false`)
/// this frame, for interaction tests.
pub fn docked_id() -> egui::Id {
    egui::Id::new("chat-info-docked")
}

/// The panel's contents. Over a narrow conversation (`overlay`) an item
/// that goes to a message closes the panel, so the message can be seen.
fn contents(app: &mut App, ui: &mut egui::Ui, overlay: bool) {
    let (chat, view) = match &app.info {
        Some(info) => (info.chat.clone(), info.view),
        None => return,
    };
    match view {
        InfoView::Overview => overview(app, ui, &chat, overlay),
        // A locked chat's media is never drawn: the overview shows instead.
        InfoView::Media(_) if !app.info_media_allowed() => {
            app.actions.push(Action::ShowInfo(InfoView::Overview));
            overview(app, ui, &chat, overlay);
        }
        InfoView::Media(tab) => media_view(app, ui, &chat, tab, overlay),
        // Only the group's admins see its permissions.
        InfoView::Permissions
            if !app
                .chat(&chat)
                .is_some_and(crate::model::Chat::can_manage_group) =>
        {
            app.actions.push(Action::ShowInfo(InfoView::Overview));
            overview(app, ui, &chat, overlay);
        }
        InfoView::Permissions => permissions_view(app, ui, &chat),
    }
}

/// The pane-style header: a button at the left, then the title. `focus`
/// says whether the keyboard moves to the button this frame.
fn header(
    app: &mut App,
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    title: &str,
    action: Action,
    focus: bool,
) {
    let palette = app.palette;
    Frame::new()
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            let room = pane::caption_header(ui, vec2(14.0, 10.0));
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                ui.add_space(room.left);
                let button =
                    theme::icon_button(ui, icon, 18.0, palette.secondary, palette.text, label)
                        .tab_stop(Stop::InfoClose);
                if focus {
                    button.request_focus();
                }
                if button.clicked() {
                    app.actions.push(action);
                }
                ui.add_space(6.0);
                theme::text(ui, title, theme::semibold(16.0), palette.text);
            });
        });
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.cursor().top(),
        Stroke::new(1.0, palette.outline),
    );
}

/// What the overview shows of the chat, read once per frame from the chat
/// list without copying its member list.
struct Shown {
    id: String,
    /// The name the chat list shows.
    name: String,
    /// The name everyone else sees, under the user's own name for it.
    real: String,
    /// The user's own name for the chat, when they gave it one.
    own: Option<String>,
    /// The other names the chat is found by.
    others: Vec<String>,
    /// The group's subject as the phone named it, for the rename editor.
    subject: String,
    subject_known: bool,
    has_chat: bool,
    group: bool,
    channel: bool,
    phone: Option<String>,
    members: usize,
    can_leave: bool,
    can_edit_info: bool,
    can_add: bool,
    can_share_link: bool,
    can_manage: bool,
    muted_until: Option<i64>,
    muted: bool,
    favorite: bool,
    archived: bool,
    /// A group's description, when it has one.
    description: Option<String>,
    /// The disappearing-message timer line, when the timer is known.
    timer: Option<String>,
}

impl Shown {
    fn of(app: &App, id: &str) -> Self {
        // Group members may not have an existing chat.
        let fallback;
        let (chat, has_chat) = match app.chat(id) {
            Some(chat) => (chat, true),
            None => {
                fallback = crate::model::Chat::new(id.to_owned(), app.display_name(id));
                (&fallback, false)
            }
        };
        let ours = app.our_ids();
        Self {
            id: chat.id.clone(),
            name: app.chat_title(chat),
            real: app.chat_real_title(chat),
            own: app.chat_own_name(chat).filter(|_| has_chat),
            others: if has_chat {
                app.chat_other_names(chat)
            } else {
                Vec::new()
            },
            subject: chat.name.clone(),
            subject_known: chat.group_subject_known,
            has_chat,
            group: chat.is_group(),
            channel: chat.is_channel(),
            phone: chat.phone().map(str::to_owned),
            members: chat.participants.len(),
            can_leave: chat.can_leave(&ours),
            can_edit_info: chat.can_edit_info(),
            can_add: chat.can_add_members(),
            can_share_link: chat.can_share_invite_link(),
            can_manage: chat.can_manage_group(),
            muted_until: chat.muted_until,
            muted: chat.muted(crate::util::now()),
            favorite: chat.favorite,
            archived: chat.archived,
            description: chat
                .group_description
                .clone()
                .filter(|text| chat.is_group() && !text.trim().is_empty()),
            timer: crate::util::disappearing_line(app.locale, chat.ephemeral_expiration),
        }
    }
}

/// The chat's picture, name, details, actions and members.
fn overview(app: &mut App, ui: &mut egui::Ui, id: &str, overlay: bool) {
    let shown = Shown::of(app, id);
    let title = if shown.group {
        crate::i18n::gettext(app.locale, "Group info")
    } else if shown.channel {
        crate::i18n::gettext(app.locale, "Channel info")
    } else {
        crate::i18n::gettext(app.locale, "Contact info")
    };
    // As a page of its own, the panel goes back to the chat it covers.
    let (icon, close) = if overlay {
        (Icon::ChevronLeft, crate::i18n::gettext(app.locale, "Back"))
    } else {
        (Icon::X, crate::i18n::gettext(app.locale, "Close"))
    };
    header(app, ui, icon, &close, &title, Action::CloseInfo, false);
    egui::ScrollArea::vertical()
        .id_salt(("chat-info", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin::symmetric(MARGIN as i8, 12))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    identity(app, ui, &shown, overlay);
                });
        });
}

/// The picture, name, details, actions and members, top to bottom.
fn identity(app: &mut App, ui: &mut egui::Ui, shown: &Shown, overlay: bool) {
    let palette = app.palette;
    let id = shown.id.as_str();
    let name = shown.name.as_str();
    // The photo takes the panel's width, up to a portrait size.
    let window = ui.ctx().content_rect().height();
    let photo = (ui.available_width() * 0.55).clamp(120.0, 200.0);
    let picture = app.avatar_full(id).or_else(|| app.avatar(id));
    let mine = app.me.as_deref() == Some(id);
    let editable = shown.phone.is_some() && !mine;
    // Saving or cancelling leaves the editor buffer checked out.
    let mut editing = app.contact_edit.take().filter(|_| editable);
    let mut saved = None;
    let mut leave = false;
    // A Beeper direct chat keeps a local name and may be linked to others.
    let local_chat = app
        .chat(id)
        .filter(|chat| super::merged::linkable(app, chat))
        .cloned();
    let linked = local_chat
        .as_ref()
        .map(|chat| super::merged::linked_count(app, chat));
    // A group's name and photo, when WhatsApp lets us change them. Nothing is
    // offered while a change is on its way.
    let saving = app.group_saving.contains(id);
    let group_editable = shown.can_edit_info && !saving;
    let mut renaming = app.group_name_edit.take().filter(|_| group_editable);
    let mut group_action = None;
    ui.vertical_centered(|ui| {
        let top = ui.cursor().top();
        if group_editable {
            group_action = group_photo(app, ui, name, id, HERO_AVATAR, picture.as_deref());
            ui.small(crate::i18n::gettext(
                app.locale,
                "Click photo to change it for everyone",
            ));
        } else {
            widgets::avatar(ui, &palette, name, id, HERO_AVATAR, picture.as_deref());
        }
        // The pencil badge replaces the Customize avatar pill: it sits on the
        // picture's lower right, where the picture's circle meets its corner.
        let picture_rect = Rect::from_center_size(
            pos2(ui.max_rect().center().x, top + HERO_AVATAR / 2.0),
            Vec2::splat(HERO_AVATAR),
        );
        let badge_centre = picture_rect.center() + Vec2::splat(HERO_AVATAR * 0.354);
        let badge_rect = Rect::from_center_size(badge_centre, Vec2::splat(BADGE));
        let customize_label = crate::i18n::gettext(app.locale, "Customize avatar");
        let customize = ui
            .interact(
                badge_rect,
                egui::Id::new(("avatar-badge", id)),
                Sense::click(),
            )
            .tab_stop(Stop::InfoControl(1));
        theme::reveal_focus(&customize);
        customize.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, customize_label.as_ref())
        });
        if ui.is_rect_visible(badge_rect) {
            let fill = if customize.hovered() {
                palette.surface_hover
            } else {
                palette.surface
            };
            let painter = ui.painter();
            painter.circle_filled(badge_centre, BADGE / 2.0, fill);
            painter.circle_stroke(badge_centre, BADGE / 2.0, Stroke::new(2.0, palette.panel));
            theme::paint_icon(ui, Icon::Pencil, badge_rect, 14.0, palette.text);
        }
        theme::focus_outline(ui, customize.id, badge_rect, BADGE / 2.0);
        #[cfg(test)]
        ui.ctx()
            .data_mut(|data| data.insert_temp(egui::Id::new("local-avatar-open"), customize.rect));
        let customize = customize
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(customize_label.as_ref());
        if customize.clicked() {
            super::local_avatars::open(app, id, name);
        }
        ui.add_space(UNIT - 2.0);
        if let Some(draft) = renaming.as_mut() {
            match group_name_field(app, ui, draft) {
                Some(true) => {
                    let typed = draft.trim();
                    // An empty or unchanged name closes the editor and sends nothing.
                    group_action = Some(if typed.is_empty() || typed == shown.subject {
                        Action::CloseGroupName
                    } else {
                        Action::SetGroupName {
                            chat: id.to_owned(),
                            name: typed.to_owned(),
                        }
                    });
                }
                Some(false) => group_action = Some(Action::CloseGroupName),
                None => {}
            }
        } else if group_editable {
            let edit = crate::i18n::gettext(app.locale, "Edit group name");
            // Center the name and its pencil together.
            let button = 15.0 + 12.0;
            let spacing = ui.spacing().item_spacing.x;
            let available = ui.available_width();
            let text_width = widgets::line(
                ui,
                name,
                theme::bold(19.0),
                palette.text,
                (available - button - spacing).max(40.0),
                1,
            )
            .size()
            .x;
            ui.horizontal(|ui| {
                ui.add_space(((available - text_width - spacing - button) / 2.0).max(0.0));
                ui.allocate_ui(vec2(text_width + 1.0, 30.0), |ui| {
                    widgets::selectable_rich_text(ui, name, theme::bold(19.0), palette.text);
                });
                let pencil = theme::icon_button(
                    ui,
                    Icon::Pencil,
                    15.0,
                    palette.secondary,
                    palette.text,
                    &edit,
                )
                .tab_stop(Stop::InfoControl(PENCIL_STOP));
                ui.ctx()
                    .data_mut(|data| data.insert_temp(group_name_button_id(), pencil.rect));
                if pencil.clicked() {
                    // The field appears next frame; egui keeps a focus
                    // request that long.
                    ui.memory_mut(|memory| memory.request_focus(group_name_field_id()));
                    // An unnamed group starts empty rather than from its
                    // members' summary, the title `chat_title` falls back to.
                    let unnamed = shown.subject.trim().is_empty()
                        || (shown.subject == "Group" && !shown.subject_known);
                    group_action = Some(Action::EditGroupName(if unnamed {
                        String::new()
                    } else {
                        shown.subject.clone()
                    }));
                }
            });
        } else if let Some((first, last)) = editing.as_mut() {
            let mut submit = false;
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 288.0).max(0.0) / 2.0);
                let name_field = |ui: &mut egui::Ui, buffer: &mut String, salt: &str, hint| {
                    let format = egui::TextFormat::simple(theme::semibold(15.0), palette.text);
                    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                        crate::bidi::layout_field(ui, text.as_str(), &format, wrap)
                    };
                    let align = if crate::bidi::base_rtl(buffer) {
                        Align::RIGHT
                    } else {
                        Align::LEFT
                    };
                    let field = Frame::new()
                        .fill(palette.surface)
                        .corner_radius(CornerRadius::same(theme::RADIUS))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(buffer)
                                    .id(egui::Id::new(salt))
                                    .hint_text(
                                        egui::RichText::new(hint)
                                            .color(palette.dim)
                                            .font(theme::semibold(15.0)),
                                    )
                                    .font(theme::semibold(15.0))
                                    .text_color(palette.text)
                                    .frame(Frame::NONE)
                                    .desired_width(108.0)
                                    .horizontal_align(align)
                                    .layouter(&mut layouter),
                            )
                        });
                    theme::focus_outline(
                        ui,
                        field.inner.id,
                        field.response.rect,
                        f32::from(theme::RADIUS),
                    );
                    field.inner
                };
                let first_field = name_field(ui, first, "contact-first", "First name");
                let last_field = name_field(ui, last, "contact-last", "Surname");
                if ui.memory(|memory| memory.focused().is_none()) {
                    first_field.request_focus();
                }
                submit = (first_field.lost_focus() || last_field.lost_focus())
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if theme::icon_button(
                    ui,
                    Icon::Check,
                    18.0,
                    palette.secondary,
                    palette.accent,
                    "Save name (Enter)",
                )
                .tab_stop(Stop::InfoControl(NAME_CHECK_STOP))
                .clicked()
                {
                    submit = true;
                }
            });
            if submit && !(first.trim().is_empty() && last.trim().is_empty()) {
                saved = Some((first.trim().to_owned(), last.trim().to_owned()));
            }
        } else {
            widgets::selectable_rich_text(ui, name, theme::bold(19.0), palette.text);
        }
        // With a name of the user's own, what everyone else calls the chat.
        if shown.own.is_some() && editing.is_none() && renaming.is_none() {
            theme::selectable_text(
                ui,
                crate::i18n::gettext(app.locale, "Called {name} for everyone else")
                    .replace("{name}", &shown.real),
                theme::regular(13.0),
                palette.secondary,
            );
        }
        if let Some(count) = linked.filter(|count| *count > 1) {
            theme::text(
                ui,
                crate::i18n::ngettext(
                    app.locale,
                    "{} linked chat",
                    "{} linked chats",
                    count as u32,
                )
                .replace("{}", &count.to_string()),
                theme::regular(12.0),
                palette.dim,
            );
        }
        if let Some(phone) = &shown.phone {
            theme::selectable_text(
                ui,
                crate::util::phone(phone),
                theme::regular(13.5),
                palette.secondary,
            );
        }
        if saving {
            theme::text(
                ui,
                crate::i18n::gettext(app.locale, "Saving…"),
                theme::regular(12.5),
                palette.dim,
            );
        }
        if shown.group && shown.members > 0 {
            theme::text(
                ui,
                crate::i18n::ngettext(app.locale, "{} member", "{} members", shown.members as u32)
                    .replace("{}", &shown.members.to_string()),
                theme::regular(13.5),
                palette.secondary,
            );
        }
        if let Some(presence) = app.presence.get(id) {
            let status = if presence.online {
                "online".to_owned()
            } else if let Some(seen) = presence.last_seen {
                crate::util::last_seen(app.locale, seen)
            } else {
                String::new()
            };
            if !status.is_empty() {
                theme::text(ui, status, theme::regular(12.5), palette.dim);
            }
        }
        if let Some(until) = shown.muted_until {
            theme::text(
                ui,
                if until == 0 {
                    "Muted".to_owned()
                } else {
                    format!("Muted until {}", crate::util::chat_stamp(app.locale, until))
                },
                theme::regular(12.5),
                palette.secondary,
            );
        }
        // The chat's disappearing-message timer, read-only. A timer WhatsApp
        // turned off reads as "Off", which is a fact; a chat whose timer
        // nobody has mentioned draws nothing rather than guessing.
        // Recorded every frame, drawn or not, so a test reading the marker
        // after the row went away sees nothing instead of the last frame.
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                super::dialogs::disappearing_timer_id(),
                shown.timer.as_deref().map(|text| super::dialogs::TimerRow {
                    text: text.to_owned(),
                    rect: Rect::NOTHING,
                }),
            )
        });
        if let Some(text) = shown.timer.as_deref() {
            let drawn = super::dialogs::disappearing_timer_row(ui, &palette, text);
            ui.ctx().data_mut(|data| {
                data.insert_temp(super::dialogs::disappearing_timer_id(), Some(drawn))
            });
        }
    });
    if let Some((first, last)) = saved {
        editing = None;
        app.actions.push(Action::SaveContact {
            id: id.to_owned(),
            first,
            last,
        });
    }
    app.contact_edit = editing;
    app.group_name_edit = renaming;
    if let Some(action) = group_action {
        app.actions.push(action);
    }
    ui.add_space(4.0);
    actions(app, ui, shown, mine, editable);
    // Person linking lives here, out of the conversation's way.
    if let Some(chat) = app.chat(id).cloned() {
        super::merged::sidebar(app, ui, &chat);
    }
    if let Some(description) = shown.description.as_deref() {
        ui.add_space(8.0);
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "Description"),
            theme::medium(12.5),
            palette.secondary,
        );
        ui.add_space(4.0);
        // A long description scrolls in place, so the media and the members
        // stay close under it.
        egui::ScrollArea::vertical()
            .id_salt("group-description")
            .max_height(120.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                theme::selectable_text(ui, description, theme::regular(13.5), palette.text);
            });
    }
    // A locked chat's media stays in the locked folder: the section is not
    // there, rather than empty.
    if app.info_media_allowed() {
        ui.add_space(8.0);
        media_row(app, ui, id, overlay);
    }
    if shown.can_manage {
        ui.add_space(4.0);
        let label = crate::i18n::gettext(app.locale, "Group permissions");
        let response = nav_row(app, ui, Icon::Shield, &label, PERMISSIONS_STOP);
        ui.ctx()
            .data_mut(|data| data.insert_temp(permissions_row_id(), response.rect));
        if response.clicked() {
            app.actions.push(Action::ShowInfo(InfoView::Permissions));
        }
    }
    // The chat's names, under what describes it and above its members, so
    // the description stays in a short window's first screen.
    names(app, ui, shown);
    if shown.group && shown.members > 0 {
        ui.add_space(8.0);
        members(app, ui, shown, window, photo);
    }
    if shown.can_leave {
        ui.add_space(8.0);
        let leave_label = if shown.channel {
            crate::i18n::gettext(app.locale, "Leave channel")
        } else {
            crate::i18n::gettext(app.locale, "Leave group")
        };
        ui.vertical_centered(|ui| {
            if super::dialogs::danger_button(ui, app, leave_label.as_ref())
                .tab_stop(Stop::InfoControl(LEAVE_STOP))
                .clicked()
            {
                leave = true;
            }
        });
    }
    if leave {
        app.actions
            .push(Action::ShowDialog(Dialog::ConfirmLeaveGroup(id.to_owned())));
    }
}

/// One action tile: an icon over a label, lit when it names a state that is on.
struct Tile {
    icon: Icon,
    label: String,
    /// `Some(on)` for a tile that is a switch.
    on: Option<bool>,
    actions: Vec<Action>,
}

/// The tiles in one row of equal width, 8 px apart.
fn tile_row(app: &App, ui: &mut egui::Ui, tiles: &[Tile]) -> Option<Vec<Action>> {
    let palette = app.palette;
    let count = tiles.len().max(1) as f32;
    let width = (ui.available_width() - UNIT * (count - 1.0)) / count;
    let mut fired = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = UNIT;
        for (index, tile) in tiles.iter().enumerate() {
            let label = tile.label.as_str();
            let (rect, response) = ui.allocate_exact_size(vec2(width, TILE_HEIGHT), Sense::click());
            let response = response.tab_stop(Stop::InfoControl(ACTION_STOP + index as u8));
            theme::reveal_focus(&response);
            theme::focus_outline(ui, response.id, rect, f32::from(TILE_RADIUS));
            response.widget_info(|| match tile.on {
                Some(on) => {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), on, label)
                }
                None => egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label),
            });
            if ui.is_rect_visible(rect) {
                let lit = tile.on == Some(true);
                let fill = if lit {
                    palette.accent.gamma_multiply(0.18)
                } else if response.hovered() {
                    palette.surface_hover
                } else {
                    palette.surface
                };
                let ink = if lit { palette.accent } else { palette.text };
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(TILE_RADIUS), fill);
                let icon = Rect::from_center_size(
                    pos2(rect.center().x, rect.top() + UNIT + 11.0),
                    Vec2::splat(22.0),
                );
                theme::paint_icon(ui, tile.icon, icon, 18.0, ink);
                let line =
                    widgets::line(ui, label, theme::medium(12.0), ink, rect.width() - UNIT, 1);
                line.paint(
                    ui,
                    pos2(
                        rect.center().x - line.size().x / 2.0,
                        rect.bottom() - UNIT / 2.0 - 2.0 - line.size().y,
                    ),
                    ink,
                );
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                fired = Some(tile.actions.clone());
            }
        }
    });
    fired
}

/// A full-width labelled row of the one grid: a field label above a 40 px
/// surface row. The caller paints inside the returned rect.
pub(super) fn field_label(ui: &mut egui::Ui, palette: &theme::Palette, text: &str) {
    theme::text(ui, text, theme::medium(12.0), palette.secondary);
}

/// A 40 px surface row that acts as one button.
pub(super) fn row_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    width: f32,
    label: &str,
) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::click());
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, f32::from(TILE_RADIUS));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() {
            palette.surface_hover
        } else {
            palette.surface
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(TILE_RADIUS), fill);
    }
    (
        rect,
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
    )
}

/// The actions the chat offers: Message, Mute, Favorite and Archive as four
/// equal tiles in one row, then the Section row. Renaming and copying a
/// number, offered to phone contacts only, follow as rows of the same grid.
fn actions(app: &mut App, ui: &mut egui::Ui, shown: &Shown, mine: bool, editable: bool) {
    let palette = app.palette;
    let id = shown.id.as_str();
    let mut tiles: Vec<Tile> = Vec::new();
    // Beeper cannot start a chat, so someone met in a group can only be
    // messaged in the chat we already have with them.
    let to = if shown.has_chat || !app.on_beeper() {
        Some(id.to_owned())
    } else {
        app.direct_chat_with(id).map(|chat| chat.id.clone())
    };
    if !shown.group
        && !mine
        && let Some(to) = to
    {
        tiles.push(Tile {
            icon: Icon::MessageCircle,
            label: crate::i18n::gettext(app.locale, "Message").into_owned(),
            on: None,
            actions: vec![
                Action::StartChat {
                    id: to,
                    name: shown.name.clone(),
                    // The panel is not a dialog: whatever dialog is up stays.
                    dismiss_dialog: false,
                },
                Action::CloseInfo,
            ],
        });
    }
    if shown.has_chat {
        tiles.push(if shown.muted {
            Tile {
                icon: Icon::Bell,
                label: crate::i18n::gettext(app.locale, "Unmute").into_owned(),
                on: None,
                actions: vec![Action::SetMuted(id.to_owned(), None)],
            }
        } else {
            Tile {
                icon: Icon::BellOff,
                label: crate::i18n::gettext(app.locale, "Mute").into_owned(),
                on: None,
                actions: vec![Action::SetMuted(id.to_owned(), Some(0))],
            }
        });
        tiles.push(Tile {
            icon: Icon::Heart,
            label: if shown.favorite {
                crate::i18n::gettext(app.locale, "Unfavorite").into_owned()
            } else {
                crate::i18n::gettext(app.locale, "Favorite").into_owned()
            },
            on: Some(shown.favorite),
            actions: vec![Action::SetFavorite(id.to_owned(), !shown.favorite)],
        });
        tiles.push(Tile {
            icon: Icon::Archive,
            label: if shown.archived {
                crate::i18n::gettext(app.locale, "Unarchive").into_owned()
            } else {
                crate::i18n::gettext(app.locale, "Archive").into_owned()
            },
            on: None,
            actions: vec![
                Action::SetArchived(id.to_owned(), !shown.archived),
                Action::CloseInfo,
            ],
        });
    }
    let mut fired = tile_row(app, ui, &tiles);
    let mut extras: Vec<(Icon, String, Vec<Action>)> = Vec::new();
    if editable {
        let known = app
            .contacts
            .get(id)
            .and_then(|contact| contact.full_name.as_deref())
            .is_some_and(|full| !full.is_empty());
        extras.push((
            Icon::User,
            if known { "Rename" } else { "Add to contacts" }.to_owned(),
            vec![Action::EditContact {
                id: id.to_owned(),
                name: shown.name.trim_start_matches('~').to_owned(),
            }],
        ));
    }
    if let Some(phone) = &shown.phone {
        extras.push((
            Icon::Copy,
            "Copy number".to_owned(),
            vec![Action::CopyText(format!("+{phone}"))],
        ));
    }
    // The Section control: the same quick list as the header chip and the
    // menu, as a labelled row that opens it.
    if shown.has_chat
        && let Some(chat) = app.chat(id).cloned()
    {
        ui.add_space(UNIT);
        field_label(ui, &palette, &crate::i18n::gettext(app.locale, "Section"));
        let name = super::flat_groups::section_name(app, &chat);
        let button = egui::Button::new(egui::RichText::new(name).color(palette.text))
            .right_text(egui::RichText::new("›").color(palette.dim))
            .fill(palette.surface)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(TILE_RADIUS))
            .min_size(vec2(ui.available_width(), ROW));
        super::flat_groups::assign_menu_button(app, ui, &chat, button);
    }
    for (index, (icon, label, actions)) in extras.iter().enumerate() {
        if index == 0 {
            ui.add_space(UNIT);
        }
        let (rect, response) = row_button(ui, &palette, ui.available_width(), label);
        let response = response.tab_stop(Stop::InfoControl(ACTION_STOP + 4 + index as u8));
        if ui.is_rect_visible(rect) {
            let tile = Rect::from_center_size(
                pos2(rect.left() + UNIT + 11.0, rect.center().y),
                Vec2::splat(22.0),
            );
            theme::paint_icon(ui, *icon, tile, 17.0, palette.accent);
            ui.painter().text(
                pos2(tile.right() + UNIT, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                theme::medium(13.0),
                palette.text,
            );
        }
        if response.clicked() {
            fired = Some(actions.clone());
        }
    }
    if let Some(actions) = fired {
        app.actions.extend(actions);
    }
}

/// The "Name in Solmu" field's id, for the chat menu's Rename… to focus it.
pub(crate) fn own_name_field_id(chat: &str) -> egui::Id {
    egui::Id::new(("chat-own-name", chat))
}

/// A one-line field on the panel's surface, as tall as a labelled row.
/// `hint` shows while it is empty.
fn name_field(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    id: egui::Id,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    let font = theme::regular(14.0);
    let format = egui::TextFormat::simple(font.clone(), palette.text);
    let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
        crate::bidi::layout_field(ui, text.as_str(), &format, wrap)
    };
    let align = if crate::bidi::base_rtl(text) {
        Align::RIGHT
    } else {
        Align::LEFT
    };
    let field = Frame::new()
        .fill(palette.surface)
        .corner_radius(CornerRadius::same(TILE_RADIUS))
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .id(id)
                    .hint_text(
                        egui::RichText::new(hint)
                            .color(palette.dim)
                            .font(font.clone()),
                    )
                    .font(font.clone())
                    .text_color(palette.text)
                    .frame(Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .min_size(vec2(0.0, ROW))
                    .vertical_align(Align::Center)
                    .horizontal_align(align)
                    .layouter(&mut layouter),
            )
        });
    theme::focus_outline(
        ui,
        field.inner.id,
        field.response.rect,
        f32::from(TILE_RADIUS),
    );
    field.inner
}

/// The chat's names on this computer: "Name in Solmu", which replaces the
/// real name wherever Solmu shows the chat, and "Also find by", more names
/// that search matches. Nothing here is sent anywhere.
fn names(app: &mut App, ui: &mut egui::Ui, shown: &Shown) {
    if !shown.has_chat {
        return;
    }
    let palette = app.palette;
    let locale = app.locale;
    let id = shown.id.as_str();
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));

    ui.add_space(UNIT);
    field_label(ui, &palette, &crate::i18n::gettext(locale, "Name in Solmu"));
    let field = own_name_field_id(id);
    let draft_key = field.with("draft");
    let saved = shown.own.clone().unwrap_or_default();
    // While the field has focus it edits a draft; otherwise it shows the
    // saved name.
    let mut draft = if ui.memory(|memory| memory.has_focus(field)) {
        ui.data(|data| data.get_temp::<String>(draft_key))
            .unwrap_or_else(|| saved.clone())
    } else {
        saved.clone()
    };
    // The chat menu's Rename… opens the panel with this field ready to type.
    let asked = egui::Id::new("rename-focus");
    if ui
        .ctx()
        .data(|data| data.get_temp::<String>(asked))
        .is_some_and(|chat| chat == id)
    {
        ui.ctx().data_mut(|data| data.remove::<String>(asked));
        ui.memory_mut(|memory| memory.request_focus(field));
    }
    let response = name_field(ui, &palette, field, &mut draft, &shown.real)
        .tab_stop(Stop::InfoControl(OWN_NAME_STOP));
    if response.lost_focus() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        if !escape && draft.trim() != saved {
            app.actions.push(Action::SetChatName {
                chat: id.to_owned(),
                name: draft,
            });
        }
    } else if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(draft_key, draft));
    }

    ui.add_space(UNIT);
    field_label(ui, &palette, &crate::i18n::gettext(locale, "Also find by"));
    for name in &shown.others {
        // A name, and an x that removes it, on the fields' text edges.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let label = crate::i18n::gettext(locale, "Remove {name}").replace("{name}", name);
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(12.0, 0.0)))
                .layout(egui::Layout::right_to_left(Align::Center)),
        );
        if theme::icon_button(
            &mut row,
            Icon::X,
            14.0,
            palette.secondary,
            palette.text,
            &label,
        )
        .clicked()
        {
            app.actions.push(Action::RemoveChatOtherName {
                chat: id.to_owned(),
                name: name.clone(),
            });
        }
        row.with_layout(egui::Layout::left_to_right(Align::Center), |row| {
            let room = row.available_width();
            let line = widgets::line(row, name, theme::regular(14.0), palette.text, room, 1);
            let (at, response) = row.allocate_exact_size(line.size(), Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
            if row.is_rect_visible(at) {
                line.paint(row, at.min, palette.text);
            }
        });
    }
    let field = egui::Id::new(("chat-other-name", id));
    let mut adding = ui
        .data(|data| data.get_temp::<String>(field))
        .unwrap_or_default();
    let response = name_field(
        ui,
        &palette,
        field,
        &mut adding,
        &crate::i18n::gettext(locale, "Add a name"),
    )
    .tab_stop(Stop::InfoControl(ADD_NAME_STOP));
    if response.lost_focus() && enter && !adding.trim().is_empty() {
        app.actions.push(Action::AddChatOtherName {
            chat: id.to_owned(),
            name: std::mem::take(&mut adding),
        });
        // Ready for the next name.
        response.request_focus();
    } else if escape {
        adding.clear();
    }
    ui.data_mut(|data| data.insert_temp(field, adding));
}

/// The group's members, each opening their own panel. They are sorted once
/// per change of the chat list or the contacts, not every frame.
fn members(app: &mut App, ui: &mut egui::Ui, shown: &Shown, window: f32, photo: f32) {
    let palette = app.palette;
    let id = shown.id.as_str();
    if app.info_members.as_ref().is_none_or(|(chat, _)| chat != id) {
        let list = app
            .chat(id)
            .map(|chat| app.participant_list(chat))
            .unwrap_or_default();
        app.info_members = Some((id.to_owned(), list));
    }
    // Taken for the frame rather than cloned: the rows only push actions.
    let Some((_, members)) = app.info_members.take() else {
        return;
    };
    theme::text(
        ui,
        format!("Members ({})", members.len()),
        theme::medium(12.5),
        palette.secondary,
    );
    ui.add_space(4.0);
    if shown.can_add {
        let label = crate::i18n::gettext(app.locale, "Add members");
        let response = nav_row(app, ui, Icon::UserPlus, &label, ADD_MEMBERS_STOP);
        ui.ctx()
            .data_mut(|data| data.insert_temp(add_members_row_id(), response.rect));
        if response.clicked() {
            app.actions
                .push(Action::ShowDialog(Dialog::AddGroupMembers(id.to_owned())));
        }
    }
    if shown.can_share_link {
        invite_link(app, ui, id, shown.can_manage);
        ui.add_space(4.0);
    }
    let roles = app
        .chat(id)
        .map(crate::group_admin::Roles::of)
        .unwrap_or_default();
    let ours: Vec<String> = app.our_ids().into_iter().map(str::to_owned).collect();
    let ours: Vec<&str> = ours.iter().map(String::as_str).collect();
    let locale = app.locale;
    let mut chosen: Option<(String, crate::group_admin::MemberChange)> = None;
    // Limit the visible rows because groups can have thousands of members.
    let row_height = 30.0;
    let rows = ((window - photo - 300.0) / row_height)
        .floor()
        .clamp(2.0, 8.0);
    let mut open = None;
    // `show_rows` reads the spacing from outside its closure.
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(("members", id))
        .max_height(row_height * rows)
        .auto_shrink([false, true])
        .show_rows(ui, row_height, members.len(), |ui, range| {
            for (member, name) in &members[range] {
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), row_height),
                    egui::Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                });
                let admin = roles.is_admin(member);
                let changes = roles.changes(member, &ours);
                // The menu's button sits at the row's end, over the row.
                let more = (!changes.is_empty()).then(|| {
                    let spot = Rect::from_center_size(
                        pos2(rect.right() - 14.0, rect.center().y),
                        Vec2::splat(24.0),
                    );
                    let more = ui
                        .interact(spot, ui.id().with(("member-menu", member)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let label =
                        crate::i18n::gettext(locale, "Options for {name}").replace("{name}", name);
                    more.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label)
                    });
                    #[cfg(any(test, feature = "demo"))]
                    {
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(member_menu_id(member), spot));
                        if app.open_member_menu.as_deref() == Some(member.as_str()) {
                            egui::Popup::open_id(ui.ctx(), more.id.with("popup"));
                        }
                    }
                    more
                });
                if ui.is_rect_visible(rect) {
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 6.0, palette.surface_hover);
                    }
                    let picture = app.avatar(member);
                    let avatar = egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 16.0, rect.center().y),
                        egui::Vec2::splat(24.0),
                    );
                    widgets::paint_avatar(
                        ui,
                        &palette,
                        avatar,
                        name.trim_start_matches('~'),
                        member,
                        picture.as_deref(),
                    );
                    // The end of the row: the admin tag and the menu button.
                    let mut end = rect.right() - 4.0;
                    if let Some(more) = &more {
                        let color = if more.hovered() {
                            palette.text
                        } else {
                            palette.secondary
                        };
                        if more.hovered() {
                            ui.painter().circle_filled(
                                more.rect.center(),
                                12.0,
                                palette.surface_active,
                            );
                        }
                        theme::paint_icon(ui, Icon::Ellipsis, more.rect, 16.0, color);
                        end = more.rect.left() - 4.0;
                    }
                    if admin {
                        let tag = widgets::line(
                            ui,
                            &crate::i18n::gettext(locale, "Group admin"),
                            theme::regular(11.5),
                            palette.accent,
                            90.0,
                            1,
                        );
                        let pill = Rect::from_min_size(
                            pos2(
                                end - tag.size().x - 12.0,
                                rect.center().y - tag.size().y / 2.0 - 2.0,
                            ),
                            tag.size() + vec2(12.0, 4.0),
                        );
                        ui.painter()
                            .rect_filled(pill, 6.0, palette.accent.gamma_multiply(0.14));
                        tag.paint(ui, pill.min + vec2(6.0, 2.0), palette.accent);
                        end = pill.left() - 6.0;
                    }
                    let line = widgets::line(
                        ui,
                        name,
                        theme::regular(13.0),
                        palette.text,
                        (end - rect.left() - 34.0).max(20.0),
                        1,
                    );
                    line.paint(
                        ui,
                        egui::pos2(rect.left() + 34.0, rect.center().y - line.size().y / 2.0),
                        palette.text,
                    );
                }
                // The menu opens from its button or a right-click on the row.
                if let Some(more) = &more {
                    let width = member_menu_width(ui, locale, &changes);
                    for popup in [
                        egui::Popup::menu(more),
                        egui::Popup::context_menu(&response),
                    ] {
                        popup
                            .width(width)
                            .frame(widgets::menu_frame(&palette))
                            .show(|ui| {
                                if let Some(change) = member_menu(ui, &palette, locale, &changes) {
                                    chosen = Some((member.clone(), change));
                                    ui.close();
                                }
                            });
                    }
                }
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    open = Some(member.clone());
                }
            }
        });
    app.info_members = Some((id.to_owned(), members));
    if let Some((member, change)) = chosen {
        app.actions.push(match change {
            crate::group_admin::MemberChange::Remove => {
                Action::ShowDialog(Dialog::ConfirmRemoveMember {
                    chat: id.to_owned(),
                    member,
                })
            }
            change => Action::ChangeGroupMember {
                chat: id.to_owned(),
                member,
                change,
            },
        });
    }
    if let Some(member) = open
        && Some(member.as_str()) != app.me.as_deref()
    {
        app.actions.push(Action::OpenInfo(member));
    }
}

/// The "Media, links and docs" row: its count once the listing is in, a
/// chevron, and the newest pictures under it. The row opens the media view;
/// a picture goes to its message.
fn media_row(app: &mut App, ui: &mut egui::Ui, chat: &str, overlay: bool) {
    let palette = app.palette;
    // Taken for the frame rather than cloned: the cells only push actions.
    let listing = app.info_media.take();
    let uris = std::mem::take(&mut app.info_uris);
    let shown = listing.as_ref().filter(|media| media.chat == chat);
    let count = shown.map(|media| (media.listed_count(), media.truncated()));
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let response = response.tab_stop(Stop::InfoControl(MEDIA_ROW_STOP));
    if app.info_focus == Some(InfoFocus::MediaRow) {
        app.info_focus = None;
        response.request_focus();
    }
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, 6.0);
    let title = media_title(app);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &title));
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            // The label sits on the panel's margin, in line with the members
            // header and the pictures under it; the highlight reaches past.
            ui.painter()
                .rect_filled(rect.expand2(vec2(6.0, 0.0)), 6.0, palette.surface_hover);
        }
        ui.painter().text(
            pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            &title,
            theme::regular(13.5),
            palette.secondary,
        );
        let chevron = Rect::from_center_size(
            pos2(rect.right() - 15.0, rect.center().y),
            Vec2::splat(18.0),
        );
        theme::paint_icon(ui, Icon::ChevronRight, chevron, 18.0, palette.dim);
        if let Some((count, cut)) = count {
            // A "+" says the lists were cut, so the count is a floor.
            let count = if cut {
                crate::i18n::gettext(app.locale, "{}+").replace("{}", &count.to_string())
            } else {
                count.to_string()
            };
            ui.painter().text(
                pos2(chevron.left() - 2.0, rect.center().y),
                Align2::RIGHT_CENTER,
                count,
                theme::regular(13.0),
                palette.dim,
            );
        }
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.actions
            .push(Action::ShowInfo(InfoView::Media(MediaTab::Media)));
    }
    if app.info_media_failed {
        failure_line(app, ui);
    }
    if let Some(media) = shown
        && !media.media.is_empty()
    {
        let cell = ((ui.available_width() - 2.0 * GAP) / 3.0).min(110.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (index, message) in media.media.iter().take(3).enumerate() {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                media_cell(
                    app,
                    ui,
                    rect,
                    response,
                    message,
                    uris.get(index).map(String::as_str),
                    overlay,
                );
            }
        });
    }
    app.info_uris = uris;
    app.info_media = listing;
}

/// Says the listing could not be made, with a button that asks again.
fn failure_line(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.horizontal_wrapped(|ui| {
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "Could not list the media."),
            theme::regular(12.5),
            palette.dim,
        );
        if theme::soft_button(
            ui,
            &palette,
            Some(Icon::Refresh),
            &crate::i18n::gettext(app.locale, "Try again"),
            false,
        )
        .tab_stop(Stop::InfoControl(RETRY_STOP))
        .clicked()
        {
            app.actions.push(Action::RetryInfoMedia);
        }
    });
}

/// The media view: a back header, the three tabs, and the tab's list.
fn media_view(app: &mut App, ui: &mut egui::Ui, chat: &str, tab: MediaTab, overlay: bool) {
    let palette = app.palette;
    let back = crate::i18n::gettext(app.locale, "Back");
    let title = media_title(app);
    let focus_back = app.info_focus == Some(InfoFocus::Back);
    if focus_back {
        app.info_focus = None;
    }
    header(
        app,
        ui,
        Icon::ChevronLeft,
        &back,
        &title,
        Action::ShowInfo(InfoView::Overview),
        focus_back,
    );
    // Taken for the frame rather than cloned: the rows only push actions.
    let listing = app.info_media.take();
    let uris = std::mem::take(&mut app.info_uris);
    let shown = listing.as_ref().filter(|media| media.chat == chat);
    Frame::new()
        .inner_margin(Margin::symmetric(MARGIN as i8, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (index, choice) in [
                    MediaTab::Media,
                    MediaTab::Videos,
                    MediaTab::Voice,
                    MediaTab::Docs,
                    MediaTab::Links,
                ]
                .into_iter()
                .enumerate()
                {
                    let count = shown.map_or(0, |media| match choice {
                        MediaTab::Media => media
                            .media
                            .iter()
                            .filter(|m| matches!(m.content, Content::Image { .. }))
                            .count(),
                        MediaTab::Videos => media
                            .media
                            .iter()
                            .filter(|m| matches!(m.content, Content::Video { .. }))
                            .count(),
                        MediaTab::Voice => media.voice.len(),
                        MediaTab::Docs => media.docs.len(),
                        MediaTab::Links => media.links.len(),
                    });
                    let label = tab_label(app, choice);
                    if widgets::filter_chip(ui, &palette, &label, count, choice == tab)
                        .tab_stop(Stop::InfoControl(TAB_STOP + index as u8))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        app.actions.push(Action::ShowInfo(InfoView::Media(choice)));
                    }
                }
                if ui
                    .add_enabled(
                        !app.info_media_pending,
                        egui::Button::new(crate::i18n::gettext(app.locale, "Refresh")),
                    )
                    .tab_stop(Stop::InfoControl(TAB_STOP + 5))
                    .clicked()
                {
                    app.actions.push(Action::RetryInfoMedia);
                }
            });
        });
    ui.painter().hline(
        ui.max_rect().x_range(),
        ui.cursor().top(),
        Stroke::new(1.0, palette.outline),
    );
    match shown {
        Some(media) => {
            // Retain usable cached rows, but never disguise a failed refresh
            // as a successful current listing.
            if app.info_media_failed {
                ui.horizontal(|ui| {
                    ui.add_space(MARGIN);
                    failure_line(app, ui);
                });
            }
            let cut = match tab {
                MediaTab::Media => media.photos_truncated,
                MediaTab::Videos => media.videos_truncated,
                MediaTab::Voice => media.voice_truncated,
                MediaTab::Docs => media.docs_truncated,
                MediaTab::Links => media.links_truncated,
            };
            if cut || media.history_incomplete {
                truncated_note(app, ui);
            }
            match tab {
                MediaTab::Media | MediaTab::Videos => {
                    media_grid(app, ui, media, &uris, overlay, tab)
                }
                MediaTab::Voice => voice_list(app, ui, media, overlay, true),
                MediaTab::Docs => docs_list(app, ui, media, overlay),
                MediaTab::Links => links_list(app, ui, media),
            }
        }
        None if app.info_media_failed => {
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(MARGIN);
                failure_line(app, ui);
            });
        }
        None if app.info_media_pending => {
            ui.add_space(32.0);
            ui.vertical_centered(|ui| theme::spinner(ui, 22.0, palette.secondary));
        }
        None => {}
    }
    // Saved text does not depend on a successful media-metadata response.
    if shown.is_none() && tab == MediaTab::Voice {
        voice_list(
            app,
            ui,
            &ChatMedia {
                chat: chat.to_owned(),
                ..Default::default()
            },
            overlay,
            false,
        );
    }
    app.info_uris = uris;
    app.info_media = listing;
}

/// The chat's pictures and videos, newest first, in square cells as wide as
/// the panel allows. Only the rows on screen are laid out, so only their
/// thumbnails are decoded.
fn media_grid(
    app: &mut App,
    ui: &mut egui::Ui,
    listing: &ChatMedia,
    uris: &[String],
    overlay: bool,
    tab: MediaTab,
) {
    let palette = app.palette;
    let rows: Vec<_> = listing
        .media
        .iter()
        .enumerate()
        .filter(|(_, m)| match tab {
            MediaTab::Videos => matches!(m.content, Content::Video { .. }),
            _ => matches!(m.content, Content::Image { .. }),
        })
        .collect();
    if rows.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::Image,
            &if tab == MediaTab::Videos {
                crate::i18n::gettext(app.locale, "No videos")
            } else {
                crate::i18n::gettext(app.locale, "No photos")
            },
            &crate::i18n::gettext(
                app.locale,
                "Photos and videos shared in this chat will show here.",
            ),
        );
        return;
    }
    let width = ui.available_width() - 2.0 * MARGIN;
    let columns = if width >= 4.0 * 84.0 + 3.0 * GAP {
        4
    } else {
        3
    };
    let cell = (width - (columns - 1) as f32 * GAP) / columns as f32;
    let row_count = rows.len().div_ceil(columns);
    ui.add_space(6.0);
    // `show_rows` reads the spacing from outside its closure.
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    egui::ScrollArea::vertical()
        .id_salt(("info-media-grid", listing.chat.as_str(), tab))
        .auto_shrink([false, false])
        .show_rows(ui, cell + GAP, row_count, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.add_space(MARGIN);
                    for column in 0..columns {
                        let index = row * columns + column;
                        let Some((original_index, message)) = rows.get(index) else {
                            break;
                        };
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                        media_cell(
                            app,
                            ui,
                            rect,
                            response,
                            message,
                            uris.get(*original_index).map(String::as_str),
                            overlay,
                        );
                    }
                });
            }
        });
}

/// One square picture or video: its preview cropped to the square, with a
/// play mark and the length on a video. Clicking it goes to the message.
fn media_cell(
    app: &mut App,
    ui: &mut egui::Ui,
    rect: Rect,
    response: egui::Response,
    message: &Message,
    uri: Option<&str>,
    overlay: bool,
) {
    let palette = app.palette;
    let video = matches!(message.content, Content::Video { .. });
    let seconds = match &message.content {
        Content::Video { seconds, .. } => *seconds,
        _ => None,
    };
    let stamp = crate::util::chat_stamp(app.locale, message.timestamp);
    response.widget_info(|| {
        let what = if video {
            crate::i18n::gettext(app.locale, "Video")
        } else {
            crate::i18n::gettext(app.locale, "Photo")
        };
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{what}, {stamp}"))
    });
    if ui.is_rect_visible(rect) {
        if !thumbnail(ui, &palette, rect, message, uri) {
            ui.painter().rect_filled(rect, 6.0, palette.surface);
            let icon = if video { Icon::Video } else { Icon::Image };
            theme::paint_icon(ui, icon, rect, 22.0, palette.dim);
        }
        if video {
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(30.0));
            ui.painter()
                .circle_filled(disc.center(), 15.0, Color32::from_black_alpha(140));
            theme::paint_icon(ui, Icon::Play, disc, 14.0, Color32::WHITE);
            if let Some(seconds) = seconds {
                let galley = ui.painter().layout_no_wrap(
                    crate::util::duration(seconds),
                    theme::medium(11.0),
                    Color32::WHITE,
                );
                let pad = vec2(4.0, 2.0);
                let label = Rect::from_min_max(
                    rect.max - galley.size() - pad * 2.0 - Vec2::splat(4.0),
                    rect.max - Vec2::splat(4.0),
                );
                ui.painter()
                    .rect_filled(label, 3.0, Color32::from_black_alpha(140));
                ui.painter().galley(label.min + pad, galley, Color32::WHITE);
            }
        }
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, 6.0, Color32::from_white_alpha(24));
        }
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        go_to(app, message, overlay);
    }
}

/// Goes to a listed message. Over a narrow chat the panel would hide it,
/// so the panel closes, as the search pane folds.
fn go_to(app: &mut App, message: &Message, overlay: bool) {
    app.actions.push(Action::OpenMessage {
        chat: message.chat.clone(),
        message: message.id.clone(),
    });
    if overlay {
        app.actions.push(Action::CloseInfo);
    }
}

/// Paints the message's preview cropped to fill `rect`, and reports whether
/// there was one. The archived JPEG preview needs no download; a downloaded
/// picture without one goes through egui's file loader, as in the bubble. A
/// video without one keeps its placeholder: its file is not a picture.
fn thumbnail(
    ui: &egui::Ui,
    palette: &theme::Palette,
    rect: Rect,
    message: &Message,
    uri: Option<&str>,
) -> bool {
    let image = match (&message.thumbnail, uri, &message.content) {
        (Some(bytes), Some(uri), _) => {
            crate::image_cache::include(ui.ctx(), uri, bytes);
            egui::Image::new(uri.to_owned())
        }
        (_, _, Content::Image { media, .. }) if media.path.is_some() => {
            let path = media.path.as_deref().expect("checked");
            widgets::file_image(ui, path)
        }
        _ => return false,
    };
    // The texture's shape is known once it is decoded; until then the cell
    // is a plain surface rather than a stretched placeholder.
    let Ok(egui::load::TexturePoll::Ready { texture }) = image.load_for_size(ui.ctx(), rect.size())
    else {
        ui.painter().rect_filled(rect, 6.0, palette.surface);
        return true;
    };
    // Cover the square: the longer side is cropped at both ends.
    let (width, height) = (texture.size.x.max(1.0), texture.size.y.max(1.0));
    let uv = if width > height {
        let cut = (1.0 - height / width) / 2.0;
        Rect::from_min_max(pos2(cut, 0.0), pos2(1.0 - cut, 1.0))
    } else {
        let cut = (1.0 - width / height) / 2.0;
        Rect::from_min_max(pos2(0.0, cut), pos2(1.0, 1.0 - cut))
    };
    image.uv(uv).corner_radius(6.0).paint_at(ui, rect);
    true
}

/// The chat's documents, newest first: a file icon, the name, and its
/// pages, size and day. A row goes to its message.
fn docs_list(app: &mut App, ui: &mut egui::Ui, listing: &ChatMedia, overlay: bool) {
    let palette = app.palette;
    if listing.docs.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::FileText,
            &crate::i18n::gettext(app.locale, "No documents"),
            &crate::i18n::gettext(app.locale, "Files shared in this chat will show here."),
        );
        return;
    }
    // `show_rows` reads the spacing from outside its closure.
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(("info-docs", listing.chat.as_str()))
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, listing.docs.len(), |ui, range| {
            for message in &listing.docs[range] {
                let Content::Document {
                    media,
                    file_name,
                    pages,
                    ..
                } = &message.content
                else {
                    continue;
                };
                let mut detail = Vec::new();
                if let Some(pages) = pages {
                    detail.push(
                        crate::i18n::ngettext(app.locale, "{} page", "{} pages", *pages)
                            .replace("{}", &pages.to_string()),
                    );
                }
                detail.push(crate::util::bytes(media.size));
                detail.push(crate::util::chat_stamp(app.locale, message.timestamp));
                if item_row(app, ui, Icon::FileText, file_name, &detail.join(" · ")).clicked() {
                    go_to(app, message, overlay);
                }
            }
        });
}

/// Audio/voice clips keep an explicit play/download target and a separate jump.
fn voice_list(
    app: &mut App,
    ui: &mut egui::Ui,
    listing: &ChatMedia,
    overlay: bool,
    metadata_available: bool,
) {
    let saved = app
        .transcript_reader()
        .map(|worker| {
            worker.saved_in_chat(&app.account().id.0, &listing.chat, &app.info_voice_query)
        })
        .unwrap_or_default();
    let loading = app.transcript_reader().is_some_and(|worker| {
        worker.saved_loading(&app.account().id.0, &listing.chat, &app.info_voice_query)
    });
    if metadata_available
        && listing.voice.is_empty()
        && saved.is_empty()
        && !loading
        && app.info_voice_query.is_empty()
        && !app.info_media_failed
        && !app.info_media_pending
    {
        widgets::empty_state(
            ui,
            &app.palette,
            Icon::Mic,
            &crate::i18n::gettext(app.locale, "No voice messages"),
            &crate::i18n::gettext(
                app.locale,
                "Voice and audio messages shared in this chat will show here.",
            ),
        );
        return;
    }
    if app.transcript_reader().is_some_and(|worker| {
        worker.saved_truncated(&app.account().id.0, &listing.chat, &app.info_voice_query)
    }) {
        ui.label(crate::i18n::gettext(app.locale, "Saved transcript results are partial: up to 500 matches and 2 MB of text, with long transcripts clipped. Refine your search or open the message."));
    }
    let transcripts: std::collections::HashMap<_, _> = saved
        .iter()
        .map(|hit| (hit.message_id.as_str(), hit.text.as_str()))
        .collect();
    ui.add(
        egui::TextEdit::singleline(&mut app.info_voice_query)
            .hint_text(crate::i18n::gettext(
                app.locale,
                "Search saved voice transcripts",
            ))
            .desired_width(f32::INFINITY),
    )
    .tab_stop(Stop::InfoControl(26));
    ui.label(crate::i18n::gettext(
        app.locale,
        "Only saved transcripts are searched. Searching never starts transcription.",
    ));
    let query = crate::util::search_key(app.info_voice_query.trim());
    let matching = saved.len();
    if loading {
        ui.label(crate::i18n::gettext(
            app.locale,
            "Loading saved transcripts…",
        ));
    } else if matching == 0 && !query.is_empty() {
        ui.label(crate::i18n::gettext(
            app.locale,
            "No saved transcripts match.",
        ));
    }
    egui::ScrollArea::vertical()
        .id_salt(("info-voice", &listing.chat))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, message) in listing.voice.iter().enumerate() {
                let transcript = transcripts.get(message.id.as_str()).copied();
                if !query.is_empty() && transcript.is_none() {
                    continue;
                }
                let Content::Audio {
                    media,
                    seconds,
                    voice_note,
                    ..
                } = &message.content
                else {
                    continue;
                };
                let status = app.player.status(&message.id);
                let playing = status.state == crate::audio::State::Playing;
                Frame::new()
                    .inner_margin(Margin::symmetric(MARGIN as i8, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let label = if playing {
                                crate::i18n::gettext(app.locale, "Pause")
                            } else if media.path.is_none() {
                                crate::i18n::gettext(app.locale, "Download")
                            } else {
                                crate::i18n::gettext(app.locale, "Play")
                            };
                            // Keep the focused control in the Tab order while
                            // downloading. Disabling it would drop focus before
                            // the reader can Tab to Go to chat.
                            let play = ui
                                .add(egui::Button::new(label).min_size(vec2(70.0, 40.0)))
                                .tab_stop(Stop::InfoVoice(index as u16, 0));
                            theme::reveal_focus(&play);
                            if play.clicked()
                                && media.state != crate::model::MediaState::Downloading
                            {
                                if let Some(path) = &media.path {
                                    // A member's info pane may be open over a different chat.
                                    // Set the originating chat explicitly before playback.
                                    app.actions.push(Action::PlayInfoVoice {
                                        chat: message.chat.clone(),
                                        message: message.id.clone(),
                                        path: path.clone(),
                                    });
                                } else {
                                    app.actions.push(Action::Download {
                                        manual: true,
                                        card: None,
                                        chat: message.chat.clone(),
                                        message: message.id.clone(),
                                    });
                                }
                            }
                            ui.vertical(|ui| {
                                ui.label(if *voice_note {
                                    crate::i18n::gettext(app.locale, "Voice message")
                                } else {
                                    crate::i18n::gettext(app.locale, "Audio")
                                });
                                ui.label(format!(
                                    "{} · {}",
                                    seconds.map(crate::util::duration).unwrap_or_default(),
                                    crate::util::chat_stamp(app.locale, message.timestamp)
                                ));
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(78.0);
                            let jump = ui
                                .small_button(crate::i18n::gettext(app.locale, "Go to chat"))
                                .tab_stop(Stop::InfoVoice(index as u16, 1));
                            theme::reveal_focus(&jump);
                            if jump.clicked() {
                                go_to(app, message, overlay);
                            }
                            if let crate::model::MediaState::Failed(_) = &media.state {
                                ui.label(crate::i18n::gettext(
                                    app.locale,
                                    "Download failed. Retry.",
                                ));
                            } else if media.state == crate::model::MediaState::Downloading {
                                theme::spinner(ui, 14.0, app.palette.secondary);
                            }
                        });
                        if let Some(text) = transcript {
                            saved_transcript(app, ui, &message.id, text, index);
                        } else {
                            ui.label(crate::i18n::gettext(app.locale, "No saved transcript"));
                        }
                    });
                ui.separator();
            }
            let outside: Vec<_> = saved
                .iter()
                .filter(|hit| {
                    !listing
                        .voice
                        .iter()
                        .any(|message| message.id == hit.message_id)
                })
                .collect();
            for (offset, hit) in outside
                .iter()
                .take(crate::model::MEDIA_LIST_LIMIT)
                .enumerate()
            {
                let index = listing.voice.len() + offset;
                ui.label(crate::i18n::gettext(app.locale, "Saved voice transcript"));
                if ui
                    .small_button(crate::i18n::gettext(app.locale, "Go to chat"))
                    .tab_stop(Stop::InfoVoice(index as u16, 1))
                    .clicked()
                {
                    app.actions.push(Action::OpenMessage {
                        chat: listing.chat.clone(),
                        message: hit.message_id.clone(),
                    });
                    if overlay {
                        app.actions.push(Action::CloseInfo);
                    }
                }
                saved_transcript(app, ui, &hit.message_id, &hit.text, index);
                ui.separator();
            }
            if outside.len() > crate::model::MEDIA_LIST_LIMIT {
                ui.label(crate::i18n::gettext(
                    app.locale,
                    "Only the newest saved matches are listed. Refine your search.",
                ));
            }
        });
}

fn saved_transcript(app: &mut App, ui: &mut egui::Ui, id: &str, text: &str, index: usize) {
    let expanded = app.info_voice_expanded.contains(id);
    let label = if expanded {
        crate::i18n::gettext(app.locale, "Hide transcript")
    } else {
        crate::i18n::gettext(app.locale, "Expand transcript")
    };
    let toggle = ui.button(label).tab_stop(Stop::InfoVoice(index as u16, 2));
    theme::reveal_focus(&toggle);
    if toggle.clicked() && !app.info_voice_expanded.remove(id) {
        app.info_voice_expanded.insert(id.to_owned());
    }
    if expanded {
        ui.add(egui::Label::new(text).wrap().selectable(true));
    } else if !app.info_voice_query.trim().is_empty() {
        let preview = crate::transcriber::preview(text, &app.info_voice_query);
        ui.add(egui::Label::new(preview).wrap());
    }
}

/// The web links written in the chat, newest first: the preview's title or
/// the address, and the site. A row opens the address in the browser.
fn links_list(app: &mut App, ui: &mut egui::Ui, listing: &ChatMedia) {
    let palette = app.palette;
    if listing.links.is_empty() {
        widgets::empty_state(
            ui,
            &palette,
            Icon::ExternalLink,
            &crate::i18n::gettext(app.locale, "No links"),
            &crate::i18n::gettext(app.locale, "Links shared in this chat will show here."),
        );
        return;
    }
    // `show_rows` reads the spacing from outside its closure.
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(("info-links", listing.chat.as_str()))
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, listing.links.len(), |ui, range| {
            for link in &listing.links[range] {
                let title = link.title.as_deref().unwrap_or(&link.url);
                let detail = format!(
                    "{} · {}",
                    domain(&link.url),
                    crate::util::chat_stamp(app.locale, link.timestamp)
                );
                if item_row(app, ui, Icon::ExternalLink, title, &detail).clicked() {
                    app.actions.push(Action::OpenUrl(link.url.clone()));
                }
            }
        });
}

/// One document or link row: an icon in a tile, a title, and a detail line.
/// A pointer and accessibility target, like a chat row, not a Tab stop.
fn item_row(
    app: &mut App,
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    detail: &str,
) -> egui::Response {
    let palette = app.palette;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{title}, {detail}"))
    });
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, palette.surface_hover);
        }
        let tile = Rect::from_center_size(
            pos2(rect.left() + MARGIN + 20.0, rect.center().y),
            Vec2::splat(40.0),
        );
        ui.painter().rect_filled(tile, 8.0, palette.surface);
        theme::paint_icon(ui, icon, tile, 20.0, palette.secondary);
        let left = tile.right() + 12.0;
        let width = rect.right() - MARGIN - left;
        let name = widgets::line(ui, title, theme::medium(13.5), palette.text, width, 1);
        name.paint(ui, pos2(left, rect.top() + 12.0), palette.text);
        let line = widgets::line(ui, detail, theme::regular(12.0), palette.dim, width, 1);
        line.paint(ui, pos2(left, rect.top() + 33.0), palette.dim);
        ui.painter().hline(
            left..=rect.right() - MARGIN,
            rect.bottom() - 0.5,
            Stroke::new(1.0, palette.outline),
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Says the open tab's list was cut, above it, when the archive held more
/// than it carries.
fn truncated_note(app: &App, ui: &mut egui::Ui) {
    let palette = app.palette;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(MARGIN);
        let line = widgets::line(
            ui,
            &crate::i18n::gettext(app.locale, "Only the newest items are listed."),
            theme::regular(12.0),
            palette.dim,
            ui.available_width() - MARGIN,
            2,
        );
        let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
        line.paint(ui, rect.min, palette.dim);
    });
    ui.add_space(4.0);
}

/// A tab's label. The words are short, so each carries the context that
/// tells a translator where it sits.
pub fn tab_label(app: &App, tab: MediaTab) -> String {
    match tab {
        MediaTab::Media => crate::i18n::pgettext(app.locale, "info tab", "Photos"),
        MediaTab::Videos => crate::i18n::pgettext(app.locale, "info tab", "Videos"),
        MediaTab::Voice => crate::i18n::pgettext(app.locale, "info tab", "Voice"),
        MediaTab::Docs => crate::i18n::pgettext(app.locale, "info tab", "Docs"),
        MediaTab::Links => crate::i18n::pgettext(app.locale, "info tab", "Links"),
    }
    .into_owned()
}

/// The host an address opens, without a leading `www.`. It is parsed, not
/// sliced, so userinfo such as `bank.example@` cannot pose as the site.
pub fn domain(url: &str) -> String {
    let parsed = reqwest::Url::parse(url)
        .or_else(|_| reqwest::Url::parse(&format!("https://{url}")))
        .ok();
    match parsed.as_ref().and_then(reqwest::Url::host_str) {
        Some(host) => host.trim_start_matches("www.").to_owned(),
        None => url.to_owned(),
    }
}

/// A row that leads somewhere: an icon in a round tile, a label, and a
/// chevron, as the panel's "Group permissions" and "Add members".
fn nav_row(app: &mut App, ui: &mut egui::Ui, icon: Icon, label: &str, stop: u8) -> egui::Response {
    let palette = app.palette;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let response = response.tab_stop(Stop::InfoControl(stop));
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, 6.0);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter()
                .rect_filled(rect.expand2(vec2(6.0, 0.0)), 6.0, palette.surface_hover);
        }
        let tile =
            Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(32.0));
        ui.painter()
            .circle_filled(tile.center(), 16.0, palette.accent.gamma_multiply(0.16));
        theme::paint_icon(ui, icon, tile, 17.0, palette.accent);
        let line = widgets::line(
            ui,
            label,
            theme::medium(13.5),
            palette.text,
            rect.width() - 70.0,
            1,
        );
        line.paint(
            ui,
            pos2(tile.right() + 10.0, rect.center().y - line.size().y / 2.0),
            palette.text,
        );
        let chevron = Rect::from_center_size(
            pos2(rect.right() - 15.0, rect.center().y),
            Vec2::splat(18.0),
        );
        theme::paint_icon(ui, Icon::ChevronRight, chevron, 18.0, palette.dim);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The group's invite link: the address, Copy link, and for admins Reset
/// link. It is asked for the first time the row is drawn.
fn invite_link(app: &mut App, ui: &mut egui::Ui, id: &str, can_reset: bool) {
    use crate::group_admin::LinkState;
    let palette = app.palette;
    let locale = app.locale;
    let state = app
        .info_invite
        .as_ref()
        .filter(|(chat, _)| chat == id)
        .map(|(_, state)| state.clone());
    if state.is_none() {
        app.actions.push(Action::FetchInviteLink(id.to_owned()));
    }
    let state = state.unwrap_or(LinkState::Loading);
    let response = ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        ui.painter()
            .circle_filled(tile.center(), 16.0, palette.accent.gamma_multiply(0.16));
        theme::paint_icon(ui, Icon::Link, tile, 17.0, palette.accent);
        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            theme::text(
                ui,
                crate::i18n::gettext(locale, "Invite via link"),
                theme::medium(13.5),
                palette.text,
            );
            match &state {
                LinkState::Loading => {
                    ui.horizontal(|ui| {
                        theme::spinner(ui, 12.0, palette.secondary);
                        theme::text(
                            ui,
                            crate::i18n::gettext(locale, "Getting the link…"),
                            theme::regular(12.5),
                            palette.dim,
                        );
                    });
                }
                LinkState::Known(link) => {
                    theme::selectable_text(
                        ui,
                        link.as_str(),
                        theme::regular(12.5),
                        palette.secondary,
                    );
                }
                LinkState::Failed(failure) => {
                    theme::paragraph(
                        ui,
                        failure.link_message(locale),
                        theme::regular(12.5),
                        palette.dim,
                    );
                }
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                match &state {
                    LinkState::Failed(_) => {
                        let retry = crate::i18n::gettext(locale, "Try again");
                        if theme::soft_button(ui, &palette, Some(Icon::Refresh), &retry, false)
                            .tab_stop(Stop::InfoControl(COPY_LINK_STOP))
                            .clicked()
                        {
                            app.actions.push(Action::FetchInviteLink(id.to_owned()));
                        }
                    }
                    _ => {
                        let known = matches!(state, LinkState::Known(_));
                        let copy = crate::i18n::gettext(locale, "Copy link");
                        let copied = ui
                            .add_enabled_ui(known, |ui| {
                                theme::soft_button(ui, &palette, Some(Icon::Copy), &copy, false)
                                    .tab_stop(Stop::InfoControl(COPY_LINK_STOP))
                            })
                            .inner;
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(copy_link_id(), copied.rect));
                        if copied.clicked() {
                            app.actions.push(Action::CopyInviteLink(id.to_owned()));
                        }
                    }
                }
                if can_reset {
                    let reset = crate::i18n::gettext(locale, "Reset link");
                    let loading = matches!(state, LinkState::Loading);
                    let button = ui
                        .add_enabled_ui(!loading, |ui| {
                            theme::soft_button(ui, &palette, Some(Icon::RotateLeft), &reset, false)
                                .tab_stop(Stop::InfoControl(RESET_LINK_STOP))
                        })
                        .inner;
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(reset_link_id(), button.rect));
                    if button.clicked() {
                        app.actions
                            .push(Action::ShowDialog(Dialog::ConfirmResetInviteLink(
                                id.to_owned(),
                            )));
                    }
                }
            });
        });
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(invite_link_id(), response.response.rect));
}

/// The member menu's items for `changes`, returning the one picked.
fn member_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: crate::i18n::Locale,
    changes: &[crate::group_admin::MemberChange],
) -> Option<crate::group_admin::MemberChange> {
    let mut picked = None;
    for change in changes {
        let (icon, label) = member_menu_item(locale, *change);
        if widgets::menu_item(ui, palette, Some(icon), &label) {
            picked = Some(*change);
        }
    }
    picked
}

fn member_menu_item(
    locale: crate::i18n::Locale,
    change: crate::group_admin::MemberChange,
) -> (Icon, String) {
    use crate::group_admin::MemberChange;
    match change {
        MemberChange::Promote => (
            Icon::Shield,
            crate::i18n::gettext(locale, "Make group admin").into_owned(),
        ),
        MemberChange::Demote => (
            Icon::ShieldOff,
            crate::i18n::gettext(locale, "Dismiss as admin").into_owned(),
        ),
        MemberChange::Remove => (
            Icon::UserMinus,
            crate::i18n::gettext(locale, "Remove from group").into_owned(),
        ),
    }
}

fn member_menu_width(
    ui: &egui::Ui,
    locale: crate::i18n::Locale,
    changes: &[crate::group_admin::MemberChange],
) -> f32 {
    let labels: Vec<String> = changes
        .iter()
        .map(|change| member_menu_item(locale, *change).1)
        .collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    widgets::menu_width(ui, &labels, true)
}

/// The group's permissions, for its admins: what members may do, as
/// WhatsApp's own "Group permissions" lists it. A switch moves once
/// WhatsApp accepts the change.
fn permissions_view(app: &mut App, ui: &mut egui::Ui, chat: &str) {
    use crate::group_admin::Permission;
    let palette = app.palette;
    let locale = app.locale;
    let back = crate::i18n::gettext(locale, "Back");
    let title = crate::i18n::gettext(locale, "Group permissions");
    let focus_back = app.info_focus == Some(InfoFocus::Back);
    if focus_back {
        app.info_focus = None;
    }
    header(
        app,
        ui,
        Icon::ChevronLeft,
        &back,
        &title,
        Action::ShowInfo(InfoView::Overview),
        focus_back,
    );
    let values: Vec<(Permission, Option<bool>)> = app
        .chat(chat)
        .map(|row| {
            Permission::ALL
                .iter()
                .map(|permission| (*permission, permission.value(row)))
                .collect()
        })
        .unwrap_or_default();
    let saving = app.group_saving.contains(chat);
    let mut changed = None;
    egui::ScrollArea::vertical()
        .id_salt(("group-permissions", chat))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin::symmetric(MARGIN as i8, 12))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (index, (permission, value)) in values.iter().enumerate() {
                        if index == 0 || *permission == Permission::ApproveMembers {
                            if index > 0 {
                                ui.add_space(8.0);
                            }
                            let heading = if *permission == Permission::ApproveMembers {
                                crate::i18n::gettext(locale, "Admins can:")
                            } else {
                                crate::i18n::gettext(locale, "Members can:")
                            };
                            theme::text(ui, heading, theme::medium(12.5), palette.secondary);
                        }
                        let stop = TAB_STOP + index as u8;
                        if let Some(members) =
                            permission_row(app, ui, *permission, *value, !saving, stop)
                        {
                            changed = Some((*permission, members));
                        }
                    }
                    if saving {
                        theme::text(
                            ui,
                            crate::i18n::gettext(locale, "Saving…"),
                            theme::regular(12.5),
                            palette.dim,
                        );
                    }
                });
        });
    if let Some((permission, members)) = changed {
        app.actions.push(Action::SetGroupPermission {
            chat: chat.to_owned(),
            permission,
            members,
        });
    }
}

/// One permission: its label and line, and a switch. Returns the value
/// asked for when the switch is turned.
fn permission_row(
    app: &App,
    ui: &mut egui::Ui,
    permission: crate::group_admin::Permission,
    value: Option<bool>,
    enabled: bool,
    stop: u8,
) -> Option<bool> {
    let palette = app.palette;
    let label = permission.label(app.locale);
    let description = permission.description(app.locale);
    let mut turned = None;
    let row = ui.horizontal(|ui| {
        let switch_room = 52.0;
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - switch_room).max(80.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            let width = ui.available_width();
            let title = widgets::line(ui, &label, theme::medium(14.0), palette.text, width, 2);
            let (spot, _) = ui.allocate_exact_size(title.size(), Sense::hover());
            title.paint(ui, spot.min, palette.text);
            let line = widgets::line(
                ui,
                &description,
                theme::regular(12.5),
                palette.secondary,
                width,
                usize::MAX,
            );
            let (spot, _) = ui.allocate_exact_size(line.size(), Sense::hover());
            line.paint(ui, spot.min, palette.secondary);
        });
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let mut on = value.unwrap_or(false);
            let response = ui
                .add_enabled_ui(enabled && value.is_some(), |ui| {
                    widgets::switch(ui, &palette, &mut on).tab_stop(Stop::InfoControl(stop))
                })
                .inner;
            theme::reveal_focus(&response);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), on, &label)
            });
            ui.ctx()
                .data_mut(|data| data.insert_temp(permission_switch_id(permission), response.rect));
            if response.changed() {
                turned = Some(on);
            }
        });
    });
    let _ = row;
    ui.add_space(4.0);
    turned
}

/// Where the "Group permissions" row was drawn, for interaction tests.
pub fn permissions_row_id() -> egui::Id {
    egui::Id::new("group-permissions-row")
}

/// Where the "Add members" row was drawn, for interaction tests.
pub fn add_members_row_id() -> egui::Id {
    egui::Id::new("group-add-members-row")
}

/// Where the invite link block was drawn, for interaction tests.
pub fn invite_link_id() -> egui::Id {
    egui::Id::new("group-invite-link")
}

/// Where Copy link was drawn, for interaction tests.
pub fn copy_link_id() -> egui::Id {
    egui::Id::new("group-copy-link")
}

/// Where Reset link was drawn, for interaction tests.
pub fn reset_link_id() -> egui::Id {
    egui::Id::new("group-reset-link")
}

/// Where a permission's switch was drawn, for interaction tests.
pub fn permission_switch_id(permission: crate::group_admin::Permission) -> egui::Id {
    egui::Id::new(("group-permission", permission))
}

/// Where a member's menu button was drawn, for interaction tests.
#[cfg(any(test, feature = "demo"))]
pub fn member_menu_id(member: &str) -> egui::Id {
    egui::Id::new(("group-member-menu", member))
}

/// Where the pencil that renames a group was drawn, for interaction tests.
pub fn group_name_button_id() -> egui::Id {
    egui::Id::new("group-name-edit")
}

/// Where the group photo that opens its menu was drawn, for interaction tests.
pub fn group_photo_id() -> egui::Id {
    egui::Id::new("group-photo")
}

/// The group's big photo, which opens a menu to change or remove it.
fn group_photo(
    app: &App,
    ui: &mut egui::Ui,
    name: &str,
    id: &str,
    size: f32,
    picture: Option<&std::path::Path>,
) -> Option<Action> {
    let palette = app.palette;
    let label = crate::i18n::gettext(app.locale, "Change group photo");
    let response = widgets::clickable_avatar(ui, &palette, name, id, size, picture, &label)
        .tab_stop(Stop::InfoControl(PHOTO_STOP))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label.as_ref());
    ui.ctx()
        .data_mut(|data| data.insert_temp(group_photo_id(), response.rect));
    let change = crate::i18n::gettext(app.locale, "Change photo");
    let remove = crate::i18n::gettext(app.locale, "Remove photo");
    let width = widgets::menu_width(ui, &[change.as_ref(), remove.as_ref()], true);
    let mut chosen = None;
    egui::Popup::menu(&response)
        .width(width)
        .frame(widgets::menu_frame(&palette))
        .show(|ui| {
            if widgets::menu_item(ui, &palette, Some(Icon::Image), &change) {
                chosen = Some(Action::PickGroupPicture(id.to_owned()));
                ui.close();
            }
            // Only a photo that is there can be removed.
            if picture.is_some() && widgets::menu_item(ui, &palette, Some(Icon::Trash), &remove) {
                chosen = Some(Action::RemoveGroupPicture(id.to_owned()));
                ui.close();
            }
        });
    chosen
}

/// The group name being typed. Returns `Some(true)` when Enter or the check
/// submits it, `Some(false)` when the cross cancels it.
fn group_name_field(app: &App, ui: &mut egui::Ui, draft: &mut String) -> Option<bool> {
    let palette = app.palette;
    let mut outcome = None;
    ui.horizontal(|ui| {
        let buttons = 2.0 * (18.0 + 12.0) + 2.0 * ui.spacing().item_spacing.x;
        let width = 240.0_f32.min(ui.available_width() - buttons);
        ui.add_space(((ui.available_width() - width - buttons) / 2.0).max(0.0));
        let format = egui::TextFormat::simple(theme::semibold(15.0), palette.text);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            crate::bidi::layout_field(ui, text.as_str(), &format, wrap)
        };
        let align = if crate::bidi::base_rtl(draft) {
            Align::RIGHT
        } else {
            Align::LEFT
        };
        let hint = crate::i18n::gettext(app.locale, "Group name");
        let field = Frame::new()
            .fill(palette.surface)
            .corner_radius(CornerRadius::same(theme::RADIUS))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(draft)
                        .id(group_name_field_id())
                        .hint_text(
                            egui::RichText::new(hint.as_ref())
                                .color(palette.dim)
                                .font(theme::semibold(15.0)),
                        )
                        .font(theme::semibold(15.0))
                        .text_color(palette.text)
                        .frame(Frame::NONE)
                        // WhatsApp refuses longer names.
                        .char_limit(crate::model::GROUP_NAME_LIMIT)
                        .desired_width(width - 20.0)
                        .horizontal_align(align)
                        .layouter(&mut layouter),
                )
            });
        theme::focus_outline(
            ui,
            field.inner.id,
            field.response.rect,
            f32::from(theme::RADIUS),
        );
        // Read before focus is requested again below: egui answers
        // `lost_focus` from the current focus, not from this frame's input.
        if field.inner.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            outcome = Some(true);
        } else if ui.memory(|memory| memory.focused().is_none()) {
            field.inner.request_focus();
        }
        if theme::icon_button(
            ui,
            Icon::Check,
            18.0,
            palette.secondary,
            palette.accent,
            &crate::i18n::gettext(app.locale, "Save name (Enter)"),
        )
        .clicked()
        {
            outcome = Some(true);
        }
        if theme::icon_button(
            ui,
            Icon::X,
            18.0,
            palette.secondary,
            palette.text,
            &crate::i18n::gettext(app.locale, "Cancel (Escape)"),
        )
        .clicked()
        {
            outcome = Some(false);
        }
    });
    outcome
}

/// The group name editor's text field.
pub fn group_name_field_id() -> egui::Id {
    egui::Id::new("group-name-field")
}

#[cfg(test)]
mod tests {
    use super::domain;

    #[test]
    fn a_links_site_drops_the_scheme_the_www_and_the_path() {
        assert_eq!(domain("https://spotifast.rocks/"), "spotifast.rocks");
        assert_eq!(
            domain("https://www.rust-lang.org/learn?x=1"),
            "rust-lang.org"
        );
        assert_eq!(domain("engine.rocks#top"), "engine.rocks");
    }

    #[test]
    fn a_links_site_is_the_host_the_browser_opens_not_its_userinfo() {
        assert_eq!(
            domain("https://bank.example@attacker.example/path"),
            "attacker.example"
        );
        assert_eq!(
            domain("https://user:pass@www.attacker.example:8080/"),
            "attacker.example"
        );
    }
}

#[cfg(test)]
mod avatar_focus_regression {
    use super::*;
    #[test]
    fn voice_refresh_and_search_have_distinct_focus_stops() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("info-voice"));
        let ctx = egui::Context::default();
        app.attach(&ctx);
        for _ in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, 900.0))),
                    ..Default::default()
                },
                |ui| {
                    app.background_frame(ui.ctx());
                    app.frame_ui(ui);
                },
            );
            output.textures_delta.clear();
        }
        let stops = super::super::focus::stops(&ctx);
        assert!(
            stops.iter().any(|(stop, _)| *stop == Stop::InfoControl(25)),
            "Voice Refresh remains in actual Tab order"
        );
        assert!(
            stops.iter().any(|(stop, _)| *stop == Stop::InfoControl(26)),
            "Voice search remains in actual Tab order"
        );
        let refresh = stops
            .iter()
            .find(|(stop, _)| *stop == Stop::InfoControl(25))
            .unwrap()
            .1;
        let search = stops
            .iter()
            .find(|(stop, _)| *stop == Stop::InfoControl(26))
            .unwrap()
            .1;
        assert_ne!(refresh, search);
    }
}

#[cfg(test)]
mod section_control_tests {
    use super::*;

    fn painted(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::epaint::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    /// Every text a full frame paints, with the Info panel open or closed.
    fn frame_texts(flag: Option<&str>) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, flag);
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let mut texts = Vec::new();
        for _ in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, 900.0))),
                    ..Default::default()
                },
                |ui| {
                    app.background_frame(ui.ctx());
                    app.frame_ui(ui);
                },
            );
            texts = painted(&output.shapes);
            output.textures_delta.clear();
        }
        texts
    }

    #[test]
    fn the_section_control_lives_in_the_info_panel_and_not_in_the_chat_header() {
        let open = frame_texts(Some("info"));
        // The Info panel's labelled row only: it reads "Section" over the
        // name, and no "Section: name" chip is drawn in the header.
        let count = |texts: &[String]| texts.iter().filter(|text| *text == "Section").count();
        assert_eq!(
            count(&open),
            1,
            "Section control belongs to the Info panel alone: {open:?}"
        );
        assert!(
            !open.iter().any(|text| text.starts_with("Section: ")),
            "no Section chip: {open:?}"
        );
    }
}
