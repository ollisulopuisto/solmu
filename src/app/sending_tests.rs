//! What a reader wrote, recorded or attached goes where they made it, or
//! stays in the composer. Synthetic chats only.

use super::*;
use crate::backend::{Refusal, Unsent};
use crate::model::Delivery;

const ADA: &str = "ada@s.whatsapp.net";
const GRACE: &str = "grace@s.whatsapp.net";

struct Bench {
    app: App,
    ctx: egui::Context,
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    events: std::sync::mpsc::Sender<Event>,
    time: f64,
    shown: String,
    _folder: tempfile::TempDir,
}

impl Bench {
    /// Two chats, the first open, with one message of the reader's own.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(AppDirs::under(folder.path()), Settings::default());
        let (backend, commands, events) = Backend::recording_with_events();
        app.backend = backend;
        app.chats = vec![
            Chat::new(ADA.into(), "Ada".into()),
            Chat::new(GRACE.into(), "Grace".into()),
        ];
        app.conversations.insert(
            ADA.into(),
            Conversation {
                messages: vec![own_message()],
                requested: true,
                ..Default::default()
            },
        );
        app.open_chat(ADA.into());
        let mut bench = Self {
            app,
            ctx: egui::Context::default(),
            commands,
            events,
            time: 0.0,
            shown: String::new(),
            _folder: folder,
        };
        bench.frame(vec![]);
        bench.sent();
        bench
    }

    fn act(&mut self, action: Action) {
        let ctx = self.ctx.clone();
        self.app.apply(action, &ctx);
    }

    /// Everything the window says, once it has settled.
    fn says(&mut self) -> String {
        self.frame(vec![]);
        self.frame(vec![]);
        self.shown.clone()
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        self.ctx
            .memory_mut(|memory| memory.request_focus(egui::Id::new("composer-text")));
        if self.time == 0.0 {
            self.app.attach(&self.ctx);
        }
        self.app.link = crate::backend::LinkStatus::Connected;
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                time: Some(self.time),
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180.0, 780.0),
                )),
                ..Default::default()
            },
            |ui| app.frame_ui(ui),
        );
        output.textures_delta.clear();
        self.shown.clear();
        for clipped in &output.shapes {
            painted(&clipped.shape, &mut self.shown);
        }
        self.time += 0.1;
    }

    fn press_enter(&mut self) {
        self.frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(vec![]);
    }

    /// What has been handed to the network since the last call.
    fn sent(&mut self) -> Vec<Command> {
        std::iter::from_fn(|| self.commands.try_recv().ok())
            .filter(|command| {
                matches!(
                    command,
                    Command::SendVoice { .. }
                        | Command::SendText { .. }
                        | Command::SendFiles { .. }
                        | Command::SendTypedMedia { .. }
                        | Command::EditText { .. }
                )
            })
            .collect()
    }

    fn record(&mut self) {
        let clip = vec![0.25; crate::voice::RATE as usize * 2];
        self.app.recording = Some(Recorder::recorded_fixture(clip));
    }
}

fn painted(shape: &egui::Shape, out: &mut String) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted(shape, out)),
        egui::Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        _ => {}
    }
}

impl Bench {
    /// Sends one file to Ada through Beeper, and returns its local name.
    fn send_a_file(&mut self) -> String {
        let chat = self.app.chats.iter_mut().find(|chat| chat.id == ADA);
        let chat = chat.unwrap();
        chat.backend_origin = Some("http://made-up".into());
        chat.backend_account = Some("made-up".into());
        let file = self._folder.path().join("notes.txt");
        std::fs::write(&file, "synthetic").unwrap();
        self.app.stage_files(vec![file]);
        let account = self.app.account().id.clone();
        self.act(Action::SendPending {
            account,
            chat: ADA.into(),
            caption: String::new(),
            mentions: Vec::new(),
        });
        let mut waiting = self.app.pending_media.keys();
        waiting.next().expect("the file is on its way").clone()
    }

    fn tell_of(&mut self, local: &str, state: crate::pending_media::State) {
        let member = self.app.pending_media[local].job.member.clone();
        self.app.apply_backend_event(
            Event::BeeperMediaProgress {
                local: local.into(),
                member,
                state,
            },
            true,
        );
    }
}

fn own_message() -> Message {
    Message {
        id: "own".into(),
        chat: ADA.into(),
        sender: "me@s.whatsapp.net".into(),
        sender_name: None,
        from_me: true,
        timestamp: crate::util::now(),
        content: Content::text("Sent before"),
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
    }
}

#[test]
fn a_recording_never_goes_to_the_chat_opened_after_it_began() {
    let mut bench = Bench::new();
    bench.record();
    bench.act(Action::SendRecording);
    assert!(
        matches!(&bench.sent()[..], [Command::SendVoice { chat, .. }] if chat == ADA),
        "positive control"
    );
    bench.record();
    bench.act(Action::OpenChat(GRACE.into()));
    bench.act(Action::SendRecording);
    let sent = bench.sent();
    assert!(sent.is_empty(), "nothing was recorded for Grace: {sent:?}");
    assert!(bench.app.recording.is_none(), "the microphone is let go");
    bench.act(Action::OpenChat(ADA.into()));
    bench.act(Action::SendRecording);
    assert!(
        matches!(&bench.sent()[..], [Command::SendVoice { chat, .. }] if chat == ADA),
        "the recording waits where it was made"
    );
}

#[test]
fn closing_the_chat_keeps_its_recording() {
    let mut bench = Bench::new();
    bench.record();
    bench.act(Action::CloseChat);
    bench.act(Action::OpenChat(ADA.into()));
    bench.act(Action::SendRecording);
    assert!(
        matches!(&bench.sent()[..], [Command::SendVoice { chat, .. }] if chat == ADA),
        "the recording waits where it was made"
    );
}

#[test]
fn two_failed_voice_messages_can_both_be_sent_again() {
    let mut bench = Bench::new();
    for (chat, level) in [(ADA, 0.1), (GRACE, 0.2)] {
        bench
            .events
            .send(Event::SendRefused {
                chat: chat.into(),
                quoting: None,
                unsent: Unsent::Voice(vec![level; crate::voice::RATE as usize * 2]),
                reason: Refusal::Offline,
            })
            .unwrap();
    }
    bench.app.handle_events();
    for (chat, level) in [(GRACE, 0.2), (ADA, 0.1)] {
        bench.act(Action::OpenChat(chat.into()));
        bench.frame(vec![]);
        bench.act(Action::SendRecording);
        let sent = bench.sent();
        assert!(
            matches!(&sent[..], [Command::SendVoice { chat: to, samples, .. }]
                if to == chat && samples[0] == level),
            "{chat}: {} sent",
            sent.len()
        );
    }
}

#[test]
fn an_edit_gives_the_unsent_text_back() {
    let begin = || {
        let mut bench = Bench::new();
        bench.app.composer = "Half a thought".into();
        bench.act(Action::Edit("own".into()));
        assert_eq!(bench.app.composer, "Sent before", "positive control");
        bench
    };
    let mut cancelled = begin();
    cancelled.act(Action::CancelEdit);
    assert_eq!(cancelled.app.composer, "Half a thought", "cancelled");

    let mut saved = begin();
    saved.app.composer = "Sent before, corrected".into();
    saved.press_enter();
    assert!(
        matches!(&saved.sent()[..], [Command::EditText { text, .. }] if text == "Sent before, corrected")
    );
    assert_eq!(saved.app.composer, "Half a thought", "saved");

    let mut left = begin();
    left.act(Action::OpenChat(GRACE.into()));
    assert_eq!(left.app.composer, "", "it is not Grace's");
    left.act(Action::OpenChat(ADA.into()));
    assert_eq!(left.app.composer, "Half a thought", "left for another chat");

    let mut replied = begin();
    replied.act(Action::Reply("own".into()));
    assert_eq!(replied.app.composer, "Half a thought", "replied instead");
}

#[test]
fn saving_an_edit_does_not_send_the_files_beside_it() {
    let mut bench = Bench::new();
    let file = bench._folder.path().join("notes.txt");
    std::fs::write(&file, "synthetic").unwrap();
    bench.app.stage_files(vec![file]);
    bench.act(Action::Edit("own".into()));
    bench.app.composer = "Sent before, corrected".into();
    bench.press_enter();
    let sent = bench.sent();
    assert!(
        matches!(&sent[..], [Command::EditText { id, text, .. }]
            if id == "own" && text == "Sent before, corrected"),
        "{sent:?}"
    );
    assert_eq!(bench.app.pending.len(), 1, "the file still waits");
}

#[test]
fn a_gif_caption_with_a_mention_comes_back() {
    let mut bench = Bench::new();
    let file = bench._folder.path().join("dance.mp4");
    std::fs::write(&file, "synthetic").unwrap();
    bench.app.stage_files(vec![file]);
    let staged = bench.app.pending[0].id;
    bench
        .app
        .attachment_kinds
        .insert(staged, crate::backend::MediaKind::Gif);
    bench.app.composer.clear();
    let account = bench.app.account().id.clone();
    bench.act(Action::SendPending {
        account,
        chat: ADA.into(),
        caption: "Look, @Grace".into(),
        mentions: vec![ComposerMention::new(GRACE.into(), "Grace".into())],
    });
    assert!(bench.sent().is_empty(), "positive control: it was refused");
    assert_eq!(bench.app.pending.len(), 1, "the GIF is kept");
    assert_eq!(bench.app.composer, "Look, @Grace");
    assert_eq!(bench.app.composer_mentions.len(), 1);
}

#[test]
fn a_file_that_was_not_sent_is_told_of_in_plain_words() {
    use crate::pending_media::State;
    let raw = "Beeper API POST returned 500 Internal Server Error";
    for (state, retry) in [
        (State::NotSubmitted(raw.into()), true),
        (State::Unknown(raw.into()), false),
    ] {
        let mut bench = Bench::new();
        let local = bench.send_a_file();
        assert!(!bench.says().contains("Retry"), "positive control");
        bench.tell_of(&local, state);
        let said = bench.says();
        assert_eq!(said.contains("Retry"), retry, "{said}");
        assert!(!said.contains("500"), "{said}");
        assert!(!said.contains("API"), "{said}");
    }
}

#[test]
fn quitting_while_a_file_is_being_sent_asks_first() {
    let mut idle = Bench::new();
    idle.act(Action::Quit);
    assert!(idle.app.quit_requested, "positive control");

    let mut bench = Bench::new();
    let local = bench.send_a_file();
    bench.act(Action::Quit);
    assert!(!bench.app.quit_requested, "the file would be dropped");
    assert!(bench.says().contains("still being sent"));
    bench.act(Action::Quit);
    assert!(bench.app.quit_requested, "asked twice is an answer");

    let mut done = Bench::new();
    let again = done.send_a_file();
    done.tell_of(&again, crate::pending_media::State::Confirmed);
    done.act(Action::Quit);
    assert!(done.app.quit_requested, "nothing is on its way: {local}");
}

#[test]
fn a_returned_text_keeps_its_reply_and_mentions() {
    let returned = |bench: &mut Bench| {
        bench.app.apply_backend_event(
            Event::BeeperSendUncertain {
                chat: ADA.into(),
                text: "Yes, @Grace".into(),
                quoting: Some("own".to_owned().into()),
                mentions: vec![MentionRef {
                    user: "Grace".into(),
                    id: GRACE.into(),
                }],
                reason: Refusal::Offline,
            },
            true,
        );
    };
    let mut open = Bench::new();
    returned(&mut open);
    assert_eq!(open.app.composer, "Yes, @Grace");
    assert_eq!(open.app.composer_mentions.len(), 1);
    assert_eq!(open.app.reply_to.as_ref().unwrap().id, "own");

    let mut elsewhere = Bench::new();
    elsewhere.act(Action::OpenChat(GRACE.into()));
    returned(&mut elsewhere);
    assert!(elsewhere.app.composer.is_empty(), "it is not Grace's");
    elsewhere.act(Action::OpenChat(ADA.into()));
    assert_eq!(elsewhere.app.composer, "Yes, @Grace");
    assert_eq!(elsewhere.app.composer_mentions.len(), 1);

    let mut busy = Bench::new();
    busy.app.composer = "Something newer".into();
    returned(&mut busy);
    assert_eq!(busy.app.composer, "Something newer");
    assert!(busy.app.composer_mentions.is_empty() && busy.app.reply_to.is_none());
}
