//! What did not load says so where it would have been, once, and is asked for
//! again from there.

use super::tests::app;
use super::*;
use crate::backend::{Command, Event, Failure, LinkStatus};
use crate::model::{Action, Dialog};

fn painted_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => out.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted_texts(shape, out)),
        _ => {}
    }
}

struct Bench {
    app: App,
    ctx: egui::Context,
    time: f64,
}

impl Bench {
    fn new() -> Self {
        let mut app = app();
        app.backend.record_demo_commands();
        let ctx = egui::Context::default();
        app.attach(&ctx);
        Self {
            app,
            ctx,
            time: 10.0,
        }
    }

    fn tell(&mut self, event: Event) {
        self.app.apply_backend_event(event, true);
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        self.time += 0.1;
        let size = egui::vec2(1180.0, 900.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| self.app.frame_ui(ui));
        output.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            painted_texts(&clipped.shape, &mut texts);
        }
        texts
    }

    fn settled(&mut self) -> Vec<(String, egui::Rect)> {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
        self.frame(Vec::new())
    }

    /// Clicks the text `label` and returns what the window then asks for.
    fn click(&mut self, label: &str) -> Vec<Command> {
        let texts = self.settled();
        let at = texts
            .iter()
            .find(|(text, _)| text == label)
            .unwrap_or_else(|| panic!("no {label:?} in {texts:?}"))
            .1
            .center();
        self.app.backend.take_demo_commands();
        self.frame(vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        self.app.backend.take_demo_commands()
    }

    fn says(&mut self, words: &str) -> bool {
        self.settled().iter().any(|(text, _)| text.contains(words))
    }

    fn told(&self) -> Vec<String> {
        let toasts = self.app.toasts.iter();
        toasts.map(|toast| toast.message.to_string()).collect()
    }

    /// The open chat, without a message, and its first page refused.
    fn first_page_failed(&mut self) -> String {
        let chat = self.app.open_chat.clone().unwrap();
        self.app
            .conversations
            .insert(chat.clone(), Default::default());
        let state = self.app.conversations.get_mut(&chat).unwrap();
        state.requested = true;
        self.tell(Event::BeeperHistoryState {
            chat: chat.clone(),
            error: Some("made-up answer".into()),
        });
        self.tell(Event::Messages {
            chat: chat.clone(),
            messages: Vec::new(),
            older: false,
            complete: false,
        });
        self.tell(Event::Failed(Failure::ChatNotLoaded));
        chat
    }
}

#[test]
fn a_chat_that_did_not_load_offers_to_try_again() {
    let mut bench = Bench::new();
    let chat = bench.first_page_failed();
    assert!(bench.says("could not be loaded"));
    assert!(!bench.says("made-up"));
    let asked = bench.click("Retry");
    assert!(
        asked
            .iter()
            .any(|command| matches!(command, Command::LoadChat { chat: asked, before: None } if *asked == chat)),
        "the page is asked for again"
    );
    assert!(!bench.says("could not be loaded"), "it is on its way");
}

/// The chat says it; a notice that stays until it is closed would only say it
/// again.
#[test]
fn a_chat_that_says_what_failed_has_no_notice_beside_it() {
    let mut bench = Bench::new();
    bench.first_page_failed();
    assert_eq!(bench.told(), Vec::<String>::new());
    // Of a chat that is not on screen nothing else tells.
    bench.app.open_chat = None;
    bench.tell(Event::Failed(Failure::ChatNotLoaded));
    assert_eq!(bench.told().len(), 1);
}

#[test]
fn a_scheduled_list_that_did_not_load_offers_to_try_again() {
    let mut bench = Bench::new();
    bench.app.scheduled_messages = None;
    let ctx = bench.ctx.clone();
    bench
        .app
        .apply(Action::ShowDialog(Dialog::ScheduledList), &ctx);
    assert!(bench.says("Loading the queue"), "positive control");
    bench.tell(Event::Failed(Failure::ScheduledNotLoaded));
    bench.tell(Event::ScheduledListFailed { quiet: false });
    assert!(!bench.says("Loading the queue"), "nothing is on its way");
    assert_eq!(bench.told(), Vec::<String>::new(), "the dialog says it");
    let asked = bench.click("Retry");
    assert!(
        asked
            .iter()
            .any(|command| matches!(command, Command::ListScheduled { quiet: false, .. })),
        "the list is asked for again"
    );
}

/// The messages known from before stay in sight, marked as maybe not current.
#[test]
fn a_known_scheduled_list_stays_when_it_cannot_be_renewed() {
    use crate::scheduler::{ScheduledMessage, State};
    let mut bench = Bench::new();
    let now = crate::util::now();
    bench.app.scheduled_messages = Some(vec![ScheduledMessage {
        id: "s1".into(),
        account_id: bench.app.account().id.0.clone(),
        chat_id: bench.app.open_chat.clone().unwrap(),
        text: "Synthetic reminder".into(),
        reply_to: None,
        due_at: now + 3_600,
        created_at: now,
        state: State::Scheduled,
        attempts: 0,
        error: None,
        sent_message_id: None,
        repeat: None,
    }]);
    let ctx = bench.ctx.clone();
    bench
        .app
        .apply(Action::ShowDialog(Dialog::ScheduledList), &ctx);
    assert!(bench.says("Synthetic reminder"), "while it is asked for");
    assert!(!bench.says("may have changed"));
    bench.tell(Event::ScheduledListFailed { quiet: false });
    assert!(bench.says("Synthetic reminder"), "after it failed");
    assert!(bench.says("may have changed"));
}

#[test]
fn a_picture_that_could_not_be_changed_is_told_of_in_plain_words() {
    let mut bench = Bench::new();
    bench.tell(Event::PictureEdited {
        target: 1,
        result: Err("No space left on device (os error 28)".into()),
    });
    let told = bench.told();
    assert_eq!(told.len(), 1);
    assert!(!told[0].contains("os error"), "{told:?}");
    assert!(told[0].starts_with("Could not"), "{told:?}");
}

/// The banner under the title says why, and has the details.
#[test]
fn a_connection_that_failed_is_told_of_in_plain_words() {
    let mut bench = Bench::new();
    bench.tell(Event::Link(LinkStatus::Failed(
        "made-up bridge error".into(),
    )));
    let told = bench.told();
    assert_eq!(told.len(), 1);
    assert!(!told[0].contains("made-up"), "{told:?}");
    assert!(told[0].contains("connect"), "{told:?}");
}

/// The words of the Scheduled messages dialog for one message in `state`.
fn scheduled_row(state: crate::scheduler::State) -> Vec<String> {
    let mut bench = Bench::new();
    let now = crate::util::now();
    let mut message = crate::scheduler::ScheduledMessage::new(
        "s1".into(),
        bench.app.account().id.0.clone(),
        bench.app.open_chat.clone().unwrap(),
        "Synthetic reminder".into(),
        None,
        now + 3_600,
        now,
    );
    message.state = state;
    bench.app.scheduled_messages = Some(vec![message]);
    let ctx = bench.ctx.clone();
    bench
        .app
        .apply(Action::ShowDialog(Dialog::ScheduledList), &ctx);
    bench.settled().into_iter().map(|(text, _)| text).collect()
}

#[test]
fn a_scheduled_message_offers_only_what_can_be_done_with_it() {
    use crate::scheduler::State;
    let offers = |state, label: &str| scheduled_row(state).iter().any(|text| text == label);
    assert!(offers(State::Scheduled, "Send now"), "positive control");
    for state in [State::Failed, State::Missed, State::Uncertain] {
        assert!(
            offers(state, "Cancel"),
            "{state:?} must be possible to drop"
        );
        assert!(offers(state, "Retry"), "{state:?}");
        assert!(
            !offers(state, "Send now"),
            "{state:?}: Retry already sends it now"
        );
    }
}

#[test]
fn a_cancelled_message_leaves_the_scheduled_list() {
    use crate::scheduler::State;
    let listed = |state| {
        scheduled_row(state)
            .iter()
            .any(|text| text.contains("Synthetic reminder"))
    };
    assert!(listed(State::Scheduled), "positive control");
    assert!(!listed(State::Cancelled));
}
