//! Selecting messages must leave the transcript still. With nothing new to
//! show, every bubble keeps its place and its footer from one frame to the
//! next, and the app stops asking for frames. The owner saw the opposite:
//! after selecting, bubbles jumped back and forth and the last one's clock
//! came and went, every frame.

use super::tests::app;
use super::*;
use egui::epaint::Shape;
use std::time::Duration;

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 820.0;
/// The run this test adds at the end of the first sample chat: three sent
/// messages, the last a tall card with a picture.
const RUN: [&str; 3] = ["select-run-0", "select-run-1", "select-run-2"];
const LAST: &str = "select-run-2";

/// How the pointer sits while the frames are compared.
#[derive(Clone, Copy, Debug)]
enum Pointer {
    Gone,
    OverLast,
    Off,
}

/// What a frame drew in the transcript: each message's bubble rect, and
/// where a clock of the added run was painted.
#[derive(Debug, PartialEq)]
struct Layout {
    bubbles: Vec<(String, Option<egui::Rect>)>,
    clocks: Vec<(String, egui::Rect)>,
}

struct Bench {
    app: App,
    ctx: egui::Context,
    chat: String,
    time: f64,
    _clock: crate::util::fixed_clock::Guard,
}

impl Bench {
    fn new(theme: &str, selected: &[&str]) -> Self {
        let clock = crate::util::fixed_clock::set(crate::util::fixed_clock::Clock {
            // 14:00 UTC on Wednesday 11 March 2026.
            now: 1_773_237_600,
            zone: jiff::tz::TimeZone::UTC,
            twelve_hour: false,
        });
        let mut app = app();
        apply_flags(&mut app, Some(theme));
        let chat = SAMPLES[0].id.to_owned();
        let mut picture = media("image/jpeg", 48_000, Some(900), Some(1200));
        picture.path = Some(sample_files(&app).0);
        let conversation = app.conversations.get_mut(&chat).unwrap();
        let newest = conversation
            .messages
            .iter()
            .map(|row| row.timestamp)
            .max()
            .unwrap();
        for (n, id) in RUN.iter().enumerate() {
            let content = if *id == LAST {
                Content::Interactive {
                    text: "Your table is booked.".into(),
                    card: Some(Box::new(crate::model::InteractiveCard {
                        body: "Your table is booked.\n\nFriday 19:00, four people.\nWe saved the window seat."
                            .into(),
                        buttons: vec![crate::model::InteractiveButton {
                            label: "See the booking".into(),
                            url: Some("https://example.com/".into()),
                            action: crate::model::InteractiveAction::Unavailable,
                        }],
                        image: Some(picture.clone()),
                        ..Default::default()
                    })),
                }
            } else {
                Content::text(format!("Sent line {n}"))
            };
            conversation.messages.push(message(
                &chat,
                id,
                true,
                newest + 10 + n as i64 * 5,
                content,
            ));
        }
        app.actions
            .push(crate::model::Action::OpenChat(chat.clone()));
        app.selection = Some((
            chat.clone(),
            selected.iter().map(|id| (*id).to_owned()).collect(),
        ));
        let ctx = egui::Context::default();
        app.attach(&ctx);
        Self {
            app,
            ctx,
            chat,
            time: 10.0,
            _clock: clock,
        }
    }

    /// One frame; returns what it drew and how soon it asked for the next.
    fn frame(&mut self, events: Vec<egui::Event>) -> (Layout, Duration) {
        self.time += 0.1;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(WIDTH, HEIGHT),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                self.app.background_frame(&ctx);
                self.app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        let clocks: Vec<String> = self.app.conversations[&self.chat]
            .messages
            .iter()
            .filter(|row| RUN.contains(&row.id.as_str()))
            .map(|row| crate::util::clock(row.timestamp))
            .collect();
        let mut painted = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut painted);
        }
        let pane_left = self
            .bubble(LAST)
            .map_or(f32::INFINITY, |rect| rect.left() - 400.0);
        let layout = Layout {
            bubbles: self.app.conversations[&self.chat]
                .messages
                .iter()
                .map(|row| (row.id.clone(), self.bubble(&row.id)))
                .collect(),
            clocks: painted
                .into_iter()
                .filter(|(text, rect)| clocks.contains(text) && rect.left() > pane_left)
                .collect(),
        };
        (layout, delay)
    }

    /// Draws until the pictures are in, and a few frames more. They are read
    /// and decoded on other threads, and each asks for a frame when it is
    /// done, which on a busy machine can be after any fixed number of frames.
    fn finish_loads(&mut self) {
        let mut settled = 0;
        for _ in 0..2000 {
            self.frame(Vec::new());
            settled = if self.ctx.has_pending_images() {
                0
            } else {
                settled + 1
            };
            if settled == 5 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the pictures never came in");
    }

    fn bubble(&self, id: &str) -> Option<egui::Rect> {
        self.ctx.data(|data| {
            data.get_temp::<egui::Rect>(
                crate::ui::conversation::bubble_id(&self.chat, id).with("rect"),
            )
        })
    }

    /// Settles the view with the pointer where `pointer` puts it, then
    /// draws `frames` more frames with no input at all.
    fn still_frames(&mut self, pointer: Pointer, frames: usize) -> Vec<(Layout, Duration)> {
        for _ in 0..4 {
            self.frame(vec![egui::Event::PointerGone]);
        }
        let event = match pointer {
            Pointer::Gone => egui::Event::PointerGone,
            Pointer::OverLast => {
                egui::Event::PointerMoved(self.bubble(LAST).expect("the card is drawn").center())
            }
            // Over the transcript, left of the run's bubbles.
            Pointer::Off => egui::Event::PointerMoved(egui::pos2(WIDTH - 700.0, 140.0)),
        };
        for _ in 0..8 {
            self.frame(vec![event.clone()]);
        }
        self.finish_loads();
        (0..frames).map(|_| self.frame(Vec::new())).collect()
    }
}

fn texts(shape: &Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        Shape::Text(text) => out.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
        _ => {}
    }
}

/// Every frame drew the same layout as the first, and the card kept its
/// clock below it. With `idle`, the last frames also asked for no
/// immediate repaint.
fn assert_still(case: &str, frames: &[(Layout, Duration)], idle: bool) {
    let (first, _) = &frames[0];
    let card = first
        .bubbles
        .iter()
        .find(|(id, _)| id == LAST)
        .and_then(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("{case}: the card is drawn"));
    assert!(
        first
            .clocks
            .iter()
            .any(|(_, clock)| clock.top() >= card.bottom() && clock.top() < card.bottom() + 30.0),
        "{case}: the card keeps its clock under it: {:?} {card:?}",
        first.clocks
    );
    for (index, (layout, _)) in frames.iter().enumerate().skip(1) {
        let moved: Vec<_> = first
            .bubbles
            .iter()
            .zip(&layout.bubbles)
            .filter(|(before, after)| before != after)
            .take(3)
            .collect();
        assert!(
            moved.is_empty(),
            "{case}: frame {index} moved bubbles with no input: {moved:?}"
        );
        assert_eq!(
            first.clocks, layout.clocks,
            "{case}: frame {index} drew the run's clocks elsewhere"
        );
    }
    if !idle {
        return;
    }
    for (index, (_, delay)) in frames.iter().enumerate().skip(frames.len() - 3) {
        assert!(
            *delay > Duration::from_millis(100),
            "{case}: frame {index} asked to be drawn again at once ({delay:?})"
        );
    }
}

#[test]
fn selecting_leaves_the_transcript_still() {
    for theme in ["light", "dark"] {
        for (label, selected) in [("card selected", &[LAST][..]), ("none selected", &[][..])] {
            for pointer in [Pointer::Gone, Pointer::OverLast, Pointer::Off] {
                let mut bench = Bench::new(theme, selected);
                let frames = bench.still_frames(pointer, 10);
                let case = format!("{theme}, {label}, pointer {pointer:?}");
                assert_still(&case, &frames, true);
            }
        }
    }
}

/// The same frames outside selection: the comparison itself is sound. The
/// composer holds focus here and its cursor blinks on a timer of its own
/// (selecting puts the selection bar in its place), so this case does not
/// check repaints.
#[test]
fn the_transcript_is_still_without_a_selection() {
    let mut bench = Bench::new("light", &[]);
    bench.app.selection = None;
    let frames = bench.still_frames(Pointer::Gone, 10);
    assert_still("no selection", &frames, false);
}
