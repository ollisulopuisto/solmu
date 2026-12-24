//! Punakynä's suggestions in the composer, with a fake checker and
//! synthetic text only: where the underlines go, the popup, and that only a
//! click on a replacement changes the draft.

use super::tests::app;
use super::*;
use crate::proofread::{Category, Severity, Suggestion};
use crate::ui::proofread::{Underline, choices_id, underlines_id};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Code points and bytes part early: ä, a flag, a ZWJ family and an "e" with
/// a combining acute come before the later words.
const DRAFT: &str = "Hyvää päivää 🇫🇮 kirjotus 👩\u{200d}👩\u{200d}👧 cafe\u{301} virhe";
const FAMILY: &str = "👩\u{200d}👩\u{200d}👧";

/// Midday, so the sample chat's rows lay out the same on every run.
fn clock() -> crate::util::fixed_clock::Guard {
    crate::util::fixed_clock::set(crate::util::fixed_clock::Clock {
        now: 1_796_565_600,
        zone: jiff::tz::TimeZone::UTC,
        twelve_hour: false,
    })
}

/// A suggestion for the first `needle` in `text`, in code points as
/// Punakynä counts them.
fn found(text: &str, needle: &str, severity: Severity, replacements: &[&str]) -> Suggestion {
    let at = text.find(needle).expect(needle);
    let start = text[..at].chars().count();
    Suggestion {
        rule: "test".into(),
        category: Category::Spelling,
        severity,
        start,
        end: start + needle.chars().count(),
        message: "Synthetic message".into(),
        replacements: replacements.iter().map(|r| (*r).to_owned()).collect(),
    }
}

fn frame(
    app: &mut App,
    ctx: &egui::Context,
    width: f32,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 780.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    output.shapes
}

/// The open chat's composer holding `text`, focused, with proofreading on
/// and `suggestions` already answered for it.
fn shown(text: &str, suggestions: Vec<Suggestion>, width: f32) -> (App, egui::Context) {
    let mut app = app();
    app.settings.proofreading = true;
    app.composer = text.to_owned();
    app.focus_composer = true;
    let answer = suggestions.clone();
    app.fake_proofreader(move |_| answer.clone());
    app.proofread.show(text, suggestions);
    let ctx = egui::Context::default();
    app.attach(&ctx);
    for _ in 0..5 {
        frame(&mut app, &ctx, width, Vec::new());
    }
    (app, ctx)
}

fn underlines(ctx: &egui::Context) -> Vec<Underline> {
    ctx.data(|data| data.get_temp::<Vec<Underline>>(underlines_id()))
        .unwrap_or_default()
}

/// Where each character of the painted composer text is: its ink, its
/// baseline and its row's bottom, by `char` index.
struct Painted {
    ink: Vec<Option<egui::Rect>>,
    baseline: Vec<f32>,
    row_bottom: Vec<f32>,
}

fn painted(shapes: &[egui::epaint::ClippedShape], text: &str) -> Painted {
    let mut stack: Vec<&egui::Shape> = shapes.iter().map(|clipped| &clipped.shape).collect();
    while let Some(shape) = stack.pop() {
        match shape {
            egui::Shape::Vec(shapes) => stack.extend(shapes.iter()),
            egui::Shape::Text(shape) if shape.galley.text() == text => {
                let mut painted = Painted {
                    ink: Vec::new(),
                    baseline: Vec::new(),
                    row_bottom: Vec::new(),
                };
                for placed in &shape.galley.rows {
                    let origin = shape.pos + placed.pos.to_vec2();
                    for glyph in &placed.row.glyphs {
                        let ink = (!glyph.uv_rect.is_nothing()).then(|| {
                            egui::Rect::from_min_size(
                                origin + glyph.pos.to_vec2() + glyph.uv_rect.offset,
                                glyph.uv_rect.size,
                            )
                        });
                        painted.ink.push(ink);
                        painted.baseline.push(origin.y + glyph.pos.y);
                        painted.row_bottom.push(origin.y + placed.row.size.y);
                    }
                    if placed.ends_with_newline {
                        painted.ink.push(None);
                        painted.baseline.push(origin.y);
                        painted.row_bottom.push(origin.y);
                    }
                }
                return painted;
            }
            _ => {}
        }
    }
    panic!("the composer text {text:?} is painted");
}

/// Each underline sits under exactly its suggestion's glyphs: it spans
/// their ink and no neighbour's, below their baseline and inside their row.
/// The emoji, the flag and the combining mark before the words would shift
/// a byte-counted underline. Ink may overhang its advance by the pixel it
/// is snapped to, so the spans are compared to within a point. Each
/// severity has its own colour.
#[test]
fn underlines_sit_under_exactly_the_suggested_glyphs() {
    let _clock = clock();
    for width in [1180.0_f32, 420.0] {
        let suggestions = vec![
            found(DRAFT, "Hyvää", Severity::Error, &["Hyvä"]),
            found(DRAFT, "kirjotus", Severity::Error, &["kirjoitus"]),
            found(DRAFT, FAMILY, Severity::Info, &[]),
            found(DRAFT, "cafe\u{301}", Severity::Warning, &["kahvila"]),
            found(DRAFT, "virhe", Severity::Style, &["virheet"]),
        ];
        let (mut app, ctx) = shown(DRAFT, suggestions.clone(), width);
        let shapes = frame(&mut app, &ctx, width, Vec::new());
        let painted = painted(&shapes, DRAFT);
        let marks = underlines(&ctx);
        assert_eq!(
            marks.iter().map(|mark| mark.index).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4],
            "at {width}: one underline each, none split: {marks:?}"
        );
        for mark in &marks {
            let suggestion = &suggestions[mark.index];
            assert_eq!(mark.range, suggestion.start..suggestion.end);
            let line = mark.line;
            assert!(line.width() > 1.0 && line.height() > 0.5, "{mark:?}");
            for at in mark.range.clone() {
                if let Some(ink) = painted.ink[at] {
                    assert!(
                        ink.left() >= line.left() - 1.0 && ink.right() <= line.right() + 1.0,
                        "at {width}: char {at} ink {ink:?} is outside the underline {line:?}"
                    );
                }
                assert!(
                    line.top() >= painted.baseline[at] - 0.01,
                    "at {width}: the underline {line:?} is above char {at}'s baseline {}",
                    painted.baseline[at]
                );
                assert!(
                    line.bottom() <= painted.row_bottom[at] + 0.5,
                    "at {width}: the underline {line:?} leaves char {at}'s row"
                );
            }
            for neighbour in [mark.range.start.checked_sub(1), Some(mark.range.end)]
                .into_iter()
                .flatten()
            {
                if let Some(Some(ink)) = painted.ink.get(neighbour) {
                    assert!(
                        ink.right() <= line.left() + 1.0 || ink.left() >= line.right() - 1.0,
                        "at {width}: the underline {line:?} reaches char {neighbour} {ink:?}"
                    );
                }
            }
        }
        // The family is one emoji wide, not five characters' worth of nothing.
        let family = marks.iter().find(|mark| mark.index == 2).unwrap();
        assert!(
            family.line.width() >= 8.0 && family.line.width() <= 40.0,
            "at {width}: {family:?}"
        );
        let palette = app.conversation_palette();
        let color = |index: usize| marks.iter().find(|mark| mark.index == index).unwrap().color;
        assert_eq!(color(1), palette.danger);
        assert_eq!(color(3), palette.warning);
        assert_eq!(color(4), palette.accent);
        assert_ne!(color(1), color(3));
        assert_ne!(color(3), color(4));
        // Painted as a wave in that colour, under the word.
        let mut waves = 0;
        let mut stack: Vec<&egui::Shape> = shapes.iter().map(|clipped| &clipped.shape).collect();
        while let Some(shape) = stack.pop() {
            match shape {
                egui::Shape::Vec(shapes) => stack.extend(shapes.iter()),
                egui::Shape::Path(path)
                    if path.points.len() > 2
                        && marks.iter().any(|mark| {
                            mark.line.expand(0.5).contains(path.points[0])
                                && path.stroke.color == egui::epaint::ColorMode::Solid(mark.color)
                        }) =>
                {
                    waves += 1;
                }
                _ => {}
            }
        }
        assert_eq!(waves, marks.len(), "at {width}: every underline is drawn");
    }
}

/// A suggestion that wraps gets an underline on each of its rows.
#[test]
fn a_suggestion_across_lines_is_underlined_on_each_row() {
    let _clock = clock();
    let text = format!("{}loppu", "pitkä lause ".repeat(12));
    let long = text.len() - "loppu".len() - 1;
    let suggestion = found(&text, &text[..long], Severity::Style, &[]);
    let (mut app, ctx) = shown(&text, vec![suggestion], 420.0);
    let shapes = frame(&mut app, &ctx, 420.0, Vec::new());
    let painted = painted(&shapes, &text);
    let marks = underlines(&ctx);
    assert!(marks.len() >= 2, "the draft wraps at 420: {marks:?}");
    for pair in marks.windows(2) {
        assert!(
            pair[1].line.top() > pair[0].line.bottom(),
            "one per row: {marks:?}"
        );
    }
    let rows: std::collections::BTreeSet<i64> = painted.row_bottom[..text[..long].chars().count()]
        .iter()
        .map(|bottom| bottom.round() as i64)
        .collect();
    assert_eq!(marks.len(), rows.len());
}

fn click(app: &mut App, ctx: &egui::Context, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    frame(
        app,
        ctx,
        1180.0,
        vec![egui::Event::PointerMoved(at), button(true)],
    );
    frame(app, ctx, 1180.0, vec![button(false)]);
    for _ in 0..3 {
        frame(app, ctx, 1180.0, Vec::new());
    }
}

fn choices(ctx: &egui::Context) -> Option<Vec<(String, egui::Rect)>> {
    ctx.data(|data| data.get_temp::<Vec<(String, egui::Rect)>>(choices_id()))
}

/// Clicking an underlined word opens a popup with its replacements and
/// changes nothing; clicking one replaces exactly that word.
#[test]
fn a_chosen_replacement_changes_only_its_range() {
    let _clock = clock();
    let suggestions = vec![
        found(
            DRAFT,
            "kirjotus",
            Severity::Error,
            &["kirjoitus", "kirjoitusta"],
        ),
        found(DRAFT, "virhe", Severity::Error, &["virheet"]),
    ];
    let (mut app, ctx) = shown(DRAFT, suggestions, 1180.0);
    assert_eq!(choices(&ctx), None, "no popup before a click");
    let marks = underlines(&ctx);
    assert_eq!(marks.len(), 2, "one underline per suggestion: {marks:?}");
    let word = marks[0].word;
    click(&mut app, &ctx, word.center());
    assert_eq!(app.composer, DRAFT, "opening the popup changes nothing");
    let offered = choices(&ctx).expect("the popup is open");
    assert_eq!(
        offered
            .iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>(),
        ["kirjoitus", "kirjoitusta"]
    );
    click(&mut app, &ctx, offered[0].1.center());
    assert_eq!(
        app.composer,
        "Hyvää päivää 🇫🇮 kirjoitus 👩\u{200d}👩\u{200d}👧 cafe\u{301} virhe"
    );
    let cursor = egui::TextEdit::load_state(&ctx, egui::Id::new("composer-text"))
        .and_then(|state| state.cursor.char_range())
        .map(|range| range.primary.index.0);
    assert_eq!(cursor, Some(25), "the cursor stands after the replacement");
    assert_eq!(choices(&ctx), None, "the popup closed");
    assert!(
        underlines(&ctx).is_empty(),
        "the old answer is stale for the new text"
    );
}

/// Hovering, and clicking where there is no underline, change nothing.
#[test]
fn nothing_changes_the_text_without_a_click_on_a_replacement() {
    let _clock = clock();
    let suggestions = vec![found(DRAFT, "kirjotus", Severity::Error, &["kirjoitus"])];
    let (mut app, ctx) = shown(DRAFT, suggestions, 1180.0);
    let marks = underlines(&ctx);
    assert_eq!(marks.len(), 1, "the word is underlined: {marks:?}");
    let word = marks[0].word;
    for _ in 0..3 {
        frame(
            &mut app,
            &ctx,
            1180.0,
            vec![egui::Event::PointerMoved(word.center())],
        );
    }
    assert_eq!(app.composer, DRAFT);
    assert_eq!(choices(&ctx), None, "hovering opens nothing");
    let elsewhere = egui::pos2(word.left() - 60.0, word.center().y);
    click(&mut app, &ctx, elsewhere);
    assert_eq!(app.composer, DRAFT);
    assert_eq!(choices(&ctx), None, "a click beside the word opens nothing");
    assert_eq!(underlines(&ctx).len(), 1);
}

/// A checker that counts its calls and answers like Punakynä might.
fn counting(app: &mut App) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    app.fake_proofreader(move |text| {
        counter.fetch_add(1, Ordering::SeqCst);
        crate::proofread::synthetic(text)
    });
    calls
}

/// Runs frames, with real time passing, until `done`. The limit is only for a
/// broken build: a busy machine may take seconds over a frame.
fn frames_until(
    app: &mut App,
    ctx: &egui::Context,
    done: impl Fn(&App, &egui::Context) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        frame(app, ctx, 1180.0, Vec::new());
        if done(app, ctx) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Off by default: no check runs and nothing is underlined.
#[test]
fn proofreading_is_off_by_default() {
    let _clock = clock();
    assert!(!crate::settings::Settings::default().proofreading);
    let mut app = app();
    assert!(!app.settings.proofreading);
    let calls = counting(&mut app);
    app.composer = crate::proofread::SYNTHETIC_DRAFT.into();
    let ctx = egui::Context::default();
    app.attach(&ctx);
    frame(&mut app, &ctx, 1180.0, Vec::new());
    std::thread::sleep(crate::proofread::DEBOUNCE + Duration::from_millis(100));
    for _ in 0..5 {
        frame(&mut app, &ctx, 1180.0, Vec::new());
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(underlines(&ctx).is_empty());
}

/// Typing pauses, the draft is checked once, the answer is underlined, and
/// the next keystroke hides the underlines until the new text is checked.
#[test]
fn a_paused_draft_is_checked_and_a_keystroke_hides_the_stale_answer() {
    let _clock = clock();
    let mut app = app();
    app.settings.proofreading = true;
    let calls = counting(&mut app);
    app.composer = crate::proofread::SYNTHETIC_DRAFT.into();
    app.focus_composer = true;
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let started = Instant::now();
    frame(&mut app, &ctx, 1180.0, Vec::new());
    let early = calls.load(Ordering::SeqCst);
    // On a busy machine the pause can pass within the frame itself.
    if started.elapsed() < crate::proofread::DEBOUNCE {
        assert_eq!(early, 0, "not before the pause");
    }
    assert!(frames_until(&mut app, &ctx, |_, ctx| underlines(ctx).len() == 3));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let marks = underlines(&ctx);
    let expected = crate::proofread::synthetic(crate::proofread::SYNTHETIC_DRAFT);
    for (mark, suggestion) in marks.iter().zip(&expected) {
        assert_eq!(mark.range, suggestion.start..suggestion.end);
    }
    frame(&mut app, &ctx, 1180.0, vec![egui::Event::Text("!".into())]);
    assert_ne!(app.composer, crate::proofread::SYNTHETIC_DRAFT, "typed");
    // Nothing is underlined until the new text has been checked, however
    // many frames that takes. The marks are read before the count: marks
    // with only one check done are the old text's.
    assert!(frames_until(&mut app, &ctx, |_, ctx| {
        let marks = underlines(ctx).len();
        let checks = calls.load(Ordering::SeqCst);
        if checks == 1 {
            assert_eq!(marks, 0, "the answer was for older text");
        }
        checks == 2 && marks == 3
    }));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// While an input method composes, nothing is checked or underlined; its
/// committed text is.
#[test]
fn composing_input_method_text_is_not_checked() {
    let _clock = clock();
    let mut app = app();
    app.settings.proofreading = true;
    let calls = counting(&mut app);
    app.focus_composer = true;
    let ctx = egui::Context::default();
    app.attach(&ctx);
    for _ in 0..3 {
        frame(&mut app, &ctx, 1180.0, Vec::new());
    }
    let preedit = egui::Event::Ime(egui::ImeEvent::Preedit {
        text: "huomena".into(),
        active_range_chars: None,
    });
    frame(&mut app, &ctx, 1180.0, vec![preedit]);
    std::thread::sleep(crate::proofread::DEBOUNCE + Duration::from_millis(100));
    for _ in 0..5 {
        frame(&mut app, &ctx, 1180.0, Vec::new());
    }
    std::thread::sleep(Duration::from_millis(100));
    frame(&mut app, &ctx, 1180.0, Vec::new());
    assert_eq!(calls.load(Ordering::SeqCst), 0, "not while composing");
    assert!(underlines(&ctx).is_empty());
    frame(
        &mut app,
        &ctx,
        1180.0,
        vec![egui::Event::Ime(egui::ImeEvent::Commit("huomena".into()))],
    );
    assert!(frames_until(&mut app, &ctx, |_, ctx| !underlines(ctx).is_empty()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
