//! A burst of backend events is spread over frames (#581, S2): each frame
//! applies a limited number of rows, in order, and asks for the next frame
//! until the burst is through. Synthetic content only.

use super::*;
use crate::backend::Event;
use crate::paths::AppDirs;
use crate::settings::Settings;

const CHAT: &str = "burst@g.us";

struct Burst {
    app: App,
    ctx: egui::Context,
    events: std::sync::mpsc::Sender<Event>,
    _root: tempfile::TempDir,
}

fn burst() -> Burst {
    let root = tempfile::tempdir().unwrap();
    let (mut app, events) = App::headless(AppDirs::under(root.path()), Settings::default());
    app.chats
        .push(Chat::new(CHAT.to_owned(), "Trail group".to_owned()));
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let mut burst = Burst {
        app,
        ctx,
        events,
        _root: root,
    };
    // Whatever the start itself asks for is over before the burst.
    for _ in 0..10 {
        burst.frame();
    }
    burst
}

impl Burst {
    /// One frame of the shared work.
    fn frame(&mut self) {
        let mut output = self.ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            self.app.background_frame(&ctx);
        });
        output.textures_delta.clear();
    }

    /// A page of `rows` messages numbered from `first`.
    fn page(&self, first: usize, rows: usize) {
        let messages = (first..first + rows)
            .map(|n| {
                message(
                    CHAT,
                    &format!("burst-{n:05}"),
                    false,
                    1_700_000_000 + n as i64,
                    Content::text(format!("Note {n}")),
                )
            })
            .collect();
        self.events
            .send(Event::Messages {
                chat: CHAT.to_owned(),
                messages,
                older: false,
                complete: false,
            })
            .unwrap();
    }

    fn rows(&self) -> usize {
        self.app
            .conversations
            .get(CHAT)
            .map_or(0, |conversation| conversation.messages.len())
    }
}

#[test]
fn a_burst_is_spread_over_frames_and_arrives_whole_and_in_order() {
    let mut burst = burst();
    for page in 0..40 {
        burst.page(page * 50, 50);
    }
    burst.frame();
    let first = burst.rows();
    assert!(
        (50..=600).contains(&first),
        "the first frame applies some of the 2000 rows, not {first}"
    );
    let mut frames = 1;
    while burst.rows() < 2000 {
        let before = burst.rows();
        burst.frame();
        frames += 1;
        assert!(burst.rows() > before, "every frame gets further");
        assert!(frames <= 20, "the burst is through soon: {}", burst.rows());
    }
    let ids: Vec<_> = burst.app.conversations[CHAT]
        .messages
        .iter()
        .map(|message| message.id.clone())
        .collect();
    let expected: Vec<_> = (0..2000).map(|n| format!("burst-{n:05}")).collect();
    assert_eq!(ids, expected);
}

#[test]
fn a_page_larger_than_a_frame_takes_is_still_applied_and_alone() {
    let mut burst = burst();
    burst.page(0, 1500);
    burst.page(1500, 50);
    burst.frame();
    assert_eq!(burst.rows(), 1500, "the large page, without the next one");
    burst.frame();
    assert_eq!(burst.rows(), 1550);
}

/// Without new input egui draws no frame, so the rest must ask for one.
#[test]
fn the_rest_of_a_burst_asks_for_the_next_frame() {
    let mut burst = burst();
    for page in 0..40 {
        burst.page(page * 50, 50);
    }
    burst.frame();
    assert!(burst.rows() < 2000, "some of the burst waits");
    assert!(
        burst.ctx.has_requested_repaint(),
        "the next frame is asked for"
    );
}

/// No frame waits behind a hidden window: everything is applied at once, so
/// notifications and badges are not held back.
#[test]
fn a_hidden_window_takes_the_whole_burst_at_once() {
    let mut burst = burst();
    burst.app.window_hidden = true;
    for page in 0..40 {
        burst.page(page * 50, 50);
    }
    burst.frame();
    assert_eq!(burst.rows(), 2000);
}

/// A much larger burst takes larger steps, so the wait stays bounded.
#[test]
fn a_huge_burst_is_through_within_a_second_of_frames() {
    let mut burst = burst();
    for page in 0..600 {
        burst.page(page * 50, 50);
    }
    let mut frames = 0;
    while burst.rows() < 30_000 {
        burst.frame();
        frames += 1;
        assert!(frames <= 60, "{} of 30000 rows", burst.rows());
    }
    assert!(frames > 4, "but not in one go: {frames} frames");
}
