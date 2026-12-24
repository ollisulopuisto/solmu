//! A letter on every message in view, to pick one from the keyboard. The
//! letter opens the reaction bar on its message, whose keys do the rest.
//! The idea is beepertui's (see README's credits).
use crate::{
    app::App,
    model::{Content, Message},
    theme,
};
use egui::{Event, Id, Key, Modifiers, Rect, vec2};

/// The newest message gets the first one: the home row, then the row above
/// and the row below it.
const LETTERS: [Key; 26] = [
    Key::A,
    Key::S,
    Key::D,
    Key::F,
    Key::G,
    Key::H,
    Key::J,
    Key::K,
    Key::L,
    Key::Q,
    Key::W,
    Key::E,
    Key::R,
    Key::T,
    Key::Y,
    Key::U,
    Key::I,
    Key::O,
    Key::P,
    Key::Z,
    Key::X,
    Key::C,
    Key::V,
    Key::B,
    Key::N,
    Key::M,
];
const SIZE: f32 = 22.0;

/// Which message each letter means. It does not change while the letters
/// show, also when new messages arrive.
#[derive(Clone)]
struct Labels {
    account: String,
    owner: String,
    /// The composer was in use, so typing goes on there afterwards.
    composing: bool,
    messages: Vec<(Key, String, String)>,
}
fn id() -> Id {
    Id::new("message-labels")
}
fn labels(ctx: &egui::Context) -> Option<Labels> {
    ctx.data(|d| d.get_temp::<Labels>(id()))
}
pub(crate) fn is_open(ctx: &egui::Context) -> bool {
    labels(ctx).is_some()
}
pub(crate) fn close(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Labels>(id()));
}
fn message<'a>(app: &'a App, chat: &str, message: &str) -> Option<&'a Message> {
    app.conversations.get(chat)?.message(message)
}

/// The menu command, which on macOS is also the shortcut's only way here.
pub(crate) fn toggle(app: &App, ctx: &egui::Context) {
    if is_open(ctx) {
        close(ctx);
        ctx.request_repaint();
    } else {
        open(app, ctx);
    }
}

/// Puts the letters on the messages in view.
pub(crate) fn open(app: &App, ctx: &egui::Context) {
    // The bar the letters lead to belongs to the chat, not to a thread.
    if !super::message_key_menu::may_open(app, ctx) || super::reply_threads::owns(app, ctx) {
        return;
    }
    let Some(owner) = app.open_chat.clone() else {
        return;
    };
    let mut shown: Vec<(Rect, &Message)> = super::message_key_menu::shown_messages(app)
        .filter(|m| !matches!(m.content, Content::Revoked | Content::Call { .. }))
        .filter(|m| app.chat(&m.chat).is_some_and(|chat| chat.can_send()))
        .filter(|m| super::conversation::in_view(ctx, m))
        .filter_map(|m| Some((super::reply_threads::bubble_rect(ctx, m)?, m)))
        .collect();
    shown.sort_by(|(a, _), (b, _)| b.bottom().total_cmp(&a.bottom()));
    let messages: Vec<_> = LETTERS
        .into_iter()
        .zip(shown)
        .map(|(key, (_, m))| (key, m.chat.clone(), m.id.clone()))
        .collect();
    if messages.is_empty() {
        return;
    }
    super::conversation::dismiss_reaction_bar(ctx);
    let account = app.account().id.0.clone();
    let composing = ctx.memory(|m| m.has_focus(Id::new("composer-text")));
    ctx.data_mut(|d| {
        d.insert_temp(
            id(),
            Labels {
                account,
                owner,
                composing,
                messages,
            },
        )
    });
    ctx.request_repaint();
}

/// Runs before the composer, so that the letter is not typed. A chord takes
/// the letters away and still does what it always does.
pub(crate) fn keyboard(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(labels) = labels(ctx) else {
        return false;
    };
    if !super::message_key_menu::may_open(app, ctx)
        || app.account().id.0 != labels.account
        || app.open_chat.as_ref() != Some(&labels.owner)
        || super::reply_threads::owns(app, ctx)
    {
        close(ctx);
        return false;
    }
    let mut picked = None;
    let pressed = ctx.input(|input| input.pointer.any_pressed());
    let mut done = pressed;
    let mut chord = false;
    ctx.input_mut(|input| {
        input.events.retain(|event| match event {
            Event::Text(_) | Event::Ime(_) => false,
            Event::MouseWheel { .. } | Event::Paste(_) | Event::Cut | Event::Copy => {
                done = true;
                true
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !super::hover_actions::is_modifier_key(*key) => {
                done = true;
                if super::keys::labels_messages(*key, *modifiers) {
                    return false;
                }
                if !modifiers.matches_exact(Modifiers::NONE)
                    && !modifiers.matches_exact(Modifiers::SHIFT)
                {
                    chord = true;
                    return true;
                }
                picked = labels.messages.iter().find(|(letter, ..)| letter == key);
                false
            }
            _ => true,
        });
    });
    if done {
        close(ctx);
        // Escape has already taken the focus.
        app.focus_composer |= labels.composing && !pressed;
        ctx.request_repaint();
    }
    if let Some((_, chat, message)) = picked {
        super::message_key_menu::open_target(app, ctx, chat.clone(), message.clone(), false);
    }
    !chord
}

/// Draws the letters over the messages, on the corner towards the middle of
/// the chat.
pub(crate) fn paint(app: &App, ctx: &egui::Context, viewport: Rect) {
    let Some(labels) = labels(ctx) else {
        return;
    };
    let palette = app.conversation_palette();
    let layer = egui::LayerId::new(egui::Order::Foreground, id());
    let painter = ctx.layer_painter(layer).with_clip_rect(viewport);
    let mut seen = false;
    for (key, chat, id) in &labels.messages {
        let Some((message, bubble)) = message(app, chat, id)
            .and_then(|m| Some((m, super::reply_threads::bubble_rect(ctx, m)?)))
            .filter(|(_, bubble)| bubble.intersects(viewport))
        else {
            continue;
        };
        seen = true;
        // Far enough out to leave the message's text clear.
        let corner = if message.from_me {
            bubble.left_top() - vec2(2.0, 0.0)
        } else {
            bubble.right_top() + vec2(2.0, 0.0)
        };
        let top = viewport.top() + SIZE / 2.0 + 2.0;
        let center = egui::pos2(corner.x, (corner.y + 4.0).max(top));
        let rect = Rect::from_center_size(center, vec2(SIZE, SIZE));
        painter.rect(
            rect,
            theme::RADIUS_SMALL,
            palette.surface_active,
            egui::Stroke::new(1.0, super::conversation::quiet_line(&palette)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            key.name(),
            theme::semibold(13.0),
            palette.text,
        );
    }
    // Letters nobody can see must not take the next key.
    if !seen {
        close(ctx);
    }
}
