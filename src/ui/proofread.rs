//! Punakynä's suggestions in the composer: a wavy underline under each, in
//! its severity's colour, and a popup with its message and replacements when
//! the underlined word is clicked. Nothing changes the text until one of
//! those replacements is clicked.

use std::ops::Range;
use std::time::Instant;

use egui::{Color32, Pos2, Rect, Stroke, pos2};

use crate::app::App;
use crate::proofread::{Severity, Suggestion};
use crate::theme::{self, Palette};

use super::widgets;

/// How tall the wave under a word is, from the bottom of its line box.
const WAVE: f32 = 2.0;
/// How far apart the wave's peaks are.
const WAVE_STEP: f32 = 2.0;
/// The most replacements a popup offers.
const MAX_CHOICES: usize = 6;
/// The popup's widest text.
const POPUP_WIDTH: f32 = 280.0;

/// One underlined row of a suggestion.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Underline {
    /// The suggestion's place in the answer.
    pub index: usize,
    /// The composer's `char` range it covers.
    pub range: Range<usize>,
    /// The glyphs on this row: clicking here opens the popup.
    pub word: Rect,
    /// Where the wave is drawn.
    pub line: Rect,
    pub color: Color32,
}

/// The underlines drawn in the last frame, for tests.
pub(crate) fn underlines_id() -> egui::Id {
    egui::Id::new("composer-proofread-underlines")
}

/// The open popup's replacements and where each was drawn, for tests.
pub(crate) fn choices_id() -> egui::Id {
    egui::Id::new("composer-proofread-choices")
}

/// The open popup: its suggestion and the text it belongs to.
fn open_id() -> egui::Id {
    egui::Id::new("composer-proofread-open")
}

/// Before the composer's field is drawn: takes answers, and checks the
/// draft once typing has paused.
pub(crate) fn observe(app: &mut App, ctx: &egui::Context, field: egui::Id, focused: bool) {
    let composing = composing(ctx, field, focused);
    let now = Instant::now();
    if let Some(at) = app
        .proofread
        .frame(app.settings.proofreading, &app.composer, composing, now)
    {
        ctx.request_repaint_after(at.saturating_duration_since(now));
    }
}

/// Whether an input method is composing text in the field. The preedit is
/// in the buffer then, and is neither checked nor underlined.
fn composing(ctx: &egui::Context, field: egui::Id, focused: bool) -> bool {
    let key = field.with("proofread-ime");
    let mut composing = focused && ctx.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if focused {
        ctx.input(|input| {
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        composing = !text.is_empty();
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => composing = false,
                    _ => {}
                }
            }
        });
    }
    ctx.data_mut(|data| data.insert_temp(key, composing));
    composing
}

/// The colour of a suggestion's underline.
pub(crate) fn color(severity: Severity, palette: &Palette) -> Color32 {
    match severity {
        Severity::Error => palette.danger,
        Severity::Warning => palette.warning,
        Severity::Style => palette.accent,
        Severity::Info => palette.secondary,
    }
}

/// Where each suggestion's underline goes in a galley drawn at `origin`:
/// one per row the suggestion spans, under exactly its glyphs.
pub(crate) fn underlines(
    galley: &egui::Galley,
    origin: Pos2,
    text: &str,
    suggestions: &[Suggestion],
    palette: &Palette,
) -> Vec<Underline> {
    let mut marks = Vec::new();
    for (index, suggestion) in suggestions.iter().enumerate() {
        let Some(range) = crate::proofread::char_range(text, suggestion.start, suggestion.end)
        else {
            continue;
        };
        for (_, rect) in crate::bidi::char_bounds_by_row(galley, range.start, range.end) {
            let word = rect.translate(origin.to_vec2());
            let line = Rect::from_min_max(
                pos2(word.left(), word.bottom() - WAVE),
                pos2(word.right(), word.bottom()),
            );
            marks.push(Underline {
                index,
                range: range.clone(),
                word,
                line,
                color: color(suggestion.severity, palette),
            });
        }
    }
    marks
}

/// A zigzag along `line`, like the squiggle under a misspelt word.
fn wave(line: Rect, color: Color32) -> egui::Shape {
    let mut points = Vec::new();
    let mut x = line.left();
    let mut up = false;
    while x < line.right() {
        points.push(pos2(x, if up { line.top() } else { line.bottom() }));
        x += WAVE_STEP;
        up = !up;
    }
    let end = (line.right() - (x - WAVE_STEP)) / WAVE_STEP;
    let y = if up {
        line.bottom() + (line.top() - line.bottom()) * end
    } else {
        line.top() + (line.bottom() - line.top()) * end
    };
    points.push(pos2(line.right(), y));
    if points.len() < 2 {
        return egui::Shape::Noop;
    }
    egui::Shape::line(points, Stroke::new(1.0, color))
}

/// After the composer's field is drawn: underlines its suggestions, opens
/// a suggestion's popup when its word is clicked, and applies the
/// replacement chosen there.
pub(crate) fn decorate(
    app: &mut App,
    ui: &mut egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    palette: &Palette,
) {
    let ctx = ui.ctx().clone();
    let suggestions = app.proofread.suggestions(&app.composer).to_vec();
    let marks = underlines(
        &output.galley,
        output.galley_pos,
        &app.composer,
        &suggestions,
        palette,
    );
    let clip = output.text_clip_rect.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(clip);
    for mark in &marks {
        painter.add(wave(mark.line, mark.color));
    }
    ctx.data_mut(|data| data.insert_temp(underlines_id(), marks.clone()));

    let mut open = ctx
        .data(|data| data.get_temp::<(usize, String)>(open_id()))
        .filter(|(index, text)| *text == app.composer && *index < suggestions.len());
    if !marks.is_empty() && app.proofread.take_popup_request() {
        open = Some((marks[0].index, app.composer.clone()));
    }
    let response = &output.response.response;
    if response.clicked()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        open = marks
            .iter()
            .find(|mark| clip.contains(pointer) && mark.word.contains(pointer))
            .map(|mark| (mark.index, app.composer.clone()));
    }
    let shown = open.as_ref().and_then(|(index, _)| {
        let anchor = marks.iter().find(|mark| mark.index == *index)?.word;
        Some((*index, anchor))
    });
    let Some((index, anchor)) = shown else {
        ctx.data_mut(|data| {
            data.remove::<(usize, String)>(open_id());
            data.remove::<Vec<(String, Rect)>>(choices_id());
        });
        return;
    };
    let suggestion = &suggestions[index];
    let (still_open, chosen) = popup(app, ui, palette, index, anchor, suggestion);
    if let Some(replacement) = chosen {
        if let Some(cursor) = crate::proofread::apply(&mut app.composer, suggestion, &replacement) {
            app.set_composer_cursor(&ctx, cursor);
        }
        // The click on the popup took focus from the field.
        app.focus_composer = true;
        ctx.request_repaint();
    }
    // A replacement changed the text the popup belonged to, so it closes.
    let open = open.filter(|(_, text)| still_open && *text == app.composer);
    ctx.data_mut(|data| match open {
        Some(open) => {
            data.insert_temp(open_id(), open);
        }
        None => {
            data.remove::<(usize, String)>(open_id());
            data.remove::<Vec<(String, Rect)>>(choices_id());
        }
    });
}

/// The popup under or over the word: the suggestion's message and a button
/// for each replacement. Returns whether it stays open and what was chosen.
fn popup(
    app: &App,
    ui: &egui::Ui,
    palette: &Palette,
    index: usize,
    anchor: Rect,
    suggestion: &Suggestion,
) -> (bool, Option<String>) {
    let mut open = true;
    let shown = egui::Popup::new(
        egui::Id::new(("composer-proofread-popup", index)),
        ui.ctx().clone(),
        anchor,
        ui.layer_id(),
    )
    .open_bool(&mut open)
    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
    .frame(widgets::menu_frame(palette))
    .align(egui::RectAlign::TOP_START)
    .gap(4.0)
    .show(|ui| {
        ui.set_max_width(POPUP_WIDTH);
        ui.spacing_mut().item_spacing.y = 2.0;
        if !suggestion.message.is_empty() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&suggestion.message)
                        .font(theme::regular(13.0))
                        .color(palette.secondary),
                )
                .wrap()
                .selectable(false),
            );
        }
        let mut chosen = None;
        let mut choices = Vec::new();
        for replacement in suggestion.replacements.iter().take(MAX_CHOICES) {
            let label = if replacement.is_empty() {
                crate::i18n::gettext(app.locale, "Remove").into_owned()
            } else {
                replacement.clone()
            };
            let button = ui.add(
                egui::Button::new(
                    egui::RichText::new(label)
                        .font(theme::semibold(13.5))
                        .color(palette.text),
                )
                .fill(Color32::TRANSPARENT)
                .min_size(egui::vec2(0.0, 24.0)),
            );
            choices.push((replacement.clone(), button.rect));
            if button.clicked() {
                chosen = Some(replacement.clone());
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(choices_id(), choices));
        chosen
    });
    let chosen = shown.and_then(|shown| shown.inner);
    (open && chosen.is_none(), chosen)
}
