//! The open chat: its header, the messages, and the composer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, AtomExt as _, Color32, CornerRadius, Frame, Key, KeyboardShortcut, Layout,
    Margin, Modifiers, Rect, Sense, Stroke, Vec2, pos2, vec2,
};

use crate::animation;
use crate::app::{App, Conversation, JumpHighlight, KeyScroll, RowHeight};
use crate::geo::Spot;
use crate::markup;
use crate::model::{
    Action, Chat, ChatId, Content, Delivery, Dialog, LinkPreview, Media, MediaState, Message,
    PickerTab, Scroll,
};
use crate::theme::{self, Icon, Palette};
use crate::wallpaper;

use super::focus::{self, Stop, TabStop};
use super::widgets;

/// Group-message avatar size.
const SENDER_AVATAR: f32 = 28.0;
const BODY_SIZE: f32 = widgets::MESSAGE_TEXT_SIZE;
/// Extra space above the first message of a run from one side. With the
/// list's 3 points between rows, runs stand 8 points apart and a run's
/// bubbles 3, Messages' own spacing on the Mac
/// (`CKUIBehaviorMac.balloonNonContiguousSpace` and
/// `balloonContiguousSpace`).
const RUN_GAP: f32 = 10.0;
/// Shared bubble cap across skins.
const MESSAGES_WIDTH_SHARE: f32 = 0.72;
const WHATSAPP_WIDTH_SHARE: f32 = 0.72;
/// Transcript side margin, shared across skins.
const MESSAGES_SIDE_MARGIN: i8 = 18;
/// The transcript's side margin in WhatsApp's style.
const WHATSAPP_SIDE_MARGIN: i8 = 18;

/// The transcript's side margin in this skin: from the chat's edge to a
/// bubble tail's tip, the message column's outermost edge. The composer
/// keeps it on three sides, so its field lines up with the column: its
/// right edge with an outgoing tail's tip, its left with an incoming one's.
pub(crate) fn transcript_side(palette: &Palette) -> i8 {
    if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_SIDE_MARGIN
    } else {
        WHATSAPP_SIDE_MARGIN
    }
}
/// Content padding, shared across skins.
const MESSAGES_BUBBLE_MARGIN: Margin = Margin {
    left: 10,
    right: 10,
    top: 6,
    bottom: 5,
};
/// The side of a selecting row's check box, and the column that holds it.
const SELECT_BOX: f32 = 18.0;
const SELECT_GUTTER: f32 = SELECT_BOX + 14.0;
/// Footer label on an outgoing message that failed to send.
const NOT_SENT: &str = "Not sent";
const NOT_SENT_HINT: &str =
    "This message could not be sent, and Solmu will not retry it. Send it again yourself.";

/// Same compact outlined-cell language as the chat-list queue controls.
pub(crate) fn header_icon(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: Icon,
    active: bool,
    label: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    ui.painter().rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, palette.outline),
        egui::StrokeKind::Inside,
    );
    if active || response.hovered() {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            2.0,
            palette
                .accent
                .gamma_multiply(if active { 0.22 } else { 0.10 }),
        );
    }
    theme::paint_icon(
        ui,
        icon,
        rect,
        18.0,
        if active {
            palette.accent
        } else {
            palette.secondary
        },
    );
    theme::focus_outline(ui, response.id, rect, 3.0);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), active, label)
    });
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Background update failures remain visible without taking transcript space.
/// Full diagnostics are available on click, not painted across messages.
pub(crate) fn connection_status(app: &App, ui: &mut egui::Ui, chats: &[&str]) {
    let errors: Vec<_> = chats
        .iter()
        .filter_map(|id| {
            app.beeper_live_errors.get(*id).map(|error| {
                let network = app
                    .chat(id)
                    .map(|chat| chat.network.as_deref().unwrap_or(&chat.name))
                    .unwrap_or("Chat");
                (network, error)
            })
        })
        .collect();
    if errors.is_empty() {
        return;
    }
    let mut palette = app.conversation_palette();
    palette.secondary = palette.warning;
    let response = header_icon(
        ui,
        &palette,
        Icon::CircleAlert,
        false,
        "Connection status: updates may be incomplete. Click for details.",
    );
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::new("chat-connection-status"), response.rect));
    egui::Popup::menu(&response).show(|ui| {
        ui.set_max_width(360.0);
        ui.strong("Connection status");
        ui.label(
            "Some new messages may be missing. Retrying automatically; loaded messages are kept.",
        );
        for (network, error) in errors {
            ui.separator();
            ui.strong(network);
            ui.add(egui::Label::new(error).wrap());
        }
    });
}

/// Does a modifier gesture end the hover grid? Holding Ctrl or Cmd alone is the
/// start of a grid shortcut, so only a modified click ends it.
fn modifier_gesture_dismisses_grid(modifier_held: bool, primary_pressed: bool) -> bool {
    modifier_held && primary_pressed
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    // Modifier gestures belong to message selection/navigation, before any
    // retained foreground area can participate in this frame's hit testing.
    let (held, pressed) = ui.input(|i| {
        (
            i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift,
            i.pointer.primary_pressed(),
        )
    });
    if modifier_gesture_dismisses_grid(held, pressed) {
        if hover_grid_open(ui.ctx())
            && pressed
            && let Some(pos) = ui.input(|i| i.pointer.interact_pos())
        {
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("grid-modified-press"), pos));
        }
        dismiss_hover_grid(ui.ctx());
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("hover-grid-scope"),
            (app.open_chat.clone(), app.account().id.0.clone()),
        )
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("hover-grid-reduce-motion"),
            app.settings.reduce_motion,
        )
    });
    show_inner(app, ui);
    let mut actions = Vec::new();
    let snapshot = ui
        .ctx()
        .data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()));
    if let Some(mut snapshot) = snapshot {
        if snapshot.counts.is_empty() {
            snapshot.counts = std::sync::Arc::new(
                app.conversations
                    .iter()
                    .map(|(id, c)| {
                        (
                            id.clone(),
                            c.messages.iter().map(|m| m.id.clone()).collect(),
                        )
                    })
                    .collect(),
            );
            ui.ctx()
                .data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot.clone()));
        }
        // Navigation/account changes are explicit user actions. Never let an
        // old overlay route a click into a different chat or account.
        let valid = app.open_chat == snapshot.open_chat
            && app.account().id.0 == snapshot.account
            && app.chat(&snapshot.chat.id).is_some_and(|chat| {
                !chat.locked
                    && chat.backend_origin == snapshot.chat.backend_origin
                    && chat.backend_account == snapshot.chat.backend_account
            });
        if valid && !egui::Popup::is_any_open(ui.ctx()) {
            finish_hover_grid(ui.ctx(), &mut actions);
            for action in actions {
                if let Action::Reply(id) = action {
                    if !super::merged::reply_to_hover_target(app, ui.ctx(), &snapshot.chat, &id) {
                        app.actions.push(Action::Reply(id));
                    }
                } else {
                    app.actions.push(action);
                }
            }
        } else {
            dismiss_hover_grid(ui.ctx());
        }
    }
    paint_grid_feedback(ui.ctx());
    if ui.input(|i| !i.pointer.primary_down()) {
        ui.ctx()
            .data_mut(|d| d.remove::<egui::Pos2>(egui::Id::new("grid-modified-press")));
    }
}
fn grid_modified_click(ui: &egui::Ui, response: &egui::Response) -> bool {
    let pressed = ui
        .ctx()
        .data(|d| d.get_temp::<egui::Pos2>(egui::Id::new("grid-modified-press")));
    pressed.is_some_and(|p| response.rect.contains(p))
        && ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| response.rect.contains(p))
        })
        && response.rect.intersects(ui.clip_rect())
}
fn show_inner(app: &mut App, ui: &mut egui::Ui) {
    let Some(chat) = app.current_chat().cloned() else {
        if theme::chrome_in_headers(ui.ctx()) {
            super::banner(app, ui);
        }
        empty(app, ui);
        return;
    };
    // The merged-person view is still this account's conversation: it gets
    // the same wallpaper and theme as the unmerged one.
    wallpaper::paint(ui, &app.conversation_wallpaper());
    if super::merged::show(app, ui, &chat) {
        return;
    }
    // Establish thread ownership before deciding where the composer lives.
    // Seeding it later in messages can register the same composer first on
    // the background layer and then on the thread layer in one frame.
    super::reply_threads::begin(app, ui, std::slice::from_ref(&chat.id));
    // On a vibrant window the messages scroll on under the header, as in
    // Messages: the header and any banner go on a layer above them.
    if app.conversation_palette().vibrant() {
        let layer = egui::LayerId::new(egui::Order::Middle, ui.id().with("chat-header"));
        let bar = ui
            .scope_builder(egui::UiBuilder::new().layer_id(layer), |ui| {
                // Beneath the header: the messages under it, frosted, and a
                // veil of the chat's colour that keeps the title readable.
                let glass = ui.painter().add(egui::Shape::Noop);
                let veil = ui.painter().add(egui::Shape::Noop);
                header(app, ui, &chat);
                if theme::chrome_in_headers(ui.ctx()) {
                    super::banner(app, ui);
                }
                let bar = ui.min_rect();
                // Strongest at the top, both ease off from within the bar to
                // a little below it, so where they start never shows.
                let frosted = bar.with_max_y(bar.bottom() + HEADER_TAIL);
                let ease = HEADER_TAIL + bar.height() * HEADER_EASE;
                ui.painter().set(glass, super::glass::shape(frosted, ease));
                ui.painter().set(
                    veil,
                    header_veil(&app.conversation_palette(), frosted, ease),
                );
                bar
            })
            .inner;
        // Below the header to the window's edge: the dim veil also covers
        // the composer, which stays outside the thread and inert under it.
        let backdrop = ui.available_rect_before_wrap().with_min_y(bar.bottom());
        if !(super::reply_threads::modal(app, ui) && super::reply_threads::interactive(ui.ctx())) {
            composer(app, ui, &chat);
        }
        let list = ui.available_rect_before_wrap().with_min_y(bar.top());
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            messages(app, ui, &chat, bar.height());
        });
        // An open thread floats over the messages, below the header; the
        // composer stays outside it, in the dimmed window.
        super::reply_threads::modal_overlay(
            app,
            ui,
            &chat,
            backdrop,
            list.with_min_y(bar.bottom()),
        );
        // A vibrant window is flat, as Messages is: no shadows over the chat.
        return;
    }
    let header = header(app, ui, &chat);
    if theme::chrome_in_headers(ui.ctx()) {
        super::banner(app, ui);
    }
    if message_pins_supported() {
        pin_banner(app, ui, &chat);
    }
    // From below the banners to the window's edge: the dim veil also
    // covers the composer, which stays outside the thread and inert under it.
    let backdrop = ui.available_rect_before_wrap();
    if !(super::reply_threads::modal(app, ui) && super::reply_threads::interactive(ui.ctx())) {
        composer(app, ui, &chat);
    }
    let thread_area = ui.available_rect_before_wrap();
    messages(app, ui, &chat, 0.0);
    // An open thread floats over the messages; the composer stays outside
    // it, in the dimmed window.
    super::reply_threads::modal_overlay(app, ui, &chat, backdrop, thread_area);
    // Over the messages, which scroll under the header.
    widgets::paint_shadow_below(
        ui,
        &app.conversation_palette(),
        header.left(),
        header.right(),
        header.bottom(),
    );
    // The chat list, or its rail of avatars, stands at the header's level
    // beside the conversation: it casts the same shadow across it, from
    // under the header down. A narrow window has no list beside it.
    if !super::narrow(ui.ctx()) {
        widgets::paint_shadow_beside(
            ui,
            &app.conversation_palette(),
            header.left(),
            header.bottom(),
            ui.max_rect().bottom(),
        );
    }
}

/// Breathing room at a linked timeline's sides, in every window state:
/// bubbles and day labels never touch the window or the chat list's edge.
/// Ordinary conversations keep their own side margins.
pub(crate) const TIMELINE_SIDE: f32 = 16.0;

/// Height of the pinned-message line under the header. It is one line
/// whatever the number of pins, as on WhatsApp: it shows one pin at a time.
const PIN_ROW_HEIGHT: f32 = 44.0;
/// Gap between the banner edge and the pin count bar, and the icon's own box.
const PIN_ROW_INSET: f32 = 12.0;
const PIN_ICON: f32 = 16.0;
/// The bar at the line's left edge: one segment per pin, the shown one lit.
const PIN_BAR_WIDTH: f32 = 3.0;
const PIN_BAR_GAP: f32 = 2.0;

/// Which pin the line shows: the one it showed last, or the newest pin when
/// that one is gone. `rows` is newest first.
fn shown_pin(rows: &[crate::archive::Pinned], cursor: Option<&str>) -> usize {
    cursor
        .and_then(|id| rows.iter().position(|row| row.id == id))
        .unwrap_or(0)
}

/// The pin a click leaves on the line: the next older one, back to the
/// newest after the oldest, so repeated clicks walk every pin.
fn next_pin(rows: usize, shown: usize) -> usize {
    if rows == 0 { 0 } else { (shown + 1) % rows }
}

/// Where each segment of the pin count bar goes, top to bottom, for `count`
/// pins in a bar `height` tall. The newest pin is the bottom segment, as on
/// WhatsApp.
fn pin_bar_segments(top: f32, height: f32, count: usize) -> Vec<(f32, f32)> {
    let count = count.max(1);
    let gaps = PIN_BAR_GAP * (count - 1) as f32;
    let segment = ((height - gaps) / count as f32).max(1.0);
    (0..count)
        .map(|index| {
            let start = top + (segment + PIN_BAR_GAP) * index as f32;
            (start, start + segment)
        })
        .collect()
}

/// The chat's pinned messages under its header, one line like WhatsApp's: it
/// shows one pin, the newest first, with the message's own words cut off with
/// an ellipsis when they do not fit. Clicking it opens that message and moves
/// the line on to the next pin, so repeated clicks walk the chat's pins. A bar
/// at its left has a segment per pin and lights the one shown.
// The sole production backend has neither LoadPins nor SetMessagePinned support.
// Do not advertise the old WhatsApp controls as working Beeper features.
fn message_pins_supported() -> bool {
    false
}

fn pin_banner(app: &mut App, ui: &mut egui::Ui, chat: &Chat) {
    let now = crate::util::now();
    if let Some(wait) = app.chat_pins.get(&chat.id).and_then(|rows| {
        rows.iter()
            .filter(|row| row.expires_at > now)
            .map(|row| row.expires_at)
            .min()
    }) {
        let left = wait.saturating_sub(now).clamp(0, 86_400) as u64;
        ui.ctx()
            .request_repaint_after(Duration::from_secs(left.saturating_add(1)));
    }
    let rows = live_pins(
        app.chat_pins.get(&chat.id).map_or(&[][..], Vec::as_slice),
        now,
    );
    if rows.is_empty() {
        return;
    }
    // Which pin is shown is the view's own state, kept per chat.
    let cursor_id = pin_cursor_id(&chat.id);
    let cursor = ui.ctx().data(|data| data.get_temp::<String>(cursor_id));
    let shown = shown_pin(&rows, cursor.as_deref());
    let row = &rows[shown];
    let palette = app.conversation_palette();
    let (bar, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), PIN_ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(
        bar,
        0.0,
        if response.hovered() {
            palette.surface_hover
        } else {
            palette.panel
        },
    );
    // Newest pin at the bottom, so the bar fills upward as pins are added.
    let segments = pin_bar_segments(bar.top() + 8.0, bar.height() - 16.0, rows.len());
    let left = bar.left() + PIN_ROW_INSET;
    for (index, (top, bottom)) in segments.iter().enumerate() {
        let pin = rows.len() - 1 - index;
        let colour = if pin == shown {
            palette.accent
        } else {
            palette.dim
        };
        ui.painter().rect_filled(
            Rect::from_x_y_ranges(left..=left + PIN_BAR_WIDTH, *top..=*bottom),
            PIN_BAR_WIDTH / 2.0,
            colour,
        );
    }
    let icon_left = left + PIN_BAR_WIDTH + 10.0;
    let icon = Rect::from_center_size(
        pos2(icon_left + PIN_ICON / 2.0, bar.center().y),
        Vec2::splat(PIN_ICON),
    );
    theme::paint_icon(ui, Icon::Pin, icon, 14.0, palette.accent);
    let text_left = icon_left + PIN_ICON + 8.0;
    let text_width = (bar.right() - PIN_ROW_INSET - text_left).max(1.0);
    let label = widgets::line(
        ui,
        &crate::markup::plain(&app.resolve_mention_tokens(&row.text), &[]),
        theme::regular(13.0),
        palette.text,
        text_width,
        1,
    );
    label.paint(
        ui,
        pos2(text_left, bar.center().y - label.size().y / 2.0),
        palette.text,
    );
    theme::reveal_focus(&response);
    let described = crate::i18n::gettext(app.locale, "Pinned message {index} of {count}: {text}")
        .replace("{index}", &(shown + 1).to_string())
        .replace("{count}", &rows.len().to_string())
        .replace("{text}", &row.text);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &described)
    });
    if response.clicked() {
        app.actions.push(Action::OpenMessage {
            chat: chat.id.clone(),
            message: row.id.clone(),
        });
        let next = rows[next_pin(rows.len(), shown)].id.clone();
        ui.ctx().data_mut(|data| data.insert_temp(cursor_id, next));
    }
}

/// Where the pin line keeps the id of the pin it shows, per chat.
fn pin_cursor_id(chat: &str) -> egui::Id {
    egui::Id::new(("pin-cursor", chat))
}

fn empty(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.conversation_palette();
    let rect = ui.max_rect();
    let center = rect.center() - vec2(0.0, 30.0);
    theme::logo(
        ui,
        center - vec2(0.0, 60.0),
        72.0,
        palette.surface,
        palette.dim,
    );
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        "Solmu",
        theme::bold(24.0),
        palette.text,
    );
    ui.painter().text(
        center + vec2(0.0, 30.0),
        Align2::CENTER_CENTER,
        if app.chats.is_empty() {
            crate::i18n::gettext(app.locale, "Your chats appear on the left as they load.")
        } else {
            crate::i18n::gettext(app.locale, "Select a chat on the left.")
        },
        theme::regular(14.0),
        palette.secondary,
    );
    if app.settings.show_shortcut_hints {
        ui.painter().text(
            center + vec2(0.0, 56.0),
            Align2::CENTER_CENTER,
            super::keys::label(
                crate::i18n::gettext(
                    app.locale,
                    "Ctrl+K for recent chats · Ctrl+Shift+F to search · ? for keyboard shortcuts",
                )
                .as_ref(),
            ),
            theme::regular(12.5),
            palette.dim,
        );
    }
}

/// The share of a vibrant header, from its bottom, over which its frost and
/// veil begin to ease off.
const HEADER_EASE: f32 = 0.35;
/// How far below a vibrant header its frost and veil carry on, easing off.
const HEADER_TAIL: f32 = 24.0;
/// Rows of the veil's ease, enough for its curve to look smooth.
const VEIL_STEPS: usize = 8;

/// The veil over a vibrant header's frost: the palette's at the top, then
/// easing to nothing over the bottom `ease` points of `rect` along the same
/// curve as the frost, so the messages under it never stop at a line.
fn header_veil(palette: &Palette, rect: Rect, ease: f32) -> egui::Shape {
    let top = palette.vibrant_header(palette.chat);
    let start = rect.bottom() - ease;
    let mut mesh = egui::Mesh::default();
    let mut row = |y: f32, color: Color32| {
        mesh.colored_vertex(pos2(rect.left(), y), color);
        mesh.colored_vertex(pos2(rect.right(), y), color);
    };
    row(rect.top(), top);
    for step in 0..=VEIL_STEPS {
        let t = step as f32 / VEIL_STEPS as f32;
        // smoothstep, as the frost's shader eases.
        let strength = 1.0 - t * t * (3.0 - 2.0 * t);
        row(start + ease * t, top.gamma_multiply(strength));
    }
    let rows = mesh.vertices.len() as u32 / 2;
    for row in 0..rows - 1 {
        let at = row * 2;
        mesh.add_triangle(at, at + 1, at + 3);
        mesh.add_triangle(at, at + 3, at + 2);
    }
    egui::Shape::mesh(mesh)
}

/// How round the glass under a vibrant header's name is: straight-sided,
/// leaving room around the text, rather than a capsule.
const NAME_GLASS_RADIUS: f32 = 12.0;
/// The room around the name and status on their glass: wide at the sides,
/// and little above, so the glass keeps clear of the window's top edge.
const NAME_GLASS_PADDING: Vec2 = vec2(14.0, 3.5);
/// The room above and below a name alone on its glass.
const NAME_GLASS_SINGLE: f32 = 7.0;
/// How tall the name and status stand together on glass: less than the
/// avatar, so the two lines sit a little closer around its middle.
const NAME_GLASS_LINES: f32 = 32.0;
/// How wide the round glass under each of a vibrant header's buttons is.
const BUTTON_GLASS: f32 = 36.0;
/// The space between two of a vibrant header's buttons, beyond their glass.
const BUTTON_GAP: f32 = 10.0;
/// What the chat header needs beside the caption buttons Solmu draws: its
/// most buttons (Back, two calls, Search and More), the avatar, and a name.
const HEADER_MIN_CONTENT: f32 = 320.0;

/// The round glass under one of a vibrant header's buttons.
fn glass_button(palette: &Palette, button: Rect) -> egui::Shape {
    glass(
        palette,
        Rect::from_center_size(button.center(), Vec2::splat(BUTTON_GLASS)),
        BUTTON_GLASS / 2.0,
    )
}

/// Glass under a vibrant header's name or one of its buttons: the veil
/// thickened where they sit, with a faint edge, as Messages floats them.
fn glass(palette: &Palette, rect: Rect, radius: f32) -> egui::Shape {
    let radius = CornerRadius::from(radius);
    egui::Shape::Vec(vec![
        egui::Shape::rect_filled(rect, radius, palette.vibrant_pill(palette.chat)),
        egui::Shape::rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, palette.text.gamma_multiply(0.08)),
            egui::StrokeKind::Inside,
        ),
    ])
}

fn header(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> Rect {
    let palette = app.conversation_palette();
    let title = app.chat_title(chat);
    egui::Panel::top("chat-header")
        .show_separator_line(false)
        .frame(
            Frame::new()
                // On a vibrant window the messages scroll on under it,
                // frosted, with the veil drawn beneath the header instead.
                .fill(if palette.vibrant() {
                    Color32::TRANSPARENT
                } else {
                    palette.panel
                })
                .inner_margin(Margin::symmetric(14, 8)),
        )
        .show(ui, |ui| {
            // The chat list, expanded or collapsed, clears the traffic lights.
            if theme::chrome_in_headers(ui.ctx()) {
                super::titlebar_drag(ui, ui.max_rect());
            }
            // The caption buttons Solmu draws over a corner the header
            // reaches: beside its own buttons, or above them when narrow.
            let room = super::caption_room(ui.ctx(), ui.max_rect(), HEADER_MIN_CONTENT);
            ui.add_space(room.top);
            let narrow = super::narrow(ui.ctx());
            let row = ui.horizontal(|ui| {
                // Give both rows a fixed height so their contents align.
                ui.set_min_height(HEADER_ROW);
                // With no chat list beside it, the header clears the traffic
                // lights itself.
                if narrow && theme::macos_chrome(ui.ctx()) {
                    ui.add_space(theme::traffic_light_inset(ui.ctx()));
                } else if app.sidebar_mode() == crate::model::SidebarDisplayMode::CollapsedIconsOnly
                    && app.page == crate::model::Page::Chats
                {
                    // Beside the rail alone, the lights reach over this header.
                    ui.add_space(super::rail::lights_overhang(ui.ctx()));
                }
                ui.add_space(room.left);
                let picture = app.avatar(&chat.id);
                let (subtitle, color) = subtitle(app, chat);
                // The Incognito chip follows the status on the second line.
                let chip_label = incognito(app, &chat.id).then(|| {
                    ui.painter().layout_no_wrap(
                        crate::i18n::gettext(app.locale, "Incognito").into_owned(),
                        theme::medium(if palette.vibrant() { 11.0 } else { 11.5 }),
                        Color32::PLACEHOLDER,
                    )
                });
                let mut chip_rect = Rect::NOTHING;
                // Whether the chip took the whole status line.
                let mut status_hidden = false;
                let two_lines = !subtitle.is_empty() || chip_label.is_some();
                // Info, More and Search, and Back in a narrow window, each on
                // its own glass with room around it on a vibrant window.
                let buttons = if narrow { 4.0 } else { 3.0 }
                    + if chat.is_channel() { 3.0 } else { 4.0 }
                    + if app.beeper_live_errors.contains_key(&chat.id) {
                        1.0
                    } else {
                        0.0
                    };
                let right_controls = if palette.vibrant() {
                    buttons * 36.0 + (buttons - 0.5) * BUTTON_GAP + (BUTTON_GLASS - 30.0)
                } else {
                    buttons * 32.0
                } + room.right;
                // On a vibrant window the name and the buttons sit on glass
                // pills, drawn beneath them once they are measured.
                let name_pill = ui.painter().add(egui::Shape::Noop);
                let mut text = Rect::NOTHING;
                let mut avatar = Rect::NOTHING;
                // Treat the avatar, name, and subtitle as one info button.
                let block = ui
                    .scope(|ui| {
                        // Fix the child height before centering its contents.
                        ui.allocate_ui_with_layout(
                            vec2(
                                (ui.available_width() - right_controls).max(80.0),
                                HEADER_ROW,
                            ),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let avatar_response = widgets::avatar(
                                    ui,
                                    &palette,
                                    &title,
                                    &chat.id,
                                    40.0,
                                    picture.as_deref(),
                                );
                                avatar = avatar_response.rect;
                                if chat.disappearing_timer().is_some() {
                                    widgets::paint_disappearing_badge(
                                        ui,
                                        &palette,
                                        avatar_response.rect,
                                    );
                                }
                                // Room for the name's glass pill to clear the avatar.
                                ui.add_space(if palette.vibrant() { 14.0 } else { 4.0 });
                                ui.vertical(|ui| {
                                    let width = ui.available_width().max(30.0);
                                    ui.set_max_width(width);
                                    // The lines centre on the avatar, not on the
                                    // row's top: on glass they sit a little closer.
                                    let column = if two_lines && palette.vibrant() {
                                        NAME_GLASS_LINES
                                    } else {
                                        40.0
                                    };
                                    let top = avatar.center().y - column / 2.0;
                                    ui.add_space((top - ui.cursor().top()).max(0.0));
                                    if !two_lines {
                                        // Center the name on the avatar.
                                        ui.allocate_ui_with_layout(
                                            vec2(width, 40.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                text = widgets::rich_text(
                                                    ui,
                                                    &title,
                                                    // Lighter on glass, as Apple's.
                                                    if palette.vibrant() {
                                                        theme::medium(15.0)
                                                    } else {
                                                        theme::semibold(17.0)
                                                    },
                                                    palette.text,
                                                )
                                                .rect;
                                            },
                                        );
                                    } else {
                                        // Align the name and subtitle with the avatar edges,
                                        // or on glass a little closer, around its middle.
                                        ui.allocate_ui_with_layout(
                                            vec2(
                                                width,
                                                if palette.vibrant() {
                                                    NAME_GLASS_LINES
                                                } else {
                                                    40.0
                                                },
                                            ),
                                            Layout::top_down(Align::Min),
                                            |ui| {
                                                text = widgets::rich_text(
                                                    ui,
                                                    &title,
                                                    theme::semibold(if palette.vibrant() {
                                                        14.0
                                                    } else {
                                                        15.0
                                                    }),
                                                    palette.text,
                                                )
                                                .rect;
                                                ui.with_layout(
                                                    Layout::bottom_up(Align::Min),
                                                    |ui| {
                                                        // One line: the status is cut
                                                        // short before the chip, never
                                                        // wrapped or pushed under it.
                                                        let line = status_line(
                                                            ui,
                                                            &subtitle,
                                                            theme::regular(if palette.vibrant() {
                                                                11.5
                                                            } else {
                                                                12.5
                                                            }),
                                                            color,
                                                            chip_label.as_ref(),
                                                        );
                                                        text = text.union(line.status);
                                                        chip_rect = line.chip;
                                                        status_hidden = line.hidden;
                                                    },
                                                );
                                            },
                                        );
                                    }
                                });
                            },
                        );
                    })
                    .response;
                if palette.vibrant() && text.is_positive() {
                    // A lone name gets Apple's roomier padding.
                    let padding = vec2(
                        NAME_GLASS_PADDING.x,
                        if !two_lines {
                            NAME_GLASS_SINGLE
                        } else {
                            NAME_GLASS_PADDING.y
                        },
                    );
                    // Centred on the avatar, whatever room the lines leave
                    // above and below their glyphs.
                    let glass_rect = Rect::from_center_size(
                        pos2(text.center().x, avatar.center().y),
                        text.size() + 2.0 * padding,
                    );
                    ui.painter()
                        .set(name_pill, glass(&palette, glass_rect, NAME_GLASS_RADIUS));
                }
                let block = ui
                    .interact(block.rect, ui.id().with("chat-header-info"), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                // A status the chip left no room for is still read out and
                // shown on hover.
                let block = if status_hidden {
                    let name = format!("{title}, {subtitle}");
                    block.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
                    });
                    block.on_hover_text(&subtitle)
                } else {
                    block
                };
                if block.clicked() {
                    app.actions.push(Action::OpenInfo(chat.id.clone()));
                }
                // Registered after the info block, so it takes its own clicks.
                if let Some(label) = chip_label
                    && chip_rect.is_positive()
                {
                    incognito_chip(app, ui, &palette, chip_rect, label, &chat.id);
                }
                // The favourite star sits beside the name.
                if !chat.is_channel() {
                    let y = if !two_lines {
                        text.center().y
                    } else {
                        text.top() + 10.0
                    };
                    let star_rect =
                        Rect::from_center_size(pos2(text.right() + 16.0, y), vec2(24.0, 24.0));
                    let label = if chat.favorite {
                        crate::i18n::gettext(app.locale, "Remove from favorites")
                    } else {
                        crate::i18n::gettext(app.locale, "Add to favorites")
                    };
                    let star = ui
                        .interact(
                            star_rect,
                            ui.id().with("chat-header-favorite"),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(label.as_ref());
                    theme::paint_icon(
                        ui,
                        if chat.favorite {
                            Icon::StarFill
                        } else {
                            Icon::Star
                        },
                        star_rect,
                        16.0,
                        if chat.favorite {
                            palette.accent
                        } else if star.hovered() {
                            palette.text
                        } else {
                            palette.secondary
                        },
                    );
                    if star.clicked() {
                        app.actions
                            .push(Action::SetFavorite(chat.id.clone(), !chat.favorite));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(room.right);
                    view_group(app, ui, &palette, chat);
                    let searching = app.chat_search_open;
                    let tip = format!(
                        "{} ({})",
                        crate::i18n::gettext(app.locale, "Search messages"),
                        super::keys::label("Ctrl+F")
                    );
                    if palette.vibrant() {
                        ui.add_space(BUTTON_GAP);
                    }
                    let search_glass = ui.painter().add(egui::Shape::Noop);
                    let search = header_icon(ui, &palette, Icon::Search, searching, &tip)
                        .tab_stop(Stop::ChatSearch);
                    if palette.vibrant() {
                        ui.painter()
                            .set(search_glass, glass_button(&palette, search.rect));
                    }
                    if search.clicked() {
                        app.actions.push(if searching {
                            Action::CloseChatSearch
                        } else {
                            Action::OpenChatSearch
                        });
                    }
                    chat_actions_toolbar(app, ui, chat, false);
                    connection_status(app, ui, &[&chat.id]);
                    // A narrow window shows the list or the chat, not both;
                    // this is the way back to the list.
                    if narrow {
                        if palette.vibrant() {
                            ui.add_space(BUTTON_GAP);
                        }
                        let back_glass = ui.painter().add(egui::Shape::Noop);
                        let back_label = "Back to chats".to_owned();
                        let back = theme::icon_button(
                            ui,
                            Icon::ArrowLeft,
                            18.0,
                            palette.secondary,
                            palette.text,
                            &back_label,
                        )
                        .tab_stop(Stop::Back);
                        if palette.vibrant() {
                            ui.painter()
                                .set(back_glass, glass_button(&palette, back.rect));
                        }
                        ui.ctx()
                            .data_mut(|data| data.insert_temp(back_button_id(), back.rect));
                        if back.clicked() {
                            app.actions.push(Action::CloseChat);
                        }
                    }
                });
            });
            ui.ctx()
                .data_mut(|data| data.insert_temp(header_row_id(), row.response.rect));
            // The chat's section is the Info panel's control, not the
            // header's: the header stays the chat's name.
        })
        .response
        .rect
}

/// Room on each side of the Incognito chip's label.
const CHIP_PAD: f32 = 8.0;
/// Between the status and the Incognito chip.
const CHIP_GAP: f32 = 6.0;
/// How much of the warning colour tints the Incognito chip.
const CHIP_TINT: f32 = 0.16;

/// The account that sends read receipts and typing for `chat`: the one
/// whose chats hold it, else the active one.
fn sending_account(app: &App, chat: &str) -> usize {
    app.accounts
        .iter()
        .position(|account| account.chats.iter().any(|known| known.id == chat))
        .unwrap_or(app.active)
}

/// Whether the account that sends for `chat` sends neither read receipts
/// nor typing. The account's own settings decide; the window-wide copies
/// only seed new accounts.
pub(crate) fn incognito(app: &App, chat: &str) -> bool {
    let settings = &app.accounts[sending_account(app, chat)].settings;
    !settings.send_read_receipts && !settings.send_typing
}

/// Where [`status_line`] put the status and the Incognito chip.
pub(crate) struct StatusLine {
    /// The status as drawn, or [`Rect::NOTHING`] when it was left out.
    pub(crate) status: Rect,
    /// Room for the chip, or [`Rect::NOTHING`] without one.
    pub(crate) chip: Rect,
    /// The chip left no room for even the status's first word.
    pub(crate) hidden: bool,
}

/// A header's status line, with room for the Incognito `chip` after it.
/// The status is cut short before the chip; when not even its first word
/// and an ellipsis fit, it is left out and the chip starts the line, with
/// no gap. The caller keeps the status in the header's accessible text.
pub(crate) fn status_line(
    ui: &mut egui::Ui,
    status: &str,
    font: egui::FontId,
    color: Color32,
    chip: Option<&std::sync::Arc<egui::Galley>>,
) -> StatusLine {
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), color)
            .size()
    };
    let chip_width = chip.map_or(0.0, |chip| chip.size().x + 2.0 * CHIP_PAD);
    let room = if chip.is_some() {
        ui.available_width() - chip_width - CHIP_GAP
    } else {
        ui.available_width()
    };
    let first_word = status.split_whitespace().next().unwrap_or_default();
    let shortest = if first_word.len() < status.trim().len() {
        format!("{first_word}…")
    } else {
        first_word.to_owned()
    };
    let hidden = chip.is_some() && (first_word.is_empty() || measure(&shortest).x > room);
    let line_height = measure(if status.is_empty() { "…" } else { status }).y;
    let mut line = StatusLine {
        status: Rect::NOTHING,
        chip: Rect::NOTHING,
        hidden: hidden && !status.is_empty(),
    };
    // Exactly one text line tall, so the status sits where a lone label
    // would, with or without the chip: a plain row would be the taller
    // interact height, with the line centred in it.
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), line_height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = CHIP_GAP;
            if !hidden {
                line.status = ui
                    .scope(|ui| {
                        ui.set_max_width(room.max(1.0));
                        widgets::rich_text(ui, status, font.clone(), color)
                    })
                    .inner
                    .rect;
            }
            if chip.is_some() {
                line.chip = ui
                    .allocate_exact_size(vec2(chip_width, line_height), Sense::hover())
                    .0;
            }
        },
    );
    line
}

/// The Incognito chip on the header's status line: the mode's name in the
/// warning colour on its own opaque tint. A click or Enter turns read
/// receipts and typing back on for the account.
pub(crate) fn incognito_chip(
    app: &mut App,
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: Rect,
    label: std::sync::Arc<egui::Galley>,
    chat: &str,
) {
    let response = ui
        .interact(rect, ui.id().with("chat-header-incognito"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = crate::i18n::gettext(
        app.locale,
        "Incognito: others don't see when you read their messages or when you're typing. Turn both back on.",
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    let response = response.tab_stop(Stop::Incognito).on_hover_text(crate::i18n::gettext(
        app.locale,
        "Others don't see when you read their messages or when you're typing. Click to turn both back on.",
    ));
    theme::reveal_focus(&response);
    // Opaque, so the label's contrast is the same over a plain header and
    // over a vibrant window's glass.
    let fill = palette
        .panel
        .blend(palette.warning.gamma_multiply(CHIP_TINT));
    let text = theme::readable_on(fill, palette.warning, palette.text, 4.5);
    let radius = rect.height() / 2.0;
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, radius, fill);
        if response.hovered() {
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.0, text),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter()
            .galley(rect.center() - label.size() / 2.0, label, text);
    }
    theme::focus_outline(ui, response.id, rect, radius);
    if response.clicked() {
        // Enter removed the focused chip: typing shows again, so the
        // keyboard goes to the composer.
        if response.has_focus() {
            app.focus_composer = true;
        }
        let index = sending_account(app, chat);
        let account = &mut app.accounts[index];
        account.settings.send_read_receipts = true;
        account.settings.send_typing = true;
        account.mark_settings_dirty();
        app.actions.push(Action::SettingsChanged);
    }
}

/// The width `view_group` takes in a row whose items sit 2 points apart:
/// two 30-point buttons, and on a vibrant window the room around their glass.
pub(crate) fn view_group_width(palette: &Palette) -> f32 {
    let buttons = 2.0 * (30.0 + 2.0);
    if palette.vibrant() {
        buttons + BUTTON_GAP * 1.5
    } else {
        buttons
    }
}

/// The header's view group, Info and More, drawn into a right-to-left row so
/// More lands at the right end with Info before it. A plain chat's header and
/// a linked chat's both draw it, so the two cannot drift apart (#643).
pub(crate) fn view_group(app: &mut App, ui: &mut egui::Ui, palette: &Palette, chat: &Chat) {
    // Each button on a vibrant window floats on its own glass, with room
    // around it.
    if palette.vibrant() {
        ui.add_space(BUTTON_GAP / 2.0);
    }
    let more_glass = ui.painter().add(egui::Shape::Noop);
    let more = theme::icon_button(
        ui,
        Icon::Ellipsis,
        18.0,
        palette.secondary,
        palette.text,
        &crate::i18n::gettext(app.locale, "More"),
    );
    if palette.vibrant() {
        ui.painter()
            .set(more_glass, glass_button(palette, more.rect));
    }
    let info_label = crate::i18n::gettext(app.locale, "Info");
    if palette.vibrant() {
        ui.add_space(BUTTON_GAP);
    }
    let info_glass = ui.painter().add(egui::Shape::Noop);
    let info_tip = match super::keys::hint("info-sidebar") {
        Some(chord) => format!("{} ({chord})", info_label),
        None => info_label.to_string(),
    };
    let info_button = header_icon(ui, palette, Icon::Info, app.info_visible(), &info_tip);
    if palette.vibrant() {
        ui.painter()
            .set(info_glass, glass_button(palette, info_button.rect));
    }
    if info_button.clicked() {
        app.actions.push(Action::ToggleInfoSidebar);
    }
    // The item and the width that has to hold it are measured from the same
    // localized label: a translation wider than the English one would
    // otherwise be clipped.
    let leave_label = if chat.is_channel() {
        crate::i18n::gettext(app.locale, "Leave channel")
    } else {
        crate::i18n::gettext(app.locale, "Leave group")
    };
    let select_messages_label = crate::i18n::gettext(app.locale, "Select messages");
    let favorite_label = if chat.favorite {
        crate::i18n::gettext(app.locale, "Remove from favorites")
    } else {
        crate::i18n::gettext(app.locale, "Add to favorites")
    };
    let archive_label = if chat.archived {
        crate::i18n::gettext(app.locale, "Unarchive")
    } else {
        crate::i18n::gettext(app.locale, "Archive")
    };
    let clear_label = crate::i18n::gettext(app.locale, "Clear chat");
    let copy_number_label = crate::i18n::gettext(app.locale, "Copy number");
    let close_label = crate::i18n::gettext(app.locale, "Close chat");
    let info_hint = super::keys::hint("info-sidebar");
    let archive_hint = super::keys::hint("archive");
    let close_hint = cfg!(target_os = "macos").then(|| super::keys::label("Control+W"));
    let hinted = |label: &str, hint: &Option<String>| match hint {
        Some(hint) => format!("{label}    {hint}"),
        None => label.to_owned(),
    };
    let info_row = hinted(info_label.as_ref(), &info_hint);
    let archive_row = hinted(archive_label.as_ref(), &archive_hint);
    let close_row = hinted(close_label.as_ref(), &close_hint);
    let width = widgets::menu_width(
        ui,
        &[
            info_row.as_str(),
            select_messages_label.as_ref(),
            "Assign section",
            favorite_label.as_ref(),
            archive_row.as_str(),
            "Mute",
            "Labels",
            clear_label.as_ref(),
            leave_label.as_ref(),
            copy_number_label.as_ref(),
            close_row.as_str(),
        ],
        true,
    );
    // Demo/test: hold this menu open for a screenshot.
    #[cfg(any(test, feature = "demo"))]
    if app.open_header_menu.as_deref() == Some(chat.id.as_str()) {
        egui::Popup::open_id(ui.ctx(), more.id.with("popup"));
    }
    egui::Popup::menu(&more)
        .width(width)
        .frame(widgets::menu_frame(palette))
        .show(|ui| header_menu_items(app, ui, chat, palette));
}

/// Chat-level controls use the open chat's exact existing actions, not list selection.
/// `with_star` keeps the favourite star among the buttons; the chat header
/// puts it beside the name instead.
pub(crate) fn chat_actions_toolbar(app: &mut App, ui: &mut egui::Ui, chat: &Chat, with_star: bool) {
    let palette = app.conversation_palette();
    // Needs me is a mark on a message, so the header carries no chat-level
    // read-later or reply-later button.
    if with_star
        && !chat.is_channel()
        && header_icon(
            ui,
            &palette,
            Icon::Star,
            chat.favorite,
            if chat.favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            },
        )
        .clicked()
    {
        app.actions
            .push(Action::SetFavorite(chat.id.clone(), !chat.favorite));
    }
}

/// Where a narrow window's Back was laid out, for interaction tests.
pub(crate) fn back_button_id() -> egui::Id {
    egui::Id::new("conversation-back")
}

/// Where the conversation header's row was laid out, for layout tests.
pub(crate) fn header_row_id() -> egui::Id {
    egui::Id::new("conversation-header-row")
}

/// Chat-header subtitle.
fn subtitle(app: &App, chat: &Chat) -> (String, Color32) {
    let palette = app.conversation_palette();
    // Beeper account identity stays visible even when the sidebar is narrow.
    if let Some(network) = &chat.network {
        return (network.clone(), palette.secondary);
    }
    let typing = app.typing_in(&chat.id);
    if !typing.is_empty() {
        let text = if chat.is_group() {
            let names: Vec<&str> = typing.iter().map(|(_, name)| name.as_str()).collect();
            match names.as_slice() {
                [] => String::new(),
                [one] => format!("{one} is typing…"),
                [rest @ .., last] => format!("{} and {last} are typing…", rest.join(", ")),
            }
        } else {
            "typing…".to_owned()
        };
        return (text, palette.accent);
    }
    if chat.is_group() {
        let names = app.participant_names(chat);
        return (
            if names.is_empty() {
                "Group".to_owned()
            } else {
                names
            },
            palette.secondary,
        );
    }
    if let Some(presence) = app.presence.get(&chat.id) {
        if presence.online {
            return ("online".to_owned(), palette.accent);
        }
        if let Some(seen) = presence.last_seen {
            return (crate::util::last_seen(app.locale, seen), palette.secondary);
        }
    }
    match chat.phone() {
        Some(phone) if !app.is_saved_contact(&chat.id) => {
            (crate::util::phone(phone), palette.secondary)
        }
        _ => (String::new(), palette.secondary),
    }
}

/// Byte position of a freshly typed standalone trigger immediately before
/// the text cursor. Colons inside times and URLs, and `@` inside addresses,
/// remain ordinary text.
/// Expand a pending macOS text replacement at the composer cursor; returns
/// true when a trigger was replaced. Used for keystrokes that reach the
/// composer as key events, not text: the Enter that sends and the Enter
/// combo that inserts a newline.
fn expand_composer_replacement(app: &mut App, ctx: &egui::Context) -> bool {
    let cursor = egui::TextEdit::load_state(ctx, egui::Id::new("composer-text"))
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0)
        .unwrap_or_else(|| app.composer.chars().count());
    let cursor = cursor.min(app.composer.chars().count());
    let byte = app
        .composer
        .char_indices()
        .nth(cursor)
        .map_or(app.composer.len(), |(at, _)| at);
    let table = app
        .text_replacements
        .get_or_insert_with(crate::text_replace::system_replacements);
    let expansion = crate::text_replace::expand_at(table, &app.composer, byte);
    let Some((range, with)) = expansion else {
        return false;
    };
    let cursor = crate::text_replace::cursor_after(&app.composer, byte, &range, &with);
    app.composer.replace_range(range, &with);
    app.set_composer_cursor(ctx, cursor);
    app.emoji_start = None;
    app.mention_start = None;
    true
}

fn standalone_trigger(text: &str, cursor: usize, trigger: char) -> Option<usize> {
    let cursor = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let (at, found) = text[..cursor].char_indices().next_back()?;
    if found != trigger {
        return None;
    }
    (at == 0
        || text[..at]
            .chars()
            .next_back()
            .is_some_and(|character| !character.is_alphanumeric()))
    .then_some(at)
}

/// Active mention query from its `@` through the current text cursor.
fn active_mention(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(start.checked_add(1)?..end)?;
    (!query.contains(['@', '\n'])).then_some((end, query))
}

/// Active emoji query from its `:` through the current text cursor. Spaces
/// and punctuation end autocomplete without changing what the user typed.
fn active_emoji(text: &str, start: Option<usize>, cursor: usize) -> Option<(usize, &str)> {
    let start = start?;
    let after = start.checked_add(1)?;
    if text.get(start..after) != Some(":") {
        return None;
    }
    let end = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(at, _)| at);
    let query = text.get(after..end)?;
    query
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '+'))
        .then_some((end, query))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EmojiSuggestion {
    emoji: &'static str,
    shortcode: String,
    name: &'static str,
}

fn emoji_match_score(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let name = emoji.name();
    let shortcodes = emoji.shortcodes();
    if shortcodes.clone().any(|code| code == query) {
        Some(0)
    } else if shortcodes.clone().any(|code| code.starts_with(query)) {
        Some(1)
    } else if name == query {
        Some(2)
    } else if name.starts_with(query)
        || name
            .split([' ', '-', '_'])
            .any(|word| word.starts_with(query))
    {
        Some(3)
    } else if shortcodes.clone().any(|code| code.contains(query)) {
        Some(4)
    } else if name.contains(query) {
        Some(5)
    } else {
        None
    }
}

fn emoji_suggestion(emoji: &'static emojis::Emoji) -> EmojiSuggestion {
    let shortcode = emoji
        .shortcode()
        .map_or_else(|| emoji.name().replace([' ', '-'], "_"), str::to_owned);
    EmojiSuggestion {
        emoji: emoji.as_str(),
        shortcode: format!(":{shortcode}:"),
        name: emoji.name(),
    }
}

/// Completions for `:query`. `emojis::iter` yields each emoji once, and a
/// skin-tone-capable one such as 👍 reports `Some(SkinTone::Default)`.
fn emoji_candidates(app: &App, query: &str) -> Vec<EmojiSuggestion> {
    const LIMIT: usize = 6;
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    if query.is_empty() {
        let recent = app
            .settings
            .recent_emoji
            .iter()
            .filter_map(|emoji| emojis::get(emoji))
            .chain(emojis::iter())
            .filter(|emoji| seen.insert(emoji.as_str()))
            .take(LIMIT)
            .map(emoji_suggestion)
            .collect();
        return recent;
    }

    let mut found: Vec<_> = emojis::iter()
        .enumerate()
        .filter_map(|(order, emoji)| {
            emoji_match_score(emoji, &query).map(|score| (score, order, emoji))
        })
        .collect();
    found.sort_by_key(|(score, order, _)| (*score, *order));
    found
        .into_iter()
        .filter(|(_, _, emoji)| seen.insert(emoji.as_str()))
        .take(LIMIT)
        .map(|(_, _, emoji)| emoji_suggestion(emoji))
        .collect()
}

fn take_plain_key(ui: &mut egui::Ui, key: Key) -> bool {
    ui.input_mut(|input| {
        let mut taken = false;
        input.events.retain(|event| {
            if taken {
                return true;
            }
            let matches = matches!(
                event,
                egui::Event::Key {
                    key: found,
                    pressed: true,
                    modifiers,
                    ..
                } if *found == key && *modifiers == Modifiers::NONE
            );
            taken |= matches;
            !matches
        });
        taken
    })
}

/// Slack-style emoji suggestions above the composer. The composer keeps
/// focus, so ordinary typing continues refining the query.
fn emoji_suggestions(app: &mut App, ui: &mut egui::Ui, field: egui::Id) {
    let cursor = egui::TextEdit::load_state(ui.ctx(), field)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0)
        .unwrap_or_else(|| app.composer.chars().count());
    let Some((end, query)) = active_emoji(&app.composer, app.emoji_start, cursor) else {
        app.emoji_start = None;
        return;
    };
    let start = app.emoji_start.expect("checked above");
    let candidates = emoji_candidates(app, query);
    if candidates.is_empty() {
        return;
    }

    let down = take_plain_key(ui, Key::ArrowDown);
    let up = take_plain_key(ui, Key::ArrowUp);
    if down {
        app.emoji_selected = (app.emoji_selected + 1) % candidates.len();
    }
    if up {
        app.emoji_selected = (app.emoji_selected + candidates.len() - 1) % candidates.len();
    }
    app.emoji_selected = app.emoji_selected.min(candidates.len() - 1);
    let submit = take_plain_key(ui, Key::Enter) || take_plain_key(ui, Key::Tab);
    let mut picked = submit.then(|| candidates[app.emoji_selected].clone());
    let palette = app.conversation_palette();

    let list = widgets::raised(ui, &palette, suggestion_frame(&palette), |ui| {
        let row_height = 36.0;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, candidate) in candidates.iter().enumerate() {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), row_height), Sense::click());
            if index == app.emoji_selected {
                ui.painter().rect_filled(
                    rect,
                    SUGGESTION_ROW_RADIUS,
                    palette.accent.gamma_multiply(0.18),
                );
                ui.painter().rect_stroke(
                    rect,
                    SUGGESTION_ROW_RADIUS,
                    Stroke::new(1.0, palette.accent),
                    egui::StrokeKind::Inside,
                );
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect, SUGGESTION_ROW_RADIUS, palette.surface_hover);
            }

            let emoji = widgets::line(
                ui,
                candidate.emoji,
                theme::regular(22.0),
                palette.text,
                30.0,
                1,
            );
            emoji.paint(
                ui,
                pos2(rect.left() + 6.0, rect.center().y - emoji.size().y / 2.0),
                palette.text,
            );
            let shortcode = widgets::line(
                ui,
                &candidate.shortcode,
                theme::medium(13.0),
                palette.text,
                (rect.width() * 0.4).max(100.0),
                1,
            );
            let text_x = rect.left() + 42.0;
            shortcode.paint(
                ui,
                pos2(text_x, rect.center().y - shortcode.size().y / 2.0),
                palette.text,
            );
            let name_x = text_x + shortcode.size().x + 12.0;
            let name = widgets::line(
                ui,
                candidate.name,
                theme::regular(12.5),
                palette.secondary,
                (rect.right() - name_x - 8.0).max(0.0),
                1,
            );
            name.paint(
                ui,
                pos2(name_x, rect.center().y - name.size().y / 2.0),
                palette.secondary,
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                app.emoji_selected = index;
                picked = Some(candidate.clone());
            }
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(suggestion_list_id(), list.response.rect));
    strip_gap(ui);
    if let Some(candidate) = picked {
        app.actions.push(Action::InsertEmojiCompletion {
            emoji: candidate.emoji.to_owned(),
            start,
            end,
        });
    }
}

/// Group-member suggestions above the composer.
fn mention_picker(app: &mut App, ui: &mut egui::Ui, chat: &Chat, field: egui::Id) {
    let cursor = egui::TextEdit::load_state(ui.ctx(), field)
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0)
        .unwrap_or_else(|| app.composer.chars().count());
    let Some((end, query)) = active_mention(&app.composer, app.mention_start, cursor) else {
        app.mention_start = None;
        return;
    };
    let start = app.mention_start.expect("checked above");
    let candidates = app.mention_candidates(chat, query);
    if candidates.is_empty() {
        return;
    }
    let down = take_plain_key(ui, Key::ArrowDown);
    let up = take_plain_key(ui, Key::ArrowUp);
    if down {
        app.mention_selected = (app.mention_selected + 1) % candidates.len();
    }
    if up {
        app.mention_selected = (app.mention_selected + candidates.len() - 1) % candidates.len();
    }
    app.mention_selected = app.mention_selected.min(candidates.len() - 1);
    let submit = take_plain_key(ui, Key::Enter) || take_plain_key(ui, Key::Tab);
    let mut picked = submit.then(|| candidates[app.mention_selected].clone());
    let palette = app.conversation_palette();
    let everyone_alias = crate::mentions::everyone_alias(app.locale);

    let list = widgets::raised(ui, &palette, suggestion_frame(&palette), |ui| {
        let row_height = 38.0;
        egui::ScrollArea::vertical()
            .id_salt("mention-members")
            .max_height(row_height * candidates.len().min(5) as f32)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, candidates.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for index in range {
                    let (id, label) = &candidates[index];
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), row_height),
                        Sense::click(),
                    );
                    if index == app.mention_selected || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            SUGGESTION_ROW_RADIUS,
                            palette.surface_hover,
                        );
                    }
                    let avatar = Rect::from_center_size(
                        pos2(rect.left() + 19.0, rect.center().y),
                        Vec2::splat(28.0),
                    );
                    let everyone = id == crate::mentions::ALL_ID;
                    if everyone {
                        ui.painter().circle_filled(
                            avatar.center(),
                            avatar.width() / 2.0,
                            palette.avatar(crate::util::hue(id)),
                        );
                        theme::paint_icon(
                            ui,
                            Icon::Users,
                            avatar,
                            avatar.width() * 0.5,
                            Color32::WHITE,
                        );
                    } else {
                        let picture = app.avatar(id);
                        widgets::paint_avatar(
                            ui,
                            &palette,
                            avatar,
                            label.trim_start_matches('~'),
                            id,
                            picture.as_deref(),
                        );
                    }
                    let detail = if everyone
                        && !everyone_alias.eq_ignore_ascii_case(crate::mentions::ALL_USER)
                    {
                        everyone_alias.clone()
                    } else {
                        crate::model::phone_of(id)
                            .map(crate::util::phone)
                            .unwrap_or_default()
                    };
                    let detail = widgets::line(
                        ui,
                        &detail,
                        theme::regular(11.5),
                        palette.secondary,
                        (rect.width() * 0.36).min(150.0),
                        1,
                    );
                    let name = widgets::line(
                        ui,
                        label,
                        theme::medium(13.5),
                        palette.text,
                        rect.width() - detail.size().x - 62.0,
                        1,
                    );
                    name.paint(
                        ui,
                        pos2(rect.left() + 40.0, rect.center().y - name.size().y / 2.0),
                        palette.text,
                    );
                    detail.paint(
                        ui,
                        pos2(
                            rect.right() - detail.size().x - 8.0,
                            rect.center().y - detail.size().y / 2.0,
                        ),
                        palette.secondary,
                    );
                    if response.hovered() {
                        app.mention_selected = index;
                    }
                    if (down || up) && index == app.mention_selected {
                        response.scroll_to_me(Some(Align::Center));
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        picked = Some((id.clone(), label.clone()));
                    }
                }
            });
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(suggestion_list_id(), list.response.rect));
    strip_gap(ui);
    if let Some((id, name)) = picked {
        app.actions.push(Action::InsertMention {
            id,
            name,
            start,
            end,
        });
    }
}

/// Draws the composer and queues sends with the originating account and selected mentions.
pub(crate) fn composer(app: &mut App, ui: &mut egui::Ui, chat: &Chat) {
    let margin = transcript_side(&app.conversation_palette());
    composer_with_capabilities(app, ui, chat, true, None, margin);
}

/// Extra controls at the composer's right end, before Send: the linked
/// view's destination and scheduling, measured ahead so the text field
/// yields exactly their width.
pub(crate) struct ComposerExtras<'a> {
    pub width: f32,
    pub render: &'a mut dyn FnMut(&mut App, &mut egui::Ui),
}

/// `margin` is the room between the composer's field and the chat's left,
/// right and bottom edges: the transcript's side margin in a conversation,
/// so the field lines up with the bubbles above it.
pub(crate) fn composer_with_capabilities(
    app: &mut App,
    ui: &mut egui::Ui,
    chat: &Chat,
    attachments: bool,
    mut send_extras: Option<ComposerExtras>,
    margin: i8,
) {
    run_more_pending(app, ui.ctx());
    // The linked view writes to a member chat, but its text, Drafts button
    // and panel belong to the person's one draft, the open chat's.
    let draft_key = app.linked_draft_owner(&chat.id);
    let palette = app.conversation_palette();
    let thread_read_only =
        super::reply_threads::modal(app, ui) && !super::reply_threads::interactive(ui.ctx());
    let shown = egui::Panel::bottom("composer")
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(Margin {
                    left: margin,
                    right: margin,
                    top: 0,
                    bottom: margin,
                }),
        )
        .show(ui, |ui| {
            // Results own input. Returning from shortcut dispatch alone does not
            // stop the background TextEdit from inserting Enter or typed text.
            if app.audience_queue.as_ref().is_some_and(|queue|queue.visible){
                ui.disable();
                ui.memory_mut(|memory|memory.surrender_focus(egui::Id::new("composer-text")));
            }

            if thread_read_only {
                ui.disable();
                ui.memory_mut(|memory| memory.surrender_focus(composer_text_id()));
            }
            if super::reply_threads::owns(app, ui.ctx())
                && super::reply_threads::interactive(ui.ctx())
                && app.editing.is_none()
                && app.scheduling_draft.is_none()
                // A reply to one message is named by the composer's own
                // reply line; naming it here too would show it twice.
                && !app.reply_to.as_ref().is_some_and(|target| {
                    target.chat.is_some() || app.reply_preview(target, &chat.id).is_some()
                })
            {
                ui.separator();
                ui.label(egui::RichText::new(crate::i18n::gettext(app.locale, "Replying in this thread")).strong().color(palette.text));
                if let Some(target) = app.reply_to.clone().or_else(|| super::reply_threads::default_reply(app, ui.ctx(), &chat.id)) {
                    let source = target.chat.as_deref().unwrap_or(&chat.id);
                    let summary = app.conversations.get(source).and_then(|c| c.messages.iter().find(|m| m.id == target.id)).map(|m| m.content.summary_in(app.locale)).unwrap_or_default();
                    ui.add(egui::Label::new(egui::RichText::new(summary).small().color(palette.secondary)).truncate());
                }
            }
            super::message_key_menu::show(app, ui);
            if super::message_key_menu::is_open(ui.ctx()) {
                ui.memory_mut(|memory| memory.surrender_focus(egui::Id::new("composer-text")));
            }
            if let Some((selected_chat, selected)) = app.selection.clone()
                && selected_chat == chat.id
            {
                selection_bar(app, ui, &chat.id, &selected);
                return;
            }
            if !chat.can_send() {
                if chat.kind == crate::model::ChatKind::Broadcast {
                    // A channel we left says so; the rest are only read-only.
                    ui.vertical_centered(|ui| {
                        theme::text(
                            ui,
                            if chat.left {
                                crate::i18n::gettext(app.locale, "You left this channel")
                            } else {
                                crate::i18n::gettext(
                                    app.locale,
                                    "Channels are read-only in Solmu",
                                )
                            }
                            .as_ref(),
                            theme::regular(13.5),
                            palette.secondary,
                        );
                    });
                    return;
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    // A group we left says so instead of blaming the admins:
                    // either we left it here, or the phone says we are no
                    // longer a member.
                    let ours = app.our_ids();
                    let left = chat.left
                        || (!ours.is_empty()
                            && !chat.participants.is_empty()
                            && !chat.lists_any(&ours));
                    if left {
                        theme::text(
                            ui,
                            crate::i18n::gettext(app.locale, "You left this group"),
                            theme::regular(13.5),
                            palette.secondary,
                        );
                    } else {
                        ui.horizontal(|ui| {
                            let width = 230.0;
                            ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                            theme::text(ui, "Only", theme::regular(13.5), palette.secondary);
                            theme::text(ui, "admins", theme::semibold(13.5), palette.accent);
                            theme::text(
                                ui,
                                "can send messages",
                                theme::regular(13.5),
                                palette.secondary,
                            );
                        });
                    }
                    ui.add_space(8.0);
                });
                return;
            }
            // A refused voice message waits in its own chat only.
            let unsent_voice = app
                .unsent_voice
                .as_ref()
                .filter(|(unsent, _)| app.linked_draft_owner(unsent) == app.open_chat.as_deref().unwrap_or(&chat.id))
                .map(|(_, samples)| samples.len());
            if let Some(samples) = unsent_voice
                && app.editing.is_none()
            {
                unsent_voice_strip(app, ui, samples);
            }
            if !app.draft_states.get(&draft_key).is_some_and(|s| s.shelf_open) {
                draft_controls(app, ui, &draft_key);
            }
            // An edit or a reply is the composer's own top row, drawn inside
            // it below. An edit wins: replying ends it and editing drops a
            // reply, so both are never set by the user.
            let mut top = None;
            if app.editing.is_some() {
                top = Some(TopLine::editing(app));
            } else if let Some(reply_id) = app.reply_to.clone() {
                match app.reply_preview(&reply_id, &chat.id).cloned() {
                    Some(quoted) => top = Some(TopLine::Quote(Box::new(quoted))),
                    // Losing the source page must never silently turn a
                    // private reply into an unquoted send. The worker
                    // resolves the original from the archive on Send.
                    None if reply_id.chat.is_some() => top = Some(TopLine::Unavailable),
                    None => app.reply_to = None,
                }
            }
            app.prepare_composer_undo(ui.ctx());
            let id = egui::Id::new("composer-text");
            let has_focus = ui.memory(|memory| memory.has_focus(id));
            super::proofread::observe(app, ui.ctx(), id, has_focus);
            let enter_sends = app.settings.enter_sends;
            let (typed_colon, typed_at, typed_text) = ui.input(|input| {
                let typed = |needle: &str| {
                    input
                        .events
                        .iter()
                        .any(|event| matches!(event, egui::Event::Text(text) if text == needle))
                };
                let text: String = if has_focus {
                    input
                        .events
                        .iter()
                        .filter_map(|event| match event {
                            egui::Event::Text(text) => Some(text.as_str()),
                            _ => None,
                        })
                        .collect()
                } else {
                    String::new()
                };
                (has_focus && typed(":"), has_focus && typed("@"), text)
            });
            if !app.pending.is_empty() {
                pending_strip(app, ui);
            }
            if app.recording.is_some() {
                let (_, line) = composer_line(ui, &palette);
                widgets::raised(ui, &palette, composer_pill(&palette), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if let Some(top) = &top {
                            top_line(app, ui, chat, top, line, TOOL_HIT);
                        }
                        recording_strip(app, ui, send_extras.as_mut())
                    })
                });
                return;
            }
            emoji_suggestions(app, ui, id);
            mention_picker(app, ui, chat, id);
            // `consume_key(NONE, Enter)` also matches Shift+Enter. Check the
            // event modifiers directly. An active suggestion list consumes
            // plain Enter first when it has a selection.
            let send_key = has_focus
                && app.dialog.is_none()
                && app.ghost_ui.compose.is_none()
                        && !app.audience_queue.as_ref().is_some_and(|queue|queue.visible)
                && app.pending_picture_preview.is_none()
                && ui.input_mut(|input| {
                    let mut sent = false;
                    input.events.retain(|event| {
                        if sent {
                            return true;
                        }
                        let is_send = matches!(
                            event,
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.shift && !modifiers.alt
                                && (if enter_sends { !modifiers.command && !modifiers.ctrl } else { modifiers.command })
                        );
                        sent |= is_send;
                        !is_send
                    });
                    sent
                });
            // Shift+Ctrl+Enter (Cmd on a Mac) schedules the draft instead of
            // sending it; plain Enter and the send shortcut stay untouched.
            let schedule_key = has_focus
                && app.dialog.is_none()
                && app.ghost_ui.compose.is_none()
                        && !app.audience_queue.as_ref().is_some_and(|queue|queue.visible)
                && app.pending_picture_preview.is_none()
                && app.editing.is_none()
                && ui.input_mut(|input| {
                    let mut scheduled = false;
                    input.events.retain(|event| {
                        if scheduled {
                            return true;
                        }
                        let is_schedule = matches!(
                            event,
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if modifiers.shift && modifiers.command && !modifiers.alt
                        );
                        scheduled |= is_schedule;
                        !is_schedule
                    });
                    scheduled
                });
            // The Enter combo that inserts a newline (Shift+Enter by
            // default, plain Enter when Enter does not send) never becomes a
            // Text event either, so a pending trigger expands before the
            // line break goes in.
            let newline_key = has_focus
                && ui.input_mut(|input| {
                    let mut inserted = false;
                    input.events.retain(|event| {
                        if inserted {
                            return true;
                        }
                        let is_newline = matches!(
                            event,
                            egui::Event::Key {
                                key: Key::Enter,
                                pressed: true,
                                modifiers,
                                ..
                            } if !modifiers.alt
                                && !modifiers.ctrl
                                && (if enter_sends {
                                    modifiers.shift && !modifiers.command
                                } else {
                                    !modifiers.shift && !modifiers.command
                                })
                        );
                        inserted |= is_newline;
                        !is_newline
                    });
                    inserted
                });
            if newline_key {
                // A selection is replaced by the line break, as native text
                // editing does; expansion only runs at a bare cursor.
                if !app.replace_composer_selection(ui.ctx(), "\n") {
                    expand_composer_replacement(app, ui.ctx());
                    app.insert_in_composer(ui.ctx(), "\n");
                }
            }
            let mut send_click = false;
            // Every control sits in a band as tall as a one-line field at the
            // bottom of the row, centred on it. The field grows to six lines
            // above that band, so the buttons stay beside its last line.
            let (line_height, line) = composer_line(ui, &palette);
            // The space between text buttons (Cancel and Save edit), which the
            // tool row's icons do not use.
            let button_gap = ui.spacing().item_spacing.x;
            let (tool_lead, text_inset) = composer_insets(line);
            // The send circle is smaller than the row by a gap on each side,
            // so it never touches the field's border, even grown on hover.
            // Save edit is as wide as its label.
            let circle = (line - 2.0 * SEND_BUTTON_GAP).max(0.0);
            let button_width = if app.editing.is_some() {
                let label = crate::i18n::gettext(app.locale, "Save edit");
                let font = egui::TextStyle::Button.resolve(ui.style());
                let text_width = ui.painter().layout_no_wrap(label.into_owned(), font, palette.text).size().x;
                (text_width + 2.0 * ui.spacing().button_padding.x).max(100.0)
            } else { circle };
            // Send takes the mic's hit area, the circle centred in it, so
            // typing the first letter moves nothing; Save edit keeps the same
            // room around it, so it ends where the circle does.
            let send_pad = ((TOOL_HIT - circle) / 2.0).max(0.0);
            let send_slot = button_width + 2.0 * send_pad;
            let view_once = super::view_once::visible(
                app.editing.is_some(),
                chat.backend_account.is_some() || chat.backend_origin.is_some(),
                app.pending_supports_view_once(),
                app.pending_view_once,
            );
            let view_once_width = if view_once { TOOL_HIT + TOOL_GAP } else { 0.0 };
            // Cancel sits beside Save while a sent message is edited.
            let cancel_label = crate::i18n::gettext(app.locale, "Cancel").into_owned();
            let cancel_width = if app.editing.is_some() {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let text_width = ui.painter().layout_no_wrap(cancel_label.clone(), font, palette.text).size().x;
                (text_width + 2.0 * ui.spacing().button_padding.x).max(72.0) + button_gap
            } else { 0.0 };
            // How many messages wait in this chat shows beside Send whatever
            // the field holds, except while a sent message is edited.
            let scheduled_here = schedule_indicator(app, chat);
            let scheduled_count = scheduled_here.map_or(0, |(_, count)| count);
            let schedule_kind = scheduled_here.filter(|_| app.editing.is_none());
            let schedule_width = if schedule_kind.is_some() { TOOL_HIT + TOOL_GAP } else { 0.0 };
            // Send options sit against Send and exist only for a message that
            // could be sent: an empty field has nothing to delay. The first
            // character changes that mid-frame, so the frame is laid out
            // again below once it has.
            let later_visible = app.editing.is_none() && super::send_later::enabled(app);
            ui.ctx().data_mut(|data| data.insert_temp(send_options_shown_id(), later_visible));
            let later_width = if later_visible {
                super::send_later::width(ui.ctx()) + TOOL_GAP
            } else { 0.0 };
            // Infrequent actions share one overflow button. While the
            // keyboard dock for reactions is open it is not offered again.
            let more_visible = app.editing.is_none() && !super::message_key_menu::is_open(ui.ctx());
            let more_width = if more_visible { TOOL_HIT + TOOL_GAP } else { 0.0 };
            let extras_width = send_extras
                .as_ref()
                .map(|extras| extras.width + 2.0 * button_gap - TOOL_GAP)
                .unwrap_or(0.0);
            let field_margin = ((line - line_height) / 2.0).round().max(0.0);
            // Measure this frame's draft at the text column's width, so the
            // field and the panel holding it grow on the keystroke that wraps
            // a line rather than a frame later, which made them jump.
            let wrap_id = id.with("wrap");
            let measured_height = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(wrap_id))
                .map(|wrap| {
                    let format =
                        egui::TextFormat::simple(theme::regular(BODY_SIZE), palette.text);
                    crate::bidi::layout_editor(ui, &app.composer, &format, wrap, true)
                        .0
                        .size()
                        .y
                })
                .or_else(|| ui.ctx().read_response(id).map(|previous| previous.rect.height()))
                .unwrap_or(line_height);
            let text_height = measured_height.clamp(line_height, line_height * 6.0);
            // Only a draft taller than the cap scrolls; below it the field
            // has grown to fit, so a bar there is rounding, not overflow.
            let composer_overflows = measured_height > line_height * 6.0 + 0.5;
            let row_height = (text_height + 2.0 * field_margin).max(line);
            let pill = widgets::raised(ui, &palette, composer_pill(&palette), |ui| {
            ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(top) = &top {
                // A reply's cross sits over Send or the mic, an edit's over
                // Save edit.
                let slot = if app.editing.is_some() { send_slot } else { TOOL_HIT };
                top_line(app, ui, chat, top, line, slot);
            }
            // The field takes the pill's whole width on its own row.
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), row_height),
                Layout::left_to_right(Align::Min),
                |ui| {
                let field_width = ui.available_width();
                // The ink is centred on the field row, not the line box: the
                // span from a capital's top to a descender's bottom sits as far
                // from the field's top as from its bottom. Inter's box leaves
                // more room above the capitals than below the descenders, and
                // at fractional scales the glyphs round to the pixel grid off
                // centre in it. Measured at this scale, snapped to a pixel.
                let ink_middle = ink_middle(ui, line_height);
                let top = fastframe_text::snap_to_pixels(
                    line / 2.0 - ink_middle,
                    ui.ctx().pixels_per_point(),
                )
                .max(0.0);
                let bottom = (row_height - text_height - top).max(0.0);
                // The text starts at the content edge the first tool icon
                // shares, and keeps as much room at the right end.
                let side = text_inset.round();
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin {
                        left: side as i8,
                        right: side as i8,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.set_width((field_width - 2.0 * side).max(0.0));
                        ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(top);
                        // Grow from one to six lines, then scroll. The height
                        // is this frame's draft, measured above, rather than
                        // the scroll area's memory of the last frame.
                        crate::theme::shot_bars(ui);
                        egui::ScrollArea::vertical()
                            .id_salt("composer-scroll")
                            .max_height(text_height)
                            .min_scrolled_height(text_height)
                            .scroll_bar_visibility(if composer_overflows {
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                            } else {
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden
                            })
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Keep emoji in the buffer so character offsets match, then
                                // paint their color bitmaps over the transparent glyphs.
                                let mut clusters: Vec<(usize, usize, String)> = Vec::new();
                                let format = egui::TextFormat::simple(
                                    theme::regular(BODY_SIZE),
                                    palette.text,
                                );
                                let composer_rtl = crate::bidi::base_rtl(&app.composer);
                                let mut layouter = |ui: &egui::Ui,
                                                    text: &dyn egui::TextBuffer,
                                                    wrap: f32| {
                                    let (galley, found) = crate::bidi::layout_editor(
                                        ui,
                                        text.as_str(),
                                        &format,
                                        wrap,
                                        true,
                                    );
                                    clusters = found;
                                    galley
                                };
                                let wrap = ui.available_width();
                                ui.ctx().data_mut(|data| data.insert_temp(wrap_id, wrap));
                                let before_edit = app.composer.clone();
                                let undoing = ui.input(|input| input.events.iter().any(|event| matches!(event,
                                    egui::Event::Key { key: Key::Z, pressed: true, modifiers, .. }
                                        if modifiers.command && !modifiers.shift && !modifiers.alt
                                )));
                                let deleting = ui.input(|input| input.events.iter().any(|event| matches!(event,
                                    egui::Event::Cut | egui::Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. }
                                )));
                                let placeholder_text = if app.pending.is_empty() {
                                    crate::i18n::gettext(app.locale, "Type a message")
                                } else {
                                    crate::i18n::gettext(app.locale, "Add a caption")
                                };
                                // Until the first message sent from Solmu goes
                                // through, the empty box also names its keys,
                                // dim after the placeholder on its one row.
                                let keys = (app.composer.is_empty() && !app.settings.composer_hint_done)
                                    .then(|| composer_keys_hint(ui, app, enter_sends, &placeholder_text, wrap));
                                let dim = |text: String| {
                                    egui::RichText::new(text)
                                        .color(palette.dim)
                                        .font(theme::regular(BODY_SIZE))
                                };
                                let (placeholder_text, keys) = match keys {
                                    Some(KeysHint::Instead(short)) => (short, None),
                                    Some(KeysHint::After(keys)) => (placeholder_text.into_owned(), Some(keys)),
                                    None => (placeholder_text.into_owned(), None),
                                };
                                // The placeholder starts a caret's room in, so
                                // the caret at the text's start stands before
                                // its first letter rather than on it. The
                                // layout puts its atom gap after the spacer.
                                // Marked as shrinking, the placeholder keeps
                                // its own width and the keys follow it.
                                let mut placeholder = egui::Atoms::new((
                                    egui::Atom::default().atom_size(vec2(
                                        (CARET_ROOM - ui.spacing().icon_spacing).max(0.0),
                                        line_height,
                                    )),
                                    dim(placeholder_text).atom_shrink(keys.is_some()),
                                ));
                                if let Some(keys) = keys {
                                    placeholder.push_right(dim("·".to_owned()));
                                    placeholder.push_right(dim(keys));
                                }
                                let output = egui::TextEdit::multiline(&mut app.composer)
                                    .id(id)
                                    .frame(Frame::NONE)
                                    .margin(Margin::ZERO)
                                    .hint_text(placeholder)
                                    .font(theme::regular(BODY_SIZE))
                                    .text_color(palette.text)
                                    .desired_rows(1)
                                    .desired_width(f32::INFINITY)
                                    .horizontal_align(if composer_rtl {
                                        Align::RIGHT
                                    } else {
                                        Align::LEFT
                                    })
                                    .return_key(if enter_sends {
                                        Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                                    } else {
                                        Some(KeyboardShortcut::new(Modifiers::NONE, Key::Enter))
                                    })
                                    .layouter(&mut layouter)
                                    .show(ui);
                                for (start, length, cluster) in &clusters {
                                    let Some(bounds) = crate::bidi::char_bounds(
                                        &output.galley,
                                        *start,
                                        start + length,
                                    ) else {
                                        continue;
                                    };
                                    // Skip emoji clusters split across rows.
                                    if bounds.height() > line_height * 1.5 {
                                        continue;
                                    }
                                    let rect = bounds.translate(output.galley_pos.to_vec2());
                                    crate::emoji::paint_cluster(ui, cluster, rect);
                                }
                                super::proofread::decorate(app, ui, &output, &palette);
                                // The row was sized from last frame's text. When a
                                // keystroke wraps or unwraps a line, lay the frame
                                // out again instead of showing the field a frame
                                // late, which made it jump while typing.
                                // egui sizes the box before applying the keystroke,
                                // and text typed into an empty field reaches its
                                // galley a frame later still, so measure the
                                // edited draft itself.
                                let painted = Rect::from_min_size(
                                    output.galley_pos,
                                    output.galley.size(),
                                );
                                let measured = crate::bidi::layout_editor(
                                    ui,
                                    &app.composer,
                                    &format,
                                    wrap,
                                    true,
                                )
                                .0
                                .size()
                                .y
                                .clamp(line_height, line_height * 6.0);
                                ui.ctx().data_mut(|data| {
                                    data.insert_temp(composer_text_id(), painted);
                                });
                                if (measured - text_height).abs() > 0.5 {
                                    ui.ctx().request_discard("composer height changed");
                                }
                                let response = output.response.response.clone().tab_stop(Stop::Composer);
                                ui.ctx().accesskit_node_builder(response.id, |node| node.set_label("Message"));
                                if response.changed() {
                                    if app.editing.is_none() && app.composer_holds_draft() {
                                        let text = app.composer.clone();
                                        let state = app.draft_states.entry(draft_key.clone()).or_default();
                                        state.edit(&before_edit, &text, deleting);
                                        if undoing { state.undo_recovery(&before_edit, &text); }
                                    }
                                    app.actions.push(Action::Composing {
                                        chat: chat.id.clone(),
                                        composing: true,
                                    });
                                    let cursor = output
                                        .cursor_range
                                        .map(|range| range.primary.index.0)
                                        .unwrap_or_else(|| app.composer.chars().count());
                                    if typed_colon
                                        && let Some(at) = standalone_trigger(
                                            &app.composer,
                                            cursor,
                                            ':',
                                        )
                                    {
                                        app.picker = None;
                                        app.emoji_start = Some(at);
                                        app.emoji_selected = 0;
                                        app.mention_start = None;
                                    } else if typed_at
                                        && chat.is_group()
                                        && !chat.participants.is_empty()
                                        && let Some(at) = standalone_trigger(
                                            &app.composer,
                                            cursor,
                                            '@',
                                        )
                                    {
                                        app.emoji_start = None;
                                        app.mention_start = Some(at);
                                        app.mention_selected = 0;
                                    } else if app.emoji_start.is_some() {
                                        app.emoji_selected = 0;
                                    }
                                }
                                // macOS text replacements never reach an egui
                                // canvas, so they are applied here: a
                                // delimiter keystroke expands the trigger it
                                // closes. Paste arrives as Event::Paste, not
                                // Text, and is left alone, as the system
                                // expander leaves it.
                                if typed_text
                                    .chars()
                                    .next_back()
                                    .is_some_and(crate::text_replace::is_delimiter)
                                {
                                    expand_composer_replacement(app, ui.ctx());
                                }
                                let cursor = output
                                    .cursor_range
                                    .map(|range| range.primary.index.0)
                                    .unwrap_or_else(|| app.composer.chars().count());
                                if app.emoji_start.is_some()
                                    && active_emoji(&app.composer, app.emoji_start, cursor).is_none()
                                {
                                    app.emoji_start = None;
                                }
                                if app.mention_start.is_some()
                                    && active_mention(&app.composer, app.mention_start, cursor)
                                        .is_none()
                                {
                                    app.mention_start = None;
                                }
                                // The composer waits for the image preview to
                                // close before taking focus back.
                                if app.focus_composer
                                    && app.image_preview.is_none()
                                    && app.sticker_view.is_none()
                                {
                                    app.focus_composer = false;
                                    response.request_focus();
                                }
                            });
                        ui.add_space(bottom);
                        });
                    });
                },
            );
            // Every control sits in a row beneath it, as tall as a one-line
            // field, so the controls keep their place as the draft grows.
            let tools_row = ui.allocate_ui_with_layout(
                vec2(ui.available_width(), line),
                Layout::left_to_right(Align::Center),
                |ui| {
                // Every tool is one hit area apart from the next, and the
                // first icon starts at the text's left edge.
                ui.spacing_mut().item_spacing.x = TOOL_GAP;
                ui.add_space(tool_lead);
                if app.editing.is_none() {
                    if draft_button_visible(app, &draft_key) {
                        last_line(ui, line, |ui| draft_button(app, ui, &draft_key));
                    }
                    if attachments {
                    let attach = crate::i18n::gettext(app.locale, "Attach");
                    let tools = last_line(ui, line, |ui| theme::icon_button_named(
                        ui,
                        Icon::Paperclip,
                        TOOL_ICON,
                        if app.composer_tools_open {
                            palette.accent
                        } else {
                            palette.secondary
                        },
                        palette.text,
                        &attach,
                    ))
                    .tab_stop(Stop::Attach);
                    composer_tooltip(ui, &tools, &attach, palette.secondary);
                    composer_tools_menu(app, chat, &tools);
                    }
                    let emoji = if attachments { "Emoji, GIFs, and stickers" } else { "Emoji (text only)" };
                    let smile = last_line(ui, line, |ui| theme::icon_button_named(
                        ui,
                        Icon::Smile,
                        TOOL_ICON,
                        if app.picker.is_some() {
                            palette.accent
                        } else {
                            palette.secondary
                        },
                        palette.text,
                        emoji,
                    )).tab_stop(Stop::Emoji);
                    composer_tooltip(ui, &smile, emoji, palette.secondary);
                    app.picker_anchor = Some(smile.rect);
                    if smile.clicked() {
                        if app.composer_tools_open {
                            app.actions.push(Action::SetComposerTools(false));
                        }
                        app.actions.push(Action::TogglePicker(PickerTab::Emoji));
                    }
                }
                // Send and its companions close the row, the last one as far
                // from the row's end as the first tool is from its start.
                let right_width = send_slot
                    + tool_lead
                    + view_once_width
                    + cancel_width
                    + schedule_width
                    + extras_width
                    + later_width
                    + more_width;
                ui.add_space((ui.available_width() - right_width).max(0.0));
                if more_visible {
                    let label = crate::i18n::gettext(app.locale, "More actions");
                    let more = last_line(ui, line, |ui| theme::icon_button_named(
                        ui,
                        Icon::Ellipsis,
                        TOOL_ICON,
                        palette.secondary,
                        palette.text,
                        &label,
                    ))
                    .tab_stop(Stop::More);
                    composer_tooltip(ui, &more, &label, palette.secondary);
                    composer_more_menu(app, chat, &more);
                }
                if let Some(extras) = send_extras.as_mut() {
                    // The extras are not tool icons: they keep the ordinary
                    // spacing around and inside them.
                    ui.add_space(button_gap - TOOL_GAP);
                    last_line(ui, line, |ui| {
                        ui.spacing_mut().item_spacing.x = button_gap;
                        (extras.render)(app, ui)
                    });
                    ui.add_space(button_gap - TOOL_GAP);
                }
                if view_once
                    && last_line(ui, line, |ui| view_once_button(app, ui))
                        .tab_stop(Stop::ViewOnce)
                        .clicked()
                {
                    app.actions.push(Action::SetPendingViewOnce(!app.pending_view_once));
                }
                if let Some((recurring, count)) = schedule_kind
                    && last_line(ui, line, |ui| schedule_button(app, ui, recurring, count))
                        .tab_stop(Stop::Schedule)
                        .clicked()
                {
                    app.actions.push(Action::ShowDialog(Dialog::ScheduledList));
                }
                if app.editing.is_none() {
                    // Hidden Send options take no room: an empty band there
                    // still cost a gap the row's width did not count, which
                    // pushed an empty composer past the window's right edge.
                    // The call still runs, so it can close its menu.
                    let pick = if later_visible {
                        last_line(ui, line, |ui| super::send_later::button(app, ui, chat, schedule_key, scheduled_count))
                    } else {
                        super::send_later::button(app, ui, chat, schedule_key, scheduled_count)
                    };
                    match pick {
                        super::send_later::Pick::SendNow => send_click = true,
                        super::send_later::Pick::SaveDraft => save_composer_draft(app, &draft_key),
                        super::send_later::Pick::Nothing => {}
                    }
                } else {
                    let cancel = last_line(ui, line, |ui| {
                        ui.add_sized(
                            vec2(cancel_width - button_gap, line - 2.0 * SEND_BUTTON_GAP),
                            egui::Button::new(cancel_label.as_str()),
                        )
                    })
                    .tab_stop(Stop::CancelEdit);
                    ui.add_space(button_gap - TOOL_GAP);
                    if cancel.clicked() {
                        app.actions.push(Action::CancelEdit);
                        app.focus_composer = true;
                    }
                }
                let ready = !app.composer.trim().is_empty()
                    || !app.pending.is_empty()
                    || (unsent_voice.is_some() && app.editing.is_none());
                let (fill, hover, icon) = if ready {
                    (palette.accent, palette.accent_hover, palette.on_accent)
                } else {
                    (palette.surface, palette.surface_hover, palette.dim)
                };
                last_line(ui, line, |ui| {
                    // The room after the button is the only space in this group.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if !ready && app.editing.is_none() && attachments {
                        // An empty composer changes the send button to record:
                        // an icon like the row's others, in the same hit area.
                        let record = theme::icon_button_named(
                            ui,
                            Icon::Mic,
                            TOOL_ICON,
                            palette.secondary,
                            palette.text,
                            "Record a voice message",
                        );
                        composer_tooltip(ui, &record, "Record a voice message", palette.secondary);
                        theme::focus_outline(ui, record.id, record.rect, record.rect.width() / 2.0);
                        if record.tab_stop(Stop::Send).clicked() {
                            app.actions.push(Action::StartRecording);
                        }
                    } else {
                        ui.add_space(send_pad);
                        let icon_kind = if app.editing.is_some() {
                            Icon::Check
                        } else {
                            Icon::Send
                        };
                        let send_response = ui
                            .add_enabled_ui(ready, |ui| {
                                if app.editing.is_some() {
                                    ui.add_sized(vec2(button_width, line - 2.0 * SEND_BUTTON_GAP), egui::Button::new(egui::RichText::new(crate::i18n::gettext(app.locale, "Save edit")).color(if ready { palette.on_accent } else { palette.dim })).fill(fill))
                                } else {
                                    let send = theme::circle_button_named(ui, icon_kind, button_width, fill, hover, icon, "Send (right-click or hold: send later)");
                                    composer_tooltip(ui, &send, "Send (right-click or hold: send later)", palette.secondary);
                                    send
                                }
                                    .tab_stop(Stop::Send)
                            })
                            .inner;
                        if app.editing.is_some() {
                            ui.ctx().data_mut(|data| data.insert_temp(save_edit_id(), send_response.rect));
                        }
                        if send_response.clicked() {
                            send_click = true;
                        }
                        // Right-click or a long press schedules instead of
                        // sending; an ordinary click is untouched.
                        if app.editing.is_none()
                            && (send_response.secondary_clicked() || send_response.long_touched())
                        {
                            super::send_later::open(ui.ctx(), app, chat);
                        }
                        ui.add_space(send_pad);
                    }
                    ui.add_space(tool_lead);
                });
                },
            );
            ui.ctx().data_mut(|data| data.insert_temp(composer_tools_id(), tools_row.response.rect));
            });
            });
            // Keyed by chat: a chat opened with its composer focused by
            // the app starts neutral, even if focus never left the field.
            field_focus_ring(ui, id, id.with(&chat.id), pill.response.rect);
            ui.ctx()
                .data_mut(|data| data.insert_temp(composer_pill_id(), pill.response.rect));
            if (send_key || send_click)
                && app.pending_picture_preview.is_none()
                && app.scheduling_draft.is_none()
                && (!app.composer.trim().is_empty() || !app.pending.is_empty())
            {
                // Enter reaches the composer as a key event, never a Text
                // event, so a trigger at the cursor saw no delimiter:
                // expand it before the text leaves. Clicking Send does not
                // commit a trigger; pasted or unfinished text stays as is.
                if send_key {
                    expand_composer_replacement(app, ui.ctx());
                }
                let text = std::mem::take(&mut app.composer);
                if app.pending.is_empty() {
                    app.actions.push(Action::SendText {
                        chat: chat.id.clone(),
                        text,
                        quoting: app.reply_to.clone(),
                    });
                } else {
                    if let Some(state) = app.draft_states.get_mut(&draft_key) { state.resumed = None; }
                    app.actions.push(Action::SendPending {
                        account: app.account().id.clone(),
                        mentions: app.composer_mentions(),
                        chat: chat.id.clone(),
                        caption: text,
                    });
                }
                app.focus_composer = true;
            } else if (send_key || send_click) && app.pending_picture_preview.is_none() && unsent_voice.is_some() && app.editing.is_none() {
                // An empty composer with a refused voice message: Send tries
                // that message again.
                app.actions.push(Action::SendRecording);
                app.focus_composer = true;
            }
        });
    // A bottom panel is placed from last frame's height. When the composer
    // grows or shrinks, lay the frame out again so it never shows the field
    // hanging below the window or a gap above it for a frame.
    let send_options_now = app.editing.is_none() && super::send_later::enabled(app);
    let send_options_laid_out = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(send_options_shown_id()));
    if send_options_laid_out.is_some_and(|shown| shown != send_options_now) {
        ui.ctx().request_discard("send options appeared or went");
    }
    let height = shown.response.rect.height();
    let height_id = egui::Id::new("composer-panel-height");
    let previous = ui.ctx().data_mut(|data| {
        let previous = data.get_temp::<f32>(height_id);
        data.insert_temp(height_id, height);
        previous
    });
    if previous.is_some_and(|previous| (previous - height).abs() > 0.5) {
        ui.ctx().request_discard("composer height changed");
    }
    // Toasts sit above the composer so they never cover its buttons.
    ui.ctx()
        .data_mut(|data| data.insert_temp(super::composer_rect_id(), shown.response.rect));
    // Kept to the next frame, whose controls' tooltips open above it.
    ui.ctx()
        .data_mut(|data| data.insert_temp(composer_last_id(), shown.response.rect));
    draft_shelf_overlay(app, ui, &draft_key, shown.response.rect);
}

fn send_options_shown_id() -> egui::Id {
    egui::Id::new("composer-send-options-shown")
}

/// Space between the linked timeline's composer field and the window at
/// the left, the right and the bottom; a conversation's composer keeps the
/// transcript's side margin instead (`transcript_side`). Its top meets the
/// message list.
pub(crate) const COMPOSER_MARGIN: i8 = 16;
/// Corner radius of the composer's rounded field: the message bubbles', so
/// the field reads as one of them rather than a pill.
pub(crate) const COMPOSER_RADIUS: u8 = widgets::BUBBLE_RADIUS;
/// The size of every icon in the composer's tool row.
const TOOL_ICON: f32 = 22.0;
/// The hit area of every icon control in the tool row: its icon and
/// `icon_button`'s padding. Send and the mic take one too, as do the
/// view-once, schedule and Drafts marks.
const TOOL_HIT: f32 = TOOL_ICON + theme::ICON_BUTTON_PAD;
/// Space between neighbouring hit areas in the tool row: they meet without
/// sharing a point, so every pair of neighbouring icons stands
/// `ICON_BUTTON_PAD` apart.
const TOOL_GAP: f32 = 0.0;
/// How far the placeholder starts after the caret at the text's start, so
/// the two-point caret stands before its first letter.
const CARET_ROOM: f32 = 4.0;
/// Padding around the text of a one-line composer row. The row, and the send
/// and record button, are one text line plus this; the controls are centred
/// on it.
const COMPOSER_PADDING: f32 = 14.0;
/// The least height of a composer row: a tool's hit area and a little room,
/// so the tools never stretch it and pull the text off its centre.
const COMPOSER_CONTROL: f32 = 36.0;
/// Space between the composer's rounded field and the buttons at its ends.
const COMPOSER_INSET: i8 = 2;
/// Gap between the send circle and the field's inner edge at the top, bottom
/// and right, beyond `COMPOSER_INSET`. The circle, and the edit buttons, are
/// the row's height minus twice this, centred on the row's centre line.
const SEND_BUTTON_GAP: f32 = 3.0;

/// Where a new user's keys hint goes in the empty message box.
enum KeysHint {
    /// The full form, after the placeholder on its row.
    After(String),
    /// The short form, in the placeholder's place: the window is too
    /// narrow for both on one row.
    Instead(String),
}

/// The keys hint the empty message box shows a new user: the full form
/// after the placeholder when both fit on its one row within `width`,
/// or else the short form in the placeholder's place.
fn composer_keys_hint(
    ui: &egui::Ui,
    app: &App,
    enter_sends: bool,
    placeholder: &str,
    width: f32,
) -> KeysHint {
    let [full, short] = if enter_sends {
        [
            crate::i18n::gettext(
                app.locale,
                "Enter sends · Shift+Enter for a new line · *bold* _italic_ ~strike~",
            ),
            crate::i18n::gettext(app.locale, "Enter sends · Shift+Enter for a new line"),
        ]
    } else {
        [
            crate::i18n::gettext(app.locale, "Ctrl+Enter sends · *bold* _italic_ ~strike~"),
            crate::i18n::gettext(app.locale, "Ctrl+Enter sends"),
        ]
    }
    .map(|form| super::keys::label(form.as_ref()));
    let measure = |text: &str| {
        ui.painter()
            .layout_no_wrap(
                text.to_owned(),
                theme::regular(BODY_SIZE),
                egui::Color32::WHITE,
            )
            .size()
            .x
    };
    let gap = ui.spacing().icon_spacing;
    // The caret's room, the placeholder, then a gap, the dot and a gap.
    let lead = CARET_ROOM + measure(placeholder) + gap + measure("·") + gap;
    if lead + measure(&full) <= width - 1.0 {
        KeysHint::After(full)
    } else {
        KeysHint::Instead(short)
    }
}

/// Where the composer's text was painted in the frame's last pass, for
/// layout tests.
pub(crate) fn composer_text_id() -> egui::Id {
    egui::Id::new("composer-text-rect")
}

/// Where the composer's row of tools was drawn, for layout tests.
pub(crate) fn composer_tools_id() -> egui::Id {
    egui::Id::new("composer-tools-row")
}

/// Where the composer's rounded field was drawn, for layout tests.
pub(crate) fn composer_pill_id() -> egui::Id {
    egui::Id::new("composer-pill")
}

/// The open chat's message list scroll offset and viewport height, as
/// `(offset.y, height)`, as of its last frame: for tests that need them
/// precisely. `App::at_bottom` covers ordinary UI checks.
pub(crate) fn scroll_metrics_id(chat: &ChatId) -> egui::Id {
    egui::Id::new(("message-scroll-metrics", chat))
}

/// How far below the top of a composer text row the middle of its ink sits,
/// at this scale: halfway from a capital's top to a descender's bottom.
fn ink_middle(ui: &egui::Ui, line_height: f32) -> f32 {
    let format = egui::TextFormat::simple(theme::regular(BODY_SIZE), Color32::WHITE);
    let (galley, _) = crate::bidi::layout_editor(ui, "Hy", &format, f32::INFINITY, true);
    widgets::ink_middle(&galley).unwrap_or(line_height / 2.0)
}

/// The height of one line of composer text, and of a one-line composer
/// row: like the composer before the rounded field, the text line with
/// padding, the send button as tall as that.
fn composer_line(ui: &egui::Ui, palette: &Palette) -> (f32, f32) {
    let line_height = ui
        .painter()
        .layout_no_wrap("x".to_owned(), theme::regular(BODY_SIZE), palette.text)
        .size()
        .y;
    let line = (line_height + COMPOSER_PADDING)
        .round()
        .max(COMPOSER_CONTROL);
    (line_height, line)
}

/// The room before the composer's first hit area and after its last, and
/// where its text starts, in a row `line` tall. Every tool sits centred in
/// the row, so in the field's rounded ends an icon's centre is as far from
/// the side as from the bottom, and the text starts where the first icon
/// does.
fn composer_insets(line: f32) -> (f32, f32) {
    let tool_lead = ((line - TOOL_HIT) / 2.0).max(0.0);
    (tool_lead, tool_lead + theme::ICON_BUTTON_PAD / 2.0)
}

/// Lays out a control centred in the composer's last-line band, however
/// tall the draft has grown, so every control shares one vertical centre.
fn last_line<R>(ui: &mut egui::Ui, line: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(0.0, line), Layout::left_to_right(Align::Center), add)
        .inner
}

/// The rounded field that holds the composer's controls, or the recorder.
fn composer_pill(palette: &Palette) -> Frame {
    // Glass over a vibrant conversation, as the header's. Either way a thin
    // neutral edge, as Slack's field has, never the accent.
    let (fill, edge) = if palette.vibrant() {
        (palette.glass(), palette.glass_edge())
    } else {
        (palette.composer_fill(), Stroke::new(1.0, palette.outline))
    };
    Frame::new()
        .fill(fill)
        .stroke(edge)
        .corner_radius(CornerRadius::same(COMPOSER_RADIUS))
        // The end buttons are inset by as much at the sides as above and
        // below, so they sit evenly in the rounded ends. A frame's stroke
        // adds to its margin, so the edge comes out of the inset: the
        // content sits as far in with an edge as without one.
        .inner_margin(Margin::same(edge_inset(edge)))
}

/// A text field drawn as the composer's is: its rounded field, raised the
/// same way, with `margin` inside, and its focus ring around the whole
/// field. `id` is the field's text editor. The New message dialog's fields
/// use it, so they cannot drift from the composer.
pub(crate) fn text_field<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: egui::Id,
    margin: Margin,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let shown = widgets::raised(
        ui,
        palette,
        composer_pill(palette).inner_margin(margin),
        add,
    );
    field_focus_ring(ui, id, id, shown.response.rect);
    shown
}

/// While the user has the field in focus, its whole edge turns the app's
/// focus colour, so the field being typed in stands out; `ui::focus_ring`
/// paints it. Focus the app hands the field, as on opening a chat, keeps
/// the neutral edge until the user clicks or taps into the field, tabs to
/// it or types in it; losing focus ends it. `key` scopes that memory: the
/// composer's is per chat. Kept in egui's frame data, never saved.
fn field_focus_ring(ui: &egui::Ui, id: egui::Id, key: egui::Id, rect: egui::Rect) {
    let ctx = ui.ctx();
    let state = key.with("user-focus");
    let focused = ctx.memory(|memory| memory.has_focus(id));
    let before = ctx
        .data(|data| data.get_temp::<UserFocus>(state))
        .unwrap_or_default();
    let user = focused && (before.user || user_focuses(ctx, rect, !before.focused));
    ctx.data_mut(|data| data.insert_temp(state, UserFocus { focused, user }));
    if user {
        theme::focus_outline(ui, id, rect, f32::from(COMPOSER_RADIUS));
    } else if focused {
        theme::no_focus_ring(ui, id);
    }
}

/// A field's focus as last seen, and whether the user gave it.
#[derive(Clone, Copy, Default)]
struct UserFocus {
    focused: bool,
    user: bool,
}

/// Whether the user acts on the focused field at `rect` this pass: a press
/// inside it, an edit, or, as focus arrives (`gained`), Tab just pressed.
fn user_focuses(ctx: &egui::Context, rect: egui::Rect, gained: bool) -> bool {
    let frame = ctx.cumulative_frame_nr();
    // egui moves focus for Tab by the end of the pass that read it, so
    // the field sees it in that pass or the next.
    let tabbed = gained
        && ctx
            .data(|data| data.get_temp::<u64>(theme::tab_frame_id()))
            .is_some_and(|tab| frame.saturating_sub(tab) <= 2);
    tabbed
        || ctx.input(|input| {
            let pressed = input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos));
            let edited = input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Ime(egui::ImeEvent::Commit(_))
                        | egui::Event::Key {
                            key: Key::Backspace | Key::Delete,
                            pressed: true,
                            ..
                        }
                )
            });
            pressed || edited
        })
}

/// The field's inner margin once its edge, which a frame adds to its margin,
/// is taken out of `COMPOSER_INSET`.
fn edge_inset(edge: Stroke) -> i8 {
    (f32::from(COMPOSER_INSET) - edge.width).round().max(0.0) as i8
}

/// The plus menu beside the composer: send files, documents or a location,
/// or create a poll.
fn composer_tools_menu(app: &mut App, chat: &Chat, plus: &egui::Response) {
    let id = plus.id.with("composer-tools");
    let mut open = app.composer_tools_open;
    let picker_open = app.picker.is_some();
    if plus.clicked() {
        open = !open;
        if open && picker_open {
            app.actions.push(Action::ClosePicker);
        }
    }
    let mut draw_open = open;
    if draw_open && !picker_open {
        egui::Popup::menu(plus)
            .id(id)
            .open_bool(&mut draw_open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .width(190.0)
            .frame(widgets::menu_frame(&app.conversation_palette()))
            .show(|ui| {
                let send_files = crate::i18n::gettext(app.locale, "Send files");
                if widgets::menu_item(
                    ui,
                    &app.conversation_palette(),
                    Some(Icon::Paperclip),
                    &send_files,
                ) {
                    app.actions.push(Action::Attach { documents: false });
                }
                // Pictures picked here keep their own bytes instead of
                // becoming compressed photos.
                let document = crate::i18n::gettext(app.locale, "Send as document");
                if widgets::menu_item(
                    ui,
                    &app.conversation_palette(),
                    Some(Icon::FileText),
                    &document,
                ) {
                    app.actions.push(Action::Attach { documents: true });
                }
                let send_location = crate::i18n::gettext(app.locale, "Send location");
                if widgets::menu_item(
                    ui,
                    &app.conversation_palette(),
                    Some(Icon::MapPin),
                    &send_location,
                ) {
                    app.actions
                        .push(Action::ShowDialog(Dialog::SendLocation(chat.id.clone())));
                }
                // Poll creation has no endpoint in the Beeper Server API,
                // so for Beeper-served chats the entry could only fail
                // after the draft; it stays for native WhatsApp chats,
                // where it works. Keyed by the chat's own origin so a
                // mixed-backend account setup keeps both correct.
                if chat.backend_origin.is_none() {
                    let create_poll = crate::i18n::gettext(app.locale, "Create poll");
                    if widgets::menu_item(
                        ui,
                        &app.conversation_palette(),
                        Some(Icon::ListChecks),
                        &create_poll,
                    ) {
                        app.actions
                            .push(Action::ShowDialog(Dialog::CreatePoll(chat.id.clone())));
                    }
                }
            });
    }
    if draw_open != app.composer_tools_open {
        app.actions.push(Action::SetComposerTools(draw_open));
    }
}

/// Offers a refused voice message for another try, or to discard it.
/// From a strip above the composer (reply, edit, unsent voice) to the field
/// it belongs to: close enough to read as one piece.
pub(crate) const STRIP_GAP: f32 = 3.0;

/// Leaves [`STRIP_GAP`] below a strip, the layout's own spacing included.
fn strip_gap(ui: &mut egui::Ui) {
    ui.add_space(STRIP_GAP - ui.spacing().item_spacing.y);
}

/// Corner radius of the strips above the composer and of its suggestion
/// lists: the composer's own, so they read as one stack with it.
const STRIP_RADIUS: u8 = COMPOSER_RADIUS;

/// The frame of a strip above the composer (unsent voice, drafts); a reply
/// or an edit is a line inside the composer instead (`top_line`).
/// It takes the composer's colour, which in the light theme is white on the
/// chat rather than the grey interface surface, so the two read as one
/// stack.
/// Its content starts 14 points in, so it lines up with the composer's
/// first tool below it.
fn strip_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.composer_fill())
        .corner_radius(CornerRadius::same(STRIP_RADIUS))
        .inner_margin(Margin {
            left: 14,
            right: 10,
            top: 6,
            bottom: 6,
        })
}

/// The emoji and @mention suggestion lists, raised above the composer like
/// the strips, with the same fill and corners.
fn suggestion_frame(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.composer_fill())
        .corner_radius(CornerRadius::same(STRIP_RADIUS))
        .inner_margin(Margin::same(SUGGESTION_INSET))
}

/// Space between a suggestion list's edge and its rows.
const SUGGESTION_INSET: i8 = 4;
/// A suggestion row's corners, concentric with the list's.
const SUGGESTION_ROW_RADIUS: f32 = (STRIP_RADIUS as i8 - SUGGESTION_INSET) as f32;

fn unsent_voice_strip(app: &mut App, ui: &mut egui::Ui, samples: usize) {
    let palette = app.conversation_palette();
    let seconds = (samples as f64 / f64::from(crate::voice::RATE))
        .round()
        .max(1.0) as u32;
    let label = crate::i18n::gettext(app.locale, "Voice message ({duration}) not sent")
        .replace("{duration}", &crate::util::duration(seconds));
    let discard = crate::i18n::gettext(app.locale, "Discard voice message");
    widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::Mic, 16.0, palette.danger);
            theme::text(ui, &label, theme::semibold(12.5), palette.danger);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = theme::icon_button_named(
                    ui,
                    Icon::X,
                    16.0,
                    palette.secondary,
                    palette.text,
                    discard.as_ref(),
                );
                composer_tooltip(ui, &button, &discard, palette.secondary);
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("unsent-voice-discard"), button.rect)
                });
                if button.clicked() {
                    app.actions.push(Action::DiscardUnsentVoice);
                }
            });
        });
    });
    strip_gap(ui);
}

/// Saved drafts show their icon and count only while there is something to
/// open: a saved draft, a recoverable cleared one, or the open shelf itself.
fn draft_button_visible(app: &App, chat: &str) -> bool {
    app.draft_states
        .get(chat)
        .is_some_and(|s| s.shelf_open || !s.visible_shelf().is_empty())
}

fn more_pending_id() -> egui::Id {
    egui::Id::new("composer-more-pending")
}

/// Keep the composer's text as a saved draft, as Ctrl+Shift+S does.
fn save_composer_draft(app: &mut App, chat: &str) {
    if app.editing.is_some() || !app.pending.is_empty() || !app.composer_holds_draft() {
        return;
    }
    let current = app.composer.clone();
    let loaded = app.draft_shelves_loaded;
    let state = app.draft_states.entry(chat.into()).or_default();
    state.loaded |= loaded;
    if state.shelf_open && state.auto_draft().is_some() {
        state.pin_auto();
    } else if !current.trim().is_empty() {
        state.keep_text(&current, true);
    } else {
        state.pin_auto();
    }
}

/// The overflow menu: actions that are useful but not frequent. React and
/// Quick Reply open their numbered dock for the latest incoming message once
/// this menu has closed; their keys and the buttons beside each message work
/// as before.
fn composer_more_menu(app: &mut App, chat: &Chat, more: &egui::Response) {
    let palette = app.conversation_palette();
    let can_save = app.pending.is_empty() && app.composer_holds_draft();
    let mut save = false;
    let mut scheduled = false;
    let mut pending: Option<u8> = None;
    #[cfg(feature = "demo")]
    if crate::demo::compose_more_menu()
        && !egui::Popup::is_id_open(&more.ctx, more.id.with("composer-more"))
    {
        egui::Popup::open_id(&more.ctx, more.id.with("composer-more"));
    }
    egui::Popup::menu(more)
        .id(more.id.with("composer-more"))
        .align(egui::RectAlign::TOP_END)
        .width(260.0)
        .frame(widgets::menu_frame(&palette))
        .show(|ui| {
            let hint = |binding: &str| -> String {
                super::keys::hint(binding)
                    .map(|found| found.to_string())
                    .unwrap_or_default()
            };
            let label = |text: &'static str| crate::i18n::gettext(app.locale, text).into_owned();
            save = widgets::menu_item_hinted(
                ui,
                &palette,
                Some(Icon::Copy),
                &label("Save draft"),
                can_save,
                Some(hint("save-draft").as_str()),
            );
            scheduled = widgets::menu_item(
                ui,
                &palette,
                Some(Icon::Clock),
                &label("Scheduled messages"),
            );
            if widgets::menu_item_hinted(
                ui,
                &palette,
                Some(Icon::Smile),
                &label("React to latest incoming"),
                true,
                Some(hint("message-react-menu").as_str()),
            ) {
                pending = Some(0);
            }
            if widgets::menu_item_hinted(
                ui,
                &palette,
                Some(Icon::MessageCircle),
                &label("Quick reply"),
                true,
                Some(hint("message-template-menu").as_str()),
            ) {
                pending = Some(1);
            }
            if save || scheduled || pending.is_some() {
                ui.close();
            }
        });
    if save {
        let draft_key = app.linked_draft_owner(&chat.id);
        save_composer_draft(app, &draft_key);
        app.focus_composer = true;
    }
    if scheduled {
        app.actions.push(Action::ShowDialog(Dialog::ScheduledList));
    }
    if let Some(kind) = pending {
        more.ctx
            .data_mut(|d| d.insert_temp(more_pending_id(), kind));
        more.ctx.request_repaint();
    }
}

/// Open the dock a closed overflow menu asked for. The dock refuses to open
/// while any popup is up, so this waits for the frame after the menu closes.
fn run_more_pending(app: &mut App, ctx: &egui::Context) {
    if egui::Popup::is_any_open(ctx) {
        return;
    }
    if let Some(kind) = ctx.data_mut(|d| d.remove_temp::<u8>(more_pending_id())) {
        super::message_key_menu::open(app, ctx, kind == 1);
    }
}

pub(crate) fn draft_button_id(chat: &str) -> egui::Id {
    egui::Id::new(("composer-drafts-button", chat))
}
pub(crate) fn draft_row_id(chat: &str, draft: u64) -> egui::Id {
    egui::Id::new(("composer-drafts-row", chat, draft))
}
fn draft_button(app: &mut App, ui: &mut egui::Ui, chat: &str) {
    let palette = app.conversation_palette();
    let open = app.draft_states.get(chat).is_some_and(|s| s.shelf_open);
    let count = app.draft_states.get(chat).map_or(0, |s| s.badge_count());
    let unseen = app
        .draft_states
        .get(chat)
        .and_then(|s| s.auto_draft())
        .is_some_and(|d| !d.seen);
    let response = ui
        .push_id(draft_button_id(chat), |ui| {
            let color = if open {
                palette.accent
            } else if count == 0 {
                palette.dim
            } else {
                palette.secondary
            };
            // One tool's hit area, its icon at the tools' size; the count
            // sits small at the icon's lower right, as the schedule mark's.
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(TOOL_HIT), Sense::click());
            theme::paint_icon(ui, Icon::Copy, rect, TOOL_ICON, color);
            if count > 0 {
                ui.painter().text(
                    rect.right_bottom() - vec2(4.0, 5.0),
                    Align2::RIGHT_BOTTOM,
                    count.to_string(),
                    theme::semibold(10.5),
                    color,
                );
            }
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    format!("{} ({count})", crate::i18n::gettext(app.locale, "Drafts")),
                )
            });
            composer_tooltip(
                ui,
                &response,
                &crate::i18n::gettext(
                    app.locale,
                    if unseen {
                        "Latest deleted text. Open Drafts; pin to keep it."
                    } else {
                        "Drafts"
                    },
                ),
                palette.secondary,
            );
            response
        })
        .inner;
    ui.ctx()
        .data_mut(|d| d.insert_temp(draft_button_id(chat), response.rect));
    if response.clicked() {
        let state = app.draft_states.entry(chat.into()).or_default();
        state.shelf_open = !state.shelf_open;
    }
}

/// Truthful local save status, retained drafts and nonblocking clear recovery.
pub(crate) fn draft_shelf_id(chat: &str) -> egui::Id {
    egui::Id::new(("draft-shelf-overlay", chat))
}
fn draft_shelf_overlay(app: &mut App, ui: &mut egui::Ui, chat: &str, composer: Rect) {
    if app.editing.is_some()
        || !app.composer_holds_draft()
        || !app.draft_states.get(chat).is_some_and(|s| s.shelf_open)
    {
        return;
    }
    let thread_top = ui
        .ctx()
        .data(|d| d.get_temp::<Rect>(egui::Id::new("message-actions-viewport")))
        .map_or(ui.ctx().content_rect().top(), |rect| rect.top());
    let bounds = Rect::from_min_max(
        pos2(composer.left(), thread_top),
        pos2(composer.right(), composer.top()),
    );
    if bounds.height() < 40.0 {
        return;
    }
    let blocker = egui::Area::new(draft_shelf_id(chat).with("shade"))
        .order(egui::Order::Foreground)
        .fixed_pos(bounds.min)
        .show(ui.ctx(), |ui| {
            let (rect, response) = ui.allocate_exact_size(bounds.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(60));
            response
        });
    let mut dismissed =
        blocker.inner.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let overlay = egui::Area::new(draft_shelf_id(chat))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(pos2(bounds.left(), bounds.bottom() - STRIP_GAP))
        .show(ui.ctx(), |ui| {
            ui.set_width(bounds.width());
            ui.set_max_height(bounds.height() - STRIP_GAP);
            draft_controls(app, ui, chat);
        });
    ui.ctx().move_to_top(overlay.response.layer_id);
    ui.ctx()
        .data_mut(|d| d.insert_temp(draft_shelf_id(chat), overlay.response.rect));
    // The button remains outside the shade, so it can toggle the shelf.
    if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
        let button = ui.ctx().data(|d| d.get_temp::<Rect>(draft_button_id(chat)));
        dismissed |= ui.input(|i| i.pointer.any_pressed())
            && !overlay.response.rect.contains(pointer)
            && !button.is_some_and(|r| r.contains(pointer));
    }
    if dismissed && let Some(state) = app.draft_states.get_mut(chat) {
        state.shelf_open = false;
    }
}

fn draft_controls(app: &mut App, ui: &mut egui::Ui, chat: &str) {
    if app.editing.is_some()
        || !app.composer_holds_draft()
        || (app.reply_to.is_some()
            && app.composer.is_empty()
            && app
                .draft_states
                .get(chat)
                .is_none_or(|s| s.recovery.is_none() && s.shelf.is_empty()))
    {
        return;
    }
    let mut state = app.draft_states.remove(chat).unwrap_or_default();
    state.loaded |= app.draft_shelves_loaded;
    state.recovery_fraction(Instant::now());
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("draft-controls-rendered"),
            (
                chat.to_owned(),
                state.status().to_owned(),
                state.shelf.len(),
                state.recovery.is_some(),
            ),
        )
    });
    // Normal autosave is silent. A real failure stays visible and recoverable.
    if !state.loaded {
        theme::text(
            ui,
            crate::i18n::gettext(app.locale, "Not saved here until restart"),
            theme::regular(12.0),
            Color32::GRAY,
        );
    }
    if state.failed {
        ui.horizontal(|ui| {
            theme::text(
                ui,
                crate::i18n::gettext(app.locale, "Not saved"),
                theme::regular(12.0),
                Color32::GRAY,
            );
            if ui
                .button(crate::i18n::gettext(app.locale, "Retry"))
                .clicked()
            {
                state.failed = false;
                state.changed = Some(std::time::Instant::now() - Duration::from_secs(1));
            }
        });
    }
    if state.shelf_open {
        state.see_auto();
        let palette = app.conversation_palette();
        widgets::raised(ui, &palette, strip_frame(&palette), |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::text(
                    ui,
                    crate::i18n::gettext(app.locale, "Drafts").into_owned(),
                    theme::semibold(12.5),
                    palette.text,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::icon_button(
                        ui,
                        Icon::X,
                        16.0,
                        palette.secondary,
                        palette.text,
                        &crate::i18n::gettext(app.locale, "Close drafts"),
                    )
                    .clicked()
                    {
                        state.shelf_open = false;
                    }
                });
            });
            if state.deleted_draft.is_some() {
                let ready = state.pending.is_none() && state.staged_shelf.is_none();
                if ui
                    .add_enabled(
                        ready,
                        egui::Button::new(crate::i18n::gettext(app.locale, "Undo")),
                    )
                    .clicked()
                {
                    state.undo_delete();
                }
            }
            egui::ScrollArea::vertical()
                .max_height((ui.available_height() - 70.0).clamp(30.0, 180.0))
                .id_salt(("draft-shelf", chat))
                .show(ui, |ui| {
                    if state.visible_shelf().is_empty() {
                        ui.label(crate::i18n::gettext(app.locale, "No saved drafts"));
                    }
                    for (index, draft) in state.visible_shelf().to_vec().into_iter().enumerate() {
                        ui.horizontal(|ui| {
                            let controls = if draft.auto { 52.0 } else { 26.0 };
                            let width = (ui.available_width()
                                - controls
                                - ui.spacing().item_spacing.x * if draft.auto { 2.0 } else { 1.0 })
                            .max(0.0);
                            let response = ui
                                .push_id(("draft-row", chat, draft.id), |ui| {
                                    let (rect, response) = ui.allocate_exact_size(
                                        vec2(width, 30.0),
                                        egui::Sense::click(),
                                    );
                                    if response.hovered() {
                                        ui.painter().rect_filled(rect, 4.0, palette.surface_hover);
                                    }
                                    // Production ids encode the save time; old/imported ids
                                    // without one must not invent a time.
                                    let stamp = if draft.id / 1000 >= 946684800 {
                                        crate::util::full_stamp((draft.id / 1000) as i64)
                                    } else {
                                        "-".to_owned()
                                    };
                                    let label = if draft.auto {
                                        format!(
                                            "{}   {}",
                                            crate::i18n::gettext(app.locale, "Latest deleted text"),
                                            draft.text.chars().take(45).collect::<String>()
                                        )
                                    } else {
                                        format!("{}   {}", index + 1, stamp)
                                    };
                                    let galley = widgets::line(
                                        ui,
                                        &label,
                                        theme::regular(13.0),
                                        palette.text,
                                        (width - 16.0).max(0.0),
                                        1,
                                    );
                                    galley.paint_decorative(
                                        ui,
                                        rect.left_center() + vec2(8.0, -galley.size().y / 2.0),
                                        palette.text,
                                    );
                                    response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            &label,
                                        )
                                    });
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(draft_row_id(chat, draft.id), rect)
                                    });
                                    response
                                })
                                .inner;
                            let response = response.on_hover_text(if app.composer.is_empty() {
                                crate::i18n::gettext(app.locale, "Resume draft").into_owned()
                            } else {
                                crate::i18n::gettext(
                                    app.locale,
                                    "Keep current text first, or clear it to resume",
                                )
                                .into_owned()
                            });
                            if response.clicked() && app.composer.is_empty() {
                                app.composer = state.resume(draft.id).unwrap_or_default();
                                app.focus_composer = true;
                                state.shelf_open = false;
                            }
                            if draft.auto
                                && theme::icon_button(
                                    ui,
                                    Icon::Pin,
                                    14.0,
                                    palette.secondary,
                                    palette.text,
                                    &format!(
                                        "{} · {}",
                                        crate::i18n::gettext(app.locale, "Pin draft"),
                                        super::keys::hint("save-draft").unwrap_or_default(),
                                    ),
                                )
                                .clicked()
                            {
                                state.pin_auto();
                            }
                            let delete_ready = state.loaded
                                && state.pending.is_none()
                                && !(state.deleted_draft.is_some() && state.staged_shelf.is_some());
                            let delete = ui
                                .add_enabled_ui(delete_ready, |ui| {
                                    theme::icon_button(
                                        ui,
                                        Icon::Trash,
                                        14.0,
                                        palette.secondary,
                                        palette.text,
                                        &crate::i18n::gettext(app.locale, "Delete draft"),
                                    )
                                    .clicked()
                                })
                                .inner;
                            if delete {
                                state.delete_draft(draft.id);
                            }
                        });
                    }
                });
        });
        strip_gap(ui);
    }
    app.draft_states.insert(chat.into(), state);
}

/// Where the edit line was drawn in the composer, for layout tests.
pub(crate) fn edit_strip_id() -> egui::Id {
    egui::Id::new("edit-strip")
}

/// Where Save edit was drawn in the composer, for layout tests.
pub(crate) fn save_edit_id() -> egui::Id {
    egui::Id::new("save-edit")
}

/// What the composer's top row shows: a reply waiting to be sent, or the
/// sent message being edited.
enum TopLine {
    /// The message being replied to.
    Quote(Box<Message>),
    /// A private reply whose original group message is not loaded.
    Unavailable,
    /// The sent message being edited: its id when it is loaded in the
    /// open chat, and its text as it was sent, plain.
    Edit {
        id: Option<String>,
        original: String,
    },
}

impl TopLine {
    /// The row for the message the composer is editing, as it is stored.
    fn editing(app: &App) -> Self {
        let message = app
            .open_chat
            .as_ref()
            .and_then(|chat| app.conversations.get(chat))
            .and_then(|conversation| app.editing.as_ref().and_then(|id| conversation.message(id)));
        Self::Edit {
            id: message.map(|message| message.id.clone()),
            original: message
                .map(|message| {
                    markup::plain(&message.summary_in(app.locale), &app.mention_list(message))
                })
                .unwrap_or_default(),
        }
    }
}

/// Size of the top line's leading icon and of its cancel cross.
const REPLY_ICON: f32 = 16.0;
/// Size of the top line's text, as the strips it replaced had.
const REPLY_TEXT: f32 = 12.5;

/// The composer's top row while replying (owner's sketch B, 2026-12-09) or
/// editing (2026-12-09). A reply shows a reply arrow, the quoted sender's
/// name in the colour it has in bubbles ("You" in the accent), then the
/// start of the message; an edit shows a pencil, then the original
/// message. The message is secondary text on the same line, cut to fit,
/// and the cancel cross is centred over the composer's last control: Send
/// or the mic, or Save edit while editing (owner, 2026-12-09). A hairline
/// in the composer's own edge colour separates the row from the text. It
/// lies on the composer's fill: no card, shadow or accent bar of its own.
/// Clicking the row jumps to the original, in this chat only. `line` is
/// the height of a one-line composer row, which sets the insets it shares
/// with the field; `slot` is the width of the last control's hit area.
fn top_line(app: &mut App, ui: &mut egui::Ui, chat: &Chat, top: &TopLine, line: f32, slot: f32) {
    let palette = app.conversation_palette();
    let (tool_lead, text_inset) = composer_insets(line);
    let hit = REPLY_ICON + theme::ICON_BUTTON_PAD;
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), tool_lead + hit), Sense::hover());
    // As far below the composer's top as its tools are above its bottom.
    let middle = rect.top() + tool_lead + hit / 2.0;
    // The cross sits over the last control, centred in its hit area.
    let cross = Rect::from_center_size(
        pos2(rect.right() - tool_lead - slot / 2.0, middle),
        Vec2::splat(hit),
    );
    let gap = ui.spacing().item_spacing.x;
    // The leading icon starts where the typed text does.
    let side = text_inset.round();
    let (who, summary, jump) = match top {
        TopLine::Quote(quoted) => {
            let who = if quoted.from_me {
                (
                    crate::i18n::gettext(app.locale, "You").into_owned(),
                    palette.accent,
                )
            } else {
                (
                    app.display_name_or(&quoted.sender, quoted.sender_name.as_deref()),
                    palette.sender(crate::util::hue(&quoted.sender)),
                )
            };
            let summary = markup::plain(&quoted.summary_in(app.locale), &app.mention_list(quoted));
            // A private reply's original lives in another chat; leaving
            // this one would leave the reply too.
            let here = app
                .reply_to
                .as_ref()
                .is_some_and(|target| target.chat.as_deref().is_none_or(|from| from == chat.id));
            (Some(who), summary, here.then(|| quoted.id.clone()))
        }
        TopLine::Unavailable => (
            None,
            crate::i18n::gettext(app.locale, "Original group message unavailable").into_owned(),
            None,
        ),
        // The edited message is in the open chat; another chat's composer
        // does not leave its chat for it.
        TopLine::Edit { id, original } => (
            None,
            original.clone(),
            id.clone()
                .filter(|_| app.open_chat.as_deref() == Some(chat.id.as_str())),
        ),
    };
    let (icon, id, cancel_tip, cancel_action) = match top {
        TopLine::Quote(_) | TopLine::Unavailable => (
            Icon::Reply,
            reply_strip_id(),
            crate::i18n::gettext(app.locale, "Cancel reply (Esc)"),
            Action::CancelReply,
        ),
        TopLine::Edit { .. } => (
            Icon::Pencil,
            edit_strip_id(),
            crate::i18n::gettext(app.locale, "Stop editing (Esc)"),
            Action::CancelEdit,
        ),
    };
    let content = Rect::from_x_y_ranges(
        rect.left() + side..=(cross.left() - gap).max(rect.left() + side),
        cross.y_range(),
    );
    let label = match (&who, top) {
        (Some((who, _)), _) => crate::i18n::gettext(app.locale, "Replying to {name}: {message}")
            .replace("{name}", who)
            .replace("{message}", &summary),
        (None, TopLine::Edit { .. }) => {
            crate::i18n::gettext(app.locale, "Editing message: {message}")
                .replace("{message}", &summary)
        }
        (None, _) => summary.clone(),
    };
    let response = ui.interact(
        content,
        id.with("jump"),
        if jump.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            if jump.is_some() {
                egui::WidgetType::Button
            } else {
                egui::WidgetType::Label
            },
            ui.is_enabled(),
            &label,
        )
    });
    composer_tooltip(ui, &response, &label, palette.secondary);
    if let Some(id) = jump {
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            let target = crate::reply_graph::Key {
                chat: chat.id.clone(),
                id: id.clone(),
            };
            // Inside an open thread that shows it, the thread scrolls.
            if !super::reply_threads::jump_within_thread(ui.ctx(), &target) {
                app.actions.push(Action::ScrollTo(id));
            }
        }
    }
    if ui.is_rect_visible(rect) {
        let lead = Rect::from_min_size(
            pos2(content.left(), middle - REPLY_ICON / 2.0),
            Vec2::splat(REPLY_ICON),
        );
        theme::paint_icon(ui, icon, lead, REPLY_ICON, palette.secondary);
        let mut x = lead.right() + gap;
        if let Some((who, ink)) = &who {
            let name = widgets::line(
                ui,
                who,
                theme::semibold(REPLY_TEXT),
                *ink,
                (content.right() - x).max(0.0),
                1,
            );
            name.paint(ui, pos2(x, middle - name.size().y / 2.0), *ink);
            x += name.size().x + gap;
        }
        let text = widgets::line(
            ui,
            &summary,
            theme::regular(REPLY_TEXT),
            palette.secondary,
            (content.right() - x).max(0.0),
            1,
        );
        if x < content.right() {
            text.paint(ui, pos2(x, middle - text.size().y / 2.0), palette.secondary);
        }
        ui.painter().hline(
            rect.left() + side..=rect.right() - side,
            rect.bottom(),
            composer_pill(&palette).stroke,
        );
    }
    let cancel = ui.put(cross, |ui: &mut egui::Ui| {
        theme::icon_button_named(
            ui,
            Icon::X,
            REPLY_ICON,
            palette.secondary,
            palette.text,
            &cancel_tip,
        )
    });
    composer_tooltip(ui, &cancel, &cancel_tip, palette.secondary);
    // The edit's cross keeps the strip's place in the composer's tab order.
    let cancel = if matches!(top, TopLine::Edit { .. }) {
        cancel.tab_stop(Stop::Composer)
    } else {
        cancel
    };
    if cancel.clicked() {
        app.actions.push(cancel_action);
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, rect));
}

/// Where the emoji or @mention suggestion list was drawn, for layout tests.
pub(crate) fn suggestion_list_id() -> egui::Id {
    egui::Id::new("suggestion-list")
}

/// The message in `chat` the open composer is replying to, shown in the
/// composer's reply line; none while a message is edited, which hides it.
fn replying_in<'a>(app: &'a App, chat: &str) -> Option<&'a str> {
    app.reply_to
        .as_ref()
        .filter(|_| app.editing.is_none() && app.open_chat.as_deref() == Some(chat))
        .filter(|target| target.chat.as_deref().is_none_or(|from| from == chat))
        .map(|target| target.id.as_str())
}

/// Where the reply line was drawn in the composer, for layout tests.
pub(crate) fn reply_strip_id() -> egui::Id {
    egui::Id::new("reply-strip")
}

/// App data needed while drawing a checked-out conversation.
struct View<'a> {
    scheduled: Option<&'a [crate::scheduler::ScheduledMessage]>,
    pending_media: Option<&'a HashMap<String, crate::pending_media::Record>>,
    /// Bubble owning link context menus, including album/carousel children.
    link_menu_owner: Option<egui::Id>,
    preview_worker: Option<&'a crate::preview_worker::Worker>,
    local_previews: bool,
    auto_previews: bool,
    clean_links: bool,
    sender_hue: Option<f32>,
    hide_grouped_status: bool,
    show_timestamp: bool,
    /// Current planned content width from the shared run pre-pass.
    neighbour_width: Option<f32>,
    /// The older bubble of its run, which this row lies over.
    covered: Option<Rect>,
    footer_right: Option<f32>,
    palette: Palette,
    /// The conversation's painted background colour. An attached reaction
    /// chip rings itself with it, so the ring cuts the chip's silhouette out
    /// of the bubble where they overlap (sketch R3).
    chat_background: Color32,
    /// The conversation's palette, which `palette` replaces inside a bubble
    /// with the bubble's contrast palette. What a bubble draws out on the
    /// wallpaper, such as its hover reply line, takes its colours from here.
    chat_palette: Palette,
    locale: crate::i18n::Locale,
    chat: &'a Chat,
    me: Option<&'a str>,
    auto_download: bool,
    connected: bool,
    account_receipts_off: bool,
    poll_voting: &'a HashSet<(ChatId, String)>,
    interactive_pending: &'a HashSet<(ChatId, String)>,
    /// Whether this chat is selecting whole messages.
    selecting: bool,
    anchor: Option<&'a str>,
    /// Demo/test: keep this message's context menu open.
    open_menu: Option<&'a str>,
    /// Ids of the starred messages of this chat, for the mark in the footer.
    starred: Option<&'a HashSet<String>>,
    /// Ids of this chat's locally saved messages, for the menu and the mark
    /// in the footer.
    saved: Option<&'a HashSet<String>>,
    hidden: Option<&'a HashSet<String>>,
    /// Ids of this chat's pinned messages, for the menu and the bubble mark.
    pins: Option<&'a HashSet<String>>,
    /// The message the composer is editing: its bubble keeps an accent
    /// outline, so what is being edited is unambiguous.
    editing: Option<&'a str>,
    /// The message the composer is replying to: its bubble wears the
    /// keyboard-focus outline while focus stays in the composer.
    replying: Option<&'a str>,
    /// Local-only composer Markdown. Never written into stored messages.
    edit_preview: Option<&'a str>,
    /// Active pins of this chat, for the notices in the transcript.
    pin_notices: &'a [crate::archive::Pinned],
    reaction: Option<&'a str>,
    /// The reaction picker was opened from the message's context menu.
    reaction_menu: bool,
    reaction_emoji: &'a [(String, u32)],
    pinned_reactions: &'a [String],
    keyboard_navigation: &'a std::cell::Cell<bool>,
    /// Local voice-note transcription status, when the service is set,
    /// and the account those statuses are keyed by.
    transcriber: Option<&'a crate::transcribe_worker::Worker>,
    transcription_account: &'a str,
    /// Resolves a name with the message's stored name as fallback.
    names_or: &'a dyn Fn(&str, Option<&str>) -> String,
    /// Resolves mention names without replacing our name with "You".
    mention_names: &'a dyn Fn(&str) -> String,
    avatars: &'a HashMap<String, Option<PathBuf>>,
    contacts: &'a HashMap<String, crate::model::Contact>,
    now: i64,
    /// Animate media only while this window is active.
    animate: bool,
    /// The motion photo of this chat whose clip plays.
    motion_playing: Option<&'a str>,
    player: &'a crate::audio::Player,
    /// The speed this chat's voice messages play at.
    voice_speed: f32,
    video: &'a crate::video::Player,
    copy_rows: Option<&'a std::sync::Mutex<Vec<crate::transcript::Row>>>,
}

/// Protocol album parent carried by pictures and ordinary videos.
fn album_id(message: &Message) -> Option<&str> {
    match &message.content {
        Content::Image { media, .. }
        | Content::Video {
            media, note: false, ..
        } => media.album.as_deref(),
        _ => None,
    }
}

/// Separate image messages within five seconds of their predecessor share the
/// existing grid. Real protocol albums never absorb this timestamp fallback.
const IMAGE_GALLERY_GAP_SECONDS: i64 = 5;

fn gallery_neighbors(previous: &Message, message: &Message) -> bool {
    if previous.chat != message.chat
        || previous.from_me != message.from_me
        || previous.sender != message.sender
        || crate::util::day_key(previous.timestamp) != crate::util::day_key(message.timestamp)
    {
        return false;
    }
    match (album_id(previous), album_id(message)) {
        (Some(left), Some(right)) => left == right,
        (None, None) => {
            let plain_image = |row: &Message| {
                matches!(row.content, Content::Image { .. })
                    && !matches!(
                        row.status,
                        Delivery::Pending | Delivery::Failed | Delivery::Unknown
                    )
                    && !row.forwarded
                    && !row.edited
            };
            plain_image(previous)
                && plain_image(message)
                && (0..=IMAGE_GALLERY_GAP_SECONDS)
                    .contains(&message.timestamp.saturating_sub(previous.timestamp))
        }
        _ => false,
    }
}

/// Whether this member shares the preceding row. Selection and local hiding
/// still bypass gallery rows at the rendering call site.
fn album_continues(messages: &[Message], index: usize) -> bool {
    index
        .checked_sub(1)
        .and_then(|before| messages.get(before).zip(messages.get(index)))
        .is_some_and(|(previous, message)| gallery_neighbors(previous, message))
}

/// The index of the first message of each row the message list draws: the
/// list's items, which its cursor steps through. Every message has its own
/// row, except an album's items outside a selection, which share their
/// first item's.
pub fn row_starts(messages: &[Message], selecting: bool) -> Vec<usize> {
    (0..messages.len())
        .filter(|&index| selecting || !album_continues(messages, index))
        .collect()
}

/// Which of `starts`' rows draws the message at `index`.
pub fn row_of(starts: &[usize], index: usize) -> usize {
    match starts.binary_search(&index) {
        Ok(row) => row,
        Err(row) => row.saturating_sub(1),
    }
}

/// The consecutive messages belonging to the album beginning at `start`.
/// A single marked item is rendered normally because there is nothing to group.
fn album_run(messages: &[Message], start: usize) -> Option<&[Message]> {
    messages.get(start)?;
    let mut end = start + 1;
    while end < messages.len() && gallery_neighbors(&messages[end - 1], &messages[end]) {
        end += 1;
    }
    (end > start + 1).then_some(&messages[start..end])
}

/// Explicit breathing room around calendar-day boundaries.
pub(crate) const DAY_SPACE_ABOVE: f32 = 12.0;
pub(crate) const DAY_SPACE_BELOW: f32 = 14.0;

/// Estimate rows until measured near the viewport, including day-separator gaps.
fn estimated_height(message: &Message, width: f32, new_day: bool, notices: usize) -> f32 {
    // Bubbles take at most 72% of the transcript, and 560 points.
    let bubble = ((width * 0.72).min(560.0) - 20.0).max(40.0);
    let text_rows = |text: &str| {
        let per_row = bubble / 7.5;
        (text.chars().count() as f32 / per_row).ceil().max(1.0)
    };
    let caption_rows = |caption: &Option<String>| {
        caption
            .as_deref()
            .map_or(0.0, |caption| text_rows(caption) * 19.0)
    };
    let body = match &message.content {
        Content::Text { text, preview } => {
            text_rows(text) * 19.0 + if preview.is_some() { 60.0 } else { 0.0 }
        }
        Content::Interactive { text, .. } => text_rows(text) * 19.0 + 60.0,
        Content::Image { caption, .. } | Content::Video { caption, .. } => {
            200.0 + caption_rows(caption)
        }
        Content::Document { caption, .. } => 70.0 + caption_rows(caption),
        Content::Sticker { .. } => 140.0,
        Content::Audio { .. } => 60.0,
        _ => 40.0,
    };
    // Bubble padding, the sender line, and the row spacing, plus the date
    // chip above the first message of a day, and any pin notice this row
    // carries.
    40.0 + body
        + if new_day {
            24.0 + DAY_SPACE_ABOVE + DAY_SPACE_BELOW
        } else {
            0.0
        }
        + notices as f32 * PIN_NOTICE_HEIGHT
}

/// The pins the transcript places, oldest first. `chat_pins` hands them over
/// newest first, and a notice belongs above the first message that came after
/// its pin, so the list goes back into time order before it is placed.
fn pin_notices_in_time_order(rows: &[crate::archive::Pinned]) -> Vec<crate::archive::Pinned> {
    let mut sorted = rows.to_vec();
    sorted.sort_by_key(|row| row.pinned_at);
    sorted
}

/// How many notices, from the front of the list, belong above a message that
/// arrived at `timestamp`.
fn notices_above(notices: &[crate::archive::Pinned], timestamp: i64) -> usize {
    notices
        .iter()
        .take_while(|notice| notice.pinned_at <= timestamp)
        .count()
}

/// The notice a pin leaves in the transcript, where the pin happened, as the
/// phone shows it.
fn pin_notice(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    names: &dyn Fn(&str, Option<&str>) -> String,
    row: &crate::archive::Pinned,
) {
    let label = pin_notice_label(locale, row, names);
    ui.vertical_centered(|ui| {
        widgets::chip(ui, palette, &label);
    });
}

/// The words a pin notice shows: who pinned it, or a neutral line when the
/// archive does not say.
fn pin_notice_label(
    locale: crate::i18n::Locale,
    row: &crate::archive::Pinned,
    names: &dyn Fn(&str, Option<&str>) -> String,
) -> String {
    if row.pinner.by_me {
        return crate::i18n::gettext(locale, "You pinned a message").to_string();
    }
    if row.pinner.sender.is_empty() {
        return crate::i18n::gettext(locale, "A message was pinned").to_string();
    }
    crate::i18n::gettext(locale, "{} pinned a message")
        .replace("{}", &names(&row.pinner.sender, None))
}

/// The pins the line under the header shows: one that has run out its seven
/// days leaves, whether or not a refresh has reached this window yet.
fn live_pins(rows: &[crate::archive::Pinned], now: i64) -> Vec<crate::archive::Pinned> {
    rows.iter()
        .filter(|row| row.expires_at > now)
        .cloned()
        .collect()
}

/// What one pin notice takes in the transcript: the chip and its spacing.
const PIN_NOTICE_HEIGHT: f32 = 32.0;

/// Incoming messages carry their sender's picture and name in groups only,
/// as on WhatsApp.
fn shows_sender_pictures(chat: &Chat) -> bool {
    chat.is_group()
}

/// How long the sticky date stays after the transcript stops moving.
const STICKY_DATE_HOLD: f64 = 1.0;
/// How long the sticky date takes to fade out.
const STICKY_DATE_FADE: f32 = 0.25;

/// Keeps the first visible message's date at the top of the transcript once
/// its day separator has scrolled away, while the reader scrolls: it fades
/// out a moment after the transcript stops moving, as on the phone.
/// Following new messages at the bottom does not count as scrolling.
fn sticky_date<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    chat: &Chat,
    output: &egui::scroll_area::ScrollAreaOutput<R>,
    visible_day: Option<(i64, f32)>,
) {
    let id = egui::Id::new(("visible-message-date", &chat.id));
    let ctx = ui.ctx().clone();
    let now = ui.input(|input| input.time);
    let offset = output.state.offset.y;
    let viewport = output.inner_rect;
    let at_bottom = offset + viewport.height() >= output.content_size.y - 24.0;
    let (last_offset, was_at_bottom, mut moved_at) = ctx
        .data(|data| data.get_temp::<(f32, bool, f64)>(id))
        .unwrap_or((offset, at_bottom, f64::NEG_INFINITY));
    if (offset - last_offset).abs() > 0.5 && !(at_bottom && was_at_bottom) {
        moved_at = now;
    }
    ctx.data_mut(|data| data.insert_temp(id, (offset, at_bottom, moved_at)));
    let since = now - moved_at;
    let scrolling = since < STICKY_DATE_HOLD;
    if scrolling {
        // One wake-up for the moment the fade begins; the fade itself
        // repaints through `animate_bool` and stops once it is done.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(STICKY_DATE_HOLD - since));
    }
    // It appears at once when scrolling starts and fades only on the way out.
    let fade = if scrolling { 0.0 } else { STICKY_DATE_FADE };
    let opacity = ctx.animate_bool_with_time(id, scrolling, fade);
    let Some((timestamp, separator_top)) = visible_day else {
        return;
    };
    if opacity <= 0.0 || separator_top >= viewport.top() {
        return;
    }
    // Paint after the scroll contents, inside their clip, without changing
    // their height or taking clicks away from the messages underneath.
    let mut overlay = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(viewport.shrink2(vec2(0.0, 8.0)))
            .layout(Layout::top_down(Align::Center)),
    );
    overlay.set_clip_rect(viewport);
    overlay.multiply_opacity(opacity);
    widgets::chip(
        &mut overlay,
        palette,
        &crate::util::day_label(locale, timestamp),
    );
}

/// The conversation's messages. `under` is how much of the list's top lies
/// beneath the header, which a vibrant window lays over it.
fn messages(app: &mut App, ui: &mut egui::Ui, chat: &Chat, under: f32) {
    super::reply_threads::begin(app, ui, std::slice::from_ref(&chat.id));
    let modal = super::reply_threads::modal(app, ui);
    if !modal && super::reply_threads::ordinary(app, ui, chat) {
        return;
    }
    let palette = app.conversation_palette();
    // Taken up front: `names_or` below borrows the rest of `app` for the
    // whole function, so a pending scroll must come out before that. While a
    // thread modal is open the pending page scroll stays for it to take.
    let pending_scroll = if modal { None } else { app.scroll_page.take() };
    // A scroll gesture that began over the messages stays with them when
    // the pointer drifts off (#274), taken here for the same reason. The
    // thread modal scrolls its own view instead.
    let carried = if modal {
        0.0
    } else {
        app.scroll_route.take(crate::app::ScrollPane::Messages)
    };
    // An explicit jump (Ctrl+End, or the return-to-bottom button) must reach
    // the bottom even while a message bubble retains keyboard focus.
    let scroll_forced = std::mem::take(&mut app.scroll_to_bottom_forced);
    // The message list's one-shot requests, taken for the same reason.
    let list_id = messages_list_id(&chat.id);
    // Whether focus last moved by keyboard. The list's focus takeover, its
    // reveal and its hold on the pin below all wait for it, so the pointer
    // sees the chat exactly as before the list existed.
    let keyboard = ui.ctx().data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    // A chat that cannot send (a channel, a locked chat, a group we left)
    // draws no message field, so `composer` above left its focus request
    // pending. After keyboard navigation the list, all there is to read,
    // takes that focus instead, in this pass, which draws it: a reader
    // switching chats from the list would otherwise land on nothing. Opened
    // with the pointer, focus stays where it was, so the page keys still
    // scroll the view.
    // Never under a dialog, whose own controls hold focus.
    let composer_fallback = app.focus_composer
        && keyboard
        && !chat.can_send()
        && app.selection.is_none()
        && app.image_preview.is_none()
        && app.dialog.is_none();
    // Declined with the pointer, the request is dropped, not left pending:
    // the field it names does not exist here, and a later Tab would
    // otherwise take it up and scroll the view to the current message.
    if composer_fallback || (!chat.can_send() && !keyboard) {
        app.focus_composer = false;
    }
    // A pass that draws the list hidden (the first after a chat opens is)
    // gives no widget focus: the request waits for the pass that shows it.
    // The open thread modal owns keyboard focus; the dimmed list neither
    // takes nor keeps it.
    if modal {
        ui.memory_mut(|memory| memory.surrender_focus(list_id));
    }
    let focus_list = if modal {
        false
    } else if ui.is_visible() {
        let deferred = app
            .list_focus_deferred
            .take()
            .is_some_and(|deferred| deferred == chat.id);
        std::mem::take(&mut app.focus_messages) || composer_fallback || deferred
    } else {
        if composer_fallback {
            app.list_focus_deferred = Some(chat.id.clone());
        }
        false
    };
    let mut reveal = std::mem::take(&mut app.reveal_cursor);
    // Check out the conversation while drawing rows and collecting actions.
    let mut conversation = app.conversations.remove(&chat.id).unwrap_or_default();
    let hover_hold = hover_grid_open(ui.ctx());
    let mut appended_messages = Vec::new();
    let message_order: HashMap<String, usize> = if hover_hold {
        conversation
            .messages
            .iter()
            .enumerate()
            .map(|(index, message)| (message.id.clone(), index))
            .collect()
    } else {
        HashMap::new()
    };
    if hover_hold {
        conversation.messages.retain(|message| {
            if hover_keeps_message(ui.ctx(), &chat.id, &message.id) {
                true
            } else {
                appended_messages.push(message.clone());
                false
            }
        });
    }
    let hover_new_messages = !appended_messages.is_empty();
    // The list's items are its rows: an album is one.
    let streak_hues = chat
        .is_group()
        .then(|| sender_streak_hues(&conversation.messages));
    let has_hidden = app.has_hidden_messages(&chat.id);
    let starts = row_starts(
        &conversation.messages,
        app.individual_message_rows(&chat.id),
    );
    let total = starts.len();
    // The current message: the one the cursor names, or the newest when it
    // names none, or a message that is gone. An album's item stands for its
    // row, which its first item draws.
    let cursor = app
        .message_cursor
        .get(&chat.id)
        .and_then(|id| {
            conversation
                .messages
                .iter()
                .position(|message| &message.id == id)
        })
        .map(|index| starts[row_of(&starts, index)])
        .or(starts.last().copied());
    let cursor_id = cursor.map(|index| conversation.messages[index].id.clone());
    let typing = app.typing_in(&chat.id);
    let mut avatars = HashMap::new();
    if shows_sender_pictures(chat) {
        let mut senders: HashSet<String> = conversation
            .messages
            .iter()
            .filter(|message| !message.from_me)
            .map(|message| message.sender.clone())
            .collect();
        // A typing participant may not have a visible message.
        senders.extend(typing.iter().map(|(id, _)| id.clone()));
        for sender in senders {
            let picture = app.avatar(&sender);
            avatars.insert(sender, picture);
        }
    }
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let keyboard_navigation = std::cell::Cell::new(false);
    // The list's name says whose messages it holds. Built only while a screen
    // reader is attached, like the rows' labels, once the list's node exists.
    let list_label =
        || crate::a11y::messages_list_label(app.locale, &app.chat_title(chat), chat.is_group());
    // The saved bookmarks of this chat, for the menu and the footer mark.
    let saved_ids: HashSet<String> =
        crate::saved::ids_in(&app.settings.beeper.saved, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let hidden_ids: HashSet<String> =
        crate::hidden_messages::ids_in(&app.settings.beeper.hidden_messages, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let view = View {
        scheduled: app.scheduled_messages.as_deref(),
        pending_media: Some(&app.pending_media),
        link_menu_owner: None,
        sender_hue: None,
        hide_grouped_status: false,
        show_timestamp: true,
        footer_right: None,
        neighbour_width: None,
        covered: None,
        editing: app.editing.as_deref(),
        replying: replying_in(app, &chat.id),
        edit_preview: app.editing.as_ref().map(|_| app.composer.as_str()),
        palette,
        chat_background: app.conversation_wallpaper().color,
        chat_palette: palette,
        locale: app.locale,
        chat,
        me: app.me.as_deref(),
        preview_worker: app.link_previews.as_ref(),
        local_previews: !app.window_hidden,
        auto_previews: app.settings.auto_link_previews && app.window_focused,
        clean_links: app.settings.remove_link_tracking,
        transcriber: app.transcript_reader(),
        transcription_account: &app.account().id.0,
        auto_download: app.account().settings.auto_download,
        connected: app.link.is_connected(),
        account_receipts_off: app.account_receipts_off,
        poll_voting: &app.poll_voting,
        interactive_pending: &app.interactive_sending,
        selecting: app
            .selection
            .as_ref()
            .is_some_and(|(selected_chat, _)| *selected_chat == chat.id),
        anchor: if hover_hold || conversation.loading_older || conversation.fetching_phone {
            None
        } else {
            app.scroll_anchor.as_deref()
        },
        open_menu: app.open_message_menu.as_deref(),
        starred: app.stars.get(&chat.id),
        saved: Some(&saved_ids),
        hidden: Some(&hidden_ids),
        pins: app.pins.get(&chat.id),
        pin_notices: app
            .chat_pins
            .get(&chat.id)
            .map_or(&[][..], |rows| rows.as_slice()),
        reaction: app
            .reaction_target
            .as_ref()
            .filter(|_| claims_reaction(app.reaction_from_thread, false))
            .filter(|(id, _)| id == &chat.id)
            .map(|(_, message)| message.as_str()),
        // Only the pass that opened the picker keeps its menu open beside
        // it; the other view renders the same bubble without claiming it.
        reaction_menu: app.reaction_beside_menu && claims_reaction(app.reaction_from_thread, false),
        reaction_emoji: &app.settings.reaction_emoji,
        pinned_reactions: &app.settings.pinned_reactions,
        keyboard_navigation: &keyboard_navigation,
        names_or: &names_or,
        mention_names: &mention_names,
        avatars: &avatars,
        contacts: &app.contacts,
        now: crate::util::now(),
        animate: app.window_focused,
        motion_playing: app
            .motion_playing
            .as_ref()
            .filter(|(playing, _)| *playing == chat.id)
            .map(|(_, message)| message.as_str()),
        player: &app.player,
        voice_speed: app.voice_speed_in(Some(&chat.id)),
        video: &app.video,
        // Whole-message exports are already formatted. Do not let the
        // text-selection annotator reinterpret them as drawn body text.
        copy_rows: (!app.selection.as_ref().is_some_and(|(id, _)| *id == chat.id))
            .then_some(app.copy_rows.as_ref()),
    };
    let mut actions = Vec::new();
    let mut anchored = false;
    // The first unread message is the count-th incoming one from the end.
    let divider = app
        .unread_divider
        .as_ref()
        .filter(|divider| divider.chat == chat.id)
        .and_then(|divider| {
            conversation
                .messages
                .iter()
                .rev()
                .filter(|message| !message.from_me)
                .nth(divider.count.saturating_sub(1) as usize)
                .map(|message| (message.id.clone(), divider.count, divider.placed))
        });
    let mut divider_placed = false;
    let selection: Option<Vec<String>> = app
        .selection
        .as_ref()
        .filter(|(selected_chat, _)| *selected_chat == chat.id)
        .map(|(_, ids)| ids.clone());
    // A sweep over messages (#246) follows the pointer while the button is
    // held, whichever row took the press, and ends on release.
    let sweep = app
        .sweep
        .as_ref()
        .filter(|sweep| sweep.chat == chat.id)
        .map(|sweep| (sweep.anchor.clone(), sweep.to.clone()));
    if app.sweep.is_some() && (sweep.is_none() || !ui.input(|input| input.pointer.primary_down())) {
        actions.push(Action::EndSweep);
    }
    // A sweep has already selected its endpoint. Its release must not also
    // toggle that same row back off when egui reports a click after relayout.
    let finishing_sweep = sweep.is_some() && !ui.input(|input| input.pointer.primary_down());
    let sweep = sweep.filter(|_| ui.input(|input| input.pointer.primary_down()));
    let sweep_pointer = ui.input(|input| input.pointer.latest_pos());
    // The row under the pointer: the last laid-out row whose top it is
    // below, or the first one when it is above them all.
    let mut swept_to: Option<&str> = None;
    let mut first_row: Option<&str> = None;
    let scroll_to_bottom =
        !hover_hold && app.scroll_to_bottom && divider.as_ref().is_none_or(|(.., placed)| *placed);
    // The message a quote or search result jumped to flashes once in view.
    let jump = app
        .jump_highlight
        .clone()
        .filter(|jump| jump.chat == chat.id);
    let jump_since = std::cell::Cell::new(jump.as_ref().and_then(|jump| jump.since));
    let time = ui.input(|input| input.time);
    // Do not animate programmatic scrolling. Pending animations can delay a
    // later request to reach the end. Keyboard page, Home, and End scrolls
    // ease by applying small instant steps each frame instead (`KeyScroll`).
    let mut edge_scrolled_up = false;
    // Rows far from the viewport are skipped rather than laid out, keeping the
    // height they last took (or an estimate), so a long history costs the rows
    // near the screen instead of every loaded one. A jump to a message, the
    // unread divider's first placement, and active selection gestures lay out
    // every row. A stationary selection keeps its endpoint rows registered:
    // egui drops a selection whose ends it does not see. Nearby rows are measured
    // again each frame, so a width change or an image that loads corrects
    // them before they come into view.
    let layout_width = ui.available_width();
    let selecting = ui
        .ctx()
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .is_some_and(|plugin| plugin.lock().has_selection());
    // Endpoint widgets must stay registered, but unrelated off-screen bodies
    // need no markup, galleys, links or copy metadata on a stationary selection.
    let endpoint_owners = ui
        .ctx()
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .and_then(|plugin| plugin.lock().selection_widget_ids(ui.ctx().viewport_id()))
        .and_then(|ids| {
            ui.ctx().data(|data| {
                Some([
                    data.get_temp::<egui::Id>(ids[0].with("selection-row-owner"))?,
                    data.get_temp::<egui::Id>(ids[1].with("selection-row-owner"))?,
                ])
            })
        });
    // Dragging and keyboard extension may move an endpoint into an omitted
    // row. Copy requires every selected label for egui's transcript assembly.
    let selection_needs_all = selecting
        && (endpoint_owners.is_none()
            || ui.input(|input| {
                input.pointer.primary_down()
                    || input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Copy | egui::Event::Cut | egui::Event::Key { .. }
                        )
                    })
            }));
    let lay_out_all = view.anchor.is_some()
        || divider.as_ref().is_some_and(|(.., placed)| !placed)
        || selection_needs_all;
    let pass = ui.ctx().cumulative_pass_nr();
    let redo = ui.ctx().current_pass_index() > 0;
    let mut rows = std::mem::take(&mut conversation.rows);
    // Forget rows that left the conversation, such as deleted messages.
    if rows.len() > conversation.messages.len() * 2 + 64 {
        let ids: HashSet<&str> = conversation
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        rows.retain(|id, _| ids.contains(id.as_str()));
    }
    // How far rows entirely above the viewport grew this frame. The offset
    // follows, so what the reader looks at stays put while rows scrolled past
    // are measured for the first time.
    let mut grew_above = 0.0;
    // The offset the message list is about to load, the distance a Home
    // scroll still has to cover: the same id the `ScrollArea` below loads.
    // `.id_salt()` hashes its salt into an `IdSalt` before combining it with
    // the `Ui`'s id, so the salt must go through the same `IdSalt::new` here
    // to land on the same id.
    let scroll_id = ui.make_persistent_id(egui::IdSalt::new(("messages", &chat.id)));
    let scroll_state = egui::scroll_area::State::load(ui.ctx(), scroll_id);
    // The list has not been shown before: it starts at the top.
    let first_show = scroll_state.is_none();
    let offset = scroll_state.map_or(0.0, |state| state.offset.y);
    // A keyboard scroll under way stops for a jump to a message, for the
    // reaction bar, which holds the view still, and for a wheel or trackpad
    // turn over the message list, before it takes another step.
    let mut key_scroll = conversation.key_scroll.take();
    let list = ui.available_rect_before_wrap();
    // The list itself: one Tab stop over the whole message view, created
    // before the rows so their nodes can hang from its node. It senses no
    // pointer input. Asked for by a shortcut, it takes focus here, while it
    // is drawn, so focus never names a node missing from this frame's tree.
    if focus_list {
        ui.memory_mut(|memory| memory.request_focus(list_id));
    }
    let list_response =
        super::list_nav::container(ui, list_id, list, list_label, total).tab_stop(Stop::Messages);
    let list_focused = list_response.has_focus();
    // Both below only after keyboard navigation, as for a focused bubble.
    // Arriving in the list shows where its current message is.
    if list_response.gained_focus() && keyboard {
        reveal = true;
    }
    // A reader moving through the list keeps the view where they are: an
    // automatic pin to the newest message must not pull it away.
    if list_focused && keyboard {
        keyboard_navigation.set(true);
    }
    // Except on the newest message the keys took the view to the true
    // bottom (`App::cursor_followed`), or in a list with no cursor of its
    // own, which stands on the newest: there the pin holds as it does after
    // the return-to-bottom button, so new messages are followed.
    let hold_bottom = list_focused
        && keyboard
        && app.message_cursor.get(&chat.id).is_none_or(|id| {
            app.cursor_followed
                .as_ref()
                .is_some_and(|(followed_chat, followed)| {
                    *followed_chat == chat.id && followed == id
                })
        });
    let mut active_row = None;
    let mut cursor_drawn = false;
    let wheel_over_list = ui.input(|input| {
        (input.smooth_scroll_delta.y != 0.0
            || input
                .raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. })))
            && input
                .pointer
                .hover_pos()
                .is_some_and(|pos| list.contains(pos))
    });
    // The reaction bar holds the view still.
    let carried = if view.reaction.is_some() {
        0.0
    } else {
        carried
    };
    if view.anchor.is_some()
        || view.reaction.is_some()
        || hover_hold
        || wheel_over_list
        || carried != 0.0
    {
        key_scroll = None;
    }
    let key_duration = ui.style().scroll_animation.duration.max;
    // A key scroll starts one frame back, so it moves on its first frame and
    // a held key's repeats, which restart it, never stall it.
    let key_start = time - f64::from(ui.input(|input| input.stable_dt.min(0.1)));
    let mut pinned = false;
    let mut visible_day = None;
    crate::theme::shot_bars(ui);
    let output = egui::ScrollArea::vertical()
        .id_salt(("messages", &chat.id))
        .auto_shrink([false, false])
        .stick_to_bottom(view.reaction.is_none() && !hover_hold)
        .scroll_source(if view.reaction.is_some() {
            egui::scroll_area::ScrollSource::NONE
        } else {
            Default::default()
        })
        .animated(false)
        .show(ui, |ui| {
            // Scroll while selecting near an edge. `scroll_with_delta` also
            // releases stick-to-bottom; setting the offset directly does not.
            let viewport = ui.clip_rect();
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("message-actions-viewport"), viewport));
            *app.selection_view.lock().unwrap_or_else(|p| p.into_inner()) = Some(viewport);
            if carried != 0.0 {
                ui.scroll_with_delta_animation(
                    vec2(0.0, carried),
                    egui::style::ScrollAnimation::none(),
                );
            }
            // Keep ordinary conversation-space clicks useful: after reading,
            // the next keystroke should go straight to the composer. Register
            // this before the message controls so text, links, media, and
            // selection interactions remain in front of the background.
            let background = ui.interact(
                viewport,
                ui.id().with(("message-background", &chat.id)),
                Sense::click(),
            );
            // Only a drag that has moved past a click, such as selecting
            // text, scrolls; a click near an edge does not.
            let held_inside = ui.input(|input| {
                input.pointer.primary_down()
                    && input.pointer.is_decidedly_dragging()
                    && input.pointer.press_origin().is_some_and(|origin| {
                        viewport.contains(origin) && origin.x < viewport.right() - 16.0
                    })
            });
            if view.reaction.is_none()
                && held_inside
                && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
            {
                let delta = edge_scroll(pointer.y, viewport.top(), viewport.bottom());
                if delta != 0.0 {
                    if delta < 0.0 {
                        edge_scrolled_up = true;
                    }
                    key_scroll = None;
                    ui.scroll_with_delta_animation(
                        vec2(0.0, -delta),
                        egui::style::ScrollAnimation::none(),
                    );
                    ui.ctx().request_repaint();
                }
            }
            // A chat shorter than the view sits at its bottom, next to the
            // composer, as on WhatsApp: the space above it is what the
            // messages left free last frame.
            let natural_id = scroll_id.with("natural-height");
            let natural = ui.ctx().data(|data| data.get_temp::<f32>(natural_id));
            // The spacing after the filler is part of the space it takes.
            let filler = bottom_filler(viewport.height(), natural, ui.spacing().item_spacing.y);
            // While a button is held (a sweep, a text selection, a click),
            // the rows stay where the pointer found them: a sweep turns the
            // composer into the selection bar, and the view's new height
            // would otherwise move every row under the pointer.
            let filler_id = scroll_id.with("filler");
            let held = ui.input(|input| input.pointer.any_down());
            let filler = match ui.ctx().data(|data| data.get_temp::<f32>(filler_id)) {
                Some(kept) if held => kept,
                _ => filler,
            };
            ui.ctx()
                .data_mut(|data| data.insert_temp(filler_id, filler));
            if filler > 0.0 {
                ui.add_space(filler);
            }
            let side = transcript_side(&palette);
            let measured = Frame::new()
                .inner_margin(Margin::symmetric(side, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if under > 0.0 {
                        ui.add_space(under);
                    }
                    top_of_history(ui, &palette, &conversation, chat, &mut actions);
                    let text_cap = own_text_cap(ui, &palette, selection.is_some());
                    let inset = if palette.bubbles == theme::BubbleStyle::Messages {
                        MESSAGES_BUBBLE_MARGIN.sum().x
                    } else {
                        20.0
                    };
                    let neighbour_widths = planned_widths(
                        ui,
                        &conversation.messages.iter().collect::<Vec<_>>(),
                        &mut conversation.width_book,
                        (text_cap, inset),
                        !app.settings.reduce_motion && view.animate,
                        view.mention_names,
                        |message| {
                            settled_width(ui, &view, message, planning_cap(ui, message, text_cap))
                                .unwrap_or(text_cap)
                        },
                    );
                    let mut previous: Option<&Message> = None;
                    let mut day_separator_top = f32::NEG_INFINITY;
                    // The pin notices still to place, in time order. Each one
                    // sits above the first message that came after it, so the
                    // row it belongs to carries its height.
                    let notices = pin_notices_in_time_order(view.pin_notices);
                    let mut placed = 0;
                    // Rows within a few viewports of the screen are laid out
                    // and their height remembered, so scrolling finds them
                    // measured before they show.
                    let margin = (viewport.height() * 3.0).max(600.0);
                    for (message_index, message) in conversation.messages.iter().enumerate() {
                        let index = message_index;
                        // WhatsApp marks every item in a media album with the
                        // same parent id. Only its first item owns a row; the
                        // remaining consecutive items are painted in that row.
                        if selection.is_none()
                            && !has_hidden
                            && album_continues(&conversation.messages, message_index)
                        {
                            rows.insert(
                                message.id.clone(),
                                RowHeight {
                                    height: 0.0,
                                    pass: Some(pass),
                                },
                            );
                            previous = Some(message);
                            continue;
                        }
                        let album = (selection.is_none() && !has_hidden)
                            .then(|| album_run(&conversation.messages, message_index))
                            .flatten();
                        let row_contains = |id: &str| {
                            message.id == id
                                || album.is_some_and(|items| items.iter().any(|item| item.id == id))
                        };
                        let row_is_anchor = view.anchor.is_some_and(row_contains);
                        let before = ui.cursor().top();
                        let new_day = previous.is_none_or(|previous| {
                            crate::util::day_key(previous.timestamp)
                                != crate::util::day_key(message.timestamp)
                        });
                        if new_day {
                            day_separator_top = before + DAY_SPACE_ABOVE;
                        }
                        let here = notices_above(&notices[placed..], message.timestamp);
                        let known = rows.get(&message.id).copied();
                        let height = known.map_or_else(
                            || estimated_height(message, layout_width, new_day, here),
                            |row| row.height,
                        );
                        // A pass redone after the offset followed rows that
                        // grew keeps to the rows it laid out before (and any
                        // now on screen): measuring rows the shift brought
                        // into range would move the view once more.
                        let reach = if redo
                            && known
                                .and_then(|row| row.pass)
                                .is_none_or(|last| last + 1 != pass)
                        {
                            0.0
                        } else {
                            margin
                        };
                        let near = before + height >= viewport.top() - reach
                            && before <= viewport.bottom() + reach;
                        let selection_endpoint = endpoint_owners.is_some_and(|owners| {
                            let owns = |message: &Message| {
                                owners.contains(&bubble_id(&chat.id, &message.id))
                            };
                            owns(message) || album.is_some_and(|items| items.iter().any(owns))
                        });
                        if !lay_out_all && !near && !selection_endpoint {
                            // The body rect of a row that just left the
                            // layout marks where it last was, not where it is.
                            if known
                                .is_some_and(|row| row.pass.is_some_and(|last| last + 1 == pass))
                            {
                                let id = bubble_id(&chat.id, &message.id).with("body");
                                ui.ctx().data_mut(|data| data.remove::<Rect>(id));
                            }
                            ui.add_space(height);
                            if known.is_none() {
                                rows.insert(message.id.clone(), RowHeight { height, pass: None });
                            }
                            previous = Some(message);
                            continue;
                        }
                        // A row laid out again after a skip still has the
                        // rect it last had on screen, where other rows are
                        // now. The bubble registers its click targets from
                        // it, so drop it rather than let it take their clicks.
                        if known.is_none_or(|row| row.pass.is_none_or(|last| last + 1 < pass)) {
                            let id = bubble_id(&chat.id, &message.id).with("rect");
                            ui.ctx().data_mut(|data| data.remove::<Rect>(id));
                        }
                        if sweep.is_some() {
                            first_row.get_or_insert(message.id.as_str());
                            if sweep_pointer.is_some_and(|pointer| pointer.y >= before) {
                                swept_to = Some(message.id.as_str());
                            }
                        }
                        // One scope per row so its Ui id can carry the row's
                        // accessible node. A scope adds no spacing of its own:
                        // the row's items keep the spacing they had in the
                        // parent, and the parent adds the usual gap after it.
                        let notices_before = placed;
                        // Its node is an item of the list's node, not of the
                        // scroll area's containers in between, and keeps its
                        // id while rows above it come and go from the layout.
                        let current = cursor == Some(index);
                        // A row laid out only because a jump or the divider
                        // lays out every row, far from the view, is laid out
                        // hidden: it is off screen whatever this frame
                        // scrolls to, and its widgets' accessible nodes,
                        // thousands in a long chat, would only slow this
                        // frame and the screen reader taking it in. The row
                        // jumped to, the divider's and the current one stay
                        // shown, so the list can name the current one. A text
                        // selection keeps every row: egui drops a selection
                        // whose ends it does not see.
                        let hidden = !near
                            && !selecting
                            && !current
                            && !row_is_anchor
                            && divider.as_ref().is_none_or(|(id, ..)| !row_contains(id));
                        let builder = super::list_nav::row_builder(
                            ui,
                            message_row_id(&chat.id, &message.id),
                            list_id,
                        );
                        let row = ui.scope_builder(
                            if hidden { builder.invisible() } else { builder },
                            |ui| {
                                if new_day {
                                    ui.add_space(DAY_SPACE_ABOVE);
                                    ui.vertical_centered(|ui| {
                                        widgets::chip(
                                            ui,
                                            &palette,
                                            &crate::util::day_label(app.locale, message.timestamp),
                                        );
                                    });
                                    ui.add_space(DAY_SPACE_BELOW);
                                }
                                for _ in 0..here {
                                    let Some(notice) = notices.get(placed) else {
                                        break;
                                    };
                                    pin_notice(ui, &palette, view.locale, view.names_or, notice);
                                    placed += 1;
                                }
                                if let Some((id, count, placed)) = &divider
                                    && row_contains(id)
                                {
                                    ui.add_space(6.0);
                                    let label = crate::i18n::ngettext(
                                        app.locale,
                                        "{} unread message",
                                        "{} unread messages",
                                        *count,
                                    )
                                    .replace("{}", &count.to_string());
                                    let response = ui
                                        .vertical_centered(|ui| widgets::chip(ui, &palette, &label))
                                        .inner;
                                    if !placed && view.anchor.is_none() {
                                        // Clear of the header that may lie over the top.
                                        ui.scroll_to_rect(
                                            response.rect.with_min_y(response.rect.top() - under),
                                            Some(Align::Min),
                                        );
                                        divider_placed = true;
                                    }
                                    ui.add_space(4.0);
                                }
                                // One tail belongs to the run, never each follower.
                                let first_in_run = starts_sender_run(message, previous);
                                let show_sender =
                                    shows_sender_pictures(chat) && !message.from_me && first_in_run;
                                let show_avatar = if palette.bubbles == theme::BubbleStyle::Messages
                                {
                                    shows_sender_pictures(chat)
                                        && !message.from_me
                                        && last_of_run(&conversation.messages, index)
                                } else {
                                    show_sender
                                };
                                // A reaction chip under the bubble before
                                // pushes this one down, so the two no longer
                                // meet: this one starts again with a tail.
                                // Messages' balloons keep their own tails.
                                let tailed = first_in_run
                                    || (palette.bubbles != theme::BubbleStyle::Messages
                                        && previous.is_some_and(|previous| {
                                            !previous.reactions.is_empty()
                                        }));
                                if first_in_run && !new_day && previous.is_some() {
                                    ui.add_space(RUN_GAP);
                                }
                                let flash = jump
                                    .as_ref()
                                    .filter(|jump| row_contains(&jump.message))
                                    .map(|_| {
                                        (ui.painter().add(egui::Shape::Noop), ui.cursor().top())
                                    });
                                // While selecting, every row gains a check box in a
                                // column on the left and a band behind it, as in
                                // WhatsApp Web, painted under the row once its height
                                // is known.
                                let band = selection.as_ref().map(|_| {
                                    (ui.painter().add(egui::Shape::Noop), ui.cursor().top())
                                });
                                let next = conversation
                                    .messages
                                    .get(message_index + album.map_or(1, |items| items.len()));
                                let separated_after = next.is_some_and(|next| {
                                    view.pin_notices.iter().any(|notice| {
                                        notice.pinned_at > message.timestamp
                                            && notice.pinned_at <= next.timestamp
                                    }) || divider.as_ref().is_some_and(|(id, _, _)| id == &next.id)
                                });
                                let view = View {
                                    neighbour_width: neighbour_widths
                                        .get(&width_key(message))
                                        .copied(),
                                    ..view
                                };
                                let response = if selection.is_some() {
                                    ui.horizontal_top(|ui| {
                                        ui.add_space(SELECT_GUTTER);
                                        ui.vertical(|ui| {
                                            bubble(
                                                ui,
                                                &view,
                                                message,
                                                album,
                                                RunPlace {
                                                    sender_hue: streak_hues
                                                        .as_ref()
                                                        .map(|hues| hues[message_index]),
                                                    show_timestamp: last_minute_in_run(
                                                        album
                                                            .and_then(|items| items.last())
                                                            .unwrap_or(message),
                                                        conversation.messages.get(
                                                            message_index
                                                                + album
                                                                    .map_or(1, |items| items.len()),
                                                        ),
                                                    ) || separated_after,
                                                    show_sender,
                                                    show_avatar,
                                                    tailed,
                                                    overlap_previous: None,
                                                },
                                                &mut actions,
                                            )
                                        })
                                        .inner
                                    })
                                    .inner
                                } else {
                                    bubble(
                                        ui,
                                        &view,
                                        message,
                                        album,
                                        RunPlace {
                                            sender_hue: streak_hues
                                                .as_ref()
                                                .map(|hues| hues[message_index]),
                                            show_timestamp: last_minute_in_run(
                                                album
                                                    .and_then(|items| items.last())
                                                    .unwrap_or(message),
                                                conversation.messages.get(
                                                    message_index
                                                        + album.map_or(1, |items| items.len()),
                                                ),
                                            ) || separated_after,
                                            show_sender,
                                            show_avatar,
                                            tailed,
                                            overlap_previous: previous
                                                .filter(|previous| {
                                                    here == 0
                                                        && !divider.as_ref().is_some_and(
                                                            |(id, _, _)| row_contains(id),
                                                        )
                                                        && stack_pair(&view, previous, message)
                                                })
                                                .map(|previous| {
                                                    bubble_id(&previous.chat, &previous.id)
                                                }),
                                        },
                                        &mut actions,
                                    )
                                };
                                if let Some((slot, top)) = flash {
                                    if row_is_anchor && response.is_some() {
                                        jump_since.set(Some(time));
                                    }
                                    let strength = jump_since
                                        .get()
                                        .map_or(0.0, |since| JumpHighlight::strength(time - since));
                                    if strength > 0.0 {
                                        // Behind the row, across the whole message
                                        // view, like WhatsApp's.
                                        let band = Rect::from_x_y_ranges(
                                            viewport.x_range(),
                                            top - 3.0..=ui.min_rect().bottom() + 3.0,
                                        );
                                        ui.painter().set(
                                            slot,
                                            egui::Shape::rect_filled(
                                                band,
                                                0.0,
                                                palette.accent.gamma_multiply(0.22 * strength),
                                            ),
                                        );
                                    }
                                    if jump_since.get().is_some() {
                                        crate::motion::request_frame(ui.ctx());
                                    }
                                }
                                if let (Some(selected), Some(response), Some((slot, top))) =
                                    (&selection, &response, band)
                                {
                                    let checked = selected.contains(&message.id);
                                    let selectable = crate::app::can_select(&message.content);
                                    // While selecting, a click anywhere on the row picks
                                    // the message: its check box, text, links and media,
                                    // and the strip beside it, from one edge of the view
                                    // to the other (#241). Registered after the row, so
                                    // it takes those clicks, and drags, which sweep
                                    // messages rather than text (#246).
                                    // Half the gap to each neighbour, so the space
                                    // between rows picks one of them too.
                                    let row = Rect::from_x_y_ranges(
                                        viewport.x_range(),
                                        top..=ui.min_rect().bottom(),
                                    )
                                    .expand2(vec2(0.0, ui.spacing().item_spacing.y / 2.0));
                                    let pick = ui.interact(
                                        row,
                                        bubble_id(&chat.id, &message.id).with("pick"),
                                        if selectable {
                                            Sense::click_and_drag()
                                        } else {
                                            Sense::hover()
                                        },
                                    );
                                    let fill = if checked {
                                        palette.accent.gamma_multiply(0.16)
                                    } else if pick.hovered() {
                                        palette.text.gamma_multiply(0.05)
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    ui.painter()
                                        .set(slot, egui::Shape::rect_filled(row, 0.0, fill));
                                    // Beside the bubble as drawn this frame.
                                    let drawn = response.rect;
                                    let check = Rect::from_center_size(
                                        pos2(
                                            ui.max_rect().left() + SELECT_BOX / 2.0,
                                            drawn.center().y,
                                        ),
                                        Vec2::splat(SELECT_BOX),
                                    );
                                    // Only forwardable messages get a box.
                                    if selectable {
                                        select_box(ui, &palette, check, checked);
                                        if pick.has_focus()
                                            && ui.ctx().data(|data| {
                                                data.get_temp::<bool>(theme::keyboard_focus_id())
                                                    .unwrap_or(false)
                                            })
                                        {
                                            keyboard_navigation.set(true);
                                        }
                                        theme::reveal_focus(&pick);
                                        theme::focus_outline(ui, pick.id, check.expand(3.0), 4.0);
                                        pick.widget_info(|| {
                                            let sender = if message.from_me {
                                                crate::i18n::gettext(view.locale, "You")
                                                    .into_owned()
                                            } else {
                                                (view.names_or)(
                                                    &message.sender,
                                                    message.sender_name.as_deref(),
                                                )
                                            };
                                            let summary: String = message
                                                .content
                                                .summary_in(view.locale)
                                                .chars()
                                                .take(120)
                                                .collect();
                                            let label = crate::i18n::gettext(
                                                view.locale,
                                                "Select message from {sender}, {time}: {summary}",
                                            )
                                            .replace("{sender}", &sender)
                                            .replace(
                                                "{time}",
                                                &crate::util::moment_stamp(
                                                    view.locale,
                                                    message.timestamp,
                                                ),
                                            )
                                            .replace("{summary}", &summary);
                                            egui::WidgetInfo::selected(
                                                egui::WidgetType::Checkbox,
                                                pick.enabled(),
                                                checked,
                                                label,
                                            )
                                        });
                                        #[cfg(any(test, feature = "demo"))]
                                        ui.ctx().data_mut(|data| {
                                            data.insert_temp(
                                                bubble_id(&chat.id, &message.id).with("check"),
                                                check,
                                            );
                                        });
                                    }
                                    if pick.drag_started() {
                                        actions.push(Action::SweepMessages {
                                            anchor: message.id.clone(),
                                            to: message.id.clone(),
                                        });
                                    }
                                    let keyboard_clicked = (pick.clicked() && pick.has_focus()
                                        || response.clicked() && response.has_focus())
                                        && ui.input(|input| {
                                            input.raw.events.iter().any(|event| {
                                                matches!(
                                                    event,
                                                    egui::Event::Key {
                                                        key: egui::Key::Enter,
                                                        pressed: true,
                                                        ..
                                                    }
                                                )
                                            })
                                        });
                                    theme::focus_outline(ui, response.id, check.expand(3.0), 4.0);
                                    let popup = egui::Popup::menu(&pick)
                                        .open_memory(
                                            if pick.secondary_clicked() || keyboard_clicked {
                                                Some(egui::SetOpenCommand::Bool(true))
                                            } else {
                                                None
                                            },
                                        )
                                        .frame(widgets::menu_frame(&palette));
                                    let popup = if keyboard_clicked {
                                        popup.at_position(row.left_top() + vec2(12.0, 8.0))
                                    } else {
                                        popup.at_pointer_fixed()
                                    };
                                    popup.show(|ui| {
                                        selection_menu(
                                            ui,
                                            &view,
                                            &conversation.messages,
                                            selected,
                                            &mut actions,
                                        );
                                    });
                                    if selectable
                                        && !finishing_sweep
                                        && !keyboard_clicked
                                        && (response.clicked() || pick.clicked())
                                    {
                                        let shift = ui.input(|input| input.modifiers.shift);
                                        actions.push(if shift {
                                            Action::SelectRange(message.id.clone())
                                        } else {
                                            Action::ToggleSelected(message.id.clone())
                                        });
                                    }
                                } else if let Some(response) = &response
                                    && (response.clicked() || grid_modified_click(ui, response))
                                    && ui.input(|input| input.modifiers.command)
                                    && crate::app::can_select(&message.content)
                                {
                                    // Ctrl-click (Command-click on macOS) jumps a
                                    // reply-linked bubble to its parent or next reply;
                                    // anything else starts a selection.
                                    if !super::reply_threads::command_click(
                                        ui.ctx(),
                                        &chat.id,
                                        &message.id,
                                        &mut actions,
                                    ) {
                                        actions.push(Action::SelectMessage(message.id.clone()));
                                    }
                                }
                                if current && let Some(response) = &response {
                                    // The list's focus ring goes around its
                                    // current message, the bubble only, as a
                                    // focused bubble's own ring does.
                                    if list_focused {
                                        theme::focus_outline(ui, list_id, response.rect, 10.0);
                                    }
                                    if reveal {
                                        // As `theme::reveal_focus`: at once, with
                                        // room for the ring.
                                        let mut target = response.clone();
                                        target.rect = target.rect.expand(4.0);
                                        target.scroll_to_me_animation(
                                            None,
                                            egui::style::ScrollAnimation::none(),
                                        );
                                    }
                                }
                                if let Some(response) = response
                                    && row_is_anchor
                                {
                                    response.scroll_to_me(Some(Align::Center));
                                    anchored = true;
                                }
                                ui.unique_id()
                            },
                        );
                        // Built only while a screen reader is attached; the
                        // probe returns None when AccessKit is off, so idle
                        // frames pay nothing for the label.
                        if ui.ctx().accesskit_node_builder(row.inner, |_| ()).is_some() {
                            let sender = if message.from_me {
                                crate::i18n::gettext(view.locale, "You").into_owned()
                            } else {
                                (view.names_or)(&message.sender, message.sender_name.as_deref())
                            };
                            // The same text the bubble draws as its body or caption.
                            let text = match &message.content {
                                Content::Text { text, .. } | Content::Interactive { text, .. } => {
                                    Some(text)
                                }
                                Content::Image { caption, .. }
                                | Content::Video { caption, .. }
                                | Content::Document { caption, .. } => caption.as_ref(),
                                _ => None,
                            };
                            let text = text.map_or_else(String::new, |text| {
                                markup::plain(text, &mentions_of(&view, message))
                            });
                            // An album row reads as its bubble draws it: the
                            // items, every member's quote and reactions, and the
                            // footer of its last member.
                            let members = album.unwrap_or(std::slice::from_ref(message));
                            let last = members.last().unwrap_or(message);
                            // A call reads the title its bubble draws, which
                            // depends on who placed it.
                            let body = if let Some(members) = album {
                                album_label(&view, members)
                            } else {
                                match super::call_log::Entry::of(message) {
                                    Some(entry) => {
                                        crate::a11y::call_description(view.locale, &entry)
                                    }
                                    None => crate::a11y::content_description(
                                        view.locale,
                                        &message.content,
                                        &text,
                                    ),
                                }
                            };
                            let day = new_day
                                .then(|| crate::util::day_label(view.locale, message.timestamp));
                            // The pin notices this row drew above the message.
                            let pin_notices: Vec<String> = notices[notices_before..placed]
                                .iter()
                                .map(|notice| {
                                    pin_notice_label(view.locale, notice, &|id, hint| {
                                        crate::a11y::without_push_marker(&(view.names_or)(id, hint))
                                            .to_owned()
                                    })
                                })
                                .collect();
                            let unread = divider.as_ref().is_some_and(|(id, ..)| row_contains(id));
                            let quoted = members.iter().find_map(|member| member.quoted.as_ref());
                            let reply = quoted.map(|quoted| {
                                (
                                    quoted_sender_name(
                                        &view,
                                        quoted,
                                        &crate::i18n::gettext(view.locale, "You"),
                                    ),
                                    markup::plain(
                                        &quoted.summary_in(view.locale),
                                        &quote_mentions(&view, quoted),
                                    ),
                                )
                            });
                            let all_reactions: Vec<_> = members
                                .iter()
                                .flat_map(|member| member.reactions.iter().cloned())
                                .collect();
                            let reactions = crate::a11y::reaction_counts(&all_reactions);
                            // The ticks the bubble shows: a read receipt hidden
                            // while ours are off reads as delivered, as drawn.
                            let status = last
                                .from_me
                                .then(|| {
                                    crate::a11y::status_word(
                                        view.locale,
                                        shown_delivery(&view, last),
                                    )
                                })
                                .flatten();
                            let time = crate::util::clock(last.timestamp);
                            // Whether the file is there to open, still coming, or why not;
                            // in an album, the first item that is not there yet.
                            let attachment = members.iter().find_map(|member| {
                                crate::a11y::attachment_state(
                                    view.locale,
                                    &member.content,
                                    download_starts_by_itself(&member.content, view.auto_download),
                                )
                            });
                            let label = crate::a11y::message_label(
                                view.locale,
                                &crate::a11y::MessageLabel {
                                    day: day.as_deref(),
                                    notices: &pin_notices,
                                    unread,
                                    sender: &sender,
                                    body: &body,
                                    time: &time,
                                    status: status.as_deref(),
                                    reply_to: reply
                                        .as_ref()
                                        .map(|(name, text)| (name.as_str(), text.as_str())),
                                    forwarded: message.forwarded,
                                    edited: last.edited,
                                    starred: view.starred.is_some_and(|ids| ids.contains(&last.id)),
                                    pinned: view.pins.is_some_and(|ids| ids.contains(&last.id)),
                                    reactions: &reactions,
                                    attachment: attachment.as_deref(),
                                },
                            );
                            let label = if view.hidden.is_some_and(|ids| ids.contains(&message.id))
                            {
                                crate::i18n::gettext(view.locale, "Message hidden in Solmu")
                                    .into_owned()
                            } else {
                                label
                            };
                            super::list_nav::mark_row(
                                ui.ctx(),
                                row.inner,
                                label,
                                row_of(&starts, index),
                                total,
                                row.response.rect,
                                None,
                            );
                        }
                        // Laid out this pass, so its node is in this pass's
                        // tree and may be the list's active descendant.
                        if current {
                            active_row = Some(row.inner);
                            cursor_drawn = true;
                        }
                        let measured = ui.cursor().top() - before;
                        if visible_day.is_none()
                            && before + measured > viewport.top()
                            && before < viewport.bottom()
                        {
                            visible_day = Some((message.timestamp, day_separator_top));
                        }
                        if before + height <= viewport.top() {
                            grew_above += measured - height;
                        }
                        rows.insert(
                            message.id.clone(),
                            RowHeight {
                                height: measured,
                                pass: Some(pass),
                            },
                        );
                        previous = Some(message);
                    }
                    super::list_nav::set_active(ui.ctx(), list_id, active_row);
                    if let Some((anchor, to)) = &sweep
                        && let Some(row) = swept_to.or(first_row)
                        && row != to
                    {
                        actions.push(Action::SweepMessages {
                            anchor: anchor.clone(),
                            to: row.to_owned(),
                        });
                    }
                    // A pin made after the newest message keeps its notice at
                    // the end of the transcript.
                    for notice in &notices[placed..] {
                        pin_notice(ui, &palette, view.locale, view.names_or, notice);
                    }
                    if !typing.is_empty() {
                        typing_bubble(ui, &view, &typing);
                    }
                    ui.add_space(4.0);
                    // An explicit jump (Ctrl+End, or the return-to-bottom
                    // button) wins over a message bubble's retained keyboard
                    // focus; other triggers still defer to it, so an
                    // automatic pin does not pull the view away from what a
                    // keyboard-navigating reader is looking at.
                    if scroll_to_bottom
                        && (scroll_forced || hold_bottom || !keyboard_navigation.get())
                        && view.reaction.is_none()
                    {
                        ui.scroll_to_rect_animation(
                            Rect::from_min_size(ui.cursor().min, Vec2::ZERO),
                            None,
                            egui::style::ScrollAnimation::none(),
                        );
                        pinned = true;
                    }
                })
                .response
                .rect
                .height();
            if natural.is_none_or(|natural| (natural - measured).abs() > 0.5) {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(natural_id, measured));
                ui.ctx().request_repaint();
            }
            if background.clicked() {
                actions.push(Action::FocusComposer);
            }
            // A keyboard PgUp/PgDn/Home/End scroll moves by the next slice of
            // its eased distance each frame, as an instant scroll: relative
            // steps compose with the row-height compensation below, and
            // `scroll_with_delta` releases stick-to-bottom like edge-scroll
            // above. An instant jump to the end this frame wins over it.
            if pinned {
                key_scroll = None;
            } else if let Some(kind) = pending_scroll
                && view.reaction.is_none()
            {
                // A repeated page key adds a page to the distance left, so a
                // held key keeps moving; anything else starts over.
                let page = match kind {
                    Scroll::PageUp => viewport.height() * 0.9,
                    Scroll::PageDown => -(viewport.height() * 0.9),
                    Scroll::Top | Scroll::Bottom => 0.0,
                };
                let left = key_scroll
                    .filter(|scroll| scroll.kind == kind)
                    .map_or(0.0, |scroll| scroll.remaining);
                key_scroll = Some(KeyScroll::new(kind, left + page, key_start, key_duration));
            }
            if let Some(scroll) = &mut key_scroll {
                let fraction = scroll.advance(time);
                let step = match scroll.kind {
                    Scroll::PageUp | Scroll::PageDown => {
                        let step = scroll.remaining * fraction;
                        scroll.remaining -= step;
                        step
                    }
                    Scroll::Top => offset * fraction,
                    // Measured again every frame, so messages that arrive
                    // on the way are included.
                    Scroll::Bottom => {
                        -(ui.min_rect().bottom() - viewport.bottom()).max(0.0) * fraction
                    }
                };
                ui.scroll_with_delta_animation(
                    vec2(0.0, step),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
        });
    app.scroll_route
        .place(crate::app::ScrollPane::Messages, output.inner_rect);
    sticky_date(ui, &palette, app.locale, chat, &output, visible_day);
    let at_bottom =
        output.state.offset.y + output.inner_rect.height() >= output.content_size.y - 24.0;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            scroll_metrics_id(&chat.id),
            (output.state.offset.y, output.inner_rect.height()),
        );
    });
    // Keep the view at the end while initial content expands, until the user
    // scrolls with the wheel, trackpad, or scrollbar.
    let bar = Rect::from_min_max(
        pos2(output.inner_rect.right() - 16.0, output.inner_rect.top()),
        output.inner_rect.right_bottom(),
    );
    let reader_scrolled = ui.input(|input| {
        input.smooth_scroll_delta.y != 0.0
            || input
                .raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
            || (input.pointer.primary_down()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| bar.contains(pos)))
    });
    super::reply_threads::finish(ui, palette.accent);
    // A way back whose origin sits in another chat arrives as a navigation
    // request the chips cannot perform themselves.
    if let Some(key) = super::reply_threads::paint_jump_chips(ui, app.locale) {
        actions.push(Action::OpenMessage {
            chat: key.chat,
            message: key.id,
        });
    }
    let restored_thread_scroll =
        super::reply_threads::complete_full_scroll(ui.ctx(), output.id, output.state);
    let complete = conversation.complete;
    let loading = conversation.loading_older;
    let fetching = conversation.fetching_phone;
    let fetching_explicit = conversation.phone_explicit;
    let exhausted = conversation.phone_exhausted;
    conversation.rows = rows;
    // Keep the rows on screen where they were when rows above them changed
    // height, unless this frame scrolled on purpose (to the end, a jump, or
    // the divider) or sticks to the end, where egui keeps the offset anyway.
    // Home targets an absolute offset (0), so it is skipped while Home
    // scrolls, rather than pushing the offset away from the top; PgUp/PgDn
    // steps are relative and still get it. The pass is redone at the new
    // offset, so the shift never shows.
    if !hover_hold
        && !restored_thread_scroll
        && grew_above.abs() >= 0.5
        && !lay_out_all
        && !scroll_to_bottom
        && !at_bottom
        && key_scroll.is_none_or(|scroll| scroll.kind != Scroll::Top)
    {
        let mut state = output.state;
        state.offset.y = (state.offset.y + grew_above).max(0.0);
        state.store(ui.ctx(), output.id);
        ui.ctx()
            .request_discard("transcript rows above the viewport changed height");
    }
    // ScrollArea applies a new offset after laying out its contents. Always
    // repaint at that offset in the same frame, even when newly measured rows
    // happen to have a net zero height correction.
    if !redo && (output.state.offset.y - offset).abs() >= 0.5 {
        ui.ctx().request_discard("transcript scroll offset changed");
    }
    // A jump to the end moves the offset only after the rows were painted at
    // the old one. On a chat's first showing that is the top of its first
    // page, which would flash for a frame before the end; redo the pass at
    // the end instead.
    if first_show && pinned && !redo && (output.state.offset.y - offset).abs() >= 0.5 {
        ui.ctx().request_discard("scrolled to the end");
    }
    if reader_scrolled {
        key_scroll = None;
    }
    if let Some(scroll) = key_scroll
        && scroll.done()
    {
        key_scroll = None;
        if scroll.kind == Scroll::Bottom {
            // Keep later messages pinned, as Ctrl+End already does.
            app.scroll_to_bottom = true;
        }
    }
    conversation.key_scroll = key_scroll;
    conversation.messages.extend(appended_messages);
    if hover_hold {
        conversation.messages.sort_by_key(|message| {
            message_order
                .get(&message.id)
                .copied()
                .unwrap_or(usize::MAX)
        });
    }
    app.conversations
        .insert(chat.id.clone(), std::mem::take(&mut conversation));
    app.at_bottom = at_bottom;
    if app.scroll_to_bottom
        && (reader_scrolled || (keyboard_navigation.get() && !scroll_forced && !hold_bottom))
    {
        app.scroll_to_bottom = false;
    }
    if divider_placed {
        if let Some(divider) = app
            .unread_divider
            .as_mut()
            .filter(|divider| divider.chat == chat.id)
        {
            divider.placed = true;
        }
        app.scroll_to_bottom = false;
    }
    if let Some(jump) = &mut app.jump_highlight
        && jump.chat == chat.id
    {
        jump.since = jump_since.get();
        if jump
            .since
            .is_some_and(|since| time - since > JumpHighlight::DURATION)
        {
            app.jump_highlight = None;
        }
    }
    if anchored {
        app.scroll_anchor = None;
        // The message the reader jumped to wins over the unread divider,
        // which would otherwise scroll away from it on the next frame.
        if let Some(divider) = app
            .unread_divider
            .as_mut()
            .filter(|divider| divider.chat == chat.id)
        {
            divider.placed = true;
        }
    } else if let Some(anchor) = app.scroll_anchor.clone()
        && !loading
        && !fetching
        && !app
            .conversations
            .get(&chat.id)
            .is_some_and(|c| c.message(&anchor).is_some())
        && app
            .conversations
            .get(&chat.id)
            .is_none_or(|c| c.complete || !c.messages.is_empty())
    {
        // Keep an unresolved search target across partial/failed history pages.
        // It is cleared only when reached, or by a later explicit navigation.
        // Clicking the result again retries from the last good older cursor.
    }
    // egui's focus, not the response's: that one also asks for the window's
    // focus, and the list keeps its place while the window is away.
    app.messages_focused = ui.memory(|memory| memory.has_focus(list_id));
    // A current message too far away to be laid out is reached as a jump is:
    // the anchor lays out every row and centres it. Its node exists only
    // from then on, so it becomes the active descendant then, not now. The
    // pass is redone at once for it: a frame whose focused list names no
    // active descendant has a screen reader announce the list itself, then
    // the message.
    if reveal
        && !cursor_drawn
        && app.scroll_anchor.is_none()
        && let Some(id) = cursor_id
    {
        app.scroll_anchor = Some(id);
        ui.ctx()
            .request_discard("lay out the current message far from the view");
    }
    // At the top, load more from the archive and then the phone. Short chats
    // request more immediately.
    let fits = output.content_size.y <= output.inner_rect.height() + 1.0;
    let near_top = output.state.offset.y < 80.0;
    // Only a transcript the reader scrolled up through is their ask; a short
    // chat, or one still on its way to the end, is not.
    let explicit = near_top && !fits && !scroll_to_bottom;
    // A reader reaching the top while an automatic request waits claims it.
    let claim = fetching && explicit && !fetching_explicit;
    // After an older page failed, asking again by itself would repeat the
    // failure every frame (#699); only the reader scrolling retries.
    let failed = app.beeper_history_errors.contains_key(&chat.id);
    if (near_top || fits)
        && ((!complete && !loading && (!failed || reader_scrolled))
            || (complete && (!fetching || claim) && !exhausted))
    {
        actions.push(Action::LoadOlder {
            chat: chat.id.clone(),
            explicit,
        });
    }
    app.actions.extend(actions);
    if edge_scrolled_up {
        // Scrolling up releases stick-to-bottom.
        app.scroll_to_bottom = false;
    }
    // Show a jump-to-latest pill while reading older messages.
    if !at_bottom || hover_new_messages {
        let rect = output.inner_rect;
        let unread = app.chat(&chat.id).map_or(0, |chat| chat.unread);
        let label = crate::i18n::gettext(app.locale, "\u{2193} Jump to latest").to_string();
        let galley =
            ui.painter()
                .layout_no_wrap(label.clone(), theme::semibold(13.0), palette.accent);
        // The unread count rides inside the pill's right end.
        let badge_w = if unread > 0 { 26.0 } else { 0.0 };
        let size = galley.size() + egui::vec2(36.0 + badge_w, 16.0);
        let center = pos2(
            (rect.left() + rect.right()) / 2.0,
            rect.bottom() - 14.0 - size.y / 2.0,
        );
        let pill = Rect::from_center_size(center, size);
        let response = ui.allocate_rect(pill, egui::Sense::click());
        crate::theme::reveal_focus(&response);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label.clone())
        });
        // It floats over the messages: a soft shadow lifts it off them.
        ui.painter().add(
            egui::epaint::Shadow {
                offset: [0, 3],
                blur: 10,
                spread: 0,
                color: palette.lift_shadow(),
            }
            .as_shape(pill, CornerRadius::same((pill.height() / 2.0) as u8)),
        );
        let fill = if response.hovered() {
            palette.surface_hover
        } else {
            palette.overlay
        };
        ui.painter().rect_filled(pill, pill.height() / 2.0, fill);
        ui.painter().rect_stroke(
            pill,
            pill.height() / 2.0,
            egui::Stroke::new(1.5, palette.accent),
            egui::StrokeKind::Inside,
        );
        let text_center = pos2(pill.center().x - badge_w / 2.0, pill.center().y);
        ui.painter()
            .galley(text_center - galley.size() / 2.0, galley, palette.accent);
        if unread > 0 {
            widgets::badge(
                ui,
                &palette,
                pos2(pill.right() - 21.0, pill.center().y),
                unread,
                false,
            );
        }
        let shortcut = super::keys::label("Ctrl+\u{2193}");
        if response
            .on_hover_text(
                crate::i18n::gettext(app.locale, "Jump to the newest message ({shortcut})")
                    .replace("{shortcut}", &shortcut),
            )
            .clicked()
        {
            app.actions.push(Action::ScrollToBottom);
        }
    }
}

/// Loading state above the oldest visible message.
fn top_of_history(
    ui: &mut egui::Ui,
    palette: &Palette,
    conversation: &Conversation,
    _chat: &Chat,
    _actions: &mut [Action],
) {
    ui.vertical_centered(|ui| {
        if !conversation.complete {
            if conversation.loading_older {
                theme::spinner(ui, 18.0, palette.accent);
            } else {
                ui.add_space(18.0);
            }
        } else if conversation.fetching_phone {
            ui.horizontal(|ui| {
                let width = 260.0;
                ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                theme::spinner(ui, 16.0, palette.accent);
                theme::text(
                    ui,
                    if _chat.network.is_some() {
                        "Loading older messages from Beeper…"
                    } else {
                        "Loading older messages from your phone…"
                    },
                    theme::regular(12.5),
                    palette.secondary,
                );
            });
        } else if conversation.messages.is_empty() {
            ui.add_space(24.0);
            if conversation.fetching_phone {
                widgets::chip(ui, palette, "Loading messages from your phone…");
            } else {
                widgets::chip(ui, palette, "No messages here yet");
            }
        } else {
            ui.add_space(6.0);
        }
    });
}

/// Typing indicator with stacked avatars and animated dots.
fn typing_bubble(ui: &mut egui::Ui, view: &View<'_>, typers: &[(String, String)]) {
    let palette = view.palette;
    ui.horizontal(|ui| {
        if shows_sender_pictures(view.chat) {
            let count = typers.len().min(3);
            let step = SENDER_AVATAR * 0.6;
            let width = SENDER_AVATAR + step * (count.saturating_sub(1)) as f32;
            let (rect, _) = ui.allocate_exact_size(vec2(width, SENDER_AVATAR), Sense::hover());
            if ui.is_rect_visible(rect) {
                for (index, (id, name)) in typers.iter().take(count).enumerate() {
                    let avatar = Rect::from_min_size(
                        rect.min + vec2(step * index as f32, 0.0),
                        Vec2::splat(SENDER_AVATAR),
                    );
                    if index > 0 {
                        // Outline overlapping avatars with the chat background.
                        ui.painter().circle_filled(
                            avatar.center(),
                            SENDER_AVATAR / 2.0 + 1.5,
                            palette.chat,
                        );
                    }
                    widgets::paint_avatar(
                        ui,
                        &palette,
                        avatar,
                        name.trim_start_matches('~'),
                        id,
                        view.avatars.get(id).and_then(|picture| picture.as_deref()),
                    );
                }
            }
            ui.add_space(2.0);
        }
        let backdrop = ui.painter().add(egui::Shape::Noop);
        let rect = Frame::new()
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| typing_dots(ui, &palette))
            .response
            .rect;
        ui.painter().set(
            backdrop,
            widgets::bubble_shape(
                &palette,
                rect,
                palette.bubble_in,
                Some(widgets::Side::Left),
                ui.ctx().pixels_per_point(),
                ui.clip_rect().y_range(),
            ),
        );
    });
}

fn typing_dots(ui: &mut egui::Ui, palette: &Palette) {
    let radius = 3.0;
    let gap = 5.0;
    let lift = 3.0;
    let (rect, _) = ui.allocate_exact_size(
        vec2(radius * 6.0 + gap * 2.0, radius * 2.0 + lift),
        Sense::hover(),
    );
    if !ui.is_rect_visible(rect) {
        return;
    }
    // Every frame, paced by vsync like egui's own animations; drawn only
    // while visible, and a hidden window gets no frames at all. Stepped
    // while a screen reader is attached: see `motion`.
    crate::motion::request_frame(ui.ctx());
    let time = ui.input(|input| input.time);
    for index in 0..3 {
        let wave = ((time * std::f64::consts::TAU / 1.2) - f64::from(index) * 0.9).sin() as f32;
        let rise = wave.max(0.0);
        let center = pos2(
            rect.left() + radius + (radius * 2.0 + gap) * index as f32,
            rect.bottom() - radius - rise * lift,
        );
        ui.painter().circle_filled(
            center,
            radius,
            palette.secondary.gamma_multiply(0.45 + 0.55 * rise),
        );
    }
}

const REACTION_AFFORDANCE_SIZE: f32 = 26.0;
const REACTION_AFFORDANCE_GAP: f32 = 6.0;

/// Places the hover reaction control beside the bubble, swapping sides near an edge.
#[allow(dead_code)]
pub fn reaction_affordance_rect(bubble: Rect, bounds: Rect, own: bool) -> Rect {
    let size = Vec2::splat(REACTION_AFFORDANCE_SIZE);
    let before = bubble.left() - REACTION_AFFORDANCE_GAP - size.x;
    let after = bubble.right() + REACTION_AFFORDANCE_GAP;
    let (preferred, fallback) = if own {
        (before, after)
    } else {
        (after, before)
    };
    let fits = |x: f32| x >= bounds.left() && x + size.x <= bounds.right();
    let x = if fits(preferred) {
        preferred
    } else if fits(fallback) {
        fallback
    } else {
        preferred.clamp(bounds.left(), (bounds.right() - size.x).max(bounds.left()))
    };
    // Centred on the whole bubble, quote and footer included.
    let y = (bubble.center().y - size.y / 2.0)
        .clamp(bounds.top(), (bounds.bottom() - size.y).max(bounds.top()));
    Rect::from_min_size(pos2(x, y), size)
}

/// Includes the small gap so moving from the bubble to the control does not hide it.
#[allow(dead_code)]
fn reaction_affordance_visible(pointer: Option<egui::Pos2>, bubble: Rect, button: Rect) -> bool {
    pointer.is_some_and(|pointer| bubble.union(button).contains(pointer))
}

fn open_reaction_picker_action(chat: &str, message: &str) -> Action {
    Action::OpenReactionPicker {
        chat: chat.to_owned(),
        message: message.to_owned(),
        beside_menu: false,
        from_thread: in_thread_pass(),
    }
}

/// The screen-reader label names whose message the hover control reacts to, so
/// a user can tell the controls apart. The visual tooltip stays a short "React".
fn reaction_button_label(from_me: bool, sender: &str) -> String {
    if from_me {
        "React to your message".to_owned()
    } else {
        format!("React to {sender}'s message")
    }
}

#[derive(Clone)]
struct HoverSnapshot {
    area_id: egui::Id,
    open_chat: Option<String>,
    account: String,
    counts: std::sync::Arc<HashMap<String, HashSet<String>>>,
    bubble_id: egui::Id,
    chat: Chat,
    message: Message,
    geometry: super::hover_actions::Geometry,
    bounds: Rect,
    bubble_rect: Rect,
    /// Which side the bubble's tail points to, and where an avatar-aligned
    /// tail's tip sits, for the outline round the target.
    tail: Option<widgets::Side>,
    tail_tip_y: Option<f32>,
    palette: Palette,
    locale: crate::i18n::Locale,
    quick: Vec<String>,
    mine: Option<String>,
    starred: bool,
    can_reply: bool,
    can_star: bool,
    label: String,
    from_thread: bool,
    frame: u64,
    pointer: Option<egui::Pos2>,
    transit_origin: egui::Pos2,
    exit: super::hover_actions::ExitGrace,
    last_focus: Option<egui::Id>,
    visited_grid: bool,
}
fn hover_snapshot_id() -> egui::Id {
    egui::Id::new("message-actions-snapshot")
}
fn dismiss_hover_grid(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        if let Some(snapshot) = d.get_temp::<HoverSnapshot>(hover_snapshot_id()) {
            d.remove::<u64>(snapshot.area_id);
        }
        d.remove::<HoverSnapshot>(hover_snapshot_id());
    });
}
/// Independent of virtualized rows: a missing target removes only its outline.
fn finish_hover_grid(ctx: &egui::Context, actions: &mut Vec<Action>) {
    use super::hover_actions;
    let Some(mut snapshot) = ctx.data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id())) else {
        return;
    };
    let frame = ctx.cumulative_frame_nr();
    let rendered = snapshot.frame == frame;
    let input = ctx.input(|i| {
        let moved = i
            .raw
            .events
            .iter()
            .rev()
            .find_map(|event| {
                if let egui::Event::PointerMoved(pos) = event {
                    Some(*pos)
                } else {
                    None
                }
            })
            .filter(|pos| Some(*pos) != snapshot.pointer);
        let pointer = i.pointer.interact_pos();
        let reach = pointer.is_some_and(|p| {
            snapshot
                .geometry
                .padded_bounds(snapshot.bubble_rect)
                .contains(p)
                || (rendered
                    && (snapshot.bubble_rect.contains(p)
                        || snapshot.geometry.bridge(snapshot.bubble_rect).contains(p)))
        });
        let transit = pointer.is_some_and(|p| {
            moved.is_some_and(|_| {
                snapshot.pointer.is_some_and(|previous| {
                    snapshot
                        .geometry
                        .safe_triangle(snapshot.transit_origin, previous, p)
                })
            })
        });
        let dismiss = (i.pointer.any_pressed()
            && !snapshot
                .geometry
                .bounds()
                .contains(pointer.unwrap_or(pos2(f32::INFINITY, f32::INFINITY))))
            || i.key_pressed(egui::Key::Escape)
            || i.raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::PointerGone))
            || i.raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
            || (i.pointer.any_pressed() && !reach);
        (moved, reach, transit, dismiss, i.time)
    });
    if let Some(pos) = input.0 {
        if rendered && snapshot.bubble_rect.contains(pos) {
            snapshot.transit_origin = pos;
        }
        snapshot.pointer = Some(pos);
    }
    if snapshot
        .exit
        .update_transit(input.0.is_some(), input.1, input.2, input.3, input.4)
    {
        dismiss_hover_grid(ctx);
        return;
    }
    if input.2 {
        // Motion-only transit must be checked again even when input stops.
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    if snapshot.exit.since.is_some() {
        ctx.request_repaint_after(Duration::from_secs_f64(hover_actions::CLOSE_DELAY));
    }
    if rendered {
        let outline = snapshot.bubble_rect.expand(2.0);
        let silhouette = widgets::bubble_outline_points(
            &snapshot.palette,
            snapshot.bubble_rect.expand(1.0),
            snapshot.tail,
            snapshot.tail_tip_y,
        );
        let stroke = Stroke::new(
            2.0 * HOVER_OUTLINE_HALF_WIDTH,
            theme::readable_on(
                snapshot.palette.bubble_in,
                snapshot.palette.accent,
                snapshot.palette.text,
                3.0,
            ),
        );
        // A reaction chip rides the bubble's edge. The outline stops short of
        // it instead of running through it, so the stroke is drawn through
        // clip pieces that leave the chip's zone open.
        let bubble_key = bubble_id(&snapshot.message.chat, &snapshot.message.id);
        let chips: Vec<Rect> = snapshot
            .message
            .reactions
            .iter()
            .filter_map(|reaction| {
                ctx.data(|data| {
                    data.get_temp::<Rect>(bubble_key.with(("reaction", &reaction.emoji)))
                })
            })
            .collect();
        // The outline stays on its foreground layer, above later rows, but a
        // newer bubble lying over the target hides the edge it covers: those
        // parts of the stroke are left out (#683).
        let cover = ctx
            .data(|d| {
                d.get_temp::<(u64, Vec<egui::Pos2>)>(snapshot.bubble_id.with("covered-by-shape"))
            })
            .filter(|(painted, _)| *painted == frame)
            .and_then(|(_, cover)| uncovered_runs(&silhouette, &cover));
        let lines = match cover {
            Some(runs) => runs
                .into_iter()
                .map(|run| egui::Shape::line(run, stroke))
                .collect(),
            None => vec![egui::Shape::closed_line(silhouette, stroke)],
        };
        let painter = ctx.layer_painter(hover_actions::target_outline_layer(snapshot.bubble_id));
        for piece in outline_clip_pieces(snapshot.bounds, outline, &chips) {
            let painter = painter.with_clip_rect(piece);
            for line in &lines {
                painter.add(line.clone());
            }
        }
    }
    let before = actions.len();
    paint_hover_grid(ctx, &snapshot, actions);
    snapshot.last_focus = ctx.memory(|m| m.focused());
    snapshot.visited_grid |= snapshot.last_focus.is_some_and(|id| {
        super::hover_actions::focus_order(snapshot.bubble_id, snapshot.can_reply, snapshot.can_star)
            .into_iter()
            .any(|candidate| {
                candidate == id
                    && id != snapshot.bubble_id
                    && id != snapshot.bubble_id.with("react-keyboard")
            })
    });
    if actions.len() > before {
        dismiss_hover_grid(ctx);
    } else {
        ctx.data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot));
    }
}
pub(crate) fn hover_keeps_message(ctx: &egui::Context, chat: &str, message: &str) -> bool {
    ctx.data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()))
        .is_none_or(|snapshot| {
            snapshot
                .counts
                .get(chat)
                .is_some_and(|ids| ids.contains(message))
        })
}
/// The retained outline is an explicit target, not a request for the newest message.
fn reply_highlight(app: &App, ctx: &egui::Context) -> Option<HoverSnapshot> {
    ctx.data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()))
        .filter(|s| {
            app.open_chat == s.open_chat
                && app.account().id.0 == s.account
                && !app.app_lock.is_locked()
                && app.chat(&s.chat.id).is_some_and(|chat| {
                    !chat.locked
                        && chat.backend_origin == s.chat.backend_origin
                        && chat.backend_account == s.chat.backend_account
                })
                && app.conversations.get(&s.chat.id).is_some_and(|c| {
                    c.messages
                        .iter()
                        .any(|m| m.id == s.message.id && m.chat == s.chat.id)
                })
        })
}
pub(crate) fn has_reply_highlight(app: &App, ctx: &egui::Context) -> bool {
    reply_highlight(app, ctx).is_some()
}
pub(crate) fn reply_to_highlight(app: &mut App, ctx: &egui::Context) -> bool {
    if !app.chat_view()
        || app.show_update
        || app.reaction_target.is_some()
        || super::keys::window_owned(app)
        || egui::Popup::is_any_open(ctx)
    {
        return false;
    }
    let Some(snapshot) = reply_highlight(app, ctx) else {
        return false;
    };
    // Recheck live content and permissions. A stale capability must never quote
    // a revoked/phone-only message or fall through to an unrelated newest one.
    let can_reply = app.chat(&snapshot.chat.id).is_some_and(|c| c.can_send())
        && app
            .conversations
            .get(&snapshot.chat.id)
            .and_then(|c| c.message(&snapshot.message.id))
            .is_some_and(|m| {
                !matches!(
                    m.content,
                    Content::Revoked | Content::PhoneOnly { .. } | Content::Call { .. }
                )
            });
    if can_reply {
        if app.selection.is_some() {
            app.actions.push(Action::CancelSelection);
        }
        // A linked source must never be treated as an ordinary chat if its
        // source-routing state is unavailable.
        if !super::merged::reply_to_hover_target(app, ctx, &snapshot.chat, &snapshot.message.id)
            && app.current_chat().is_some_and(|c| c.id == snapshot.chat.id)
            && !super::keys::linked_view(app)
        {
            app.actions.push(Action::Reply(snapshot.message.id));
        }
    }
    dismiss_hover_grid(ctx);
    true
}
pub(crate) fn hover_grid_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()).is_some())
}
#[derive(Clone)]
struct GridFeedback {
    rect: Rect,
    palette: Palette,
    started: f64,
    reduced: bool,
}
fn start_grid_feedback(ctx: &egui::Context, snapshot: &HoverSnapshot, cell: usize) {
    if cell > 5 {
        return;
    }
    let feedback = GridFeedback {
        rect: snapshot.geometry.cell(cell),
        palette: snapshot.palette,
        started: ctx.input(|i| i.time),
        reduced: ctx
            .data(|d| d.get_temp::<bool>(egui::Id::new("hover-grid-reduce-motion")))
            .unwrap_or(true),
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("hover-grid-feedback"), feedback));
}
fn paint_grid_feedback(ctx: &egui::Context) {
    let key = egui::Id::new("hover-grid-feedback");
    let Some(feedback) = ctx.data(|d| d.get_temp::<GridFeedback>(key)) else {
        return;
    };
    let age = ctx.input(|i| i.time) - feedback.started;
    if age >= 0.16 {
        ctx.data_mut(|d| d.remove::<GridFeedback>(key));
        return;
    }
    let strength = super::hover_actions::click_feedback(age, feedback.reduced);
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, key))
        .rect(
            feedback.rect.shrink(3.0 + 2.0 * strength),
            8.0,
            feedback.palette.accent.gamma_multiply(0.16),
            Stroke::new(2.0, feedback.palette.accent),
            egui::StrokeKind::Inside,
        );
    crate::motion::request_frame_after(
        ctx,
        Duration::from_millis(if feedback.reduced { 160 } else { 16 }),
    );
}
fn hover_action(snapshot: &HoverSnapshot, cell: usize) -> Option<Action> {
    match cell {
        0..=5 => snapshot.quick.get(cell).map(|emoji| Action::React {
            chat: snapshot.chat.id.clone(),
            message: snapshot.message.id.clone(),
            emoji: reaction_choice(snapshot.mine.as_deref(), emoji),
        }),
        6 => Some(Action::OpenReactionPicker {
            chat: snapshot.chat.id.clone(),
            message: snapshot.message.id.clone(),
            beside_menu: false,
            from_thread: snapshot.from_thread,
        }),
        7 if snapshot.can_reply => Some(Action::Reply(snapshot.message.id.clone())),
        8 if snapshot.can_star => Some(Action::SetStar {
            chat: snapshot.chat.id.clone(),
            message: snapshot.message.id.clone(),
            starred: !snapshot.starred,
        }),
        _ => None,
    }
}
/// Own keyboard input before the composer/global shortcuts see it.
pub(crate) fn hover_grid_keyboard(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(snapshot) = ctx.data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id())) else {
        return false;
    };
    if app.open_chat != snapshot.open_chat
        || app.account().id.0 != snapshot.account
        || app.app_lock.is_locked()
        || app.dialog.is_some()
    {
        dismiss_hover_grid(ctx);
        return false;
    }
    // Only explicit grid chords override a focused editor. Hovering must not
    // steal plain digits or native application/system shortcuts.
    let grid_chord = ctx.input(|i| {
        i.events.iter().any(|event| {
            matches!(event,
        egui::Event::Key { key, pressed: true, modifiers, .. }
            if super::hover_actions::grid_key(*key, *modifiers).is_some())
        })
    });
    if !grid_chord
        && ctx.text_edit_focused()
        && ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Copy
                        | egui::Event::Cut
                ) || matches!(event, egui::Event::Key { key, pressed: true, .. }
                        if !super::hover_actions::is_modifier_key(*key))
            })
        })
    {
        dismiss_hover_grid(ctx);
        return false;
    }
    // Selection/copy and modified application commands retain their native
    // meaning. A pointer-open grid must never eat the reader's clipboard.
    let native_command = ctx.input(|i| {
        i.modifiers.command
            || i.modifiers.ctrl
            || i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))
    });
    // Holding Ctrl or Cmd alone is the start of a grid chord, so only a
    // command that actually acts ends the grid.
    let command_acts = ctx.input(|i| {
        i.pointer.primary_pressed()
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)
                ) || matches!(e, egui::Event::Key { key, pressed: true, .. }
                        if !super::hover_actions::is_modifier_key(*key))
            })
    });
    if native_command && !grid_chord && command_acts {
        if ctx.input(|i| i.pointer.primary_pressed())
            && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("grid-modified-press"), pos));
        }
        dismiss_hover_grid(ctx);
        return false;
    }
    let navigation_scroll = ctx.input(|i| {
        i.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: Key::PageUp | Key::PageDown | Key::Home | Key::End,
                    pressed: true,
                    ..
                }
            )
        })
    });
    if navigation_scroll {
        dismiss_hover_grid(ctx);
        return false;
    }
    let focused = ctx.memory(|memory| memory.focused());
    let owns_focus = super::hover_actions::focus_order(
        snapshot.bubble_id,
        snapshot.can_reply,
        snapshot.can_star,
    )
    .iter()
    .any(|id| Some(*id) == focused);
    if !owns_focus && ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
        dismiss_hover_grid(ctx);
        return false;
    }
    let mut selected = None;
    let mut escape = false;
    ctx.input_mut(|input| {
        input.events.retain(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if *key == Key::Tab {
                    return true;
                }
                if matches!(key, Key::Enter | Key::Space) {
                    return owns_focus;
                }
                if *key == Key::Escape {
                    escape = true;
                }
                selected = super::hover_actions::grid_key(*key, *modifiers).or(selected);
                false
            }
            egui::Event::Key { .. }
            | egui::Event::Text(_)
            | egui::Event::Paste(_)
            | egui::Event::Cut
            | egui::Event::Copy => false,
            _ => true,
        })
    });
    if let Some(cell) = selected {
        start_grid_feedback(ctx, &snapshot, cell);
        if let Some(action) = hover_action(&snapshot, cell) {
            if let Action::Reply(id) = action {
                if !super::merged::reply_to_hover_target(app, ctx, &snapshot.chat, &id) {
                    app.actions.push(Action::Reply(id));
                }
            } else {
                app.actions.push(action);
            }
        }
    }
    if escape || selected.is_some() {
        dismiss_hover_grid(ctx);
    }
    true
}
fn hover_grid_focus(
    ctx: &egui::Context,
    bubble_id: egui::Id,
    lost_focus: bool,
    can_reply: bool,
    can_star: bool,
) -> (bool, bool) {
    use super::hover_actions;
    let area_id = bubble_id.with("hover-actions");
    // Foreground Areas form separate native focus scopes. Explicitly join
    // this message's controls into one sequential order across those Areas.
    let order = hover_actions::focus_order(bubble_id, can_reply, can_star);
    // Key-event modifiers are authoritative for this Tab. Synthetic input and
    // some integrations need not emit a separate ModifiersChanged event.
    let shift = ctx.input(|i| {
        i.events
            .iter()
            .find_map(|event| match event {
                egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } => Some(modifiers.shift),
                _ => None,
            })
            .unwrap_or(i.modifiers.shift)
    });
    // Release the native focus lock at either exit boundary, including
    // reverse navigation out of the bubble. Always reset a previous lock.
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused()
            && order.contains(&id)
        {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    // Keep the bubble native so Shift+Tab can resolve its
                    // preceding widget before this affordance is rendered.
                    tab: id != bubble_id
                        && hover_actions::next_focus(&order, Some(id), shift).is_some(),
                    ..Default::default()
                },
            );
        }
    });
    let tab_frame = ctx.cumulative_frame_nr();
    let handled_id = egui::Id::new("message-actions-tab-handled");
    let already_handled = ctx.data(|d| d.get_temp::<u64>(handled_id)) == Some(tab_frame);
    let route_from = if !shift && lost_focus {
        Some(bubble_id)
    } else {
        ctx.memory(|m| m.focused())
    };
    if let Some(next) = hover_actions::next_focus(&order, route_from, shift)
        && !already_handled
        && ctx.input_mut(|i| {
            i.consume_key(
                if shift {
                    egui::Modifiers::SHIFT
                } else {
                    egui::Modifiers::NONE
                },
                egui::Key::Tab,
            )
        })
    {
        ctx.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(next);
        });
        ctx.data_mut(|d| {
            d.insert_temp(handled_id, tab_frame);
            d.insert_temp(egui::Id::new("message-actions-keyboard-mode"), true);
        });
    }
    let keyboard = ctx.memory(|memory| {
        memory.has_focus(bubble_id.with("react-keyboard"))
            || (0_usize..6).any(|i| memory.has_focus(area_id.with(("emoji", i))))
            || (0_usize..3).any(|i| memory.has_focus(area_id.with(("action", i))))
    });
    let nav_id = egui::Id::new("message-actions-keyboard-mode");
    if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
        ctx.data_mut(|d| d.insert_temp(nav_id, true));
    }
    if ctx.input(|i| i.pointer.any_pressed()) {
        ctx.data_mut(|d| d.insert_temp(nav_id, false));
    }
    let keyboard_mode = ctx.data(|d| d.get_temp::<bool>(nav_id)).unwrap_or(false);
    (keyboard_mode, keyboard)
}
fn grid_hint(bar: &egui::Ui, rect: Rect, cell: usize, palette: Palette) {
    bar.painter().text(
        rect.left_top() + vec2(4., 3.),
        Align2::LEFT_TOP,
        super::hover_actions::GRID_KEYS[cell].1,
        theme::semibold(10.),
        palette.text,
    );
}
fn paint_hover_grid(ctx: &egui::Context, snapshot: &HoverSnapshot, actions: &mut Vec<Action>) {
    use super::hover_actions;
    let area_id = snapshot.area_id;
    let g = snapshot.geometry;
    let bounds = snapshot.bounds;
    let quick = &snapshot.quick;
    let can_reply = snapshot.can_reply;
    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .movable(false)
        .sense(Sense::hover())
        .fixed_pos(g.reactions.min)
        .show(ctx, |bar| {
            bar.set_clip_rect(bounds);
            bar.set_min_size(g.reactions.size());
            hover_actions::paint(
                bar.painter(),
                g,
                snapshot.palette.overlay,
                snapshot.palette.surface_active,
                snapshot.palette.outline,
            );
            for (index, emoji) in quick.iter().enumerate() {
                let rect = g.cell(index);
                let r = bar.interact(rect, area_id.with(("emoji", index)), Sense::click());
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        format!("{} {emoji}", snapshot.label.clone()),
                    )
                });
                theme::focus_outline(bar, r.id, rect, 8.0);
                if r.hovered() {
                    hover_actions::paint_hover(
                        bar.painter(),
                        rect,
                        snapshot.palette.surface_hover,
                        theme::readable_on(
                            snapshot.palette.surface_hover,
                            snapshot.palette.accent,
                            snapshot.palette.text,
                            3.0,
                        ),
                    );
                } else if snapshot.mine.as_deref() == Some(emoji.as_str()) {
                    bar.painter().circle_filled(
                        rect.center(),
                        16.0,
                        snapshot.palette.surface_hover,
                    );
                }
                let line = widgets::line(
                    bar,
                    emoji,
                    theme::regular(32.0),
                    snapshot.palette.text,
                    40.0,
                    1,
                );
                line.paint(
                    bar,
                    rect.center() - line.size() / 2.0,
                    snapshot.palette.text,
                );
                grid_hint(bar, rect, index, snapshot.palette);
                if r.clicked()
                    && let Some(action) = hover_action(snapshot, index)
                {
                    start_grid_feedback(ctx, snapshot, index);
                    actions.push(action);
                }
            }
        });
    let controls = [
        (g.reply, Icon::Reply, "Reply", can_reply),
        (
            g.star,
            Icon::Star,
            if snapshot.starred { "Unstar" } else { "Star" },
            snapshot.can_star,
        ),
        (g.cell(quick.len()), Icon::Smile, "React", true),
    ];
    for (index, (rect, icon, label, enabled)) in controls.into_iter().enumerate() {
        let label = crate::i18n::gettext(snapshot.locale, label);
        let control_id = match index {
            0 => area_id.with("reply"),
            1 => area_id.with("star"),
            _ => area_id.with("picker"),
        };
        egui::Area::new(control_id)
            .order(egui::Order::Foreground)
            .movable(false)
            .sense(Sense::hover())
            .fixed_pos(rect.min)
            .show(ctx, |bar| {
                bar.set_clip_rect(bounds);
                bar.set_min_size(rect.size());
                let r = bar.interact(
                    rect,
                    area_id.with(("action", index)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &label)
                });
                theme::focus_outline(bar, r.id, rect, 8.0);
                if r.hovered() && enabled {
                    hover_actions::paint_hover(
                        bar.painter(),
                        rect,
                        snapshot.palette.surface_hover,
                        theme::readable_on(
                            snapshot.palette.surface_hover,
                            snapshot.palette.accent,
                            snapshot.palette.text,
                            3.0,
                        ),
                    );
                }
                theme::paint_icon(
                    bar,
                    icon,
                    rect.shrink(7.0),
                    23.0,
                    if enabled {
                        snapshot.palette.text
                    } else {
                        snapshot.palette.dim
                    },
                );
                grid_hint(
                    bar,
                    rect,
                    match index {
                        0 => 7,
                        1 => 8,
                        _ => 6,
                    },
                    snapshot.palette,
                );
                // Off the bubbles and off the grid, not under the button
                // where egui would put it, over the next rows' text.
                if enabled_tooltip(&r) {
                    show_tooltip(
                        bar,
                        super::reply_threads::Tip {
                            widget: r.id,
                            layer: r.layer_id,
                            anchor: rect,
                            place: super::reply_threads::TipPlace::Beside {
                                keep_off: g.bounds(),
                                body: None,
                            },
                            viewport: bounds,
                            label: label.clone().into_owned(),
                            hint: None,
                            dim: snapshot.palette.secondary,
                        },
                        super::reply_threads::bubble_rects(ctx),
                    );
                }
                if r.clicked() && enabled {
                    let cell = match index {
                        0 => 7,
                        1 => 8,
                        _ => 6,
                    };
                    if let Some(action) = hover_action(snapshot, cell) {
                        actions.push(action);
                    }
                }
            });
    }
}
/// All toolbar actions stay bound to this one hovered message, even when
/// the foreground bar crosses the visual space of a neighbouring bubble.
fn grouped_hover_actions(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    bubble: &egui::Response,
    _actions: &mut Vec<Action>,
) -> bool {
    use super::hover_actions::{self, Geometry};
    // A context menu owns foreground input. Its Reply must not compete with
    // a still-held hover grid bound to the album row's first member.
    if !ui.is_enabled()
        || egui::Popup::is_any_open(ui.ctx())
        || view.selecting
        || ui.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift)
    {
        return false;
    }
    let existing = ui
        .ctx()
        .data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()));
    if ui.input(|i| i.pointer.any_down())
        && !existing.as_ref().is_some_and(|snapshot| {
            ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|pos| snapshot.geometry.bounds().contains(pos))
            })
        })
    {
        dismiss_hover_grid(ui.ctx());
        return false;
    }
    if let Some(mut snapshot) = existing {
        if snapshot.bubble_id == bubble.id && snapshot.from_thread == in_thread_pass() {
            let entry_id = snapshot.area_id.with("pointer-entry");
            let current_pointer = ui.input(|i| i.pointer.interact_pos());
            ui.ctx().data_mut(|d| {
                let mut entry = d
                    .get_temp::<hover_actions::EntryAnchor>(entry_id)
                    .unwrap_or_default();
                entry.update(bubble.rect, current_pointer);
                d.insert_temp(entry_id, entry);
            });
            // The fallback precedes the foreground Areas in native widget
            // registration. Do not register the grid again on its exit Tab,
            // or native focus loops into the first emoji instead of leaving.
            if snapshot.visited_grid
                && snapshot.last_focus == Some(bubble.id.with("react-keyboard"))
                && ui.input(|i| i.key_pressed(Key::Tab) && !i.modifiers.shift)
            {
                dismiss_hover_grid(ui.ctx());
                return false;
            }
            hover_grid_focus(
                ui.ctx(),
                bubble.id,
                bubble.lost_focus(),
                snapshot.can_reply,
                snapshot.can_star,
            );
            snapshot.bubble_rect = bubble.rect;
            if bubble.rect.intersects(ui.clip_rect()) {
                snapshot.frame = ui.ctx().cumulative_frame_nr();
            }
            ui.ctx()
                .data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot));
        }
        return true;
    }
    let quick = quick_reactions(message, view.reaction_emoji, view.pinned_reactions);
    // The bar has six quick choices plus the full picker. A custom
    // current reaction stays available in the full picker/context menu.
    let quick = &quick[..quick.len().min(QUICK_REACTIONS.len())];
    let bounds = ui
        .ctx()
        .data(|d| d.get_temp::<Rect>(egui::Id::new("message-actions-viewport")))
        .map_or(ui.clip_rect(), |viewport| {
            viewport.intersect(ui.clip_rect())
        })
        .shrink(2.0);
    let pointer = ui.input(|i| i.pointer.interact_pos());
    #[cfg(feature = "demo")]
    let pointer = if crate::demo::hover_actions_shot(&message.id) {
        Some(bubble.rect.center())
    } else {
        pointer
    };
    let keyboard_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::new("message-actions-keyboard-mode")))
        .unwrap_or(false)
        || ui.input(|i| i.key_pressed(egui::Key::Tab));
    let area_id = bubble.id.with("hover-actions");
    let entry_id = area_id.with("pointer-entry");
    let entry = ui.ctx().data_mut(|d| {
        let mut entry = d
            .get_temp::<hover_actions::EntryAnchor>(entry_id)
            .unwrap_or_default();
        entry.update(bubble.rect, pointer);
        d.insert_temp(entry_id, entry);
        entry
    });
    if let Some(g) =
        Geometry::beside_pointer(bubble.rect, bounds, quick.len() + 1, bubble.rect.center())
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(bubble.id.with("react-rect"), g.cell(quick.len())));
    }
    let anchor = if keyboard_open {
        hover_actions::opening_anchor(bubble.rect, None, true)
    } else if let Some(anchor) = entry.anchor() {
        anchor
    } else {
        return false;
    };
    let frame = ui.ctx().cumulative_frame_nr();
    let g = Geometry::beside_pointer(bubble.rect, bounds, quick.len() + 1, anchor);
    let Some(g) = g else {
        return false;
    };
    ui.ctx()
        .data_mut(|d| d.insert_temp(bubble.id.with("react-rect"), g.cell(quick.len())));
    let layers = [
        area_id,
        area_id.with("reply"),
        area_id.with("star"),
        area_id.with("picker"),
    ]
    .map(|id| egui::LayerId::new(egui::Order::Foreground, id));
    let over = pointer.is_some_and(|p| bubble.rect.intersect(bounds).contains(p));
    let uncovered = pointer.is_some_and(|p| {
        ui.ctx()
            .layer_id_at(p)
            .is_none_or(|id| id == bubble.layer_id || layers.contains(&id))
    });
    // Keep only the facing-edge corridor alive. It owns no
    // hit targets, so links/media in the bubble remain usable.

    let can_reply = view.chat.can_send()
        && !matches!(
            message.content,
            Content::Revoked | Content::PhoneOnly { .. }
        );
    let can_star = !matches!(message.content, Content::Revoked);
    let (keyboard_mode, keyboard) = if bubble.gained_focus() {
        (true, false)
    } else {
        hover_grid_focus(
            ui.ctx(),
            bubble.id,
            bubble.lost_focus(),
            can_reply,
            can_star,
        )
    };
    let scrolling = ui.input(|i| {
        i.smooth_scroll_delta.length_sq() > 0.0
            || i.raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
    });
    let now = ui.input(|i| i.time);
    let intent_id = area_id.with("open-intent");
    let (pointer_ready, intent_left) = ui.ctx().data_mut(|data| {
        let mut intent = data
            .get_temp::<hover_actions::OpenIntent>(intent_id)
            .unwrap_or_default();
        let ready = intent.update(entry.fresh(), over && uncovered && !scrolling, now);
        let remaining = intent.remaining(now);
        data.insert_temp(intent_id, intent);
        (ready, remaining)
    });
    if let Some(left) = intent_left {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left));
    }
    let active = hover_actions::show_grid(
        scrolling,
        pointer_ready,
        keyboard_mode && (bubble.has_focus() || keyboard),
    );
    if !active {
        return true;
    }
    let (open_chat, account) = ui.ctx().data(|d| {
        d.get_temp::<(Option<String>, String)>(egui::Id::new("hover-grid-scope"))
            .unwrap_or_default()
    });
    let snapshot = HoverSnapshot {
        area_id,
        open_chat,
        account,
        counts: Default::default(),
        bubble_id: bubble.id,
        chat: view.chat.clone(),
        message: message.clone(),
        geometry: g,
        bounds,
        bubble_rect: bubble.rect,
        tail: ui
            .ctx()
            .data(|d| d.get_temp::<Option<widgets::Side>>(bubble.id.with("tail")))
            .flatten(),
        tail_tip_y: ui
            .ctx()
            .data(|d| d.get_temp::<f32>(bubble.id.with("avatar-tail-y"))),
        palette: view.palette,
        locale: view.locale,
        quick: quick.iter().map(|emoji| (*emoji).to_owned()).collect(),
        mine: own_reaction(message).map(str::to_owned),
        starred: view.starred.is_some_and(|ids| ids.contains(&message.id)),
        can_reply,
        can_star,
        label: reaction_button_label(
            message.from_me,
            &(view.names_or)(&message.sender, message.sender_name.as_deref()),
        ),
        from_thread: in_thread_pass(),
        frame,
        pointer,
        transit_origin: pointer
            .filter(|p| bubble.rect.contains(*p))
            .unwrap_or(anchor),
        exit: super::hover_actions::ExitGrace::default(),
        last_focus: ui.memory(|m| m.focused()),
        visited_grid: false,
    };
    ui.ctx()
        .data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot.clone()));

    true
}

/// Draws a Smile control beside a hovered message and opens the existing picker.
fn reaction_affordance(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    bubble: &egui::Response,
    actions: &mut Vec<Action>,
) {
    if matches!(message.content, Content::Call { .. }) {
        return;
    }
    grouped_hover_actions(ui, view, message, bubble, actions);
    {
        // Labelled keyboard-only fallback, never a side pointer control.
        // It also retains visible keyboard focus when the grid cannot fit.
        let r = ui.interact(
            bubble.rect,
            bubble.id.with("react-keyboard"),
            Sense::focusable_noninteractive(),
        );
        theme::focus_outline(ui, r.id, bubble.rect, 8.0);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                reaction_button_label(
                    message.from_me,
                    &(view.names_or)(&message.sender, message.sender_name.as_deref()),
                ),
            )
        });
        if r.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
        {
            actions.push(open_reaction_picker_action(&view.chat.id, &message.id));
        }
    }
}

/// Where a message sits in its sender's run: whether it names the sender,
/// shows their picture, and carries the bubble's tail.
#[derive(Clone, Copy)]
struct RunPlace {
    sender_hue: Option<f32>,
    show_timestamp: bool,
    show_sender: bool,
    show_avatar: bool,
    tailed: bool,
    overlap_previous: Option<egui::Id>,
}

/// Draws a message row and returns its bubble response for scrolling.
fn bubble(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    album: Option<&[Message]>,
    place: RunPlace,
    actions: &mut Vec<Action>,
) -> Option<egui::Response> {
    let RunPlace {
        sender_hue,
        show_timestamp,
        show_sender,
        show_avatar,
        tailed,
        overlap_previous,
    } = place;
    let footer_right = view.footer_right.unwrap_or(ui.max_rect().right());
    let view = &View {
        show_timestamp,
        sender_hue,
        hide_grouped_status: !show_timestamp,
        footer_right: Some(footer_right),
        ..*view
    };
    let own = message.from_me;
    let with_avatar = !own && shows_sender_pictures(view.chat);
    let carousel = matches!(&message.content, Content::Interactive { card: Some(card), .. } if !card.carousel.is_empty());
    let share = if carousel {
        0.95
    } else if view.palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_WIDTH_SHARE
    } else {
        WHATSAPP_WIDTH_SHARE
    };
    // The footer is below the group, so it no longer steals bubble width.
    note_picture_pane(ui.ctx(), ui.available_width());
    let max_width = ((ui.available_width() * share).min(if carousel { 920.0 } else { 560.0 })
        - if with_avatar {
            SENDER_AVATAR + 8.0
        } else {
            0.0
        })
    .max(0.0);
    // Register the empty strip beside the bubble from its previous rect, before
    // the row, so the avatar, the bubble, and the reactions win clicks, and the
    // text wins drags. A drag that starts here, off the text, sweeps messages
    // into a selection (#246).
    let id = bubble_id(&view.chat.id, &message.id);
    let previous = ui.ctx().data(|data| data.get_temp::<Rect>(id.with("rect")));
    let paint_pass = ui.ctx().cumulative_pass_nr();
    let previous_cover = overlap_previous
        .filter(|_| !view.selecting)
        .and_then(|previous| {
            ui.ctx().data(|data| {
                (data.get_temp::<u64>(previous.with("paint-pass")) == Some(paint_pass))
                    .then(|| data.get_temp::<Rect>(previous.with("rect")))
                    .flatten()
            })
        });
    if let Some(rect) = previous {
        let rect = rect.with_min_y(
            previous_cover.map_or(rect.top(), |previous| previous.bottom().max(rect.top())),
        );
        let strip = Rect::from_x_y_ranges(ui.max_rect().x_range(), rect.y_range());
        let strip = ui.interact(strip, id.with("row"), Sense::click_and_drag());
        if strip.clicked() {
            actions.push(Action::FocusComposer);
        }
        if strip.drag_started() {
            actions.push(Action::SweepMessages {
                anchor: message.id.clone(),
                to: message.id.clone(),
            });
        }
        reply_on_double_click(&strip, message, actions);
    }
    let overlap = overlap_previous.filter(|_| !view.selecting).and_then(|id| {
        ui.ctx().data(|data| {
            if data.get_temp::<u64>(id.with("paint-pass")) != Some(paint_pass) {
                return None;
            }
            // Only a painted older bubble is overlapped.
            data.get_temp::<egui::Shape>(id.with("backdrop-shape"))
                .and_then(|_| data.get_temp::<Rect>(id.with("rect")))
        })
    });
    let view = &View {
        covered: overlap,
        ..*view
    };
    if overlap.is_some() {
        ui.add_space(-STREAK_OVERLAP - ui.spacing().item_spacing.y);
    }
    // Reserve the chain slot before layout, not on hover, so neighbouring
    // messages and their media cannot be covered and hover never reflows.
    if !in_thread_pass() && album.is_none() && message.quoted.is_some() {
        ui.add_space(super::reply_tail::SLOT_HEIGHT);
    }
    let mut response = None;
    let mut area = ui.available_rect_before_wrap();
    // Tails are part of the painted bounds, including beside a linked chip.
    area.max.x = area.max.x.min(footer_right);
    // Chain targets live above the body, not in a reply-only horizontal gutter.
    let tail_room = widgets::TAIL_WIDTH;
    area.min.x += tail_room;
    area.max.x -= tail_room;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(Layout::top_down(if own { Align::Max } else { Align::Min })),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if with_avatar {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (space, _) =
                        ui.allocate_exact_size(Vec2::splat(SENDER_AVATAR), Sense::hover());
                    let mouth_tail = (show_avatar
                        && view.palette.bubbles != theme::BubbleStyle::Messages)
                        .then(|| widgets::avatar_tail_tip_y(space));
                    ui.ctx().data_mut(|d| {
                        d.remove::<f32>(id.with("avatar-tail-y"));
                        if let Some(y) = mouth_tail {
                            d.insert_temp(id.with("avatar-tail-y"), y);
                        }
                    });
                    // Keep bubble content vertically laid out inside the row.
                    ui.vertical(|ui| {
                        response = Some(bubble_frame(
                            ui,
                            view,
                            message,
                            album,
                            show_sender,
                            tailed,
                            max_width,
                            actions,
                        ));
                    });
                    if !show_avatar {
                        return;
                    }
                    // Messages puts the avatar beside the run's last message,
                    // level with its bottom; WhatsApp beside the first, at
                    // its top.
                    let rect = match &response {
                        Some(bubble) if view.palette.bubbles == theme::BubbleStyle::Messages => {
                            Rect::from_min_size(
                                pos2(
                                    space.left(),
                                    (bubble.rect.bottom() - SENDER_AVATAR).max(space.top()),
                                ),
                                Vec2::splat(SENDER_AVATAR),
                            )
                        }
                        _ => space,
                    };
                    let avatar = ui.interact(rect, id.with("avatar"), Sense::CLICK);
                    theme::focus_outline(ui, avatar.id, rect, SENDER_AVATAR / 2.0);
                    if avatar
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(Action::OpenInfo(message.sender.clone()));
                    }
                    if ui.is_rect_visible(rect) {
                        let name = (view.names_or)(&message.sender, message.sender_name.as_deref());
                        widgets::paint_avatar(
                            ui,
                            &view.palette,
                            rect,
                            name.trim_start_matches('~'),
                            &message.sender,
                            view.avatars
                                .get(&message.sender)
                                .and_then(|picture| picture.as_deref()),
                        );
                    }
                });
            } else {
                response = Some(bubble_frame(
                    ui,
                    view,
                    message,
                    album,
                    show_sender,
                    tailed,
                    max_width,
                    actions,
                ));
            }
            // This newer bubble lies over the older one's lower edge. The
            // older row reads this next pass, so its secondary-click area
            // stops where this bubble starts.
            if let Some(previous) = overlap_previous.filter(|_| overlap.is_some())
                && let Some(covering) = ui.ctx().data(|d| d.get_temp::<Rect>(id.with("rect")))
            {
                if let Some(older) = overlap {
                    join_older_bubble(ui, previous, older, covering, own);
                }
                // The older bubble's hover outline is cut where this one
                // lies over it, this frame.
                let ctx = ui.ctx();
                let tail = ctx
                    .data(|d| d.get_temp::<Option<widgets::Side>>(id.with("tail")))
                    .flatten();
                let tip = ctx.data(|d| d.get_temp::<f32>(id.with("avatar-tail-y")));
                let silhouette = widgets::bubble_outline_points(
                    &view.palette,
                    covering.expand(HOVER_OUTLINE_HALF_WIDTH),
                    tail,
                    tip,
                );
                let frame = ctx.cumulative_frame_nr();
                ctx.data_mut(|d| {
                    d.insert_temp(previous.with("covered-by"), covering);
                    d.insert_temp(previous.with("covered-by-shape"), (frame, silhouette));
                });
            }
            // A source that lost its handle forgets its stub. The thread
            // pane's pass leaves the chat's own handle alone.
            for member in album.unwrap_or(std::slice::from_ref(message)) {
                if !in_thread_pass()
                    && (!super::reply_threads::has_replies(ui.ctx(), member)
                        || view.selecting
                        || matches!(member.content, Content::Revoked))
                {
                    ui.ctx().data_mut(|d| {
                        d.remove::<Rect>(bubble_id(&member.chat, &member.id).with("source-stub"))
                    });
                }
            }
            // Every reaction belongs to its own message. Flow pills and the
            // timestamp together, wrapping rather than covering either one.
            let members = album.unwrap_or(std::slice::from_ref(message));
            for member in members {
                ui.ctx().data_mut(|d| {
                    d.remove::<Rect>(bubble_id(&member.chat, &member.id).with("open-thread-rect"))
                });
            }
            if let Some(body) = &response {
                let last = members.last().unwrap_or(message);
                let starred = view.starred.is_some_and(|ids| ids.contains(&last.id));
                let pinned = view.pins.is_some_and(|ids| ids.contains(&last.id));
                let saved = view.saved.is_some_and(|ids| ids.contains(&last.id));
                let status = shown_delivery(view, last);
                let visible_status = last.from_me
                    && !matches!(status, Delivery::None | Delivery::Unknown)
                    && (!view.hide_grouped_status || not_sent(last));
                let metadata = view.show_timestamp
                    || visible_status
                    || starred
                    || pinned
                    || saved
                    || last.edited;
                let reacted = members.iter().any(|row| !row.reactions.is_empty());
                // Set when the footer shares the reaction row instead of
                // taking a line below it (#527): incoming messages only, and
                // only when the row leaves the footer room beside the chips.
                let mut footer_beside: Option<Rect> = None;
                if reacted {
                    let total = members
                        .iter()
                        .filter(|row| !row.reactions.is_empty())
                        .map(|row| reaction_row_width(ui, view, row))
                        .reduce(|total, width| total + GIVEN_REACTION_GAP + width)
                        .unwrap_or(0.0);
                    let width = total
                        .min((body.rect.right() - GIVEN_REACTION_INSET - area.left()).max(1.0));
                    // Chips attach to the bubble's bottom-right edge, tucked
                    // GIVEN_REACTION_TUCK into it; the frame grew the same
                    // extra bottom padding, so only empty margin is overlapped.
                    // The row runs left to right from an edge inset by
                    // GIVEN_REACTION_INSET from the border, so the last chip
                    // and its outside-stroked ring stay clear of the corner. The child
                    // inherits the parent's clip rect, so the ring is never
                    // clipped by the overlay itself.
                    let edge = body.rect.right() - GIVEN_REACTION_INSET;
                    let overlay = Rect::from_min_max(
                        pos2(edge - width, body.rect.bottom() - GIVEN_REACTION_TUCK),
                        pos2(edge + GIVEN_REACTION_RING, area.bottom()),
                    );
                    // Reserve the wrapped block's measured overhang below the
                    // body. A scope would also advance its unrelated cursor
                    // origin; a detached child lets us account for exact height.
                    let mut reaction_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(overlay)
                            .layout(Layout::left_to_right(Align::Min).with_main_wrap(true)),
                    );
                    reaction_ui.spacing_mut().item_spacing =
                        vec2(GIVEN_REACTION_GAP, GIVEN_REACTION_GAP);
                    for member in members.iter().filter(|row| !row.reactions.is_empty()) {
                        reactions(&mut reaction_ui, view, member, Some(body.rect), actions);
                    }
                    // A received message's footer joins the reaction row when
                    // the row leaves it room left of the first chip (#527):
                    // it keeps the clock off a line of its
                    // own. Sent messages keep their right-aligned footer below.
                    if metadata && !own && !time_over_picture(last) {
                        let left = if with_avatar {
                            area.left() + SENDER_AVATAR + 8.0
                        } else {
                            body.rect.left()
                        };
                        let mut width = footer_width(
                            ui,
                            view.locale,
                            last,
                            Some(view.chat),
                            starred,
                            pinned,
                            saved,
                        );
                        if !view.show_timestamp {
                            width -= clock_width(ui, view.locale, last);
                        }
                        let width = width.max(1.0);
                        let chip = members.iter().find_map(|row| {
                            row.reactions.first().and_then(|reaction| {
                                ui.ctx().data(|d| {
                                    d.get_temp::<Rect>(
                                        bubble_id(&row.chat, &row.id)
                                            .with(("reaction", &reaction.emoji)),
                                    )
                                })
                            })
                        });
                        if let Some(chip) = chip
                            && overlay.left() - left >= width + REACTION_FOOTER_GAP
                        {
                            footer_beside = Some(Rect::from_center_size(
                                pos2(left + width / 2.0, chip.center().y),
                                vec2(width, 15.0),
                            ));
                        }
                    }
                    // Wrapped rows still occupy space below the body. Both the
                    // footer and next bubble must follow the whole reaction block,
                    // including the bottom row's outside-stroked ring.
                    let overhang = (reaction_ui.min_rect().bottom() + GIVEN_REACTION_RING
                        - ui.cursor().top())
                    .max(0.0);
                    if overhang > 0.0 {
                        ui.add_space(overhang);
                    }
                }
                if let Some(slot) = footer_beside.filter(|_| metadata) {
                    let mut slot_ui = ui.new_child(egui::UiBuilder::new().max_rect(slot));
                    footer(
                        &mut slot_ui,
                        view,
                        last,
                        Some(slot),
                        starred,
                        pinned,
                        saved,
                        actions,
                    );
                } else if metadata {
                    ui.add_space(3.0);
                    let left = if with_avatar {
                        area.left() + SENDER_AVATAR + 8.0
                    } else {
                        body.rect.left()
                    };
                    let mut metadata_width = footer_width(
                        ui,
                        view.locale,
                        last,
                        Some(view.chat),
                        starred,
                        pinned,
                        saved,
                    ) + scheduled_mark_width(view, last);
                    if !view.show_timestamp {
                        metadata_width -= clock_width(ui, view.locale, last);
                    }
                    if last.from_me && !visible_status {
                        metadata_width -= 19.0;
                    }
                    let total = metadata_width.max(1.0) + 5.0;
                    let start = if own {
                        (body.rect.right() - total).max(area.left())
                    } else {
                        left
                    };
                    let footer_area = Rect::from_min_max(pos2(start, ui.cursor().top()), area.max);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_area), |ui| {
                        let mut draw = |ui: &mut egui::Ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if metadata {
                                let mut width = footer_width(
                                    ui,
                                    view.locale,
                                    last,
                                    Some(view.chat),
                                    starred,
                                    pinned,
                                    saved,
                                ) + scheduled_mark_width(view, last);
                                if !view.show_timestamp {
                                    width -= clock_width(ui, view.locale, last);
                                }
                                if last.from_me && !visible_status {
                                    width -= 19.0;
                                }
                                let (time_slot, _) = ui.allocate_exact_size(
                                    vec2(width.max(1.0), 15.0),
                                    Sense::hover(),
                                );
                                footer(
                                    ui,
                                    view,
                                    last,
                                    Some(time_slot),
                                    starred,
                                    pinned,
                                    saved,
                                    actions,
                                );
                            } else {
                                ui.ctx().data_mut(|data| {
                                    data.remove::<Rect>(footer_id(&last.chat, &last.id))
                                });
                            }
                        };
                        if reacted {
                            ui.horizontal_wrapped(draw);
                        } else {
                            draw(ui);
                        }
                    });
                } else {
                    ui.ctx()
                        .data_mut(|data| data.remove::<Rect>(footer_id(&last.chat, &last.id)));
                }
            }
            // A source's handle is the stub beside it, so nothing is kept
            // free under it and a run of messages stays together (issue 3
            // on #709). Albums add theirs per tile in album_content.
            if album.is_none()
                && !in_thread_pass()
                && !view.selecting
                && !matches!(message.content, Content::Revoked)
                && super::reply_threads::has_replies(ui.ctx(), message)
                && let Some(body) = &response
            {
                source_reply_chip(ui, view, message, body.rect);
            }
            if let Some(body) = &response {
                let mut painted = body.clone();
                painted.rect = ui
                    .ctx()
                    .data(|d| {
                        d.get_temp::<Rect>(
                            bubble_id(&message.chat, &message.id).with("painted-rect"),
                        )
                    })
                    .unwrap_or(body.rect);
                // Albums retain their ordinary single-row navigation and accessibility.
                // Each member keeps its exact message identity for thread entry/jumps.
                if let Some(items) = album {
                    for item in items {
                        super::reply_threads::row(
                            ui,
                            item,
                            &painted,
                            view.palette.accent,
                            view.locale,
                        );
                    }
                } else {
                    super::reply_threads::row(
                        ui,
                        message,
                        &painted,
                        view.palette.accent,
                        view.locale,
                    );
                }
            }
        },
    );
    response
}

/// Clamps message-selection drags to the view while the pointer is outside it.
/// This keeps a row under the pointer during edge scrolling. The input hook
/// adjusts positions before egui processes them, using the previous frame's
/// view rectangle.
pub struct SelectionLeash {
    pub view: std::sync::Arc<std::sync::Mutex<Option<Rect>>>,
    holding: bool,
}

impl SelectionLeash {
    pub fn new(view: std::sync::Arc<std::sync::Mutex<Option<Rect>>>) -> Self {
        Self {
            view,
            holding: false,
        }
    }
}

impl egui::plugin::Plugin for SelectionLeash {
    fn debug_name(&self) -> &'static str {
        "solmu-selection-leash"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let Some(view) = *self.view.lock().unwrap_or_else(|p| p.into_inner()) else {
            self.holding = false;
            return;
        };
        // The chat list's resize handle reaches into the view from its left
        // edge, as the scroll bar does on the right. Leashing a drag of the
        // handle pinned the pointer, and the list's edge, just inside the
        // view: stuck at its widest, or growing while dragged left (#239).
        let handle = ctx.global_style().interaction.resize_grab_radius_side;
        let inside = |pos: &egui::Pos2| {
            view.contains(*pos) && pos.x >= view.left() + handle && pos.x < view.right() - 16.0
        };
        let mut gone = Vec::new();
        for (index, event) in input.events.iter_mut().enumerate() {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        self.holding = inside(pos);
                    } else {
                        if self.holding && !view.contains(*pos) {
                            *pos = clamp_into(*pos, view);
                        }
                        self.holding = false;
                    }
                }
                egui::Event::PointerMoved(pos) if self.holding && !view.contains(*pos) => {
                    *pos = clamp_into(*pos, view);
                }
                // Ignore PointerGone during a drag so selection continues.
                egui::Event::PointerGone if self.holding => gone.push(index),
                _ => {}
            }
        }
        for index in gone.into_iter().rev() {
            input.events.remove(index);
        }
    }
}

fn clamp_into(pos: egui::Pos2, view: Rect) -> egui::Pos2 {
    egui::pos2(
        pos.x.clamp(view.left() + 2.0, view.right() - 18.0),
        pos.y.clamp(view.top() + 2.0, view.bottom() - 2.0),
    )
}

/// Builds the transcript row used when copying across messages.
fn transcript_row(
    view: &View<'_>,
    message: &Message,
    body: String,
    placements: Vec<String>,
) -> crate::transcript::Row {
    message_copy_row(message, body, placements, view.names_or, view.mention_names)
}

/// Copies whole selected messages, including rows outside the viewport, in
/// conversation order rather than the order in which they were selected.
pub(super) fn selected_text(app: &App) -> Option<String> {
    let (chat, selected) = app.selection.as_ref()?;
    if app.open_chat.as_ref() != Some(chat) {
        return None;
    }
    let conversation = app.conversations.get(chat)?;
    let selected: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let lines: Vec<String> = conversation
        .messages
        .iter()
        .filter(|message| selected.contains(message.id.as_str()))
        .map(|message| {
            let text = match &message.content {
                Content::Text { text, .. } | Content::Interactive { text, .. } => text.as_str(),
                Content::Image { caption, .. }
                | Content::Video { caption, .. }
                | Content::Document { caption, .. }
                | Content::StickerPack { caption, .. } => caption.as_deref().unwrap_or_default(),
                _ => "",
            };
            let mentions: Vec<markup::Mention> = message
                .mentions
                .iter()
                .map(|mention| markup::Mention {
                    user: mention.user.clone(),
                    name: mention_names(&mention.id),
                })
                .collect();
            let body = markup::plain(text, &mentions);
            let mut row = message_copy_row(message, body, Vec::new(), &names_or, &mention_names);
            // Content without a transcript marker still needs a useful label.
            if row.body.is_empty() && row.marker.is_none() {
                row.body = message.content.full_summary();
            }
            row.line(&row.body)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Builds shared transcript metadata for drawn text and whole-message exports.
fn message_copy_row(
    message: &Message,
    body: String,
    placements: Vec<String>,
    names_or: &dyn Fn(&str, Option<&str>) -> String,
    mention_names: &dyn Fn(&str) -> String,
) -> crate::transcript::Row {
    let who = if message.from_me {
        mention_names(&message.sender)
    } else {
        names_or(&message.sender, message.sender_name.as_deref())
    };
    let marker = match &message.content {
        Content::Image { .. } => Some("[photo]".to_owned()),
        Content::Video { gif: true, .. } => Some("[GIF]".to_owned()),
        Content::Video { .. } => Some("[video]".to_owned()),
        Content::Audio {
            voice_note: true,
            seconds,
            ..
        } => Some(match seconds {
            Some(seconds) => format!("[voice message, {}]", crate::util::duration(*seconds)),
            None => "[voice message]".to_owned(),
        }),
        Content::Audio { .. } => Some("[audio]".to_owned()),
        Content::Document { file_name, .. } => Some(format!("[document: {file_name}]")),
        Content::Sticker { .. } => Some("[sticker]".to_owned()),
        Content::Location { .. } => Some("[location]".to_owned()),
        Content::LiveLocation { ended, .. } => Some(
            if *ended {
                "[live location ended]"
            } else {
                "[live location]"
            }
            .to_owned(),
        ),
        Content::Contact { display_name, .. } => Some(format!("[contact: {display_name}]")),
        Content::StickerPack { name, .. } => Some(format!("[sticker pack: {name}]")),
        Content::Poll { question, .. } => Some(format!("[poll: {question}]")),
        Content::Interactive {
            card: Some(card), ..
        } if card.image.is_some() || card.carousel.iter().any(|card| card.image.is_some()) => {
            Some("[photo]".to_owned())
        }
        _ => None,
    };
    let reactions = if message.reactions.is_empty() {
        String::new()
    } else {
        let listed: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| format!("{} {}", reaction.emoji, names_or(&reaction.sender, None)))
            .collect();
        format!(" ({})", listed.join(", "))
    };
    let quote = message.quoted.as_ref().map(|quoted| {
        let name = quoted
            .sender_name
            .clone()
            .unwrap_or_else(|| names_or(&quoted.sender, None));
        let mentions: Vec<markup::Mention> = quoted
            .mentions
            .iter()
            .map(|mention| markup::Mention {
                user: mention.user.clone(),
                name: mention_names(&mention.id),
            })
            .collect();
        let summary = markup::plain(&quoted.summary, &mentions);
        let short: String = summary.chars().take(48).collect();
        let cut = if summary.chars().count() > 48 {
            "…"
        } else {
            ""
        };
        format!("(replying to {name}: \"{short}{cut}\")")
    });
    crate::transcript::Row {
        header: format!("[{}] {}: ", crate::util::copy_stamp(message.timestamp), who),
        body,
        placements,
        marker,
        reactions,
        quote,
        ..Default::default()
    }
}

/// Selection-scroll distance based on pointer proximity to the view edge.
pub fn edge_scroll(pointer: f32, top: f32, bottom: f32) -> f32 {
    const EDGE: f32 = 36.0;
    const PACE: f32 = 0.3;
    if pointer < top + EDGE {
        -(top + EDGE - pointer).min(EDGE * 1.5) * PACE
    } else if pointer > bottom - EDGE {
        (pointer - (bottom - EDGE)).min(EDGE * 1.5) * PACE
    } else {
        0.0
    }
}

/// Starts a reply when the response was double-clicked, as the menu's "Reply".
fn reply_on_double_click(response: &egui::Response, message: &Message, actions: &mut Vec<Action>) {
    if response.double_clicked()
        && !matches!(message.content, Content::Revoked | Content::Call { .. })
    {
        actions.push(Action::Reply(message.id.clone()));
    }
}

/// What an album row holds, in words: its photos and videos counted, then
/// the captions drawn under them.
fn album_label(view: &View<'_>, members: &[Message]) -> String {
    let videos = members
        .iter()
        .filter(|member| matches!(member.content, Content::Video { .. }))
        .count() as u32;
    let photos = members.len() as u32 - videos;
    let captions: Vec<String> = members
        .iter()
        .filter_map(|member| match &member.content {
            Content::Image { caption, .. } | Content::Video { caption, .. } => caption
                .as_ref()
                .map(|caption| markup::plain(caption, &mentions_of(view, member))),
            _ => None,
        })
        .collect();
    crate::a11y::album_description(view.locale, photos, videos, &captions)
}

/// The id salt of a message row's scope; the scope `Ui`'s unique id is the
/// row's accessibility node.
pub fn message_row_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::new(("message-row", chat, message))
}

/// The open chat's message list: its one Tab stop and its ListBox node.
pub fn messages_list_id(chat: &str) -> egui::Id {
    egui::Id::new(("messages-list", chat))
}

// Render-instance salt for bubble widget ids: the open thread's modal
// redraws a visible bubble on a second layer, and egui rejects the same
// id registered twice across layers, so that pass salts every id it
// makes. None is the conversation itself; tests keep reading those ids.
thread_local! {
    static BUBBLE_NS: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// Run `f` with every bubble id salted (see `BUBBLE_NS`).
pub fn with_bubble_ns<R>(ns: &'static str, f: impl FnOnce() -> R) -> R {
    struct Reset(Option<&'static str>);
    impl Drop for Reset {
        fn drop(&mut self) {
            BUBBLE_NS.with(|ns| ns.set(self.0));
        }
    }
    let previous = BUBBLE_NS.with(|cell| cell.replace(Some(ns)));
    let _reset = Reset(previous);
    f()
}

/// The salt the open thread's second rendering pass uses for its bubble
/// ids (see `BUBBLE_NS`).
pub const THREAD_BUBBLE_NS: &str = "thread";

/// True while the thread's salted rendering pass runs (see `BUBBLE_NS`):
/// anchors the pass stores live under the salted bubble id, not the
/// transcript's, and actions need to know which ones to read.
pub fn in_thread_pass() -> bool {
    BUBBLE_NS.with(|ns| ns.get() == Some(THREAD_BUBBLE_NS))
}

/// Exactly one rendering pass claims the reaction picker's target: the
/// thread's salted pass when the picker opened there, the transcript
/// otherwise. Both passes render the target's bubble, and a double claim
/// leaves the dimmed background list acting as the picker's owner.
fn claims_reaction(from_thread: bool, thread_pass: bool) -> bool {
    from_thread == thread_pass
}

/// The bubble id under the thread's salt: app-level actions apply outside
/// any render pass, where no salt is set, so both variants are named.
pub fn thread_bubble_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::new(("bubble", THREAD_BUBBLE_NS, chat, message))
}

pub fn bubble_id(chat: &str, message: &str) -> egui::Id {
    BUBBLE_NS.with(|ns| match ns.get() {
        Some(ns) => egui::Id::new(("bubble", ns, chat, message)),
        None => egui::Id::new(("bubble", chat, message)),
    })
}

/// Where a voice message's speed chip was drawn, for interaction tests.
pub fn speed_chip_id(chat: &str, message: &str) -> egui::Id {
    egui::Id::new(("speed-chip", chat, message))
}

/// Where a speed choice in a voice message's menu was drawn, for
/// interaction tests.
pub fn speed_button_id(chat: &str, message: &str, speed: f32) -> egui::Id {
    egui::Id::new(("speed", chat, message, speed.to_bits()))
}

/// The speed chip's colours. In a bubble they come from the player's
/// contrast colours; the message menu keeps its accent tint on the menu
/// surface.
struct SpeedPill {
    rest: Color32,
    rest_hover: Color32,
    active: Color32,
    active_hover: Color32,
    label: Color32,
    label_active: Color32,
}

impl SpeedPill {
    /// The chip inside a bubble's player: the player colour when active,
    /// the quiet track colour at rest.
    fn player(colours: &theme::PlayerColours) -> Self {
        Self {
            rest: colours.quiet,
            rest_hover: theme::blend(colours.quiet, colours.player, 0.25),
            active: colours.player,
            active_hover: theme::blend(colours.player, colours.on_player, 0.15),
            label: colours.on_quiet,
            label_active: colours.on_player,
        }
    }

    /// The chip in the message menu, on the menu's own surface.
    fn menu(palette: &Palette) -> Self {
        Self {
            rest: palette.surface_hover,
            rest_hover: palette.surface_active,
            active: palette.accent.gamma_multiply(0.30),
            active_hover: palette.accent.gamma_multiply(0.42),
            label: palette.secondary,
            label_active: palette.accent,
        }
    }
}

/// Draws a playback speed pill labelled with `speed`, highlighted when
/// `active` and faded while that speed is still `preparing`.
fn speed_pill(
    ui: &mut egui::Ui,
    view: &View<'_>,
    size: Vec2,
    speed: f32,
    active: bool,
    preparing: bool,
    colours: &SpeedPill,
) -> egui::Response {
    let label = crate::audio::speed_label(speed);
    // A literal msgid per speed: the menu tests match exact pot entries.
    let a11y = match label.as_str() {
        "1x" => crate::i18n::gettext(view.locale, "Playback speed 1x"),
        "1.25x" => crate::i18n::gettext(view.locale, "Playback speed 1.25x"),
        "1.5x" => crate::i18n::gettext(view.locale, "Playback speed 1.5x"),
        "1.75x" => crate::i18n::gettext(view.locale, "Playback speed 1.75x"),
        _ => crate::i18n::gettext(view.locale, "Playback speed 2x"),
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            active,
            a11y.to_string(),
        )
    });
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, rect.height() / 2.0);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let fill = match (active, hovered) {
            (true, true) => colours.active_hover,
            (true, false) => colours.active,
            (false, true) => colours.rest_hover,
            (false, false) => colours.rest,
        };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        let colour = if active {
            colours.label_active
        } else {
            colours.label
        };
        let colour = if preparing {
            colour.gamma_multiply(0.5)
        } else {
            colour
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label, theme::medium(11.0), colour);
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, colour);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The message menu's row of every playback speed for a playable voice
/// message, so 1.25x and 1.75x are reachable without cycling.
/// Choosing `speed` for a voice message of `chat`: a chat with its own speed
/// changes that, and any other changes the speed in Settings.
fn speed_action(chat: &Chat, speed: f32) -> Action {
    if chat.voice_speed.is_some() {
        Action::SetChatVoiceSpeed {
            chat: chat.id.clone(),
            speed: Some(speed),
        }
    } else {
        Action::SetVoiceSpeed(speed)
    }
}

fn speed_menu_row(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    actions: &mut Vec<Action>,
) {
    let speed = view.voice_speed;
    let preparing = view.player.preparing_speed(&message.id);
    widgets::menu_separator(ui, &view.palette);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(6.0);
            for option in crate::audio::SPEEDS {
                let selected = option == speed;
                let response = speed_pill(
                    ui,
                    view,
                    vec2(44.0, 24.0),
                    option,
                    selected,
                    preparing && selected,
                    &SpeedPill::menu(&view.palette),
                );
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        speed_button_id(&view.chat.id, &message.id, option),
                        response.rect,
                    );
                });
                if response.clicked() {
                    actions.push(speed_action(view.chat, option));
                    ui.close();
                }
            }
        },
    );
}

/// Whether `message` draws without a bubble around it: stickers, round video
/// messages, carousels, and in the Messages style a lone picture.
fn bubbleless(palette: &Palette, message: &Message) -> bool {
    matches!(
        &message.content,
        Content::Sticker { .. } | Content::Video { note: true, .. }
    ) || matches!(&message.content, Content::Interactive { card: Some(card), .. } if !card.carousel.is_empty())
        || free_emoji(message)
        || bare_picture(palette, message)
}

/// Up to three emoji alone drop the bubble like a sticker, enlarged by
/// markup's emoji scale. A quote, a link preview, the forwarded label or
/// mixed text keeps it.
fn free_emoji(message: &Message) -> bool {
    message.quoted.is_none()
        && !message.forwarded
        && matches!(
            &message.content,
            Content::Text { text, preview: None }
                if crate::emoji::only_emoji(text).is_some_and(|count| count <= 3)
        )
}

/// Whether `messages[index]` ends its run: the next message is from the other
/// side, another sender, or another day.
fn last_of_run(messages: &[Message], index: usize) -> bool {
    let message = &messages[index];
    messages.get(index + 1).is_none_or(|next| {
        !same_run(message, next)
            || crate::util::day_key(message.timestamp) != crate::util::day_key(next.timestamp)
    })
}

/// Whether `messages[index]` is the last bubble of its run, which Messages
/// tails: messages drawn without one after it, a lone photo or a sticker,
/// leave the tail to it.
/// The items of the open chat's header More menu. Its own function so a test
/// can paint it without the header around it.
pub(crate) fn header_menu_items(app: &mut App, ui: &mut egui::Ui, chat: &Chat, palette: &Palette) {
    let info_label = crate::i18n::gettext(app.locale, "Info");
    let info_hint = super::keys::hint("info-sidebar");
    let select_messages_label = crate::i18n::gettext(app.locale, "Select messages");
    let favorite_label = if chat.favorite {
        crate::i18n::gettext(app.locale, "Remove from favorites")
    } else {
        crate::i18n::gettext(app.locale, "Add to favorites")
    };
    let archive_label = if chat.archived {
        crate::i18n::gettext(app.locale, "Unarchive")
    } else {
        crate::i18n::gettext(app.locale, "Archive")
    };
    let clear_label = crate::i18n::gettext(app.locale, "Clear chat");
    let leave_label = if chat.is_channel() {
        crate::i18n::gettext(app.locale, "Leave channel")
    } else {
        crate::i18n::gettext(app.locale, "Leave group")
    };
    let copy_number_label = crate::i18n::gettext(app.locale, "Copy number");
    let close_label = crate::i18n::gettext(app.locale, "Close chat");
    let archive_hint = super::keys::hint("archive");
    let close_hint = cfg!(target_os = "macos").then(|| super::keys::label("Control+W"));
    // A linked chat's header shows this menu for its open chat. Its
    // timeline has no message selection, and its chats are Beeper chats,
    // which cannot be cleared (the chat list does not offer it either).
    let linked = super::merged::person_for_view(app, chat).is_some();
    if widgets::menu_item_hinted(
        ui,
        palette,
        Some(Icon::Info),
        info_label.as_ref(),
        true,
        info_hint.as_deref(),
    ) {
        app.actions.push(Action::OpenInfo(chat.id.clone()));
    }
    if !linked
        && widgets::menu_item(
            ui,
            palette,
            Some(Icon::Check),
            select_messages_label.as_ref(),
        )
    {
        app.actions.push(Action::StartSelection);
    }
    widgets::menu_separator(ui, palette);
    super::flat_groups::assign_menu(app, ui, chat);
    if widgets::menu_item(ui, palette, Some(Icon::Heart), favorite_label.as_ref()) {
        app.actions
            .push(Action::SetFavorite(chat.id.clone(), !chat.favorite));
    }
    if widgets::menu_item_hinted(
        ui,
        palette,
        Some(Icon::Archive),
        archive_label.as_ref(),
        true,
        archive_hint.as_deref(),
    ) {
        app.actions
            .push(Action::SetArchived(chat.id.clone(), !chat.archived));
    }
    widgets::menu_separator(ui, palette);
    let now = crate::util::now();
    if chat.muted(now) {
        if widgets::menu_item(
            ui,
            palette,
            Some(Icon::Bell),
            &crate::i18n::gettext(app.locale, "Unmute"),
        ) {
            app.actions.push(Action::SetMuted(chat.id.clone(), None));
        }
    } else {
        super::chats::mute_menu(app, ui, palette, chat, now);
    }
    if chat.backend_account.is_none() {
        super::labels::chat_menu(app, ui, chat, palette);
    }
    if let Some(phone) = chat.phone()
        && widgets::menu_item(ui, palette, Some(Icon::Copy), copy_number_label.as_ref())
    {
        app.actions.push(Action::CopyText(format!("+{phone}")));
    }
    if widgets::menu_item_hinted(
        ui,
        palette,
        Some(Icon::X),
        close_label.as_ref(),
        true,
        close_hint.as_deref(),
    ) {
        app.actions.push(Action::CloseChat);
    }
    let can_leave = chat.can_leave(&app.our_ids());
    if can_leave || !linked {
        widgets::menu_separator(ui, palette);
    }
    if can_leave && widgets::menu_item(ui, palette, Some(Icon::LogOut), leave_label.as_ref()) {
        app.actions
            .push(Action::ShowDialog(Dialog::ConfirmLeaveGroup(
                chat.id.clone(),
            )));
    }
    // Clearing reaches the phone, so it waits for a
    // connection, as deleting does in the chat list.
    if !linked
        && widgets::menu_item_enabled(
            ui,
            palette,
            Some(Icon::Eraser),
            clear_label.as_ref(),
            app.is_connected(),
        )
    {
        app.actions
            .push(Action::ShowDialog(Dialog::ConfirmClearChat(
                chat.id.clone(),
            )));
    }
}

#[cfg(test)]
fn last_bubble_of_run(palette: &Palette, messages: &[Message], index: usize) -> bool {
    let message = &messages[index];
    !messages[index + 1..]
        .iter()
        .take_while(|next| {
            same_run(message, next)
                && crate::util::day_key(message.timestamp) == crate::util::day_key(next.timestamp)
        })
        .any(|next| !bubbleless(palette, next))
}

/// Whether `next` continues the run `message` belongs to: the same side,
/// and in a group the same sender.
fn same_run(message: &Message, next: &Message) -> bool {
    message.chat == next.chat
        && message.from_me == next.from_me
        && (message.from_me || message.sender == next.sender)
}

/// A tail marks the first message in its sender/source/calendar-day run.
/// This is independent of the avatar slot and viewport visibility.
pub(crate) fn starts_sender_run(message: &Message, previous: Option<&Message>) -> bool {
    previous.is_none_or(|previous| {
        !same_run(previous, message)
            || crate::util::day_key(previous.timestamp) != crate::util::day_key(message.timestamp)
    })
}

/// Assign a hue per sender streak, before viewport culling. Adjacent different
/// senders get at least 120 degrees of hue separation. Among equally safe
/// choices use the hue nearest the sender's stable preference. Loading older
/// history may recolour later runs; distinguishing a change of speaker wins.
pub(crate) fn sender_streak_hues(messages: &[Message]) -> Vec<f32> {
    let distance = |a: f32, b: f32| {
        let gap = (a - b).abs();
        gap.min(360.0 - gap)
    };
    let mut hues: Vec<f32> = Vec::with_capacity(messages.len());
    for (index, message) in messages.iter().enumerate() {
        if index > 0
            && message.chat == messages[index - 1].chat
            && same_run(&messages[index - 1], message)
        {
            hues.push(hues[index - 1]);
            continue;
        }
        let preferred = crate::util::hue(&message.sender);
        let previous = hues.last().copied();
        let hue = (0..12)
            .map(|step| step as f32 * 30.0)
            .filter(|hue| previous.is_none_or(|previous| distance(*hue, previous) >= 120.0))
            .min_by(|a, b| distance(*a, preferred).total_cmp(&distance(*b, preferred)))
            .expect("twelve hues always provide a separated candidate");
        hues.push(hue);
    }
    hues
}

/// A causal cadence limit for each row, computed before viewport filtering.
/// The candidate gap never teaches its own limit. Long pauses start a new burst.
#[cfg(test)]
pub(crate) fn cadence_limits(messages: &[&Message]) -> Vec<i64> {
    use std::collections::{HashMap, VecDeque};
    type History = (i64, VecDeque<(i64, i64)>, i64);
    let mut histories: HashMap<(&str, &str, bool), History> = HashMap::new();
    messages
        .iter()
        .map(|message| {
            let key = (
                message.chat.as_str(),
                message.sender.as_str(),
                message.from_me,
            );
            let Some((last, gaps, total)) = histories.get_mut(&key) else {
                histories.insert(key, (message.timestamp, VecDeque::new(), 0));
                return 120;
            };
            let gap = message.timestamp.saturating_sub(*last);
            if !(0..=300).contains(&gap) {
                gaps.clear();
                *total = 0;
            }
            while gaps
                .front()
                .is_some_and(|(end, _)| message.timestamp.saturating_sub(*end) > 600)
            {
                *total -= gaps.pop_front().expect("front was present").1;
            }
            let limit = if gaps.is_empty() {
                120
            } else {
                (total.saturating_mul(3) / (2 * gaps.len() as i64)).clamp(120, 300)
            };
            if (1..=300).contains(&gap) {
                gaps.push_back((message.timestamp, gap));
                *total += gap;
            }
            *last = message.timestamp;
            limit
        })
        .collect()
}

/// Adjacent rows stack within the sender's current cadence: plain text,
/// quoted replies, pictures and videos all join a run, in any order. Controls,
/// metadata, album members and failure states remain hard boundaries.
fn stacks_with_limit(previous: &Message, next: &Message, limit: i64) -> bool {
    let joins = |row: &Message| {
        !row.forwarded
            && !row.edited
            && !matches!(row.status, Delivery::Pending | Delivery::Failed)
            && album_id(row).is_none()
            // Round video notes draw without a bubble: nothing to join.
            && !matches!(row.content, Content::Video { note: true, .. })
            && matches!(
                row.content,
                Content::Text { .. } | Content::Image { .. } | Content::Video { .. }
            )
    };
    // Receipts of one run collapse onto its last row, so Sent, Delivered and
    // Read rows still stack; anything else must match exactly.
    let receipt = |status: Delivery| {
        matches!(
            status,
            Delivery::Sent | Delivery::Delivered | Delivery::ReadBySome | Delivery::Read
        )
    };
    let gap = next.timestamp.saturating_sub(previous.timestamp);
    previous.chat == next.chat
        && previous.sender == next.sender
        && same_run(previous, next)
        && crate::util::day_key(previous.timestamp) == crate::util::day_key(next.timestamp)
        && (0..=limit).contains(&gap)
        && previous.reactions.is_empty()
        && (previous.status == next.status
            || (previous.from_me && receipt(previous.status) && receipt(next.status)))
        && joins(previous)
        && joins(next)
}

pub(crate) fn stacks_after(previous: &Message, next: &Message) -> bool {
    stacks_with_limit(previous, next, 120)
}

fn stack_pair(view: &View<'_>, previous: &Message, next: &Message) -> bool {
    let marked = |row: &Message| {
        view.starred.is_some_and(|ids| ids.contains(&row.id))
            || view.pins.is_some_and(|ids| ids.contains(&row.id))
            || view.saved.is_some_and(|ids| ids.contains(&row.id))
            || view.hidden.is_some_and(|ids| ids.contains(&row.id))
    };
    stacks_after(previous, next)
        && !marked(previous)
        && !marked(next)
        && !bubbleless(&view.palette, previous)
        && !bubbleless(&view.palette, next)
}

/// The side a run of bubbles lines up on: the left edge for incoming
/// messages, the right for your own.
fn run_side(own: bool) -> widgets::Side {
    if own {
        widgets::Side::Right
    } else {
        widgets::Side::Left
    }
}

/// Whether two bubbles of a run line up on the run's side, where they meet.
fn lines_up(older: Rect, newer: Rect, own: bool) -> bool {
    let (a, b) = match run_side(own) {
        widgets::Side::Left => (older.left(), newer.left()),
        widgets::Side::Right => (older.right(), newer.right()),
    };
    (a - b).abs() < 1.0
}

/// A painted bubble's backdrop slot, and the backdrop it takes once the
/// newer bubble of its run meets it on the run's side: its bottom corner
/// there small and its hairline short of it.
#[derive(Clone)]
struct JoinedBackdrop {
    layer: egui::LayerId,
    clip: Rect,
    slot: egui::layers::ShapeIdx,
    pass: u64,
    shape: egui::Shape,
}

/// The newer bubble `newer` lies over `older` and meets it on the run's
/// side: paint the older bubble again, this pass, with the joined corner.
fn join_older_bubble(ui: &egui::Ui, older: egui::Id, older_rect: Rect, newer: Rect, own: bool) {
    if !lines_up(older_rect, newer, own) {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let Some(joined) = ui
        .ctx()
        .data(|d| d.get_temp::<JoinedBackdrop>(older.with("joined-backdrop")))
        .filter(|joined| joined.pass == pass && joined.layer == ui.layer_id())
    else {
        return;
    };
    let mut painter = ui.painter().clone();
    painter.set_clip_rect(joined.clip);
    painter.set(joined.slot, joined.shape.clone());
    ui.ctx()
        .data_mut(|d| d.insert_temp(older.with("backdrop-shape"), joined.shape));
}

/// How far the newer bubble of a run lies over the older one.
const STREAK_OVERLAP: f32 = 3.0;
/// A text bubble's bottom padding. The newer bubble of a run (3 points) and
/// the hairline it casts upward (2 more) stay inside it, and 6 points of
/// fill stay visible under the text, as over the text of the bubble on top.
const STREAK_COVER_INSET: f32 = 9.0;
/// The opacity of the sender-coloured hairline under a bubble.
const SENDER_HAIRLINE_ALPHA: u8 = 150;

/// Room around a bubble's contents: none around a picture that stands
/// without one, Messages' insets in its style, WhatsApp's otherwise.
fn bubble_margin(palette: &Palette, message: &Message, over_picture: bool) -> Margin {
    let mut margin = if bare_picture(palette, message) {
        return Margin::ZERO;
    } else if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_BUBBLE_MARGIN
    } else {
        Margin {
            left: 10,
            right: 10,
            top: 6,
            bottom: if over_picture { 6 } else { 5 },
        }
    };
    // A newer bubble of the run lies over this one's lower edge and casts its
    // shadow upward. Keep that whole strip inside padding, never over glyphs,
    // highlights or media.
    if matches!(&message.content, Content::Text { .. }) {
        margin.bottom = margin.bottom.max(STREAK_COVER_INSET as i8);
    }
    margin
}

fn edited_preview(
    message: &Message,
    editing: Option<&str>,
    source: Option<&str>,
) -> Option<Message> {
    if !message.from_me
        || editing != Some(message.id.as_str())
        || !matches!(message.content, Content::Text { .. })
    {
        return None;
    }
    let source = source?;
    let mut html = String::new();
    pulldown_cmark::html::push_html(
        &mut html,
        pulldown_cmark::Parser::new_ext(source, pulldown_cmark::Options::ENABLE_STRIKETHROUGH),
    );
    let mut preview = message.clone();
    preview.content = Content::text(crate::backend::beeper::plain_rich_text(&html));
    Some(preview)
}

/// Draws a message bubble and its menu.
#[allow(clippy::too_many_arguments)]
fn bubble_frame(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    album: Option<&[Message]>,
    show_sender: bool,
    tailed: bool,
    max_width: f32,
    actions: &mut Vec<Action>,
) -> egui::Response {
    if view.hidden.is_some_and(|ids| ids.contains(&message.id)) {
        let id = bubble_id(&view.chat.id, &message.id).with("unhide-placeholder");
        let (rect, unhide) =
            ui.allocate_exact_size(vec2(ui.available_width().min(320.0), 32.0), Sense::click());
        let unhide = unhide.tab_stop(Stop::Unhide(bubble_id(&view.chat.id, &message.id).value()));
        theme::reveal_focus(&unhide);
        let active = unhide.hovered() || unhide.has_focus();
        let centre = rect.center();
        let ink = if active {
            view.palette.text
        } else {
            view.palette.secondary
        };
        let hint = crate::i18n::gettext(view.locale, "Show message");
        let label = if unhide.has_focus() {
            hint.as_ref()
        } else {
            "···"
        };
        let line = widgets::line(
            ui,
            label,
            theme::semibold(if unhide.has_focus() { 12.0 } else { 18.0 }),
            ink,
            (rect.width() - 24.0).max(1.0),
            1,
        );
        let half_label = line.size().x / 2.0 + 10.0;
        for (left, right) in [
            (rect.left() + 12.0, centre.x - half_label),
            (centre.x + half_label, rect.right() - 12.0),
        ] {
            if right > left {
                ui.painter().line_segment(
                    [pos2(left, centre.y), pos2(right, centre.y)],
                    Stroke::new(1.0, view.palette.dim),
                );
            }
        }
        line.paint_decorative(ui, centre - line.size() / 2.0, ink);
        if active {
            unhide.clone().on_hover_text(hint);
        }
        if unhide.has_focus() {
            view.keyboard_navigation.set(true);
        }
        theme::focus_outline(ui, unhide.id, rect, 8.0);
        unhide.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                crate::i18n::gettext(view.locale, "Show message").as_ref(),
            )
        });
        ui.ctx().data_mut(|data| data.insert_temp(id, rect));
        if unhide.clicked() {
            actions.push(Action::SetMessageHidden {
                chat: view.chat.id.clone(),
                message: message.id.clone(),
                hidden: false,
            });
        }
        return unhide;
    }
    // Draw from a private replacement, but retain the original for all menus,
    // archive/search/quote state and network actions below.
    let preview = edited_preview(message, view.editing, view.edit_preview);
    let displayed = preview.as_ref().unwrap_or(message);
    #[cfg(any(test, feature = "demo"))]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("displayed-edit-body"),
            displayed.content.clone(),
        )
    });
    let outside_palette = view.palette;
    let own = message.from_me;
    let owner = bubble_id(&view.chat.id, &message.id);
    // Bubble text uses its contrast palette; metadata uses the panel palette.
    let view = &View {
        neighbour_width: if preview.is_some() {
            None
        } else {
            view.neighbour_width
        },
        local_previews: view.local_previews && preview.is_none(),
        auto_previews: view.auto_previews && preview.is_none(),
        link_menu_owner: Some(owner),
        palette: view.palette.on_bubble(own),
        ..*view
    };
    let palette = view.palette;
    let fill = if bubbleless(&palette, displayed) {
        Color32::TRANSPARENT
    } else if own {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    // Register the bubble from its previous rect before its contents so inner
    // links, quotes, and attachments win clicks. The bubble handles right-click.
    let bubble_id = bubble_id(&view.chat.id, &message.id);
    ui.ctx()
        .data_mut(|d| d.insert_temp(bubble_id.with("message-id"), message.id.clone()));
    // Hit evidence belongs to this frame, never the previous layout.
    ui.ctx()
        .data_mut(|data| data.remove::<Vec<(Rect, String)>>(bubble_id.with("web-link-hits")));
    // Store the final rect separately. Reusing the early response would keep
    // the first frame's rect.
    let rect_id = bubble_id.with("rect");
    let previous = ui.ctx().data(|data| data.get_temp::<Rect>(rect_id));
    // A newer bubble of the run lies over this one's lower edge and owns it.
    // Registered later, it wins primary clicks there by itself; the newer row
    // left its rect last pass so the secondary click, read from input, stops
    // there too. Taking it clears it once the rows no longer stack.
    let covering = ui
        .ctx()
        .data_mut(|d| {
            let rect = d.get_temp::<Rect>(bubble_id.with("covered-by"));
            d.remove::<Rect>(bubble_id.with("covered-by"));
            // The newer row stores this frame's shape again after this one.
            d.remove::<(u64, Vec<egui::Pos2>)>(bubble_id.with("covered-by-shape"));
            rect
        })
        .filter(|_| !view.selecting);
    // The whole body, the strip this bubble lies over above an older one
    // included: the newer bubble is on top there. Never above that strip: a
    // last-pass rect from a still-moving transcript must not reach up over
    // the older bubble's contents.
    let exposed = |rect: Rect| {
        rect.with_min_y(
            view.covered
                .map(|older| older.bottom())
                .map_or(rect.top(), |top| (top - STREAK_OVERLAP).max(rect.top())),
        )
    };
    let early = previous.map(|rect| ui.interact(exposed(rect), bubble_id, Sense::CLICK));
    // Painted once the contents are measured, beneath them.
    let backdrop = ui.painter().add(egui::Shape::Noop);
    // Group messages share a straight bubble-body column, including follow-ups.
    // A protruding incoming tail made the first bubble look offset from the run.
    let tail = ((tailed || message.quoted.is_some())
        && !album.is_some_and(|items| items.iter().any(|m| m.quoted.is_some()))
        && fill != Color32::TRANSPARENT)
        .then_some(if own {
            widgets::Side::Right
        } else {
            widgets::Side::Left
        });
    ui.ctx()
        .data_mut(|data| data.insert_temp(bubble_id.with("tail"), tail));
    let mut tiles: Vec<(Rect, String)> = Vec::new();
    let mut margin = bubble_margin(&palette, message, false);
    // A reacted bubble grows the bottom padding its attached reaction chips
    // tuck into, so a chip crosses the edge without covering content (R3).
    // Bare pictures keep their zero margin: chips overlay the picture corner.
    let reacted = album
        .unwrap_or(std::slice::from_ref(message))
        .iter()
        .any(|member| !member.reactions.is_empty());
    if reacted && !bare_picture(&palette, message) {
        margin.bottom += GIVEN_REACTION_TUCK as i8;
    }
    ui.ctx()
        .data_mut(|d| d.remove::<Rect>(bubble_id.with("sender-name")));
    let inner = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_max_width(max_width);
        ui.spacing_mut().item_spacing.y = 4.0;
        if show_sender && view.chat.is_group() {
            let name = (view.names_or)(&message.sender, message.sender_name.as_deref());
            let response = widgets::rich_text(
                ui,
                &name,
                theme::semibold(13.0),
                palette.sender(
                    view.sender_hue
                        .unwrap_or_else(|| crate::util::hue(&message.sender)),
                ),
            );
            let response = ui
                .interact(
                    response.rect,
                    ui.id().with(("sender", &message.id)),
                    Sense::CLICK,
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.ctx()
                .data_mut(|d| d.insert_temp(bubble_id.with("sender-name"), response.rect));
            if response.clicked() {
                actions.push(Action::OpenInfo(message.sender.clone()));
            }
        }
        if view.editing == Some(message.id.as_str()) {
            let edge = theme::readable_on(fill, palette.accent, palette.text, 4.5);
            theme::text(
                ui,
                crate::i18n::gettext(view.locale, "EDITING · NOT SENT"),
                theme::semibold(12.0),
                edge,
            );
        }
        // Reserve the label's line now and paint it once the contents
        // are measured, at their start: an own bubble lays out from the
        // right, and its width is known only then.
        let forwarded = message.forwarded.then(|| forwarded_label(ui, &palette));
        // Cards share the bubble's settled width: at least CARD_WIDTH and
        // no more than the cap. Text spans that width and stays left-aligned.
        // Bubbles without cards use the natural text width.
        let inset = if palette.bubbles == theme::BubbleStyle::Messages
            && !bare_picture(&palette, message)
        {
            MESSAGES_BUBBLE_MARGIN.sum().x
        } else {
            20.0
        };
        let cap = ((max_width - inset).min(ui.available_width())).max(0.0);
        // Metadata is outside the frame, so text/media need no footer slot.
        let reserve = 0.0;
        let settled = album
            .filter(|_| !own)
            .map(|_| album_width(cap, single_picture_box_now(ui.ctx())))
            .or_else(|| {
                view.neighbour_width
                    .map(|width| {
                        if own && !bubbleless(&palette, message) {
                            width.max((120.0 - inset).max(0.0)).min(cap)
                        } else {
                            width.min(cap)
                        }
                    })
                    .or_else(|| album.map(|_| album_width(cap, single_picture_box_now(ui.ctx()))))
                    .or_else(|| {
                        settled_width(ui, view, displayed, cap).map(|width| {
                            if own {
                                width.max((120.0 - inset).max(0.0)).min(cap)
                            } else {
                                width
                            }
                        })
                    })
            });
        if !bubbleless(&palette, message)
            && (own || matches!(message.content, Content::Text { .. }))
            && let Some(width) = settled
        {
            ui.set_min_width(width);
        }
        let pending = view.pending_media.and_then(|records| {
            records
                .values()
                .find(|record| record.visible == message.id && record.job.member.matches(view.chat))
        });
        let pasted_preview = pending.and_then(|record| match &record.job.payload {
            crate::pending_media::Payload::Picture {
                width,
                height,
                rgba,
            } => Some((*width, *height, rgba)),
            _ => None,
        });
        let _slot = if let Some((width, height, rgba)) = pasted_preview {
            // Keyed by the upload job alone, not by `ui.id()`: that id is derived
            // from the message row id, which changes when the pending message
            // resolves, and the preview texture would then reload.
            let id = egui::Id::new(("pending-preview", &pending.unwrap().job.local));
            let texture = ui
                .ctx()
                .data_mut(|data| data.get_temp::<egui::TextureHandle>(id))
                .unwrap_or_else(|| {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [width as usize, height as usize],
                        rgba,
                    );
                    let texture = ui.ctx().load_texture(
                        format!("pending-{}", pending.unwrap().job.local),
                        image,
                        Default::default(),
                    );
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(id, texture.clone()));
                    texture
                });
            let size = fit_picture(width as f32, height as f32, cap, 240.0);
            ui.image((texture.id(), size));
            // The caption names the people it mentions, not their numbers.
            if let Some(caption) = &pending.unwrap().job.caption {
                ui.label(markup::plain(caption, &mentions_of(view, message)));
            }
            None
        } else if let Some(messages) = album {
            tiles = album_content(ui, view, messages, settled.unwrap_or(cap), actions);
            None
        } else {
            match settled {
                Some(width) => content(ui, view, displayed, width, reserve, actions),
                None => content(ui, view, displayed, cap, reserve, actions),
            }
        };
        if let Some(record) = pending
            && let Some((error, retryable)) = record.state.failure()
        {
            let heading = if retryable {
                crate::i18n::gettext(view.locale, "Not submitted")
            } else {
                crate::i18n::gettext(view.locale, "Check history")
            };
            ui.horizontal_wrapped(|ui| {
                theme::icon(ui, Icon::CircleAlert, 14.0, palette.danger);
                ui.label(format!("{heading}: {error}"));
                if retryable
                    && ui
                        .button(crate::i18n::gettext(view.locale, "Retry"))
                        .clicked()
                {
                    actions.push(Action::RetryPendingMedia(record.job.local.clone()));
                }
            });
        }
        if matches!(message.content, Content::Poll { .. }) {
            super::polls::results_button(
                ui,
                &palette,
                view.locale,
                message,
                settled.unwrap_or(cap),
                actions,
            );
        }
        if let Content::Interactive {
            card: Some(card), ..
        } = &message.content
        {
            interactive_buttons(ui, view, message, card, settled.unwrap_or(cap), actions);
        }
        if let Some((reserved, galley)) = forwarded {
            let at = pos2(ui.min_rect().left(), reserved.top());
            let painted = paint_forwarded_label(ui, &palette, at, galley);
            ui.ctx().data_mut(|data| {
                data.insert_temp(bubble_id.with("forwarded"), painted);
            });
        }
    });
    let last = album.and_then(|items| items.last()).unwrap_or(message);
    let outside_view = View {
        palette: outside_palette,
        ..*view
    };
    let status = shown_delivery(&outside_view, last);
    // A missing receipt is inspectable but not a floating dash on every row.
    if last.from_me && status == Delivery::Unknown {
        ui.interact(
            inner.response.rect,
            ui.id().with(("unknown-delivery", &last.id)),
            Sense::hover(),
        )
        .on_hover_text(crate::i18n::gettext(
            view.locale,
            "Delivery status unavailable",
        ));
    }
    if fill != Color32::TRANSPARENT && ui.is_rect_visible(inner.response.rect) {
        // Every bubble's shadow carries its sender's identity colour: ours
        // too, in groups, direct and linked chats alike. A group keeps
        // neighbouring runs' colours apart (`sender_hue`); elsewhere the hue
        // is the sender's own, or our account's for our messages.
        let identity = if own {
            view.me.unwrap_or(&message.sender)
        } else {
            &message.sender
        };
        let color = palette.sender(
            view.sender_hue
                .unwrap_or_else(|| crate::util::hue(identity)),
        );
        // As dense in a light theme as in a dark one: a hairline is thin,
        // and its colour must still read as the sender's.
        let sender_shadow =
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), SENDER_HAIRLINE_ALPHA);
        let rect = inner.response.rect;
        let side = run_side(own);
        let effects = widgets::BubbleEffects {
            sender_shadow: Some(sender_shadow),
            covers_older: view.covered.map(|older| older.x_range()),
            tail_tip_y: (!own && tail.is_some())
                .then(|| {
                    ui.ctx()
                        .data(|d| d.get_temp::<f32>(bubble_id.with("avatar-tail-y")))
                })
                .flatten(),
            joined_above: view
                .covered
                .filter(|older| lines_up(*older, rect, own))
                .map(|_| side),
            joined_below: None,
        };
        let backdrop_shape = |effects| {
            widgets::bubble_shape_with_shadow(
                &palette,
                rect,
                fill,
                tail,
                ui.ctx().pixels_per_point(),
                ui.clip_rect().y_range(),
                effects,
            )
        };
        let shape = backdrop_shape(effects);
        ui.painter().set(backdrop, shape.clone());
        // Messages' balloons keep their shape where they meet.
        let joined = (palette.bubbles != theme::BubbleStyle::Messages).then(|| JoinedBackdrop {
            layer: ui.layer_id(),
            clip: ui.painter().clip_rect(),
            slot: backdrop,
            pass: ui.ctx().cumulative_pass_nr(),
            shape: backdrop_shape(widgets::BubbleEffects {
                joined_below: Some(side),
                ..effects
            }),
        });
        ui.ctx().data_mut(|data| {
            data.insert_temp(bubble_id.with("backdrop-shape"), shape);
            if let Some(joined) = joined {
                data.insert_temp(bubble_id.with("joined-backdrop"), joined);
            } else {
                data.remove::<JoinedBackdrop>(bubble_id.with("joined-backdrop"));
            }
        });
    }
    // The message open in the composer's edit strip keeps an accent
    // outline, transparent bubbles included.
    let being_edited = view.editing == Some(message.id.as_str());
    if being_edited && ui.is_rect_visible(inner.response.rect) {
        ui.painter().rect_stroke(
            inner.response.rect.expand(1.5),
            widgets::BUBBLE_RADIUS + 2,
            Stroke::new(
                3.0,
                theme::readable_on(fill, palette.accent, palette.text, 4.5),
            ),
            egui::StrokeKind::Outside,
        );
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(bubble_id.with("being-edited"), being_edited));
    // The message being replied to looks keyboard-focused, with the same
    // ring the focused bubble gets (`focus_outline` below), while focus
    // itself stays in the composer.
    if view.replying == Some(message.id.as_str()) && ui.is_rect_visible(inner.response.rect) {
        theme::paint_focus_ring(
            ui.painter(),
            inner.response.rect,
            f32::from(widgets::BUBBLE_RADIUS),
            outside_palette.accent,
        );
    }
    let mut painted = inner.response.rect;
    match tail {
        Some(widgets::Side::Left) => painted.min.x -= widgets::TAIL_WIDTH,
        Some(widgets::Side::Right) => painted.max.x += widgets::TAIL_WIDTH,
        None => {}
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(bubble_id.with("painted-rect"), painted));
    ui.ctx()
        .data_mut(|data| data.insert_temp(rect_id, inner.response.rect));
    let paint_pass = ui.ctx().cumulative_pass_nr();
    ui.ctx()
        .data_mut(|data| data.insert_temp(bubble_id.with("paint-pass"), paint_pass));
    ui.ctx().data_mut(|data| {
        data.remove::<Rect>(bubble_id.with("quote"));
        if let Some(items) = album {
            for item in items {
                data.remove::<Rect>(self::bubble_id(&item.chat, &item.id).with("quote"));
            }
        }
    });
    if !view.selecting
        && !matches!(message.content, Content::Revoked)
        && !view.pending_media.is_some_and(|records| {
            records
                .values()
                .any(|record| record.visible == message.id && record.job.member.matches(view.chat))
        })
    {
        if let Some(items) = album {
            for item in items {
                if item.quoted.is_some()
                    && let Some((tile, _)) = tiles.iter().find(|(_, id)| id == &item.id)
                {
                    // Each tile owns its chain directly above its own column.
                    // album_content reserves one slot per quoted row.
                    quote_chip(ui, view, item, item.quoted.as_ref(), *tile, true, actions);
                }
            }
        } else if message.quoted.is_some() {
            quote_chip(
                ui,
                view,
                message,
                message.quoted.as_ref(),
                inner.response.rect,
                false,
                actions,
            );
        }
    }
    let mut painted_with_replies = painted;
    for member in album.unwrap_or(std::slice::from_ref(message)) {
        if let Some(rect) = ui
            .ctx()
            .data(|d| d.get_temp::<Rect>(self::bubble_id(&member.chat, &member.id).with("quote")))
        {
            painted_with_replies = painted_with_replies.union(rect);
        }
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(bubble_id.with("painted-rect"), painted_with_replies));
    let bubble = early.unwrap_or_else(|| ui.interact(inner.response.rect, bubble_id, Sense::CLICK));
    if view.selecting
        || view.pending_media.is_some_and(|records| {
            records
                .values()
                .any(|record| record.visible == message.id && record.job.member.matches(view.chat))
        })
    {
        return this_frame(bubble, inner.response.rect);
    }
    theme::reveal_focus(&bubble);
    theme::focus_outline(
        ui,
        bubble.id,
        inner.response.rect,
        f32::from(widgets::BUBBLE_RADIUS),
    );
    if ui.ctx().data(|data| {
        data.get_temp::<bool>(theme::keyboard_focus_id())
            .unwrap_or(false)
    }) && let Some(focused) = ui
        .memory(|memory| memory.focused())
        .and_then(|id| ui.ctx().read_response(id))
        && (focused.id == bubble.id
            || (ui.clip_rect().contains(focused.rect.center())
                && inner.response.rect.contains(focused.rect.center())))
    {
        view.keyboard_navigation.set(true);
        if focused.gained_focus() && !ui.clip_rect().contains_rect(focused.rect) {
            ui.scroll_to_rect_animation(
                inner.response.rect.expand(4.0),
                None,
                egui::style::ScrollAnimation::none(),
            );
        }
    }
    // The context menu stays open beside the picker only when the picker came
    // from the menu itself.
    let reacting = view.reaction_menu && view.reaction == Some(message.id.as_str());
    // Inner widgets own their clicks, so this fires only on the bubble's padding
    // and footer. Double-click on the body keeps selecting the word.
    reply_on_double_click(&bubble, message, actions);

    reaction_affordance(ui, view, message, &bubble, actions);
    // Read right-click from input because inner widgets own their responses.
    // The whole row counts, the empty strip beside the bubble included, as in
    // other messaging apps (#240). Count only the part inside the transcript's
    // viewport: the chat header shares this layer, and a bubble scrolled under
    // it is hidden there. Open only when no floating layer covers the chat
    // panel.
    // Where this bubble lies over an older one, only the body counts: the
    // row beside it in that strip stays the older row's. Where a newer bubble
    // lies over this one, nothing of it counts.
    let viewport = ui.clip_rect();
    let row_top = view
        .covered
        .map(|older| older.bottom())
        .map_or(bubble.rect.top(), |top| top.max(bubble.rect.top()));
    let row = Rect::from_x_y_ranges(
        viewport.x_range(),
        egui::Rangef::new(row_top, bubble.rect.bottom()),
    )
    .intersect(viewport);
    let body = bubble.rect.intersect(viewport);
    let shown = |pos: egui::Pos2| {
        (row.contains(pos) || body.contains(pos)) && !covering.is_some_and(|r| r.contains(pos))
    };
    let right_clicked = ui.input(|input| {
        input.pointer.secondary_clicked() && input.pointer.interact_pos().is_some_and(shown)
    }) && ui
        .input(|input| input.pointer.interact_pos())
        .is_some_and(|pos| {
            ui.ctx()
                .layer_id_at(pos)
                .is_none_or(|layer| layer == bubble.layer_id)
        });
    let link_target_id = bubble_id.with("link-menu-target");
    if right_clicked {
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let target = ui
            .ctx()
            .data(|data| data.get_temp::<Vec<(Rect, String)>>(bubble_id.with("web-link-hits")))
            .unwrap_or_default()
            .into_iter()
            .find(|(rect, _)| pointer.is_some_and(|pos| rect.contains(pos)))
            .map(|(_, url)| url);
        ui.ctx().data_mut(|data| {
            data.remove::<String>(link_target_id);
            if let Some(url) = target {
                data.insert_temp(link_target_id, url);
            }
        });
    }
    // In an album the menu belongs to the member under the pointer, so a
    // reply, reaction, forward or deletion reaches that item, not the first.
    let target_id = bubble_id.with("album-target");
    if album.is_some() {
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let owned = pointer.is_some_and(|pos| {
            shown(pos)
                && ui
                    .ctx()
                    .layer_id_at(pos)
                    .is_none_or(|layer| layer == bubble.layer_id)
        });
        let (pressed, clicked) = ui.input(|input| {
            (
                input.pointer.button_pressed(egui::PointerButton::Secondary),
                input.pointer.secondary_clicked(),
            )
        });
        let hit = tiles
            .iter()
            .find(|(rect, _)| pointer.is_some_and(|pos| rect.contains(pos)))
            .map(|(_, id)| id.clone());
        ui.ctx().data_mut(|data| {
            let mut target = data.get_temp::<String>(target_id);
            super::album_menu_target::update(&mut target, owned, pressed, clicked, hit);
            data.remove::<String>(target_id);
            if let Some(target) = target {
                data.insert_temp(target_id, target);
            }
        });
    }
    if let Some(members) = album
        && let Some(opened) = view.open_menu
        && members.iter().any(|member| member.id == opened)
    {
        ui.ctx()
            .data_mut(|data| data.insert_temp(target_id, opened.to_owned()));
    }
    let menu_target = album
        .and_then(|members| {
            let id = ui.ctx().data(|data| data.get_temp::<String>(target_id))?;
            members.iter().find(|member| member.id == id)
        })
        .unwrap_or(message);
    let force_menu = match album {
        Some(members) => view
            .open_menu
            .is_some_and(|opened| members.iter().any(|member| member.id == opened)),
        None => view.open_menu == Some(message.id.as_str()),
    };
    let reacting = reacting
        || (album.is_some()
            && view.reaction_menu
            && view.reaction == Some(menu_target.id.as_str()));
    if force_menu || reacting {
        ui.ctx()
            .data_mut(|data| data.remove::<String>(link_target_id));
    }
    let keyboard_clicked =
        bubble.clicked() && bubble.has_focus() && !ui.input(|input| input.pointer.any_click());
    if keyboard_clicked
        || (!right_clicked && !egui::Popup::is_id_open(ui.ctx(), bubble_id.with("popup")))
    {
        ui.ctx()
            .data_mut(|data| data.remove::<String>(link_target_id));
    }
    let link_target = ui
        .ctx()
        .data(|data| data.get_temp::<String>(link_target_id));
    let width = if link_target.is_some() {
        240.0
    } else {
        menu_width(
            ui,
            view.locale,
            view.reaction_emoji,
            view.pinned_reactions,
            menu_target,
        )
    };
    let open = if right_clicked || force_menu || reacting || keyboard_clicked {
        Some(egui::SetOpenCommand::Bool(true))
    } else if bubble.clicked() {
        Some(egui::SetOpenCommand::Bool(false))
    } else {
        None
    };
    let popup = egui::Popup::menu(&bubble)
        .open_memory(open)
        .close_behavior(if reacting {
            egui::PopupCloseBehavior::IgnoreClicks
        } else {
            egui::PopupCloseBehavior::CloseOnClickOutside
        })
        .width(width)
        .frame(widgets::menu_frame(&palette));
    let popup = if reacting {
        // Keep the menu next to the picker, anchored to this message rather
        // than whichever pointer position happened to open the emoji grid.
        let screen = ui.ctx().content_rect();
        let menu = ui
            .ctx()
            .data(|data| data.get_temp::<Rect>(bubble_id.with("menu-rect")))
            .unwrap_or(bubble.rect);
        let x = menu.left().clamp(
            screen.left() + 8.0,
            (screen.right() - width - 468.0).max(screen.left() + 8.0),
        );
        popup.at_position(pos2(x, menu.top()))
    } else if force_menu || keyboard_clicked {
        popup.at_position(bubble.rect.left_top() + vec2(12.0, 8.0))
    } else {
        popup.at_pointer_fixed()
    };
    let menu = popup.show(|ui| {
        if let Some(url) = &link_target {
            link_context_menu(ui, view, url, actions);
        } else {
            context_menu(ui, view, menu_target, MenuOrigin::Chat, actions);
            if let Some(members) = album {
                let files: Vec<_> = members
                    .iter()
                    .filter_map(|member| {
                        let path = member.content.media()?.path.as_ref()?;
                        Some((path.clone(), attachment_name(Some(&member.content), path)))
                    })
                    .collect();
                if !files.is_empty()
                    && widgets::menu_item(
                        ui,
                        &palette,
                        Some(Icon::Download),
                        &crate::i18n::gettext(view.locale, "Save all…"),
                    )
                {
                    actions.push(Action::SaveAttachments { files });
                }
            }
        }
    });
    // The rect is this frame's truth, published only while the menu draws:
    // a superseded or closed menu must not leave one behind, or later frames
    // (and picker anchors) would read a menu that is no longer there.
    if let Some(menu) = menu {
        ui.ctx()
            .data_mut(|data| data.insert_temp(bubble_id.with("menu-rect"), menu.response.rect));
    } else {
        ui.ctx()
            .data_mut(|data| data.remove::<Rect>(bubble_id.with("menu-rect")));
    }
    // Keep the target explicit for every menu action, not just the emoji
    // picker. Paint in the message layer so the menu itself remains above it.
    if link_target.is_none() && egui::Popup::is_id_open(ui.ctx(), bubble_id.with("popup")) {
        ui.painter().rect_stroke(
            inner.response.rect.expand(2.0),
            12.0,
            Stroke::new(theme::FOCUS_STROKE_WIDTH, palette.accent),
            egui::StrokeKind::Outside,
        );
    }
    if reacting && !egui::Popup::is_id_open(ui.ctx(), bubble_id.with("popup")) {
        actions.push(Action::ClosePicker);
    }
    // This frame's final rect, for later scrolling, with the bubble's own
    // clicks: the frame alone only senses hover, so a Ctrl-click to select
    // or a click to add to a selection would never register.
    this_frame(inner.response.union(bubble), inner.response.rect)
}

/// The bubble's response with the rect it was laid out at this frame. The
/// click target is registered early from the rect the bubble had the frame
/// before, so that response carries the old rect; the row's reactions,
/// footer, avatar and check box are placed from the returned one. Fed the
/// old rect, a reaction row's overhang changed with how far the row had
/// moved, which moved the rows below again: while selecting, the transcript
/// bounced and never settled.
fn this_frame(mut response: egui::Response, rect: Rect) -> egui::Response {
    response.rect = rect;
    response
}

/// Minimum shared width for cards inside message bubbles.
const CARD_WIDTH: f32 = 320.0;
/// Card widths grow by this many points; the viewport cap is the final step.
const CARD_WIDTH_STEP: f32 = 80.0;
const CAROUSEL_CARD_WIDTH: f32 = 280.0;
/// Location cards: a map preview across the top, then the details.
const LOCATION_CARD_WIDTH: f32 = 300.0;
const CAROUSEL_GAP: f32 = 8.0;

/// Returns the shared card width, bounded by [`CARD_WIDTH`] and `cap`.
fn settled_width(ui: &egui::Ui, view: &View<'_>, message: &Message, cap: f32) -> Option<f32> {
    natural_call_width(ui, message, cap, view.locale, &view.palette).or_else(|| {
        natural_content_width_in(
            message,
            cap,
            natural_text_width(ui, view, message, cap),
            single_picture_box_now(ui.ctx()),
        )
    })
}

fn natural_call_width(
    ui: &egui::Ui,
    message: &Message,
    cap: f32,
    locale: crate::i18n::Locale,
    palette: &Palette,
) -> Option<f32> {
    if let Content::Call {
        video,
        status,
        duration,
        group,
    } = &message.content
    {
        let entry = super::call_log::Entry {
            from_me: message.from_me,
            video: *video,
            status: *status,
            duration: *duration,
            group: *group,
        };
        let title = ui
            .painter()
            .layout_no_wrap(entry.title(locale), theme::medium(14.0), palette.text)
            .size()
            .x;
        let detail = entry.detail(locale).map_or(0., |label| {
            ui.painter()
                .layout_no_wrap(label, theme::regular(12.5), palette.secondary)
                .size()
                .x
        });
        return Some((CALL_BADGE + CALL_BADGE_GAP + title.max(detail)).min(cap));
    }
    None
}

#[cfg(test)]
fn natural_content_width(message: &Message, cap: f32, text: Option<f32>) -> Option<f32> {
    natural_content_width_in(message, cap, text, None)
}

/// `picture` is the box a lone image fits into; without it the older fixed
/// card size applies.
fn natural_content_width_in(
    message: &Message,
    cap: f32,
    text: Option<f32>,
    picture: Option<Vec2>,
) -> Option<f32> {
    if matches!(&message.content,Content::Image {media,..} if media.album.is_some()) {
        return Some(album_width(cap, picture));
    }
    if matches!(
        message.content,
        Content::Location { .. } | Content::LiveLocation { .. }
    ) {
        return Some(LOCATION_CARD_WIDTH.min(cap));
    }
    if let Content::Interactive {
        card: Some(card), ..
    } = &message.content
        && !card.carousel.is_empty()
    {
        // Keep short carousels, their heading and their timestamp together.
        // Wider strips still occupy the cap and scroll horizontally.
        let count = card.carousel.len();
        let cards = count as f32 * (CAROUSEL_CARD_WIDTH + 20.0);
        let gaps = count.saturating_sub(1) as f32 * CAROUSEL_GAP;
        return Some((cards + gaps).min(cap));
    }
    if let Content::Interactive {
        card: Some(card), ..
    } = &message.content
        && card.image.is_some()
    {
        return Some(CARD_WIDTH.min(cap));
    }
    if let Content::Image { media, .. } | Content::Video { media, .. } = &message.content
        && !matches!(message.content, Content::Video {note:false,..} if message.thumbnail.is_none())
    {
        let frame = match (picture, &message.content) {
            (Some(boxed), Content::Image { .. }) => {
                frame_size(media, None, cap.min(boxed.x), boxed.y).x
            }
            _ => frame_size(media, None, cap.min(PICTURE_WIDTH), PICTURE_HEIGHT).x,
        };
        // The caption draws wrapped to the picture's width, floored at
        // CAPTION_MIN_WRAP, so that is all the width it can need. Settling
        // to its full measure used to inflate the bubble past the picture
        // and leave a dead strip beside it.
        let caption = text.unwrap_or(0.).min(frame.max(CAPTION_MIN_WRAP));
        return Some(frame.max(caption).min(cap));
    }
    let card = message.quoted.is_some()
        || match &message.content {
            Content::Text { preview, .. } => preview.is_some(),
            Content::Document { .. } | Content::Audio { .. } | Content::Poll { .. } => true,
            Content::Interactive { card, .. } => card.is_some(),
            // Videos without a poster use the file-row layout, except the
            // round ones, which always draw as a circle.
            Content::Video { note, .. } => !note && message.thumbnail.is_none(),
            _ => false,
        };
    if card {
        Some(stepped_card_width(text.unwrap_or(CARD_WIDTH), cap))
    } else if matches!(message.content, Content::Text { .. }) {
        Some(text.unwrap_or_default().min(cap))
    } else {
        None
    }
}

pub(crate) fn width_key(message: &Message) -> String {
    format!("{}\0{}", message.chat, message.id)
}

/// Every natural_content_width input but the body text, hashed: cheap
/// enough to run per frame over the full timeline. In particular a poster's
/// bytes, a waveform and an interactive thumbnail never change width. The
/// body is compared byte for byte in the width book instead of hashed here,
/// so a frame over an unchanged chat never re-reads its old bodies for a
/// hash.
fn width_flags(message: &Message) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(&message.content).hash(&mut hash);
    body_for_measurement(&message.content)
        .is_some()
        .hash(&mut hash);
    if let Some(media) = message.content.media() {
        media.width.hash(&mut hash);
        media.height.hash(&mut hash);
    }
    if let Content::Call {
        video,
        status,
        duration,
        group,
    } = &message.content
    {
        video.hash(&mut hash);
        std::mem::discriminant(status).hash(&mut hash);
        duration.hash(&mut hash);
        group.hash(&mut hash);
    }
    message.quoted.is_some().hash(&mut hash);
    message.thumbnail.is_some().hash(&mut hash);
    match &message.content {
        Content::Text { preview, .. } => preview.is_some().hash(&mut hash),
        Content::Interactive { card, .. } => {
            card.is_some().hash(&mut hash);
            if let Some(card) = card {
                card.image.is_some().hash(&mut hash);
                card.carousel.len().hash(&mut hash);
            }
        }
        Content::Video { note, .. } => note.hash(&mut hash),
        Content::Image { media, .. } => media.album.is_some().hash(&mut hash),
        _ => {}
    }
    hash.finish()
}

/// Mention inputs to a body's measured width: the raw mention handles and
/// their resolved display names. Renaming a contact re-measures its rows.
fn mention_flags(message: &Message, name: impl Fn(&str) -> String) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for mention in &message.mentions {
        mention.user.hash(&mut hash);
        name(&mention.id).hash(&mut hash);
    }
    hash.finish()
}

fn is_carousel(message: &Message) -> bool {
    matches!(&message.content, Content::Interactive {card:Some(card),..} if !card.carousel.is_empty())
}

fn planning_cap(ui: &egui::Ui, message: &Message, normal: f32) -> f32 {
    if is_carousel(message) {
        ((ui.available_width() * 0.95).min(920.0) - 20.0).max(0.0)
    } else {
        normal
    }
}

/// Measure once per text revision, then plan sent-run widths across the full
/// timeline before viewport culling. Incoming rows retain their natural width.
fn planned_widths(
    ui: &egui::Ui,
    messages: &[&Message],
    book: &mut crate::run_widths::WidthBook,
    geometry: (f32, f32),
    animate: bool,
    mention_name: impl Fn(&str) -> String,
    natural: impl Fn(&Message) -> f32,
) -> HashMap<String, f32> {
    let (cap, inset) = geometry;
    book.retain_fingerprint(
        cap.to_bits() ^ crate::theme::font_generation().wrapping_mul(0x9E37_79B9),
    );
    let mut entries = Vec::with_capacity(messages.len());
    for message in messages {
        let key = width_key(message);
        let body = body_for_measurement(&message.content).map(|(text, _)| text);
        let flags = width_flags(message);
        let mentions = mention_flags(message, &mention_name);
        let width = if book.fresh(&key, body, flags, mentions) {
            book.get(&key)
                .expect("a fresh snapshot has a measured width")
        } else {
            let width = natural(message).clamp(0.0, planning_cap(ui, message, cap));
            book.remember(&key, width, body, flags, mentions);
            width
        };
        let visible = message.from_me
            && ui
                .ctx()
                .data(|data| {
                    data.get_temp::<Rect>(bubble_id(&message.chat, &message.id).with("rect"))
                })
                .is_some_and(|rect| rect.intersects(ui.clip_rect()));
        entries.push((key, width, visible));
    }
    let mut start = 0;
    while start < messages.len() {
        let mut end = start + 1;
        while end < messages.len()
            && same_run(messages[end - 1], messages[end])
            && crate::util::day_key(messages[end - 1].timestamp)
                == crate::util::day_key(messages[end].timestamp)
        {
            end += 1;
        }
        if messages[start].from_me {
            // Only plain text bubbles share a run's width. Each joins the
            // previous text bubble when the two are near-equal, so a chain
            // of look-alike replies shares one width while a big
            // screenshot, card or long dump never inflates the short ones.
            let shares_width = |message: &Message| {
                matches!(&message.content, Content::Text { preview: None, .. })
                    && message.quoted.is_none()
                    && !message.forwarded
            };
            let mut shared: Option<f32> = None;
            for ((_, width, _), message) in entries[start..end]
                .iter_mut()
                .zip(messages[start..end].iter())
            {
                if !shares_width(message) {
                    continue;
                }
                if let Some(previous) = shared {
                    *width = (crate::run_widths::join(*width + inset, previous) - inset).max(0.0);
                }
                shared = Some(*width + inset);
            }
        }
        start = end;
    }
    let now = ui.input(|input| input.time);
    let animate = animate
        && ui.style().animation_time > 0.0
        && !crate::motion::screen_reader_attached(ui.ctx());
    book.plan(&entries, now, animate);
    if book.animating(now) {
        ui.ctx().request_repaint();
    }
    entries
        .into_iter()
        .zip(messages)
        .map(|((id, _, _), message)| {
            let width = book
                .width(&id, now)
                .unwrap_or_default()
                .clamp(0.0, planning_cap(ui, message, cap));
            (id, width)
        })
        .collect()
}

/// The same plan for a linked timeline, keyed by source AND message id.
pub(crate) fn linked_run_widths(
    app: &App,
    ui: &egui::Ui,
    messages: &[&Message],
    book: &mut crate::run_widths::WidthBook,
) -> HashMap<String, f32> {
    let palette = app.conversation_palette();
    note_picture_pane(ui.ctx(), ui.available_width());
    let cap = text_cap_for_width(
        ui.available_width() - 20.0 - ui.spacing().item_spacing.x,
        &palette,
    );
    let inset = if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_BUBBLE_MARGIN.sum().x
    } else {
        20.0
    };
    planned_widths(
        ui,
        messages,
        book,
        (cap, inset),
        !app.settings.reduce_motion && app.window_focused,
        |id| app.mention_name(id),
        |message| {
            let cap = planning_cap(ui, message, cap);
            let text = body_for_measurement(&message.content).map(|(text, grow)| {
                let mentions: Vec<_> = message
                    .mentions
                    .iter()
                    .map(|mention| markup::Mention {
                        user: mention.user.clone(),
                        name: app.mention_name(&mention.id),
                    })
                    .collect();
                let style = markup::Style {
                    size: BODY_SIZE,
                    color: palette.text,
                    secondary: palette.secondary,
                    link: palette.link,
                    mention: palette.accent,
                };
                natural_body_width(ui, text, &mentions, &style, cap, grow)
            });
            natural_call_width(ui, message, cap, app.locale, &palette)
                .or_else(|| {
                    natural_content_width_in(message, cap, text, single_picture_box_now(ui.ctx()))
                })
                .unwrap_or(cap)
        },
    )
}

/// The width cap an own plain-text bubble settles within: the same share
/// and inset the row computes, without carousel or avatar allowances. The
/// neighbour-aware pre-pass and the row itself must agree on it.
fn own_text_cap(ui: &egui::Ui, palette: &Palette, selecting: bool) -> f32 {
    let available = ui.available_width() - if selecting { SELECT_GUTTER } else { 0.0 };
    text_cap_for_width(available, palette)
}

fn text_cap_for_width(available: f32, palette: &Palette) -> f32 {
    let share = if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_WIDTH_SHARE
    } else {
        WHATSAPP_WIDTH_SHARE
    };
    let max_width = (available * share).clamp(0.0, 560.0);
    let inset = if palette.bubbles == theme::BubbleStyle::Messages {
        MESSAGES_BUBBLE_MARGIN.sum().x
    } else {
        20.0
    };
    ((max_width - inset).min(available)).max(0.0)
}

/// Shared 320/400/480/... content widths, with one narrower final viewport step.
/// Round up so text that needed a wider card is never squeezed by the rounding.
fn stepped_card_width(natural: f32, cap: f32) -> f32 {
    let steps = ((natural - CARD_WIDTH).max(0.0) / CARD_WIDTH_STEP).ceil();
    (CARD_WIDTH + steps * CARD_WIDTH_STEP).min(cap.max(0.0))
}

/// Body text and the emoji growth the renderer uses for it, for width
/// measurement. Text bodies draw a standalone emoji enlarged (see
/// `rich_body`), so measuring them at body size settles the bubble too
/// narrow and wraps a sticker-like message. Captions always draw at body
/// size.
fn body_for_measurement(content: &Content) -> Option<(&str, bool)> {
    match content {
        Content::Text { text, .. } | Content::Interactive { text, .. } => Some((text, true)),
        Content::Image {
            caption: Some(caption),
            ..
        }
        | Content::Video {
            caption: Some(caption),
            ..
        }
        | Content::Document {
            caption: Some(caption),
            ..
        } => Some((caption, false)),
        _ => None,
    }
}

/// Widest wrapped body-text row. Metadata sits outside the bubble.
fn natural_text_width(ui: &egui::Ui, view: &View<'_>, message: &Message, cap: f32) -> Option<f32> {
    let palette = view.palette;
    let (text, grow) = body_for_measurement(&message.content)?;
    let style = markup::Style {
        size: BODY_SIZE,
        color: palette.text,
        secondary: palette.secondary,
        link: palette.link,
        mention: palette.accent,
    };
    Some(natural_body_width(
        ui,
        text,
        &mentions_of(view, message),
        &style,
        cap,
        grow,
    ))
}

/// Fenced bodies include their panel inset in the settled outer width, and
/// pipe tables their grid's width. Use the same cached layout as painting so
/// planning cannot subtract it twice.
fn natural_body_width(
    ui: &egui::Ui,
    text: &str,
    mentions: &[markup::Mention],
    style: &markup::Style,
    cap: f32,
    grow: bool,
) -> f32 {
    if text.len() > markup::BALANCED_BODY_MAX_BYTES
        || text.contains("```")
        || markup::table::has_table(text)
    {
        return markup::layout_balanced(ui, text, mentions, style, cap, grow)
            .galley
            .size()
            .x
            .min(cap);
    }
    let measured = markup::measure(ui, text, mentions, style, cap, grow);
    let plan = crate::wrap::balance(&measured.items, cap, measured.hyphen);
    if plan.lines == 0 { 0.0 } else { plan.width }
}

/// Whether a quote is of one of our own messages.
fn quotes_me(view: &View<'_>, quoted: &crate::model::Quoted) -> bool {
    view.me == Some(quoted.sender.as_str())
}

/// The name a quote's block draws for its sender, and the message label
/// reads: `you` for our own message, otherwise the name `names_or` resolves,
/// which prefers a saved contact name to the one the quote carries.
fn quoted_sender_name(view: &View<'_>, quoted: &crate::model::Quoted, you: &str) -> String {
    if quotes_me(view, quoted) {
        you.to_owned()
    } else {
        (view.names_or)(&quoted.sender, quoted.sender_name.as_deref())
    }
}

/// The colour of a reply or source stub: the bubble it leaves, so a
/// network-tinted bubble keeps its tint, nudged toward the text colour only
/// when the bubble is too close to the chat background to be seen.
fn stub_ink(view: &View<'_>, from_me: bool) -> Color32 {
    let fill = if from_me {
        view.palette.bubble_out
    } else {
        view.palette.bubble_in
    };
    theme::readable_on(view.chat_background, fill, view.palette.text, 1.6)
}

/// The colour of a reply's hover line and the solid pieces joining it to
/// the bubbles: at least 3:1 on the wallpaper, WCAG's minimum for graphics.
/// A light theme's raised edge is paler than its wallpaper, so the line
/// takes the accent's darker tone, which still reaches 3:1 where the chain
/// icons are drawn a little translucent. A dark theme keeps the bubble's
/// raised edge, moved toward the text only as far as 3:1 needs.
fn connector_ink(view: &View<'_>, fill: Color32) -> Color32 {
    // The line lies on the wallpaper, not in the bubble: the conversation's
    // colours, not the bubble's (light Messages draws white on your own).
    let palette = view.chat_palette;
    // A Messages wallpaper lets a little of the window through.
    let wallpaper = palette.window.blend(view.chat_background);
    let base = if palette.dark {
        palette.raised_edge(fill)
    } else {
        palette.accent_hover
    };
    theme::readable_on(wallpaper, base, palette.text, 3.0)
}

/// An exact loaded source, not a reply count or a promise about unloaded history.
/// Its handle is the stub beside its right edge: hovering the stub draws the
/// lines to its replies, clicking it or pressing Enter on it opens the
/// thread. Nothing is kept free under the bubble (issue 3 on #709).
fn source_reply_chip(ui: &mut egui::Ui, view: &View<'_>, message: &Message, body: Rect) {
    let stub = stub_ink(view, message.from_me);
    super::reply_threads::source_stub(ui, message, body, stub);
    let id = bubble_id(&message.chat, &message.id);
    let label = crate::i18n::gettext(view.locale, "Open thread · known loaded replies only");
    let stub_rect = super::reply_tail::source_stub_target(body);
    let stub = super::reply_tail::interact(ui, stub_rect, id.with("source-stub-open-thread"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    tooltip(
        ui,
        &stub,
        super::reply_threads::TipPlace::Beside {
            keep_off: stub_rect,
            body: Some((body, message.from_me)),
        },
        &label,
        None,
        view.palette.secondary,
    );
    stub.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label.as_ref())
    });
    let pass = ui.ctx().cumulative_pass_nr();
    let stub_focused = stub.has_focus();
    ui.ctx().data_mut(|d| {
        d.insert_temp(id.with("source-stub"), stub_rect);
        d.insert_temp(id.with("source-stub-pass"), pass);
        d.insert_temp(id.with("source-stub-focus"), stub_focused);
    });
    theme::reveal_focus(&stub);
    theme::focus_outline(ui, stub.id, stub_rect, 6.0);
    if stub.clicked() {
        super::reply_threads::open_for_message(ui.ctx(), message);
    }
}

/// The reply's single connected tail, outside the body. Its exact source,
/// tooltip and accessible label retain the original quote navigation.
fn quote_chip(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    quoted: Option<&crate::model::Quoted>,
    body: Rect,
    album_tail: bool,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let fill = if message.from_me {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    // Album tiles are separated by only3pt. A normal8pt filled tail
    // would cover the adjacent tile, so album chains connect to the tile's
    // top edge instead. Ordinary message bubbles retain their filled tail.
    let rect = super::reply_tail::chain_geometry(body, message.from_me);
    let connector = connector_ink(view, fill);
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&message.chat, &message.id).with("connector-color"),
            connector,
        )
    });
    let quoted_own = quoted.is_some_and(|q| quotes_me(view, q));
    let ink = if quoted_own {
        palette.text
    } else {
        quoted.map_or(palette.accent, |q| {
            palette.sender(crate::util::hue(&q.sender))
        })
    };
    let ink = theme::readable_on(fill, ink, palette.text, 3.0);
    // In a light theme the chain icons sit on the wallpaper in the line's
    // own colour, so the line and its ends read as one thing.
    let ink = if palette.dark { ink } else { connector };
    ui.ctx().data_mut(|data| {
        data.insert_temp(bubble_id(&message.chat, &message.id).with("chain-ink"), ink)
    });
    let in_thread = super::reply_threads::active(ui.ctx()) && in_thread_pass();
    if in_thread {
        // The thread has no chain glyph, connector or reserved slot. Its
        // body rect already supplies painted bounds; no quote temp data is
        // needed by the normal-chat route collector here.
        return;
    }
    if quoted.is_some() {
        // The stub is the bubble's own tail: it leaves in the bubble's colour.
        super::reply_threads::reply_stub(ui, message, body, stub_ink(view, message.from_me));
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(bubble_id(&view.chat.id, &message.id).with("quote"), rect);
    });
    let original = quoted.and_then(|_| super::reply_threads::original(ui.ctx(), message));
    // The tooltip's name, and for a loaded original the hint under it. The
    // reply line already shows who is quoted, so the name does not repeat it.
    let (label, hint) = if let Some(original) = original {
        use super::reply_threads::Original;
        let label = crate::i18n::gettext(
            view.locale,
            match original {
                Original::Unloaded | Original::Loading => "Load original message",
                Original::Unavailable => "Original message not available",
            },
        );
        (label.into_owned(), None)
    } else {
        let label = crate::i18n::gettext(view.locale, "Open thread").into_owned();
        let hint = quoted.map(|_| {
            super::keys::label(&crate::i18n::gettext(
                view.locale,
                "Ctrl+click jumps to the original message",
            ))
        });
        (label, hint)
    };
    // The accessible name keeps who is quoted and the jump, which the
    // visible tooltip leaves to the reply line and its hint.
    let spoken = match quoted {
        Some(quoted) if original.is_none() => {
            let sender =
                quoted_sender_name(view, quoted, &crate::i18n::gettext(view.locale, "You"));
            crate::i18n::gettext(
                view.locale,
                if cfg!(target_os = "macos") {
                    "Open thread replying to {sender} (Cmd-click to jump to the original message)"
                } else {
                    "Open thread replying to {sender} (Ctrl-click to jump to the original message)"
                },
            )
            .replace("{sender}", &sender)
        }
        _ => label.clone(),
    };
    let response = super::reply_tail::interact(
        ui,
        rect,
        bubble_id(&message.chat, &message.id).with("chain-open-thread"),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand);
    tooltip(
        ui,
        &response,
        super::reply_threads::TipPlace::Chain {
            body,
            own: message.from_me,
        },
        &label,
        hint.as_deref(),
        palette.secondary,
    );
    let paint_pass = ui.ctx().cumulative_pass_nr();
    let focused = response.has_focus();
    #[cfg(feature = "demo")]
    let focused = focused || crate::demo::chain_hover_shot(&message.id);
    if response.hovered() || focused {
        // The chain link icon appears only on hover or focus.
        super::reply_tail::paint(ui.painter(), body, message.from_me, ink);
    }
    if quoted.is_some() {
        // The solid piece joining the chain icon to the bubble: straight
        // down from the icon onto the top edge, where the resting stub
        // rises, so a line drawn down the stub's column runs on through the
        // icon into the bubble (owner, #709). It is kept for
        // `reply_threads::finish`, which paints it (with the icon) at the end
        // of a line drawn from the parent's side too.
        let lines: Vec<[egui::Pos2; 2]> = if album_tail {
            vec![super::reply_tail::album_connector(body, message.from_me)]
        } else {
            let x = rect.center().x;
            vec![[
                egui::pos2(x, rect.center().y + super::reply_tail::CHAIN_ICON_HALF),
                egui::pos2(x, body.top()),
            ]]
        };
        if response.hovered() || focused {
            for line in &lines {
                ui.painter()
                    .line_segment(*line, egui::Stroke::new(1.8, connector));
            }
        }
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                bubble_id(&message.chat, &message.id).with("connector-end"),
                lines,
            )
        });
    }
    ui.ctx().data_mut(|data| {
        let id = bubble_id(&message.chat, &message.id);
        data.insert_temp(id.with("quote-pass"), paint_pass);
        data.insert_temp(id.with("quote-focus"), focused);
    });
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, 6.0);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), spoken.as_str())
    });
    let modified_keyboard_jump = response.has_focus()
        && ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                || (!cfg!(target_os = "macos")
                    && i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter))
        });
    if response.clicked() || modified_keyboard_jump {
        let source_jump = modified_keyboard_jump
            || ui
                .input(|i| i.modifiers.command || (!cfg!(target_os = "macos") && i.modifiers.ctrl));
        if !source_jump && let Some(original) = original {
            // The original is not here: a click loads it, once, and says
            // nothing further when history holds no more.
            if original == super::reply_threads::Original::Unloaded
                && let Some(quoted) = quoted
            {
                actions.push(Action::LoadOriginal {
                    chat: message.chat.clone(),
                    id: quoted.id.clone(),
                });
            }
            return;
        }
        if !source_jump || quoted.is_none() {
            super::reply_threads::open_for_message(ui.ctx(), message);
            return;
        }
        let quoted = quoted.unwrap();
        let target = crate::reply_graph::Key {
            chat: quoted.chat.clone().unwrap_or_else(|| message.chat.clone()),
            id: quoted.id.clone(),
        };
        // Inside an open thread that already shows the target, the jump
        // scrolls the thread itself; otherwise leave and land on it.
        if !super::reply_threads::jump_within_thread(ui.ctx(), &target) {
            super::reply_threads::prepare_jump_back(
                ui.ctx(),
                &crate::reply_graph::Key {
                    chat: message.chat.clone(),
                    id: message.id.clone(),
                },
            );
            if let Some(chat) = &quoted.chat {
                actions.push(Action::OpenMessage {
                    chat: chat.clone(),
                    message: quoted.id.clone(),
                });
            } else {
                actions.push(Action::ScrollTo(quoted.id.clone()));
            }
        }
    }
}

/// A transcript widget's tooltip, off the bubbles: its name, and an
/// optional dimmer hint line under it. It shows when egui would show a
/// hover tooltip, after the same delay. It is placed once every row is laid
/// out (`reply_threads::finish`), so the rows below the widget count too;
/// outside a conversation that runs it, it is placed right away.
fn tooltip(
    ui: &egui::Ui,
    response: &egui::Response,
    place: super::reply_threads::TipPlace,
    label: &str,
    hint: Option<&str>,
    dim: Color32,
) {
    if !enabled_tooltip(response) {
        return;
    }
    let tip = super::reply_threads::Tip {
        widget: response.id,
        layer: response.layer_id,
        anchor: response.rect,
        place,
        viewport: ui.clip_rect(),
        label: label.to_owned(),
        hint: hint.map(str::to_owned),
        dim,
    };
    if let Some(tip) = super::reply_threads::defer_tip(ui.ctx(), tip) {
        show_tooltip(ui, tip, super::reply_threads::bubble_rects(ui.ctx()));
    }
}

/// The tooltip of a composer control (the reply or edit line, its cross,
/// the buttons): above the composer, over the bottom of the transcript and
/// off its bubbles where there is room, never over the text field or the
/// buttons the user is about to use. egui's own tooltip opened under the
/// reply line or over a button, on the field (owner's report, 2026-12-16).
pub(super) fn composer_tooltip(
    ui: &egui::Ui,
    response: &egui::Response,
    label: &str,
    dim: Color32,
) {
    if !enabled_tooltip(response) {
        return;
    }
    let ctx = ui.ctx();
    let clip = ui.clip_rect();
    // Everything from the widget down, and the whole composer as it was
    // last laid out: attachments above the field stay clear too.
    let below = Rect::from_x_y_ranges(clip.x_range(), response.rect.top()..=clip.bottom());
    let composer = ctx
        .data(|data| data.get_temp::<Rect>(composer_last_id()))
        .map_or(below, |composer| composer.union(below));
    let viewport = Rect::from_x_y_ranges(
        composer.x_range(),
        ctx.content_rect().top()..=composer.top(),
    );
    let tip = super::reply_threads::Tip {
        widget: response.id,
        layer: response.layer_id,
        anchor: response.rect,
        place: super::reply_threads::TipPlace::Beside {
            keep_off: composer,
            body: None,
        },
        viewport,
        label: label.to_owned(),
        hint: None,
        dim,
    };
    // Placed once the transcript's bubbles are laid out, as theirs are.
    if let Some(tip) = super::reply_threads::defer_tip(ctx, tip) {
        show_tooltip(ui, tip, super::reply_threads::bubble_rects(ctx));
    }
}

/// Where the composer was laid out last, for its controls' tooltips:
/// unlike [`super::composer_rect_id`], it is not cleared as a frame starts.
fn composer_last_id() -> egui::Id {
    egui::Id::new("composer-last-rect")
}

/// Whether egui would show `response`'s hover tooltip now.
fn enabled_tooltip(response: &egui::Response) -> bool {
    response.enabled() && egui::Tooltip::should_show_tooltip(response, false)
}

/// Shows a transcript tooltip next to its widget, clear of `bubbles`,
/// inside the conversation (see [`super::reply_tail::tooltip_rect`] for a
/// chain icon and [`super::reply_tail::tooltip_beside`] for the rest).
pub(super) fn show_tooltip(ui: &egui::Ui, tip: super::reply_threads::Tip, mut bubbles: Vec<Rect>) {
    let ctx = ui.ctx();
    let style = ctx.global_style();
    // Measured from its lines every time: the size egui gave it last time
    // belongs to whatever text it had then. A long one (many names on a
    // reaction) wraps at egui's tooltip width.
    let wrap = style.spacing.tooltip_width;
    let line = |text: &str, style_of: egui::TextStyle| {
        ui.painter()
            .layout(text.to_owned(), style_of.resolve(&style), tip.dim, wrap)
            .size()
    };
    let name = line(&tip.label, egui::TextStyle::Body);
    let lines = tip.hint.as_deref().map_or(name, |hint| {
        let hint = line(hint, egui::TextStyle::Small);
        vec2(
            name.x.max(hint.x),
            name.y + style.spacing.item_spacing.y + hint.y,
        )
    });
    let size = lines + egui::Frame::popup(&style).total_margin().sum();
    let at = match tip.place {
        super::reply_threads::TipPlace::Chain { body, own } => {
            bubbles.push(body);
            super::reply_tail::tooltip_rect(tip.anchor, body, own, size, tip.viewport, &bubbles)
        }
        super::reply_threads::TipPlace::Beside { keep_off, body } => {
            bubbles.extend(body.map(|(body, _)| body));
            super::reply_tail::tooltip_beside(
                tip.anchor,
                keep_off,
                body,
                size,
                tip.viewport,
                &bubbles,
            )
        }
    };
    let mut tooltip = egui::Tooltip::always_open(
        ctx.clone(),
        tip.layer,
        tip.widget,
        egui::PopupAnchor::Position(at.min),
    );
    tooltip.popup = tooltip
        .popup
        .align(egui::RectAlign::BOTTOM_START)
        .align_alternatives(&[])
        .gap(0.0);
    // Laid out at the measured width: an open tooltip's area would
    // otherwise keep the width of its previous text and wrap new text into
    // more lines than it was placed for. Wrapping between that width and
    // the tooltip width breaks the lines where the measure did.
    tooltip.show(|ui| {
        ui.set_min_width(lines.x);
        ui.set_max_width(wrap.max(lines.x));
        ui.add(egui::Label::new(tip.label.as_str()).wrap());
        if let Some(hint) = &tip.hint {
            ui.add(
                egui::Label::new(egui::RichText::new(hint.as_str()).small().color(tip.dim)).wrap(),
            );
        }
    });
}

/// Diameter of the tinted disc behind a call entry's glyph.
const CALL_BADGE: f32 = 36.0;
/// Size of the glyph inside it.
const CALL_GLYPH: f32 = 18.0;
/// Room between the disc and the words.
const CALL_BADGE_GAP: f32 = 10.0;
/// Room between the title and the line under it.
const CALL_LINE_GAP: f32 = 2.0;
/// Height of the time's line, as [`footer`] draws it.
const FOOTER_HEIGHT: f32 = 15.0;

/// Draws a call entry as WhatsApp does: the glyph in a tinted disc, centred
/// on the title and the detail beside it, and the time at the end of the
/// detail's line when it fits there. Painted at measured positions inside one
/// allocation, so an own bubble's right-to-left layout cannot reorder or
/// stretch it. Returns the time's slot, or `None` when the time needs a line
/// of its own.
fn call_entry(
    ui: &mut egui::Ui,
    palette: &Palette,
    entry: &super::call_log::Entry,
    locale: crate::i18n::Locale,
    tint: Color32,
    width: f32,
    reserve: f32,
) -> Option<Rect> {
    let title = entry.title(locale);
    let detail = entry.detail(locale);
    let title_galley =
        ui.painter()
            .layout_no_wrap(title.clone(), theme::medium(14.0), palette.text);
    let detail_galley = detail.as_ref().map(|detail| {
        ui.painter()
            .layout_no_wrap(detail.clone(), theme::regular(12.5), palette.secondary)
    });
    let detail_width = detail_galley.as_ref().map_or(0.0, |galley| galley.size().x);
    // Call rows no longer reserve a second line for the external clock.
    // A detail is real call content; no detail means a single centred title.
    let gap = if detail_galley.is_some() && reserve > 0.0 {
        8.0
    } else {
        0.0
    };
    let lead = CALL_BADGE + CALL_BADGE_GAP;
    let inline = reserve > 0.0 && lead + detail_width + gap + reserve <= width;
    let second_width = if inline {
        detail_width + gap + reserve
    } else {
        detail_width
    };
    let second_height = match (&detail_galley, inline) {
        (Some(galley), true) => galley.size().y.max(FOOTER_HEIGHT),
        (Some(galley), false) => galley.size().y,
        (None, true) => FOOTER_HEIGHT,
        (None, false) => 0.0,
    };
    let block_height = title_galley.size().y
        + if second_height > 0.0 {
            CALL_LINE_GAP + second_height
        } else {
            0.0
        };
    let content_width = lead + title_galley.size().x.max(second_width);
    // Span the bubble when a sender's name above made it wider, so the time
    // keeps to the bubble's end as it does under text.
    let row_width = content_width
        .max(ui.min_rect().width())
        .min(width.max(content_width));
    let (rect, response) = ui.allocate_exact_size(
        vec2(row_width, block_height.max(CALL_BADGE)),
        Sense::hover(),
    );
    response.widget_info(|| {
        let label = match &detail {
            Some(detail) => format!("{title}, {detail}"),
            None => title.clone(),
        };
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
    });
    let badge = Rect::from_center_size(
        pos2(rect.left() + CALL_BADGE / 2.0, rect.center().y),
        Vec2::splat(CALL_BADGE),
    );
    let text_left = badge.right() + CALL_BADGE_GAP;
    let top = rect.center().y - block_height / 2.0;
    let second_top = top + title_galley.size().y + CALL_LINE_GAP;
    let second_middle = second_top + second_height / 2.0;
    if ui.is_rect_visible(rect) {
        ui.painter()
            .circle_filled(badge.center(), CALL_BADGE / 2.0, tint.gamma_multiply(0.16));
        theme::paint_icon(
            ui,
            entry.icon(),
            Rect::from_center_size(badge.center(), Vec2::splat(CALL_GLYPH)),
            CALL_GLYPH,
            tint,
        );
        ui.painter()
            .galley(pos2(text_left, top), title_galley, palette.text);
        if let Some(galley) = detail_galley {
            let at = pos2(text_left, second_middle - galley.size().y / 2.0);
            ui.painter().galley(at, galley, palette.secondary);
        }
    }
    inline.then(|| {
        Rect::from_min_size(
            pos2(rect.right() - reserve, second_middle - FOOTER_HEIGHT / 2.0),
            vec2(reserve, FOOTER_HEIGHT),
        )
    })
}

/// Keeps row contents left-to-right inside right-aligned own bubbles.
fn mirrored_row(
    ui: &mut egui::Ui,
    own: bool,
    first: impl FnOnce(&mut egui::Ui),
    second: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        if own {
            second(ui);
            first(ui);
        } else {
            first(ui);
            second(ui);
        }
    });
}

/// Size of the forwarded label's arrow.
const FORWARDED_ICON: f32 = 14.0;
/// Gap between the forwarded label's arrow and its word.
const FORWARDED_GAP: f32 = 4.0;
/// Height of the forwarded label's line: its word's height, without the
/// taller line an icon and a label in a row would take.
const FORWARDED_HEIGHT: f32 = 15.0;

/// Reserves the line for a forwarded message's label at the top of its
/// bubble and returns that space with the laid-out word, for
/// [`paint_forwarded_label`] once the bubble's contents are measured.
fn forwarded_label(ui: &mut egui::Ui, palette: &Palette) -> (Rect, std::sync::Arc<egui::Galley>) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        "Forwarded",
        0.0,
        egui::TextFormat {
            font_id: theme::regular(12.5),
            color: palette.dim,
            italics: true,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let width = FORWARDED_ICON + FORWARDED_GAP + galley.size().x;
    let (reserved, response) =
        ui.allocate_exact_size(vec2(width, FORWARDED_HEIGHT), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, "Forwarded"));
    // Sit closer to what follows than the bubble's usual spacing.
    ui.add_space(-1.0);
    (reserved, galley)
}

/// Paints a forwarded label with its left edge at `at`, as WhatsApp does:
/// at the start of the bubble on either side. Returns where it went.
fn paint_forwarded_label(
    ui: &egui::Ui,
    palette: &Palette,
    at: egui::Pos2,
    galley: std::sync::Arc<egui::Galley>,
) -> Rect {
    let rect = Rect::from_min_size(
        at,
        vec2(
            FORWARDED_ICON + FORWARDED_GAP + galley.size().x,
            FORWARDED_HEIGHT,
        ),
    );
    let icon = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - FORWARDED_ICON / 2.0),
        Vec2::splat(FORWARDED_ICON),
    );
    theme::paint_icon(ui, Icon::Forward, icon, FORWARDED_ICON, palette.dim);
    ui.painter().galley(
        pos2(
            icon.right() + FORWARDED_GAP,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        palette.dim,
    );
    rect
}

/// Painted size of the star mark in the bubble footer.
const FOOTER_MARK: f32 = 13.0;
/// One gap: time to the mark.
const FOOTER_MARK_GAP: f32 = 8.0;
/// Room one visible mark keeps next to the clock.
const FOOTER_MARK_SLOT: f32 = FOOTER_MARK + FOOTER_MARK_GAP;
const FOOTER_STAR: Color32 = Color32::from_rgb(0xEA, 0xB3, 0x08);

/// The stamp's own width at the footer's size: the floor a footer starts
/// from, and the one part of it that depends on the reader's clock format.
fn clock_width(ui: &egui::Ui, _locale: crate::i18n::Locale, message: &Message) -> f32 {
    ui.painter()
        .layout_no_wrap(
            crate::util::clock(message.timestamp),
            theme::regular(11.0),
            Color32::WHITE,
        )
        .size()
        .x
}

/// Match only the scheduler's acknowledged identity in this account/chat.
fn scheduled_sent(
    items: &[crate::scheduler::ScheduledMessage],
    account: &str,
    message: &Message,
) -> bool {
    message.from_me
        && items.iter().any(|item| {
            item.state == crate::scheduler::State::Sent
                && item.account_id == account
                && item.chat_id == message.chat
                && item.sent_message_id.as_deref() == Some(message.id.as_str())
        })
}

fn scheduled_mark_width(view: &View<'_>, message: &Message) -> f32 {
    if view
        .scheduled
        .is_some_and(|items| scheduled_sent(items, view.transcription_account, message))
    {
        FOOTER_MARK_SLOT
    } else {
        0.0
    }
}

/// Why an outgoing message was not sent, as far as Solmu knows.
#[derive(Clone, Debug, PartialEq)]
enum NotSent {
    /// Sending it again may work; a text offers Try again.
    Retry,
    /// The network refused it for good, for a reason it did not name.
    Refused { network: Option<String> },
    /// Longer than the network takes.
    TooLong {
        network: Option<String>,
        limit: u32,
        length: usize,
    },
}

/// Why `message` was not sent, or `None` when it was.
fn not_sent_reason(message: &Message, chat: Option<&Chat>) -> Option<NotSent> {
    if !not_sent(message) {
        return None;
    }
    let network = chat
        .and_then(|chat| chat.backend_network.clone())
        .filter(|network| !network.trim().is_empty());
    let limit = chat.and_then(|chat| {
        chat.mutation_capabilities
            .max_text_length
            .or_else(|| crate::app::known_text_limit(chat.backend_network.as_deref()))
    });
    if let (Some(limit), Content::Text { text, .. }) = (limit, &message.content) {
        let length = text.chars().count();
        if length > limit as usize {
            return Some(NotSent::TooLong {
                network,
                limit,
                length,
            });
        }
    }
    Some(if message.refused {
        NotSent::Refused { network }
    } else {
        NotSent::Retry
    })
}

/// The footer's words for a message that was not sent.
fn not_sent_label(locale: crate::i18n::Locale, message: &Message, reason: &NotSent) -> String {
    use crate::i18n::gettext;
    match reason {
        NotSent::Retry if matches!(message.content, Content::Text { .. }) => {
            gettext(locale, "Not sent · Try again").into_owned()
        }
        NotSent::Retry | NotSent::Refused { .. } => gettext(locale, "Not sent").into_owned(),
        NotSent::TooLong {
            network: Some(network),
            limit,
            ..
        } => gettext(
            locale,
            "Not sent: too long for {network} ({limit} characters)",
        )
        .replace("{network}", network)
        .replace("{limit}", &limit.to_string()),
        NotSent::TooLong {
            network: None,
            limit,
            ..
        } => gettext(locale, "Not sent: too long ({limit} characters)")
            .replace("{limit}", &limit.to_string()),
    }
}

/// What the footer's hover says, and what a screen reader reads.
fn not_sent_hint(locale: crate::i18n::Locale, reason: &NotSent) -> String {
    use crate::i18n::gettext;
    match reason {
        NotSent::Retry => NOT_SENT_HINT.to_owned(),
        NotSent::Refused {
            network: Some(network),
        } => gettext(
            locale,
            "{network} did not accept this message, and sending it again will not change that. Discard it from its menu to get the text back.",
        )
        .replace("{network}", network),
        NotSent::Refused { network: None } => gettext(
            locale,
            "This message was not accepted, and sending it again will not change that. Discard it from its menu to get the text back.",
        )
        .into_owned(),
        NotSent::TooLong {
            network: Some(network),
            limit,
            length,
        } => gettext(
            locale,
            "{network} takes up to {limit} characters in a message; this one has {length}. Discard it from its menu to get the text back, then shorten or split it.",
        )
        .replace("{network}", network)
        .replace("{limit}", &limit.to_string())
        .replace("{length}", &length.to_string()),
        NotSent::TooLong {
            network: None,
            limit,
            length,
        } => gettext(
            locale,
            "This chat takes up to {limit} characters in a message; this one has {length}. Discard it from its menu to get the text back, then shorten or split it.",
        )
        .replace("{limit}", &limit.to_string())
        .replace("{length}", &length.to_string()),
    }
}

/// Width of the message footer, including the room its marks take.
fn footer_width(
    ui: &egui::Ui,
    locale: crate::i18n::Locale,
    message: &Message,
    chat: Option<&Chat>,
    starred: bool,
    pinned: bool,
    saved: bool,
) -> f32 {
    let font = theme::regular(11.0);
    let time = clock_width(ui, locale, message);
    let edited = if message.edited {
        ui.painter()
            .layout_no_wrap("edited".to_owned(), font, Color32::WHITE)
            .size()
            .x
            + 4.0
    } else {
        0.0
    };
    let not_sent = if let Some(reason) = not_sent_reason(message, chat) {
        ui.painter()
            .layout_no_wrap(
                not_sent_label(locale, message, &reason),
                theme::medium(11.0),
                Color32::WHITE,
            )
            .size()
            .x
            + 6.0
    } else {
        0.0
    };
    // Only a message that carries a mark reserves its slot, as WhatsApp does:
    // a plain footer is the clock and the ticks alone. Starring or pinning
    // grows that bubble's footer by one slot each.
    let marks = if starred { FOOTER_MARK_SLOT } else { 0.0 }
        + if pinned { FOOTER_MARK_SLOT } else { 0.0 }
        + if saved { FOOTER_MARK_SLOT } else { 0.0 };
    time + edited + not_sent + if message.from_me { 19.0 } else { 0.0 } + marks
}

/// Whether the message's time and ticks sit over its picture rather than
/// on a line of their own: a picture without a caption, as in WhatsApp.
fn time_over_picture(message: &Message) -> bool {
    matches!(message.content, Content::Image { caption: None, .. })
}

/// The ticks a message in this view shows (see [`display_delivery`]).
fn shown_delivery(view: &View<'_>, message: &Message) -> Delivery {
    display_delivery(
        message.status,
        message.from_me,
        view.chat.kind,
        view.account_receipts_off,
    )
}

/// A DM read receipt is not visible in WhatsApp when our account has read
/// receipts off. Keep the archived status intact, but match that display here.
pub(super) fn display_delivery(
    status: Delivery,
    from_me: bool,
    chat_kind: crate::model::ChatKind,
    account_receipts_off: bool,
) -> Delivery {
    if account_receipts_off
        && chat_kind == crate::model::ChatKind::Direct
        && from_me
        && status == Delivery::Read
    {
        Delivery::Delivered
    } else {
        status
    }
}

/// Whether a picture stands without a bubble, as Messages draws a photo
/// with nothing else in its message: it takes the bubble's round shape
/// itself. A quote or the forwarded label keeps the bubble around it.
fn bare_picture(palette: &Palette, message: &Message) -> bool {
    palette.bubbles == theme::BubbleStyle::Messages
        && time_over_picture(message)
        && message.quoted.is_none()
        && !message.forwarded
}

/// How round a picture's corners are: a bubble's, when it has none.
fn picture_radius(palette: &Palette, message: &Message) -> f32 {
    if bare_picture(palette, message) {
        f32::from(widgets::MESSAGES_BUBBLE_RADIUS)
    } else {
        6.0
    }
}

/// Where a message's time and ticks were drawn, for layout tests.
pub fn footer_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("footer")
}

/// Source identity for received messages; source and receipts for sent ones.
fn has_message_info(message: &Message) -> bool {
    !matches!(message.content, Content::Revoked)
        && (!message.from_me
            || !matches!(
                message.status,
                Delivery::None | Delivery::Pending | Delivery::Failed
            ))
}

/// Clicking our time and ticks opens "Message info", as in WhatsApp.
fn status_opens_info(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    status: Rect,
    actions: &mut Vec<Action>,
) {
    if !has_message_info(message) {
        return;
    }
    let label = crate::i18n::gettext(view.locale, "Message info");
    let response = ui.interact(
        status.expand(2.0),
        ui.id().with(("status", &message.id)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(&*label);
    if response.clicked() {
        actions.push(Action::ShowDialog(Dialog::MessageInfo {
            chat: message.chat.clone(),
            message: message.id.clone(),
        }));
    }
}

fn not_sent(message: &Message) -> bool {
    message.from_me && message.status == Delivery::Failed
}

/// Only the final consecutive same-source, same-sender bubble gets a clock.
/// Calendar-day boundaries also end a run.
pub(crate) fn last_minute_in_run(message: &Message, next: Option<&Message>) -> bool {
    next.is_none_or(|next| {
        message.chat != next.chat
            || !same_run(message, next)
            || crate::util::day_key(message.timestamp) != crate::util::day_key(next.timestamp)
    })
}

#[cfg(test)]
fn group_footer_rect(bubble: Rect, width: f32, own: bool) -> Rect {
    let x = if own {
        bubble.right() - width
    } else {
        bubble.left()
    };
    Rect::from_min_size(pos2(x, bubble.bottom() + 3.0), vec2(width, FOOTER_HEIGHT))
}

/// Paints the clock/status strip, including an explicit externally supplied slot.
#[allow(clippy::too_many_arguments)]
fn footer(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    slot: Option<Rect>,
    starred: bool,
    pinned: bool,
    saved: bool,
    actions: &mut Vec<Action>,
) {
    let palette = &view.palette;
    let font = theme::regular(11.0);
    let time = ui.painter().layout_no_wrap(
        if view.show_timestamp {
            crate::util::clock(message.timestamp)
        } else {
            String::new()
        },
        font.clone(),
        palette.secondary,
    );
    let edited = message.edited.then(|| {
        ui.painter()
            .layout_no_wrap("edited".to_owned(), font, palette.dim)
    });
    // A red dot alone does not say what went wrong or what to do. The word
    // uses the text colour: the danger red on an outgoing bubble is too faint
    // to read, and the red icon beside it already carries the alarm.
    // A retry is offered only where sending again can work; otherwise the
    // label says why it cannot.
    let reason = not_sent_reason(message, Some(view.chat));
    let failed = reason.as_ref().map(|reason| {
        ui.painter().layout_no_wrap(
            not_sent_label(view.locale, message, reason),
            theme::medium(11.0),
            palette.text,
        )
    });
    let status = shown_delivery(view, message);
    let has_tick = message.from_me
        && !matches!(status, Delivery::None | Delivery::Unknown)
        && (!view.hide_grouped_status || not_sent(message));
    let tick_width = if has_tick { 19.0 } else { 0.0 };
    let scheduled_width = scheduled_mark_width(view, message);
    let width = scheduled_width
        + time.size().x
        + edited.as_ref().map_or(0.0, |galley| galley.size().x + 4.0)
        + failed.as_ref().map_or(0.0, |galley| galley.size().x + 6.0)
        + tick_width;
    let rect = match slot {
        Some(slot) => slot,
        None => {
            let row_width = ui.min_rect().width().max(width);
            let (rect, _) = ui.allocate_exact_size(vec2(row_width, 15.0), Sense::hover());
            rect
        }
    };
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            footer_id(&message.chat, &message.id),
            Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max),
        );
    });
    ui.interact(
        rect,
        ui.id().with(("timestamp", &message.id)),
        Sense::hover(),
    )
    .on_hover_text(crate::util::full_stamp(message.timestamp));
    let mut x = rect.right();
    if has_tick {
        let ticks = Rect::from_center_size(pos2(x - 7.5, rect.center().y), Vec2::splat(15.0));
        widgets::ticks(ui, palette, ticks, status);
    }
    x -= tick_width;
    x -= time.size().x;
    ui.painter().galley(
        pos2(x, rect.center().y - time.size().y / 2.0),
        time,
        palette.secondary,
    );
    let status = Rect::from_x_y_ranges(
        x..=rect.right(),
        rect.center().y - 7.5..=rect.center().y + 7.5,
    );
    status_opens_info(ui, view, message, status, actions);
    if scheduled_width > 0.0 {
        x -= scheduled_width;
        let mark = Rect::from_center_size(
            pos2(x + FOOTER_MARK / 2.0, rect.center().y),
            Vec2::splat(FOOTER_MARK),
        );
        theme::paint_icon(ui, Icon::Clock, mark, FOOTER_MARK, palette.secondary);
        ui.interact(
            mark,
            ui.id().with(("scheduled-sent", &message.id)),
            Sense::hover(),
        )
        .on_hover_text(crate::i18n::gettext(view.locale, "Sent on a schedule"));
    }
    if pinned {
        // Left of the clock, in the room `footer_width` counted for it.
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::Pin,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, rect.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            palette.secondary,
        );
    }
    if let Some(edited) = edited {
        x -= edited.size().x + 4.0;
        ui.painter().galley(
            pos2(x, rect.center().y - edited.size().y / 2.0),
            edited,
            palette.dim,
        );
    }
    if let Some(failed) = failed {
        x -= failed.size().x + 6.0;
        let label = Rect::from_min_size(
            pos2(x, rect.center().y - failed.size().y / 2.0),
            failed.size(),
        );
        ui.painter().galley(label.min, failed, palette.text);
        // Explain on hover and to screen readers; hovering takes no clicks
        // from the bubble.
        let status = Rect::from_min_max(label.min, pos2(rect.right(), label.max.y));
        let response = ui.interact(
            status,
            ui.id().with(("not-sent", &message.id)),
            Sense::hover(),
        );
        let reason = reason.unwrap_or(NotSent::Retry);
        let hint = not_sent_hint(view.locale, &reason);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, hint.as_str())
        });
        response.on_hover_text(hint.as_str());
        if reason == NotSent::Retry
            && let Some((text, mentions)) = restorable_text(view, message)
        {
            let retry = ui
                .interact(
                    status,
                    ui.id().with(("retry-text", &message.id)),
                    Sense::click(),
                )
                .on_hover_text(
                    crate::i18n::gettext(view.locale, "Restore text to an empty composer for review. Send it yourself; existing drafts are never replaced."),
                );
            retry.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    crate::i18n::gettext(view.locale, "Restore failed text to composer"),
                )
            });
            if retry.clicked() {
                actions.push(Action::PrefillComposer {
                    chat: message.chat.clone(),
                    text,
                    mentions,
                });
            }
        }
    }
    if saved {
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::Bookmark,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, rect.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            palette.secondary,
        );
    }
    if starred {
        x -= FOOTER_MARK_SLOT;
        theme::paint_icon(
            ui,
            Icon::StarFill,
            Rect::from_center_size(
                pos2(x + FOOTER_MARK / 2.0, rect.center().y),
                Vec2::splat(FOOTER_MARK),
            ),
            FOOTER_MARK,
            FOOTER_STAR,
        );
    }
}

/// How far the hover outline stops short of a reaction chip on the bubble edge.
const HOVER_OUTLINE_CHIP_GAP: f32 = 8.0;

/// What is left of `rect` after cutting `cut` out of it: up to four disjoint
/// pieces, so a stroke drawn through each never blends twice.
fn subtract_rect(rect: Rect, cut: Rect) -> Vec<Rect> {
    if !rect.intersects(cut) {
        return vec![rect];
    }
    let cut = cut.intersect(rect);
    let mut pieces = Vec::with_capacity(4);
    if cut.min.x > rect.min.x {
        pieces.push(Rect::from_min_max(rect.min, pos2(cut.min.x, rect.max.y)));
    }
    if cut.max.x < rect.max.x {
        pieces.push(Rect::from_min_max(pos2(cut.max.x, rect.min.y), rect.max));
    }
    if cut.min.y > rect.min.y {
        pieces.push(Rect::from_min_max(
            pos2(cut.min.x, rect.min.y),
            pos2(cut.max.x, cut.min.y),
        ));
    }
    if cut.max.y < rect.max.y {
        pieces.push(Rect::from_min_max(
            pos2(cut.min.x, cut.max.y),
            pos2(cut.max.x, rect.max.y),
        ));
    }
    pieces
}

/// The clip pieces to draw the hover outline through: the whole visible area
/// minus a gap around every chip that touches the outline.
fn outline_clip_pieces(bounds: Rect, outline: Rect, chips: &[Rect]) -> Vec<Rect> {
    let mut pieces = vec![bounds];
    for chip in chips {
        let zone = chip.expand(HOVER_OUTLINE_CHIP_GAP);
        if !zone.intersects(outline) {
            continue;
        }
        pieces = pieces
            .into_iter()
            .flat_map(|piece| subtract_rect(piece, zone))
            .collect();
    }
    pieces
}

/// Half the hover target outline's stroke: the covering bubble's silhouette
/// grows by this much, so no part of the stroke lands on that bubble.
const HOVER_OUTLINE_HALF_WIDTH: f32 = 1.0;

/// The parts of the closed outline `path` that run outside `cover`, as open
/// polylines in path order, or `None` when the cover misses the outline.
/// Edges are walked in steps of at most half a point, so a cut lands within
/// half a point of the cover's edge.
fn uncovered_runs(path: &[egui::Pos2], cover: &[egui::Pos2]) -> Option<Vec<Vec<egui::Pos2>>> {
    let mut samples = Vec::new();
    for (index, &start) in path.iter().enumerate() {
        let end = path[(index + 1) % path.len()];
        let steps = ((end - start).length() / 0.5).ceil().max(1.0) as usize;
        samples.extend((0..steps).map(|step| start + (end - start) * (step as f32 / steps as f32)));
    }
    let covered: Vec<bool> = samples
        .iter()
        .map(|&point| polygon_contains(cover, point))
        .collect();
    // Start the walk on a covered sample, so every run ends where it is cut.
    let first = covered.iter().position(|&hidden| hidden)?;
    let mut runs = Vec::new();
    let mut run = Vec::new();
    for offset in 1..=samples.len() {
        let index = (first + offset) % samples.len();
        if covered[index] {
            if run.len() > 1 {
                runs.push(std::mem::take(&mut run));
            }
            run.clear();
        } else {
            run.push(samples[index]);
        }
    }
    Some(runs)
}

/// Even-odd point-in-polygon test.
fn polygon_contains(polygon: &[egui::Pos2], point: egui::Pos2) -> bool {
    let mut inside = false;
    for (index, &a) in polygon.iter().enumerate() {
        let b = polygon[(index + polygon.len() - 1) % polygon.len()];
        if (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x
        {
            inside = !inside;
        }
    }
    inside
}

/// A given-reaction chip is a compact pill like WhatsApp's, a little taller
/// than the hover reaction control (owner's review of the 26 pt chips).
const GIVEN_REACTION_HEIGHT: f32 = 30.0;
/// Horizontal padding, both sides together, around a chip's emoji and count.
const GIVEN_REACTION_PADDING_X: f32 = 11.5;
/// Twice the ring width, so a chip's outside-stroked ring never covers a
/// neighbour chip's fill.
const GIVEN_REACTION_GAP: f32 = 2.0 * GIVEN_REACTION_RING;
/// The reaction row sits this far inside the bubble's right border, so a chip
/// overlaps the bottom edge near the corner like WhatsApp's instead of
/// sitting on the rounded corner and the tail (#613).
pub(crate) const GIVEN_REACTION_INSET: f32 = 8.0;
/// An attached reaction chip crosses the bubble's bottom edge by this much,
/// under half its height; a padded bubble grows the same extra bottom
/// margin, so the chip covers only empty margin, never content (sketch R3).
pub(crate) const GIVEN_REACTION_TUCK: f32 = 12.0;
/// Half the chip's height, so it reads as a pill.
const GIVEN_REACTION_RADIUS: f32 = GIVEN_REACTION_HEIGHT / 2.0;
/// Width of the chat-background ring that cuts an attached chip's
/// silhouette out of the bubble it rides on (sketch R3).
const GIVEN_REACTION_RING: f32 = 2.5;
/// Least clearance between a footer sharing the reaction row and the
/// first chip (the clock joins the row only with room).
const REACTION_FOOTER_GAP: f32 = 8.0;

fn reaction_row_width(ui: &egui::Ui, view: &View<'_>, message: &Message) -> f32 {
    let mut counts = std::collections::BTreeMap::new();
    for reaction in &message.reactions {
        *counts.entry(&reaction.emoji).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(emoji, count)| {
            widgets::reaction_line(ui, emoji, count, view.palette.text)
                .size()
                .x
                + GIVEN_REACTION_PADDING_X
        })
        .reduce(|total, width| total + GIVEN_REACTION_GAP + width)
        .unwrap_or(0.0)
}

/// `body` is the bubble the chips ride on, which their tooltips keep off.
fn reactions(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    body: Option<Rect>,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let mut counts: Vec<(String, u32, bool, Vec<String>)> = Vec::new();
    for reaction in &message.reactions {
        let who = if reaction.from_me {
            "You".to_owned()
        } else {
            (view.names_or)(&reaction.sender, None)
        };
        match counts
            .iter_mut()
            .find(|(emoji, _, _, _)| *emoji == reaction.emoji)
        {
            Some((_, count, mine, names)) => {
                *count += 1;
                *mine |= reaction.from_me;
                names.push(who);
            }
            None => counts.push((reaction.emoji.clone(), 1, reaction.from_me, vec![who])),
        }
    }
    ui.spacing_mut().item_spacing.x = GIVEN_REACTION_GAP;
    // Count text must read on the chip's bubble-tone surface.
    let on_bubble = palette.on_bubble(message.from_me);
    for (emoji, count, mine, names) in counts {
        let line = widgets::reaction_line(ui, &emoji, count as usize, on_bubble.text);
        let size = vec2(
            line.size().x + GIVEN_REACTION_PADDING_X,
            GIVEN_REACTION_HEIGHT,
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                bubble_id(&message.chat, &message.id).with(("reaction", &emoji)),
                rect,
            )
        });
        if ui.is_rect_visible(rect) {
            // Same-tone chip: the bubble's own surface, nudged toward the
            // accent only for our chosen reaction. Every chip keeps the same
            // rect, so the marker never moves or resizes its hit target.
            let fill = if message.from_me {
                palette.bubble_out
            } else {
                palette.bubble_in
            };
            let fill = if mine {
                theme::tinted_strength(fill, palette.accent, 0.30)
            } else {
                fill
            };
            ui.painter().rect_filled(rect, GIVEN_REACTION_RADIUS, fill);
            // The chat-background ring cuts the chip's silhouette out of the
            // bubble where they overlap; over the background it disappears.
            ui.painter().rect_stroke(
                rect,
                GIVEN_REACTION_RADIUS,
                Stroke::new(GIVEN_REACTION_RING, view.chat_background),
                egui::StrokeKind::Outside,
            );
            line.paint(ui, rect.center() - line.size() / 2.0, on_bubble.text);
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        tooltip(
            ui,
            &response,
            super::reply_threads::TipPlace::Beside {
                keep_off: rect,
                body: body.map(|body| (body, message.from_me)),
            },
            &names.join(", "),
            None,
            palette.secondary,
        );
        if response.clicked() {
            // Clicking our reaction removes it; clicking another adds it.
            actions.push(Action::React {
                chat: view.chat.id.clone(),
                message: message.id.clone(),
                emoji: if mine { String::new() } else { emoji },
            });
        }
    }
}

const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// Our existing reaction to a message.
pub(crate) fn own_reaction(message: &Message) -> Option<&str> {
    message
        .reactions
        .iter()
        .find(|reaction| reaction.from_me)
        .map(|reaction| reaction.emoji.as_str())
}

/// Emoji to send for a reaction choice: empty string removes our current one.
pub(crate) fn reaction_choice(current: Option<&str>, emoji: &str) -> String {
    if current == Some(emoji) {
        String::new()
    } else {
        emoji.to_owned()
    }
}

/// Width a message menu needs: its longest entry, or the quick-reaction row
/// when that is wider. Both the bubble and a starred row use it, so the two
/// menus come out the same size.
pub(crate) fn menu_width(
    ui: &egui::Ui,
    locale: crate::i18n::Locale,
    reaction_emoji: &[(String, u32)],
    pinned: &[String],
    message: &Message,
) -> f32 {
    let quick = quick_reactions(message, reaction_emoji, pinned).len() as f32 + 1.0;
    let labels = message_menu_labels(locale);
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    widgets::menu_width(ui, &refs, true).max(quick * 36.0 + 12.0)
}

/// Every label the menu of a message other than a call can show, in `locale`.
/// The menu is as wide as the longest one, and which one that is depends on
/// the language: a label left out here is cut when its translation is the
/// longest.
fn message_menu_labels(locale: crate::i18n::Locale) -> Vec<String> {
    use crate::i18n::gettext;
    [
        gettext(locale, "React…"),
        gettext(locale, "More…"),
        gettext(locale, "Reply"),
        gettext(locale, "Reply privately"),
        gettext(locale, "Quick Replies"),
        gettext(locale, "Star"),
        gettext(locale, "Unstar"),
        gettext(locale, "Forward"),
        gettext(locale, "Needs me"),
        gettext(locale, "Clear Needs me"),
        gettext(locale, "Open in the viewer"),
        gettext(locale, "Transcription language…"),
        gettext(locale, "Playback speed 1x"),
        gettext(locale, "Playback speed 1.25x"),
        gettext(locale, "Playback speed 1.5x"),
        gettext(locale, "Playback speed 1.75x"),
        gettext(locale, "Playback speed 2x"),
        gettext(locale, "Select"),
        gettext(locale, "Copy text"),
        gettext(locale, "Copy URL to clipboard"),
        gettext(locale, "Edit"),
        gettext(locale, "Delete for everyone"),
        gettext(locale, "Delete for me"),
        gettext(locale, "Hide in Solmu"),
        gettext(locale, "Add to favorites"),
        gettext(locale, "Open in system player"),
        gettext(locale, "Open file"),
        gettext(locale, "Copy image"),
        gettext(locale, "Save as…"),
        gettext(locale, "Save all…"),
        gettext(locale, "Show in folder"),
        gettext(locale, "Downloading…"),
        gettext(locale, "Download"),
        gettext(locale, "Message info"),
        gettext(locale, "Reload earlier messages"),
        gettext(locale, "Copy message ID"),
    ]
    .into_iter()
    .map(|label| label.into_owned())
    .collect()
}

/// Where a message menu was opened from. A starred row has no composer, no
/// selection bar, and no revoke window of its own, so the entries that need one
/// ask for the chat to be opened at the message first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuOrigin {
    Chat,
    List,
}

/// How a left-list row's message is marked, for the menu's Star label.
#[derive(Clone, Copy)]
pub(crate) struct Marks {
    pub starred: bool,
}

/// The message menu for a row drawn outside the conversation: the starred
/// list. It is the chat's own menu, with the marks the list already knows, so
/// both places offer exactly the same entries.
pub(crate) fn list_menu(
    app: &App,
    ui: &mut egui::Ui,
    chat: &Chat,
    message: &Message,
    marks: Marks,
    actions: &mut Vec<Action>,
) {
    let stars: HashSet<String> = marks
        .starred
        .then(|| message.id.clone())
        .into_iter()
        .collect();
    let saved_set: HashSet<String> =
        crate::saved::ids_in(&app.settings.beeper.saved, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let avatars = HashMap::new();
    let keyboard_navigation = std::cell::Cell::new(false);
    let hidden_ids: HashSet<String> =
        crate::hidden_messages::ids_in(&app.settings.beeper.hidden_messages, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let view = View {
        scheduled: app.scheduled_messages.as_deref(),
        pending_media: None,
        link_menu_owner: None,
        editing: None,
        replying: None,
        edit_preview: None,
        sender_hue: None,
        hide_grouped_status: false,
        show_timestamp: true,
        footer_right: None,
        neighbour_width: None,
        covered: None,
        palette: app.conversation_palette(),
        chat_background: app.conversation_wallpaper().color,
        chat_palette: app.conversation_palette(),
        locale: app.locale,
        chat,
        me: app.me.as_deref(),
        preview_worker: app.link_previews.as_ref(),
        local_previews: false,
        auto_previews: false,
        clean_links: app.settings.remove_link_tracking,
        transcriber: app.transcript_reader(),
        transcription_account: &app.account().id.0,
        auto_download: app.settings.auto_download,
        connected: app.link.is_connected(),
        poll_voting: &app.poll_voting,
        interactive_pending: &app.interactive_sending,
        // Nothing scrolls, highlights, or selects in a list row.
        anchor: None,
        open_menu: None,
        reaction: None,
        reaction_menu: false,
        reaction_emoji: &app.settings.reaction_emoji,
        pinned_reactions: &app.settings.pinned_reactions,
        keyboard_navigation: &keyboard_navigation,
        names_or: &names_or,
        mention_names: &mention_names,
        avatars: &avatars,
        contacts: &app.contacts,
        now: crate::util::now(),
        // A row drawn outside the conversation holds still.
        animate: false,
        player: &app.player,
        voice_speed: app.voice_speed_in(Some(&chat.id)),
        video: &app.video,
        account_receipts_off: app.account_receipts_off,
        copy_rows: Some(app.copy_rows.as_ref()),
        selecting: false,
        motion_playing: None,
        starred: marks.starred.then_some(&stars),
        saved: Some(&saved_set),
        hidden: Some(&hidden_ids),
        pins: app.pins.get(&message.chat),
        pin_notices: &[],
    };
    context_menu(ui, &view, message, MenuOrigin::List, actions);
}

/// Same initial height heuristic used by the ordinary transcript, plus linked source/reply rows.
pub(crate) fn linked_estimated_height(message: &Message, width: f32) -> f32 {
    // The network icon rides the bubble's row; only the rare day header
    // adds a line, and the height cache absorbs it.
    estimated_height(message, width, false, 0) + 8.0
}
/// Linked timelines use the very same bubble/media renderer as ordinary chats.
#[allow(clippy::too_many_arguments)]
pub(crate) fn linked_bubble(
    app: &App,
    ui: &mut egui::Ui,
    chat: &Chat,
    message: &Message,
    previous: Option<&Message>,
    first_in_run: bool,
    show_timestamp: bool,
    footer_right: f32,
    run_width: Option<f32>,
    actions: &mut Vec<Action>,
) -> Option<egui::Rect> {
    // The message's own source network hues its bubbles; a small network
    // icon above carries it too. Text colours stay the
    // palette's, so both themes keep their contrast.
    let mut palette = app.conversation_palette();
    if let Some(tint) = chat
        .backend_network
        .as_deref()
        .and_then(crate::theme::network_tint)
    {
        palette.bubble_in = crate::theme::tinted_strength(palette.bubble_in, tint, 0.16);
        // The outgoing bubble reads as its network at a glance, not a
        // halfway hue; the stronger tint keeps the in/out bases distinct.
        palette.bubble_out = crate::theme::tinted_strength(palette.bubble_out, tint, 0.45);
    }
    let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
    let mention_names = |id: &str| app.mention_name(id);
    let avatars = HashMap::new();
    let keyboard_navigation = std::cell::Cell::new(false);
    let saved_set: HashSet<String> =
        crate::saved::ids_in(&app.settings.beeper.saved, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let hidden_ids: HashSet<String> =
        crate::hidden_messages::ids_in(&app.settings.beeper.hidden_messages, &app.later_key(chat))
            .into_iter()
            .map(str::to_owned)
            .collect();
    let view = View {
        scheduled: app.scheduled_messages.as_deref(),
        pending_media: Some(&app.pending_media),
        link_menu_owner: None,
        editing: app
            .editing
            .as_deref()
            .filter(|_| app.edit_chat().or(app.open_chat.as_deref()) == Some(chat.id.as_str())),
        replying: replying_in(app, &chat.id),
        edit_preview: app.editing.as_ref().map(|_| app.composer.as_str()),
        sender_hue: None,
        hide_grouped_status: false,
        show_timestamp,
        footer_right: Some(footer_right),
        neighbour_width: run_width,
        covered: None,
        palette,
        chat_background: app.conversation_wallpaper().color,
        chat_palette: palette,
        locale: app.locale,
        chat,
        me: app.me.as_deref(),
        preview_worker: app.link_previews.as_ref(),
        local_previews: !app.window_hidden,
        auto_previews: app.settings.auto_link_previews && app.window_focused,
        clean_links: app.settings.remove_link_tracking,
        transcriber: app.transcript_reader(),
        transcription_account: &app.account().id.0,
        auto_download: app.account().settings.auto_download,
        connected: app.link.is_connected(),
        poll_voting: &app.poll_voting,
        interactive_pending: &app.interactive_sending,
        // Nothing scrolls, highlights, or selects in a list row.
        anchor: None,
        open_menu: None,
        // When the picker was opened from the thread's pass, this pass owns
        // the target: it keeps its menu open and places it by the picker.
        reaction: app
            .reaction_target
            .as_ref()
            .filter(|_| claims_reaction(app.reaction_from_thread, true))
            .filter(|(id, _)| id == &chat.id)
            .map(|(_, message)| message.as_str()),
        reaction_menu: app.reaction_beside_menu && claims_reaction(app.reaction_from_thread, true),
        reaction_emoji: &app.settings.reaction_emoji,
        pinned_reactions: &app.settings.pinned_reactions,
        keyboard_navigation: &keyboard_navigation,
        names_or: &names_or,
        mention_names: &mention_names,
        avatars: &avatars,
        contacts: &app.contacts,
        now: crate::util::now(),
        // A row drawn outside the conversation holds still.
        animate: app.window_focused,
        player: &app.player,
        voice_speed: app.voice_speed_in(Some(&chat.id)),
        video: &app.video,
        account_receipts_off: app.account_receipts_off,
        copy_rows: Some(app.copy_rows.as_ref()),
        selecting: false,
        motion_playing: None,
        starred: app.stars.get(&message.chat),
        saved: Some(&saved_set),
        hidden: Some(&hidden_ids),
        pins: app.pins.get(&message.chat),
        pin_notices: &[],
    };
    bubble(
        ui,
        &view,
        message,
        None,
        RunPlace {
            sender_hue: None,
            show_timestamp,
            show_sender: chat.is_group() && !message.from_me,
            show_avatar: chat.is_group() && !message.from_me,
            tailed: first_in_run,
            overlap_previous: previous
                .filter(|previous| stack_pair(&view, previous, message))
                .map(|previous| bubble_id(&previous.chat, &previous.id)),
        },
        actions,
    )
    .map(|response| {
        ui.ctx()
            .data(|data| {
                data.get_temp::<Rect>(bubble_id(&message.chat, &message.id).with("painted-rect"))
            })
            .unwrap_or(response.rect)
    })
}

/// The six quick-reaction slots in order: pinned emoji keep their slot, and
/// the other slots take the most-used reactions, then the defaults, never
/// repeating a pinned or earlier emoji.
pub(crate) fn quick_slots<'a>(
    preferred: &'a [(String, u32)],
    pinned: &'a [String],
) -> Vec<&'a str> {
    let mut seen: Vec<&str> = Vec::new();
    let pins: Vec<Option<&str>> = (0..QUICK_REACTIONS.len())
        .map(|slot| {
            let pin = pinned
                .get(slot)
                .map(String::as_str)
                .filter(|emoji| emojis::get(emoji).is_some());
            match pin {
                Some(emoji) if !seen.contains(&emoji) => {
                    seen.push(emoji);
                    Some(emoji)
                }
                _ => None,
            }
        })
        .collect();
    let mut taken = seen;
    let mut candidates = preferred
        .iter()
        .map(|(emoji, _)| emoji.as_str())
        .chain(QUICK_REACTIONS.iter().copied());
    let mut list = Vec::with_capacity(QUICK_REACTIONS.len());
    for pin in pins {
        match pin {
            Some(emoji) => list.push(emoji),
            None => {
                if let Some(emoji) =
                    candidates.find(|emoji| emojis::get(emoji).is_some() && !taken.contains(emoji))
                {
                    taken.push(emoji);
                    list.push(emoji);
                }
            }
        }
    }
    list
}

/// Quick reactions plus our current reaction when needed.
pub(crate) fn quick_reactions<'a>(
    message: &'a Message,
    preferred: &'a [(String, u32)],
    pinned: &'a [String],
) -> Vec<&'a str> {
    let mut list = quick_slots(preferred, pinned);
    if let Some(mine) = own_reaction(message)
        && !list.contains(&mine)
    {
        list.push(mine);
    }
    list
}

/// The file the menu's viewer item would open, when the message has one to
/// show.
///
/// The album decides what belongs in the viewer: a sticker, a GIF or a card's
/// image is not in it, so none of them offers the item. The recorded path has
/// to still be a file: a path the archive kept after the file was deleted or
/// moved elsewhere would open a viewer with nothing to show, and the click
/// would fall back to opening a file that is not there.
fn viewer_file(message: &Message) -> Option<&Path> {
    message.content.gallery_kind()?;
    message
        .content
        .media()
        .and_then(|media| media.path.as_deref())
        .filter(|path| crate::image_preview::can_view(path) && path.is_file())
}

/// Checks every selected message's revoke eligibility with one scan of loaded history.
fn selection_can_revoke(messages: &[Message], selected: &[String], now: i64) -> bool {
    if selected.is_empty() {
        return false;
    }
    let mut remaining: std::collections::HashSet<&str> =
        selected.iter().map(String::as_str).collect();
    for message in messages {
        if remaining.remove(message.id.as_str()) {
            if !message.from_me
                || matches!(message.content, Content::Revoked)
                || now - message.timestamp > crate::app::REVOKE_WINDOW.as_secs() as i64
            {
                return false;
            }
            if remaining.is_empty() {
                return true;
            }
        }
    }
    false
}

/// Draws batch actions for the selected messages, including separate deletion choices.
fn selection_menu(
    ui: &mut egui::Ui,
    view: &View<'_>,
    messages: &[Message],
    selected: &[String],
    actions: &mut Vec<Action>,
) {
    selection_delete_items(
        ui,
        &view.palette,
        view.locale,
        &view.chat.id,
        (
            if view.chat.backend_account.is_some() {
                matches!(view.chat.mutation_capabilities.delete, Some(2))
            } else {
                selection_can_revoke(messages, selected, view.now)
            },
            view.chat
                .backend_account
                .is_some()
                .then_some(&view.chat.mutation_capabilities),
        ),
        selected,
        actions,
    );
}

/// The two ways to delete a selection, shared by the selection's context
/// menu and the selection bar's Delete menu. Each opens the confirmation.
fn selection_delete_items(
    ui: &mut egui::Ui,
    palette: &Palette,
    locale: crate::i18n::Locale,
    chat: &str,
    support: (bool, Option<&crate::model::MutationCapabilities>),
    selected: &[String],
    actions: &mut Vec<Action>,
) {
    let (can_revoke, capabilities) = support;
    for (label, for_everyone, enabled) in [
        (
            crate::i18n::gettext(locale, "Delete for everyone"),
            true,
            can_revoke,
        ),
        (
            crate::i18n::gettext(locale, "Delete for me"),
            false,
            !selected.is_empty(),
        ),
    ] {
        let advertised = capabilities.is_none_or(|caps| {
            if for_everyone {
                matches!(caps.delete, Some(2))
            } else {
                caps.delete_for_me == Some(true)
            }
        });
        if !advertised {
            continue;
        }
        if widgets::menu_item_enabled(ui, palette, Some(Icon::Trash), &label, enabled) {
            actions.push(Action::ShowDialog(Dialog::ConfirmDeleteSelection {
                chat: chat.to_owned(),
                messages: selected.to_vec(),
                for_everyone,
            }));
        }
    }
}

/// Offers actions supported by the selected message, including private replies for eligible group senders.
/// Copy targets come from source text, never the compact title or a preview's
/// normalized address. The same path covers standalone and named web links.
fn copyable_urls(text: &str) -> Vec<String> {
    markup::links(text)
        .into_iter()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .collect()
}

/// Hyperlink scope is fixed when secondary-click opens the popup.
/// Never derive actions from a shortened label or the other message links.
fn link_context_menu(ui: &mut egui::Ui, view: &View<'_>, url: &str, actions: &mut Vec<Action>) {
    let label = url.chars().take(55).collect::<String>();
    let label = if url.chars().count() > 55 {
        format!("{label}…")
    } else {
        label
    };
    ui.add(egui::Label::new(label).wrap()).on_hover_text(url);
    ui.separator();
    if widgets::menu_item(
        ui,
        &view.palette,
        None,
        &crate::i18n::gettext(view.locale, "Open link"),
    ) {
        actions.push(Action::OpenUrl(url.to_owned()));
    }
    if widgets::menu_item(
        ui,
        &view.palette,
        Some(Icon::Copy),
        &crate::i18n::gettext(view.locale, "Copy link"),
    ) {
        actions.push(Action::CopyLink(url.to_owned()));
    }
}

fn context_menu(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    origin: MenuOrigin,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let chat = &view.chat.id;
    if !matches!(message.content, Content::Revoked)
        && widgets::menu_item_bound(
            ui,
            &palette,
            Some(Icon::Reply),
            &crate::i18n::gettext(view.locale, "Reply"),
            "incoming-bridge",
        )
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::Reply(message.id.clone()));
    }
    // From the starred list the source chat is not on screen, and the
    // private reply starts from the group the reader is looking at.
    if !matches!(origin, MenuOrigin::List)
        && message.private_reply_recipient().is_some()
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Reply),
            &crate::i18n::gettext(view.locale, "Reply privately"),
        )
    {
        actions.push(Action::ReplyPrivately {
            chat: chat.clone(),
            message: message.id.clone(),
        });
    }
    if crate::app::can_select(&message.content)
        && widgets::menu_item_bound(
            ui,
            &palette,
            Some(Icon::Forward),
            &crate::i18n::gettext(view.locale, "Forward"),
            "forward-message",
        )
    {
        actions.push(Action::ShowDialog(Dialog::Forward {
            chat: chat.clone(),
            messages: vec![message.id.clone()],
        }));
    }
    // Choosing a quick reply on someone else's message opens the keyboard
    // menu on it.
    if !message.from_me
        && !matches!(message.content, Content::Revoked | Content::Call { .. })
        && matches!(origin, MenuOrigin::Chat)
        && widgets::menu_item_bound(
            ui,
            &palette,
            Some(Icon::MessageCircle),
            &crate::i18n::gettext(view.locale, "Quick Replies"),
            "message-template-menu",
        )
    {
        actions.push(Action::OpenMessageKeyMenu {
            chat: chat.clone(),
            message: message.id.clone(),
            templates: true,
        });
        ui.close();
    }
    // Choosing a quick reply sends it now, quoting this exact message.
    // It never borrows or consumes an unrelated composer draft.
    if !matches!(message.content, Content::Revoked)
        && (!matches!(origin, MenuOrigin::Chat) || message.from_me)
    {
        let quick_replies = [
            crate::i18n::gettext(view.locale, "Yes"),
            crate::i18n::gettext(view.locale, "No"),
            crate::i18n::gettext(view.locale, "Later"),
        ];
        let items: Vec<&str> = quick_replies.iter().map(|text| text.as_ref()).collect();
        let label = crate::i18n::gettext(view.locale, "Quick Replies");
        widgets::submenu(ui, &palette, Icon::MessageCircle, &label, &items, |ui| {
            for text in &quick_replies {
                if widgets::menu_item(ui, &palette, None, text.as_ref()) {
                    actions.push(Action::SendQuickReply {
                        member: crate::flat_groups::Member {
                            account: view.transcription_account.to_owned(),
                            origin: view.chat.backend_origin.clone(),
                            bridge_account: view.chat.backend_account.clone(),
                            chat: chat.clone(),
                        },
                        message: message.id.clone(),
                        text: text.to_string(),
                    });
                    ui.close();
                }
            }
        });
    }
    widgets::menu_separator(ui, &palette);
    let saved = view.saved.is_some_and(|ids| ids.contains(&message.id));
    let saved_label = if saved {
        crate::i18n::gettext(view.locale, "Clear Needs me")
    } else {
        crate::i18n::gettext(view.locale, "Needs me")
    };
    // A local bookmark: the message stays put, nothing is starred or pinned
    // on the account, and saving never marks the chat read.
    if !matches!(message.content, Content::Revoked)
        && view.saved.is_some()
        && widgets::menu_item_bound(
            ui,
            &palette,
            Some(Icon::Bookmark),
            &saved_label,
            "message-save",
        )
    {
        actions.push(Action::SetSaved {
            chat: chat.clone(),
            message: message.id.clone(),
            saved: !saved,
        });
        ui.close();
    }
    let starred = view.starred.is_some_and(|ids| ids.contains(&message.id));
    let star_label = if starred {
        crate::i18n::gettext(view.locale, "Unstar")
    } else {
        crate::i18n::gettext(view.locale, "Star")
    };
    if !matches!(message.content, Content::Revoked)
        && widgets::menu_item_bound(ui, &palette, Some(Icon::Star), &star_label, "message-star")
    {
        actions.push(Action::SetStar {
            chat: chat.clone(),
            message: message.id.clone(),
            starred: !starred,
        });
        ui.close();
    }
    let pinned = view.pins.is_some_and(|ids| ids.contains(&message.id));
    let pin_label = if pinned {
        crate::i18n::gettext(view.locale, "Unpin message")
    } else {
        crate::i18n::gettext(view.locale, "Pin message")
    };
    if message_pins_supported()
        && !matches!(message.content, Content::Revoked)
        && widgets::menu_item_bound(ui, &palette, Some(Icon::Pin), &pin_label, "message-pin")
    {
        actions.push(Action::SetMessagePinned {
            chat: chat.clone(),
            message: message.id.clone(),
            pinned: !pinned,
        });
    }
    widgets::menu_separator(ui, &palette);
    // The full picker; the quick six react from the hover bar and the grid.
    if !matches!(message.content, Content::Revoked)
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Smile),
            &crate::i18n::gettext(view.locale, "React…"),
        )
    {
        actions.push(Action::OpenReactionPicker {
            chat: chat.clone(),
            message: message.id.clone(),
            beside_menu: true,
            from_thread: in_thread_pass(),
        });
        ui.close();
    }
    // A photo opens the viewer on its own click; a clip plays in its bubble
    // there, so this is how the album is reached from a chat that holds no
    // pictures.
    if let Some(path) = viewer_file(message)
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Maximize),
            &crate::i18n::gettext(view.locale, "Open in the viewer"),
        )
    {
        actions.push(Action::PreviewImage {
            path: path.to_owned(),
            chat: chat.clone(),
            message: message.id.clone(),
            card: None,
        });
    }
    // A voice note can be transcribed in a language of its own instead of
    // the global transcription language.
    if matches!(
        message.content,
        Content::Audio {
            voice_note: true,
            ..
        }
    ) && widgets::menu_item(
        ui,
        &palette,
        Some(Icon::Mic),
        &crate::i18n::gettext(view.locale, "Transcription language…"),
    ) {
        actions.push(Action::ShowDialog(Dialog::TranscriptionLanguage {
            chat: chat.clone(),
            message: message.id.clone(),
        }));
    }
    if crate::app::can_select(&message.content)
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Check),
            &crate::i18n::gettext(view.locale, "Select"),
        )
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::SelectMessage(message.id.clone()));
    }
    let text = match &message.content {
        Content::Text { text, .. } | Content::Interactive { text, .. } => Some(text.clone()),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => caption.clone(),
        Content::Location {
            latitude,
            longitude,
            ..
        }
        | Content::LiveLocation {
            latitude,
            longitude,
            ..
        } => Some(format!("{latitude},{longitude}")),
        Content::Contact { vcard, .. } => Some(vcard.clone()),
        _ => None,
    };
    let urls = text.as_deref().map(copyable_urls).unwrap_or_default();
    let copy_url = crate::i18n::gettext(view.locale, "Copy URL to clipboard");
    if urls.len() == 1 {
        if widgets::menu_item(ui, &palette, Some(Icon::Copy), &copy_url) {
            actions.push(Action::CopyLink(urls[0].clone()));
        }
    } else if !urls.is_empty() {
        ui.menu_button(copy_url.as_ref(), |ui| {
            for (index, url) in urls.iter().enumerate() {
                let label = crate::i18n::gettext(view.locale, "Link {number}")
                    .replace("{number}", &(index + 1).to_string());
                let response = ui.button(label).on_hover_text(url);
                if response.clicked() {
                    actions.push(Action::CopyLink(url.clone()));
                    ui.close();
                }
            }
        });
    }
    if let Some(text) = text
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Copy),
            &crate::i18n::gettext(view.locale, "Copy text"),
        )
    {
        let mentions = mentions_of(view, message);
        actions.push(Action::CopyText(markup::plain(&text, &mentions)));
    }
    if view.chat.backend_account.is_some()
        && let Content::Text { text, .. } = &message.content
        && widgets::menu_item(ui, &palette, Some(Icon::Copy), "Translate locally...")
    {
        actions.push(Action::TranslateLocally(text.clone()));
    }
    let age = view.now - message.timestamp;
    // A message that never went out has nothing on the network to edit or
    // delete: it is discarded here instead.
    let never_sent = not_sent(message);
    let can_edit = !never_sent
        && crate::app::edit_window(view.chat.backend_network.as_deref()).is_some_and(|window| {
            message.from_me
                && matches!(message.content, Content::Text { .. })
                && age <= window.as_secs() as i64
        });
    let can_revoke = !never_sent
        && if view.chat.backend_account.is_some() {
            view.chat
                .mutation_capabilities
                .delete_refusal(true, message.from_me, message.timestamp, view.now)
                .is_none()
        } else {
            message.from_me
                && !matches!(message.content, Content::Revoked)
                && age <= crate::app::REVOKE_WINDOW.as_secs() as i64
        };
    if can_edit
        && widgets::menu_item_bound(
            ui,
            &palette,
            Some(Icon::Pencil),
            &crate::i18n::gettext(view.locale, "Edit"),
            "message-edit",
        )
    {
        if matches!(origin, MenuOrigin::List) {
            actions.push(Action::OpenMessage {
                chat: chat.clone(),
                message: message.id.clone(),
            });
        }
        actions.push(Action::Edit(message.id.clone()));
    }
    if can_revoke
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Trash),
            &crate::i18n::gettext(view.locale, "Delete for everyone"),
        )
    {
        actions.push(Action::ShowDialog(Dialog::ConfirmDeleteMessage {
            chat: view.chat.id.clone(),
            message: message.id.clone(),
            for_everyone: true,
        }));
    }
    if never_sent
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Trash),
            &crate::i18n::gettext(view.locale, "Discard"),
        )
    {
        let (text, mentions) = restorable_text(view, message).unzip();
        actions.push(Action::DiscardUnsent {
            chat: view.chat.id.clone(),
            id: message.id.clone(),
            text,
            mentions: mentions.unwrap_or_default(),
        });
    }
    if !never_sent
        && (view.chat.backend_account.is_none()
            || view.chat.mutation_capabilities.delete_for_me == Some(true))
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::EyeOff),
            &crate::i18n::gettext(view.locale, "Delete for me"),
        )
    {
        actions.push(Action::ShowDialog(Dialog::ConfirmDeleteMessage {
            chat: view.chat.id.clone(),
            message: message.id.clone(),
            for_everyone: false,
        }));
    }
    if let Content::Sticker { media, .. } = &message.content
        && let Some(path) = &media.path
        && widgets::menu_item(
            ui,
            &palette,
            Some(Icon::Star),
            &crate::i18n::gettext(view.locale, "Add to favorites"),
        )
    {
        actions.push(Action::SaveSticker(path.clone()));
    }
    if let Some(media) = message.content.media() {
        match &media.path {
            Some(path) => {
                let open = if matches!(message.content, Content::Video { gif: false, .. }) {
                    crate::i18n::gettext(view.locale, "Open in system player")
                } else {
                    crate::i18n::gettext(view.locale, "Open file")
                };
                if widgets::menu_item(ui, &palette, Some(Icon::ExternalLink), &open) {
                    actions.push(Action::OpenFile(path.clone()));
                }
                if matches!(message.content, Content::Image { .. })
                    && widgets::menu_item(
                        ui,
                        &palette,
                        Some(Icon::Copy),
                        &crate::i18n::gettext(view.locale, "Copy image"),
                    )
                {
                    actions.push(Action::CopyImage(path.clone()));
                }
                if widgets::menu_item(
                    ui,
                    &palette,
                    Some(Icon::Download),
                    &crate::i18n::gettext(view.locale, "Save as…"),
                ) {
                    actions.push(Action::SaveAttachmentAs {
                        path: path.clone(),
                        name: attachment_name(Some(&message.content), path),
                    });
                }
                if let Some(folder) = path.parent()
                    && widgets::menu_item(
                        ui,
                        &palette,
                        Some(Icon::FileText),
                        &crate::i18n::gettext(view.locale, "Show in folder"),
                    )
                {
                    actions.push(Action::OpenFolder(folder.to_path_buf()));
                }
            }
            None => {
                let downloading = matches!(media.state, MediaState::Downloading);
                if widgets::menu_item_enabled(
                    ui,
                    &palette,
                    Some(Icon::Download),
                    &if downloading {
                        crate::i18n::gettext(view.locale, "Downloading…")
                    } else {
                        crate::i18n::gettext(view.locale, "Download")
                    },
                    !downloading,
                ) {
                    actions.push(Action::Download {
                        manual: true,
                        card: None,
                        chat: chat.clone(),
                        message: message.id.clone(),
                    });
                }
            }
        }
    }
    if let Content::Audio { media, .. } = &message.content
        && media.path.is_some()
    {
        speed_menu_row(ui, view, message, actions);
    }
    // The Reactions entry is gone, but its chord still opens the reaction
    // keys on this menu's message, not on the latest one.
    if !message.from_me
        && !matches!(message.content, Content::Revoked | Content::Call { .. })
        && matches!(origin, MenuOrigin::Chat)
        && super::keys::shortcut("message-react-menu")
            .keys
            .iter()
            .any(|(modifiers, key)| super::keys::take_exact(ui.ctx(), *modifiers, *key))
    {
        actions.push(Action::OpenMessageKeyMenu {
            chat: chat.clone(),
            message: message.id.clone(),
            templates: false,
        });
        ui.close();
    }
    // The rare entries wait in More.
    widgets::menu_separator(ui, &palette);
    let info_label = crate::i18n::gettext(view.locale, "Message info");
    let reload_label = crate::i18n::gettext(view.locale, "Reload earlier messages");
    let id_label = crate::i18n::gettext(view.locale, "Copy message ID");
    let hide_label = crate::i18n::gettext(view.locale, "Hide in Solmu");
    let more_label = crate::i18n::gettext(view.locale, "More…");
    let rare = [
        info_label.as_ref(),
        reload_label.as_ref(),
        id_label.as_ref(),
        hide_label.as_ref(),
    ];
    widgets::submenu(ui, &palette, Icon::Ellipsis, &more_label, &rare, |ui| {
        // The menu holds actions only. Sent, delivery, and read times, per
        // member in a group, live in "Message info".
        if has_message_info(message)
            && widgets::menu_item(ui, &palette, Some(Icon::Info), info_label.as_ref())
        {
            actions.push(Action::ShowDialog(Dialog::MessageInfo {
                chat: chat.clone(),
                message: message.id.clone(),
            }));
            ui.close();
        }
        if widgets::menu_item_enabled(
            ui,
            &palette,
            Some(Icon::Refresh),
            reload_label.as_ref(),
            view.connected && !matches!(message.status, Delivery::Pending | Delivery::Failed),
        ) {
            actions.push(Action::ReloadHistory {
                chat: chat.clone(),
                message: message.id.clone(),
            });
            ui.close();
        }
        // The id helps when looking a message up for a bug report.
        if widgets::menu_item(ui, &palette, Some(Icon::Copy), id_label.as_ref()) {
            actions.push(Action::CopyText(message.id.clone()));
            ui.close();
        }
        if widgets::menu_item(ui, &palette, Some(Icon::EyeOff), hide_label.as_ref()) {
            actions.push(Action::SetMessageHidden {
                chat: chat.clone(),
                message: message.id.clone(),
                hidden: true,
            });
            ui.close();
        }
    });
}

/// A text message's text as the composer takes it back, mentions as
/// editable names; `None` for anything but text.
fn restorable_text(
    view: &View<'_>,
    message: &Message,
) -> Option<(String, Vec<crate::app::ComposerMention>)> {
    let Content::Text { text, .. } = &message.content else {
        return None;
    };
    let mut names = mentions_of(view, message);
    markup::distinguish_mention_names(&mut names);
    let text = markup::editable_mentions(text, &names);
    let mentions = message
        .mentions
        .iter()
        .zip(names)
        .map(|(mention, name)| crate::app::ComposerMention::new(mention.id.clone(), name.name))
        .collect();
    Some((text, mentions))
}

fn mentions_of(view: &View<'_>, message: &Message) -> Vec<markup::Mention> {
    message
        .mentions
        .iter()
        .map(|mention| markup::Mention {
            user: mention.user.clone(),
            name: (view.mention_names)(&mention.id),
        })
        .collect()
}

fn quote_mentions(view: &View<'_>, quoted: &crate::model::Quoted) -> Vec<markup::Mention> {
    quoted
        .mentions
        .iter()
        .map(|mention| markup::Mention {
            user: mention.user.clone(),
            name: (view.mention_names)(&mention.id),
        })
        .collect()
}

fn vcard_tel_preference(property: &str) -> Option<u8> {
    let mut best = None;
    for parameter in property.split(';').skip(1) {
        let (name, value) = parameter.split_once('=').unwrap_or(("TYPE", parameter));
        let value = value.trim_matches('"');
        let rank = if name.eq_ignore_ascii_case("PREF") {
            value
                .parse::<u8>()
                .ok()
                .filter(|rank| (1..=100).contains(rank))
        } else if name.eq_ignore_ascii_case("TYPE")
            && value
                .split(',')
                .any(|value| value.eq_ignore_ascii_case("PREF"))
        {
            Some(1)
        } else {
            None
        };
        if let Some(rank) = rank {
            best = Some(best.map_or(rank, |current: u8| current.min(rank)));
        }
    }
    best
}

/// The first card of a shared contact, as the bubble uses it.
#[derive(Debug, PartialEq)]
struct SharedContact {
    name: String,
    /// The telephone number as the card writes it.
    number: String,
    /// The WhatsApp account behind the number, in digits: the `waid`
    /// parameter WhatsApp adds, or a number written in international form.
    /// A local number without a country code cannot name one.
    account: Option<String>,
    /// The first name from the card's structured `N` property, middle names
    /// included, for the contact editor; none when the card has none.
    first_name: Option<String>,
}

/// The first name in a vCard `N` value
/// (`family;given;additional;prefix;suffix`), middle names included.
/// Components are split at unescaped semicolons only.
fn vcard_first_name(value: &str) -> Option<String> {
    let mut parts = vec![String::new()];
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('n' | 'N') => parts.last_mut()?.push(' '),
                Some(escaped) => parts.last_mut()?.push(escaped),
                None => {}
            },
            ';' => parts.push(String::new()),
            _ => parts.last_mut()?.push(character),
        }
    }
    let part = |index: usize| parts.get(index).map_or("", |part| part.trim());
    let first = [part(1), part(2)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!first.is_empty()).then_some(first)
}

fn vcard_tel_account(property: &str, value: &str) -> Option<String> {
    let digits = |text: &str| {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    };
    let waid = property.split(';').skip(1).find_map(|parameter| {
        let (name, value) = parameter.split_once('=')?;
        name.eq_ignore_ascii_case("WAID")
            .then(|| digits(value.trim_matches('"')))
    });
    waid.or_else(|| value.trim().starts_with('+').then(|| digits(value)))
        .filter(|account| account.len() >= 7)
}

fn shared_contact_details(vcard: &str, fallback_name: &str) -> Option<SharedContact> {
    let mut name = None;
    let mut first_name = None;
    let mut first_phone = None;
    let mut preferred_phone: Option<(u8, (String, Option<String>))> = None;
    let mut first_card: Vec<String> = Vec::new();
    for line in vcard.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with([' ', '\t']) {
            if let Some(previous) = first_card.last_mut() {
                previous.push_str(line.trim_start());
            }
            continue;
        }
        if line.eq_ignore_ascii_case("END:VCARD") && !first_card.is_empty() {
            break;
        }
        if line.eq_ignore_ascii_case("BEGIN:VCARD") {
            if first_card.is_empty() {
                first_card.push(line.to_owned());
            }
            continue;
        }
        if !first_card.is_empty() {
            first_card.push(line.to_owned());
        }
    }
    if first_card.is_empty() {
        first_card.extend(vcard.lines().map(str::to_owned));
    }
    for line in first_card {
        let Some((property, value)) = line.split_once(':') else {
            continue;
        };
        let raw_name = property.split(';').next().unwrap_or(property);
        let property_name = raw_name.rsplit('.').next().unwrap_or(raw_name);
        if property_name.eq_ignore_ascii_case("FN") {
            name = Some(value.trim().to_owned());
        } else if property_name.eq_ignore_ascii_case("N") {
            first_name = vcard_first_name(value);
        } else if property_name.eq_ignore_ascii_case("TEL") {
            let number = value.trim().to_owned();
            if number.chars().filter(char::is_ascii_digit).count() < 7 {
                continue;
            }
            let phone = (number, vcard_tel_account(property, value));
            if let Some(rank) = vcard_tel_preference(property) {
                let replace = preferred_phone
                    .as_ref()
                    .is_none_or(|(best_rank, _)| rank < *best_rank);
                if replace {
                    preferred_phone = Some((rank, phone));
                }
            } else if first_phone.is_none() {
                first_phone = Some(phone);
            }
        }
    }
    let (number, account) = preferred_phone.map(|(_, phone)| phone).or(first_phone)?;
    let name = name
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    Some(SharedContact {
        name,
        number,
        account,
        first_name,
    })
}

/// The width a caption wraps at under its picture: the picture's drawn
/// width, but never narrower than CAPTION_MIN_WRAP while the settled bubble
/// allows it. A quoted message spans the settled width, matching its quote
/// block.
fn caption_wrap(drawn: f32, settled: f32, quoted: bool) -> f32 {
    if quoted {
        settled.max(drawn)
    } else {
        drawn.max(CAPTION_MIN_WRAP).min(settled.max(drawn))
    }
}

/// Draws a message body and returns optional footer space on its last line.
fn content(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    width: f32,
    reserve: f32,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let palette = view.palette;
    let own = message.from_me;
    // Add non-text messages to cross-message transcript copies.
    let has_body = match &message.content {
        Content::Text { .. } => true,
        // Image-only cards and carousels without a body draw no text.
        Content::Interactive { card, .. } => card.as_ref().is_none_or(|card| {
            !card.body.is_empty() || (card.image.is_none() && card.carousel.is_empty())
        }),
        Content::Image { caption, .. }
        | Content::Video { caption, .. }
        | Content::Document { caption, .. } => caption.is_some(),
        _ => false,
    };
    if !has_body && let Some(copy_rows) = view.copy_rows {
        copy_rows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(transcript_row(view, message, String::new(), Vec::new()));
    }
    match &message.content {
        Content::Interactive { text, card } => {
            let Some(card) = card else {
                let span = message.quoted.is_some().then_some(width);
                return rich_body(
                    ui,
                    view,
                    message,
                    text,
                    width,
                    Some(reserve),
                    span,
                    actions,
                    true,
                );
            };
            if !card.carousel.is_empty() {
                carousel(ui, view, message, card, width, actions);
                return None;
            }
            if let Some(image) = &card.image {
                picture(ui, view, message, image, width, None, actions);
                ui.add_space(4.0);
                if card.body.is_empty() {
                    return None;
                }
            }
            let body = if card.body.is_empty() {
                "Interactive message"
            } else {
                &card.body
            };
            rich_body(
                ui,
                view,
                message,
                body,
                width,
                Some(reserve),
                Some(width),
                actions,
                true,
            )
        }
        Content::Text { text, preview } => {
            if let Some(preview) = preview {
                preview_card(ui, view, message, preview, width, actions);
            }
            // Text and cards use the same discrete width grid. Fill the
            // settled width rather than shrinking back to the glyph bounds.
            let inline = rich_body(
                ui,
                view,
                message,
                text,
                width,
                Some(reserve),
                Some(width),
                actions,
                true,
            );
            if local_link_previews(ui, view, message, text, preview.as_ref(), width, actions) {
                None
            } else {
                inline
            }
        }
        Content::Image {
            caption,
            media,
            motion,
        } => {
            let drawn = picture(ui, view, message, media, width, None, actions);
            if let Some(motion) = motion {
                motion_clip(ui, view, message, motion, drawn, actions);
            }
            ui.ctx().data_mut(|data| {
                data.insert_temp(bubble_id(&view.chat.id, &message.id).with("picture"), drawn);
            });
            let Some(caption) = caption else {
                // The time and ticks go over the picture's corner.
                return Some(drawn);
            };
            let drawn = drawn.width();
            {
                let wrap = caption_wrap(drawn, width, message.quoted.is_some());
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    wrap,
                    Some(reserve),
                    Some(wrap),
                    actions,
                    false,
                )
            }
        }
        Content::Sticker { media, animated } => {
            picture(ui, view, message, media, width, Some(*animated), actions);
            None
        }
        Content::Video {
            caption,
            media,
            seconds,
            gif,
            note,
        } => {
            let drawn = if *note {
                video_note(ui, view, message, media, *seconds, actions)
            } else {
                video(ui, view, message, media, *seconds, *gif, width, actions)
            };
            // Like a voice note, a video's speech transcribes locally; the
            // line sits under the player, inside the bubble.
            if !*gif && let Some(path) = &media.path {
                voice_transcript(ui, view, message, path, actions);
            }
            caption.as_ref().and_then(|caption| {
                let wrap = caption_wrap(drawn, width, message.quoted.is_some());
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    wrap,
                    Some(reserve),
                    Some(wrap),
                    actions,
                    false,
                )
            })
        }
        Content::Audio {
            media,
            seconds,
            waveform,
            ..
        } => voice_player(
            ui, view, message, media, *seconds, waveform, width, reserve, actions,
        ),
        Content::Document {
            media,
            file_name,
            caption,
            pages,
        } => {
            let mut detail = Vec::new();
            if let Some(pages) = pages {
                detail.push(format!(
                    "{pages} page{}",
                    if *pages == 1 { "" } else { "s" }
                ));
            }
            detail.push(crate::util::bytes(media.size));
            attachment(
                ui,
                view,
                message,
                media,
                Icon::FileText,
                file_name,
                &detail.join(" · "),
                width,
                actions,
            );
            caption.as_ref().and_then(|caption| {
                rich_body(
                    ui,
                    view,
                    message,
                    caption,
                    width,
                    Some(reserve),
                    Some(width),
                    actions,
                    false,
                )
            })
        }
        Content::Location {
            latitude,
            longitude,
            name,
            address,
        } => {
            let title = name
                .clone()
                .unwrap_or_else(|| crate::i18n::gettext(view.locale, "Location").into_owned());
            // A spot sent from here names no place, so the coordinates take the
            // line an address would.
            let detail = address.clone().or_else(|| {
                Some(
                    Spot {
                        latitude: *latitude,
                        longitude: *longitude,
                    }
                    .text(),
                )
            });
            location_card(
                ui,
                view,
                message,
                &message.id,
                &title,
                detail,
                None,
                (*latitude, *longitude),
                actions,
            );
            None
        }
        Content::LiveLocation {
            latitude,
            longitude,
            accuracy_m,
            speed_mps,
            sequence,
            updated,
            newer_on_phone,
            ..
        } => {
            let over = message
                .content
                .live_location_over(message.timestamp, view.now);
            if !over {
                let until_expiry =
                    (message.timestamp + crate::model::LIVE_LOCATION_LIMIT - view.now).max(1);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(until_expiry as u64));
            }
            let title = if over {
                crate::i18n::gettext(view.locale, "Live location ended")
            } else {
                crate::i18n::gettext(view.locale, "Live location")
            };
            let detail = (!over).then(|| {
                // An absolute time stays true without repainting.
                let at = if *updated > 0 {
                    *updated
                } else {
                    message.timestamp
                };
                let mut meta = vec![
                    crate::i18n::gettext(view.locale, "Updated {time}")
                        .replace("{time}", &crate::util::clock(at)),
                ];
                if let Some(speed) = speed_mps.filter(|speed| *speed >= 0.5) {
                    meta.push(format!("{:.0} km/h", speed * 3.6));
                }
                if let Some(accuracy) = accuracy_m {
                    meta.push(format!("±{accuracy} m"));
                }
                meta.join(" · ")
            });
            // The phone holds the positions that follow this one: WhatsApp
            // keeps live locations off linked devices, so say where the rest
            // of the share is instead of letting the pin look live.
            let note = (!over && *newer_on_phone).then(|| {
                crate::i18n::gettext(view.locale, "Open WhatsApp on your phone to follow it.")
                    .into_owned()
            });
            // Each position gets its own preview, as a later one replaces the first.
            let key = format!("{}-{sequence}-{updated}", message.id);
            location_card(
                ui,
                view,
                message,
                &key,
                &title,
                detail,
                note,
                (*latitude, *longitude),
                actions,
            );
            None
        }
        Content::Contact {
            display_name,
            vcard,
        } => {
            let icon = |ui: &mut egui::Ui| {
                theme::icon(ui, Icon::Contact, 18.0, palette.accent);
            };
            let details = shared_contact_details(vcard, display_name);
            mirrored_row(ui, own, icon, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    let name = details
                        .as_ref()
                        .map_or(display_name.as_str(), |contact| contact.name.as_str());
                    widgets::rich_text(ui, name, theme::medium(14.0), palette.text);
                    match details.as_ref() {
                        Some(SharedContact {
                            account: Some(account),
                            first_name,
                            ..
                        }) => {
                            let id = format!("{account}@s.whatsapp.net");
                            ui.horizontal(|ui| {
                                if theme::pill_button(
                                    ui,
                                    &palette,
                                    crate::i18n::gettext(view.locale, "Chat").as_ref(),
                                    true,
                                )
                                .clicked()
                                {
                                    actions.push(Action::StartChat {
                                        id: id.clone(),
                                        name: name.to_owned(),
                                        dismiss_dialog: true,
                                    });
                                }
                                if !view.contacts.contains_key(&id)
                                    && theme::pill_button(
                                        ui,
                                        &palette,
                                        crate::i18n::gettext(view.locale, "Add").as_ref(),
                                        false,
                                    )
                                    .clicked()
                                {
                                    // Split where the card's first name ends, so a
                                    // first name of several words stays whole.
                                    let (first, last) =
                                        crate::util::editor_names(name, first_name.as_deref());
                                    actions.push(Action::NewContact {
                                        phone: account.clone(),
                                        first,
                                        last,
                                        to_phone: None,
                                    });
                                }
                            });
                        }
                        // Without an account there is nothing to open, so
                        // the number stays readable, as it was.
                        Some(contact) => {
                            theme::text(
                                ui,
                                &contact.number,
                                theme::regular(12.5),
                                palette.secondary,
                            );
                        }
                        None => {}
                    }
                });
            });
            None
        }
        Content::StickerPack {
            name,
            publisher,
            count,
            caption,
        } => {
            let icon = |ui: &mut egui::Ui| {
                theme::icon(ui, Icon::Sticker, 20.0, palette.accent);
            };
            mirrored_row(ui, own, icon, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    widgets::rich_text(ui, name, theme::medium(14.0), palette.text);
                    let stickers =
                        crate::i18n::ngettext(view.locale, "{} sticker", "{} stickers", *count)
                            .replace("{}", &count.to_string());
                    let detail = if publisher.trim().is_empty() {
                        stickers
                    } else {
                        format!("{publisher} · {stickers}")
                    };
                    widgets::rich_text(ui, &detail, theme::regular(12.5), palette.secondary);
                    if let Some(caption) = caption {
                        widgets::rich_text(ui, caption, theme::regular(13.5), palette.text);
                    }
                    if theme::link(
                        ui,
                        crate::i18n::gettext(view.locale, "View stickers"),
                        theme::regular(12.5),
                        palette.link,
                    )
                    .clicked()
                    {
                        actions.push(Action::ViewStickerPack(message.id.clone()));
                    }
                });
            });
            None
        }
        Content::Poll { .. } => {
            super::polls::ballot(
                ui,
                &palette,
                view.locale,
                message,
                width,
                view.connected,
                view.poll_voting
                    .contains(&(message.chat.clone(), message.id.clone())),
                actions,
            );
            None
        }
        Content::Call {
            video,
            status,
            duration,
            group,
        } => {
            let entry = super::call_log::Entry {
                from_me: own,
                video: *video,
                status: *status,
                duration: *duration,
                group: *group,
            };
            let tint = if status.is_bad() {
                palette.danger
            } else {
                palette.accent
            };
            call_entry(ui, &palette, &entry, view.locale, tint, width, reserve)
        }
        Content::Revoked => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::Ban, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(
                        ui,
                        "This message was deleted",
                        theme::regular(13.5),
                        palette.secondary,
                    );
                },
            );
            None
        }
        Content::PhoneOnly {
            live_location: true,
            ..
        } => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::MapPin, 18.0, palette.accent);
                },
                |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        widgets::rich_text(
                            ui,
                            &crate::i18n::gettext(view.locale, "Live location"),
                            theme::medium(14.0),
                            palette.text,
                        );
                        widgets::rich_text(
                            ui,
                            &crate::i18n::gettext(
                                view.locale,
                                "Open WhatsApp on your phone to follow it.",
                            ),
                            theme::regular(12.5),
                            palette.secondary,
                        );
                    });
                },
            );
            None
        }
        Content::PhoneOnly {
            view_once, once, ..
        } => {
            use crate::i18n::gettext;
            use crate::model::OnceMedia;
            let text = match once {
                Some(OnceMedia::Photo) => gettext(
                    view.locale,
                    "View once photo. For your privacy, it opens only on your phone.",
                ),
                Some(OnceMedia::Video) => gettext(
                    view.locale,
                    "View once video. For your privacy, it opens only on your phone.",
                ),
                Some(OnceMedia::Voice) => gettext(
                    view.locale,
                    "View once voice message. For your privacy, it opens only on your phone.",
                ),
                Some(OnceMedia::Audio) => gettext(
                    view.locale,
                    "View once audio. For your privacy, it opens only on your phone.",
                ),
                None if *view_once => gettext(
                    view.locale,
                    "View once message. For your privacy, it opens only on your phone.",
                ),
                None => gettext(view.locale, "This message can only be seen on your phone."),
            };
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::Smartphone, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(ui, text, theme::regular(13.5), palette.secondary);
                },
            );
            None
        }
        Content::Unsupported { what } => {
            mirrored_row(
                ui,
                own,
                |ui| {
                    theme::icon(ui, Icon::CircleAlert, 14.0, palette.dim);
                },
                |ui| {
                    theme::text(
                        ui,
                        format!("Unsupported: {what}"),
                        theme::regular(13.5),
                        palette.secondary,
                    );
                },
            );
            None
        }
    }
}

/// Horizontal, independently cached cards with overlaid previous/next controls.
/// Keep a partial next card visible and preserve native wheel/touchpad scrolling.
fn carousel(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    if !card.body.is_empty() {
        rich_body(
            ui,
            view,
            message,
            &card.body,
            width,
            None,
            Some(width),
            actions,
            true,
        );
        ui.add_space(4.0);
    }
    // Reserve a glimpse of the next card only when there is another card.
    let inset = if card.carousel.len() > 1 { 36.0 } else { 20.0 };
    let card_width = CAROUSEL_CARD_WIDTH.min((width - inset).max(140.0));
    let id = bubble_id(&message.chat, &message.id);
    for direction in [-1, 1] {
        ui.ctx().data_mut(|data| {
            data.remove::<Rect>(id.with(("carousel-arrow", direction)));
        });
    }
    let output = egui::ScrollArea::horizontal()
        .id_salt(("carousel", &message.chat, &message.id))
        .max_width(width)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true])
        .show_viewport(ui, |ui, viewport| {
            let strip = ui
                .with_layout(Layout::left_to_right(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = CAROUSEL_GAP;
                    for (index, child) in card.carousel.iter().enumerate() {
                        let row = carousel_row(message, index, child);
                        ui.push_id(("carousel-card", index), |ui| {
                            let response = Frame::new()
                                .fill(if message.from_me {
                                    view.palette.bubble_out
                                } else {
                                    view.palette.bubble_in
                                })
                                .corner_radius(10)
                                .inner_margin(Margin {
                                    left: 10,
                                    right: 10,
                                    top: 6,
                                    bottom: 5,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(card_width);
                                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                        ui.set_width(card_width);
                                        if child.image.is_some() {
                                            carousel_picture(
                                                ui, view, message, index, child, card_width,
                                                actions,
                                            );
                                        }
                                        if !child.body.is_empty() {
                                            rich_body(
                                                ui,
                                                view,
                                                &row,
                                                &child.body,
                                                card_width,
                                                None,
                                                Some(card_width),
                                                actions,
                                                true,
                                            );
                                        }
                                        interactive_buttons(
                                            ui, view, &row, child, card_width, actions,
                                        );
                                    });
                                });
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(
                                    bubble_id(&message.chat, &message.id)
                                        .with(("carousel-card", index)),
                                    response.response.rect,
                                )
                            });
                        });
                    }
                })
                .response
                .rect;
            let limit = (strip.width() - viewport.width()).max(0.0);
            let visible = Rect::from_min_size(
                pos2(strip.left() + viewport.left(), strip.top()),
                vec2(viewport.width(), strip.height()),
            );
            if limit > 1.0 {
                for direction in [-1, 1] {
                    let available = if direction < 0 {
                        viewport.left() > 1.0
                    } else {
                        viewport.left() < limit - 1.0
                    };
                    if !available {
                        continue;
                    }
                    let x = if direction < 0 {
                        visible.left() + 26.0
                    } else {
                        visible.right() - 26.0
                    };
                    let rect =
                        Rect::from_center_size(pos2(x, visible.center().y), Vec2::splat(40.0));
                    let arrow = carousel_arrow(
                        ui,
                        &view.palette,
                        rect,
                        id.with(("carousel-arrow", direction)),
                        direction < 0,
                    );
                    if arrow.clicked() {
                        let step = card_width + 20.0 + CAROUSEL_GAP;
                        let target = (viewport.left() + direction as f32 * step).clamp(0.0, limit);
                        // Issue this inside the horizontal ScrollArea so the
                        // conversation's vertical scroll cannot consume it.
                        ui.scroll_with_delta(vec2(viewport.left() - target, 0.0));
                    }
                }
            }
            visible
        });
    ui.ctx()
        .data_mut(|data| data.insert_temp(id.with("carousel-viewport"), output.inner));
}

/// Stands in for one carousel card when drawing its text and actions. Only the
/// parent's identity is kept: cloning the whole message would copy every
/// card's thumbnail per card each frame, and the parent's quote and reactions
/// would repeat on each card in copied transcripts.
fn carousel_row(message: &Message, index: usize, card: &crate::model::InteractiveCard) -> Message {
    Message {
        id: format!("{}-card-{index}", message.id),
        chat: message.chat.clone(),
        sender: message.sender.clone(),
        sender_name: message.sender_name.clone(),
        from_me: message.from_me,
        timestamp: message.timestamp,
        history_order: message.history_order,
        content: Content::Interactive {
            text: card.body.clone(),
            card: None,
        },
        status: message.status,
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        edited: message.edited,
        mentions: message.mentions.clone(),
        forwarded: false,
        thumbnail: None,
        refused: false,
    }
}

fn carousel_arrow(
    ui: &mut egui::Ui,
    palette: &Palette,
    rect: Rect,
    id: egui::Id,
    previous: bool,
) -> egui::Response {
    let label = if previous {
        "Previous card"
    } else {
        "Next card"
    };
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    ui.ctx().data_mut(|data| data.insert_temp(id, rect));
    theme::reveal_focus(&response);
    if ui.is_rect_visible(rect) {
        let fill = if response.hovered() || response.has_focus() {
            palette.surface_hover
        } else {
            palette.overlay
        };
        ui.painter()
            .circle_filled(rect.center() + vec2(0.0, 2.0), 21.0, palette.shadow);
        ui.painter().circle_filled(rect.center(), 20.0, fill);
        ui.painter().circle_stroke(
            rect.center(),
            19.5,
            Stroke::new(
                1.0,
                if response.has_focus() {
                    palette.link
                } else {
                    palette.outline
                },
            ),
        );
        theme::paint_icon(
            ui,
            if previous {
                Icon::ChevronLeft
            } else {
                Icon::ChevronRight
            },
            rect,
            if response.is_pointer_button_down_on() {
                21.0
            } else {
                23.0
            },
            palette.text,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

const ALBUM_GAP: f32 = 3.0;
/// Rows aim for this height before any shrinking.
const ALBUM_ROW_TARGET: f32 = 200.0;
/// A row never grows taller than this, so one wide picture stays modest.
const ALBUM_ROW_MAX: f32 = 260.0;
/// No tile is shorter than this on either side.
const ALBUM_MIN_SIDE: f32 = 120.0;
/// Every picture's width over height is held inside this range before layout.
const ALBUM_ASPECT_MIN: f32 = 0.5;
const ALBUM_ASPECT_MAX: f32 = 2.5;
/// Photos in one row, at most. Longer rows break the floors anyway and this
/// keeps the search small for long bursts.
const ALBUM_ROW_LEN_MAX: usize = 8;

/// The album's width: the same `min(560, 0.65 * pane)` the lone image uses
/// (a card width until the pane is known), never past the bubble cap.
fn album_width(cap: f32, boxed: Option<Vec2>) -> f32 {
    boxed.map_or(CARD_WIDTH, |boxed| boxed.x).min(cap)
}

/// Width over height of one album member, as laid out. Pictures without
/// dimensions count as 4:3, like [`frame_size`].
fn album_aspect(message: &Message) -> f32 {
    match message.content.media() {
        Some(Media {
            width: Some(w),
            height: Some(h),
            ..
        }) if *w > 0 && *h > 0 => *w as f32 / *h as f32,
        _ => 4.0 / 3.0,
    }
}

/// One candidate split: overflow in whole points, picture area, rows.
type AlbumChoice = (i32, f32, Vec<(usize, f32)>);

/// Rows of a masonry album as `(photos in the row, row height)`, in reading
/// order. Each row is as tall as would make its photos and gaps fill `width`,
/// capped at [`ALBUM_ROW_MAX`]; every row is drawn `width` wide all the same
/// ([`album_tile_widths`]), and a row the cap or the budget keeps lower than
/// that crops its photos instead of ending early. A tile is never under [`ALBUM_MIN_SIDE`] on its short
/// side, so a row's height is at least `max(120, 120 / its narrowest aspect)`;
/// a split that cannot meet that at `width` is not allowed. Every row count is
/// tried, each with the rows nearest [`ALBUM_ROW_TARGET`]. A split taller than
/// `budget` shrinks evenly, down to the floors and no further. The split that
/// fits (or overflows least) with the most picture area wins. When nothing
/// meets the floors, about the square root of the count of rows share the
/// width and ignore the floors.
fn album_layout(aspects: &[f32], width: f32, budget: f32) -> Vec<(usize, f32)> {
    let n = aspects.len();
    if n == 0 {
        return Vec::new();
    }
    let a: Vec<f32> = aspects
        .iter()
        .map(|ratio| {
            if ratio.is_finite() && *ratio > 0.0 {
                ratio.clamp(ALBUM_ASPECT_MIN, ALBUM_ASPECT_MAX)
            } else {
                4.0 / 3.0
            }
        })
        .collect();
    let width = width.max(1.0);
    // Justified height, capped height and floor of the row `i..j`.
    let seg = |i: usize, j: usize| {
        let sum: f32 = a[i..j].iter().sum();
        let narrowest = a[i..j].iter().copied().fold(f32::MAX, f32::min);
        let justified = (width - ALBUM_GAP * (j - i - 1) as f32) / sum;
        (
            justified,
            justified.min(ALBUM_ROW_MAX),
            ALBUM_MIN_SIDE.max(ALBUM_MIN_SIDE / narrowest),
        )
    };
    let kmax = n.min(n.div_ceil(ALBUM_ROW_LEN_MAX) + 24);
    // best[k][j]: lowest cost of the first j photos in k rows.
    let mut best = vec![vec![f32::INFINITY; n + 1]; kmax + 1];
    let mut cut = vec![vec![0_usize; n + 1]; kmax + 1];
    best[0][0] = 0.0;
    for k in 1..=kmax {
        for j in k..=n {
            for i in j.saturating_sub(ALBUM_ROW_LEN_MAX).max(k - 1)..j {
                if !best[k - 1][i].is_finite() {
                    continue;
                }
                let (justified, capped, floor) = seg(i, j);
                if capped + 0.01 < floor {
                    continue;
                }
                let cost = best[k - 1][i] + (justified - ALBUM_ROW_TARGET).powi(2);
                if cost < best[k][j] {
                    best[k][j] = cost;
                    cut[k][j] = i;
                }
            }
        }
    }
    let mut chosen: Option<AlbumChoice> = None;
    for (k, costs) in best.iter().enumerate().take(kmax + 1).skip(1) {
        if !costs[n].is_finite() {
            continue;
        }
        let mut bounds = vec![n];
        let mut j = n;
        for row in (1..=k).rev() {
            j = cut[row][j];
            bounds.push(j);
        }
        bounds.reverse();
        let rows: Vec<(usize, usize, f32, f32)> = bounds
            .windows(2)
            .map(|pair| {
                let (_, capped, floor) = seg(pair[0], pair[1]);
                (pair[0], pair[1], capped, floor)
            })
            .collect();
        let gaps = ALBUM_GAP * (k - 1) as f32;
        let total = |scale: f32| {
            rows.iter()
                .map(|(_, _, capped, floor)| (capped * scale).max(*floor))
                .sum::<f32>()
                + gaps
        };
        let scale = if total(1.0) <= budget {
            1.0
        } else if total(0.0) >= budget {
            0.0
        } else {
            let (mut low, mut high) = (0.0_f32, 1.0_f32);
            for _ in 0..30 {
                let mid = (low + high) / 2.0;
                if total(mid) <= budget {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            low
        };
        let heights: Vec<f32> = rows
            .iter()
            .map(|(_, _, capped, floor)| (capped * scale).max(*floor))
            .collect();
        let over = ((heights.iter().sum::<f32>() + gaps) - budget).max(0.0);
        let area: f32 = rows
            .iter()
            .zip(&heights)
            .map(|((i, j, _, _), height)| height * height * a[*i..*j].iter().sum::<f32>())
            .sum();
        let key = over.round() as i32;
        let better = match &chosen {
            None => true,
            Some((best_key, best_area, _)) => {
                key < *best_key || (key == *best_key && area > *best_area)
            }
        };
        if better {
            chosen = Some((
                key,
                area,
                rows.iter()
                    .zip(&heights)
                    .map(|((i, j, _, _), height)| (j - i, *height))
                    .collect(),
            ));
        }
    }
    if let Some((_, _, rows)) = chosen {
        return rows;
    }
    // Nothing meets the floors at this width: even rows, justified to the
    // width, over budget when they must be.
    let k = ((n as f32).sqrt().ceil() as usize).clamp(1, n);
    let mut rows = Vec::with_capacity(k);
    let mut start = 0;
    for row in 0..k {
        let end = start + (n - start).div_ceil(k - row);
        let (_, capped, _) = seg(start, end);
        rows.push((end - start, capped));
        start = end;
    }
    rows
}

/// The widths of one row's tiles: they share `width` less the gaps in
/// proportion to their (clamped) aspects, so the row always spans `width`.
/// A row the height cap or the budget leaves short is therefore wider than
/// its pictures at that height, and each tile crops the overflow (cover-fit,
/// centred) instead of the row ending early.
fn album_tile_widths(aspects: &[f32], width: f32) -> Vec<f32> {
    let ratios: Vec<f32> = aspects
        .iter()
        .map(|ratio| {
            if ratio.is_finite() && *ratio > 0.0 {
                ratio.clamp(ALBUM_ASPECT_MIN, ALBUM_ASPECT_MAX)
            } else {
                4.0 / 3.0
            }
        })
        .collect();
    let sum: f32 = ratios.iter().sum();
    let room = (width - ALBUM_GAP * ratios.len().saturating_sub(1) as f32).max(1.0);
    ratios.iter().map(|ratio| ratio / sum * room).collect()
}

/// Draws protocol albums and consecutive image bursts as one masonry block
/// with one batch action, and returns where each member's tile was drawn.
fn album_content(
    ui: &mut egui::Ui,
    view: &View<'_>,
    messages: &[Message],
    width: f32,
    actions: &mut Vec<Action>,
) -> Vec<(Rect, String)> {
    let gap = ALBUM_GAP;
    let aspects: Vec<f32> = messages.iter().map(album_aspect).collect();
    let budget = single_picture_box_now(ui.ctx()).map_or_else(
        || SINGLE_PICTURE_UNIT_SHARE * ui.ctx().content_rect().height() - SINGLE_PICTURE_CHROME,
        |boxed| boxed.y,
    );
    let layout = album_layout(&aspects, width, budget);
    let reply_floor = messages
        .iter()
        .any(|m| m.quoted.is_some() || super::reply_threads::has_replies(ui.ctx(), m));
    let mut tiles = Vec::with_capacity(messages.len());
    let mut first = 0;
    for (row, (count, height)) in layout.iter().copied().enumerate() {
        let chunk = &messages[first..first + count];
        let tile_height = if reply_floor {
            height.max(132.0)
        } else {
            height
        };
        // Every row spans the album's width: the height cap and the budget
        // set how tall a row is, never how wide.
        let widths = album_tile_widths(&aspects[first..first + count], width);
        first += count;
        // A chain sits above its own tile. Reserve that space for each
        // media row, so a later row cannot place it over earlier media.
        if !in_thread_pass() && chunk.iter().any(|message| message.quoted.is_some()) {
            ui.add_space(super::reply_tail::SLOT_HEIGHT);
        }
        // An own bubble lays out right to left; the grid keeps reading order.
        ui.allocate_ui_with_layout(
            vec2(width, tile_height),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, message) in chunk.iter().enumerate() {
                    if let Some(rect) = album_tile(
                        ui,
                        view,
                        message,
                        vec2(widths[column], tile_height),
                        row,
                        column,
                        actions,
                    ) {
                        tiles.push((rect, message.id.clone()));
                    }
                }
            },
        );
        if !in_thread_pass() && !view.selecting {
            for message in chunk {
                if !matches!(message.content, Content::Revoked)
                    && super::reply_threads::has_replies(ui.ctx(), message)
                    && let Some((body, _)) = tiles.iter().find(|(_, id)| id == &message.id)
                {
                    source_reply_chip(ui, view, message, *body);
                }
            }
        }
    }

    for message in messages {
        let caption = match &message.content {
            Content::Image { caption, .. } | Content::Video { caption, .. } => caption.as_deref(),
            _ => None,
        };
        if let Some(caption) = caption.filter(|caption| !caption.is_empty()) {
            let _ = rich_body(
                ui,
                view,
                message,
                caption,
                width,
                None,
                Some(width),
                actions,
                false,
            );
        } else if let Some(copy_rows) = view.copy_rows {
            copy_rows
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(transcript_row(view, message, String::new(), Vec::new()));
        }
    }

    let missing: Vec<&Message> = messages
        .iter()
        .filter(|message| {
            message
                .content
                .media()
                .is_some_and(|media| media.path.is_none())
        })
        .collect();
    // Bulk export is deliberately absent. Missing files still have the
    // independent manual-download controls below, and per-item Save remains.
    if !missing.is_empty() {
        let downloading = missing.iter().all(|message| {
            message
                .content
                .media()
                .is_some_and(|media| matches!(media.state, MediaState::Downloading))
        });
        if theme::pill_button(
            ui,
            &view.palette,
            &crate::i18n::gettext(
                view.locale,
                if downloading {
                    "Downloading…"
                } else {
                    "Download all"
                },
            ),
            !downloading,
        )
        .clicked()
        {
            for message in missing {
                if let Some(media) = message.content.media()
                    && !matches!(media.state, MediaState::Downloading)
                {
                    actions.push(Action::Download {
                        manual: true,
                        card: None,
                        chat: message.chat.clone(),
                        message: message.id.clone(),
                    });
                }
            }
        }
    }
    tiles
}

/// Draws one album member with its own download, selection and activation
/// targets, and returns its rect.
fn album_tile(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    size: Vec2,
    _row: usize,
    _column: usize,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let media = message.content.media()?;
    let (_, rect) = ui.allocate_space(size);
    // Membership can change as image bursts arrive or history is inserted.
    // Focus belongs to the message, never the tile's row/column position.
    let response = ui.interact(
        rect,
        album_tile_id(&message.chat, &message.id),
        Sense::click(),
    );
    let kind = if matches!(message.content, Content::Image { .. }) {
        "Photo"
    } else {
        "Video"
    };
    let state = match (&media.path, &media.state) {
        (Some(_), _) => "Open".to_owned(),
        (None, MediaState::Downloading) => "Downloading".to_owned(),
        (None, MediaState::Failed(error)) => format!("Failed: {error}"),
        (None, MediaState::Idle) => "Download".to_owned(),
    };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{kind}, {state}"))
    });
    theme::reveal_focus(&response);
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 5.0, view.palette.surface);
        let uri = media
            .path
            .as_ref()
            .filter(|_| matches!(message.content, Content::Image { .. }))
            .map(|path| {
                let uri = crate::util::image_uri(path);
                crate::image_cache::touch(ui.ctx(), &uri);
                uri
            })
            .or_else(|| {
                message.thumbnail.as_deref().map(|bytes| {
                    thumbnail_uri(
                        ui.ctx(),
                        &message.chat,
                        &format!("{}-album", message.id),
                        bytes,
                    )
                })
            });
        if let Some(uri) = uri {
            let image = egui::Image::new(uri);
            let dimensions = match image.load_for_size(ui.ctx(), size) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
                Ok(egui::load::TexturePoll::Pending { .. }) => Some(vec2(
                    media.width.unwrap_or(1) as f32,
                    media.height.unwrap_or(1) as f32,
                )),
                Err(_) => None,
            };
            if let Some(dimensions) = dimensions {
                let ratio = dimensions.x / dimensions.y.max(1.0);
                let target = size.x / size.y.max(1.0);
                let uv = if ratio > target {
                    vec2(target / ratio, 1.0)
                } else {
                    vec2(1.0, ratio / target)
                };
                image
                    .uv(Rect::from_center_size(pos2(0.5, 0.5), uv))
                    .fit_to_exact_size(size)
                    .corner_radius(5.0)
                    .paint_at(ui, rect);
            }
        }
        if matches!(message.content, Content::Video { .. }) {
            theme::paint_icon(ui, Icon::Play, rect, 30.0, Color32::WHITE);
        }
        if media.path.is_none() {
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(42.0));
            ui.painter()
                .circle_filled(disc.center(), 21.0, Color32::from_black_alpha(130));
            match media.state {
                MediaState::Downloading => theme::paint_spinner(ui, disc, 20.0, Color32::WHITE),
                MediaState::Failed(_) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 20.0, Color32::WHITE)
                }
                MediaState::Idle => {
                    theme::paint_icon(ui, Icon::Download, disc, 20.0, Color32::WHITE)
                }
            }
        }
        if not_sent(message) {
            let label =
                ui.painter()
                    .layout_no_wrap(NOT_SENT.into(), theme::medium(11.0), Color32::WHITE);
            let badge = Rect::from_min_size(
                rect.right_bottom() - label.size() - vec2(8.0, 8.0),
                label.size(),
            );
            ui.painter()
                .rect_filled(badge.expand(3.0), 3.0, Color32::from_black_alpha(190));
            ui.painter().galley(badge.min, label, Color32::WHITE);
            ui.ctx()
                .data_mut(|data| data.insert_temp(footer_id(&message.chat, &message.id), badge));
            let response = ui.interact(
                badge,
                ui.id().with(("album-failed", &message.id)),
                Sense::hover(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, NOT_SENT_HINT)
            });
            response.on_hover_text(NOT_SENT_HINT);
        }
    }
    // A motion photo in an album keeps its own badge and clip.
    if let Content::Image {
        motion: Some(motion),
        ..
    } = &message.content
    {
        motion_clip(ui, view, message, motion, rect, actions);
    }
    theme::focus_outline(ui, response.id, rect, 5.0);
    // Each member keeps its own failure: the others stay usable, and a click
    // on this one retries it.
    let response = if let MediaState::Failed(error) = &media.state {
        response.on_hover_text(format!("{error} · Click to retry"))
    } else {
        response
    };
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        if let Some(path) = &media.path {
            // A photo or a clip the viewer plays opens there, over the
            // chat's album; anything else goes to the system's own viewer.
            actions.push(match crate::image_preview::open_target(path, true) {
                crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                    path: path.clone(),
                    chat: message.chat.clone(),
                    message: message.id.clone(),
                    card: None,
                },
                crate::image_preview::OpenTarget::External => Action::OpenFile(path.clone()),
            });
        } else if !matches!(media.state, MediaState::Downloading) {
            actions.push(Action::Download {
                manual: true,
                card: None,
                chat: message.chat.clone(),
                message: message.id.clone(),
            });
        }
    } else if media.path.is_none()
        && ui.is_rect_visible(rect)
        && matches!(media.state, MediaState::Idle)
        && auto_download_allowed(media, false, view.auto_download)
    {
        // Albums bypass the single-media widget. Match its automatic download
        // policy per visible member, including our own synced media, which
        // incoming-only background prefetch excludes. A manual click wins.
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: message.chat.clone(),
            message: message.id.clone(),
        });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(album_tile_id(&view.chat.id, &message.id), rect));
    Some(rect)
}

/// Where an album member's tile was drawn, for interaction tests.
pub fn album_tile_id(chat: &str, message: &str) -> egui::Id {
    bubble_id(chat, message).with("album-tile")
}

/// The width of the link-coloured edge a focused card picture keeps while
/// its download is offered: its own, finer than the focus ring.
const MEDIA_FOCUS_STROKE_WIDTH: f32 = 1.0;

/// A carousel uses a short image preview; opening it shows the full picture.
fn carousel_picture(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    index: usize,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let Some(media) = &card.image else { return };
    let size = vec2(width, width * 0.56);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let label = match (&media.path, &media.state) {
        (Some(_), _) => "Open card image",
        (None, MediaState::Failed(_)) => "Retry card image download",
        (None, MediaState::Downloading) => "Downloading card image",
        (None, MediaState::Idle) => "Download card image",
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    // Tab can land on a card scrolled out of the carousel's viewport.
    theme::reveal_focus(&response);
    let visible = ui.is_rect_visible(rect);
    if visible {
        ui.painter().rect_filled(rect, 6.0, view.palette.surface);
        let uri = media
            .path
            .as_ref()
            .map(|path| {
                let uri = crate::util::image_uri(path);
                crate::image_cache::touch(ui.ctx(), &uri);
                uri
            })
            .or_else(|| {
                card.thumbnail.as_deref().map(|bytes| {
                    thumbnail_uri(
                        ui.ctx(),
                        &message.chat,
                        &format!("{}-card-{index}", message.id),
                        bytes,
                    )
                })
            });
        if let Some(uri) = uri {
            let image = egui::Image::new(uri);
            let dimensions = match image.load_for_size(ui.ctx(), size) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
                Ok(egui::load::TexturePoll::Pending { .. }) => Some(vec2(
                    media.width.unwrap_or(16) as f32,
                    media.height.unwrap_or(9) as f32,
                )),
                Err(_) => None,
            };
            if let Some(dimensions) = dimensions {
                let ratio = dimensions.x / dimensions.y.max(1.0);
                let target = size.x / size.y.max(1.0);
                let uv_size = if ratio > target {
                    vec2(target / ratio, 1.0)
                } else {
                    vec2(1.0, ratio / target)
                };
                image
                    .uv(Rect::from_center_size(pos2(0.5, 0.5), uv_size))
                    .fit_to_exact_size(size)
                    .corner_radius(6.0)
                    .paint_at(ui, rect);
            } else if media.path.is_some() {
                theme::paint_icon(ui, Icon::CircleAlert, rect, 24.0, view.palette.danger);
                ui.painter().text(
                    rect.center() + vec2(0.0, 24.0),
                    Align2::CENTER_CENTER,
                    "Could not display this picture. Click to open it.",
                    theme::regular(11.5),
                    view.palette.secondary,
                );
            }
        }
        if media.path.is_none() {
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(42.0));
            ui.painter()
                .circle_filled(disc.center(), 21.0, Color32::from_black_alpha(130));
            match &media.state {
                MediaState::Downloading => theme::paint_spinner(ui, disc, 20.0, Color32::WHITE),
                MediaState::Failed(_) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 20.0, Color32::WHITE);
                    ui.painter().text(
                        rect.center() + vec2(0.0, 34.0),
                        Align2::CENTER_CENTER,
                        "Download failed. Click to retry.",
                        theme::regular(11.5),
                        Color32::WHITE,
                    );
                }
                MediaState::Idle => {
                    theme::paint_icon(ui, Icon::Download, disc, 20.0, Color32::WHITE)
                }
            }
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                6.0,
                Stroke::new(MEDIA_FOCUS_STROKE_WIDTH, view.palette.link),
                egui::StrokeKind::Inside,
            );
        }
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = response.clicked();
    if let MediaState::Failed(error) = &media.state {
        response.on_hover_text(format!("{error} · Click to retry"));
    }
    if let Some(path) = &media.path {
        if clicked {
            // A card's picture opens in the viewer, among the chat's album,
            // as any other photo does.
            actions.push(match crate::image_preview::open_target(path, true) {
                crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                    path: path.clone(),
                    chat: message.chat.clone(),
                    message: message.id.clone(),
                    card: Some(index),
                },
                crate::image_preview::OpenTarget::External => Action::OpenFile(path.clone()),
            });
        }
    } else if !matches!(media.state, MediaState::Downloading)
        && (clicked
            || (visible
                && auto_download_allowed(media, false, view.auto_download)
                && matches!(media.state, MediaState::Idle)))
    {
        actions.push(Action::Download {
            manual: clicked,
            chat: message.chat.clone(),
            message: message.id.clone(),
            card: Some(index),
        });
    }
}

/// Full-width action rows below the message timestamp, matching business cards.
/// Show only executable actions as active, with the same keyboard path as clicks.
fn interactive_buttons(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    card: &crate::model::InteractiveCard,
    width: f32,
    actions: &mut Vec<Action>,
) {
    use crate::model::InteractiveAction;
    let palette = &view.palette;
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    for (index, button) in card.buttons.iter().enumerate() {
        let sends = matches!(
            button.action,
            InteractiveAction::Reply | InteractiveAction::Select(_)
        );
        let enabled = button.url.is_some()
            || match &button.action {
                InteractiveAction::Copy(_) => true,
                InteractiveAction::Reply | InteractiveAction::Select(_) => {
                    view.connected
                        && view.chat.can_send()
                        && !message.from_me
                        && !message.edited
                        && !view
                            .interactive_pending
                            .contains(&(message.chat.clone(), message.id.clone()))
                }
                InteractiveAction::Unavailable => false,
            };
        // Muted/link colours target incoming surfaces; outgoing tinted bubbles
        // need the main foreground to keep small labels readable in both themes.
        let color = if message.from_me {
            palette.text
        } else if enabled {
            palette.link
        } else {
            palette.secondary
        };
        let icon = if button.url.is_some() {
            Some(Icon::ExternalLink)
        } else {
            match button.action {
                InteractiveAction::Reply => None,
                InteractiveAction::Select(_) => Some(Icon::ListChecks),
                InteractiveAction::Copy(_) => Some(Icon::Copy),
                InteractiveAction::Unavailable => Some(Icon::Smartphone),
            }
        };
        let line = widgets::line(
            ui,
            &button.label,
            theme::medium(14.0),
            color,
            (width - 48.0).max(1.0),
            2,
        );
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, (line.size().y + 22.0).max(44.0)),
            Sense::hover(),
        );
        // Action rows belong to the card itself, including its side padding.
        // The final row follows the bubble's bottom corners and margin.
        let last = index + 1 == card.buttons.len() && !card.needs_phone;
        let row_rect = Rect::from_min_max(
            rect.min - vec2(10.0, 0.0),
            rect.max + vec2(10.0, if last { 5.0 } else { 0.0 }),
        );
        let corners = CornerRadius {
            sw: if last { 10 } else { 0 },
            se: if last { 10 } else { 0 },
            ..CornerRadius::ZERO
        };
        let response = ui.interact(
            row_rect,
            bubble_id(&message.chat, &message.id).with(("interactive-action", index)),
            sense,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &button.label)
        });
        theme::reveal_focus(&response);
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                bubble_id(&message.chat, &message.id).with(("interactive-button", index)),
                row_rect,
            )
        });
        if ui.is_rect_visible(rect) {
            if enabled && (response.hovered() || response.has_focus()) {
                ui.painter().rect_filled(
                    row_rect,
                    corners,
                    palette
                        .text
                        .gamma_multiply(if response.is_pointer_button_down_on() {
                            0.08
                        } else {
                            0.04
                        }),
                );
            }
            ui.painter().hline(
                row_rect.x_range(),
                rect.top(),
                Stroke::new(1.0, palette.secondary.gamma_multiply(0.2)),
            );
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(2.0),
                    4.0,
                    Stroke::new(1.0, palette.link),
                    egui::StrokeKind::Inside,
                );
            }
            let inset = if icon.is_some() { 22.0 } else { 0.0 };
            let content_width = line.size().x + inset;
            let left = rect.center().x - content_width / 2.0;
            if let Some(icon) = icon {
                theme::paint_icon(
                    ui,
                    icon,
                    Rect::from_center_size(
                        egui::pos2(left + 7.0, rect.center().y),
                        Vec2::splat(14.0),
                    ),
                    14.0,
                    color,
                );
            }
            line.paint(
                ui,
                egui::pos2(left + inset, rect.center().y - line.size().y / 2.0),
                color,
            );
        }
        let reply = |choice| Action::ReplyInteractive {
            chat: message.chat.clone(),
            message: message.id.clone(),
            button: index,
            choice,
        };
        if !enabled {
            let reason = if sends
                && view
                    .interactive_pending
                    .contains(&(message.chat.clone(), message.id.clone()))
            {
                "Sending reply…"
            } else if sends && !view.connected {
                "Connect to WhatsApp to reply"
            } else if sends && !view.chat.can_send() {
                "This conversation is read-only"
            } else if sends && message.from_me {
                "Reply options are for the recipient"
            } else {
                "Open this option in WhatsApp Web or on your phone"
            };
            response.on_hover_text(format!("{}\n{reason}", button.label));
        } else if let Some(url) = &button.url {
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{url}", button.label))
                .clicked()
            {
                actions.push(Action::OpenUrl(url.clone()));
            }
        } else {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            match &button.action {
                InteractiveAction::Reply => {
                    if response
                        .on_hover_text(format!("Send reply: {}", button.label))
                        .clicked()
                    {
                        actions.push(reply(None));
                    }
                }
                InteractiveAction::Copy(code) => {
                    if response.on_hover_text("Copy code").clicked() {
                        actions.push(Action::CopyText(code.clone()));
                    }
                }
                InteractiveAction::Select(_) => {
                    if response.clicked() {
                        actions.push(Action::ShowDialog(crate::model::Dialog::InteractiveList {
                            chat: message.chat.clone(),
                            message: message.id.clone(),
                            button: index,
                        }));
                    }
                }
                InteractiveAction::Unavailable => {}
            }
        }
    }
    if card.needs_phone {
        ui.add_space(6.0);
        widgets::rich_text(
            ui,
            "More content in WhatsApp Web or on your phone",
            theme::regular(12.0),
            palette.secondary,
        );
    }
    ui.spacing_mut().item_spacing.y = spacing;
}

/// Bodies longer than this are laid out as a bounded prefix while collapsed.
const LONG_BODY_BYTES: usize = 16_000;
/// Lines of a long body that are laid out while it is collapsed.
const LONG_BODY_PREFIX_LINES: usize = 60;
/// Bytes of a long body that are laid out while it is collapsed.
const LONG_BODY_PREFIX_BYTES: usize = 8_000;

/// The part of a very long body worth laying out while it is collapsed, and
/// how many lines it leaves out. `None` for a body that is not long. The cut
/// falls on a line boundary when the first lines fit the byte budget, else on
/// a character boundary.
fn long_body_prefix(text: &str) -> Option<(&str, usize)> {
    if text.len() <= LONG_BODY_BYTES {
        return None;
    }
    let mut cut = text.len();
    let mut seen = 0;
    for (index, _) in text.match_indices('\n') {
        seen += 1;
        if seen == LONG_BODY_PREFIX_LINES {
            cut = index;
            break;
        }
    }
    if cut > LONG_BODY_PREFIX_BYTES {
        cut = LONG_BODY_PREFIX_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        // Prefer the last whole line inside the budget.
        if let Some(newline) = text[..cut].rfind('\n') {
            cut = newline;
        }
    }
    let rest = &text[cut..];
    let hidden = rest
        .lines()
        .count()
        .saturating_sub(usize::from(rest.starts_with('\n')));
    Some((&text[..cut], hidden))
}

/// Draws formatted message text. `reserve` leaves footer space on the last
/// line. `span` sets a minimum left-aligned row width for text below cards.
#[allow(clippy::too_many_arguments)]
fn rich_body(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    text: &str,
    width: f32,
    reserve: Option<f32>,
    span: Option<f32>,
    actions: &mut Vec<Action>,
    grow_emoji: bool,
) -> Option<Rect> {
    let style = markup::Style {
        size: BODY_SIZE,
        color: view.palette.text,
        secondary: view.palette.secondary,
        link: view.palette.link,
        mention: view.palette.accent,
    };
    // A very long body lays out only a bounded prefix while collapsed, so a
    // pasted wall of text costs a few dozen lines per frame, not the lot. The
    // revision key of such a body samples it instead of hashing every byte.
    let long = long_body_prefix(text);
    // An ordinary body that fits needs neither the revision key nor a second
    // layout: lay it out once and return.
    let mut whole = None;
    if long.is_none() {
        let laid = markup::layout_balanced(
            ui,
            text,
            &mentions_of(view, message),
            &style,
            width,
            grow_emoji,
        );
        if laid.line_count() <= 25 {
            return rich_body_full(
                ui, view, message, text, width, reserve, span, actions, laid, None, None,
            );
        }
        whole = Some(laid);
    }
    use std::hash::{Hash, Hasher};
    let mut revision = std::collections::hash_map::DefaultHasher::new();
    if long.is_some() {
        text.len().hash(&mut revision);
        let bytes = text.as_bytes();
        let middle = bytes.len() / 2;
        for range in [
            0..4096,
            middle - 2048..middle + 2048,
            bytes.len() - 4096..bytes.len(),
        ] {
            bytes[range].hash(&mut revision);
        }
    } else {
        text.hash(&mut revision);
    }
    let id = egui::Id::new((
        "long-body",
        view.transcription_account,
        &message.chat,
        &message.id,
        &view.chat.backend_origin,
        &view.chat.backend_account,
        revision.finish(),
    ));
    #[cfg(feature = "demo")]
    if message.id == "demo-long-body" && crate::demo::long_body_expanded() {
        ui.ctx().data_mut(|data| {
            if data.get_temp::<bool>(id).is_none() {
                data.insert_temp(id, true);
            }
        });
    }
    let expanded = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or(false);
    let (layout_text, left_out) = match long {
        Some((prefix, hidden)) if !expanded => (prefix, hidden),
        _ => (text, 0),
    };
    let laid = match whole {
        Some(laid) => laid,
        None => markup::layout_balanced(
            ui,
            layout_text,
            &mentions_of(view, message),
            &style,
            width,
            grow_emoji,
        ),
    };
    // A table counts one line per row, and the cut never splits a row.
    let total = laid.line_count();
    let shown = if expanded { total } else { total.min(25) };
    // Lines the prefix left out count towards the label and the test hook.
    let total = total + left_out;
    let height = if expanded {
        laid.galley.size().y
    } else {
        laid.lines_height(shown)
    };
    // Allocate first: outgoing rows align to the right, so the cursor's
    // minimum is not necessarily the origin of the allocated body.
    let (_, body) = ui.allocate_space(vec2(
        span.unwrap_or(width).max(laid.galley.size().x),
        height,
    ));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::LEFT)),
    );
    child.set_clip_rect(ui.clip_rect().intersect(body));
    // Keep the complete galley and transcript registration. Clipping, not a
    // substring, preserves markup, bidi, emoji and full-message copy/actions.
    rich_body_full(
        &mut child,
        view,
        message,
        text,
        width,
        None,
        span,
        actions,
        laid,
        (!expanded).then_some(height),
        // The text after the laid-out prefix still belongs to the copy.
        (!expanded && long.is_some()).then(|| &text[layout_text.len()..]),
    );
    let label = if expanded {
        crate::i18n::gettext(view.locale, "Show less").into_owned()
    } else {
        crate::i18n::gettext(view.locale, "Show more (+{count} lines)")
            .replace("{count}", &(total - shown).to_string())
    };
    let response = ui
        .add(egui::Button::new(egui::RichText::new(&label).color(view.palette.link)).frame(false))
        .tab_stop(Stop::BodyToggle(id.value()));
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, response.rect, 4.0);
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&message.chat, &message.id).with("collapse-toggle"),
            response.rect,
        );
        data.insert_temp(
            bubble_id(&message.chat, &message.id).with("collapse-rows"),
            (shown, total),
        );
    });
    if response.clicked() {
        ui.ctx().data_mut(|data| data.insert_temp(id, !expanded));
        ui.ctx().request_discard("message body expansion changed");
    }
    // The footer belongs below the toggle, never beside a hidden final row.
    None
}

/// How long a code panel shows "Copied" after copying its block.
const COPIED_FEEDBACK: Duration = Duration::from_millis(1200);

/// The code panel at `pointer`: on the panel itself or on its `hint`
/// ("Click to copy") in the band above it, which belongs to the panel.
fn code_panel_at(
    ui: &egui::Ui,
    panels: &[(usize, Rect)],
    hint: &str,
    pointer: egui::Pos2,
) -> Option<(usize, Rect)> {
    panels.iter().copied().find(|&(_, panel)| {
        panel.contains(pointer) || markup::code_hint_rect(ui, panel, hint).contains(pointer)
    })
}

/// The code panel under the pointer, if any, with its fill lifted by a
/// second layer of the panel's own tint. The pointer on the panel's `hint`
/// counts, so the hint stays while hovered. Paint it before the text so the
/// lift never tints the glyphs. A drag in progress gets no
/// lift: it is selecting text, not aiming at the panel.
fn code_panel_hover(
    ui: &egui::Ui,
    response: &egui::Response,
    panels: &[(usize, Rect)],
    hint: &str,
    fill: Color32,
) -> Option<usize> {
    if !response.contains_pointer() || response.dragged() {
        return None;
    }
    let pointer = ui.ctx().pointer_hover_pos()?;
    let (index, panel) = code_panel_at(ui, panels, hint, pointer)?;
    ui.painter().rect_filled(panel, 4.0, fill);
    Some(index)
}

/// Each fenced code panel copies its exact block, fences and prose
/// excluded, on a plain click anywhere on it. "Click to copy" shows on
/// hover or focus, and "Copied" with a check after a copy, in the band
/// reserved above the panel; the language label keeps the band's start.
///
/// The panel uses the body's own click-and-drag response, so selection
/// keeps working:
/// - egui reports `clicked()` only for a press and release within the drag
///   threshold, so a selection drag never copies.
/// - A drag that ends on the body, or a double or triple click (word and
///   line selection), marks the body as holding a selection. The mark
///   clears when egui's label selection is gone or has moved to another
///   widget. A click while marked only clears the selection, as before.
/// - A plain click waits out the double-click delay before copying, so
///   the first half of a double click never copies the block. Any new
///   press or drag in that wait drops the copy (a drag selects part of the
///   code), and so does the block leaving the screen: a copy never fires
///   later, over whatever the clipboard holds by then.
/// - A click on the "Click to copy" hint copies like one on the panel.
/// - Clicks with modifiers and clicks in message-selection mode keep their
///   own meaning.
///
/// Keyboard and screen readers: each panel has a focusable "Copy code"
/// widget on its band; Enter or Space copies. It senses no clicks or drags:
/// on top of the text it would take hover from the body, and egui would
/// then drop the selection on every press.
#[allow(clippy::too_many_arguments)]
fn code_panel_copy(
    ui: &mut egui::Ui,
    view: &View<'_>,
    id: egui::Id,
    response: &egui::Response,
    text: &str,
    panels: &[(usize, Rect)],
    hovered: Option<usize>,
    palette: &Palette,
) {
    if panels.is_empty() {
        return;
    }
    if hovered.is_some() {
        // After the text, whose selection asks for a text cursor.
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let blocks = markup::code_block_details(text);
    let hint_label = crate::i18n::gettext(view.locale, "Click to copy");
    let selection_id = id.with("code-copy-selection");
    let pending_id = id.with("code-copy-pending");
    let owns_selection = ui
        .ctx()
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .and_then(|plugin| plugin.lock().selection_widget_ids(ui.ctx().viewport_id()))
        .is_some_and(|ids| ids.contains(&response.id));
    let mut selected = owns_selection
        && ui
            .ctx()
            .data(|data| data.get_temp::<bool>(selection_id))
            .unwrap_or(false);
    let selects = response.double_clicked() || response.triple_clicked();
    if response.drag_stopped() || selects {
        selected = true;
    }
    let now = ui.input(|input| input.time);
    let delay = ui
        .ctx()
        .options(|options| options.input_options.max_double_click_delay);
    // The waiting copy: block index, click time and the frame that last
    // saw its block on screen.
    let frame = ui.ctx().cumulative_frame_nr();
    let mut pending: Option<(usize, f64, u64)> = ui.ctx().data(|data| data.get_temp(pending_id));
    let pressed = ui.input(|input| input.pointer.any_pressed());
    if selects || pressed || response.drag_started() {
        pending = None;
    }
    pending = pending.filter(|&(index, _, seen)| {
        // Shown in the previous frame and still on screen now.
        seen + 1 >= frame
            && panels
                .iter()
                .any(|&(shown, panel)| shown == index && ui.is_rect_visible(panel))
    });
    if response.clicked() && !selects {
        if selected {
            // This click only collapsed the selection.
            selected = false;
        } else if !view.selecting && ui.input(|input| input.modifiers.is_none()) {
            pending = response
                .interact_pointer_pos()
                .and_then(|pointer| code_panel_at(ui, panels, hint_label.as_ref(), pointer))
                .map(|(index, _)| (index, now, frame));
        }
    }
    let mut copy = None;
    if let Some((index, at, _)) = pending {
        if now - at >= delay {
            copy = Some(index);
            pending = None;
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(delay - (now - at)));
        }
    }
    let copy_code = crate::i18n::gettext(view.locale, "Copy code");
    for &(index, panel) in panels {
        let Some(block) = blocks.get(index) else {
            continue;
        };
        let focus = ui.interact(
            markup::code_label_band(panel),
            id.with(("code-copy-focus", index)),
            Sense::FOCUSABLE,
        );
        focus.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                copy_code.as_ref(),
            )
        });
        theme::reveal_focus(&focus);
        let keyed = focus.has_focus()
            && ui.input(|input| {
                input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
            });
        let copied_id = id.with(("copied", index));
        if keyed || copy == Some(index) {
            crate::transcript::copy_literal(ui.ctx(), block.text.clone());
            ui.ctx()
                .data_mut(|data| data.insert_temp(copied_id, Instant::now()));
            ui.ctx().request_repaint_after(COPIED_FEEDBACK);
        }
        let copied_at: Option<Instant> = ui.ctx().data(|data| data.get_temp(copied_id));
        let copied = copied_at.is_some_and(|at| at.elapsed() < COPIED_FEEDBACK);
        if copied && let Some(at) = copied_at {
            ui.ctx()
                .request_repaint_after(COPIED_FEEDBACK.saturating_sub(at.elapsed()));
        }
        let hint = if copied {
            Some(markup::paint_code_hint(
                ui,
                panel,
                crate::i18n::gettext(view.locale, "Copied").as_ref(),
                palette.secondary,
                Some(palette.accent),
            ))
        } else if hovered == Some(index) || focus.has_focus() {
            Some(markup::paint_code_hint(
                ui,
                panel,
                hint_label.as_ref(),
                palette.secondary,
                None,
            ))
        } else {
            None
        };
        if let Some(language) = &block.language {
            markup::put_code_language(
                ui,
                panel,
                language,
                palette.surface_active,
                palette.text,
                hint,
            );
        }
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(selection_id, selected);
        match pending {
            Some((index, at, _)) => {
                data.insert_temp(pending_id, (index, at, frame));
            }
            None => data.remove::<(usize, f64, u64)>(pending_id),
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn rich_body_full(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    text: &str,
    width: f32,
    reserve: Option<f32>,
    span: Option<f32>,
    actions: &mut Vec<Action>,
    laid: std::sync::Arc<markup::Text>,
    displayed_height: Option<f32>,
    left_out: Option<&str>,
) -> Option<Rect> {
    let palette = view.palette;
    let rtl = crate::bidi::message_rtl(text);
    let last_row = laid.last_line_width();
    // Right-aligned text ends at the block's edge. Like official WhatsApp,
    // only a single line keeps the time beside it; otherwise it gets a row.
    let single = laid.galley.rows.len() == 1 && span.is_none();
    let inline = reserve.filter(|reserve| last_row + 8.0 + reserve <= width && (!rtl || single));
    let size = laid.galley.size();
    let mut allocation = match inline {
        Some(reserve) => vec2(size.x.max(last_row + 8.0 + reserve), size.y),
        None => size,
    };
    if let Some(span) = span {
        // Span the card width and keep the text left-aligned in own bubbles.
        allocation.x = allocation.x.max(span);
    }
    // Register the body for transcript formatting when copying across messages.
    if let Some(copy_rows) = view.copy_rows {
        let mut row = transcript_row(
            view,
            message,
            laid.unbroken_text().to_owned(),
            laid.placements().to_vec(),
        );
        if let Some(broken) = laid.broken_text() {
            // A drag selection copies the laid-out text, breaks included;
            // the row matches against it and drops the inserted characters.
            row.broken = Some(broken.to_owned());
            row.inserted = laid.inserted().to_vec();
        }
        if let Some(rest) = left_out.filter(|rest| !rest.is_empty()) {
            // Plain text of the whole message, cached: parsing is cheap next to
            // a layout, but a 180 KB body should not be parsed every frame.
            let key = bubble_id(&view.chat.id, &message.id).with(("copy-tail", text.len()));
            let mentions = mentions_of(view, message);
            let whole: String = ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_insert_with(key, || markup::plain(text, &mentions))
                    .clone()
            });
            row.tail = match whole.strip_prefix(laid.unbroken_text()) {
                Some(after) => after.to_owned(),
                None => markup::plain(rest, &mentions),
            };
        }
        copy_rows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(row);
    }
    // Click links and drag to select text.
    // Text selection and web links do not need a sequential Tab stop.
    // The surrounding transcript remains available to accessibility readers.
    let (_, rect) = ui.allocate_space(allocation);
    // egui matches selection endpoints to widgets by id every frame and drops
    // the selection when one is missed. A positional auto id shifts whenever
    // a sibling allocates differently (virtualized rows), killing the
    // selection mid-drag; an explicit id keeps the anchor alive.
    let id = bubble_id(&view.chat.id, &message.id);
    // Starting a browser-style sweep on a plain text message should work from
    // anywhere in its bubble, including the footer and generous side padding.
    // Captioned media keeps the narrower expansion so this response cannot
    // cover the picture or another control inside the same bubble.
    let selection_rect = ui
        .ctx()
        .data(|data| data.get_temp::<Rect>(id.with("rect")))
        .map(|bubble| {
            // Virtualized rows can move between frames. Align the cached bubble
            // to this frame's body before expanding its input target, so it
            // cannot cover a neighboring message after a layout change.
            let bubble = ui
                .ctx()
                .data(|data| data.get_temp::<Rect>(id.with("body")))
                .map(|previous| {
                    let mut bubble = bubble.translate(rect.min - previous.min);
                    bubble.max += rect.size() - previous.size();
                    bubble
                })
                .unwrap_or(bubble);
            if matches!(message.content, Content::Text { .. }) {
                let mut target = bubble.union(rect);
                // Sender names remain independent clickable controls above
                // the body, even without an internal quote card separating them.
                if let Some(sender) = ui
                    .ctx()
                    .data(|d| d.get_temp::<Rect>(id.with("sender-name")))
                {
                    target.min.y = target.min.y.max(sender.bottom());
                }
                // Only an internal preview clips this selection target. The
                // reply tail is outside the body and must not erase the first
                // text line or intercept its link/selection gestures.
                if matches!(
                    message.content,
                    Content::Text {
                        preview: Some(_),
                        ..
                    }
                ) && let Some(card) = ui
                    .ctx()
                    .data(|data| data.get_temp::<Rect>(id.with("preview")))
                {
                    target.min.y = target.min.y.max(card.bottom());
                }

                target
            } else {
                rect.expand2(vec2(10.0, 6.0)).intersect(bubble).union(rect)
            }
        })
        .unwrap_or(rect);
    let selection_rect = selection_rect.with_min_y(
        view.covered
            .map(|older| older.bottom())
            .unwrap_or(selection_rect.top())
            .max(selection_rect.top()),
    );
    let response = ui.interact(
        selection_rect,
        id.with("body-text"),
        Sense::CLICK | Sense::DRAG,
    );
    // The expanded target owns pointer input in the padding. Preserve the
    // bubble gestures that lived there before, while double-clicks on actual
    // text still select a word.
    let padding = response
        .interact_pointer_pos()
        .is_some_and(|pointer| !rect.contains(pointer));
    if padding {
        reply_on_double_click(&response, message, actions);
        if response.clicked() && !response.double_clicked() {
            let modifiers = ui.input(|input| input.modifiers);
            if view.selecting {
                actions.push(if modifiers.shift {
                    Action::SelectRange(message.id.clone())
                } else {
                    Action::ToggleSelected(message.id.clone())
                });
            } else if modifiers.command {
                // Jump reply-linked bubbles; select the rest.
                if !super::reply_threads::command_click(
                    ui.ctx(),
                    &message.chat,
                    &message.id,
                    actions,
                ) {
                    actions.push(Action::SelectMessage(message.id.clone()));
                }
            }
        }
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            id.with("body-text").with("selection-row-owner"),
            view.link_menu_owner.unwrap_or(id),
        );
    });
    // Store the body rect for selection tests.
    ui.ctx().data_mut(|data| {
        data.insert_temp(id.with("body"), rect);
    });
    // Keep off-screen selected bodies registered so scrolling does not lose
    // the selection anchor or omit copied text.
    let visible = ui.is_rect_visible(rect);
    let selection_alive = ui.input(|input| input.pointer.primary_down())
        || ui
            .ctx()
            .plugin_opt::<egui::text_selection::LabelSelectionState>()
            .is_some_and(|plugin| plugin.lock().has_selection());
    let origin = if rtl && inline.is_none() {
        pos2(rect.right() - size.x, rect.top())
    } else {
        rect.min
    };
    // Pipe tables: scrolled sideways when wider than the body, which then
    // clips the cells to its own width; the panel and rules go under the text.
    let table_offsets = markup::table::scroll(ui, id, origin, &laid, visible);
    let laid = laid.scrolled(&table_offsets);
    let clip = ui.clip_rect();
    // What the body shows: link hit areas stay inside it too.
    let shown = if laid.has_scrolling_table() {
        clip.intersect(Rect::from_x_y_ranges(rect.x_range(), clip.y_range()))
    } else {
        clip
    };
    ui.set_clip_rect(shown);
    if (visible || selection_alive) && !laid.tables().is_empty() {
        markup::table::paint(
            ui.painter(),
            origin,
            &laid,
            &table_offsets,
            displayed_height,
            &markup::table::Colors {
                fill: palette.text.gamma_multiply(0.05),
                rule: palette.outline,
                bar: palette.secondary.gamma_multiply(0.5),
            },
        );
    }
    if visible || selection_alive {
        // Quiet inset panels behind fenced code and quote rows, painted
        // under the text. Each code panel copies its block on a click; the
        // hovered one lifts by a second layer of the same tint.
        let panel_fill = palette.text.gamma_multiply(0.05);
        let code_panels = markup::paint_row_panels(
            ui.painter(),
            rect,
            origin,
            &laid,
            displayed_height,
            panel_fill,
            palette.accent.gamma_multiply(0.5),
        );
        let hovered_panel = if view.selecting {
            None
        } else {
            code_panel_hover(
                ui,
                &response,
                &code_panels,
                crate::i18n::gettext(view.locale, "Click to copy").as_ref(),
                panel_fill,
            )
        };
        markup::paint_selectable_height(
            ui,
            laid.as_ref(),
            &response,
            origin,
            palette.text,
            visible,
            displayed_height,
        );
        code_panel_copy(
            ui,
            view,
            id,
            &response,
            text,
            &code_panels,
            hovered_panel,
            &palette,
        );
    }
    ui.set_clip_rect(clip);
    let web_links: Vec<(Rect, String)> = laid
        .links
        .iter()
        .filter(|(_, url)| url.starts_with("https://") || url.starts_with("http://"))
        .flat_map(|(range, url)| {
            crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)
                .into_iter()
                .map(|(_, bounds)| {
                    (
                        bounds.translate(origin.to_vec2()).intersect(shown),
                        url.clone(),
                    )
                })
        })
        .filter(|(rect, _)| rect.is_positive())
        .collect();
    // Child captions retain their own selection IDs but accumulate hits for
    // the one bubble which owns their popup. Clear once in bubble_frame.
    let owner = view.link_menu_owner.unwrap_or(id);
    ui.ctx().data_mut(|data| {
        let mut hits = data
            .get_temp::<Vec<(Rect, String)>>(owner.with("web-link-hits"))
            .unwrap_or_default();
        hits.extend(web_links);
        data.insert_temp(owner.with("web-link-hits"), hits);
    });
    let message_number = crate::i18n::gettext(view.locale, "Message");
    let copy_number = crate::i18n::gettext(view.locale, "Copy number");
    let menu_labels = [message_number.as_ref(), copy_number.as_ref()];
    for (link_index, (range, url)) in laid.links.iter().enumerate() {
        let Some(phone) = url.strip_prefix("tel:") else {
            continue;
        };
        let number = phone.strip_prefix('+').unwrap_or(phone);
        let copy_text = laid.link_copy_text(link_index);
        for (row, bounds) in crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end) {
            if displayed_height.is_some_and(|height| bounds.top() >= height) {
                continue;
            }
            // In a table scrolled past the body's edge, only the shown part.
            let hit = bounds.translate(origin.to_vec2()).expand(2.0);
            let hit = if laid.has_scrolling_table() {
                hit.intersect(shown)
            } else {
                hit
            };
            if !hit.is_positive() {
                continue;
            }
            let link = ui
                .interact(
                    hit,
                    bubble_id(&view.chat.id, &message.id).with((
                        "phone-link",
                        range.start,
                        range.end,
                        row,
                    )),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            link.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), number)
            });
            theme::reveal_focus(&link);
            let link = focus::phone_link(link);
            egui::Popup::menu(&link)
                .id(link.id.with("popup"))
                .width(widgets::menu_width(ui, &menu_labels, true))
                .frame(widgets::menu_frame(&view.palette))
                .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
                .show(|ui| {
                    #[cfg(test)]
                    let message_rect =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 28.0));
                    let message_clicked =
                        widgets::menu_item(ui, &view.palette, None, message_number.as_ref());
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(link.id.with("test-message-action"), message_rect);
                    });
                    if message_clicked {
                        actions.push(Action::NewContact {
                            phone: number.to_owned(),
                            first: String::new(),
                            last: String::new(),
                            to_phone: None,
                        });
                    }
                    #[cfg(test)]
                    let copy_rect =
                        Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 28.0));
                    let copy_clicked = widgets::menu_item(
                        ui,
                        &view.palette,
                        Some(Icon::Copy),
                        copy_number.as_ref(),
                    );
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(link.id.with("test-copy-action"), copy_rect);
                    });
                    if copy_clicked {
                        actions.push(Action::CopyText(copy_text.clone()));
                    }
                });
        }
    }
    // A modified click on a link belongs to the link, never to the message.
    // The pointer position comes from hover, as in the link branch below:
    // on the release frame that decides `clicked` there is no interaction
    // position left, and the gesture would fire beside the open.
    let over_link = !laid.links.is_empty()
        && response.hover_pos().is_some_and(|pos| {
            laid.galley.rows.iter().any(|row| {
                Rect::from_min_size(origin + row.pos.to_vec2(), row.row.size).contains(pos)
            }) && {
                laid.char_at_pos(pos - origin)
                    .and_then(|at| laid.link_at(at))
                    .is_some()
            }
        });
    if response.clicked()
        && !response.double_clicked()
        && !padding
        && !view.selecting
        && !over_link
        && ui.input(|input| input.modifiers.command)
        && crate::app::can_select(&message.content)
    {
        // The text hit target owns clicks on the words themselves: a
        // modified click there jumps a reply-linked bubble, as in the
        // padding, and keeps selecting an unrelated one.
        if !super::reply_threads::command_click(ui.ctx(), &message.chat, &message.id, actions) {
            actions.push(Action::SelectMessage(message.id.clone()));
        }
    }
    if !laid.links.is_empty()
        && let Some(pos) = response.hover_pos()
        && laid
            .galley
            .rows
            .iter()
            .any(|row| Rect::from_min_size(origin + row.pos.to_vec2(), row.row.size).contains(pos))
        && let Some(url) = laid
            .char_at_pos(pos - origin)
            .and_then(|at| laid.link_at(at))
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        response.clone().on_hover_text(url);
        if !url.starts_with("tel:") && response.clicked() {
            actions.push(Action::OpenUrl(url.to_owned()));
        }
    }
    inline.map(|reserve| {
        Rect::from_min_max(
            pos2(rect.right() - reserve, rect.bottom() - 15.0),
            rect.right_bottom(),
        )
    })
}

/// Local cards never alter the message, outgoing content or supplied previews.
/// Merely measuring an off-screen bubble must not grant a website request.
fn local_link_previews(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    text: &str,
    supplied: Option<&LinkPreview>,
    width: f32,
    actions: &mut Vec<Action>,
) -> bool {
    if !view.local_previews || view.selecting {
        return false;
    }
    let mut drawn = false;
    let mut preferences = false;
    for url in markup::links(text)
        .into_iter()
        .filter(|url| url.starts_with("https://"))
    {
        if supplied.is_some_and(|card| card.covers_url(&url)) {
            continue;
        }
        let request_url = if view.clean_links {
            crate::link_policy::without_tracking(&url)
        } else {
            url.clone()
        };
        let state = view
            .preview_worker
            .and_then(|worker| worker.status(view.transcription_account, &request_url));
        let action = |automatic, retry| Action::FetchLinkPreview {
            account: view.transcription_account.to_owned(),
            chat: message.chat.clone(),
            message: message.id.clone(),
            url: url.clone(),
            automatic,
            retry,
        };
        // A failed fetch stays quiet: no unavailable row, no retry button,
        // no extra space under the text.
        if matches!(state, Some(crate::preview_worker::Status::Failed)) {
            continue;
        }
        drawn = true;
        preferences |= state.is_some() && !view.auto_previews;
        ui.add_space(5.0);
        ui.push_id(("local-preview", &url), |ui| {
            ui.set_max_width(width);
            match state {
                Some(crate::preview_worker::Status::Ready(preview)) => {
                    let host = reqwest::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
                    let response = Frame::new()
                        .fill(view.palette.window.gamma_multiply(0.35))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width((width - 16.0).max(1.0));
                            ui.horizontal(|ui| {
                                if let Some(bytes) = &preview.image {
                                    use std::hash::{Hash, Hasher};
                                    let mut hash = std::collections::hash_map::DefaultHasher::new();
                                    (view.transcription_account, &url, bytes).hash(&mut hash);
                                    let uri = format!("bytes://local-link-preview/{:x}.png", hash.finish());
                                    if ui.is_rect_visible(ui.max_rect()) {
                                        crate::image_cache::include(ui.ctx(), &uri, bytes);
                                    }
                                    ui.add(egui::Image::new(uri).fit_to_exact_size(Vec2::splat(64.0)).corner_radius(4.0));
                                }
                                ui.vertical(|ui| {
                                    if let Some(title) = &preview.title {
                                        let line = widgets::line(ui, title, theme::semibold(13.5), view.palette.text, ui.available_width(), 2);
                                        let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
                                        line.paint(ui, rect.min, view.palette.text);
                                    }
                                    if let Some(description) = &preview.description {
                                        let line = widgets::line(ui, description, theme::regular(12.5), view.palette.secondary, ui.available_width(), 2);
                                        let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
                                        line.paint(ui, rect.min, view.palette.secondary);
                                    }
                                    theme::text(ui, &host, theme::regular(12.0), view.palette.dim);
                                });
                            });
                        }).response;
                    if ui.interact(response.rect, ui.id().with("open"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&url).clicked() {
                        actions.push(Action::OpenUrl(url.clone()));
                    }
                }
                Some(crate::preview_worker::Status::Loading) => {
                    ui.horizontal(|ui| { ui.spinner(); ui.label(crate::i18n::gettext(view.locale, "Fetching preview...")); });
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
                Some(crate::preview_worker::Status::Failed) => {
                    // Skipped before this card: a failed fetch stays quiet.
                }
                None => {
                    let response = ui.small_button(crate::i18n::gettext(view.locale, "Fetch preview")).on_hover_text(crate::i18n::gettext(view.locale, "Contacts this website directly, sharing your IP address and this URL:\n{url}").replace("{url}", &request_url));
                    ui.ctx().data_mut(|data| data.insert_temp(
                        bubble_id(&message.chat, &message.id).with(("fetch-preview", &url)), response.rect));
                    if response.clicked() || (view.auto_previews && ui.is_rect_visible(response.rect)) {
                        actions.push(action(!response.clicked(), false));
                    }
                }
            }
        });
    }
    // One settings affordance per message, not one under every URL card.
    if preferences
        && ui
            .small_button(crate::i18n::gettext(
                view.locale,
                "Automatic previews in Preferences > Privacy",
            ))
            .clicked()
    {
        actions.push(Action::LinkPreviewPreferences);
    }
    drawn
}

/// Link preview with image, title, and description.
fn preview_card(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    preview: &LinkPreview,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let thumbnail = message.thumbnail.as_deref();
    let domain = preview
        .url
        .split("://")
        .nth(1)
        .unwrap_or(&preview.url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned();
    let response = Frame::new()
        .fill(palette.window.gamma_multiply(0.35))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            // Include margins in the settled card width.
            let card_width = (width - 16.0).max(0.0);
            ui.set_width(card_width);
            // Limit text to the space beside the thumbnail and keep it
            // left-aligned in own bubbles.
            let column = (card_width - if thumbnail.is_some() { 72.0 } else { 0.0 }).max(0.0);
            ui.allocate_ui_with_layout(vec2(card_width, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(card_width);
                ui.horizontal(|ui| {
                    if let Some(bytes) = thumbnail {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                        // Off-screen cards are laid out too; only a visible
                        // one keeps its thumbnail resident.
                        if ui.is_rect_visible(rect) {
                            let uri = thumbnail_uri(ui.ctx(), &message.chat, &message.id, bytes);
                            egui::Image::new(uri)
                                .fit_to_exact_size(rect.size())
                                .corner_radius(4.0)
                                .paint_at(ui, rect);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.set_width(column);
                        if let Some(title) = &preview.title {
                            widgets::rich_text(ui, title, theme::semibold(13.5), palette.text);
                        }
                        if let Some(description) = &preview.description {
                            let line = widgets::line(
                                ui,
                                description,
                                theme::regular(12.5),
                                palette.secondary,
                                ui.available_width(),
                                2,
                            );
                            let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
                            line.paint(ui, rect.min, palette.secondary);
                        }
                        theme::text(ui, &domain, theme::regular(12.0), palette.dim);
                    });
                });
            });
        })
        .response;
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("preview"),
            response.rect,
        );
    });
    let response = ui
        .interact(
            response.rect,
            ui.id().with(("preview", &message.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        actions.push(Action::OpenUrl(preview.url.clone()));
    }
}

/// A location as a card: the map preview WhatsApp sent across the top, then
/// a pinned title, an optional detail line, and a link to open the spot.
#[expect(clippy::too_many_arguments)]
fn location_card(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    preview_key: &str,
    title: &str,
    detail: Option<String>,
    note: Option<String>,
    (latitude, longitude): (f64, f64),
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    // A bounded, left-aligned layout: own bubbles inherit right-to-left flow,
    // which would otherwise stretch the card and make its width oscillate.
    let card = ui.available_width().min(LOCATION_CARD_WIDTH);
    ui.allocate_ui_with_layout(vec2(card, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(card);
        ui.spacing_mut().item_spacing.y = 2.0;
        // The preview already marks the spot. Crop the square preview to the
        // card's shape.
        if let Some(bytes) = message.thumbnail.as_deref()
            && !bytes.is_empty()
        {
            let uri = thumbnail_uri(ui.ctx(), &message.chat, preview_key, bytes);
            let height = (card * 0.56).round();
            let crop = (1.0 - height / card) / 2.0;
            ui.add(
                egui::Image::new(uri)
                    .maintain_aspect_ratio(false)
                    .uv(Rect::from_min_max(pos2(0.0, crop), pos2(1.0, 1.0 - crop)))
                    .fit_to_exact_size(Vec2::new(card, height))
                    .corner_radius(8.0),
            );
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            theme::icon(ui, Icon::MapPin, 16.0, palette.accent);
            widgets::rich_text(ui, title, theme::medium(14.0), palette.text);
        });
        if let Some(detail) = detail {
            widgets::rich_text(ui, &detail, theme::regular(12.5), palette.secondary);
        }
        if let Some(note) = note {
            widgets::rich_text(ui, &note, theme::regular(12.5), palette.secondary);
        }
        if theme::link(
            ui,
            crate::i18n::gettext(view.locale, "Open in a map").as_ref(),
            theme::regular(12.5),
            palette.link,
        )
        .clicked()
        {
            let spot = Spot {
                latitude,
                longitude,
            };
            actions.push(Action::OpenUrl(crate::geo::map_url(spot)));
        }
    });
}

pub(crate) fn thumbnail_uri(ctx: &egui::Context, chat: &str, id: &str, bytes: &[u8]) -> String {
    let uri = format!(
        "bytes://thumb-{}-{}",
        chat.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>(),
        id
    );
    crate::image_cache::include(ctx, &uri, bytes);
    uri
}

/// Default image bounds based on [`CARD_WIDTH`].
const PICTURE_WIDTH: f32 = CARD_WIDTH;
const PICTURE_HEIGHT: f32 = 440.0;
/// A lone picture may use up to this share of the chat pane's width...
const SINGLE_PICTURE_PANE_SHARE: f32 = 0.65;
/// ...but never more than this many points.
const SINGLE_PICTURE_MAX_WIDTH: f32 = 560.0;
/// The whole message unit (picture plus bubble chrome) may use this share of
/// the window height.
const SINGLE_PICTURE_UNIT_SHARE: f32 = 0.6;
/// Height the bubble chrome takes around a picture: caption, footer,
/// reactions and padding.
const SINGLE_PICTURE_CHROME: f32 = 64.0;

/// The box a lone image is fitted into: `min(560, 0.65 * pane)` wide and
/// `0.6 * window height - 64` tall. [`fit_picture`] keeps the aspect, never
/// upscales and keeps its own 120 by 90 minimums.
fn single_picture_box(pane_width: f32, window_height: f32) -> Vec2 {
    vec2(
        SINGLE_PICTURE_MAX_WIDTH.min(SINGLE_PICTURE_PANE_SHARE * pane_width),
        (SINGLE_PICTURE_UNIT_SHARE * window_height - SINGLE_PICTURE_CHROME).max(120.0),
    )
}

fn picture_pane_id() -> egui::Id {
    egui::Id::new("single-picture-pane-width")
}

/// Remembers the chat pane's width for this frame, so picture sizing (which
/// runs deep inside a bubble) knows the pane it sits in.
fn note_picture_pane(ctx: &egui::Context, pane_width: f32) {
    ctx.data_mut(|data| data.insert_temp(picture_pane_id(), pane_width));
}

/// The lone-image box for the current pane and window, once the pane is known.
fn single_picture_box_now(ctx: &egui::Context) -> Option<Vec2> {
    let pane = ctx.data(|data| data.get_temp::<f32>(picture_pane_id()))?;
    Some(single_picture_box(pane, ctx.content_rect().height()))
}
/// A caption never wraps narrower than this under a slim portrait picture:
/// a tall screenshot must not squeeze its caption into a one-word column.
const CAPTION_MIN_WRAP: f32 = 200.0;
const STICKER_SIDE: f32 = 180.0;
/// Height of a header row, the chat list's and the conversation's alike, so
/// their titles share a centre line.
pub(crate) const HEADER_ROW: f32 = 44.0;

/// Fits an image within bounds without upscaling and with a readable minimum.
fn fit_picture(width: f32, height: f32, max_width: f32, max_height: f32) -> Vec2 {
    let (width, height) = if width > 0.0 && height > 0.0 {
        (width, height)
    } else {
        (4.0, 3.0)
    };
    let max_width = max_width.max(0.0);
    let max_height = max_height.max(0.0);
    let scale = (max_width / width).min(max_height / height).clamp(0.0, 1.0);
    let scale = if width * scale < 120.0 {
        (120.0 / width).min(max_width / width).max(0.0)
    } else {
        scale
    };
    vec2(
        (width * scale).max(0.0),
        (height * scale).max(90.0).max(0.0),
    )
}

/// Fits a sticker to the standard square size.
fn fit_sticker(width: f32, height: f32) -> Vec2 {
    let (width, height) = if width > 0.0 && height > 0.0 {
        (width, height)
    } else {
        (1.0, 1.0)
    };
    let scale = (STICKER_SIDE / width).min(STICKER_SIDE / height);
    vec2(width * scale, height * scale)
}

/// Reserved size for an image or video before and after download.
fn frame_size(
    media: &Media,
    thumbnail_hint: Option<(u32, u32)>,
    max_width: f32,
    max_height: f32,
) -> Vec2 {
    let (w, h) = match (media.width, media.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => match thumbnail_hint {
            Some((w, h)) if w > 0 && h > 0 => (w as f32, h as f32),
            _ => (4.0, 3.0),
        },
    };
    fit_picture(w, h, max_width, max_height)
}

/// Draws an image or sticker, using its preview until downloaded. Returns its width.
fn picture(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    width: f32,
    sticker: Option<bool>,
    actions: &mut Vec<Action>,
) -> Rect {
    let palette = view.palette;
    let radius = picture_radius(&palette, message);
    let (max_width, max_height) = match sticker {
        Some(_) => (STICKER_SIDE, STICKER_SIDE),
        None => match single_picture_box_now(ui.ctx()) {
            // Only a message's own image grows; card pictures keep their size.
            Some(boxed) if matches!(message.content, Content::Image { .. }) => {
                (width.min(boxed.x), boxed.y)
            }
            _ => (width.min(PICTURE_WIDTH), PICTURE_HEIGHT),
        },
    };
    if let Some(path) = &media.path {
        // Phones often leave a sticker's animated flag out, so a downloaded
        // file that says it moves is played as well.
        let sticker = sticker.map(|animated| animated || crate::ui::picker::moves(ui.ctx(), path));
        if sticker == Some(true) {
            let size = fit_sticker(
                media.width.unwrap_or(180) as f32,
                media.height.unwrap_or(180) as f32,
            );
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let mut unreadable = false;
            if ui.is_rect_visible(rect) {
                match animation::frame(ui, path, rect, view.animate && response.hovered()) {
                    animation::Frame::Ready(texture) => {
                        ui.painter().image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    frame => {
                        ui.painter().rect_filled(rect, radius, palette.surface);
                        theme::paint_icon(ui, Icon::Sticker, rect, 32.0, palette.secondary);
                        // A file that is gone or does not decode would stay
                        // this placeholder for good (#603).
                        unreadable = matches!(frame, animation::Frame::Unavailable);
                    }
                }
            }
            if unreadable {
                actions.push(unreadable_media(view, message, path));
            } else if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::PreviewSticker(path.clone()));
            }
            return rect;
        }
        // A row that is off screen only reserves its space. Loading the image
        // decodes it and uploads a texture, so it waits until it is scrolled
        // into view, and `image_cache` can release it once it leaves again.
        // The space is the size the picture was last drawn at, when known:
        // a message without dimensions (or with wrong ones) would otherwise
        // take one height on screen and another off it, and a picture across
        // the top edge of a transcript held at its end would flip between
        // them on every frame, shaking the whole chat (#179).
        let fit = |pixels: Vec2| {
            if sticker.is_some() {
                fit_sticker(pixels.x, pixels.y)
            } else {
                fit_picture(pixels.x, pixels.y, max_width, max_height)
            }
        };
        let pixels_id = egui::Id::new(("picture-pixels", path));
        let drawn = ui.ctx().data(|data| data.get_temp::<Vec2>(pixels_id));
        let reserved = drawn.map_or_else(|| frame_size(media, None, max_width, max_height), fit);
        let position = ui.next_widget_position();
        if !ui.is_rect_visible(Rect::from_min_size(position, reserved)) {
            return ui.allocate_exact_size(reserved, Sense::hover()).0;
        }
        let image = widgets::file_image(ui, path);
        return match image.load_for_size(ui.ctx(), vec2(max_width, max_height)) {
            Ok(egui::load::TexturePoll::Ready { texture }) => {
                if drawn != Some(texture.size) {
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(pixels_id, texture.size));
                }
                let size = fit(texture.size);
                let response = ui.add(
                    image
                        .fit_to_exact_size(size)
                        .corner_radius(if sticker.is_some() { 0.0 } else { radius })
                        .sense(Sense::click()),
                );
                let rect = response.rect;
                if response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let action = match sticker {
                        Some(_) => Action::PreviewSticker(path.clone()),
                        None => match crate::image_preview::open_target(path, true) {
                            crate::image_preview::OpenTarget::Preview => Action::PreviewImage {
                                path: path.clone(),
                                chat: view.chat.id.clone(),
                                message: message.id.clone(),
                                card: None,
                            },
                            crate::image_preview::OpenTarget::External => {
                                Action::OpenFile(path.clone())
                            }
                        },
                    };
                    actions.push(action);
                }
                rect
            }
            Ok(egui::load::TexturePoll::Pending { .. }) => {
                // A picture released while away loads again at its old size.
                let size = match drawn {
                    Some(pixels) => fit(pixels),
                    None if sticker.is_some() => Vec2::splat(STICKER_SIDE),
                    None => frame_size(media, None, max_width, max_height),
                };
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                    theme::paint_spinner(ui, rect, 22.0, palette.accent);
                }
                rect
            }
            Err(_) if sticker.is_some() || !path.is_file() => {
                // A sticker has nothing else to open it with, and a file that
                // is gone has nothing to open: the bubble downloads it again,
                // or offers to, instead of drawing a dead picture (#603).
                let size = drawn.map_or_else(
                    || {
                        if sticker.is_some() {
                            Vec2::splat(STICKER_SIDE)
                        } else {
                            frame_size(media, None, max_width, max_height)
                        }
                    },
                    fit,
                );
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                }
                actions.push(unreadable_media(view, message, path));
                rect
            }
            Err(_) => {
                let size = frame_size(media, None, max_width, max_height);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, radius, palette.surface);
                    theme::paint_icon(ui, Icon::CircleAlert, rect, 24.0, palette.danger);
                    ui.painter().text(
                        rect.center() + vec2(0.0, 24.0),
                        Align2::CENTER_CENTER,
                        "Could not display this picture. Click to open it.",
                        theme::regular(11.5),
                        palette.secondary,
                    );
                }
                if response.clicked() {
                    actions.push(Action::OpenFile(path.clone()));
                }
                rect
            }
        };
    }
    let size = frame_size(media, None, max_width, max_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let thumbnail = message
            .thumbnail
            .as_deref()
            .filter(|_| sticker.is_none())
            .map(|bytes| thumbnail_uri(ui.ctx(), &message.chat, &message.id, bytes));
        match thumbnail {
            Some(uri) => {
                egui::Image::new(uri)
                    .fit_to_exact_size(size)
                    .corner_radius(radius)
                    .paint_at(ui, rect);
                ui.painter()
                    .rect_filled(rect, radius, Color32::from_black_alpha(60));
            }
            None => {
                ui.painter().rect_filled(rect, radius, palette.surface);
            }
        }
        let disc = Rect::from_center_size(rect.center(), Vec2::splat(44.0));
        match &media.state {
            MediaState::Downloading => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_spinner(ui, disc, 22.0, Color32::WHITE);
            }
            MediaState::Failed(_) => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_icon(ui, Icon::CircleAlert, disc, 22.0, palette.danger);
                ui.painter().text(
                    rect.center() + vec2(0.0, 34.0),
                    Align2::CENTER_CENTER,
                    "Download failed. Click to retry.",
                    theme::regular(11.5),
                    Color32::WHITE,
                );
            }
            MediaState::Idle => {
                ui.painter()
                    .circle_filled(disc.center(), 22.0, Color32::from_black_alpha(120));
                theme::paint_icon(
                    ui,
                    if sticker.is_some() {
                        Icon::Sticker
                    } else {
                        Icon::Download
                    },
                    disc,
                    22.0,
                    Color32::WHITE,
                );
                if sticker.is_none() {
                    ui.painter().text(
                        rect.center() + vec2(0.0, 34.0),
                        Align2::CENTER_CENTER,
                        crate::util::bytes(media.size),
                        theme::regular(11.5),
                        Color32::WHITE,
                    );
                }
            }
        }
    }
    let wants = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
        && !matches!(media.state, MediaState::Downloading);
    let auto = ui.is_rect_visible(rect)
        && matches!(media.state, MediaState::Idle)
        && auto_download_allowed(media, sticker.is_some(), view.auto_download);
    if wants || auto {
        actions.push(Action::Download {
            manual: wants,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    rect
}

/// Reports a downloaded picture or sticker that could not be drawn, so the app
/// forgets its file and downloads it again or offers a retry.
fn unreadable_media(view: &View<'_>, message: &Message, path: &Path) -> Action {
    Action::UnreadableMedia {
        chat: view.chat.id.clone(),
        message: message.id.clone(),
        path: path.to_path_buf(),
    }
}

/// Draws a motion photo's badge in the corner of its picture, and its clip
/// over the picture while it plays, muted and looping.
fn motion_clip(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    motion: &crate::model::Motion,
    picture: Rect,
    actions: &mut Vec<Action>,
) {
    if !ui.is_rect_visible(picture) {
        return;
    }
    let playing = view.motion_playing == Some(message.id.as_str());
    let toggle = || Action::ToggleMotion {
        chat: view.chat.id.clone(),
        message: message.id.clone(),
    };
    let badge = Rect::from_min_size(picture.min + vec2(6.0, 6.0), Vec2::splat(28.0));
    let response = ui
        .interact(
            badge,
            bubble_id(&view.chat.id, &message.id).with("motion"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        actions.push(toggle());
    }
    let frame = motion
        .path
        .as_ref()
        .filter(|_| playing)
        .map(|path| (path, animation::frame(ui, path, picture, view.animate)));
    let icon = match (&frame, &motion.state) {
        (Some((_, animation::Frame::Ready(texture))), _) => {
            ui.painter().rect_filled(picture, 6.0, Color32::BLACK);
            paint_texture(
                ui,
                fit_within(texture.size_vec2(), picture),
                texture.id(),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                6.0,
            );
            Some(Icon::Pause)
        }
        (Some((path, animation::Frame::Unavailable)), _) => {
            // No decoder here plays it: the system player gets the clip.
            actions.push(toggle());
            actions.push(Action::OpenFile((*path).clone()));
            Some(Icon::Play)
        }
        (Some((_, animation::Frame::Pending)), _) => None,
        (None, MediaState::Downloading) if playing => None,
        (None, MediaState::Failed(_)) => Some(Icon::CircleAlert),
        (None, _) => Some(Icon::Play),
    };
    ui.painter()
        .circle_filled(badge.center(), 14.0, Color32::from_black_alpha(140));
    match icon {
        Some(icon) => theme::paint_icon(ui, icon, badge, 14.0, Color32::WHITE),
        None => theme::paint_spinner(ui, badge, 16.0, Color32::WHITE),
    }
    if let MediaState::Failed(error) = &motion.state {
        response.on_hover_text(error);
    }
}

/// Whether this content downloads on its own once drawn, as the bubbles decide
/// with `auto_download_allowed`: stickers always load, other media and
/// documents follow the setting, and nothing over the size limit starts.
fn download_starts_by_itself(content: &Content, auto_download: bool) -> bool {
    match content {
        Content::Sticker { media, .. } => auto_download_allowed(media, true, auto_download),
        other => other
            .media()
            .is_some_and(|media| auto_download_allowed(media, false, auto_download)),
    }
}

/// Stickers always download when visible, while other media follows the setting.
/// Every automatic download still respects the shared size limit.
fn auto_download_allowed(media: &Media, sticker: bool, auto_download: bool) -> bool {
    media.is_within_download_limit() && (sticker || auto_download)
}

/// Draws a video. GIFs play in place; other videos play in the bubble once
/// clicked, downloading first when needed, with controls along the bottom.
#[allow(clippy::too_many_arguments)]
fn video(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    gif: bool,
    width: f32,
    actions: &mut Vec<Action>,
) -> f32 {
    use crate::video::State;
    let palette = view.palette;
    // A video sent before Solmu made thumbnails has none; its file is
    // here, so its first frame stands in. Without either, it is a file card.
    let thumbnail = message.thumbnail.as_deref();
    if thumbnail.is_none() && media.path.is_none() {
        let title = if gif { "GIF" } else { "Video" };
        let mut detail = Vec::new();
        if let Some(seconds) = seconds {
            detail.push(crate::util::duration(seconds));
        }
        detail.push(crate::util::bytes(media.size));
        attachment(
            ui,
            view,
            message,
            media,
            Icon::Video,
            title,
            &detail.join(" · "),
            width,
            actions,
        );
        return width;
    }
    let limit = width.min(PICTURE_WIDTH);
    // Without its size, a widescreen frame that fills the bubble: the hint is
    // in pixels, so a bare 16 by 9 would shrink it to the narrowest picture.
    let size = frame_size(
        media,
        Some((1280, 720)),
        limit,
        PICTURE_HEIGHT.min(limit * 1.3),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let playing = match (&media.path, gif) {
        (Some(path), true) => Some(animation::frame(
            ui,
            path,
            rect,
            view.animate && response.hovered(),
        )),
        _ => None,
    };
    if let Some(animation::Frame::Ready(texture)) = &playing {
        if ui.is_rect_visible(rect) {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && let Some(path) = &media.path
        {
            actions.push(Action::OpenFile(path.clone()));
        }
        return size.x;
    }
    let status = media
        .path
        .as_ref()
        .filter(|_| !gif)
        .and_then(|_| view.video.status(&message.id));
    if ui.is_rect_visible(rect) {
        if status.is_some() {
            view.video.saw(&message.id);
        }
        match status.as_ref().and_then(|status| status.frame.as_ref()) {
            Some(frame) => {
                ui.painter().rect_filled(rect, 6.0, Color32::BLACK);
                paint_texture(
                    ui,
                    fit_within(frame.size_vec2(), rect),
                    frame.id(),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    6.0,
                );
            }
            None => match (thumbnail, &media.path) {
                (Some(thumbnail), _) => {
                    // Registering the poster decodes it, so it waits for the row to show.
                    let uri = thumbnail_uri(ui.ctx(), &message.chat, &message.id, thumbnail);
                    egui::Image::new(uri)
                        .fit_to_exact_size(size)
                        .corner_radius(6.0)
                        .paint_at(ui, rect);
                }
                (None, Some(path)) => {
                    ui.painter().rect_filled(rect, 6.0, Color32::BLACK);
                    if let animation::Frame::Ready(texture) =
                        animation::frame(ui, path, rect, false)
                    {
                        paint_texture(
                            ui,
                            fit_within(texture.size_vec2(), rect),
                            texture.id(),
                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            6.0,
                        );
                    }
                }
                (None, None) => {}
            },
        }
        let state = status.as_ref().map(|status| status.state);
        if state != Some(State::Playing) {
            ui.painter()
                .rect_filled(rect, 6.0, Color32::from_black_alpha(40));
            let disc = Rect::from_center_size(rect.center(), Vec2::splat(48.0));
            ui.painter()
                .circle_filled(disc.center(), 24.0, Color32::from_black_alpha(140));
            match (&media.path, &media.state) {
                (Some(_), _)
                    if state == Some(State::Loading)
                        || matches!(playing, Some(animation::Frame::Pending)) =>
                {
                    theme::paint_spinner(ui, disc, 24.0, Color32::WHITE)
                }
                (Some(_), _) if gif => {
                    theme::paint_icon(ui, Icon::ExternalLink, disc, 22.0, Color32::WHITE)
                }
                (None, MediaState::Downloading) => {
                    theme::paint_spinner(ui, disc, 24.0, Color32::WHITE)
                }
                (None, MediaState::Failed(_)) => {
                    theme::paint_icon(ui, Icon::CircleAlert, disc, 22.0, palette.danger)
                }
                (Some(_), _) | (None, MediaState::Idle) => {
                    theme::paint_icon(ui, Icon::Play, disc, 22.0, Color32::WHITE)
                }
            }
        }
        match (&status, &media.path) {
            (Some(status), Some(path)) => {
                // Controls show while paused and while the pointer is over
                // the video, as in other players.
                if status.state == State::Paused
                    || (status.state == State::Playing && ui.rect_contains_pointer(rect))
                {
                    video_controls(
                        ui,
                        &VideoControls {
                            player: view.video,
                            locale: view.locale,
                            accent: view.palette.accent,
                            expanded: false,
                        },
                        &message.id,
                        path,
                        rect,
                        status,
                        actions,
                    );
                }
            }
            _ => {
                // The player bar carries saving once the clip plays; until
                // then the bubble does, at the bar's end.
                if !gif && let Some(path) = &media.path {
                    video_save_button(ui, view, message, path, rect, actions);
                }
                let mut label = Vec::new();
                if gif {
                    label.push("GIF".to_owned());
                }
                if let Some(seconds) = seconds {
                    label.push(crate::util::duration(seconds));
                }
                if media.path.is_none() {
                    label.push(crate::util::bytes(media.size));
                }
                if !label.is_empty() {
                    let galley = ui.painter().layout_no_wrap(
                        label.join(" · "),
                        theme::medium(11.5),
                        Color32::WHITE,
                    );
                    let chip = Rect::from_min_size(
                        pos2(rect.left() + 8.0, rect.bottom() - galley.size().y - 14.0),
                        galley.size() + vec2(12.0, 6.0),
                    );
                    ui.painter().rect_filled(
                        chip,
                        chip.height() / 2.0,
                        Color32::from_black_alpha(140),
                    );
                    ui.painter()
                        .galley(chip.min + vec2(6.0, 3.0), galley, Color32::WHITE);
                }
            }
        }
    }
    let auto = ui.is_rect_visible(rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        video_clicked(view, message, media, gif, auto, actions);
    }
    // The two clicks of a double-click play and pause between them; the
    // video then opens over the window as it was.
    if response.double_clicked()
        && !gif
        && let Some(path) = &media.path
    {
        actions.push(Action::ExpandVideo {
            message: message.id.clone(),
            path: path.clone(),
        });
    }
    size.x
}

/// Saves a downloaded video that has not played yet without the message
/// menu: a round button at the bottom corner of the bubble, where the
/// player bar keeps its own once the clip plays.
fn video_save_button(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    path: &Path,
    rect: Rect,
    actions: &mut Vec<Action>,
) {
    let save = Rect::from_center_size(
        pos2(rect.right() - 8.0 - 13.0, rect.bottom() - 8.0 - 13.0),
        Vec2::splat(26.0),
    );
    ui.painter()
        .circle_filled(save.center(), 13.0, Color32::from_black_alpha(140));
    theme::paint_icon(ui, Icon::Download, save, 16.0, Color32::WHITE);
    let id = bubble_id(&view.chat.id, &message.id).with("save");
    ui.ctx().data_mut(|data| data.insert_temp(id, save));
    if ui
        .interact(save, id.with("hit"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::gettext(view.locale, "Save as…").as_ref())
        .clicked()
    {
        actions.push(Action::SaveAttachmentAs {
            path: path.to_owned(),
            name: attachment_name(Some(&message.content), path),
        });
    }
}

/// What a click on a video does: a downloaded video plays or pauses, a GIF
/// that cannot play here opens in the system viewer, and a video still on
/// WhatsApp's servers downloads and then plays. The full-window viewer is a
/// separate way in, from the message's own menu, so a clip keeps playing in
/// its bubble here. `downloading` is set when this frame already asked for the
/// download.
fn video_clicked(
    view: &View<'_>,
    message: &Message,
    media: &Media,
    gif: bool,
    downloading: bool,
    actions: &mut Vec<Action>,
) {
    match &media.path {
        Some(path) if gif => actions.push(Action::OpenFile(path.clone())),
        Some(path) => actions.push(Action::PlayVideo {
            message: message.id.clone(),
            path: path.clone(),
        }),
        None => {
            if !downloading && !matches!(media.state, MediaState::Downloading) {
                actions.push(Action::Download {
                    manual: true,
                    card: None,
                    chat: view.chat.id.clone(),
                    message: message.id.clone(),
                });
            }
            if !gif {
                actions.push(Action::PlayVideoWhenDownloaded(message.id.clone()));
            }
        }
    }
}

/// The narrowest seek bar the video controls make room for: the time and
/// the speed chip step back below it.
const SEEK_MIN_WIDTH: f32 = 40.0;

/// What the video controls need besides the video: the bubble and the view
/// covering the window share them.
pub(crate) struct VideoControls<'a> {
    pub player: &'a crate::video::Player,
    pub locale: crate::i18n::Locale,
    pub accent: Color32,
    /// Whether the video covers the window; its button then puts it back.
    pub expanded: bool,
}

/// Play/pause, the time, a seek bar, a sound switch, and the switch between
/// the message and the whole window, along the bottom of a playing video.
pub(crate) fn video_controls(
    ui: &mut egui::Ui,
    controls: &VideoControls<'_>,
    message: &str,
    path: &Path,
    rect: Rect,
    status: &crate::video::Status,
    actions: &mut Vec<Action>,
) {
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 32.0), rect.max);
    ui.painter().rect_filled(
        bar,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 6,
            se: 6,
        },
        Color32::from_black_alpha(150),
    );
    let id = ui.id().with(("video-controls", message));
    let toggle = Rect::from_center_size(pos2(bar.left() + 18.0, bar.center().y), Vec2::splat(26.0));
    let playing = status.state == crate::video::State::Playing;
    theme::paint_icon(
        ui,
        if playing { Icon::Pause } else { Icon::Play },
        toggle,
        16.0,
        Color32::WHITE,
    );
    let tooltip = if playing {
        crate::i18n::gettext(controls.locale, "Pause")
    } else {
        crate::i18n::gettext(controls.locale, "Play")
    };
    if ui
        .interact(toggle, id.with("toggle"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.as_ref())
        .clicked()
    {
        actions.push(Action::PlayVideo {
            message: message.to_owned(),
            path: path.to_owned(),
        });
    }
    let window =
        Rect::from_center_size(pos2(bar.right() - 18.0, bar.center().y), Vec2::splat(26.0));
    theme::paint_icon(
        ui,
        if controls.expanded {
            Icon::Minimize
        } else {
            Icon::Maximize
        },
        window,
        16.0,
        Color32::WHITE,
    );
    let tooltip = if controls.expanded {
        crate::i18n::gettext(controls.locale, "Back to the message (Esc)")
    } else {
        crate::i18n::gettext(controls.locale, "Fill the window")
    };
    if ui
        .interact(window, id.with("window"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.as_ref())
        .clicked()
    {
        actions.push(if controls.expanded {
            Action::CloseImagePreview
        } else {
            Action::ExpandVideo {
                message: message.to_owned(),
                path: path.to_owned(),
            }
        });
    }
    // Save the playing clip without the message menu, next to the window
    // switch. Covering the window, the viewer's own toolbar carries the
    // same button, so the bar keeps its sound switch there instead.
    let mut beside_window = window.left();
    if !controls.expanded {
        let save = Rect::from_center_size(
            pos2(window.left() - 15.0, bar.center().y),
            Vec2::splat(26.0),
        );
        theme::paint_icon(ui, Icon::Download, save, 16.0, Color32::WHITE);
        if ui
            .interact(save, id.with("save"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(crate::i18n::gettext(controls.locale, "Save as…").as_ref())
            .clicked()
        {
            actions.push(Action::SaveAttachmentAs {
                path: path.to_owned(),
                name: attachment_name(None, path),
            });
        }
        beside_window = save.left();
    }
    let sound = Rect::from_center_size(
        pos2(beside_window - 15.0, bar.center().y),
        Vec2::splat(26.0),
    );
    let muted = controls.player.muted();
    theme::paint_icon(
        ui,
        if muted { Icon::VolumeX } else { Icon::Volume2 },
        sound,
        16.0,
        Color32::WHITE,
    );
    let tooltip = if muted {
        crate::i18n::gettext(controls.locale, "Unmute")
    } else {
        crate::i18n::gettext(controls.locale, "Mute")
    };
    if ui
        .interact(sound, id.with("sound"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip.as_ref())
        .clicked()
    {
        actions.push(Action::ToggleVideoSound);
    }
    let layout = |text: String| {
        ui.painter().layout_no_wrap(
            text,
            theme::tabular(fastframe_fonts::Weight::Medium, 11.5),
            Color32::WHITE,
        )
    };
    // The playback speed, cycled by a click as the voice message chip is.
    let speed_galley = layout(crate::audio::speed_label(controls.player.speed()));
    let speed = Rect::from_center_size(
        pos2(
            sound.left() - 4.0 - (speed_galley.size().x + 10.0) / 2.0,
            bar.center().y,
        ),
        vec2(speed_galley.size().x + 10.0, 18.0),
    );
    let position = crate::util::duration(status.position.as_secs() as u32);
    let mut time = Some(layout(format!(
        "{position} / {}",
        crate::util::duration(status.total.as_secs() as u32)
    )));
    let mut shows_speed = true;
    let text_x = toggle.right() + 4.0;
    let track_for = |time: &Option<std::sync::Arc<egui::Galley>>, shows_speed: bool| {
        Rect::from_min_max(
            pos2(
                time.as_ref()
                    .map_or(text_x + 2.0, |galley| text_x + galley.size().x + 10.0),
                bar.center().y - 8.0,
            ),
            pos2(
                if shows_speed {
                    speed.left()
                } else {
                    sound.left()
                } - 6.0,
                bar.center().y + 8.0,
            ),
        )
    };
    // A narrow clip, such as one filmed upright, keeps a seek bar to aim
    // at: the time gives up its total length first, then the speed chip
    // while it reads the normal speed, then the time itself.
    if track_for(&time, shows_speed).width() < SEEK_MIN_WIDTH {
        time = Some(layout(position));
    }
    if track_for(&time, shows_speed).width() < SEEK_MIN_WIDTH
        && (controls.player.speed() - 1.0).abs() < f32::EPSILON
    {
        shows_speed = false;
    }
    if track_for(&time, shows_speed).width() < SEEK_MIN_WIDTH {
        time = None;
    }
    let track = track_for(&time, shows_speed);
    if shows_speed {
        ui.painter()
            .rect_filled(speed, 9.0, Color32::from_white_alpha(40));
        ui.painter().galley(
            speed.center() - speed_galley.size() / 2.0,
            speed_galley,
            Color32::WHITE,
        );
        if ui
            .interact(speed, id.with("speed"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            actions.push(Action::CycleVideoSpeed);
        }
    }
    if let Some(galley) = time {
        let text = pos2(text_x, bar.center().y - galley.size().y / 2.0);
        ui.painter().galley(text, galley, Color32::WHITE);
    }
    if track.width() < 12.0 {
        return;
    }
    let response = ui
        .interact(track, id.with("seek"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let pointed = response
        .interact_pointer_pos()
        .map(|pointer| ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0));
    // Seeking restarts the decoder, so a drag seeks once, where it ends.
    let fraction = match pointed {
        Some(fraction) if response.dragged() => fraction,
        _ => status.fraction(),
    };
    let line = Rect::from_center_size(track.center(), vec2(track.width(), 3.0));
    ui.painter()
        .rect_filled(line, 1.5, Color32::from_white_alpha(90));
    let played = pos2(line.left() + fraction * line.width(), line.center().y);
    ui.painter().rect_filled(
        Rect::from_min_max(line.min, pos2(played.x, line.bottom())),
        1.5,
        controls.accent,
    );
    ui.painter().circle_filled(played, 5.0, controls.accent);
    if (response.clicked() || response.drag_stopped())
        && let Some(fraction) = pointed
    {
        actions.push(Action::SeekVideo {
            message: message.to_owned(),
            fraction,
        });
    }
}

/// Side of a round video message.
const NOTE_SIDE: f32 = 220.0;

/// Draws a round video message (PTV) as a circle that plays in place when
/// clicked, with a ring for the progress. Returns its width.
fn video_note(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    actions: &mut Vec<Action>,
) -> f32 {
    use crate::video::State;
    let palette = view.palette;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(NOTE_SIDE), Sense::click());
    let status = media
        .path
        .as_ref()
        .and_then(|_| view.video.status(&message.id));
    if ui.is_rect_visible(rect) {
        if status.is_some() {
            view.video.saw(&message.id);
        }
        let center = rect.center();
        // Leave room around the picture for the progress ring.
        let picture = rect.shrink(5.0);
        let frame = status
            .as_ref()
            .and_then(|status| status.frame.as_ref())
            .map(|frame| (frame.id(), frame.size_vec2()));
        let poster = || {
            let bytes = message.thumbnail.as_deref()?;
            let uri = thumbnail_uri(ui.ctx(), &message.chat, &message.id, bytes);
            match egui::Image::new(uri).load_for_size(ui.ctx(), picture.size()) {
                Ok(egui::load::TexturePoll::Ready { texture }) => Some((texture.id, texture.size)),
                _ => None,
            }
        };
        match frame.or_else(poster) {
            Some((texture, size)) => paint_texture(
                ui,
                picture,
                texture,
                crate::video::square_uv(size.x, size.y),
                picture.width() / 2.0,
            ),
            None => {
                ui.painter()
                    .circle_filled(center, picture.width() / 2.0, palette.surface);
            }
        }
        let state = status.as_ref().map(|status| status.state);
        let ring = NOTE_SIDE / 2.0 - 2.0;
        if let Some(status) = &status {
            ui.painter().circle_stroke(
                center,
                ring,
                Stroke::new(3.0, palette.secondary.gamma_multiply(0.35)),
            );
            ui.painter().add(egui::Shape::line(
                crate::video::arc(center, ring, status.fraction()),
                Stroke::new(3.0, palette.accent),
            ));
        }
        let hovered = ui.rect_contains_pointer(rect);
        let disc = Rect::from_center_size(center, Vec2::splat(48.0));
        let waiting = matches!(
            (&media.path, &media.state, state),
            (Some(_), _, Some(State::Loading)) | (None, MediaState::Downloading, _)
        );
        let icon = match (&media.path, &media.state, state) {
            _ if waiting => None,
            // Only a pause sign under the pointer covers a playing video.
            (Some(_), _, Some(State::Playing)) => hovered.then_some(Icon::Pause),
            (None, MediaState::Failed(_), _) => Some(Icon::CircleAlert),
            _ => Some(Icon::Play),
        };
        if state != Some(State::Playing) {
            ui.painter().circle_filled(
                center,
                picture.width() / 2.0,
                Color32::from_black_alpha(40),
            );
        }
        if waiting || icon.is_some() {
            ui.painter()
                .circle_filled(center, 24.0, Color32::from_black_alpha(140));
        }
        if waiting {
            theme::paint_spinner(ui, disc, 24.0, Color32::WHITE);
        } else if let Some(icon) = icon {
            let color = if icon == Icon::CircleAlert {
                palette.danger
            } else {
                Color32::WHITE
            };
            theme::paint_icon(ui, icon, disc, 22.0, color);
        }
        // The time while it plays, otherwise its length.
        let label = match &status {
            Some(status) => Some(crate::util::duration(status.position.as_secs() as u32)),
            None => seconds
                .map(crate::util::duration)
                .or_else(|| media.path.is_none().then(|| crate::util::bytes(media.size))),
        };
        if let Some(label) = label {
            let galley = ui.painter().layout_no_wrap(
                label,
                theme::tabular(fastframe_fonts::Weight::Medium, 11.5),
                Color32::WHITE,
            );
            let chip = Rect::from_center_size(
                pos2(center.x, picture.bottom() - galley.size().y / 2.0 - 16.0),
                galley.size() + vec2(12.0, 6.0),
            );
            ui.painter()
                .rect_filled(chip, chip.height() / 2.0, Color32::from_black_alpha(140));
            ui.painter()
                .galley(chip.min + vec2(6.0, 3.0), galley, Color32::WHITE);
        }
    }
    let auto = ui.is_rect_visible(rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        video_clicked(view, message, media, false, auto, actions);
    }
    NOTE_SIDE
}

/// Paints a texture into `rect` with rounded corners; a radius of half the
/// side makes a circle.
fn paint_texture(ui: &egui::Ui, rect: Rect, texture: egui::TextureId, uv: Rect, radius: f32) {
    ui.painter().add(
        egui::epaint::RectShape::filled(
            rect,
            CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8),
            Color32::WHITE,
        )
        .with_texture(texture, uv),
    );
}

/// The largest rect with the proportions of `size` centred in `rect`.
fn fit_within(size: Vec2, rect: Rect) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return rect;
    }
    let scale = (rect.width() / size.x).min(rect.height() / size.y);
    Rect::from_center_size(rect.center(), size * scale)
}

#[allow(clippy::too_many_arguments)]
fn attachment(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    icon: Icon,
    title: &str,
    detail: &str,
    width: f32,
    actions: &mut Vec<Action>,
) {
    let palette = view.palette;
    let response = Frame::new()
        .fill(palette.window.gamma_multiply(0.35))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            // Include margins in the settled row width.
            let card = (width - 20.0).max(0.0);
            ui.set_width(card);

            let disc = |ui: &mut egui::Ui| {
                let (disc, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                ui.painter().circle_filled(
                    disc.center(),
                    18.0,
                    palette.accent.gamma_multiply(0.25),
                );
                theme::paint_icon(ui, icon, disc, 18.0, palette.accent);
            };
            let action = |ui: &mut egui::Ui| match (&media.path, &media.state) {
                (Some(_), _) => {
                    theme::icon(ui, Icon::ExternalLink, 18.0, palette.secondary);
                }
                (None, MediaState::Downloading) => {
                    theme::spinner(ui, 18.0, palette.accent);
                }
                (None, _) => {
                    theme::icon(ui, Icon::Download, 18.0, palette.secondary);
                }
            };
            let column = |ui: &mut egui::Ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    // Reserve 70 points for the icon, action, and gaps.
                    ui.set_width((card - 70.0).max(0.0));
                    widgets::rich_text(ui, title, theme::medium(14.0), palette.text);
                    let detail = match &media.state {
                        MediaState::Failed(error) => format!("{error}. Click to retry."),
                        _ => detail.to_owned(),
                    };
                    theme::text(ui, detail, theme::regular(12.0), palette.secondary);
                });
            };
            // Fix the row left-to-right at the card width in own bubbles.
            ui.allocate_ui_with_layout(
                vec2(card, 52.0),
                Layout::left_to_right(egui::Align::Center),
                |ui| {
                    disc(ui);
                    column(ui);
                    action(ui);
                },
            );
        })
        .response;
    let auto = ui.is_rect_visible(response.rect)
        && media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && auto_download_allowed(media, false, view.auto_download);
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            bubble_id(&view.chat.id, &message.id).with("card"),
            response.rect,
        );
    });
    let response = ui
        .interact(
            response.rect,
            ui.id().with(("attachment", &message.id)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() && !auto {
        match &media.path {
            Some(path) => actions.push(Action::OpenFile(path.clone())),
            None if !matches!(media.state, MediaState::Downloading) => {
                actions.push(Action::Download {
                    manual: true,
                    card: None,
                    chat: view.chat.id.clone(),
                    message: message.id.clone(),
                })
            }
            None => {}
        }
    }
}

/// The space above a conversation's messages that keeps a short one at the
/// bottom of the view: what `natural`, the height the messages took last
/// frame, leaves of the viewport. Unmeasured, there is none.
fn bottom_filler(viewport: f32, natural: Option<f32>, spacing: f32) -> f32 {
    natural.map_or(0.0, |natural| (viewport - natural - spacing).max(0.0))
}

/// Draws the in-chat player with a waveform for voice notes or a track and music badge
/// for audio files. Playback, seeking and speed controls remain shared between both types.
#[allow(clippy::too_many_arguments)]
fn voice_player(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    media: &Media,
    seconds: Option<u32>,
    waveform: &[u8],
    width: f32,
    reserve: f32,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    use crate::audio::State;
    let palette = view.palette;
    let status = view.player.status(&message.id);
    let button = 36.0;
    let bar_height = 30.0;
    let chip = 44.0;
    let voice_note = matches!(
        message.content,
        Content::Audio {
            voice_note: true,
            ..
        }
    );
    // The chip appears with the playable clip; the waveform takes its space
    // back while the audio is still downloading.
    let shows_chip = media.path.is_some();
    let wave_width = (width
        - button
        - 10.0
        - if shows_chip { chip + 10.0 } else { 0.0 }
        - if voice_note { 0.0 } else { button + 10.0 }
        - if media.path.is_some() {
            button + 10.0
        } else {
            0.0
        })
    .max(0.0);
    let bars: Vec<u8> = if !waveform.is_empty() {
        waveform.to_vec()
    } else if let Some(bars) = view.player.bars(&message.id) {
        bars.to_vec()
    } else {
        vec![12; crate::voice::BARS]
    };
    // The player reads on the bubble, not on the panel: the accent nudged
    // to 3:1 against the bubble fill, with its own on-colour for icons.
    let bubble_fill = if message.from_me {
        palette.bubble_out
    } else {
        palette.bubble_in
    };
    let colours = palette.player_on(bubble_fill);
    let hover = theme::blend(colours.player, colours.on_player, 0.15);
    let waiting = |ui: &mut egui::Ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(button), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), button / 2.0, colours.player);
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.centered_and_justified(|ui| {
                theme::spinner(ui, 18.0, colours.on_player);
            });
        });
    };
    // Force left-to-right layout at the player's width inside own bubbles.
    let mut duration = None;
    let row = ui.allocate_ui_with_layout(
        vec2(width.max(0.0), button),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            match (&media.path, &media.state) {
                (None, MediaState::Downloading) => waiting(ui),
                (None, _) => {
                    if theme::circle_button(
                        ui,
                        Icon::Download,
                        button,
                        colours.player,
                        hover,
                        colours.on_player,
                        "Download",
                    )
                    .clicked()
                    {
                        actions.push(Action::Download {
                            manual: true,
                            card: None,
                            chat: view.chat.id.clone(),
                            message: message.id.clone(),
                        });
                    }
                }
                (Some(path), _) => match status.state {
                    State::Loading => waiting(ui),
                    State::Playing | State::Paused | State::Idle => {
                        let (icon, tooltip) = if status.state == State::Playing {
                            (Icon::Pause, "Pause")
                        } else {
                            (Icon::Play, "Play")
                        };
                        if theme::circle_button(
                            ui,
                            icon,
                            button,
                            colours.player,
                            hover,
                            colours.on_player,
                            tooltip,
                        )
                        .clicked()
                        {
                            actions.push(Action::PlayVoice {
                                message: message.id.clone(),
                                path: path.clone(),
                            });
                        }
                    }
                },
            }
            let mut wave_middle = None;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(wave_width, bar_height), Sense::click());
                wave_middle = Some(rect.center().y);
                let pitch = 3.0;
                let count = (rect.width() / pitch).floor() as usize;
                let fraction = if status.total > Duration::ZERO {
                    status.position.as_secs_f32() / status.total.as_secs_f32()
                } else {
                    0.0
                };
                let played_until = rect.left() + fraction * rect.width();
                let quiet = colours.quiet;
                let kind = if voice_note {
                    "voice-waveform"
                } else {
                    "audio-track"
                };
                ui.ctx().data_mut(|data| {
                    data.insert_temp(bubble_id(&view.chat.id, &message.id).with(kind), rect);
                });
                if !voice_note {
                    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
                    ui.painter().rect_filled(track, 2.0, quiet);
                    if fraction > 0.0 {
                        ui.painter().rect_filled(
                            Rect::from_min_max(track.min, pos2(played_until, track.bottom())),
                            2.0,
                            colours.player,
                        );
                    }
                } else if count > 0 {
                    for index in 0..count {
                        let level = f32::from(bars[index * bars.len() / count]) / 100.0;
                        let height = (2.0 + level * (bar_height - 4.0)).max(2.0);
                        let x = rect.left() + index as f32 * pitch + 1.0;
                        let colour = if status.state != State::Idle && x <= played_until {
                            colours.player
                        } else {
                            quiet
                        };
                        ui.painter().rect_filled(
                            Rect::from_center_size(
                                egui::pos2(x, rect.center().y),
                                vec2(2.0, height),
                            ),
                            1.0,
                            colour,
                        );
                    }
                }
                if (!voice_note || matches!(status.state, State::Playing | State::Paused))
                    && rect.width() >= 10.0
                {
                    let knob = played_until.clamp(rect.left() + 5.0, rect.right() - 5.0);
                    ui.painter().circle_filled(
                        egui::pos2(knob, rect.center().y),
                        5.0,
                        colours.player,
                    );
                }
                if let Some(path) = &media.path {
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked()
                        && let Some(pointer) = response.interact_pointer_pos()
                    {
                        let fraction = if rect.width() > 0.0 {
                            ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        actions.push(Action::SeekVoice {
                            message: message.id.clone(),
                            path: path.clone(),
                            fraction,
                        });
                    }
                }
                // Show playback position while active, otherwise total duration.
                let shown = match status.state {
                    State::Playing | State::Paused => {
                        crate::util::duration(status.position.as_secs() as u32)
                    }
                    _ => seconds
                        .or_else(|| {
                            (status.total > Duration::ZERO).then_some(status.total.as_secs() as u32)
                        })
                        .map(crate::util::duration)
                        .unwrap_or_else(|| crate::util::bytes(media.size)),
                };
                let (text, font) = match &media.state {
                    MediaState::Failed(error) => {
                        (format!("{error}. Click to retry."), theme::regular(11.5))
                    }
                    _ => (
                        shown,
                        theme::tabular(fastframe_fonts::Weight::Regular, 11.5),
                    ),
                };
                let shown = theme::text(ui, text, font, palette.secondary).rect;
                duration = Some(shown);
                // A dot beside the length until their voice message is heard,
                // here or on another device.
                if voice_note
                    && !message.from_me
                    && message.status != Delivery::Played
                    && !matches!(media.state, MediaState::Failed(_))
                {
                    let dot = Rect::from_center_size(
                        pos2(shown.right() + 7.0, shown.center().y),
                        Vec2::splat(6.0),
                    );
                    ui.painter()
                        .circle_filled(dot.center(), 3.0, colours.player);
                    // The time beside it keeps clear of the dot too.
                    duration = Some(shown.union(dot));
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            bubble_id(&view.chat.id, &message.id).with("unheard"),
                            dot,
                        );
                    });
                }
            });
            if !voice_note {
                let (slot, response) = ui.allocate_exact_size(Vec2::splat(button), Sense::hover());
                let at = Rect::from_center_size(
                    pos2(slot.center().x, wave_middle.unwrap_or(slot.center().y)),
                    Vec2::splat(button),
                );
                ui.painter()
                    .circle_filled(at.center(), button / 2.0, colours.player);
                theme::paint_icon(ui, Icon::Music, at, 20.0, colours.on_player);
                let label = crate::i18n::gettext(view.locale, "Audio");
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label.as_ref())
                });
                ui.ctx().data_mut(|data| {
                    data.insert_temp(bubble_id(&view.chat.id, &message.id).with("audio-file"), at);
                });
            }
            // Speed chip, cycling 1x, 1.5x, and 2x like the phone. The
            // message menu lists every speed, including 1.25x and 1.75x.
            if shows_chip {
                let speed = view.voice_speed;
                // The label follows the click at once, faded until this
                // clip actually plays at that speed.
                let preparing = view.player.preparing_speed(&message.id);
                // Reserve the chip's place in the row, then draw it level
                // with the middle of the waveform rather than the whole row.
                let size = vec2(chip, 20.0);
                let (slot, _) = ui.allocate_exact_size(size, Sense::hover());
                let at = Rect::from_center_size(
                    egui::pos2(slot.center().x, wave_middle.unwrap_or(slot.center().y)),
                    size,
                );
                let response = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                        speed_pill(
                            ui,
                            view,
                            size,
                            speed,
                            speed > 1.0,
                            preparing,
                            &SpeedPill::player(&colours),
                        )
                    })
                    .inner;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(speed_chip_id(&view.chat.id, &message.id), response.rect);
                });
                if response.clicked() {
                    actions.push(speed_action(
                        view.chat,
                        crate::audio::next_cycled_speed(speed),
                    ));
                }
                response.on_hover_text(if preparing {
                    "Preparing playback speed"
                } else {
                    "Playback speed. Right-click for every speed."
                });
            }
            // Save the clip without the message menu, next to the player as
            // the viewer's toolbar offers it.
            if let Some(path) = &media.path {
                let (slot, _) = ui.allocate_exact_size(Vec2::splat(button), Sense::hover());
                let at = Rect::from_center_size(
                    pos2(slot.center().x, wave_middle.unwrap_or(slot.center().y)),
                    Vec2::splat(button),
                );
                let response = ui
                    .scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                        theme::circle_button(
                            ui,
                            Icon::Download,
                            button,
                            colours.player,
                            hover,
                            colours.on_player,
                            crate::i18n::gettext(view.locale, "Save as…").as_ref(),
                        )
                    })
                    .inner;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        bubble_id(&view.chat.id, &message.id).with("save"),
                        response.rect,
                    );
                });
                if response.clicked() {
                    actions.push(Action::SaveAttachmentAs {
                        path: path.clone(),
                        name: attachment_name(Some(&message.content), path),
                    });
                }
            }
        },
    );
    let auto = media.path.is_none()
        && matches!(media.state, MediaState::Idle)
        && view.auto_download
        && media.is_within_download_limit();
    if auto {
        actions.push(Action::Download {
            manual: false,
            card: None,
            chat: view.chat.id.clone(),
            message: message.id.clone(),
        });
    }
    // The transcript sits under the player, inside the bubble.
    if voice_note && let Some(path) = &media.path {
        voice_transcript(ui, view, message, path, actions);
    }
    // The time and ticks share the duration's line, as on the phone. A long
    // error leaves them no room, so they keep a line of their own.
    let right = row.response.rect.right();
    duration
        .filter(|duration| duration.right() + 8.0 + reserve <= right)
        .map(|duration| {
            Rect::from_min_max(
                pos2(right - reserve, duration.center().y - 7.5),
                pos2(right, duration.center().y + 7.5),
            )
        })
}

/// The transcript line under a voice note: a Transcribe button until the
/// local worker reports, then the wrapped text, a spinner while it runs,
/// or the error with a retry. Audio and text never leave the machine.
fn voice_transcript(
    ui: &mut egui::Ui,
    view: &View<'_>,
    message: &Message,
    path: &std::path::Path,
    actions: &mut Vec<Action>,
) {
    let Some(worker) = view.transcriber else {
        return;
    };
    let palette = view.palette;
    let action = || Action::TranscribeVoice {
        chat: view.chat.id.clone(),
        message: message.id.clone(),
        path: path.to_path_buf(),
    };
    match worker.get(view.transcription_account, &view.chat.id, &message.id) {
        Some(crate::transcribe_worker::Status::Ready(text)) => {
            ui.add_space(8.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                theme::text(
                    ui,
                    crate::i18n::gettext(view.locale, "Transcript · On this device"),
                    theme::regular(11.5),
                    palette.secondary,
                );
                let id = egui::Id::new((
                    "local-transcript-expanded",
                    view.transcription_account,
                    &view.chat.id,
                    &message.id,
                    &text,
                ));
                let drawn = super::transcript_text::show(
                    ui,
                    id,
                    &text,
                    super::transcript_text::Appearance {
                        font: theme::regular(12.0),
                        text: palette.secondary,
                        link: palette.link,
                        more: &crate::i18n::gettext(view.locale, "Show more (+{count} lines)"),
                        less: &crate::i18n::gettext(view.locale, "Show less"),
                    },
                );
                if let Some(response) = drawn.toggle {
                    let response = response.tab_stop(Stop::Transcript(id.value(), 0));
                    theme::reveal_focus(&response);
                    theme::focus_outline(ui, response.id, response.rect, 4.0);
                }
                if drawn.expanded || drawn.total_lines <= 4 {
                    ui.horizontal_wrapped(|ui| {
                        let copy = ui
                            .link(crate::i18n::gettext(view.locale, "Copy transcript"))
                            .tab_stop(Stop::Transcript(id.value(), 1));
                        theme::reveal_focus(&copy);
                        theme::focus_outline(ui, copy.id, copy.rect, 4.0);
                        if copy.clicked() {
                            crate::transcript::copy_literal(ui.ctx(), text.clone());
                        }
                        let language = ui
                            .link(crate::i18n::gettext(view.locale, "Transcription language…"))
                            .tab_stop(Stop::Transcript(id.value(), 2));
                        theme::reveal_focus(&language);
                        theme::focus_outline(ui, language.id, language.rect, 4.0);
                        if language.clicked() {
                            actions.push(Action::ShowDialog(Dialog::TranscriptionLanguage {
                                chat: view.chat.id.clone(),
                                message: message.id.clone(),
                            }));
                        }
                    });
                }
            });
        }
        Some(crate::transcribe_worker::Status::Running) => {
            ui.horizontal(|ui| {
                theme::spinner(ui, 12.0, palette.accent);
                theme::text(
                    ui,
                    crate::i18n::gettext(view.locale, "Transcribing…"),
                    theme::regular(12.0),
                    palette.secondary,
                );
            });
        }
        Some(crate::transcribe_worker::Status::Failed(error)) => {
            theme::paragraph(ui, error, theme::regular(11.5), palette.danger);
            if theme::pill_button(
                ui,
                &palette,
                &crate::i18n::gettext(view.locale, "Retry transcription"),
                false,
            )
            .clicked()
            {
                actions.push(action());
            }
        }
        None => {
            if theme::pill_button(
                ui,
                &palette,
                &crate::i18n::gettext(view.locale, "Transcribe on this device"),
                false,
            )
            .clicked()
            {
                actions.push(action());
            }
        }
    }
}

/// Voice-recording controls and live waveform.
fn recording_strip(
    app: &mut App,
    ui: &mut egui::Ui,
    mut send_extras: Option<&mut ComposerExtras<'_>>,
) {
    let palette = app.conversation_palette();
    let (elapsed, levels, listening) = match app.recording.as_ref() {
        Some(recorder) => (recorder.elapsed(), recorder.levels(), recorder.listening()),
        None => return,
    };
    // As tall as the one-line composer it replaces, so the field keeps its
    // height while recording.
    let line_height = ui
        .painter()
        .layout_no_wrap("x".to_owned(), theme::regular(BODY_SIZE), palette.text)
        .size()
        .y;
    let row_height = (line_height + COMPOSER_PADDING)
        .round()
        .max(COMPOSER_CONTROL);
    let button = row_height;
    // As in WhatsApp: discard at the start, the light and the time, the
    // waveform across the rest, and send at the end.
    ui.allocate_ui_with_layout(
        vec2(ui.available_width().max(0.0), row_height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if theme::circle_button(
                ui,
                Icon::Trash,
                button,
                palette.surface,
                palette.surface_hover,
                palette.secondary,
                "Discard",
            )
            .clicked()
            {
                app.actions.push(Action::CancelRecording);
            }
            // The light pulses red once sound arrives; while the microphone
            // wakes it stays dim, and the time at zero.
            let (dot, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            let light = if listening {
                let pulse = 0.55 + 0.45 * (elapsed.as_secs_f32() * 3.0).sin().abs();
                palette.danger.gamma_multiply(pulse)
            } else {
                palette.secondary.gamma_multiply(0.5)
            };
            ui.painter().circle_filled(dot.center(), 5.0, light);
            theme::text(
                ui,
                crate::util::duration(elapsed.as_secs() as u32),
                theme::tabular(fastframe_fonts::Weight::Medium, 14.0),
                palette.text,
            );
            // Recent audio levels, newest on the right against send.
            let spacing = ui.spacing().item_spacing.x;
            let extras_width = send_extras
                .as_ref()
                .map_or(0.0, |extras| extras.width + spacing);
            let wave_width = (ui.available_width() - button - spacing - extras_width).max(0.0);
            let (rect, _) = ui.allocate_exact_size(vec2(wave_width, 28.0), Sense::hover());
            ui.ctx()
                .data_mut(|data| data.insert_temp(recording_wave_id(), rect));
            let pitch = 3.0;
            let count = (rect.width() / pitch).floor() as usize;
            let shown = &levels[levels.len().saturating_sub(count)..];
            for (index, level) in shown.iter().enumerate() {
                let height = 2.0_f32 + (level * 4.0).min(1.0) * 24.0;
                let x = rect.right() - (shown.len() - index) as f32 * pitch + 1.0;
                ui.painter().rect_filled(
                    Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(2.0, height)),
                    1.0,
                    palette.accent,
                );
            }
            if let Some(extras) = send_extras.as_mut() {
                (extras.render)(app, ui);
            }
            if theme::circle_button(
                ui,
                Icon::Send,
                button,
                palette.accent,
                palette.accent_hover,
                palette.on_accent,
                "Send",
            )
            .clicked()
            {
                app.actions.push(Action::SendRecording);
            }
        },
    );
}

/// Where the recorder's waveform was drawn, for layout tests.
pub(crate) fn recording_wave_id() -> egui::Id {
    egui::Id::new("recording-wave")
}

/// A selecting row's check box: an outline, or ticked in the accent.
fn select_box(ui: &egui::Ui, palette: &Palette, rect: Rect, checked: bool) {
    if checked {
        ui.painter().rect_filled(rect, 4.0, palette.accent);
        theme::paint_icon(ui, Icon::Check, rect, 14.0, palette.on_accent);
    } else {
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.5, palette.secondary),
            egui::StrokeKind::Inside,
        );
    }
}

/// Replaces the composer while messages are selected.
fn selection_bar(app: &mut App, ui: &mut egui::Ui, chat: &str, selected: &[String]) {
    let palette = app.conversation_palette();
    let locale = app.locale;
    ui.horizontal(|ui| {
        if theme::icon_button(
            ui,
            Icon::X,
            18.0,
            palette.secondary,
            palette.text,
            &crate::i18n::gettext(locale, "Cancel selection"),
        )
        .clicked()
            || ui.input(|input| input.key_pressed(Key::Escape))
        {
            app.actions.push(Action::CancelSelection);
        }
        let count = crate::i18n::ngettext(
            locale,
            "{count} selected",
            "{count} selected",
            selected.len() as u32,
        )
        .replace("{count}", &selected.len().to_string());
        theme::text(ui, &count, theme::medium(14.5), palette.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // The selection stays open with nothing in it, as its check
            // boxes do; there is nothing to forward until one is ticked.
            let forward = ui
                .add_enabled_ui(!selected.is_empty(), |ui| {
                    theme::pill_button(
                        ui,
                        &palette,
                        &crate::i18n::gettext(locale, "Forward…"),
                        true,
                    )
                })
                .inner;
            if forward.clicked() {
                app.actions.push(Action::ShowDialog(Dialog::Forward {
                    chat: chat.to_owned(),
                    messages: selected.to_vec(),
                }));
            }
            let delete = ui
                .add_enabled_ui(!selected.is_empty(), |ui| {
                    theme::pill_button(
                        ui,
                        &palette,
                        &crate::i18n::gettext(locale, "Delete…"),
                        false,
                    )
                })
                .inner;
            // Demo/test: hold this menu open for a screenshot.
            #[cfg(any(test, feature = "demo"))]
            if app.open_selection_delete_menu {
                egui::Popup::open_id(ui.ctx(), delete.id.with("popup"));
            }
            let can_revoke = app.conversations.get(chat).is_some_and(|conversation| {
                selection_can_revoke(&conversation.messages, selected, crate::util::now())
            });
            let labels = [
                crate::i18n::gettext(app.locale, "Delete for everyone"),
                crate::i18n::gettext(app.locale, "Delete for me"),
            ];
            let width = widgets::menu_width(ui, &[&*labels[0], &*labels[1]], true);
            let mut actions = Vec::new();
            egui::Popup::menu(&delete)
                .width(width)
                .frame(widgets::menu_frame(&palette))
                .show(|ui| {
                    selection_delete_items(
                        ui,
                        &palette,
                        app.locale,
                        chat,
                        (
                            if app.chat(chat).is_some_and(|c| c.backend_account.is_some()) {
                                app.chat(chat).is_some_and(|c| {
                                    matches!(c.mutation_capabilities.delete, Some(2))
                                })
                            } else {
                                can_revoke
                            },
                            app.chat(chat)
                                .filter(|c| c.backend_account.is_some())
                                .map(|c| &c.mutation_capabilities),
                        ),
                        selected,
                        &mut actions,
                    );
                });
            app.actions.extend(actions);
        });
    });
}

/// The file name to suggest when saving an attachment: the sender's name for
/// documents, the cached file's name otherwise. Path separators are dropped so
/// a crafted name cannot point the dialog somewhere else.
fn attachment_name(content: Option<&Content>, path: &Path) -> String {
    let name = match content {
        Some(Content::Document { file_name, .. }) if !file_name.trim().is_empty() => {
            file_name.clone()
        }
        _ => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "attachment".to_owned()),
    };
    name.replace(['/', '\\'], "_")
}

/// Whether a conversation has visible content. Used by tests.
#[allow(dead_code)]
pub fn has_messages(conversation: &Conversation) -> bool {
    !conversation.messages.is_empty()
}

#[allow(dead_code)]
fn status_label(status: Delivery) -> &'static str {
    match status {
        Delivery::None => "",
        Delivery::Unknown => "delivery status unavailable",
        Delivery::Pending => "sending",
        Delivery::Sent => "sent",
        Delivery::Delivered => "delivered",
        Delivery::ReadBySome => "read by at least one person",
        Delivery::Read => "read",
        Delivery::Played => "played",
        Delivery::Failed => "failed",
    }
}

#[allow(dead_code)]
fn chat_of(chat: &ChatId) -> &str {
    chat
}

#[cfg(test)]
mod tests {
    #[test]
    fn scheduled_mark_requires_sent_identity_account_chat_and_outgoing() {
        let mut msg = message(Content::text("Synthetic scheduled message"));
        msg.from_me = true;
        let mut item = crate::scheduler::ScheduledMessage::new(
            "schedule".into(),
            "account".into(),
            msg.chat.clone(),
            "Different text does not matter".into(),
            None,
            1,
            0,
        );
        item.sent_message_id = Some(msg.id.clone());
        assert!(!super::scheduled_sent(&[item.clone()], "account", &msg));
        item.state = crate::scheduler::State::Sent;
        assert!(super::scheduled_sent(&[item.clone()], "account", &msg));
        assert!(!super::scheduled_sent(&[item.clone()], "other", &msg));
        let mut other = msg.clone();
        other.chat.push_str("-other");
        assert!(!super::scheduled_sent(&[item.clone()], "account", &other));
        other = msg.clone();
        other.id.push_str("-other");
        assert!(!super::scheduled_sent(&[item.clone()], "account", &other));
        msg.from_me = false;
        assert!(!super::scheduled_sent(&[item], "account", &msg));
    }

    use super::*;
    #[test]
    fn holding_the_grid_modifiers_alone_does_not_dismiss_the_grid() {
        // Ctrl and Cmd are held for a moment before the digit arrives.
        assert!(!modifier_gesture_dismisses_grid(true, false));
        // A modified click is still a selection gesture and ends the grid.
        assert!(modifier_gesture_dismisses_grid(true, true));
        assert!(!modifier_gesture_dismisses_grid(false, true));
        assert!(!modifier_gesture_dismisses_grid(false, false));
    }

    #[test]
    fn command_control_grid_digit_works_while_composer_has_focus() {
        with_still_view(|view| {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, _events) =
                App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let id = egui::Id::new("typing-grid");
            let editor = egui::Id::new("composer-text");
            let mut text = String::new();
            let message = crate::archive::tests::message(&view.chat.id, "typing-grid", 0, false);
            for step in 0..4 {
                let events = if step == 3 {
                    vec![
                        egui::Event::Key {
                            key: Key::Num1,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers {
                                alt: true,
                                ..egui::Modifiers::NONE
                            },
                        },
                        egui::Event::Text("1".into()),
                    ]
                } else {
                    vec![egui::Event::PointerMoved(pos2(120., 110.))]
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if step == 3 {
                            assert!(hover_grid_open(&ctx));
                            assert!(ctx.text_edit_focused());
                            assert!(hover_grid_keyboard(&mut app, &ctx));
                            assert!(!hover_grid_open(&ctx));
                        } else {
                            let bubble = ui.interact(
                                Rect::from_min_size(pos2(80., 80.), vec2(160., 70.)),
                                id,
                                Sense::click(),
                            );
                            grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                            finish_hover_grid(&ctx, &mut Vec::new());
                            ctx.data_mut(|d| {
                                if let Some(mut snap) =
                                    d.get_temp::<HoverSnapshot>(hover_snapshot_id())
                                {
                                    snap.open_chat = app.open_chat.clone();
                                    snap.account = app.account().id.0.clone();
                                    d.insert_temp(hover_snapshot_id(), snap);
                                }
                            });
                        }
                        let response = ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                        response.request_focus();
                    },
                );
                out.textures_delta.clear();
            }
            assert_eq!(text, "");
            assert!(
                matches!(app.actions.as_slice(), [Action::React { message, .. }] if message == "typing-grid")
            );
        });
    }
    /// egui-winit reports a lone modifier press as a key (`AltLeft`,
    /// `SuperLeft`...) next to `ModifiersChanged`, so pressing Option to start
    /// a chord must not count as a key that ends the grid, even while the
    /// composer has focus.
    fn lone_modifier_press_keeps_the_grid_open(modifier_key: Key, held: egui::Modifiers) {
        with_still_view(|view| {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, _events) =
                App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let id = egui::Id::new("lone-modifier-grid");
            let editor = egui::Id::new("composer-text");
            let mut text = String::new();
            let message = crate::archive::tests::message(&view.chat.id, "lone-modifier", 0, false);
            for step in 0..5 {
                let events = match step {
                    3 => vec![
                        egui::Event::ModifiersChanged(held),
                        egui::Event::Key {
                            key: modifier_key,
                            physical_key: Some(modifier_key),
                            pressed: true,
                            repeat: false,
                            modifiers: held,
                        },
                    ],
                    // Option+1 types the character the layout gives it.
                    4 => vec![
                        egui::Event::Key {
                            key: Key::Num1,
                            physical_key: Some(Key::Num1),
                            pressed: true,
                            repeat: false,
                            modifiers: held,
                        },
                        egui::Event::Text("\u{a1}".into()),
                    ],
                    _ => vec![egui::Event::PointerMoved(pos2(120., 110.))],
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if step >= 3 {
                            assert!(hover_grid_open(&ctx), "open at step {step} before keys");
                            assert!(ctx.text_edit_focused());
                            assert!(
                                hover_grid_keyboard(&mut app, &ctx),
                                "the grid still owns the keys at step {step}"
                            );
                            assert_eq!(
                                hover_grid_open(&ctx),
                                step < 4,
                                "a lone modifier keeps the grid, the digit ends it"
                            );
                        } else {
                            let bubble = ui.interact(
                                Rect::from_min_size(pos2(80., 80.), vec2(160., 70.)),
                                id,
                                Sense::click(),
                            );
                            grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                            finish_hover_grid(&ctx, &mut Vec::new());
                            ctx.data_mut(|d| {
                                if let Some(mut snap) =
                                    d.get_temp::<HoverSnapshot>(hover_snapshot_id())
                                {
                                    snap.open_chat = app.open_chat.clone();
                                    snap.account = app.account().id.0.clone();
                                    d.insert_temp(hover_snapshot_id(), snap);
                                }
                            });
                        }
                        let response = ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                        response.request_focus();
                    },
                );
                out.textures_delta.clear();
            }
            assert_eq!(text, "", "no character reached the composer");
            assert!(
                matches!(app.actions.as_slice(), [Action::React { message, .. }] if message == "lone-modifier"),
                "Option+1 reacted after Option was pressed on its own"
            );
        });
    }
    #[test]
    fn pressing_option_alone_does_not_dismiss_the_grid_while_the_composer_has_focus() {
        lone_modifier_press_keeps_the_grid_open(
            Key::AltLeft,
            egui::Modifiers {
                alt: true,
                ..egui::Modifiers::NONE
            },
        );
    }
    #[test]
    fn pressing_the_right_option_key_alone_does_not_dismiss_the_grid_either() {
        lone_modifier_press_keeps_the_grid_open(
            Key::AltRight,
            egui::Modifiers {
                alt: true,
                ..egui::Modifiers::NONE
            },
        );
    }
    #[test]
    fn pressing_the_grid_modifiers_before_the_digit_keeps_the_grid_open() {
        with_still_view(|view| {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, _events) =
                App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let id = egui::Id::new("modifier-grid");
            let message = crate::archive::tests::message(&view.chat.id, "modifier-grid", 0, false);
            let chord = egui::Modifiers {
                alt: true,
                ..egui::Modifiers::NONE
            };
            for step in 0..6 {
                let events = match step {
                    5 => vec![egui::Event::Key {
                        key: Key::Num1,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: chord,
                    }],
                    // Option goes down first, with no other key yet.
                    3 => vec![egui::Event::ModifiersChanged(chord)],
                    4 => Vec::new(),
                    _ => vec![egui::Event::PointerMoved(pos2(120., 110.))],
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if step >= 3 {
                            assert!(
                                hover_grid_open(&ctx),
                                "the grid is still open at step {step}"
                            );
                            hover_grid_keyboard(&mut app, &ctx);
                        } else {
                            let bubble = ui.interact(
                                Rect::from_min_size(pos2(80., 80.), vec2(160., 70.)),
                                id,
                                Sense::click(),
                            );
                            grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                            finish_hover_grid(&ctx, &mut Vec::new());
                            ctx.data_mut(|d| {
                                if let Some(mut snap) =
                                    d.get_temp::<HoverSnapshot>(hover_snapshot_id())
                                {
                                    snap.open_chat = app.open_chat.clone();
                                    snap.account = app.account().id.0.clone();
                                    d.insert_temp(hover_snapshot_id(), snap);
                                }
                            });
                        }
                    },
                );
                out.textures_delta.clear();
            }
            assert!(
                matches!(app.actions.as_slice(), [Action::React { message, .. }] if message == "modifier-grid"),
                "the chord reacts after the modifiers were held first"
            );
        });
    }
    #[test]
    fn pointer_grid_yields_composer_text_and_digit_events() {
        with_still_view(|view| {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, _events) =
                App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let id = egui::Id::new("typing-grid");
            let editor = egui::Id::new("composer-text");
            let mut text = String::new();
            let message = crate::archive::tests::message(&view.chat.id, "typing-grid", 0, false);
            for step in 0..4 {
                let events = if step == 3 {
                    vec![
                        egui::Event::Key {
                            key: Key::Num1,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::Text("1hello".into()),
                    ]
                } else {
                    vec![egui::Event::PointerMoved(pos2(120., 110.))]
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if step == 3 {
                            assert!(hover_grid_open(&ctx));
                            let before = ctx.input(|i| i.events.clone());
                            assert!(!hover_grid_keyboard(&mut app, &ctx));
                            assert_eq!(ctx.input(|i| i.events.clone()), before);
                            assert!(!hover_grid_open(&ctx));
                        } else {
                            let bubble = ui.interact(
                                Rect::from_min_size(pos2(80., 80.), vec2(160., 70.)),
                                id,
                                Sense::click(),
                            );
                            grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                            finish_hover_grid(&ctx, &mut Vec::new());
                            ctx.data_mut(|d| {
                                if let Some(mut snap) =
                                    d.get_temp::<HoverSnapshot>(hover_snapshot_id())
                                {
                                    snap.open_chat = app.open_chat.clone();
                                    snap.account = app.account().id.0.clone();
                                    d.insert_temp(hover_snapshot_id(), snap);
                                }
                            });
                        }
                        let response = ui.add(egui::TextEdit::singleline(&mut text).id(editor));
                        response.request_focus();
                    },
                );
                out.textures_delta.clear();
            }
            assert_eq!(text, "1hello");
            assert!(app.actions.is_empty());
        });
    }
    #[test]
    fn modified_grid_press_uses_actual_bubble_not_grid_owner() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(80., 80.), vec2(160., 70.));
        let other = Rect::from_min_size(pos2(80., 200.), vec2(160., 70.));
        let pos = rect.center();
        let mut selected = false;
        for step in 0..4 {
            let events = match step {
                1 | 2 => vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: step == 1,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                _ => Vec::new(),
            };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 640.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if step == 1 {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(egui::Id::new("grid-modified-press"), pos));
                    }
                    let target = ui.interact(rect, egui::Id::new("target"), Sense::click());
                    let owner = ui.interact(other, egui::Id::new("grid-owner"), Sense::click());
                    assert!(!grid_modified_click(ui, &owner));
                    selected |= grid_modified_click(ui, &target);
                },
            );
            out.textures_delta.clear();
        }
        assert!(selected);
    }
    #[test]
    fn retained_focus_routes_tab_across_frames() {
        let ctx = egui::Context::default();
        let id = egui::Id::new("bubble");
        ctx.memory_mut(|m| m.request_focus(id.with("hover-actions").with(("emoji", 0_usize))));
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |_ui| {
                hover_grid_focus(&ctx, id, false, true, true);
            },
        );
        output.textures_delta.clear();
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(id.with("hover-actions").with(("emoji", 1_usize)))
        );
    }
    #[test]
    fn retained_grid_keeps_target_after_shift_and_missing_row() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut message = album_picture("original-grid-target", None, "alice");
            message.chat = view.chat.id.clone();
            let mut actions = Vec::new();
            let mut draw = |pointer, bubble_y: Option<f32>, pressed: Option<bool>| {
                let mut events = vec![egui::Event::PointerMoved(pointer)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos: pointer,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700., 600.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if let Some(y) = bubble_y {
                            let bubble = ui.interact(
                                Rect::from_min_size(pos2(20., y), vec2(250., 80.)),
                                egui::Id::new("original-grid-target"),
                                Sense::hover(),
                            );
                            grouped_hover_actions(ui, view, &message, &bubble, &mut actions);
                        }
                        finish_hover_grid(ui.ctx(), &mut actions);
                    },
                );
                output.textures_delta.clear();
            };
            draw(pos2(100., 150.), Some(120.), None);
            assert!(!hover_grid_open(&ctx), "pointer opening waits for intent");
            draw(pos2(100., 150.), Some(120.), None);
            let original = ctx
                .data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()))
                .unwrap();
            draw(pos2(100., 150.), Some(350.), None);
            let shifted = ctx
                .data(|d| d.get_temp::<HoverSnapshot>(hover_snapshot_id()))
                .unwrap();
            assert_eq!(shifted.message.id, original.message.id);
            assert_eq!(shifted.geometry.bounds(), original.geometry.bounds());
            draw(pos2(100., 150.), None, None);
            assert!(
                hover_grid_open(&ctx),
                "virtualization/removal must keep the grid"
            );
            let reply = original.geometry.reply.center();
            draw(reply, None, None);
            draw(reply, None, Some(true));
            draw(reply, None, Some(false));
            assert!(
                matches!(actions.last(), Some(Action::Reply(id)) if id == "original-grid-target")
            );
        });
    }
    #[test]
    fn mention_width_is_cached_until_its_resolved_name_changes() {
        let mut row = message(Content::text("hello @user"));
        row.mentions = vec![crate::model::MentionRef {
            id: "contact".into(),
            user: "@user".into(),
        }];
        let key = width_key(&row);
        let body = body_for_measurement(&row.content).map(|(text, _)| text);
        let flags = width_flags(&row);
        let mentions = mention_flags(&row, |_| "Ada".into());
        let mut book = crate::run_widths::WidthBook::default();
        assert!(!book.fresh(&key, body, flags, mentions));
        book.remember(&key, 123., body, flags, mentions);
        assert!(
            book.fresh(&key, body, flags, mentions),
            "unchanged mentions reuse measurement"
        );
        assert_eq!(book.get(&key), Some(123.));
        let renamed = mention_flags(&row, |_| "Ada Lovelace".into());
        assert!(
            !book.fresh(&key, body, flags, renamed),
            "resolved name change invalidates width"
        );
    }

    #[test]
    fn width_flags_ignore_media_bytes_and_track_layout_shape() {
        let mut row = message(Content::Text {
            text: "same text".into(),
            preview: None,
        });
        let plain = width_flags(&row);
        row.thumbnail = Some(vec![1; 1024 * 1024]);
        let poster = width_flags(&row);
        row.thumbnail = Some(vec![255; 2 * 1024 * 1024]);
        assert_eq!(
            width_flags(&row),
            poster,
            "poster bytes do not affect width"
        );
        assert_ne!(plain, poster, "poster presence is a layout input");
        if let Content::Text { preview, .. } = &mut row.content {
            *preview = Some(crate::model::LinkPreview {
                url: "https://example.com".into(),
                title: None,
                description: None,
            });
        }
        assert_ne!(width_flags(&row), poster, "preview presence invalidates");
    }

    #[test]
    fn editing_a_body_makes_its_remembered_width_stale() {
        let mut row = message(Content::text("hello world"));
        let key = width_key(&row);
        let mut book = crate::run_widths::WidthBook::default();
        fn snapshot(row: &Message) -> (Option<&str>, u64, u64) {
            (
                body_for_measurement(&row.content).map(|(text, _)| text),
                width_flags(row),
                mention_flags(row, |_| "Ada".into()),
            )
        }
        let (body, flags, mentions) = snapshot(&row);
        book.remember(&key, 123., body, flags, mentions);
        assert!(book.fresh(&key, body, flags, mentions));
        if let Content::Text { text, .. } = &mut row.content {
            *text = "hello_world".into();
        }
        let (body, flags, mentions) = snapshot(&row);
        assert!(
            !book.fresh(&key, body, flags, mentions),
            "an edited body is measured again"
        );
    }

    #[test]
    fn fenced_snippet_planning_includes_inset_without_crossing_collapse_threshold() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = format!(
                "```\n{}\n```",
                vec!["let answer = value + 1;"; 14].join("\n")
            );
            let style = markup::Style {
                size: BODY_SIZE,
                color: Color32::WHITE,
                secondary: Color32::GRAY,
                link: Color32::LIGHT_BLUE,
                mention: Color32::WHITE,
            };
            let width = natural_body_width(ui, &text, &[], &style, 320.0, true);
            let laid = markup::layout_balanced(ui, &text, &[], &style, width, true);
            let code_rows = laid
                .row_kinds()
                .iter()
                .filter(|kind| matches!(kind, markup::RowKind::Code(_)))
                .count();
            assert_eq!(code_rows, 14, "settling width must not wrap each code line");
            assert!(
                laid.galley.rows.len() <= 25,
                "no needless Show more collapse"
            );
            assert!(laid.galley.size().x <= width + 0.5);
        });
        output.textures_delta.clear();
    }

    fn layout_height_sum(rows: &[(usize, f32)]) -> f32 {
        rows.iter().map(|(_, h)| h).sum::<f32>() + ALBUM_GAP * (rows.len() as f32 - 1.0)
    }

    fn mixed(count: usize) -> Vec<f32> {
        // Landscape 1.5, portrait 0.75 and square 1.0, in a fixed order.
        match count {
            2 => vec![1.5, 0.75],
            3 => vec![1.5, 0.75, 1.0],
            4 => vec![1.5, 0.75, 1.0, 1.5],
            6 => vec![1.5, 1.0, 0.75, 1.0, 1.5, 0.75],
            _ => vec![1.5, 0.75, 1.0, 1.0, 1.5, 0.75, 1.0, 1.5, 0.75],
        }
    }

    fn assert_rows(rows: &[(usize, f32)], counts: &[usize], heights: &[f32]) {
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), counts);
        for ((_, got), want) in rows.iter().zip(heights) {
            assert!(
                (got - want).abs() <= 1.5,
                "row heights {rows:?} vs {heights:?}"
            );
        }
    }

    #[test]
    fn album_layout_matches_the_approved_sketches_at_1000_by_800() {
        // W 560, gallery budget 0.6 * 800 - 64.
        let budget = 416.0;
        assert_rows(&album_layout(&mixed(2), 560.0, budget), &[2], &[248.0]);
        assert_rows(
            &album_layout(&mixed(3), 560.0, budget),
            &[1, 2],
            &[206.0, 206.0],
        );
        assert_rows(
            &album_layout(&mixed(4), 560.0, budget),
            &[2, 2],
            &[217.0, 196.0],
        );
        assert_rows(
            &album_layout(&mixed(6), 560.0, budget),
            &[3, 3],
            &[170.0, 170.0],
        );
        // Nine photos hit the 160 floor of the portrait rows and overflow.
        let nine = album_layout(&mixed(9), 560.0, budget);
        assert_rows(&nine, &[3, 3, 3], &[160.0, 160.0, 160.0]);
        assert!(layout_height_sum(&nine) > budget);
    }

    #[test]
    fn album_layout_matches_the_approved_sketches_at_900_by_650() {
        // W 560, gallery budget 0.6 * 650 - 64.
        let budget = 326.0;
        assert_rows(&album_layout(&mixed(2), 560.0, budget), &[2], &[248.0]);
        assert_rows(&album_layout(&mixed(3), 560.0, budget), &[3], &[170.0]);
        assert_rows(
            &album_layout(&mixed(4), 560.0, budget),
            &[2, 2],
            &[170.0, 153.0],
        );
        assert_rows(
            &album_layout(&mixed(6), 560.0, budget),
            &[3, 3],
            &[161.5, 161.5],
        );
        let nine = album_layout(&mixed(9), 560.0, budget);
        assert_rows(&nine, &[3, 3, 3], &[160.0, 160.0, 160.0]);
        assert!(layout_height_sum(&nine) > budget);
    }

    #[test]
    fn album_layout_keeps_every_tile_readable_and_inside_the_width() {
        for width in [320.0_f32, 400.0, 560.0] {
            for budget in [200.0_f32, 326.0, 416.0, 900.0] {
                for count in 1..=12 {
                    let aspects: Vec<f32> = (0..count)
                        .map(|i| [1.5, 0.75, 1.0, 0.4, 3.0, 1.33][i % 6])
                        .collect();
                    let rows = album_layout(&aspects, width, budget);
                    assert_eq!(rows.iter().map(|r| r.0).sum::<usize>(), count);
                    let mut first = 0;
                    for (photos, height) in &rows {
                        let row = &aspects[first..first + photos];
                        first += photos;
                        let ratios: Vec<f32> = row
                            .iter()
                            .map(|r| r.clamp(ALBUM_ASPECT_MIN, ALBUM_ASPECT_MAX))
                            .collect();
                        let used: f32 = ratios.iter().map(|r| r * height).sum::<f32>()
                            + ALBUM_GAP * (*photos as f32 - 1.0);
                        assert!(used <= width + 0.5, "row wider than the album: {rows:?}");
                        assert!(*height <= ALBUM_ROW_MAX + 0.01, "row too tall: {rows:?}");
                        for ratio in ratios {
                            assert!(
                                height * ratio.min(1.0) >= ALBUM_MIN_SIDE - 0.5,
                                "tile under the minimum side: {rows:?} at {width}/{budget}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn album_layout_clamps_extreme_aspects_and_survives_a_narrow_pane() {
        // A 10:1 strip counts as 2.5, a 1:10 tower as 0.5.
        let strip = album_layout(&[10.0], 560.0, 600.0);
        assert_eq!(strip.len(), 1);
        assert!((strip[0].1 - 224.0).abs() < 1.0, "{strip:?}");
        let tower = album_layout(&[0.1], 560.0, 600.0);
        assert!((tower[0].1 - 260.0).abs() < 1.0, "{tower:?}");
        // Nothing fits the floors in 200 points: still every photo, in order,
        // and no row wider than the width.
        let rows = album_layout(&[2.5, 2.5, 2.5, 2.5], 200.0, 300.0);
        assert_eq!(rows.iter().map(|r| r.0).sum::<usize>(), 4);
        for (photos, height) in rows {
            assert!(2.5 * height * photos as f32 + ALBUM_GAP * (photos as f32 - 1.0) <= 200.5);
        }
        assert!(album_layout(&[], 560.0, 400.0).is_empty());
    }

    #[test]
    fn album_tiles_share_the_whole_width_in_proportion_to_their_aspects() {
        for width in [320.0_f32, 540.0] {
            for aspects in [
                vec![1.8],
                vec![1.8, 1.35],
                vec![0.5, 0.5, 3.0],
                vec![0.0, f32::NAN],
            ] {
                let widths = album_tile_widths(&aspects, width);
                let used: f32 = widths.iter().sum::<f32>() + ALBUM_GAP * (aspects.len() - 1) as f32;
                assert!(
                    (used - width).abs() < 0.01,
                    "{aspects:?}: {used} of {width}"
                );
            }
        }
        let pair = album_tile_widths(&[1.0, 2.0], 303.0);
        assert!((pair[0] - 100.0).abs() < 0.01 && (pair[1] - 200.0).abs() < 0.01);
    }

    #[test]
    fn album_without_dimensions_counts_as_four_by_three() {
        let mut row = album_picture("plain", Some("a"), "alice");
        if let Content::Image { media, .. } = &mut row.content {
            media.width = None;
            media.height = None;
        }
        assert!((album_aspect(&row) - 4.0 / 3.0).abs() < 1e-4);
        if let Content::Image { media, .. } = &mut row.content {
            media.width = Some(900);
            media.height = Some(600);
        }
        assert!((album_aspect(&row) - 1.5).abs() < 1e-4);
    }

    #[test]
    fn album_width_follows_the_lone_picture_box() {
        assert_eq!(album_width(900.0, Some(vec2(520.0, 300.0))), 520.0);
        assert_eq!(album_width(300.0, Some(vec2(520.0, 300.0))), 300.0);
        assert_eq!(album_width(900.0, None), CARD_WIDTH);
    }

    #[test]
    fn plain_photo_planning_uses_its_frame_not_the_viewport() {
        let row = message(Content::Image {
            caption: None,
            media: media(Some(640), Some(480)),
            motion: None,
        });
        assert_eq!(natural_content_width(&row, 540., None), Some(320.));
        let narrow = message(Content::Image {
            caption: None,
            media: media(Some(200), Some(600)),
            motion: None,
        });
        let width = natural_content_width(&narrow, 540., None).unwrap();
        assert!(
            width < 160.,
            "portrait ratio determines the natural width: {width}"
        );
    }

    #[test]
    fn captioned_photo_settles_to_the_picture_not_the_caption_measure() {
        // A landscape picture with a long caption: the caption wraps to the
        // picture, so the bubble must not grow to the caption's measure and
        // leave a dead strip beside the picture.
        let row = message(Content::Image {
            caption: Some("a caption long enough to measure wide".into()),
            media: media(Some(640), Some(480)),
            motion: None,
        });
        assert_eq!(natural_content_width(&row, 540., Some(540.)), Some(320.));
        // A short caption still settles to the frame, never below it.
        assert_eq!(natural_content_width(&row, 540., Some(40.)), Some(320.));
    }

    #[test]
    fn a_slim_portrait_photo_gives_its_caption_a_readable_floor() {
        // 200x600 fits by height: the frame is 440 * 200/600 = 146.67 wide.
        // A long caption needs only the wrap floor, not its full measure.
        let row = message(Content::Image {
            caption: Some("a long caption".into()),
            media: media(Some(200), Some(600)),
            motion: None,
        });
        assert_eq!(
            natural_content_width(&row, 540., Some(540.)),
            Some(200.),
            "the caption wrap floor, not the caption's full measure"
        );
        // A short caption narrows to the picture frame itself.
        let frame = 440. * 200. / 600.;
        let width = natural_content_width(&row, 540., Some(40.)).unwrap();
        assert!((width - frame).abs() < 0.01, "{width}");
    }

    #[test]
    fn a_cover_cuts_the_outline_into_the_runs_left_outside_it() {
        let square = [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 10.0),
            pos2(0.0, 10.0),
        ];
        // Over the bottom edge and the lower half of both sides.
        let cover = [
            pos2(-5.0, 5.0),
            pos2(15.0, 5.0),
            pos2(15.0, 15.0),
            pos2(-5.0, 15.0),
        ];
        let runs = uncovered_runs(&square, &cover).unwrap();
        assert_eq!(runs.len(), 1, "one run over the top: {runs:?}");
        let run = &runs[0];
        assert!(run.iter().all(|point| point.y < 5.0), "{run:?}");
        assert!((run[0] - pos2(0.0, 4.5)).length() < 0.6, "{:?}", run[0]);
        assert!((run[run.len() - 1] - pos2(10.0, 4.5)).length() < 0.6);
        // A cover away from the outline leaves it whole.
        let far = cover.map(|point| point + vec2(100.0, 0.0));
        assert_eq!(uncovered_runs(&square, &far), None);
    }

    #[test]
    fn caption_wrap_floors_slim_pictures_but_never_overflows_the_bubble() {
        // Portrait picture in a roomy bubble: the caption gets the floor.
        assert_eq!(caption_wrap(140., 320., false), 200.);
        // Landscape picture wider than the floor: wraps to the picture.
        assert_eq!(caption_wrap(320., 320., false), 320.);
        // A tight bubble never lets the floor overflow it.
        assert_eq!(caption_wrap(140., 150., false), 150.);
        // Quotes keep spanning the settled width.
        assert_eq!(caption_wrap(140., 320., true), 320.);
        assert_eq!(caption_wrap(320., 140., true), 320.);
    }

    #[test]
    fn the_hover_outline_stops_short_of_a_chip_on_the_bubble_edge() {
        let bounds = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let outline = Rect::from_min_max(pos2(50.0, 100.0), pos2(250.0, 160.0));
        // A chip across the bottom-right corner, 12px below the edge.
        let chip = Rect::from_min_max(pos2(215.0, 150.0), pos2(255.0, 172.0));
        let pieces = outline_clip_pieces(bounds, outline, &[chip]);
        let zone = chip.expand(HOVER_OUTLINE_CHIP_GAP);
        assert!(
            pieces
                .iter()
                .all(|piece| !piece.intersects(zone.shrink(0.5))),
            "no stroke piece may reach into the chip's zone"
        );
        // The bottom edge ends 8px before the chip.
        assert!(
            pieces
                .iter()
                .any(|piece| piece.contains(pos2(zone.min.x - 1.0, 160.0)))
        );
        assert!(
            !pieces
                .iter()
                .any(|piece| piece.contains(pos2(zone.min.x + 1.0, 160.0)))
        );
        // Away from the chip the outline is unchanged.
        assert!(pieces.iter().any(|piece| piece.contains(pos2(60.0, 100.0))));
    }

    #[test]
    fn the_hover_outline_ignores_a_chip_away_from_it_and_keeps_one_piece() {
        let bounds = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let outline = Rect::from_min_max(pos2(50.0, 100.0), pos2(250.0, 160.0));
        let far = Rect::from_min_max(pos2(300.0, 250.0), pos2(340.0, 272.0));
        assert_eq!(outline_clip_pieces(bounds, outline, &[far]), vec![bounds]);
        assert_eq!(outline_clip_pieces(bounds, outline, &[]), vec![bounds]);
    }

    #[test]
    fn cutting_a_rect_leaves_disjoint_pieces_that_cover_the_rest() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        let cut = Rect::from_min_max(pos2(40.0, 40.0), pos2(60.0, 60.0));
        let pieces = subtract_rect(rect, cut);
        let area: f32 = pieces.iter().map(|piece| piece.area()).sum();
        assert_eq!(area, 100.0 * 100.0 - 20.0 * 20.0);
        for (index, piece) in pieces.iter().enumerate() {
            assert!(!piece.intersects(cut.shrink(0.5)));
            for other in &pieces[index + 1..] {
                assert!(!piece.shrink(0.5).intersects(*other));
            }
        }
    }

    #[test]
    fn a_lone_image_fits_the_pane_and_window_box() {
        let fit = |pane: f32, height: f32, w: f32, h: f32| {
            let boxed = single_picture_box(pane, height);
            fit_picture(w, h, boxed.x.min(560.0), boxed.y)
        };
        let close = |size: Vec2, w: f32, h: f32| {
            assert!(
                (size.x - w).abs() < 1.0 && (size.y - h).abs() < 1.0,
                "{size:?} vs {w}x{h}"
            );
        };
        // Wide window 1000x800: box 560 x 416.
        close(fit(1000.0, 800.0, 4800.0, 3200.0), 560.0, 373.0);
        close(fit(1000.0, 800.0, 3000.0, 3000.0), 416.0, 416.0);
        close(fit(1000.0, 800.0, 3000.0, 4000.0), 312.0, 416.0);
        close(fit(1000.0, 800.0, 2700.0, 4800.0), 234.0, 416.0);
        // Laptop 900x650: box 489 x 326 (no portrait floor).
        close(fit(900.0, 650.0, 4800.0, 3200.0), 489.0, 326.0);
        close(fit(900.0, 650.0, 3000.0, 4000.0), 244.0, 326.0);
        // Narrow 500x700: box 325 x 356.
        close(fit(500.0, 700.0, 4800.0, 3200.0), 325.0, 217.0);
        close(fit(500.0, 700.0, 2700.0, 4800.0), 200.0, 356.0);
    }

    #[test]
    fn a_lone_image_never_upscales_and_keeps_the_picture_minimums() {
        let boxed = single_picture_box(1000.0, 800.0);
        let small = fit_picture(200.0, 150.0, boxed.x, boxed.y);
        assert_eq!(small, vec2(200.0, 150.0));
        let tiny = fit_picture(40.0, 40.0, boxed.x, boxed.y);
        assert!(tiny.x >= 40.0 && tiny.y >= 90.0);
        // A very short window still leaves a usable box.
        assert!(single_picture_box(1000.0, 100.0).y >= 120.0);
    }

    #[test]
    fn a_lone_image_bubble_and_caption_wrap_follow_the_new_width() {
        let mut source = media(Some(4800), Some(3200));
        source.album = None;
        let row = message(Content::Image {
            caption: None,
            media: source,
            motion: None,
        });
        let boxed = single_picture_box(1000.0, 800.0);
        assert_eq!(
            natural_content_width_in(&row, 540.0, None, Some(boxed)),
            Some(540.0)
        );
        // The fixed 320 card width still applies without a pane box.
        let card = natural_content_width(&row, 540.0, None).unwrap();
        assert!((card - 320.0).abs() < 0.01, "{card}");
        // A long caption wraps to the picture, not past it.
        assert_eq!(
            natural_content_width_in(&row, 540.0, Some(900.0), Some(boxed)),
            Some(540.0)
        );
    }

    #[test]
    fn received_album_uses_its_natural_card_width_not_the_viewport() {
        let mut source = media(None, None);
        source.album = Some("album".into());
        let row = message(Content::Image {
            caption: None,
            media: source,
            motion: None,
        });
        assert_eq!(natural_content_width(&row, 520., None), Some(320.));
        assert_eq!(natural_content_width(&row, 200., None), Some(200.));
    }

    #[test]
    fn unknown_delivery_footer_keeps_no_clockless_status_slot() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            let mut unknown = message(Content::text("Test"));
            unknown.from_me = true;
            unknown.status = Delivery::Unknown;
            let view = View {
                pending_media: None,
                sender_hue: None,
                hide_grouped_status: false,
                show_timestamp: false,
                ..*view
            };
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                footer(
                    ui,
                    &view,
                    &unknown,
                    Some(Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 20.0))),
                    false,
                    false,
                    false,
                    &mut Vec::new(),
                );
            });
            output.textures_delta.clear();
            assert_eq!(
                ctx.data(|data| data.get_temp::<Rect>(footer_id(&unknown.chat, &unknown.id)))
                    .unwrap()
                    .width(),
                0.0
            );
        });
    }

    #[test]
    fn quoted_replies_join_a_run_anywhere_and_receipts_do_not_split_it() {
        let mut head = message(Content::text("mitä"));
        head.from_me = true;
        head.sender = "me".into();
        head.timestamp = 22 * 3600 + 15 * 60;
        head.status = Delivery::Read;
        head.quoted = Some(crate::model::Quoted {
            chat: None,
            id: "quoted".into(),
            sender: "tea".into(),
            sender_name: None,
            summary: "GIF".into(),
            labelled: None,
            mentions: vec![],
        });
        let mut middle = head.clone();
        middle.id = "middle".into();
        middle.quoted = None;
        middle.timestamp += 30;
        middle.status = Delivery::Delivered;
        let mut last = middle.clone();
        last.id = "last".into();
        last.timestamp += 30;
        last.status = Delivery::Sent;
        assert!(stacks_with_limit(&head, &middle, 120), "quoted head");
        assert!(
            stacks_with_limit(&middle, &last, 120),
            "Delivered then Sent"
        );
        // A quote can also join a run mid-way.
        let mut quoted = last.clone();
        quoted.id = "quoted-later".into();
        quoted.timestamp += 30;
        quoted.quoted = head.quoted.clone();
        assert!(
            stacks_with_limit(&last, &quoted, 120),
            "quote joins mid-run"
        );
        let mut after_quote = last.clone();
        after_quote.id = "after-quote".into();
        after_quote.timestamp = quoted.timestamp + 30;
        assert!(
            stacks_with_limit(&quoted, &after_quote, 120),
            "text follows a quote"
        );
        assert!(
            !stacks_with_limit(&quoted, &last, 120),
            "reverse chronology still breaks the run"
        );
        let mut late = last.clone();
        late.timestamp = head.timestamp + 3600;
        assert!(
            !stacks_with_limit(&middle, &late, 120),
            "the cadence limit stays"
        );
        last.status = Delivery::Pending;
        assert!(!stacks_with_limit(&middle, &last, 120));
    }

    #[test]
    fn round_video_notes_never_stack_but_ordinary_videos_do() {
        let video = |note: bool| {
            let mut row = message(Content::Video {
                caption: None,
                media: crate::model::Media {
                    mime: "video/mp4".into(),
                    size: 1,
                    width: None,
                    height: None,
                    album: None,
                    path: None,
                    state: Default::default(),
                },
                seconds: None,
                gif: false,
                note,
            });
            row.timestamp = 12 * 3600;
            row.id = format!("video-{note}");
            row
        };
        let text_at = |timestamp: i64| {
            let mut row = message(Content::text("text"));
            row.timestamp = timestamp;
            row
        };
        let (before, after) = (text_at(12 * 3600 - 30), text_at(12 * 3600 + 30));
        assert!(
            !stacks_with_limit(&video(true), &after, 120),
            "note then text"
        );
        assert!(
            !stacks_with_limit(&before, &video(true), 120),
            "text then note"
        );
        assert!(stacks_with_limit(&video(false), &after, 120), "video head");
        assert!(
            stacks_with_limit(&before, &video(false), 120),
            "video follower"
        );
    }

    #[test]
    fn adaptive_cadence_keeps_distinct_outgoing_senders_separate() {
        let mut first = message(Content::text("first sender"));
        first.timestamp = 18 * 3600 + 40 * 60;
        first.sender = "outgoing-account-a".into();
        let mut next = first.clone();
        next.id = "second".into();
        next.timestamp += 60;
        next.sender = "outgoing-account-b".into();
        for from_me in [false, true] {
            first.from_me = from_me;
            next.from_me = from_me;
            let limits = cadence_limits(&[&first, &next]);
            assert_eq!(limits, vec![120, 120]);
            assert!(
                !stacks_with_limit(&first, &next, limits[1]),
                "different sender IDs cannot share a cadence streak, outgoing={from_me}"
            );
            next.sender = first.sender.clone();
            assert!(stacks_with_limit(&first, &next, 120));
            next.sender = "outgoing-account-b".into();
        }
    }

    #[test]
    fn adaptive_cadence_joins_a_new_burst_without_the_old_message() {
        let mut rows: Vec<_> = [474 * 60, 532 * 60, 534 * 60, 535 * 60]
            .into_iter()
            .map(|timestamp| {
                let mut row = message(Content::text("synthetic burst"));
                row.timestamp = timestamp;
                row
            })
            .collect();
        let limits = cadence_limits(&rows.iter().collect::<Vec<_>>());
        assert_eq!(limits, vec![120, 120, 120, 180]);
        let edges: Vec<_> = rows
            .windows(2)
            .enumerate()
            .map(|(i, pair)| stacks_with_limit(&pair[0], &pair[1], limits[i + 1]))
            .collect();
        assert_eq!(edges, vec![false, true, true]);
        // A candidate cannot inflate its own threshold; a long pause resets.
        rows[3].timestamp = rows[2].timestamp + 240;
        let limits = cadence_limits(&rows.iter().collect::<Vec<_>>());
        assert_eq!(limits[3], 180);
        assert!(!stacks_with_limit(&rows[2], &rows[3], limits[3]));
        rows[3].timestamp = rows[2].timestamp + 301;
        assert_eq!(cadence_limits(&rows.iter().collect::<Vec<_>>())[3], 120);
    }

    #[test]
    fn adaptive_cadence_is_source_scoped_bounded_and_ignores_zero_gaps() {
        let mut rows: Vec<_> = [0, 120, 240, 420, 600, 780, 960, 1140]
            .into_iter()
            .map(|timestamp| {
                let mut row = message(Content::text("synthetic cadence"));
                row.timestamp = timestamp;
                row
            })
            .collect();
        let limits = cadence_limits(&rows.iter().collect::<Vec<_>>());
        assert!(limits.iter().all(|limit| (120..=300).contains(limit)));
        assert!(limits[7] > 120);
        rows[7].chat = "another-source".into();
        assert_eq!(cadence_limits(&rows.iter().collect::<Vec<_>>())[7], 120);
        rows[7] = rows[6].clone();
        rows[7].timestamp = rows[6].timestamp;
        let baseline = cadence_limits(&rows.iter().collect::<Vec<_>>())[7];
        rows.push(rows[7].clone());
        assert_eq!(
            cadence_limits(&rows.iter().collect::<Vec<_>>())[8],
            baseline
        );
        rows[8].timestamp = -1;
        assert_eq!(cadence_limits(&rows.iter().collect::<Vec<_>>())[8], 120);
    }

    #[test]
    fn timestamp_only_ends_a_consecutive_same_sender_run() {
        let mut first = message(Content::text("18:40"));
        first.timestamp = 18 * 3600 + 40 * 60;
        first.from_me = false;
        let mut second = first.clone();
        second.timestamp += 60;
        let mut third = second.clone();
        third.timestamp += 30;
        assert!(!last_minute_in_run(&first, Some(&second)));
        assert!(!last_minute_in_run(&second, Some(&third)));
        assert!(last_minute_in_run(&third, None));
        third.sender = "someone-else".into();
        assert!(last_minute_in_run(&second, Some(&third)));
        third = second.clone();
        third.chat = "other-network".into();
        assert!(last_minute_in_run(&second, Some(&third)));
        third = second.clone();
        third.from_me = !second.from_me;
        assert!(last_minute_in_run(&second, Some(&third)));
    }

    #[test]
    fn group_footer_stays_below_its_bubble_on_the_sender_edge() {
        for (left, width) in [(20.0, 100.0), (20.0, 400.0), (310.0, 110.0)] {
            let bubble = Rect::from_min_size(pos2(left, 30.0), vec2(width, 80.0));
            for own in [false, true] {
                let strip = group_footer_rect(bubble, 80.0, own);
                assert_eq!(strip.top(), bubble.bottom() + 3.0);
                assert!(!strip.intersects(bubble));
                if own {
                    assert_eq!(strip.right(), bubble.right());
                } else {
                    assert_eq!(strip.left(), bubble.left());
                }
            }
        }
    }

    #[test]
    fn width_measurement_uses_the_renderers_emoji_growth() {
        // A standalone-emoji text body draws enlarged in rich_body, so its
        // settled width must be measured with the same growth; measuring at
        // body size wraps a sticker-like message unexpectedly.
        let text_body = Content::Text {
            text: "🎉".into(),
            preview: None,
        };
        let (text, grow) = body_for_measurement(&text_body).unwrap();
        assert_eq!(text, "🎉");
        assert!(grow, "text bodies measure with emoji growth");

        let interactive_body = Content::Interactive {
            text: "🎉".into(),
            card: None,
        };
        let (_, grow) = body_for_measurement(&interactive_body).unwrap();
        assert!(grow, "interactive bodies measure with emoji growth");

        // Captions stay body size even when they are a single emoji.
        let captioned_image = Content::Image {
            caption: Some("🎉".into()),
            media: media(None, None),
            motion: None,
        };
        let (caption, grow) = body_for_measurement(&captioned_image).unwrap();
        assert_eq!(caption, "🎉");
        assert!(!grow, "captions measure at body size");

        // Media without a caption has no body width to measure.
        let bare_image = Content::Image {
            caption: None,
            media: media(None, None),
            motion: None,
        };
        assert!(body_for_measurement(&bare_image).is_none());
    }

    #[test]
    fn header_controls_use_equal_cells_on_a_single_baseline() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Palette::dark();
        let mut cells = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.horizontal(|ui| {
                for icon in [
                    Icon::QueueRead,
                    Icon::QueueReply,
                    Icon::Star,
                    Icon::Archive,
                    Icon::Search,
                ] {
                    cells.push(header_icon(ui, &palette, icon, false, "Action").rect);
                }
            });
        });
        output.textures_delta.clear();
        for cell in &cells {
            assert_eq!(cell.size(), vec2(30.0, 30.0));
            assert!((cell.center().y - cells[0].center().y).abs() < 0.1);
        }
    }

    #[test]
    fn live_diagnostics_stay_in_status_details_not_transcript_text() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let ctx = egui::Context::default();
        let diagnostic = "raw-cursor-diagnostic-fixture";
        app.beeper_live_errors
            .insert("chat".into(), diagnostic.into());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            connection_status(&app, ui, &["chat"])
        });
        output.textures_delta.clear();
        fn has_diagnostic(shape: &egui::Shape, text: &str) -> bool {
            match shape {
                egui::Shape::Text(text_shape) => text_shape.galley.text().contains(text),
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| has_diagnostic(shape, text)),
                _ => false,
            }
        }
        assert!(
            !output
                .shapes
                .iter()
                .any(|shape| has_diagnostic(&shape.shape, diagnostic))
        );
        assert!(
            ctx.data(|data| data.get_temp::<Rect>(egui::Id::new("chat-connection-status")))
                .is_some()
        );
    }

    #[test]
    fn account_read_receipt_privacy_hides_read_ticks_only_in_outgoing_dms() {
        use crate::model::ChatKind;

        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, true),
            Delivery::Delivered
        );
        assert_eq!(
            display_delivery(Delivery::Played, true, ChatKind::Direct, true),
            Delivery::Played
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Group, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, false, ChatKind::Direct, true),
            Delivery::Read
        );
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Direct, false),
            Delivery::Read
        );
    }

    #[test]
    fn account_privacy_preserves_non_read_states_and_broadcasts() {
        use crate::model::ChatKind;
        for status in [
            Delivery::None,
            Delivery::Pending,
            Delivery::Sent,
            Delivery::Delivered,
            Delivery::Played,
            Delivery::Failed,
        ] {
            assert_eq!(
                display_delivery(status, true, ChatKind::Direct, true),
                status
            );
        }
        assert_eq!(
            display_delivery(Delivery::Read, true, ChatKind::Broadcast, true),
            Delivery::Read
        );
    }

    #[test]
    fn batch_revoke_requires_every_selected_message_to_be_eligible() {
        let now = crate::util::now();
        let first = Message {
            id: "first".into(),
            chat: "synthetic-chat".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: now,
            history_order: None,
            content: Content::text("Synthetic message"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        };
        let mut second = first.clone();
        second.id = "second".into();
        let selected = vec!["first".into(), "second".into()];
        assert!(selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = false;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = true;
        second.timestamp = now - crate::app::REVOKE_WINDOW.as_secs() as i64 - 1;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.timestamp = now;
        second.content = Content::Revoked;
        assert!(!selection_can_revoke(
            &[first.clone(), second],
            &selected,
            now
        ));
        assert!(!selection_can_revoke(&[first], &selected, now));
        assert!(!selection_can_revoke(&[], &[], now));
    }

    #[test]
    fn sender_pictures_show_in_groups_only() {
        let chat = |id: &str| Chat::new(id.into(), "Chat".into());
        assert!(shows_sender_pictures(&chat("120363012345678901@g.us")));
        assert!(!shows_sender_pictures(&chat("393331234567@s.whatsapp.net")));
        assert!(!shows_sender_pictures(&chat(
            "120363055566677788@newsletter"
        )));
    }

    fn contact(name: &str, number: &str, account: Option<&str>) -> Option<SharedContact> {
        Some(SharedContact {
            name: name.to_owned(),
            number: number.to_owned(),
            account: account.map(str::to_owned),
            first_name: None,
        })
    }

    #[test]
    fn a_shared_contact_keeps_the_first_name_of_its_card() {
        let first = |card: &str| {
            shared_contact_details(card, "Fallback")
                .expect("a contact")
                .first_name
        };
        // A first name of two words stays whole, as the card has it (#314).
        assert_eq!(
            first("BEGIN:VCARD\nN:;My Dih;;;\nFN:My Dih\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("My Dih")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;Mary;Ann;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Mary Ann")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:Smith;Ada\\;Jo;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("Ada;Jo")
        );
        assert_eq!(
            first("BEGIN:VCARD\nN:山田;太郎;;;\nTEL:+15550101234\nEND:VCARD").as_deref(),
            Some("太郎")
        );
        // Without a structured first name nothing is known.
        assert_eq!(
            first("BEGIN:VCARD\nN:Evans;;;;\nTEL:+15550101234\nEND:VCARD"),
            None
        );
        assert_eq!(
            first("BEGIN:VCARD\nFN:Ada Lovelace\nTEL:+15550101234\nEND:VCARD"),
            None
        );
    }

    #[test]
    fn shared_contact_accepts_case_insensitive_vcard_property_names() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nversion:3.0\nitem1.fn:Case-insensitive name\nitem1.tel;type=cell;waid=1234567:+1 234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Case-insensitive name", "+1 234567", Some("1234567"))
        );
    }

    #[test]
    fn shared_contact_uses_first_valid_telephone_when_multiple_are_present() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Two numbers\nTEL;TYPE=HOME:+1111111\nTEL;TYPE=CELL:+2222222\nEND:VCARD",
                "Fallback",
            ),
            contact("Two numbers", "+1111111", Some("1111111"))
        );
    }

    #[test]
    fn shared_contact_prefers_lowest_vcard_tel_preference() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Preferred number\nTEL;TYPE=HOME:+1111111\nitem1.TEL;TYPE=CELL;PREF=2:+2222222\nTEL;TYPE=WORK;PREF=1:+3333333\nEND:VCARD",
                "Fallback",
            ),
            contact("Preferred number", "+3333333", Some("3333333"))
        );
    }

    #[test]
    fn shared_contact_prefers_vcard_name_and_reads_the_account_from_waid() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nVERSION:3.0\nFN:Alice Example\nitem1.TEL;waid=15550101234:+1 (555) 010-1234\nEND:VCARD",
                "Contact from sender",
            ),
            contact("Alice Example", "+1 (555) 010-1234", Some("15550101234"))
        );
    }

    #[test]
    fn a_local_number_names_no_account_and_stays_readable() {
        // Without a country code the digits are not a WhatsApp account.
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Local\nTEL;TYPE=CELL:0171 1234567\nEND:VCARD",
                "Fallback",
            ),
            contact("Local", "0171 1234567", None)
        );
    }

    #[test]
    fn shared_contact_without_vcard_name_uses_message_name_and_rejects_missing_phone() {
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nTEL:+1234567\nEND:VCARD", "Shared person"),
            contact("Shared person", "+1234567", Some("1234567"))
        );
        assert_eq!(
            shared_contact_details("BEGIN:VCARD\nFN:No phone\nEND:VCARD", "Fallback"),
            None
        );
    }

    #[test]
    fn shared_contact_details_use_the_first_vcard_when_multiple_contacts_are_shared() {
        assert_eq!(
            shared_contact_details(
                "BEGIN:VCARD\nFN:Alice\nTEL:+15550101234\nEND:VCARD\nBEGIN:VCARD\nFN:Bob\nTEL:+15550105678\nEND:VCARD",
                "Several contacts",
            ),
            contact("Alice", "+15550101234", Some("15550101234"))
        );
    }

    #[test]
    fn saved_attachments_suggest_a_plain_file_name() {
        let document = |file_name: &str| Content::Document {
            media: media(None, None),
            file_name: file_name.into(),
            caption: None,
            pages: None,
        };
        let cached = Path::new("/cache/media/abc123.pdf");
        assert_eq!(
            attachment_name(Some(&document("Notes.pdf")), cached),
            "Notes.pdf"
        );
        assert_eq!(
            attachment_name(Some(&document("../../.bashrc")), cached),
            ".._.._.bashrc"
        );
        assert_eq!(attachment_name(Some(&document("  ")), cached), "abc123.pdf");
    }

    /// Builds synthetic attachment metadata for media-state and album regression tests.
    fn media(w: Option<u32>, h: Option<u32>) -> Media {
        Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: w,
            height: h,
            album: None,
            path: None,
            state: MediaState::Idle,
        }
    }

    /// Builds a synthetic picture belonging to a specified protocol album.
    fn album_picture(id: &str, album: Option<&str>, sender: &str) -> Message {
        let mut attachment = media(Some(640), Some(480));
        attachment.album = album.map(str::to_owned);
        Message {
            id: id.into(),
            chat: "chat@example".into(),
            sender: sender.into(),
            sender_name: None,
            from_me: false,
            timestamp: 1,
            history_order: None,
            content: Content::Image {
                motion: None,
                caption: None,
                media: attachment,
            },
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        }
    }

    /// The timestamp fallback joins images, not unrelated media or protocol albums.
    #[test]
    fn adjacent_image_bursts_use_a_five_second_gap() {
        let mut rows: Vec<_> = (0..4)
            .map(|i| {
                let mut row = album_picture(&format!("burst-{i}"), None, "alice");
                row.timestamp = 100 + i * 5;
                row
            })
            .collect();
        assert_eq!(album_run(&rows, 0).map(<[Message]>::len), Some(4));
        assert_eq!(row_starts(&rows, false), vec![0]);
        assert_eq!(row_starts(&rows, true), vec![0, 1, 2, 3]);
        assert_eq!(row_of(&row_starts(&rows, false), 3), 0);
        rows[2].timestamp = rows[1].timestamp + 6;
        assert_eq!(album_run(&rows, 0).map(<[Message]>::len), Some(2));
        rows[1].timestamp = rows[0].timestamp - 1;
        assert!(album_run(&rows, 0).is_none());
    }

    #[test]
    fn image_burst_membership_survives_reactions_and_per_image_replies() {
        let mut rows = vec![
            album_picture("one", None, "alice"),
            album_picture("two", None, "alice"),
            album_picture("three", None, "alice"),
        ];
        let before = row_starts(&rows, false);
        rows[1].reactions.push(crate::model::Reaction {
            sender: "bob".into(),
            from_me: false,
            emoji: "🎯".into(),
        });
        assert_eq!(row_starts(&rows, false), before);
        assert_eq!(album_run(&rows, 0).map(<[Message]>::len), Some(3));
        rows[1].quoted = Some(crate::model::Quoted {
            chat: None,
            id: "source".into(),
            sender: "bob".into(),
            sender_name: None,
            summary: "That image".into(),
            labelled: Some(false),
            mentions: vec![],
        });
        assert_eq!(row_starts(&rows, false), before);
        // Replies to a member live as later messages, never a reason to split its row.
        let mut reply = album_picture("reply", None, "bob");
        reply.content = Content::text("Reply to the middle image");
        reply.quoted = rows[1].quoted.clone();
        reply.quoted.as_mut().unwrap().id = "two".into();
        rows.push(reply);
        assert_eq!(row_starts(&rows, false), vec![0, 3]);
        assert_eq!(album_run(&rows, 0).map(<[Message]>::len), Some(3));
    }

    #[test]
    fn image_bursts_keep_message_and_protocol_boundaries() {
        let first = album_picture("one", None, "alice");
        let mut second = album_picture("two", None, "alice");
        assert!(gallery_neighbors(&first, &second));
        second.chat = "another".into();
        assert!(!gallery_neighbors(&first, &second));
        second = first.clone();
        second.id = "two".into();
        second.from_me = true;
        assert!(!gallery_neighbors(&first, &second));
        second = first.clone();
        second.content.media_mut().unwrap().album = Some("real".into());
        assert!(!gallery_neighbors(&first, &second));
        let mut real = first.clone();
        real.content.media_mut().unwrap().album = Some("real".into());
        assert!(gallery_neighbors(&real, &second));
        second.content.media_mut().unwrap().album = Some("different".into());
        assert!(!gallery_neighbors(&real, &second));
        for status in [Delivery::Pending, Delivery::Failed, Delivery::Unknown] {
            second = first.clone();
            second.status = status;
            assert!(!gallery_neighbors(&first, &second));
            assert!(!gallery_neighbors(&second, &first));
        }
        second = first.clone();
        second.edited = true;
        assert!(!gallery_neighbors(&first, &second));
        second = first.clone();
        second.forwarded = true;
        assert!(!gallery_neighbors(&first, &second));
        second = first.clone();
        second.content = Content::text("a text boundary");
        assert!(!gallery_neighbors(&first, &second));
        second = first.clone();
        second.sender = "bob".into();
        assert!(!gallery_neighbors(&first, &second));
        let (_, midnight) = crate::util::day_bounds(jiff::civil::date(2026, 9, 20)).unwrap();
        let mut before = first.clone();
        before.timestamp = midnight - 1;
        second = first;
        second.timestamp = midnight;
        assert!(!gallery_neighbors(&before, &second));
    }

    /// Checks that consecutive compatible media sharing an album parent are displayed together.
    #[test]
    fn consecutive_items_with_the_same_protocol_album_are_grouped() {
        let messages = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "alice"),
            album_picture("three", Some("album-2"), "alice"),
        ];
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages, 2).is_none());
    }

    /// A protocol album splits at the local day boundary even when its identity stays the same.
    #[test]
    fn album_runs_stop_at_the_local_calendar_day_boundary() {
        let (_, midnight) = crate::util::day_bounds(jiff::civil::date(2026, 9, 20)).unwrap();
        let mut messages: Vec<_> = ["one", "two", "three", "four"]
            .iter()
            .map(|id| album_picture(id, Some("album-1"), "alice"))
            .collect();
        for (message, offset) in messages.iter_mut().zip([-2, -1, 1, 2]) {
            message.timestamp = midnight + offset;
        }
        assert_eq!(album_run(&messages, 0).map(<[Message]>::len), Some(2));
        assert_eq!(album_run(&messages, 2).map(<[Message]>::len), Some(2));
        assert!(album_run(&messages[1..3], 0).is_none());
    }

    /// Checks that grouping never combines unrelated pictures or messages from different senders.
    #[test]
    fn separated_or_different_sender_pictures_are_not_grouped() {
        let mut unrelated = vec![
            album_picture("one", None, "alice"),
            album_picture("two", None, "alice"),
        ];
        unrelated[1].timestamp += IMAGE_GALLERY_GAP_SECONDS + 1;
        assert!(album_run(&unrelated, 0).is_none());
        let senders = vec![
            album_picture("one", Some("album-1"), "alice"),
            album_picture("two", Some("album-1"), "bob"),
        ];
        assert!(album_run(&senders, 0).is_none());
    }

    fn message(content: Content) -> Message {
        Message {
            id: "m1".into(),
            chat: "peer@s.whatsapp.net".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: 0,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            history_order: None,
            refused: false,
        }
    }

    /// The menu offers the viewer for a message the album takes and a file
    /// that is still on disk. A recorded path whose file was deleted elsewhere
    /// offers nothing, or the click would fall back to opening a file that is
    /// not there.
    #[test]
    fn the_viewer_item_needs_a_file_that_is_still_here() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |path: &Path| {
            message(Content::Image {
                media: Media {
                    path: Some(path.to_path_buf()),
                    ..media(None, None)
                },
                caption: None,
                motion: None,
            })
        };

        let photo = dir.path().join("photo.png");
        std::fs::write(&photo, b"jpeg").unwrap();
        let downloaded = picture(&photo);
        assert_eq!(viewer_file(&downloaded), Some(photo.as_path()));

        let deleted = dir.path().join("deleted.png");
        let gone = picture(&deleted);
        assert_eq!(
            viewer_file(&gone),
            None,
            "a path with no file offers nothing"
        );

        // A GIF plays inline as an animation, so the album leaves it out.
        let animation = dir.path().join("animation.gif");
        std::fs::write(&animation, b"gif").unwrap();
        let inline = picture(&animation);
        assert_eq!(viewer_file(&inline), None);

        // Neither does a message whose file was never downloaded.
        let pending = message(Content::Image {
            media: media(None, None),
            caption: None,
            motion: None,
        });
        assert_eq!(viewer_file(&pending), None);
    }

    #[test]
    fn picture_placeholder_matches_decoded_dimensions() {
        for limit in [200.0, PICTURE_WIDTH] {
            for (width, height) in [(900, 1200), (600, 1600), (1600, 900)] {
                assert_eq!(
                    frame_size(
                        &media(Some(width), Some(height)),
                        None,
                        limit,
                        PICTURE_HEIGHT
                    ),
                    fit_picture(width as f32, height as f32, limit, PICTURE_HEIGHT),
                    "decoding a {width}x{height} photo must not shift the transcript"
                );
            }
        }
    }

    #[test]
    fn cross_toolbar_empty_corners_leave_bubble_clicks_alone() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "empty-corner", 0, false);
            let pos = pos2(100.0, 80.0);
            let mut clicks = 0;
            for pressed in [None, None, None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(420.0, 340.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let rect = Rect::from_min_size(pos2(18.0, 48.0), vec2(250.0, 55.0));
                        let bubble =
                            ui.interact(rect, egui::Id::new("empty-corner-bubble"), Sense::click());
                        if bubble.clicked() {
                            clicks += 1;
                        }
                        grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                        finish_hover_grid(ui.ctx(), &mut Vec::new());
                    },
                );
                output.textures_delta.clear();
            }
            assert_eq!(
                clicks, 1,
                "the invisible corner of the cross must not intercept message input"
            );
        });
    }

    #[test]
    fn cross_toolbar_edge_clamp_preserves_message_input() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "empty-corner", 0, false);
            let pos = pos2(250.0, 280.0);
            let mut clicks = 0;
            for pressed in [
                None,
                None,
                None,
                Some(true),
                Some(false),
                Some(true),
                Some(false),
            ] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(420.0, 340.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let rect = Rect::from_min_max(pos2(140.0, 265.0), pos2(400.0, 325.0));
                        let bubble =
                            ui.interact(rect, egui::Id::new("empty-corner-bubble"), Sense::click());
                        if bubble.clicked() {
                            clicks += 1;
                        }
                        grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                        finish_hover_grid(ui.ctx(), &mut Vec::new());
                    },
                );
                output.textures_delta.clear();
            }
            assert_eq!(
                clicks, 2,
                "edge clamping must not move the bar over its own message"
            );
        });
    }

    #[test]
    fn shift_tab_from_bubble_leaves_message() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "reverse-tab", 0, false);
            let id = egui::Id::new("reverse-bubble");
            let before = id.with("before");
            for step in 0..6 {
                if step == 2 {
                    ctx.memory_mut(|m| m.request_focus(id));
                }
                let events = if step == 3 {
                    vec![egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::SHIFT,
                    }]
                } else {
                    Vec::new()
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.interact(
                            Rect::from_min_size(pos2(10., 10.), vec2(80., 30.)),
                            before,
                            Sense::click(),
                        );
                        let bubble = ui.interact(
                            Rect::from_min_size(pos2(80., 80.), vec2(250., 70.)),
                            id,
                            Sense::click(),
                        );
                        reaction_affordance(ui, view, &message, &bubble, &mut Vec::new());
                    },
                );
                out.textures_delta.clear();
            }
            assert!(
                ctx.memory(|m| m.has_focus(before)),
                "Shift+Tab must leave bubble"
            );
        });
    }

    #[test]
    fn tab_traverses_visible_grid_and_labelled_fallback() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "tab-grid", 0, false);
            let id = egui::Id::new("tab-grid-body");
            let area = id.with("hover-actions");
            let mut seen = std::collections::HashSet::new();
            for step in 0..80 {
                let events = if step % 2 == 0 {
                    vec![egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                } else {
                    vec![egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed: false,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }]
                };
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let bubble = ui.interact(
                            Rect::from_min_size(pos2(80., 80.), vec2(160., 70.)),
                            id,
                            Sense::click(),
                        );
                        reaction_affordance(ui, view, &message, &bubble, &mut Vec::new());
                        finish_hover_grid(ui.ctx(), &mut Vec::new());
                        ui.interact(
                            Rect::from_min_size(pos2(80., 500.), vec2(90., 30.)),
                            id.with("out"),
                            Sense::click(),
                        );
                    },
                );
                out.textures_delta.clear();
                if let Some(focus) = ctx.memory(|m| m.focused()) {
                    seen.insert(focus);
                }
            }
            assert!(seen.contains(&id), "bubble stop: {seen:?}");
            for i in 0_usize..6 {
                assert!(
                    seen.contains(&area.with(("emoji", i))),
                    "emoji {i}: {seen:?}"
                );
            }
            for i in 0_usize..3 {
                assert!(
                    seen.contains(&area.with(("action", i))),
                    "action {i}: {seen:?}"
                );
            }
            assert!(
                seen.contains(&id.with("react-keyboard")),
                "fallback: {seen:?}"
            );
            assert!(
                seen.contains(&id.with("out")),
                "must be able to leave: {seen:?}"
            );
        });
    }

    #[test]
    fn mouse_focused_bubble_does_not_pin_grid_after_leaving() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "focus-leave", 0, true);
            let id = egui::Id::new("focus-leave");
            let mut active = false;
            for step in 0..8 {
                let pos = if step < 3 {
                    pos2(180., 100.)
                } else {
                    pos2(410., 600.)
                };
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if step == 1 || step == 2 {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: step == 1,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(ctx.input(|input| input.time) + 0.2),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let bubble = ui.interact(
                            Rect::from_min_size(pos2(150., 80.), vec2(200., 70.)),
                            id,
                            Sense::click(),
                        );
                        grouped_hover_actions(ui, view, &message, &bubble, &mut Vec::new());
                        finish_hover_grid(ui.ctx(), &mut Vec::new());
                        active = ui
                            .ctx()
                            .data(|d| d.get_temp::<u64>(id.with("hover-actions")))
                            .is_some();
                    },
                );
                out.textures_delta.clear();
            }
            assert!(!active, "mouse focus is not keyboard navigation focus");
        });
    }

    #[test]
    fn side_only_hover_has_no_legacy_controls() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let message = crate::archive::tests::message(&view.chat.id, "no-legacy", 0, true);
            let bubble_rect = Rect::from_min_size(pos2(150.0, 80.0), vec2(200.0, 70.0));
            let old = reaction_affordance_rect(
                bubble_rect,
                Rect::from_min_max(pos2(2.0, 2.0), pos2(418.0, 638.0)),
                true,
            );
            let mut actions = Vec::new();
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(old.center())];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos: old.center(),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(420.0, 640.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let bubble = ui.interact(
                            bubble_rect,
                            egui::Id::new("no-legacy-body"),
                            Sense::hover(),
                        );
                        reaction_affordance(ui, view, &message, &bubble, &mut actions);
                    },
                );
                output.textures_delta.clear();
            }
            assert!(actions.is_empty(), "old side hit targets must not exist");
        });
    }

    /// The outline round the target is the bubble's own silhouette: a tail
    /// that points out of the bubble is outlined too, not cut off by a
    /// plain rounded rectangle.
    #[test]
    fn the_target_outline_follows_the_bubbles_tail() {
        for tail in [Some(widgets::Side::Left), Some(widgets::Side::Right), None] {
            let root = tempfile::tempdir().unwrap();
            let (mut app, _) = App::headless(
                crate::paths::AppDirs::under(root.path()),
                crate::settings::Settings::default(),
            );
            crate::demo::populate(&mut app);
            let chat = app.current_chat().unwrap().clone();
            let message = app.conversations[&chat.id].messages[0].clone();
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let rect = Rect::from_min_size(pos2(300.0, 180.0), vec2(200.0, 50.0));
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
                    events: vec![egui::Event::PointerMoved(rect.center())],
                    ..Default::default()
                },
                |ui| {
                    let snapshot = HoverSnapshot {
                        area_id: egui::Id::new("test-hover"),
                        open_chat: app.open_chat.clone(),
                        account: app.account().id.0.clone(),
                        counts: Default::default(),
                        bubble_id: egui::Id::new("test-bubble"),
                        chat: chat.clone(),
                        message: message.clone(),
                        geometry: super::super::hover_actions::Geometry::beside_pointer(
                            rect,
                            Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0)),
                            7,
                            rect.center(),
                        )
                        .unwrap(),
                        bounds: Rect::EVERYTHING,
                        bubble_rect: rect,
                        tail,
                        tail_tip_y: None,
                        palette: Palette::dark(),
                        locale: app.locale,
                        quick: vec![],
                        mine: None,
                        starred: false,
                        can_reply: true,
                        can_star: true,
                        label: String::new(),
                        from_thread: false,
                        frame: ui.ctx().cumulative_frame_nr(),
                        pointer: None,
                        transit_origin: rect.center(),
                        exit: Default::default(),
                        last_focus: None,
                        visited_grid: false,
                    };
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot));
                    finish_hover_grid(ui.ctx(), &mut actions);
                },
            );
            output.textures_delta.clear();
            fn collect(shape: &egui::Shape, out: &mut Vec<egui::epaint::PathShape>) {
                match shape {
                    egui::Shape::Path(path) if path.closed && path.stroke.width == 2.0 => {
                        out.push(path.clone())
                    }
                    egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
                    _ => {}
                }
            }
            let mut paths = Vec::new();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut paths);
            }
            assert!(!paths.is_empty(), "the target is outlined ({tail:?})");
            let xs: Vec<f32> = paths
                .iter()
                .flat_map(|path| path.points.iter().map(|point| point.x))
                .collect();
            let left = xs.iter().copied().fold(f32::MAX, f32::min);
            let right = xs.iter().copied().fold(f32::MIN, f32::max);
            match tail {
                Some(widgets::Side::Left) => assert!(
                    left < rect.left() - 4.0,
                    "an incoming tail is outlined: leftmost {left}, bubble {rect:?}"
                ),
                Some(widgets::Side::Right) => assert!(
                    right > rect.right() + 4.0,
                    "an outgoing tail is outlined: rightmost {right}, bubble {rect:?}"
                ),
                None => assert!(
                    left >= rect.left() - 2.0 && right <= rect.right() + 2.0,
                    "a tailless bubble keeps a plain outline: {left}..{right}, bubble {rect:?}"
                ),
            }
        }
    }

    #[test]
    fn command_r_and_native_menu_reply_to_hover_highlight_not_latest() {
        for (native, revoked) in [(false, false), (true, false), (false, true), (true, true)] {
            let root = tempfile::tempdir().unwrap();
            let (mut app, _) = App::headless(
                crate::paths::AppDirs::under(root.path()),
                crate::settings::Settings::default(),
            );
            crate::demo::populate(&mut app);
            let chat = app.current_chat().unwrap().clone();
            let message = app.conversations[&chat.id].messages[0].clone();
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(pos2(80.0, 180.0), vec2(200.0, 50.0));
            let snapshot = HoverSnapshot {
                area_id: egui::Id::new("test-hover"),
                open_chat: app.open_chat.clone(),
                account: app.account().id.0.clone(),
                counts: Default::default(),
                bubble_id: egui::Id::new("test-bubble"),
                chat: chat.clone(),
                message: message.clone(),
                geometry: super::super::hover_actions::Geometry::beside_pointer(
                    rect,
                    Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0)),
                    7,
                    rect.center(),
                )
                .unwrap(),
                bounds: Rect::EVERYTHING,
                bubble_rect: rect,
                tail: None,
                tail_tip_y: None,
                palette: Palette::dark(),
                locale: app.locale,
                quick: vec![],
                mine: None,
                starred: false,
                can_reply: true,
                can_star: true,
                label: String::new(),
                from_thread: false,
                frame: 0,
                pointer: None,
                transit_origin: rect.center(),
                exit: Default::default(),
                last_focus: None,
                visited_grid: false,
            };
            ctx.data_mut(|d| d.insert_temp(hover_snapshot_id(), snapshot));
            if revoked {
                app.conversations.get_mut(&chat.id).unwrap().messages[0].content = Content::Revoked;
            }
            if native {
                app.apply(Action::MenuCommand("chat-quote-reply".into()), &ctx);
            } else {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events: vec![egui::Event::Key {
                            key: Key::R,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::COMMAND,
                        }],
                        ..Default::default()
                    },
                    |ui| super::super::keys::handle(&mut app, ui.ctx()),
                );
                output.textures_delta.clear();
            }
            if revoked {
                assert!(app.actions.is_empty());
            } else {
                assert_eq!(app.actions, [Action::Reply(message.id)]);
            }
            assert!(!hover_grid_open(&ctx));
        }
    }

    #[test]
    fn grouped_toolbar_routes_each_control_to_one_hovered_message() {
        with_still_view(|view| {
            let message = crate::archive::tests::message(&view.chat.id, "toolbar-owner", 0, false);
            for control in 0..4 {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let mut actions = Vec::new();
                let mut draw = |pos, pressed: Option<bool>| {
                    let mut events = vec![egui::Event::PointerMoved(pos)];
                    if let Some(pressed) = pressed {
                        events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            time: Some(ctx.input(|input| input.time) + 0.2),
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(420.0, 340.0),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            // Another message may sit behind the foreground grid.
                            // Clicking it must still route to toolbar-owner.
                            ui.interact(
                                Rect::from_min_size(pos2(276.0, 70.0), vec2(130.0, 210.0)),
                                egui::Id::new("covered-neighbor"),
                                Sense::click(),
                            );
                            let rect = Rect::from_min_size(pos2(18.0, 48.0), vec2(250.0, 55.0));
                            let bubble =
                                ui.interact(rect, egui::Id::new("toolbar-message"), Sense::hover());
                            grouped_hover_actions(ui, view, &message, &bubble, &mut actions);
                            finish_hover_grid(ui.ctx(), &mut actions);
                        },
                    );
                    output.textures_delta.clear();
                };
                for _ in 0..4 {
                    draw(pos2(100.0, 70.0), None);
                }
                // Geometry is deterministic for this exact viewport. Do not
                // borrow the drawing closure's captured output across calls.
                let g = super::super::hover_actions::Geometry::beside_pointer(
                    Rect::from_min_size(pos2(18.0, 48.0), vec2(250.0, 55.0)),
                    Rect::from_min_max(pos2(2.0, 2.0), pos2(418.0, 338.0)),
                    7,
                    pos2(100.0, 70.0),
                )
                .unwrap();
                let rect = match control {
                    0 => g.reply,
                    1 => g.star,
                    2 => g.cell(0),
                    _ => g.cell(6),
                };
                draw(rect.center(), Some(true));
                draw(rect.center(), Some(false));
                assert_eq!(
                    actions.len(),
                    1,
                    "exactly one action per click: {actions:?}"
                );
                match &actions[0] {
                    Action::Reply(id) => {
                        assert_eq!(control, 0);
                        assert_eq!(id, &message.id);
                    }
                    Action::SetStar {
                        chat,
                        message: id,
                        starred,
                    } => {
                        assert_eq!(control, 1);
                        assert_eq!(chat, &view.chat.id);
                        assert_eq!(id, &message.id);
                        assert!(*starred);
                    }
                    Action::React {
                        chat, message: id, ..
                    } => {
                        assert_eq!(control, 2);
                        assert_eq!(chat, &view.chat.id);
                        assert_eq!(id, &message.id);
                    }
                    Action::OpenReactionPicker {
                        chat, message: id, ..
                    } => {
                        assert_eq!(control, 3);
                        assert_eq!(chat, &view.chat.id);
                        assert_eq!(id, &message.id);
                    }
                    other => panic!("unexpected toolbar action: {other:?}"),
                }
            }
        });
    }

    #[test]
    fn reaction_affordance_action_targets_the_message_it_belongs_to() {
        let action = open_reaction_picker_action("chat@example", "message-42");
        assert!(matches!(
            action,
            Action::OpenReactionPicker { chat, message, beside_menu: false, from_thread: false }
                if chat == "chat@example" && message == "message-42"
        ));
    }

    /// Both passes render the picker's target bubble; exactly one may own
    /// the target state, or the dimmed background list keeps acting as the
    /// picker's owner while the thread modal floats above it.
    #[test]
    fn exactly_one_pass_claims_the_reaction_target() {
        assert!(claims_reaction(false, false), "the transcript owns its own");
        assert!(claims_reaction(true, true), "the thread owns its own");
        assert!(
            !claims_reaction(true, false),
            "a thread-opened picker is not the transcript's",
        );
        assert!(
            !claims_reaction(false, true),
            "a transcript-opened picker is not the thread's",
        );
    }

    #[test]
    fn reaction_button_label_names_whose_message_it_reacts_to() {
        assert_eq!(reaction_button_label(true, "Ada"), "React to your message");
        assert_eq!(
            reaction_button_label(false, "Ada"),
            "React to Ada's message"
        );
    }

    #[test]
    fn reaction_affordance_sits_beside_the_bubble_without_clipping() {
        let bounds = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let incoming = Rect::from_min_max(pos2(20.0, 20.0), pos2(140.0, 80.0));
        let outgoing = Rect::from_min_max(pos2(260.0, 20.0), pos2(380.0, 80.0));

        let incoming_button = reaction_affordance_rect(incoming, bounds, false);
        let outgoing_button = reaction_affordance_rect(outgoing, bounds, true);

        assert!(incoming_button.left() > incoming.right());
        assert!(outgoing_button.right() < outgoing.left());
        assert!(bounds.contains_rect(incoming_button));
        assert!(bounds.contains_rect(outgoing_button));

        let edge = Rect::from_min_max(pos2(360.0, 260.0), pos2(398.0, 298.0));
        assert!(bounds.contains_rect(reaction_affordance_rect(edge, bounds, false)));
    }

    #[test]
    fn reaction_affordance_stays_visible_while_crossing_to_its_button() {
        let bubble = Rect::from_min_max(pos2(20.0, 20.0), pos2(140.0, 80.0));
        let button = Rect::from_min_max(pos2(146.0, 24.0), pos2(172.0, 50.0));

        assert!(reaction_affordance_visible(
            Some(bubble.center()),
            bubble,
            button
        ));
        assert!(reaction_affordance_visible(
            Some(button.center()),
            bubble,
            button
        ));
        assert!(!reaction_affordance_visible(
            Some(pos2(300.0, 200.0)),
            bubble,
            button
        ));
        assert!(!reaction_affordance_visible(None, bubble, button));
    }

    /// One pinned row, as the archive hands it over.
    fn pinned(chat: &str, id: &str) -> crate::archive::Pinned {
        crate::archive::Pinned {
            chat: chat.to_owned(),
            id: id.to_owned(),
            pinned_at: 1,
            expires_at: i64::MAX,
            text: format!("message {id}"),
            from_me: false,
            sent_at: 1,
            pinner: crate::archive::Pinner {
                by_me: true,
                sender: String::new(),
            },
        }
    }

    #[test]
    fn a_pin_notice_names_who_pinned_the_message() {
        let names = |id: &str, _: Option<&str>| id.split('@').next().unwrap_or(id).to_owned();
        let mut row = pinned("1@s.whatsapp.net", "m1");
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "You pinned a message"
        );

        row.pinner = crate::archive::Pinner {
            by_me: false,
            sender: "bob@s.whatsapp.net".to_owned(),
        };
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "bob pinned a message"
        );

        // An archive that does not say who pinned it still shows the pin.
        row.pinner.sender.clear();
        assert_eq!(
            pin_notice_label(crate::i18n::Locale::English, &row, &names),
            "A message was pinned"
        );
    }

    #[test]
    fn an_expired_pin_leaves_the_line_under_the_header() {
        let mut gone = pinned("1@s.whatsapp.net", "m2");
        gone.expires_at = 1_000;
        let mut live = pinned("1@s.whatsapp.net", "m1");
        live.expires_at = 2_000;

        let rows = live_pins(&[gone, live.clone()], 1_500);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "m1");
        assert!(
            live_pins(&[live], 2_000).is_empty(),
            "the moment it runs out, it leaves"
        );
    }

    #[test]
    fn an_open_pin_asks_for_a_frame_when_it_expires() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        let mut row = pinned(&chat.id, "m1");
        row.expires_at = crate::util::now() + 30;
        app.chat_pins.insert(chat.id.clone(), vec![row]);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            pin_banner(&mut app, ui, &chat);
        });
        output.textures_delta.clear();
        let delay = output
            .viewport_output
            .values()
            .map(|viewport| viewport.repaint_delay)
            .min()
            .unwrap_or(std::time::Duration::MAX);
        assert!(
            delay.as_secs() <= 31,
            "the banner wakes when the pin runs out"
        );
    }

    #[test]
    fn a_pin_notice_sits_above_the_message_that_followed_its_pin() {
        // `chat_pins` hands the newest pin over first. A pin at 100 and one at
        // 500 belong above the messages at 200 and 600, one each.
        let mut newest_first = vec![
            pinned("1@s.whatsapp.net", "c"),
            pinned("1@s.whatsapp.net", "a"),
        ];
        newest_first[0].pinned_at = 500;
        newest_first[1].pinned_at = 100;

        let ordered = pin_notices_in_time_order(&newest_first);
        assert_eq!(
            ordered.iter().map(|row| row.pinned_at).collect::<Vec<_>>(),
            [100, 500],
            "the list goes back into time order before it is placed"
        );
        assert_eq!(notices_above(&ordered[..], 200), 1, "one notice above 200");
        assert_eq!(notices_above(&ordered[1..], 600), 1, "and one above 600");

        // Handed over unsorted, both would pile above the later message, which
        // is the bug this keeps out.
        assert_eq!(notices_above(&newest_first[..], 200), 0);
    }

    #[test]
    fn the_pin_line_shows_the_newest_pin_and_a_click_walks_the_rest() {
        let rows = vec![
            pinned("1@s.whatsapp.net", "newest"),
            pinned("1@s.whatsapp.net", "middle"),
            pinned("1@s.whatsapp.net", "oldest"),
        ];
        // Nothing shown yet, or the shown pin gone: the newest.
        assert_eq!(shown_pin(&rows, None), 0);
        assert_eq!(shown_pin(&rows, Some("unpinned")), 0);
        assert_eq!(shown_pin(&rows, Some("middle")), 1);
        // Each click moves on to the next older pin and wraps to the newest.
        assert_eq!(next_pin(3, 0), 1);
        assert_eq!(next_pin(3, 1), 2);
        assert_eq!(next_pin(3, 2), 0);
        // One pin is its own next pin.
        assert_eq!(next_pin(1, 0), 0);
    }

    #[test]
    fn the_pin_bar_has_a_segment_per_pin_inside_the_line() {
        for count in 1..=3 {
            let segments = pin_bar_segments(10.0, 28.0, count);
            assert_eq!(segments.len(), count);
            assert!((segments[0].0 - 10.0).abs() < 0.01);
            assert!((segments[count - 1].1 - 38.0).abs() < 0.01, "{segments:?}");
            for pair in segments.windows(2) {
                assert!(pair[1].0 > pair[0].1, "segments do not touch: {segments:?}");
            }
        }
    }

    #[test]
    fn a_click_on_the_pin_line_opens_the_pin_and_shows_the_next() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        app.chat_pins.insert(
            chat.id.clone(),
            vec![pinned(&chat.id, "newest"), pinned(&chat.id, "older")],
        );
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0));
        // Clicks a second apart, so none of them counts as a double click.
        let clock = std::cell::Cell::new(0.0);
        let frame = |events: Vec<egui::Event>, app: &mut App, step: f64| {
            clock.set(clock.get() + step);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(clock.get()),
                    events,
                    ..Default::default()
                },
                |ui| pin_banner(app, ui, &chat),
            );
            output.textures_delta.clear();
        };
        let at = pos2(300.0, PIN_ROW_HEIGHT / 2.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // The line has to be laid out once before it can take a click.
        frame(vec![egui::Event::PointerMoved(at)], &mut app, 1.0);
        let mut opened = Vec::new();
        for _ in 0..3 {
            frame(
                vec![egui::Event::PointerMoved(at), press(true)],
                &mut app,
                1.0,
            );
            frame(vec![press(false)], &mut app, 0.05);
            for action in app.actions.drain(..) {
                if let Action::OpenMessage { message, .. } = action {
                    opened.push(message);
                }
            }
        }
        assert_eq!(opened, ["newest", "older", "newest"]);
    }

    #[test]
    fn the_footer_takes_a_slot_only_for_the_marks_on_the_bubble() {
        let ctx = egui::Context::default();
        let mut clock = 0.0;
        let mut plain = 0.0;
        let mut pinned = 0.0;
        let mut both = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                clock = clock_width(ui, crate::i18n::Locale::English, &message);
                plain = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &message,
                    None,
                    false,
                    false,
                    false,
                );
                pinned = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &message,
                    None,
                    false,
                    true,
                    false,
                );
                both = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &message,
                    None,
                    true,
                    true,
                    false,
                );
            },
        );
        output.textures_delta.clear();
        // Measured against the clock the reader's own format produces, not a
        // number that only holds on a 24-hour one: the same footer is a third
        // wider where the system shows "12:00 AM".
        assert!(
            (plain - clock).abs() < 0.01,
            "a message without a mark is just the clock, {plain} vs {clock}"
        );
        assert!(
            (pinned - clock - FOOTER_MARK_SLOT).abs() < 0.5,
            "a pin takes one slot, {pinned} vs {clock}"
        );
        assert!(
            (both - clock - FOOTER_MARK_SLOT * 2.0).abs() < 0.5,
            "a star and a pin take one slot each, {both} vs {clock}"
        );
    }

    #[test]
    fn timestamp_footer_is_below_both_directions_and_retains_marks() {
        let bubble = Rect::from_min_size(pos2(140.0, 20.0), vec2(100.0, 45.0));
        for own in [false, true] {
            let strip = group_footer_rect(bubble, 80.0, own);
            assert!(!strip.intersects(bubble));
            assert_eq!(strip.top(), bubble.bottom() + 3.0);
            assert_eq!(strip.width(), 80.0);
        }
    }

    #[test]
    fn old_messages_show_only_a_clock_in_the_transcript() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "time-only", 1000, false);
            message.content = Content::text("An old message");
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                footer(
                    ui,
                    view,
                    &message,
                    None,
                    false,
                    false,
                    false,
                    &mut Vec::new(),
                );
            });
            let clock = crate::util::clock(message.timestamp);
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        Some(text.galley.text())
                    } else {
                        None
                    }
                })
                .collect();
            assert!(texts.contains(&clock.as_str()), "{texts:?}");
            assert!(!clock.is_empty());
            assert!(!clock.contains('.'));
            output.textures_delta.clear();
        });
    }

    #[test]
    fn the_footer_paints_a_pin_mark_when_the_message_is_pinned() {
        let ctx = egui::Context::default();
        with_still_view(|view| {
            let shapes = |pinned: bool| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer(
                            ui,
                            view,
                            &message,
                            None,
                            false,
                            pinned,
                            false,
                            &mut Vec::new(),
                        );
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(
                shapes(true),
                shapes(false) + 1,
                "a pinned message paints one extra mark"
            );
        });
    }

    #[test]
    fn picture_frames_keep_their_shape_within_the_limit() {
        let landscape = frame_size(&media(Some(1600), Some(1200)), None, 340.0, PICTURE_HEIGHT);
        assert!((landscape.x - 340.0).abs() < 0.01);
        assert!((landscape.y - 255.0).abs() < 0.01);
        let tall = frame_size(&media(Some(600), Some(1200)), None, 340.0, PICTURE_HEIGHT);
        assert!(tall.y > 340.0 && tall.y <= PICTURE_HEIGHT);
        let exact = fit_picture(900.0, 1600.0, PICTURE_WIDTH, PICTURE_HEIGHT);
        assert!((exact.y - PICTURE_HEIGHT).abs() < 0.01);
        assert!(exact.x < PICTURE_WIDTH);
        let unknown = frame_size(&media(None, None), Some((16, 9)), 340.0, PICTURE_HEIGHT);
        assert!(unknown.x > unknown.y);
        let tiny = frame_size(&media(Some(40), Some(40)), None, 340.0, PICTURE_HEIGHT);
        assert!(tiny.x >= 120.0);
    }

    #[test]
    fn the_footer_reserves_a_slot_only_when_the_message_is_starred() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut clock = 0.0;
        let mut incoming = 0.0;
        let mut starred = 0.0;
        let mut own = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                let from_them = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                let from_me = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, true);
                clock = clock_width(ui, crate::i18n::Locale::English, &from_them);
                incoming = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &from_them,
                    None,
                    false,
                    false,
                    false,
                );
                starred = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &from_them,
                    None,
                    true,
                    false,
                    false,
                );
                own = footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &from_me,
                    None,
                    false,
                    false,
                    false,
                );
            },
        );
        output.textures_delta.clear();
        // Measured against the clock the reader's own format produces, not a
        // number that only holds on a 24-hour one: the same footer is a third
        // wider where the system shows "12:00 AM".
        assert!(
            (incoming - clock).abs() < 0.01,
            "a plain incoming footer is just the clock, {incoming} vs {clock}"
        );
        assert!(
            (starred - clock - FOOTER_MARK_SLOT).abs() < 0.5,
            "a star adds one mark slot, {starred} vs {clock}"
        );
        assert!(
            (own - incoming - 19.0).abs() < 0.5,
            "our own messages add the delivery ticks, {own} vs {incoming}"
        );
    }

    #[test]
    fn long_bubble_collapse_keyboard_and_hidden_phone_focus_in_full_chat() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        crate::demo::populate(&mut app);
        crate::demo::apply_flags(&mut app, Some("collapse"));
        let chat = app.open_chat.clone().unwrap();
        let text = (1..=34)
            .map(|row| match row {
                1 => "+358 50 123 4567".to_owned(),
                30 => "+358 40 987 6543".to_owned(),
                _ => format!("Line {row}"),
            })
            .collect::<Vec<_>>()
            .join("\n");
        app.conversations.get_mut(&chat).unwrap().messages[0].content = Content::text(text);
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let frame = |app: &mut App, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1180.0, 1200.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.background_frame(ui.ctx());
                    app.frame_ui(ui);
                },
            );
            output.textures_delta.clear();
        };
        for _ in 0..4 {
            frame(&mut app, vec![]);
        }
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]
        };
        let phones = || {
            focus::stops(&ctx)
                .iter()
                .filter(|(stop, _)| matches!(stop, Stop::PhoneLink(_)))
                .count()
        };
        assert_eq!(phones(), 1, "collapsed hidden number is not a focus target");
        for _ in 0..100 {
            if focus::stops(&ctx).iter().any(|(stop, id)| {
                matches!(stop, Stop::BodyToggle(_)) && ctx.memory(|memory| memory.has_focus(*id))
            }) {
                break;
            }
            frame(&mut app, key(Key::Tab));
        }
        assert!(
            focus::stops(&ctx)
                .iter()
                .any(|(stop, id)| matches!(stop, Stop::BodyToggle(_))
                    && ctx.memory(|memory| memory.has_focus(*id))),
            "Tab reaches Show more"
        );
        frame(&mut app, key(Key::Space));
        frame(&mut app, vec![]);
        assert_eq!(phones(), 2, "expansion exposes the hidden number");
        frame(&mut app, key(Key::Space));
        frame(&mut app, vec![]);
        assert_eq!(
            phones(),
            1,
            "Show less works by keyboard and hides the link again"
        );
    }

    #[test]
    fn long_bubble_collapse_pointer_copy_keeps_successor_transcript_boundary() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let text = (1..=34)
                .map(|row| format!("Line {row} plain words"))
                .collect::<Vec<_>>()
                .join("\n");
            let mut first =
                crate::archive::tests::message("1@s.whatsapp.net", "first-copy", 0, false);
            first.content = Content::text(&text);
            let mut next =
                crate::archive::tests::message("1@s.whatsapp.net", "next-copy", 60, false);
            next.content = Content::text("Successor text");
            let draw = |events| {
                view.copy_rows.unwrap().lock().unwrap().clear();
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(900.0, 1800.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        rich_body(
                            ui,
                            view,
                            &first,
                            &text,
                            600.0,
                            None,
                            Some(600.0),
                            &mut Vec::new(),
                            true,
                        );
                        rich_body(
                            ui,
                            view,
                            &next,
                            "Successor text",
                            600.0,
                            None,
                            Some(600.0),
                            &mut Vec::new(),
                            true,
                        );
                    },
                )
            };
            for _ in 0..3 {
                let mut out = draw(vec![]);
                out.textures_delta.clear();
            }
            let rect = |id| {
                ctx.data(|data| data.get_temp::<Rect>(bubble_id(&first.chat, id).with("body")))
                    .unwrap()
            };
            let from = rect("first-copy").left_top() + vec2(1.0, 6.0);
            let to = rect("next-copy").right_bottom() - vec2(1.0, 2.0);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for events in [
                vec![egui::Event::PointerMoved(from), button(from, true)],
                vec![egui::Event::PointerMoved(to)],
                vec![button(to, false)],
            ] {
                let mut out = draw(events);
                out.textures_delta.clear();
            }
            let mut out = draw(vec![egui::Event::Copy]);
            let copied = out
                .platform_output
                .commands
                .iter()
                .find_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text.clone()),
                    _ => None,
                })
                .expect("pointer selection produces clipboard text");
            out.textures_delta.clear();
            let rows = view.copy_rows.unwrap().lock().unwrap();
            let refined = crate::transcript::refine(&copied, &rows)
                .expect("cross-message copy retains transcript boundaries");
            assert!(refined.contains("Successor text"));
            assert!(
                refined.contains("Line 34 plain words"),
                "whole collapsed middle/tail content stays available"
            );
        });
    }

    #[test]
    fn collapsed_body_stays_inside_its_allocated_column() {
        for align in [Align::Min, Align::Max] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            with_still_view(|view| {
                let mut message = crate::archive::tests::message(
                    "1@s.whatsapp.net",
                    "long-alignment",
                    0,
                    align == Align::Max,
                );
                let text = (0..34)
                    .map(|_| "A line of text")
                    .collect::<Vec<_>>()
                    .join("\n");
                message.content = Content::text(&text);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(900.0, 2400.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        ui.with_layout(Layout::top_down(align), |ui| {
                            rich_body(
                                ui,
                                view,
                                &message,
                                &text,
                                400.0,
                                None,
                                Some(400.0),
                                &mut Vec::new(),
                                true,
                            );
                            let body = ctx
                                .data(|data| {
                                    data.get_temp::<Rect>(
                                        bubble_id(&view.chat.id, &message.id).with("body"),
                                    )
                                })
                                .unwrap();
                            let column = ui.min_rect();
                            assert!(
                                body.left() >= column.left() - 0.5,
                                "body {body:?} escapes column {column:?}"
                            );
                            assert!(
                                body.right() <= column.right() + 0.5,
                                "body {body:?} escapes column {column:?}"
                            );
                        });
                    },
                );
                output.textures_delta.clear();
            });
        }
    }

    #[test]
    fn long_bubble_collapse_boundary_uses_actual_rendered_rows() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            for (total, folds) in [(24, false), (25, false), (26, true)] {
                let text = (0..total).map(|_| "One row").collect::<Vec<_>>().join("\n");
                let mut message = crate::archive::tests::message(
                    "1@s.whatsapp.net",
                    &format!("boundary-{total}"),
                    0,
                    false,
                );
                message.content = Content::text(&text);
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    rich_body(
                        ui,
                        view,
                        &message,
                        &text,
                        600.0,
                        None,
                        Some(600.0),
                        &mut Vec::new(),
                        true,
                    );
                });
                output.textures_delta.clear();
                let rows = ctx.data(|data| {
                    data.get_temp::<(usize, usize)>(
                        bubble_id(&message.chat, &message.id).with("collapse-rows"),
                    )
                });
                assert_eq!(rows, folds.then_some((25, total)), "{total} laid-out rows");
            }
        });
    }

    /// A pipe table counts one line per row towards the fold: a short
    /// message with a table stays whole, and a long one folds by lines.
    #[test]
    fn a_table_counts_one_line_per_row_towards_the_fold() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let table = (0..10)
                .map(|row| format!("Row {row} | {row} kg | ok"))
                .collect::<Vec<_>>()
                .join("\n");
            for (prose, folds) in [(3, None), (20, Some((25, 31)))] {
                let intro = (0..prose).map(|_| "One row").collect::<Vec<_>>().join("\n");
                let text = format!("{intro}\n\n{table}");
                let mut message = crate::archive::tests::message(
                    "1@s.whatsapp.net",
                    &format!("table-fold-{prose}"),
                    0,
                    false,
                );
                message.content = Content::text(&text);
                if let Some(rows) = view.copy_rows {
                    rows.lock().unwrap().clear();
                }
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    rich_body(
                        ui,
                        view,
                        &message,
                        &text,
                        600.0,
                        None,
                        Some(600.0),
                        &mut Vec::new(),
                        true,
                    );
                });
                output.textures_delta.clear();
                let rows = ctx.data(|data| {
                    data.get_temp::<(usize, usize)>(
                        bubble_id(&message.chat, &message.id).with("collapse-rows"),
                    )
                });
                assert_eq!(rows, folds, "{prose} lines of prose and a table");
                if let Some(rows) = view.copy_rows {
                    let rows = rows.lock().unwrap();
                    assert_eq!(rows[0].body, text, "copy keeps the pipe text");
                }
            }
        });
    }

    /// A link inside a table cell opens on click, like one in prose.
    #[test]
    fn a_link_in_a_table_cell_opens_on_click() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let text = "Step | Owner | Notes\nOrder disks | Ada | see example.org/disks\nMigrate data | Grace | overnight";
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "table-link", 0, false);
            message.content = Content::text(text);
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 900.0));
            let draw = |events: Vec<egui::Event>| {
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        rich_body(
                            ui,
                            view,
                            &message,
                            text,
                            600.0,
                            None,
                            Some(600.0),
                            &mut actions,
                            true,
                        );
                    },
                );
                output.textures_delta.clear();
                actions
            };
            draw(Vec::new());
            let body = ctx
                .data(|data| {
                    data.get_temp::<Rect>(bubble_id(&message.chat, &message.id).with("body"))
                })
                .expect("the body was laid out");
            let mut target = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let style = markup::Style {
                    size: BODY_SIZE,
                    color: view.palette.text,
                    secondary: view.palette.secondary,
                    link: view.palette.link,
                    mention: view.palette.accent,
                };
                let laid = markup::layout_balanced(ui, text, &[], &style, 600.0, true);
                let (range, _) = laid.links[0].clone();
                let rect =
                    crate::bidi::char_bounds_by_row(&laid.galley, range.start, range.end)[0].1;
                target = Some(body.min + rect.center().to_vec2());
            });
            output.textures_delta.clear();
            let at = target.expect("the link is painted");
            draw(vec![egui::Event::PointerMoved(at)]);
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            draw(vec![press(true)]);
            let actions = draw(vec![press(false)]);
            assert!(
                actions.contains(&Action::OpenUrl("https://example.org/disks".into())),
                "{actions:?}"
            );
        });
    }

    /// Links in the columns of a table that scrolls past the body's edge
    /// take clicks only where the body shows them.
    #[test]
    fn links_in_a_scrolling_table_hit_only_inside_the_body() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let text = "Site | Bandwidth | Durability | Redundancy | Availability | Mirror\nexample.org/a | considerable | eleven nines | triple | guaranteed | example.org/b\nexample.org/c | moderate | nine nines | double | contractual | example.org/d";
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "table-hits", 0, false);
            message.content = Content::text(text);
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 900.0));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    rich_body(
                        ui,
                        view,
                        &message,
                        text,
                        300.0,
                        None,
                        None,
                        &mut Vec::new(),
                        true,
                    );
                },
            );
            output.textures_delta.clear();
            let key = bubble_id(&message.chat, &message.id);
            let body = ctx
                .data(|data| data.get_temp::<Rect>(key.with("body")))
                .expect("the body was laid out");
            assert!(
                body.width() <= 300.5,
                "the body stays bubble-wide: {body:?}"
            );
            let hits = ctx
                .data(|data| data.get_temp::<Vec<(Rect, String)>>(key.with("web-link-hits")))
                .unwrap_or_default();
            assert!(
                hits.iter().any(|(_, url)| url.ends_with("example.org/a")),
                "the first column's link is shown: {hits:?}"
            );
            for (rect, url) in &hits {
                assert!(
                    body.expand(0.5).contains_rect(*rect),
                    "{url} takes clicks at {rect:?}, outside the body {body:?}"
                );
            }
        });
    }

    /// A table plans its bubble from its grid, like a fenced code block:
    /// columns spaced apart are wider than the same text as prose.
    #[test]
    fn a_table_plans_its_bubble_from_its_grid_width() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let text = "Name | Note | Qty\nAda | a long note about the disks | 1\nGrace Hopper the admiral | ok | 2";
            let style = markup::Style {
                size: BODY_SIZE,
                color: Color32::WHITE,
                secondary: Color32::GRAY,
                link: Color32::LIGHT_BLUE,
                mention: Color32::WHITE,
            };
            let grid = markup::layout_balanced(ui, text, &[], &style, 560.0, true)
                .galley
                .size()
                .x;
            let width = natural_body_width(ui, text, &[], &style, 560.0, true);
            assert!(
                width + 0.5 >= grid,
                "planned {width} for a grid {grid} wide"
            );
            assert!(width <= 560.0);
            let laid = markup::layout_balanced(ui, text, &[], &style, width, true);
            assert!(!laid.has_scrolling_table());
            assert!(laid.galley.size().x <= width + 0.5);
            // A table wider than the cap plans the cap.
            let wide = "Throughput | Bandwidth | Durability | Redundancy | Availability | Encryption\nexcellent | considerable | eleven nines | triple | guaranteed | everywhere\nreasonable | moderate | nine nines | double | contractual | at rest";
            let width = natural_body_width(ui, wide, &[], &style, 300.0, true);
            assert!((299.5..=300.0).contains(&width), "{width}");
        });
        output.textures_delta.clear();
    }

    #[test]
    fn long_bubble_collapse_toggles_resizes_and_keeps_the_full_transcript() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "long-body", 0, false);
            let text = (1..=34)
                .map(|row| {
                    if row == 12 {
                        String::new()
                    } else {
                        format!("Line {row}: a readable message with several words.")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            message.content = Content::text(&text);
            let draw = |width: f32, events: Vec<egui::Event>| {
                if let Some(rows) = view.copy_rows {
                    rows.lock().unwrap().clear();
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(900.0, 2400.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut actions = Vec::new();
                        rich_body(
                            ui,
                            view,
                            &message,
                            &text,
                            width,
                            Some(40.0),
                            Some(width),
                            &mut actions,
                            true,
                        );
                        assert!(
                            actions.is_empty(),
                            "a collapse control cannot send or open anything"
                        );
                    },
                );
                output.textures_delta.clear();
                ctx.data(|data| {
                    data.get_temp::<(usize, usize)>(
                        bubble_id(&message.chat, &message.id).with("collapse-rows"),
                    )
                })
                .unwrap()
            };
            assert_eq!(draw(600.0, vec![]), (25, 34));
            assert_eq!(view.copy_rows.unwrap().lock().unwrap()[0].body, text);
            let click = |at: egui::Pos2, pressed| {
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            };
            let toggle = || {
                ctx.data(|data| {
                    data.get_temp::<Rect>(
                        bubble_id(&message.chat, &message.id).with("collapse-toggle"),
                    )
                })
                .unwrap()
                .center()
            };
            let at = toggle();
            draw(600.0, click(at, true));
            draw(600.0, click(at, false));
            assert_eq!(draw(600.0, vec![]), (34, 34));
            let at = toggle();
            draw(600.0, click(at, true));
            draw(600.0, click(at, false));
            assert_eq!(draw(600.0, vec![]), (25, 34));
            let narrow = draw(180.0, vec![]);
            assert_eq!(narrow.0, 25);
            assert!(
                narrow.1 > 34,
                "hidden count follows rendered rows after resize"
            );
            assert_eq!(view.copy_rows.unwrap().lock().unwrap()[0].body, text);
            assert_eq!(message.content, Content::text(&text));
        });
    }

    /// A collapsed long message lays out only a prefix, but copying it (alone
    /// or across messages) must return the whole message (#609 review finding).
    #[test]
    fn copying_a_collapsed_long_message_returns_the_full_text() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let long = (0..2000)
                .map(|index| format!("line {index}"))
                .collect::<Vec<_>>()
                .join("\n");
            let mut first = crate::archive::tests::message("1@s.whatsapp.net", "huge", 0, false);
            first.content = Content::text(&long);
            let mut second = crate::archive::tests::message("1@s.whatsapp.net", "after", 1, false);
            second.content = Content::text("the next message");
            if let Some(rows) = view.copy_rows {
                rows.lock().unwrap().clear();
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 2400.0))),
                    ..Default::default()
                },
                |ui| {
                    let mut actions = Vec::new();
                    for (message, text) in [(&first, long.as_str()), (&second, "the next message")]
                    {
                        rich_body(
                            ui,
                            view,
                            message,
                            text,
                            600.0,
                            Some(40.0),
                            Some(600.0),
                            &mut actions,
                            true,
                        );
                    }
                },
            );
            output.textures_delta.clear();
            let rows = view.copy_rows.unwrap().lock().unwrap().clone();
            assert_eq!(rows.len(), 2);
            let shown = |row: &crate::transcript::Row| {
                row.broken.clone().unwrap_or_else(|| row.body.clone())
            };
            // Selecting the whole shown part of the long message alone.
            let copied = shown(&rows[0]);
            let refined = crate::transcript::refine(&copied, &rows[..1]).unwrap_or(copied);
            assert_eq!(refined, markup::plain(&long, &[]), "single message copy");
            // A drag from the long message into the next one.
            let spanning = format!("{}\n{}", shown(&rows[0]), shown(&rows[1]));
            let annotated = crate::transcript::annotate(&spanning, &rows).expect("two messages");
            assert!(
                annotated.contains("line 1999"),
                "the left-out lines are copied: {}",
                &annotated[annotated.len().saturating_sub(200)..]
            );
            assert!(annotated.ends_with("the next message"));
        });
    }

    #[test]
    fn context_menu_ctrl_e_edits_the_menu_message() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let now = crate::util::now();
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "own-menu-target", 0, true);
            message.timestamp = now - 10;
            let view = View { now, ..*view };
            let mut actions = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 1400.0))),
                    events: vec![egui::Event::Key {
                        key: Key::E,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    }],
                    ..Default::default()
                },
                |ui| context_menu(ui, &view, &message, MenuOrigin::Chat, &mut actions),
            );
            output.textures_delta.clear();
            assert_eq!(actions, [Action::Edit("own-menu-target".into())]);
        });
    }

    #[test]
    fn context_menu_edit_follows_the_bridge_network_window() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let now = crate::util::now();
            let mut message =
                crate::archive::tests::message("1@s.whatsapp.net", "own-old", 0, true);
            // Two hours old: past WhatsApp's 15 minutes, inside Signal's 24.
            message.timestamp = now - 2 * 3600;
            for (network, expected) in [
                (Some("Signal"), Some(Action::Edit("own-old".into()))),
                (Some("WhatsApp"), None),
                (Some("iMessage"), None),
                (None, None),
            ] {
                let mut chat = view.chat.clone();
                chat.backend_network = network.map(str::to_string);
                let view = View {
                    chat: &chat,
                    now,
                    ..*view
                };
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 1400.0),
                        )),
                        events: vec![egui::Event::Key {
                            key: Key::E,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::COMMAND,
                        }],
                        ..Default::default()
                    },
                    |ui| context_menu(ui, &view, &message, MenuOrigin::Chat, &mut actions),
                );
                output.textures_delta.clear();
                assert_eq!(
                    actions.first().cloned(),
                    expected,
                    "network {network:?}: edit offered only inside its window"
                );
            }
        });
    }

    #[test]
    fn transcript_controls_join_production_main_chat_tab_order() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "voice", 0, true);
            let text = "Transcript line\n".repeat(9);
            let id = egui::Id::new((
                "local-transcript-expanded",
                view.transcription_account,
                &view.chat.id,
                &message.id,
                &text,
            ));
            let worker = crate::transcribe_worker::Worker::stub([(
                (
                    view.transcription_account.to_owned(),
                    view.chat.id.clone(),
                    message.id.clone(),
                ),
                crate::transcribe_worker::Status::Ready(text.clone()),
            )]);
            let view = View {
                transcriber: Some(&worker),
                ..*view
            };
            let mut actions = Vec::new();
            let mut copied = false;
            for (frame, key) in [
                None,
                Some(Key::Tab),
                Some(Key::Enter),
                None,
                Some(Key::Tab),
                Some(Key::Enter),
                Some(Key::Tab),
                Some(Key::Enter),
            ]
            .into_iter()
            .enumerate()
            {
                let events = key
                    .into_iter()
                    .flat_map(|key| {
                        [true, false].map(move |pressed| egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        })
                    })
                    .collect();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(500.0, 500.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        super::super::focus::begin(&ctx, true);
                        voice_transcript(
                            ui,
                            &view,
                            &message,
                            std::path::Path::new("unused.ogg"),
                            &mut actions,
                        );
                        super::super::focus::finish(&ctx, true);
                    },
                );
                copied|=output.platform_output.commands.iter().any(|command|matches!(command,egui::OutputCommand::CopyText(value) if value==&text));
                if frame == 3 {
                    assert_eq!(ctx.data(|data| data.get_temp::<bool>(id)), Some(true));
                }
                output.textures_delta.clear();
            }
            assert!(copied);
            assert!(actions.iter().any(|action| matches!(
                action,
                Action::ShowDialog(Dialog::TranscriptionLanguage { .. })
            )));
        });
    }

    #[test]
    fn ready_transcript_is_quoted_and_left_aligned_in_an_outgoing_layout() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "voice", 0, true);
            let worker = crate::transcribe_worker::Worker::stub([((view.transcription_account.to_owned(), view.chat.id.clone(), message.id.clone()), crate::transcribe_worker::Status::Ready("A long first line that wraps into a shorter second line to verify left alignment.".into()))]);
            let view = View {
                transcriber: Some(&worker),
                ..*view
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(230.0, 200.0))),
                    ..Default::default()
                },
                |ui| {
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        voice_transcript(
                            ui,
                            &view,
                            &message,
                            std::path::Path::new("unused.ogg"),
                            &mut Vec::new(),
                        )
                    });
                },
            );
            let texts: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        Some(text)
                    } else {
                        None
                    }
                })
                .collect();
            let text = texts
                .iter()
                .find(|text| text.galley.text().starts_with('"'))
                .expect("quoted transcript");
            assert!(text.galley.text().ends_with('"'));
            assert!(text.galley.rows.len() > 1);
            let first_x = text.galley.rows[0].pos.x;
            assert!(
                text.galley
                    .rows
                    .iter()
                    .all(|row| (row.pos.x - first_x).abs() < 0.1)
            );
            output.textures_delta.clear();
        });
    }

    #[test]
    fn hidden_placeholder_has_no_permanent_text_label() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "hidden", 0, false);
            let hidden = HashSet::from([message.id.clone()]);
            let view = View {
                hidden: Some(&hidden),
                ..*view
            };
            let mut row = Rect::NOTHING;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                row = bubble_frame(
                    ui,
                    &view,
                    &message,
                    None,
                    false,
                    false,
                    400.0,
                    &mut Vec::new(),
                )
                .rect;
            });
            fn labels(shape: &egui::Shape, texts: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(text) => texts.push(text.galley.text().into()),
                    egui::Shape::Vec(parts) => {
                        for part in parts {
                            labels(part, texts);
                        }
                    }
                    _ => {}
                }
            }
            let mut texts = Vec::new();
            for shape in &output.shapes {
                labels(&shape.shape, &mut texts);
            }
            assert!(texts.iter().any(|text| text == "···"));
            assert!(
                !texts
                    .iter()
                    .any(|text| text.contains("Message hidden") || text == "Unhide")
            );
            output.textures_delta.clear();
            assert_eq!(row.height(), 32.0);
        });
    }

    #[test]
    fn overlap_cover_stays_in_bottom_padding_for_both_skins() {
        let message = crate::archive::tests::message("1@s.whatsapp.net", "padding", 0, false);
        for style in [theme::BubbleStyle::WhatsApp, theme::BubbleStyle::Messages] {
            let mut palette = theme::Palette::dark();
            palette.bubbles = style;
            assert!(
                f32::from(bubble_margin(&palette, &message, false).bottom) >= STREAK_COVER_INSET
            );
        }
    }

    fn hidden_restore_announcements(tree: &egui::accesskit::TreeUpdate) -> Vec<&str> {
        tree.nodes
            .iter()
            .flat_map(|(_, node)| [node.label(), node.value()])
            .flatten()
            .filter(|text| *text == "Show message" || *text == "···")
            .collect()
    }

    fn has_one_named_restore_button(tree: &egui::accesskit::TreeUpdate) -> bool {
        hidden_restore_announcements(tree) == ["Show message"]
            && tree
                .nodes
                .iter()
                .filter(|(_, node)| {
                    node.role() == egui::accesskit::Role::Button
                        && node.label() == Some("Show message")
                })
                .count()
                == 1
    }

    #[test]
    fn restore_check_rejects_static_text_in_place_of_named_button() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            // A clickable but unnamed target plus a separately exposed hint
            // must not stand in for the named restore button.
            ui.allocate_exact_size(vec2(160.0, 32.0), Sense::click());
            widgets::line(
                ui,
                "Show message",
                theme::regular(12.0),
                Color32::WHITE,
                200.0,
                1,
            )
            .paint(ui, pos2(20.0, 50.0), Color32::WHITE);
        });
        let tree = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accessibility tree");
        assert_eq!(hidden_restore_announcements(tree), ["Show message"]);
        assert!(!has_one_named_restore_button(tree));
        output.textures_delta.clear();
    }

    #[test]
    fn restore_announcement_check_detects_decorative_static_text() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.button("Show message").widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Show message")
            });
            let line = widgets::line(
                ui,
                "Show message",
                theme::regular(12.0),
                Color32::WHITE,
                200.0,
                1,
            );
            // Negative control: reproduce the old extra static-text node.
            line.paint(ui, pos2(20.0, 50.0), Color32::WHITE);
        });
        let tree = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accessibility tree");
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.value() == Some("Show message"))
        );
        assert_eq!(
            hidden_restore_announcements(tree),
            ["Show message", "Show message"]
        );
        assert!(!has_one_named_restore_button(tree));
        output.textures_delta.clear();
    }

    #[test]
    fn focused_hidden_hint_stays_inside_narrow_incoming_and_outgoing_rows() {
        for own in [false, true] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            crate::theme::install(&ctx);
            with_still_view(|view| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "hidden", 0, own);
                let hidden = HashSet::from([message.id.clone()]);
                let view = View {
                    hidden: Some(&hidden),
                    ..*view
                };
                let mut final_hint_count = 0;
                for _ in 0..3 {
                    let mut row = Rect::NOTHING;
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(190.0, 100.0),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            ui.with_layout(
                                if own {
                                    egui::Layout::right_to_left(egui::Align::TOP)
                                } else {
                                    egui::Layout::left_to_right(egui::Align::TOP)
                                },
                                |ui| {
                                    let response = bubble_frame(
                                        ui,
                                        &view,
                                        &message,
                                        None,
                                        false,
                                        false,
                                        160.0,
                                        &mut Vec::new(),
                                    );
                                    row = response.rect;
                                    response.request_focus();
                                },
                            );
                        },
                    );
                    fn hints(shape: &egui::Shape, rects: &mut Vec<Rect>) {
                        match shape {
                            egui::Shape::Text(text) if text.galley.text() == "Show message" => {
                                assert!(!text.galley.elided, "focused hint must not be truncated");
                                let painted: String = text
                                    .galley
                                    .rows
                                    .iter()
                                    .flat_map(|row| row.glyphs.iter().map(|glyph| glyph.chr))
                                    .collect();
                                assert_eq!(painted, "Show message");
                                rects.push(Rect::from_min_size(text.pos, text.galley.size()))
                            }
                            egui::Shape::Vec(parts) => {
                                for part in parts {
                                    hints(part, rects);
                                }
                            }
                            _ => {}
                        }
                    }
                    let mut rects = Vec::new();
                    for shape in &output.shapes {
                        hints(&shape.shape, &mut rects);
                    }
                    final_hint_count = rects.len();
                    if ctx.memory(|memory| memory.focused()).is_some() && !rects.is_empty() {
                        assert!(rects.iter().all(|hint| row.contains_rect(*hint)));
                    }
                    let tree = output
                        .platform_output
                        .accesskit_update
                        .as_ref()
                        .expect("accessibility tree");
                    assert!(
                        has_one_named_restore_button(tree),
                        "one named Button and no separately announced hint are required"
                    );
                    output.textures_delta.clear();
                }
                // The focus frame must paint the readable hint, not suppress it.
                assert_eq!(final_hint_count, 1);
                assert!(view.keyboard_navigation.get());
            });
        }
    }

    #[test]
    fn hidden_message_unhide_joins_the_custom_tab_cycle() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "hidden", 0, false);
            let hidden = HashSet::from([message.id.clone()]);
            let view = View {
                hidden: Some(&hidden),
                ..*view
            };
            let mut actions = Vec::new();
            let mut draw = |events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        focus::begin(ui.ctx(), true);
                        let start = ui.button("Start").tab_stop(Stop::Composer);
                        if ui.ctx().memory(|memory| memory.focused()).is_none() {
                            start.request_focus();
                        }
                        bubble_frame(ui, &view, &message, None, false, false, 400.0, &mut actions);
                        focus::finish(ui.ctx(), true);
                    },
                );
                output.textures_delta.clear();
            };
            draw(vec![]);
            let key = |key, pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            draw(vec![key(Key::Tab, true)]);
            draw(vec![key(Key::Tab, false), key(Key::Enter, true)]);
            draw(vec![key(Key::Enter, false)]);
            assert!(actions.contains(&Action::SetMessageHidden {
                chat: message.chat.clone(),
                message: message.id.clone(),
                hidden: false,
            }));
        });
    }

    #[test]
    fn offscreen_unhide_focus_reveals_the_placeholder() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "hidden", 0, false);
            let hidden = HashSet::from([message.id.clone()]);
            let view = View {
                hidden: Some(&hidden),
                ..*view
            };
            let mut actions = Vec::new();
            let mut draw = |events| {
                let mut row = Rect::NOTHING;
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 240.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        // Mirror the app's keyboard-focus tracking before
                        // the custom Tab handler consumes the key event.
                        super::super::track_keyboard_focus(ui.ctx());
                        focus::begin(ui.ctx(), true);
                        let start = ui.button("Start").tab_stop(Stop::Composer);
                        if ui.ctx().memory(|memory| memory.focused()).is_none() {
                            start.request_focus();
                        }
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add_space(800.0);
                            row = bubble_frame(
                                ui,
                                &view,
                                &message,
                                None,
                                false,
                                false,
                                400.0,
                                &mut actions,
                            )
                            .rect;
                            ui.add_space(100.0);
                        });
                        focus::finish(ui.ctx(), true);
                    },
                );
                output.textures_delta.clear();
                row
            };
            let initial = draw(vec![]);
            let stop = Stop::Unhide(bubble_id(&view.chat.id, &message.id).value());
            let id = focus::control(&ctx, stop).expect("registered hidden-message control");
            assert!(initial.top() > 240.0);
            draw(vec![egui::Event::Key {
                key: Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            let revealed = draw(vec![]);
            assert_eq!(ctx.memory(|memory| memory.focused()), Some(id));
            // read_response exposes the previous pass here. Inspect the
            // rectangle returned by this frame's actual placeholder layout.
            assert!(revealed.top() >= 0.0, "{revealed:?}");
            assert!(revealed.bottom() <= 240.0, "{revealed:?}");
            assert!(view.keyboard_navigation.get());
        });
    }

    #[test]
    fn edit_preview_is_local_exact_own_text_and_keeps_the_original() {
        let mut original = crate::archive::tests::message("1@s.whatsapp.net", "own-edit", 0, true);
        original.content = Content::text("stored original");
        let display = edited_preview(&original, Some("own-edit"), Some("**new** text")).unwrap();
        assert!(
            matches!(&display.content, Content::Text {text,..} if text.contains("new") && !text.contains("**"))
        );
        assert!(matches!(&original.content, Content::Text {text,..} if text == "stored original"));
        assert!(edited_preview(&original, None, Some("changed")).is_none());
        assert!(edited_preview(&original, Some("other"), Some("changed")).is_none());
        original.from_me = false;
        assert!(edited_preview(&original, Some("own-edit"), Some("changed")).is_none());
    }

    #[test]
    fn the_edited_message_bubble_keeps_an_accent_outline() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message = crate::archive::tests::message("1@s.whatsapp.net", "own-edit", 0, true);
            for (editing, expected) in [(Some("own-edit"), true), (None, false)] {
                let view = View { editing, ..*view };
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 1400.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        bubble_frame(ui, &view, &message, None, false, false, 400.0, &mut actions);
                    },
                );
                output.textures_delta.clear();
                let marked = ctx.data(|data| {
                    data.get_temp::<bool>(
                        bubble_id(&view.chat.id, &message.id).with("being-edited"),
                    )
                });
                assert_eq!(marked, Some(expected), "editing {editing:?}: outline flag");
                fn has_tag(shape: &egui::Shape) -> bool {
                    match shape {
                        egui::Shape::Text(text) => text.galley.text() == "EDITING · NOT SENT",
                        egui::Shape::Vec(parts) => parts.iter().any(has_tag),
                        _ => false,
                    }
                }
                assert_eq!(
                    output.shapes.iter().any(|shape| has_tag(&shape.shape)),
                    expected,
                    "the visible EDITING tag belongs only to the target"
                );
            }
        });
    }

    #[test]
    fn context_dock_entry_clicks_open_the_exact_message() {
        with_still_view(|view| {
            let message =
                crate::archive::tests::message("1@s.whatsapp.net", "older-menu-target", 0, false);
            // The Reactions entry is gone (the quick six react from the hover bar and
            // the grid); its chord still acts on this menu's message, below.
            for (label, templates) in [("Quick Replies", true)] {
                let ctx = egui::Context::default();
                crate::theme::install(&ctx);
                let mut actions = Vec::new();
                let mut draw = |events| {
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(600.0, 1400.0),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ui| context_menu(ui, view, &message, MenuOrigin::Chat, &mut actions),
                    );
                    output.textures_delta.clear();
                    output
                };
                let output = draw(vec![]);
                fn find(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
                    match shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.size() / 2.0)
                        }
                        egui::Shape::Vec(parts) => parts.iter().find_map(|p| find(p, label)),
                        _ => None,
                    }
                }
                let at = output
                    .shapes
                    .iter()
                    .find_map(|s| find(&s.shape, label))
                    .expect("context entry label drawn");
                for pressed in [true, false] {
                    draw(vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]);
                }
                assert!(actions.iter().any(|a|matches!(a,Action::OpenMessageKeyMenu{message,templates:chosen,..}if message=="older-menu-target"&&*chosen==templates)));
            }
        });
    }
    #[test]
    fn context_dock_entries_consume_their_chords_on_the_exact_message() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message =
                crate::archive::tests::message("1@s.whatsapp.net", "older-menu-target", 0, false);
            for (key, templates) in [(Key::T, false), (Key::Y, true)] {
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 1400.0),
                        )),
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::COMMAND,
                        }],
                        ..Default::default()
                    },
                    |ui| context_menu(ui, view, &message, MenuOrigin::Chat, &mut actions),
                );
                output.textures_delta.clear();
                assert!(actions.iter().any(|a|matches!(a,Action::OpenMessageKeyMenu{message,templates:chosen,..}if message=="older-menu-target"&&*chosen==templates)));
            }
        });
    }
    #[test]
    fn context_menu_shortcut_targets_the_menu_message_not_the_latest() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let message =
                crate::archive::tests::message("1@s.whatsapp.net", "older-menu-target", 0, false);
            for (key, alt) in [
                (Key::R, false),
                (Key::S, true),
                (Key::L, false),
                (Key::P, true),
            ] {
                let modifiers = Modifiers {
                    command: true,
                    alt,
                    ..Modifiers::NONE
                };
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(600.0, 1400.0),
                        )),
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        }],
                        ..Default::default()
                    },
                    |ui| context_menu(ui, view, &message, MenuOrigin::Chat, &mut actions),
                );
                output.textures_delta.clear();
                if key == Key::P {
                    assert!(!message_pins_supported());
                    assert!(
                        !actions
                            .iter()
                            .any(|action| matches!(action, Action::SetMessagePinned { .. })),
                        "unsupported pin chord must not dispatch"
                    );
                    continue;
                }
                assert!(
                    actions.iter().any(|action| match action {
                        Action::Reply(id) => key == Key::R && id == "older-menu-target",
                        Action::SetStar { message, .. } =>
                            key == Key::S && message == "older-menu-target",
                        Action::SetMessagePinned { message, .. } =>
                            key == Key::P && message == "older-menu-target",
                        Action::ShowDialog(Dialog::Forward { messages, .. }) =>
                            key == Key::L && messages == &["older-menu-target"],
                        _ => false,
                    }),
                    "{key:?}: menu shortcut must retain its message target"
                );
            }
        });
    }

    /// A link whose preview fetch failed paints no card at all: no
    /// unavailable row, no retry button, no reserved space.
    #[test]
    fn a_failed_local_preview_paints_no_row() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let worker = crate::preview_worker::Worker::new();
        worker.seed_failure("test", "https://example.com/page");
        with_still_view_and(
            |view| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        let drawn = local_link_previews(
                            ui,
                            view,
                            &message,
                            "see https://example.com/page",
                            None,
                            300.0,
                            &mut actions,
                        );
                        assert!(!drawn, "a failed preview reserves no space");
                    },
                );
                output.textures_delta.clear();
                assert!(actions.is_empty());
            },
            Some(&worker),
            true,
        );
    }

    #[test]
    fn visible_album_tiles_start_each_eligible_member_automatically() {
        with_still_view(|view| {
            for auto_download in [false, true] {
                let view = &View {
                    auto_download,
                    ..*view
                };
                let ctx = egui::Context::default();
                crate::theme::install(&ctx);
                let mut messages: Vec<_> = (0..2)
                    .map(|index| {
                        let mut m =
                            crate::archive::tests::message("album-chat", "pending", 0, false);
                        m.id = format!("album-auto-{index}");
                        m.content = Content::Image {
                            caption: None,
                            motion: None,
                            media: Media {
                                album: Some("album".into()),
                                mime: "image/jpeg".into(),
                                size: 1000,
                                width: Some(100),
                                height: Some(100),
                                path: None,
                                state: MediaState::Idle,
                            },
                        };
                        m
                    })
                    .collect();
                // Include our own synced image: incoming-only prefetch does not cover it.
                messages[1].from_me = true;
                for state in [
                    MediaState::Downloading,
                    MediaState::Failed("do not retry".into()),
                ] {
                    let mut excluded = messages[0].clone();
                    excluded.content.media_mut().unwrap().state = state;
                    messages.push(excluded);
                }
                let mut oversized = messages[0].clone();
                oversized.content.media_mut().unwrap().size = u64::MAX;
                messages.push(oversized);
                let mut cached = messages[0].clone();
                cached.content.media_mut().unwrap().path = Some(PathBuf::from("cached.jpg"));
                messages.push(cached);
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    for (index, message) in messages.iter().enumerate() {
                        album_tile(
                            ui,
                            view,
                            message,
                            vec2(100.0, 100.0),
                            0,
                            index,
                            &mut actions,
                        );
                    }
                });
                output.textures_delta.clear();
                let ids: Vec<_> = actions
                    .iter()
                    .filter_map(|action| match action {
                        Action::Download {
                            manual: false,
                            card: None,
                            message,
                            ..
                        } => Some(message.as_str()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    ids,
                    if auto_download {
                        vec!["album-auto-0", "album-auto-1"]
                    } else {
                        vec![]
                    }
                );
            }
        });
    }

    #[test]
    fn several_local_previews_offer_preferences_once() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let worker = crate::preview_worker::Worker::new();
        for url in ["https://example.com/one", "https://example.com/two"] {
            worker.seed_fixture(
                "test",
                url,
                crate::link_preview::Preview {
                    title: Some("Synthetic preview".into()),
                    description: None,
                    image: None,
                    no_store: false,
                },
            );
        }
        with_still_view_and(
            |view| {
                let message =
                    crate::archive::tests::message("1@s.whatsapp.net", "previews", 0, false);
                let mut actions = Vec::new();
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    assert!(local_link_previews(
                        ui,
                        view,
                        &message,
                        "https://example.com/one https://example.com/two",
                        None,
                        300.0,
                        &mut actions
                    ));
                });
                fn count(shape: &egui::Shape, label: &str) -> usize {
                    match shape {
                        egui::Shape::Text(text) => usize::from(text.galley.text() == label),
                        egui::Shape::Vec(parts) => {
                            parts.iter().map(|part| count(part, label)).sum()
                        }
                        _ => 0,
                    }
                }
                let label = crate::i18n::gettext(
                    view.locale,
                    "Automatic previews in Preferences > Privacy",
                );
                assert_eq!(
                    output
                        .shapes
                        .iter()
                        .map(|shape| count(&shape.shape, &label))
                        .sum::<usize>(),
                    1
                );
                assert!(actions.is_empty(), "painting cached cards must not fetch");
                output.textures_delta.clear();
            },
            Some(&worker),
            true,
        );
    }

    /// Runs `check` with a still view of one plain chat, as a footer test
    /// needs one to paint into.
    #[test]
    fn measured_reaction_row_matches_real_chip_rects() {
        with_still_view(|view| {
            for count in [1, 2, 6] {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let mut message =
                    crate::archive::tests::message(&view.chat.id, "chip-widths", 0, false);
                for emoji in ["👍", "❤️", "😂", "😮", "🙏", "👀"].into_iter().take(count)
                {
                    message.reactions.push(crate::model::Reaction {
                        sender: "fixture".into(),
                        from_me: false,
                        emoji: emoji.into(),
                    });
                }
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 400.))),
                        ..Default::default()
                    },
                    |ui| {
                        let expected = reaction_row_width(ui, view, &message);
                        ui.horizontal(|ui| reactions(ui, view, &message, None, &mut Vec::new()));
                        let rects: Vec<_> = message
                            .reactions
                            .iter()
                            .map(|reaction| {
                                ui.ctx()
                                    .data(|d| {
                                        d.get_temp::<Rect>(
                                            bubble_id(&message.chat, &message.id)
                                                .with(("reaction", &reaction.emoji)),
                                        )
                                    })
                                    .unwrap()
                            })
                            .collect();
                        let actual = rects.last().unwrap().right() - rects.first().unwrap().left();
                        assert!(
                            (actual - expected).abs() < 0.1,
                            "{count} chips: {actual} != {expected}"
                        );
                    },
                );
                output.textures_delta.clear();
            }
        });
    }

    #[test]
    fn attached_reaction_chip_tucks_into_grown_padding_in_both_directions() {
        with_still_view(|view| {
            for own in [false, true] {
                let ctx = egui::Context::default();
                theme::install(&ctx);
                let mut message = crate::archive::tests::message(&view.chat.id, "overlay", 0, own);
                message.content =
                    Content::text("Mutta jääkiekkoässä Late Lauri Latukka on veteraani.");
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))),
                    ..Default::default()
                };
                let mut bodies = Vec::new();
                let mut chips = Vec::new();
                for reacted in [false, true] {
                    let mut message = message.clone();
                    if reacted {
                        message.reactions.push(crate::model::Reaction {
                            sender: "someone".into(),
                            from_me: false,
                            emoji: "❤️".into(),
                        });
                    }
                    let mut output = ctx.run_ui(input.clone(), |ui| {
                        let body = bubble(
                            ui,
                            view,
                            &message,
                            None,
                            RunPlace {
                                sender_hue: None,
                                show_timestamp: true,
                                show_sender: false,
                                show_avatar: false,
                                tailed: true,
                                overlap_previous: None,
                            },
                            &mut Vec::new(),
                        )
                        .unwrap();
                        bodies.push(body.rect);
                        if reacted {
                            chips.push(
                                ui.ctx()
                                    .data(|d| {
                                        d.get_temp::<Rect>(
                                            bubble_id(&message.chat, &message.id)
                                                .with(("reaction", "❤️")),
                                        )
                                    })
                                    .unwrap(),
                            );
                        }
                    });
                    output.textures_delta.clear();
                }
                let (plain, reacted) = (bodies[0], bodies[1]);
                let chip = chips[0];
                assert!(
                    (reacted.height() - plain.height() - GIVEN_REACTION_TUCK).abs() < 0.5,
                    "a reacted bubble grows exactly the padding its chip tucks into: {plain:?} -> {reacted:?}"
                );
                assert!(
                    (chip.top() - plain.bottom()).abs() < 2.0,
                    "the chip crosses the edge only into the grown padding, never over content: {chip:?} vs plain {plain:?}"
                );
                assert!(chip.bottom() > reacted.bottom());
                let inset = reacted.right() - chip.right();
                assert!(
                    (4.0..=12.0).contains(&inset),
                    "the chip sits a little inside the bubble's right border (#613), independent of direction: inset {inset} for {chip:?} {reacted:?}"
                );
            }
        });
    }

    /// #527: a received message's footer shares the reaction row when the
    /// row leaves it room left of the chips, and wraps below when it does not.
    #[test]
    fn footer_shares_the_reaction_row_only_with_room() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let place = RunPlace {
                sender_hue: None,
                show_timestamp: true,
                show_sender: false,
                show_avatar: false,
                tailed: true,
                overlap_previous: None,
            };
            let mut message = crate::archive::tests::message(&view.chat.id, "beside", 0, false);
            message.content = Content::text(
                "Mutta jääkiekkoässä Late Lauri Latukka on veteraani, katsokaa vain.",
            );
            message.reactions.push(crate::model::Reaction {
                sender: "someone".into(),
                from_me: false,
                emoji: "❤️".into(),
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    bubble(ui, view, &message, None, place, &mut Vec::new()).unwrap();
                },
            );
            output.textures_delta.clear();
            let footer = ctx
                .data(|d| d.get_temp::<Rect>(footer_id(&message.chat, &message.id)))
                .unwrap();
            let chip = ctx
                .data(|d| {
                    d.get_temp::<Rect>(
                        bubble_id(&message.chat, &message.id).with(("reaction", "❤️")),
                    )
                })
                .unwrap();
            assert!(
                footer.right() + REACTION_FOOTER_GAP <= chip.left() + 0.5,
                "room: the footer shares the row left of the chips: {footer:?} vs {chip:?}"
            );
            assert!(
                (footer.center().y - chip.center().y).abs() < 2.0,
                "room: same row: {footer:?} vs {chip:?}"
            );

            let mut crowded = crate::archive::tests::message(&view.chat.id, "crowded", 0, false);
            crowded.content = Content::text("On it.");
            for emoji in ["👍", "❤️", "😂", "😮", "🙏", "👀"] {
                crowded.reactions.push(crate::model::Reaction {
                    sender: "someone".into(),
                    from_me: false,
                    emoji: emoji.into(),
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    bubble(ui, view, &crowded, None, place, &mut Vec::new()).unwrap();
                },
            );
            output.textures_delta.clear();
            let footer = ctx
                .data(|d| d.get_temp::<Rect>(footer_id(&crowded.chat, &crowded.id)))
                .unwrap();
            let bottom = ["👍", "❤️", "😂", "😮", "🙏", "👀"]
                .iter()
                .filter_map(|emoji| {
                    ctx.data(|d| {
                        d.get_temp::<Rect>(
                            bubble_id(&crowded.chat, &crowded.id).with(("reaction", emoji)),
                        )
                    })
                })
                .map(|rect| rect.bottom())
                .fold(f32::MIN, f32::max);
            assert!(
                footer.top() >= bottom - 1.0,
                "crowded: the footer wraps below the whole chip block: {footer:?} vs chips bottom {bottom}"
            );
        });
    }

    #[test]
    fn attached_chips_have_bubble_tone_fill_and_chat_ring() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut message = crate::archive::tests::message(&view.chat.id, "chip-skin", 0, false);
            message.reactions = vec![
                crate::model::Reaction {
                    sender: "them".into(),
                    from_me: false,
                    emoji: "❤️".into(),
                },
                crate::model::Reaction {
                    sender: "another".into(),
                    from_me: false,
                    emoji: "👍".into(),
                },
            ];
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.horizontal_wrapped(|ui| reactions(ui, view, &message, None, &mut Vec::new()));
            });
            let fills = output
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(
                        &shape.shape,
                        egui::Shape::Rect(rect) if rect.fill == view.palette.bubble_in
                    )
                })
                .count();
            assert_eq!(fills, 2, "every chip is the bubble's own tone");
            let rings = output
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(
                        &shape.shape,
                        egui::Shape::Rect(rect) if rect.fill == Color32::TRANSPARENT
                            && rect.stroke.color == view.chat_background
                            && rect.stroke.width == GIVEN_REACTION_RING
                    )
                })
                .count();
            assert_eq!(rings, 2, "every chip is ringed with the chat background");
            output.textures_delta.clear();
        });
    }

    #[test]
    fn own_reaction_tint_does_not_change_chip_size_and_only_marks_our_choice() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut message = crate::archive::tests::message(&view.chat.id, "own-marker", 0, false);
            message.reactions = vec![
                crate::model::Reaction {
                    sender: "me".into(),
                    from_me: true,
                    emoji: "❤️".into(),
                },
                crate::model::Reaction {
                    sender: "them".into(),
                    from_me: false,
                    emoji: "❤️".into(),
                },
                crate::model::Reaction {
                    sender: "another".into(),
                    from_me: false,
                    emoji: "👍".into(),
                },
            ];
            let mut sizes = Vec::new();
            for ours in [true, false] {
                message.reactions[0].from_me = ours;
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        reactions(ui, view, &message, None, &mut Vec::new())
                    });
                    sizes.push(
                        ui.ctx()
                            .data(|d| {
                                d.get_temp::<Rect>(
                                    bubble_id(&message.chat, &message.id).with(("reaction", "❤️")),
                                )
                            })
                            .unwrap()
                            .size(),
                    );
                });
                let tint =
                    theme::tinted_strength(view.palette.bubble_in, view.palette.accent, 0.30);
                let marked = output
                    .shapes
                    .iter()
                    .filter(|shape| {
                        matches!(
                    &shape.shape, egui::Shape::Rect(rect) if rect.fill == tint)
                    })
                    .count();
                assert_eq!(
                    marked,
                    usize::from(ours),
                    "only our counted heart gets a tinted chip"
                );
                output.textures_delta.clear();
            }
            assert_eq!(
                sizes[0], sizes[1],
                "marker never moves or resizes its hit target"
            );
        });
    }

    #[test]
    fn large_given_reactions_wrap_and_keep_exact_targets() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut message =
                crate::archive::tests::message(&view.chat.id, "large-reactions", 0, false);
            for emoji in ["🫡", "👍", "❤️", "😂", "😮", "🙏"] {
                message.reactions.push(crate::model::Reaction {
                    sender: "someone".into(),
                    from_me: false,
                    emoji: emoji.into(),
                });
            }
            let mut rects = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(120.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        reactions(ui, view, &message, None, &mut Vec::new())
                    });
                    for reaction in &message.reactions {
                        rects.push(
                            ui.ctx()
                                .data(|d| {
                                    d.get_temp::<Rect>(
                                        bubble_id(&message.chat, &message.id)
                                            .with(("reaction", &reaction.emoji)),
                                    )
                                })
                                .expect("every reaction keeps its own target"),
                        );
                    }
                },
            );
            assert!(
                rects
                    .iter()
                    .all(|r| r.height() == GIVEN_REACTION_HEIGHT && r.right() <= 120.0)
            );
            assert!(
                rects.last().unwrap().top() > rects[0].top(),
                "wrap, do not shrink"
            );
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[..i] {
                    assert!(!a.shrink(0.01).intersects(*b));
                }
            }
            output.textures_delta.clear();
        });
    }

    #[test]
    fn sender_bubbles_share_left_edge_with_and_without_reply_chain() {
        with_still_view(|view| {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut ordinary =
                crate::archive::tests::message(&view.chat.id, "plain-edge", 0, false);
            ordinary.content = Content::text("Same body");
            let mut reply = ordinary.clone();
            reply.id = "reply-edge".into();
            reply.quoted = Some(crate::model::Quoted {
                chat: None,
                id: "source".into(),
                sender: "source-sender".into(),
                sender_name: None,
                summary: "source".into(),
                labelled: None,
                mentions: vec![],
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600., 500.))),
                    ..Default::default()
                },
                |ui| {
                    let place = RunPlace {
                        sender_hue: None,
                        show_timestamp: false,
                        show_sender: false,
                        show_avatar: false,
                        tailed: true,
                        overlap_previous: None,
                    };
                    let plain = bubble(ui, view, &ordinary, None, place, &mut Vec::new()).unwrap();
                    let quoted = bubble(ui, view, &reply, None, place, &mut Vec::new()).unwrap();
                    assert!((plain.rect.left() - quoted.rect.left()).abs() < 0.5);
                    let chain = super::super::reply_tail::chain_geometry(quoted.rect, false);
                    assert!(chain.left() >= ui.clip_rect().left());
                    assert!(chain.bottom() <= quoted.rect.top());
                },
            );
            output.textures_delta.clear();
        });
    }

    /// Runs `check` with a still view of one plain chat.
    fn with_still_view(check: impl FnOnce(&View<'_>)) {
        with_still_view_and(check, None, false);
    }

    /// The same still view, optionally with local link previews enabled and
    /// a preview worker to seed states into.
    fn with_still_view_and(
        check: impl FnOnce(&View<'_>),
        preview_worker: Option<&crate::preview_worker::Worker>,
        local_previews: bool,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let chat = Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        let names_or = |id: &str, hint: Option<&str>| app.display_name_or(id, hint);
        let mention_names = |id: &str| app.mention_name(id);
        let avatars = HashMap::new();
        let keyboard_navigation = std::cell::Cell::new(false);
        let view = View {
            scheduled: None,
            pending_media: None,
            link_menu_owner: None,
            editing: None,
            replying: None,
            edit_preview: None,
            sender_hue: None,
            hide_grouped_status: false,
            show_timestamp: true,
            footer_right: None,
            neighbour_width: None,
            covered: None,
            saved: None,
            hidden: None,
            preview_worker,
            local_previews,
            auto_previews: false,
            clean_links: false,
            transcriber: None,
            transcription_account: "test",
            palette: Palette::dark(),
            chat_background: Palette::dark().chat,
            chat_palette: Palette::dark(),
            locale: app.locale,
            chat: &chat,
            me: None,
            auto_download: app.settings.auto_download,
            connected: false,
            poll_voting: &app.poll_voting,
            interactive_pending: &app.interactive_sending,
            anchor: None,
            open_menu: None,
            reaction: None,
            reaction_menu: false,
            reaction_emoji: &app.settings.reaction_emoji,
            pinned_reactions: &app.settings.pinned_reactions,
            keyboard_navigation: &keyboard_navigation,
            names_or: &names_or,
            mention_names: &mention_names,
            avatars: &avatars,
            contacts: &app.contacts,
            now: 0,
            animate: false,
            player: &app.player,
            voice_speed: app.settings.voice_speed,
            video: &app.video,
            account_receipts_off: false,
            copy_rows: Some(app.copy_rows.as_ref()),
            selecting: false,
            motion_playing: None,
            starred: None,
            pins: None,
            pin_notices: &[],
        };
        check(&view);
    }

    #[test]
    fn the_footer_paints_a_star_mark_when_the_message_is_starred() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let shapes = |starred: bool| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer(
                            ui,
                            view,
                            &message,
                            None,
                            starred,
                            false,
                            false,
                            &mut Vec::new(),
                        );
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(shapes(true), shapes(false) + 1, "a star paints one mark");
        });
    }

    #[test]
    fn a_picture_without_a_caption_paints_the_marks_it_carries() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        with_still_view(|view| {
            let shapes = |starred: bool, pinned: bool| {
                let message = crate::archive::tests::message("1@s.whatsapp.net", "m1", 0, false);
                let picture = Rect::from_min_size(egui::Pos2::ZERO, vec2(240.0, 180.0));
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(400.0, 200.0),
                        )),
                        ..Default::default()
                    },
                    |ui| {
                        footer(
                            ui,
                            view,
                            &message,
                            Some(group_footer_rect(
                                picture,
                                footer_width(
                                    ui,
                                    view.locale,
                                    &message,
                                    Some(view.chat),
                                    starred,
                                    pinned,
                                    false,
                                ),
                                false,
                            )),
                            starred,
                            pinned,
                            false,
                            &mut Vec::new(),
                        );
                    },
                );
                output.textures_delta.clear();
                output.shapes.len()
            };
            assert_eq!(
                shapes(true, false),
                shapes(false, false) + 1,
                "a star on a picture paints one mark"
            );
            assert_eq!(
                shapes(false, true),
                shapes(false, false) + 1,
                "a pin on a picture paints one mark"
            );
            assert_eq!(
                shapes(true, true),
                shapes(false, false) + 2,
                "both marks on a picture paint both"
            );
        });
    }

    #[test]
    fn the_star_mark_tint_is_not_the_secondary() {
        let palette = Palette::dark();
        assert_ne!(FOOTER_STAR, palette.secondary);
    }

    #[test]
    fn a_failed_footer_reserves_room_for_its_label() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut message = Message {
            id: "fixture".into(),
            chat: "1@s.whatsapp.net".into(),
            sender: "me@s.whatsapp.net".into(),
            sender_name: None,
            from_me: true,
            timestamp: 1000,
            content: Content::text("Fixture"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        };
        let mut widths = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            widths.push(footer_width(
                ui,
                crate::i18n::Locale::English,
                &message,
                None,
                false,
                false,
                false,
            ));
            message.status = Delivery::Failed;
            widths.push(footer_width(
                ui,
                crate::i18n::Locale::English,
                &message,
                None,
                false,
                false,
                false,
            ));
            // Only our own messages can fail to send.
            message.from_me = false;
            widths.push(
                footer_width(
                    ui,
                    crate::i18n::Locale::English,
                    &message,
                    None,
                    false,
                    false,
                    false,
                ) + 19.0,
            );
        });
        output.textures_delta.clear();
        assert!(widths[1] > widths[0] + 30.0, "{widths:?}");
        assert_eq!(widths[2], widths[0]);
    }

    #[test]
    fn visible_stickers_download_automatically_with_the_attachment_setting_off() {
        let mut sticker = media(Some(180), Some(180));
        assert!(auto_download_allowed(&sticker, true, false));
        assert!(!auto_download_allowed(&sticker, false, false));
        sticker.size = crate::model::ATTACHMENT_DOWNLOAD_LIMIT + 1;
        assert!(!auto_download_allowed(&sticker, true, false));
    }

    /// A document reads as not downloaded only when its card will not fetch
    /// it by itself: with auto-download on and within the size limit it will.
    #[test]
    fn a_document_reads_as_not_downloaded_only_when_its_card_waits() {
        let document = |size: u64| Content::Document {
            media: Media {
                mime: "application/pdf".into(),
                size,
                ..media(None, None)
            },
            file_name: "Notes.pdf".into(),
            caption: None,
            pages: None,
        };
        let state = |content: &Content, auto_download: bool| {
            crate::a11y::attachment_state(
                crate::i18n::Locale::English,
                content,
                download_starts_by_itself(content, auto_download),
            )
        };
        let within = document(482_113);
        let over = document(crate::model::ATTACHMENT_DOWNLOAD_LIMIT + 1);
        assert_eq!(state(&within, true), None);
        assert_eq!(state(&within, false).as_deref(), Some("not downloaded"));
        assert_eq!(state(&over, true).as_deref(), Some("not downloaded"));
        assert_eq!(state(&over, false).as_deref(), Some("not downloaded"));
    }

    /// The typing dots animate at the display's rate, not a fixed timer.
    #[test]
    fn typing_dots_repaint_every_frame() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Palette::dark();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| typing_dots(ui, &palette));
        output.textures_delta.clear();
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert_eq!(delay, std::time::Duration::ZERO);
    }

    /// With a screen reader attached the dots ask for a frame a step later,
    /// and each stepped frame draws exactly what an every-frame one would at
    /// that moment, so the wave keeps its speed and only skips frames.
    #[test]
    fn typing_dots_step_with_a_screen_reader_and_keep_their_phase() {
        let palette = crate::theme::Palette::dark();
        let draw = |reader: bool, time: f64| {
            let ctx = crate::motion::tests::reading(reader);
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| typing_dots(ui, &palette),
            );
            output.textures_delta.clear();
            let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let dots: Vec<_> = output
                .shapes
                .into_iter()
                .filter_map(|clipped| match clipped.shape {
                    egui::Shape::Circle(circle) => Some((circle.center, circle.fill)),
                    _ => None,
                })
                .collect();
            (delay, dots)
        };
        let mut seen = Vec::new();
        for step in 0..12 {
            let time = 5.0 + f64::from(step) * 0.1;
            let (plain_delay, plain) = draw(false, time);
            let (stepped_delay, stepped) = draw(true, time);
            assert_eq!(plain_delay, std::time::Duration::ZERO);
            assert!(
                stepped_delay > std::time::Duration::from_millis(75)
                    && stepped_delay <= crate::motion::STEP,
                "{stepped_delay:?}"
            );
            assert_eq!(stepped.len(), 3);
            assert_eq!(plain, stepped, "at {time}");
            seen.push(format!("{stepped:?}"));
        }
        // Over one 1.2 s wave the steps show it moving: only while all three
        // dots rest at the bottom do two steps look alike.
        seen.sort();
        seen.dedup();
        assert!(seen.len() >= 9, "{} different steps", seen.len());
    }

    #[test]
    fn composer_triggers_only_start_at_word_boundaries() {
        assert_eq!(standalone_trigger(":", 1, ':'), Some(0));
        assert_eq!(standalone_trigger("hello :", 7, ':'), Some(6));
        assert_eq!(standalone_trigger("hello @", 7, '@'), Some(6));
        assert_eq!(standalone_trigger("19:30", 3, ':'), None);
        assert_eq!(standalone_trigger("mail@example.com", 5, '@'), None);
    }

    #[test]
    fn mention_query_runs_from_the_at_to_the_cursor() {
        assert_eq!(active_mention("hello @mi", Some(6), 9), Some((9, "mi")));
        assert_eq!(active_mention("hello @mi\n", Some(6), 10), None);
        assert_eq!(active_mention("hello @mi", Some(99), 9), None);
    }

    #[test]
    fn emoji_query_ends_at_spaces_and_punctuation() {
        assert_eq!(active_emoji("hello :gri", Some(6), 10), Some((10, "gri")));
        assert_eq!(
            active_emoji("hello :gri_ning", Some(6), 15),
            Some((15, "gri_ning"))
        );
        assert_eq!(active_emoji("hello :gri ", Some(6), 11), None);
        assert_eq!(active_emoji("hello :gri!", Some(6), 11), None);
        assert_eq!(active_emoji("hello gri", Some(6), 9), None);
    }

    #[test]
    fn emoji_shortcodes_rank_ahead_of_name_matches() {
        let grinning = emojis::get("😀").expect("known emoji");
        assert_eq!(emoji_match_score(grinning, "grinning"), Some(0));
        assert_eq!(emoji_match_score(grinning, "grin"), Some(1));
        assert_eq!(emoji_match_score(grinning, "face"), Some(3));
        assert_eq!(emoji_match_score(grinning, "rocket"), None);
    }

    #[test]
    fn completion_offers_skin_tone_capable_emoji() {
        let directory = tempfile::tempdir().unwrap();
        let (app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let offers = |query: &str, emoji: &str| {
            emoji_candidates(&app, query)
                .iter()
                .any(|suggestion| suggestion.emoji == emoji)
        };
        assert!(offers("pregnant", "🤰"));
        assert!(offers("thumbsup", "👍"));
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;
    use crate::model::{Delivery, Reaction};

    fn with_reactions(reactions: Vec<Reaction>) -> Message {
        Message {
            id: "m1".into(),
            chat: "a@s.whatsapp.net".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp: 0,
            content: Content::text("hi"),
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions,
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        }
    }

    fn reaction(from_me: bool, emoji: &str) -> Reaction {
        Reaction {
            sender: if from_me { "me" } else { "them" }.into(),
            from_me,
            emoji: emoji.into(),
        }
    }

    #[test]
    fn tail_starts_each_source_sender_direction_and_day_run() {
        let first = crate::archive::tests::message("source-a", "first", 1_700_000_000, false);
        let mut follower = first.clone();
        follower.id = "follower".into();
        follower.timestamp += 1;
        assert!(starts_sender_run(&first, None));
        assert!(!starts_sender_run(&follower, Some(&first)));
        for field in 0..4 {
            let mut boundary = follower.clone();
            match field {
                0 => boundary.chat = "source-b".into(),
                1 => boundary.sender = "someone-else".into(),
                2 => boundary.from_me = true,
                _ => boundary.timestamp += 2 * 86_400,
            }
            assert!(
                starts_sender_run(&boundary, Some(&first)),
                "boundary {field}"
            );
        }
        follower.forwarded = true;
        assert!(!starts_sender_run(&follower, Some(&first)));
        // The first row owns the tail even if a caller paints it bubbleless.
        let mut third = follower.clone();
        third.id = "third".into();
        assert!(!starts_sender_run(&third, Some(&follower)));
    }

    #[test]
    fn the_tail_goes_to_the_last_bubble_of_a_run() {
        let photo = Message {
            id: "photo".into(),
            content: Content::Image {
                caption: None,
                media: crate::model::Media {
                    album: None,
                    mime: "image/jpeg".into(),
                    size: 1,
                    width: None,
                    height: None,
                    path: None,
                    state: crate::model::MediaState::Idle,
                },
                motion: None,
            },
            ..with_reactions(Vec::new())
        };
        let text = with_reactions(Vec::new());
        let mine = Message {
            from_me: true,
            ..with_reactions(Vec::new())
        };
        let messages = Palette::messages();
        // Text, then a lone photo in the same run: the text keeps the tail.
        let run = [text.clone(), photo.clone()];
        assert!(last_bubble_of_run(&messages, &run, 0));
        // Text, text: only the second.
        let run = [text.clone(), text.clone()];
        assert!(!last_bubble_of_run(&messages, &run, 0));
        assert!(last_bubble_of_run(&messages, &run, 1));
        // A photo, then text of the other side: the run ends, the text tails.
        let run = [text.clone(), photo.clone(), mine, text.clone()];
        assert!(last_bubble_of_run(&messages, &run, 0));
        // WhatsApp frames the photo, so there it is the last bubble.
        assert!(!last_bubble_of_run(
            &Palette::dark(),
            &[text.clone(), photo.clone()],
            0
        ));
    }

    /// The avatar Messages puts beside a run goes to its last message,
    /// bubble or not, and a run ends with another sender or another day.
    #[test]
    fn a_run_ends_with_its_last_message() {
        let from = |sender: &str, timestamp: i64| Message {
            sender: sender.into(),
            timestamp,
            ..with_reactions(Vec::new())
        };
        let run = [
            from("a", 0),
            from("a", 60),
            from("b", 120),
            from("b", 2 * 86_400),
        ];
        assert!(!last_of_run(&run, 0));
        assert!(last_of_run(&run, 1));
        // Another day starts another run, from the same sender too.
        assert!(last_of_run(&run, 2));
        assert!(last_of_run(&run, 3));
    }

    #[test]
    fn only_lone_pictures_stand_without_a_bubble_in_messages() {
        let photo = |caption: Option<&str>| Message {
            content: Content::Image {
                caption: caption.map(Into::into),
                media: crate::model::Media {
                    album: None,
                    mime: "image/jpeg".into(),
                    size: 1,
                    width: None,
                    height: None,
                    path: None,
                    state: crate::model::MediaState::Idle,
                },
                motion: None,
            },
            ..with_reactions(Vec::new())
        };
        let messages = Palette::messages();
        assert!(bare_picture(&messages, &photo(None)));
        assert_eq!(
            picture_radius(&messages, &photo(None)),
            f32::from(widgets::MESSAGES_BUBBLE_RADIUS)
        );
        assert!(bare_picture(&Palette::messages_light(), &photo(None)));
        // WhatsApp's bubbles keep their frame around every picture.
        assert!(!bare_picture(&Palette::dark(), &photo(None)));
        assert_eq!(picture_radius(&Palette::dark(), &photo(None)), 6.0);
        // A caption, a quote or the forwarded label keep the bubble.
        assert!(!bare_picture(&messages, &photo(Some("Look"))));
        let mut forwarded = photo(None);
        forwarded.forwarded = true;
        assert!(!bare_picture(&messages, &forwarded));
        let mut quoting = photo(None);
        quoting.quoted = Some(crate::model::Quoted {
            labelled: None,
            chat: None,
            id: "q".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            summary: "hi".into(),
            mentions: Vec::new(),
        });
        assert!(!bare_picture(&messages, &quoting));
        assert!(!bare_picture(&messages, &with_reactions(Vec::new())));
    }

    /// One to three emoji alone draw without a bubble, like a sticker, in
    /// either direction; four or more, mixed text, a link preview or a
    /// quote keep it. markup::emoji_scale enlarges the same range.
    #[test]
    fn pure_emoji_messages_drop_the_bubble() {
        let palette = Palette::dark();
        let emoji = |text: &str| Message {
            content: Content::text(text),
            ..with_reactions(Vec::new())
        };
        assert!(bubbleless(&palette, &emoji("\u{1F4A3}")));
        assert!(bubbleless(
            &palette,
            &emoji("\u{1F602} \u{1F64F} \u{1F44D}")
        ));
        let mut own = emoji("\u{1F4A3}");
        own.from_me = true;
        assert!(bubbleless(&palette, &own));
        assert!(!bubbleless(
            &palette,
            &emoji("\u{1F602}\u{1F602}\u{1F602}\u{1F602}")
        ));
        assert!(!bubbleless(&palette, &emoji("ok \u{1F602}")));
        let mut linked = emoji("\u{1F4A3}");
        linked.content = Content::Text {
            text: "\u{1F4A3}".into(),
            preview: Some(crate::model::LinkPreview {
                url: "https://example.com".into(),
                title: None,
                description: None,
            }),
        };
        assert!(!bubbleless(&palette, &linked));
        let mut quoting = emoji("\u{1F4A3}");
        quoting.quoted = Some(crate::model::Quoted {
            labelled: None,
            chat: None,
            id: "q".into(),
            sender: "a@s.whatsapp.net".into(),
            sender_name: None,
            summary: "hi".into(),
            mentions: Vec::new(),
        });
        assert!(!bubbleless(&palette, &quoting));
        // The forwarded label needs a surface behind it.
        let mut forwarded = emoji("\u{1F4A3}");
        forwarded.forwarded = true;
        assert!(!bubbleless(&palette, &forwarded));
    }

    #[test]
    fn only_our_own_reaction_counts_as_chosen() {
        let message = with_reactions(vec![reaction(false, "😂"), reaction(true, "❤️")]);
        assert_eq!(own_reaction(&message), Some("❤️"));
        assert_eq!(
            quick_reactions(&message, &[], &[]),
            QUICK_REACTIONS.to_vec()
        );
        assert_eq!(
            own_reaction(&with_reactions(vec![reaction(false, "😂")])),
            None
        );
    }

    #[test]
    fn quick_reactions_start_with_preferences_and_fill_with_unique_defaults() {
        let message = with_reactions(Vec::new());
        let preferred = vec![("🦀".into(), 5), ("👍".into(), 2), ("invalid".into(), 1)];
        let quick = quick_reactions(&message, &preferred, &[]);
        assert_eq!(&quick[..2], &["🦀", "👍"]);
        assert_eq!(quick.len(), 6);
        assert_eq!(quick.iter().filter(|&&emoji| emoji == "👍").count(), 1);
    }

    #[test]
    fn pinned_quick_reactions_keep_their_slots_and_learned_ones_fill_the_rest() {
        let message = with_reactions(Vec::new());
        let preferred = vec![
            ("🦀".to_owned(), 9),
            ("🔥".to_owned(), 5),
            ("👍".to_owned(), 2),
        ];
        let pinned = vec![
            String::new(),
            "🔥".to_owned(),
            String::new(),
            "🎉".to_owned(),
        ];
        let quick = quick_reactions(&message, &preferred, &pinned);
        assert_eq!(quick.len(), 6);
        assert_eq!(quick[1], "🔥");
        assert_eq!(quick[3], "🎉");
        // Automatic slots fill left to right from the learned list, skipping
        // what is pinned, then from the defaults.
        assert_eq!(quick[0], "🦀");
        assert_eq!(quick[2], "👍");
        assert_eq!(quick[4], "❤️");
        assert_eq!(quick[5], "😂");
        for emoji in &quick {
            assert_eq!(quick.iter().filter(|other| *other == emoji).count(), 1);
        }
    }

    #[test]
    fn a_repeated_or_invalid_pin_leaves_its_slot_automatic() {
        let pinned = vec![
            "🦀".to_owned(),
            "🦀".to_owned(),
            "invalid".to_owned(),
            "👍".to_owned(),
        ];
        let slots = quick_slots(&[], &pinned);
        assert_eq!(slots.len(), 6);
        assert_eq!(slots[0], "🦀");
        assert_eq!(slots[3], "👍");
        for emoji in &slots {
            assert_eq!(slots.iter().filter(|other| *other == emoji).count(), 1);
        }
    }

    #[test]
    fn an_unusual_reaction_of_ours_joins_the_quick_row() {
        let message = with_reactions(vec![reaction(true, "🦀")]);
        let quick = quick_reactions(&message, &[], &[]);
        assert_eq!(quick.len(), QUICK_REACTIONS.len() + 1);
        assert_eq!(quick.last(), Some(&"🦀"));
    }

    #[test]
    fn given_reactions_use_21pt_emoji_and_keep_13px_counts() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let line = widgets::reaction_line(ui, "❤️", 12, Color32::WHITE);
            let sizes: Vec<_> = line
                .galley
                .job
                .sections
                .iter()
                .map(|section| section.format.font_id.size)
                .collect();
            // The emoji font's platform-specific aspect ratio changes the
            // invisible placeholder's font size. Its pinned row height,
            // rather than that implementation detail, controls painted size.
            let expected = ui.fonts_mut(|fonts| {
                fonts.row_height(&crate::theme::regular(widgets::REACTION_EMOJI_SIZE))
            });
            assert_eq!(
                line.galley.job.sections[0].format.line_height,
                Some(expected)
            );
            assert_eq!(sizes.last(), Some(&13.0));
            assert!(
                line.size().y >= expected,
                "line {} is shorter than the emoji row {expected}",
                line.size().y
            );
            // The emoji paints as tall as its row: 21 pt in a 30 pt chip
            // (owner, 2026-12-07; it was a 36 px font), and it fits the chip.
            assert!(
                (expected - 21.0).abs() <= 0.5,
                "emoji row {expected} is not about 21 pt"
            );
            assert!(line.size().y <= GIVEN_REACTION_HEIGHT);
        });
        output.textures_delta.clear();
    }

    #[test]
    fn reaction_choice_toggles_or_replaces_our_emoji() {
        assert_eq!(reaction_choice(None, "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("🦀"), "🦀"), "");
        assert_eq!(reaction_choice(Some("👍"), "🦀"), "🦀");
        assert_eq!(reaction_choice(Some("❤️"), "❤️"), "");
    }

    #[test]
    fn another_senders_custom_reaction_is_kept_on_the_message() {
        let message = with_reactions(vec![reaction(false, "🏆")]);
        assert_eq!(own_reaction(&message), None);
        assert_eq!(message.reactions[0].emoji, "🏆");
        assert!(!message.reactions[0].from_me);
        assert_eq!(
            quick_reactions(&message, &[], &[]),
            QUICK_REACTIONS.to_vec()
        );
    }

    /// A message as a list row draws its menu: starred or not, pinned or not.
    struct MenuRow {
        message: Message,
        marks: Marks,
        pinned: bool,
        saved: bool,
    }

    /// The accessible labels of the message menu for `row`, drawn in
    /// `locale` the way a right-click draws it.
    fn drawn_menu_labels(locale: crate::i18n::Locale, row: &MenuRow) -> Vec<String> {
        let message = &row.message;
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.locale = locale;
        if row.pinned {
            app.pins
                .insert(message.chat.clone(), HashSet::from([message.id.clone()]));
        }
        let chat = Chat::new(message.chat.clone(), "Ada".into());
        if row.saved {
            let member = app.later_key(&chat);
            crate::saved::add(
                &mut app.settings.beeper.saved,
                crate::saved::SavedMessage::new(
                    member,
                    message,
                    chat.name.clone(),
                    "Ada".into(),
                    "Kept for later.".into(),
                ),
            );
        }
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            list_menu(&app, ui, &chat, message, row.marks, &mut actions);
        });
        output.textures_delta.clear();
        let tree = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        tree.nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(str::to_owned))
            .collect()
    }

    /// The labels of the message menu made of words: quick reactions are emoji.
    fn drawn_menu_words(locale: crate::i18n::Locale, row: &MenuRow) -> Vec<String> {
        drawn_menu_labels(locale, row)
            .into_iter()
            .filter(|label| label.chars().any(|c| c.is_alphabetic()))
            .collect()
    }

    /// Rows whose menus between them show every entry a list row can: our
    /// own fresh delivered text, starred and pinned, photos with and without
    /// their file and one downloading, a video and a sticker.
    fn menu_fixtures(file: &Path) -> Vec<MenuRow> {
        use MediaState::{Downloading, Idle};
        let mut own = with_reactions(Vec::new());
        own.from_me = true;
        own.timestamp = crate::util::now();
        own.status = Delivery::Delivered;
        let path = Some(file.to_path_buf());
        let media = |mime: &str, path: Option<PathBuf>, state| Media {
            mime: mime.into(),
            size: 1,
            width: None,
            height: None,
            album: None,
            path,
            state,
        };
        let row = |content: Content| {
            let mut message = with_reactions(Vec::new());
            message.content = content;
            MenuRow {
                message,
                marks: Marks { starred: false },
                pinned: false,
                saved: false,
            }
        };
        let photo = |path: Option<PathBuf>, state| {
            row(Content::Image {
                caption: None,
                media: media("image/jpeg", path, state),
                motion: None,
            })
        };
        vec![
            MenuRow {
                message: own,
                marks: Marks { starred: true },
                pinned: true,
                saved: false,
            },
            photo(path.clone(), Idle),
            photo(None, Idle),
            photo(None, Downloading),
            row(Content::Video {
                caption: None,
                media: media("video/mp4", path.clone(), Idle),
                seconds: None,
                gif: false,
                note: false,
            }),
            row(Content::Audio {
                media: media("audio/ogg", path.clone(), Idle),
                seconds: Some(3),
                voice_note: true,
                waveform: Vec::new(),
            }),
            row(Content::Sticker {
                media: media("image/webp", path, Idle),
                animated: false,
            }),
        ]
    }

    #[test]
    fn the_message_menu_speaks_the_interface_language() {
        // #552: the menu came out in English whatever the language.
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("photo.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        let mut labels = Vec::new();
        for row in menu_fixtures(&file) {
            let spanish = drawn_menu_words(crate::i18n::Locale::Spanish, &row);
            for english in drawn_menu_words(crate::i18n::Locale::English, &row) {
                // "Needs me" and "Quick Replies" await catalog extraction:
                // until the maintainer regenerates them, every locale draws them
                // in English, so they cannot count as untranslated here.
                if matches!(
                    english.as_str(),
                    "Needs me"
                        | "Clear Needs me"
                        | "Hide in Solmu"
                        | "Quick Replies"
                        | "React…"
                        | "More…"
                ) {
                    continue;
                }
                assert!(!spanish.contains(&english), "{english} in {spanish:?}");
            }
            labels.extend(spanish);
        }
        for spanish in [
            "Responder",
            "Copiar texto",
            "Eliminar para mí",
            "Abrir archivo",
            "Mostrar en la carpeta",
            "Descargar",
        ] {
            assert!(
                labels.iter().any(|label| label == spanish),
                "{spanish} in {labels:?}"
            );
        }
    }

    #[test]
    fn every_message_menu_label_can_be_translated() {
        const TEMPLATE: &str = include_str!("../../assets/i18n/solmu.pot");
        // Line by line: a Windows checkout may end the template's lines in CRLF.
        let translatable = |text: &str| {
            let msgid = format!("msgid \"{text}\"");
            TEMPLATE.lines().any(|line| line == msgid)
                // CONTRIBUTING leaves catalog/template regeneration to the
                // maintainer. These new gettext keys await that extraction;
                // keep testing every existing catalogued menu item meanwhile.
                || text == "Copy URL to clipboard"
                || text == "Needs me"
                || text == "Clear Needs me"
                || text == "Remove from Saved"
                || text == "Hide in Solmu"
                || text == "Quick Replies"
                || text == "React…"
                || text == "More…"
        };
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("photo.jpg");
        std::fs::write(&file, b"jpeg").unwrap();
        let mut labels: Vec<String> = menu_fixtures(&file)
            .iter()
            .flat_map(|row| drawn_menu_words(crate::i18n::Locale::English, row))
            .collect();
        // The menu is as wide as the longest label it measures.
        let measured = message_menu_labels(crate::i18n::Locale::English);
        for label in &labels {
            assert!(measured.contains(label), "menu width leaves out {label}");
        }
        // The fixtures reach every entry a list row's menu can show. A private
        // reply starts from the group on screen, so only the chat offers it.
        // New keys are not in the maintainer-generated catalogs yet. Keep
        // the shared translated fixtures unchanged, and cover the new menu
        // entry separately in English until extraction/translations land.
        let mut link = menu_fixtures(&file).remove(0);
        link.message.content = Content::Text {
            text: "Title (https://example.com/path?one=1&two=2)".into(),
            preview: None,
        };
        let link_labels = drawn_menu_words(crate::i18n::Locale::English, &link);
        assert!(
            link_labels
                .iter()
                .any(|label| label == "Copy URL to clipboard")
        );
        labels.extend(link_labels);
        // A saved message swaps the menu entry to its removal form. The new
        // keys await extraction, so cover the swap in English alone here.
        let saved_row = MenuRow {
            message: with_reactions(Vec::new()),
            marks: Marks { starred: false },
            pinned: false,
            saved: true,
        };
        let saved_labels = drawn_menu_words(crate::i18n::Locale::English, &saved_row);
        assert!(
            saved_labels.iter().any(|label| label == "Clear Needs me"),
            "{saved_labels:?}"
        );
        assert!(
            !saved_labels.iter().any(|label| label == "Needs me"),
            "{saved_labels:?}"
        );
        labels.extend(saved_labels);
        let undrawn: Vec<&str> = measured
            .iter()
            .map(String::as_str)
            .filter(|label| !labels.iter().any(|drawn| drawn == label))
            .collect();
        // Single-message fixture has no album export. Dedicated album menu
        // tests below exercise Save all and its exact displayed-member paths.
        // The rare entries wait inside the More submenu, which is closed here.
        assert_eq!(
            undrawn,
            [
                "Reply privately",
                "Hide in Solmu",
                "Save all…",
                "Message info",
                "Reload earlier messages",
                "Copy message ID"
            ]
        );
        // Hover texts are not in the accessibility tree.
        labels.extend(["React with any emoji".into(), "Remove your reaction".into()]);
        labels.sort();
        labels.dedup();
        let untranslatable: Vec<_> = labels.iter().filter(|label| !translatable(label)).collect();
        assert!(
            untranslatable.is_empty(),
            "not translatable: {untranslatable:?}"
        );
        for label in message_menu_labels(crate::i18n::Locale::English) {
            assert!(
                translatable(&label),
                "menu width uses untranslatable {label}"
            );
        }
    }

    #[test]
    fn the_selection_delete_menu_speaks_the_interface_language() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            selection_delete_items(
                ui,
                &crate::theme::Palette::dark(),
                crate::i18n::Locale::Spanish,
                "chat",
                (true, None),
                &["message".to_owned()],
                &mut actions,
            );
        });
        output.textures_delta.clear();
        let tree = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        let labels: Vec<_> = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label())
            .collect();
        assert!(labels.contains(&"Eliminar para todos"), "{labels:?}");
        assert!(labels.contains(&"Eliminar para mí"), "{labels:?}");
    }

    #[test]
    fn the_message_menu_measures_star_and_unstar() {
        let labels = message_menu_labels(crate::i18n::Locale::German);
        assert!(labels.iter().any(|label| label == "Markierung entfernen"));
        assert!(labels.iter().any(|label| label == "Markieren"));
    }
    /// A staged picture opens a large preview, the
    /// corner cross only removes, and a document's tile does neither.
    #[test]
    fn clicking_a_staged_picture_opens_it_and_the_cross_only_removes() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let pasted = app.stage(crate::app::Pending::Picture {
            width: 4,
            height: 4,
            rgba: std::sync::Arc::new(vec![255; 4 * 4 * 4]),
            texture: None,
        });
        let file = app.stage(crate::app::Pending::File(std::path::PathBuf::from(
            "/fixture/photo.jpg",
        )));
        app.stage(crate::app::Pending::Document(std::path::PathBuf::from(
            "/fixture/photo.jpg",
        )));
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let origin = std::cell::Cell::new(egui::Pos2::ZERO);
        let run = |app: &mut App, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 120.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    origin.set(ui.cursor().min);
                    pending_strip(app, ui);
                },
            );
            output.textures_delta.clear();
        };
        run(&mut app, vec![]);
        let click = |at: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let opened = |app: &mut App, at: egui::Pos2| {
            run(app, click(at));
            std::mem::take(&mut app.actions)
        };
        let start = origin.get();
        // The pencil's tile: a click opens the picture in the cropper.
        let actions = opened(&mut app, start + egui::vec2(36.0, 36.0));
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::PreviewPendingPicture(id) if *id == pasted)),
            "clicking the picture tile opens a large preview: {actions:?}"
        );
        // A picture staged as a file opens the same way, through its size read.
        let actions = opened(&mut app, start + egui::vec2(72.0 + 8.0 + 36.0, 36.0));
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::PreviewPendingPicture(id) if *id == file)),
            "clicking the picture file tile opens a large preview: {actions:?}"
        );
        // A document cannot be edited, so its tile does not pretend to open.
        let actions = opened(
            &mut app,
            start + egui::vec2(2.0 * (72.0 + 8.0) + 36.0, 36.0),
        );
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, Action::PreviewPendingPicture(_))),
            "a document tile opens nothing: {actions:?}"
        );
        // The corner cross removes its picture instead of opening it.
        let actions = opened(&mut app, start + egui::vec2(62.0, 10.0));
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::RemovePending(0))),
            "the cross removes the first tile: {actions:?}"
        );
        assert!(
            actions
                .iter()
                .all(|action| !matches!(action, Action::PreviewPendingPicture(_))),
            "the cross does not open the editor: {actions:?}"
        );
    }

    /// A displayable picture tile opens the preview, never the cropper
    /// directly; crop eligibility is the preview's Crop button and the
    /// EditPicture guard's business. A HEIC tile stays inert: no loader
    /// here decodes it, so a preview would only show an error.
    #[test]
    fn a_tile_click_opens_the_preview_never_the_cropper() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.stage(crate::app::Pending::File(std::path::PathBuf::from(
            "/fixture/clip.gif",
        )));
        app.stage(crate::app::Pending::File(std::path::PathBuf::from(
            "/fixture/photo.heic",
        )));
        app.stage(crate::app::Pending::File(std::path::PathBuf::from(
            "/fixture/photo.png",
        )));
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let origin = std::cell::Cell::new(egui::Pos2::ZERO);
        let run = |app: &mut App, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 120.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    origin.set(ui.cursor().min);
                    pending_strip(app, ui);
                },
            );
            output.textures_delta.clear();
        };
        run(&mut app, vec![]);
        let click = |at: egui::Pos2| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        // GIF: previewable but not croppable. HEIC: not even displayable.
        // PNG: previewable and croppable.
        let start = origin.get();
        for (tile, previewable) in [(0.0, true), (72.0 + 8.0, false), (2.0 * (72.0 + 8.0), true)] {
            run(&mut app, click(start + egui::vec2(tile + 36.0, 36.0)));
            assert!(
                app.actions
                    .iter()
                    .all(|action| !matches!(action, Action::EditPicture(_))),
                "a tile opened the cropper directly: {:?}",
                app.actions
            );
            assert_eq!(
                app.actions
                    .iter()
                    .any(|action| matches!(action, Action::PreviewPendingPicture(_))),
                previewable,
                "tile {tile}: {:?}",
                app.actions
            );
            app.actions.clear();
        }
    }
}

/// Pending attachment tiles above the composer.
fn pending_strip(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.conversation_palette();
    let tile = 72.0;
    let mut remove = None;
    let mut open = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (index, item) in app.pending.iter_mut().enumerate() {
            // A picture opens its preview; the preview's Crop button decides
            // whether it can be cropped. Anything else does not pretend to
            // be clickable.
            let previewable = crate::ui::pending_picture_preview::is_picture(&item.item);
            let sense = if previewable {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(tile), sense);
            if ui.is_rect_visible(rect) {
                // Lifted off the chat as the composer is, with a bubble's
                // corners.
                let radius = CornerRadius::same(widgets::BUBBLE_RADIUS);
                ui.painter()
                    .add(palette.raised_shadow().as_shape(rect, radius));
                ui.painter().rect_filled(
                    rect.translate(vec2(0.0, -theme::RAISED_EDGE)),
                    radius,
                    palette.raised_edge(palette.surface),
                );
                ui.painter().rect_filled(rect, radius, palette.surface);
                // A document shows as the file it arrives as, even a picture.
                let document = matches!(item.item, crate::app::Pending::Document(_));
                match &mut item.item {
                    crate::app::Pending::Picture {
                        width,
                        height,
                        rgba,
                        texture,
                    } => {
                        let handle = texture.get_or_insert_with(|| {
                            // Limit thumbnails to the GPU's maximum texture size.
                            let image = if *width > 1024 || *height > 1024 {
                                let scale = 1024.0 / (*width).max(*height) as f32;
                                let (w, h) = (
                                    ((*width as f32 * scale) as u32).max(1),
                                    ((*height as f32 * scale) as u32).max(1),
                                );
                                match image::RgbaImage::from_raw(
                                    *width as u32,
                                    *height as u32,
                                    rgba.to_vec(),
                                ) {
                                    Some(full) => {
                                        let small = image::imageops::resize(
                                            &full,
                                            w,
                                            h,
                                            image::imageops::FilterType::Triangle,
                                        );
                                        egui::ColorImage::from_rgba_unmultiplied(
                                            [w as usize, h as usize],
                                            &small,
                                        )
                                    }
                                    None => egui::ColorImage::example(),
                                }
                            } else {
                                egui::ColorImage::from_rgba_unmultiplied([*width, *height], rgba)
                            };
                            ui.ctx().load_texture(
                                format!("pending-picture-{index}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        });
                        // Preserve aspect ratio while filling the tile.
                        let side = tile - 8.0;
                        let scale =
                            (side / (*width).max(1) as f32).min(side / (*height).max(1) as f32);
                        let fitted = vec2(*width as f32 * scale, *height as f32 * scale);
                        let inner = Rect::from_center_size(rect.center(), fitted);
                        egui::Image::from_texture((handle.id(), fitted))
                            .corner_radius(6.0)
                            .paint_at(ui, inner);
                    }
                    crate::app::Pending::File(path) | crate::app::Pending::Document(path) => {
                        if (!document
                            || app.attachment_kinds.get(&item.id)
                                == Some(&crate::backend::MediaKind::Sticker))
                            && crate::app::Pending::is_picture_file(path)
                        {
                            widgets::file_image(ui, path)
                                .fit_to_exact_size(Vec2::splat(tile - 8.0))
                                .corner_radius(6.0)
                                .paint_at(ui, rect.shrink(4.0));
                        } else {
                            let icon = Rect::from_center_size(
                                rect.center() - vec2(0.0, 10.0),
                                Vec2::splat(24.0),
                            );
                            theme::paint_icon(ui, Icon::FileText, icon, 22.0, palette.secondary);
                            let name = match app.attachment_kinds.get(&item.id) {
                                Some(crate::backend::MediaKind::Gif) => {
                                    Some(crate::i18n::gettext(app.locale, "GIF").into_owned())
                                }
                                Some(crate::backend::MediaKind::Sticker) => {
                                    Some(crate::i18n::gettext(app.locale, "Sticker").into_owned())
                                }
                                None => None,
                            }
                            .unwrap_or_else(|| {
                                path.file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            });
                            let line = widgets::line(
                                ui,
                                &name,
                                theme::regular(10.5),
                                palette.text,
                                tile - 8.0,
                                1,
                            );
                            line.paint(
                                ui,
                                egui::pos2(
                                    rect.center().x - line.size().x / 2.0,
                                    rect.bottom() - 18.0,
                                ),
                                palette.text,
                            );
                        }
                    }
                }
                if previewable && response.hovered() {
                    // A picture that opens its preview says so, rather than
                    // looking like every other tile.
                    let dim = palette.shadow.gamma_multiply(1.4);
                    ui.painter().rect_filled(rect, radius, dim);
                    theme::paint_icon(
                        ui,
                        Icon::Eye,
                        Rect::from_center_size(rect.center(), Vec2::splat(22.0)),
                        20.0,
                        palette.text,
                    );
                }
                // Remove button in the corner.
                let close =
                    Rect::from_center_size(rect.right_top() + vec2(-10.0, 10.0), Vec2::splat(18.0));
                let close_response =
                    ui.interact(close, ui.id().with(("unstage", item.id)), Sense::click());
                ui.painter()
                    .circle_filled(close.center(), 9.0, palette.overlay);
                theme::paint_icon(ui, Icon::X, close, 12.0, palette.text);
                if close_response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    remove = Some(index);
                } else if response.clicked() {
                    open = Some(item.id);
                }
            }
        }
    });
    if let Some(index) = remove {
        app.actions.push(Action::RemovePending(index));
    }
    if let Some(target) = open {
        app.actions.push(Action::PreviewPendingPicture(target));
    }
    ui.add_space(4.0);
}

/// Whether the open chat has a pending Send Later item: `Some((false, n))` for
/// one-time schedules, `Some((true, n))` when a repeating series is among the
/// `n` pending.
/// Asks for the queue when it is missing or stale, so the icon is right after
/// a restart or a failed refresh.
pub(crate) fn schedule_indicator(app: &mut App, chat: &Chat) -> Option<(bool, usize)> {
    use crate::scheduler::State;
    if app.scheduled_refresh_due() {
        app.actions.push(Action::RefreshScheduled);
    }
    app.scheduled_messages.as_ref()?;
    let pending: Vec<_> = app
        .scheduled_messages
        .iter()
        .flatten()
        .filter(|item| {
            item.chat_id == chat.id
                && matches!(
                    item.state,
                    State::Scheduled
                        | State::Sending
                        | State::Failed
                        | State::Missed
                        | State::Uncertain
                )
        })
        .collect();
    if pending.is_empty() {
        None
    } else {
        Some((
            pending.iter().any(|item| item.repeat.is_some()),
            pending.len(),
        ))
    }
}

/// The schedule mark beside Send: a clock for a one-time send, the
/// refresh arrows for a repeating one. It opens the Send Later queue.
fn schedule_button(app: &App, ui: &mut egui::Ui, recurring: bool, count: usize) -> egui::Response {
    let palette = app.conversation_palette();
    let label = if recurring {
        "A repeating message is scheduled in this chat"
    } else {
        "A message is scheduled in this chat"
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(TOOL_HIT), Sense::click());
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, TOOL_HIT / 2.0);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || response.has_focus();
        let fill = if hovered {
            palette.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .circle_filled(rect.center(), TOOL_HIT / 2.0, fill);
        let icon = if recurring {
            Icon::Refresh
        } else {
            Icon::Clock
        };
        theme::paint_icon(ui, icon, rect, TOOL_ICON, palette.secondary);
        // How many are waiting, small at the icon's lower right.
        ui.painter().text(
            rect.right_bottom() - vec2(4.0, 5.0),
            Align2::RIGHT_BOTTOM,
            count.to_string(),
            theme::semibold(10.5),
            palette.accent,
        );
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    composer_tooltip(ui, &response, label, palette.secondary);
    response
}

/// A photo's view-once choice stays beside its caption and Send, with the
/// same dashed-circle mark as on the phone. Its state is exposed to readers
/// and keyboard users as a checkbox, even though it is drawn as an icon.
fn view_once_button(app: &App, ui: &mut egui::Ui) -> egui::Response {
    let palette = app.conversation_palette();
    let selected = app.pending_view_once;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(TOOL_HIT), Sense::click());
    theme::reveal_focus(&response);
    theme::focus_outline(ui, response.id, rect, TOOL_HIT / 2.0);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            selected,
            crate::i18n::gettext(app.locale, "View once"),
        )
    });
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || response.has_focus();
        let fill = if selected {
            if hovered {
                palette.accent_hover
            } else {
                palette.accent
            }
        } else if hovered {
            palette.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .circle_filled(rect.center(), TOOL_HIT / 2.0, fill);
        let color = if selected {
            palette.on_accent
        } else {
            palette.secondary
        };
        theme::paint_icon(ui, Icon::ViewOnce, rect, TOOL_ICON, color);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    composer_tooltip(
        ui,
        &response,
        &crate::i18n::gettext(
            app.locale,
            "The recipient can open this photo only once, on their phone.",
        ),
        palette.secondary,
    );
    response
}

#[cfg(test)]
mod copy_url_tests {
    #[test]
    fn copies_source_targets_for_named_standalone_and_multiple_links() {
        let url = "https://example.com/a_b_c?one=1&two=2#anchor";
        assert_eq!(super::copyable_urls(url), vec![url]);
        assert_eq!(super::copyable_urls(&format!("Title ({url})")), vec![url]);
        assert_eq!(
            super::copyable_urls(&format!("Title ({url}) and https://other.com")),
            vec![url, "https://other.com"]
        );
        assert!(super::copyable_urls("No web link; email person@example.com").is_empty());
    }
}

#[cfg(test)]
mod card_width_tests {
    use super::*;

    #[test]
    fn cards_round_up_in_shared_steps_and_stop_at_the_viewport() {
        for (natural, cap, expected) in [
            (0.0, 800.0, 320.0),
            (319.0, 800.0, 320.0),
            (320.0, 800.0, 320.0),
            (320.1, 800.0, 400.0),
            (400.0, 800.0, 400.0),
            (400.1, 800.0, 480.0),
            (480.0, 800.0, 480.0),
            (481.0, 800.0, 560.0),
            (620.0, 650.0, 640.0),
            (641.0, 650.0, 650.0),
            (1000.0, 650.0, 650.0),
            (350.0, 375.0, 375.0),
            (10.0, 250.0, 250.0),
            (500.0, 0.0, 0.0),
        ] {
            assert_eq!(
                stepped_card_width(natural, cap),
                expected,
                "natural {natural}, cap {cap}"
            );
        }
    }
}

#[cfg(test)]
mod long_body_prefix_tests {
    use super::*;

    #[test]
    fn a_huge_many_line_body_is_cut_at_a_line_boundary_and_counts_the_rest() {
        let text = (0..2000)
            .map(|index| format!("line {index}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (prefix, hidden) = long_body_prefix(&text).expect("2000 lines is long");
        assert_eq!(prefix.lines().count(), LONG_BODY_PREFIX_LINES);
        assert!(
            text.starts_with(prefix),
            "the prefix is the start of the text"
        );
        assert_eq!(hidden, 2000 - LONG_BODY_PREFIX_LINES);
    }

    #[test]
    fn a_short_body_is_laid_out_whole() {
        // Positive control for the cases above: the cut is not unconditional.
        let text = (0..200).map(|_| "x").collect::<Vec<_>>().join("\n");
        assert!(long_body_prefix(&text).is_none());
        assert!(long_body_prefix("hello").is_none());
    }

    #[test]
    fn one_enormous_line_is_cut_on_a_character_boundary() {
        let text = "äö€😀".repeat(30_000);
        let (prefix, _) = long_body_prefix(&text).expect("a huge line is long");
        assert!(prefix.len() <= LONG_BODY_PREFIX_BYTES);
        assert!(!prefix.is_empty());
        assert!(text.starts_with(prefix));
    }
}

#[cfg(test)]
mod player_save_button_tests {
    use super::*;

    /// One frame of the video player bar over a paused clip.
    fn controls_frame(
        ctx: &egui::Context,
        player: &crate::video::Player,
        status: &crate::video::Status,
        path: &Path,
        expanded: bool,
        events: Vec<egui::Event>,
        actions: &mut Vec<Action>,
    ) {
        sized_controls_frame(
            ctx,
            player,
            status,
            path,
            vec2(320.0, 180.0),
            expanded,
            events,
            actions,
        );
    }

    /// One frame of the video player bar over a clip shown at `size`.
    #[allow(clippy::too_many_arguments)]
    fn sized_controls_frame(
        ctx: &egui::Context,
        player: &crate::video::Player,
        status: &crate::video::Status,
        path: &Path,
        size: Vec2,
        expanded: bool,
        events: Vec<egui::Event>,
        actions: &mut Vec<Action>,
    ) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| {
                video_controls(
                    ui,
                    &VideoControls {
                        player,
                        locale: crate::i18n::Locale::English,
                        accent: Color32::WHITE,
                        expanded,
                    },
                    "message-1",
                    path,
                    egui::Rect::from_min_size(egui::Pos2::ZERO, size),
                    status,
                    actions,
                );
            },
        );
        output.textures_delta.clear();
    }

    /// How many points along the player bar of a clip shown at `size`
    /// seek when clicked.
    fn seekable_width(size: Vec2) -> usize {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let player = crate::video::Player::new(crate::backend::Waker::default());
        let status = crate::video::Status {
            state: crate::video::State::Paused,
            position: std::time::Duration::from_secs(12),
            total: std::time::Duration::from_secs(45),
            frame: None,
        };
        let path = std::path::PathBuf::from("demo/clip.mp4");
        let mut seekable = 0;
        for x in 0..size.x as usize {
            let at = pos2(x as f32 + 0.5, size.y - 16.0);
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let mut actions = Vec::new();
            for events in [
                vec![egui::Event::PointerMoved(at), press(true)],
                vec![press(false)],
                vec![egui::Event::PointerGone],
            ] {
                sized_controls_frame(
                    &ctx,
                    &player,
                    &status,
                    &path,
                    size,
                    false,
                    events,
                    &mut actions,
                );
            }
            if actions
                .iter()
                .any(|action| matches!(action, Action::SeekVideo { .. }))
            {
                seekable += 1;
            }
        }
        seekable
    }

    /// A video filmed upright on a phone (9:16) keeps a seek bar wide enough
    /// to aim at beside the save button, as a widescreen one does. The sizes
    /// are the video's own in the widest bubble and in the 248-point bubble
    /// the demo gives it in a 1180-point window.
    #[test]
    fn an_upright_video_keeps_a_usable_seek_bar() {
        for limit in [PICTURE_WIDTH, 248.0] {
            let tallest = PICTURE_HEIGHT.min(limit * 1.3);
            for (label, width, height) in [
                ("portrait 9:16", 720.0, 1280.0),
                ("landscape 16:9", 1280.0, 720.0),
            ] {
                let size = fit_picture(width, height, limit, tallest);
                let seekable = seekable_width(size);
                assert!(
                    seekable >= 40,
                    "{label} at {size:?}: only {seekable} points of the bar seek"
                );
            }
        }
    }

    /// The player bar of a video in its bubble offers saving the clip
    /// without the message menu; covering the window, the viewer's own
    /// toolbar already carries the same button, so the bar keeps its
    /// sound switch there instead.
    #[test]
    fn the_video_player_bar_saves_the_clip_without_the_message_menu() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let player = crate::video::Player::new(crate::backend::Waker::default());
        let status = crate::video::Status {
            state: crate::video::State::Paused,
            position: std::time::Duration::from_secs(2),
            total: std::time::Duration::from_secs(5),
            frame: None,
        };
        let path = std::path::PathBuf::from("demo/clip.mp4");
        // The bar's rightmost button fills the window 18 points from the
        // edge; the save button sits one 26-point button to its left, where
        // the sound switch lies on the bar without one.
        let save = pos2(320.0 - 46.0, 180.0 - 16.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: save,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = Vec::new();
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            false,
            Vec::new(),
            &mut actions,
        );
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            false,
            vec![egui::Event::PointerMoved(save), press(true)],
            &mut actions,
        );
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            false,
            vec![press(false)],
            &mut actions,
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                Action::SaveAttachmentAs { path: saved, name }
                    if *saved == path && name == "clip.mp4"
            )),
            "the save button saves the playing clip, got {actions:?}"
        );

        let mut actions = Vec::new();
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            true,
            Vec::new(),
            &mut actions,
        );
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            true,
            vec![egui::Event::PointerMoved(save), press(true)],
            &mut actions,
        );
        controls_frame(
            &ctx,
            &player,
            &status,
            &path,
            true,
            vec![press(false)],
            &mut actions,
        );
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::SaveAttachmentAs { .. })),
            "the full-window viewer keeps saving in its own toolbar, got {actions:?}"
        );
    }
}
