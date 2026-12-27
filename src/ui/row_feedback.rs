//! What a chat's row in the list does when something happens to it. A row
//! that leaves the list says why in the place where it stood: a strip that
//! stands still long enough to be read, leaves to the left, and lets the gap
//! close. A new mark leaps up large and lands at its own size. Nothing waits
//! for it: the chat is out of the list from the start, and only this drawing
//! of it remains.

use egui::{Rect, Sense, Vec2, pos2, vec2};

use super::widgets;
use crate::app::App;
use crate::model::{Chat, ChatId};
use crate::theme::{self, Icon, Palette};

/// How long a strip's words stand still.
const HOLD: f64 = 0.54;
/// How long the strip takes to leave.
const WIPE: f64 = 0.28;
/// How long the gap takes to close; it starts a little before the strip has
/// left.
const CLOSE: f64 = 0.2;
const CLOSE_AT: f64 = HOLD + WIPE - 0.08;
/// How long a strip lives.
const STRIP: f64 = CLOSE_AT + CLOSE;
/// How long the strip's icon takes to settle.
const SETTLE: f64 = 0.28;
/// How much of its colour a strip takes on over the list's background.
const TINT: f32 = 0.38;
/// How long a new mark leaps, and how large it gets.
const LEAP: f64 = 0.62;
const LEAP_SIZE: f32 = 2.8;
/// How long a cleared mark takes to go.
const GO: f64 = 0.26;
/// The chats remembered above a leaving row, to place it by. More than a
/// window shows.
const ABOVE: usize = 48;

/// Why a row left the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Archived,
    Unarchived,
    /// Its last mark was cleared, in the list of the marked.
    Cleared,
    /// It was taken out of the favorites, in the list of those.
    Unfavorited,
}

impl Why {
    fn icon(self) -> Icon {
        match self {
            Self::Archived => Icon::Archive,
            Self::Unarchived => Icon::MessageCircle,
            Self::Cleared => Icon::Bookmark,
            Self::Unfavorited => Icon::Heart,
        }
    }

    fn words(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Archived => crate::i18n::gettext(locale, "Archived"),
            Self::Unarchived => crate::i18n::gettext(locale, "Unarchived"),
            Self::Cleared => crate::i18n::gettext(locale, "Cleared"),
            Self::Unfavorited => crate::i18n::gettext(locale, "Not a favorite"),
        }
    }

    fn color(self, palette: &Palette) -> egui::Color32 {
        match self {
            Self::Archived => palette.archived(),
            Self::Unarchived | Self::Cleared | Self::Unfavorited => palette.secondary,
        }
    }
}

/// The list a row left: its strip is not shown in another.
pub(crate) type View = (bool, crate::model::ChatFilter, crate::model::ListMode);

/// A row that has left the list, while its place still says so.
#[derive(Clone, Debug)]
pub struct Leaving {
    pub chat: ChatId,
    pub why: Why,
    /// The UI clock when it left.
    pub since: f64,
    /// The chats that stood above it, nearest first.
    above: Vec<ChatId>,
    view: View,
}

impl Leaving {
    /// `chat` leaving a list that showed `shown`.
    pub(crate) fn new(chat: ChatId, why: Why, since: f64, shown: &[ChatId], view: View) -> Self {
        let place = shown.iter().position(|id| *id == chat).unwrap_or(0);
        let above = shown[..place].iter().rev().take(ABOVE).cloned().collect();
        Self {
            chat,
            why,
            since,
            above,
            view,
        }
    }

    /// Puts the leaving rows of `view` back where they stood among `chats`.
    pub(crate) fn place<'a>(
        leaving: &[Self],
        view: View,
        chats: &mut Vec<&'a Chat>,
        find: impl Fn(&str) -> Option<&'a Chat>,
    ) {
        for row in leaving.iter().filter(|row| row.view == view) {
            let Some(chat) = find(&row.chat) else {
                continue;
            };
            let at = row
                .above
                .iter()
                .find_map(|above| chats.iter().position(|chat| chat.id == *above));
            chats.insert(at.map_or(0, |at| at + 1), chat);
        }
    }
}

/// A mark a row can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    NeedsMe,
    Favorite,
}

/// A mark that was just set or cleared.
#[derive(Clone, Debug)]
pub struct Leap {
    pub chat: ChatId,
    pub mark: Mark,
    pub set: bool,
    /// The UI clock when it changed.
    pub since: f64,
}

/// How far a strip has come: how much of it has left, and how much of its
/// row's height is closed.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Phase {
    wiped: f32,
    closed: f32,
}

fn phase(elapsed: f64) -> Phase {
    let part = |from: f64, long: f64| ((elapsed - from) / long).clamp(0.0, 1.0) as f32;
    Phase {
        wiped: egui::emath::easing::cubic_in_out(part(HOLD, WIPE)),
        closed: egui::emath::easing::cubic_out(part(CLOSE_AT, CLOSE)),
    }
}

/// Drops what has run its course, and asks for the frames the rest needs. A
/// strip that stands still needs none.
pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
    if app.leaving.is_empty() && app.leaps.is_empty() {
        return;
    }
    let now = ctx.input(|input| input.time);
    let still = app.reduces_motion();
    let strip = if still { HOLD } else { STRIP };
    app.leaving.retain(|row| now - row.since < strip);
    app.leaps
        .retain(|leap| !still && now - leap.since < if leap.set { LEAP } else { GO });
    if !app.leaps.is_empty() {
        ctx.request_repaint();
    }
    for row in &app.leaving {
        let elapsed = now - row.since;
        if !still && (elapsed < SETTLE || elapsed >= HOLD) {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after_secs((HOLD - elapsed).max(0.0) as f32);
        }
    }
}

/// The part of its height the row of `chat` has given up, if it is leaving.
pub(crate) fn closed(app: &App, ctx: &egui::Context, chat: &str) -> f32 {
    let Some(row) = app.leaving.iter().find(|row| row.chat == chat) else {
        return 0.0;
    };
    if app.reduces_motion() {
        return 0.0;
    }
    phase(ctx.input(|input| input.time) - row.since).closed
}

/// Draws the strip of `chat` in place of its row, if it is leaving.
pub(crate) fn strip(
    app: &App,
    ui: &mut egui::Ui,
    chat: &str,
    height: f32,
) -> Option<egui::Response> {
    let row = app.leaving.iter().find(|row| row.chat == chat)?;
    let palette = &app.palette;
    let elapsed = ui.input(|input| input.time) - row.since;
    let still = app.reduces_motion();
    let phase = if still { phase(0.0) } else { phase(elapsed) };
    let width = ui.available_width();
    let (space, response) =
        ui.allocate_exact_size(vec2(width, height * (1.0 - phase.closed)), Sense::hover());
    let whole = Rect::from_min_size(space.min, vec2(width, height));
    let card = widgets::row_card(whole);
    let mut seen = space;
    seen.max.x = card.right() - card.width() * phase.wiped;
    if phase.wiped >= 1.0 {
        return Some(response);
    }
    let painter = ui.painter().with_clip_rect(seen.intersect(ui.clip_rect()));
    painter.rect_filled(
        card,
        egui::CornerRadius::same(widgets::CARD_RADIUS),
        theme::blend(palette.panel, row.why.color(palette), TINT),
    );
    let settled = if still {
        1.0
    } else {
        settle((elapsed / SETTLE).clamp(0.0, 1.0) as f32)
    };
    // Where the row's picture and name stood.
    let icon = Rect::from_center_size(
        pos2(whole.left() + 38.0, whole.center().y),
        Vec2::splat(22.0 * settled),
    );
    let mut clipped = ui.new_child(egui::UiBuilder::new().max_rect(whole));
    clipped.set_clip_rect(painter.clip_rect());
    row.why
        .icon()
        .image(palette.text, 22.0)
        .paint_at(&clipped, icon);
    let left = whole.left() + 76.0;
    let words = widgets::line(
        ui,
        &row.why.words(app.locale),
        theme::semibold(14.5),
        palette.text,
        (whole.right() - 14.0 - left).max(0.0),
        1,
    );
    let top = whole.center().y - words.size().y / 2.0;
    words.paint(&clipped, pos2(left, top), palette.text);
    Some(response)
}

/// The size of a strip's icon while it settles: up from three fifths, a
/// little past its own size, and back.
fn settle(t: f32) -> f32 {
    let back = 1.7;
    let left = t - 1.0;
    0.6 + 0.4 * (1.0 + (back + 1.0) * left.powi(3) + back * left.powi(2))
}

/// How a mark is drawn on a row that has it or not: its scale across and
/// down, or `None` when there is nothing to draw.
pub(crate) fn mark(
    app: &App,
    ctx: &egui::Context,
    chat: &str,
    mark: Mark,
    has: bool,
) -> Option<Vec2> {
    let leap = app
        .leaps
        .iter()
        .find(|leap| leap.chat == chat && leap.mark == mark && leap.set == has);
    let Some(leap) = leap.filter(|_| !app.reduces_motion()) else {
        return has.then_some(Vec2::splat(1.0));
    };
    let elapsed = ctx.input(|input| input.time) - leap.since;
    if has {
        Some(leaping((elapsed / LEAP).clamp(0.0, 1.0) as f32))
    } else {
        let left = going((elapsed / GO).clamp(0.0, 1.0) as f32);
        (left > 0.0).then_some(Vec2::splat(left))
    }
}

/// Up, a moment at the top, down, and a small squash on landing.
fn leaping(t: f32) -> Vec2 {
    const UP: f32 = 0.28;
    const FALL: f32 = 0.48;
    const LAND: f32 = 0.76;
    if t < UP {
        let up = egui::emath::easing::cubic_out(t / UP);
        Vec2::splat(egui::lerp(0.4..=LEAP_SIZE, up))
    } else if t < FALL {
        Vec2::splat(LEAP_SIZE)
    } else if t < LAND {
        let down = ((t - FALL) / (LAND - FALL)).powi(2);
        Vec2::splat(egui::lerp(LEAP_SIZE..=1.0, down))
    } else {
        let squash = ((t - LAND) / (1.0 - LAND) * std::f32::consts::PI).sin();
        vec2(1.0 + 0.16 * squash, 1.0 - 0.16 * squash)
    }
}

/// A cleared mark swells a little and is gone.
fn going(t: f32) -> f32 {
    if t < 0.3 {
        1.0 + t
    } else {
        1.3 * (1.0 - (t - 0.3) / 0.7)
    }
}

/// `rest` at `scale`, moved inside `row` where it would leave it.
pub(crate) fn scaled(rest: Rect, scale: Vec2, row: Rect) -> Rect {
    let large = Rect::from_center_size(rest.center(), rest.size() * scale);
    let right = (row.left() - large.left()).max(0.0) - (large.right() - row.right()).max(0.0);
    large.translate(vec2(right, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_can_be_read_before_it_leaves_and_leaves_before_the_gap_is_closed() {
        let still = Phase {
            wiped: 0.0,
            closed: 0.0,
        };
        assert_eq!(phase(0.0), still);
        assert_eq!(phase(0.5), still, "readable for half a second");
        let leaving = phase(HOLD + WIPE / 2.0);
        assert!(leaving.wiped > 0.4 && leaving.wiped < 0.6);
        assert_eq!(leaving.closed, 0.0, "the gap waits for the strip");
        assert_eq!(phase(STRIP).closed, 1.0);
        assert_eq!(phase(STRIP).wiped, 1.0);
    }

    #[test]
    fn a_leap_and_its_end_meet_the_mark_at_its_own_size() {
        assert_eq!(leaping(0.4), Vec2::splat(LEAP_SIZE));
        let landed = leaping(1.0);
        assert!((landed - Vec2::splat(1.0)).length() < 0.001, "{landed:?}");
        assert_eq!(going(0.0), 1.0);
        assert!(going(1.0).abs() < 0.001);
        assert!((settle(1.0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn a_leaping_mark_stays_inside_its_row() {
        let row = Rect::from_min_size(pos2(50.0, 0.0), vec2(300.0, 72.0));
        let heart = Rect::from_center_size(pos2(58.0, 36.0), Vec2::splat(10.0));
        let large = scaled(heart, Vec2::splat(LEAP_SIZE), row);
        assert_eq!(large.left(), row.left());
        assert_eq!(scaled(heart, Vec2::splat(1.0), row), heart);
    }
}
