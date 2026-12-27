//! What a chat's row in the list does when it is archived, marked or taken
//! out of the view: it answers at once, says what happened where it stood,
//! and comes back when the change was refused.

use super::tests::{app, midday_clock};
use super::*;
use crate::backend::{Command, Event};
use crate::model::Action;
use egui::epaint::Shape;
use egui::{Rect, vec2};
use tokio::sync::mpsc::UnboundedReceiver;

const WINDOW: egui::Vec2 = vec2(1180.0, 780.0);
/// One frame at 60 a second.
const FRAME: f64 = 1.0 / 60.0;

struct Bench {
    app: App,
    ctx: egui::Context,
    commands: UnboundedReceiver<Command>,
    time: f64,
    /// The chats under test, in the order the list shows them.
    ids: Vec<String>,
    _clock: crate::util::fixed_clock::Guard,
}

/// What one frame painted.
struct Painted {
    texts: Vec<(String, Rect)>,
    pictures: Vec<Rect>,
}

impl Painted {
    fn says(&self, words: &str, inside: Rect) -> bool {
        self.texts
            .iter()
            .any(|(text, rect)| text == words && inside.contains(rect.center()))
    }

    fn place_of(&self, words: &str) -> Option<Rect> {
        let found = self.texts.iter().find(|(text, _)| text == words);
        found.map(|(_, rect)| *rect)
    }
}

impl Bench {
    /// Three Beeper chats in the flat or the sectioned list.
    fn new(flat: bool) -> Self {
        let clock = midday_clock();
        let mut app = app();
        let (backend, commands) = crate::backend::Backend::recording();
        app.backend = backend;
        let mode = app.list_mode.key();
        app.account_mut()
            .settings
            .flat_list
            .insert(mode.into(), flat);
        let now = crate::util::now();
        app.open_chat = None;
        app.chats = (0..3)
            .map(|index| {
                let mut chat = Chat::new(format!("row-{index}"), format!("Neighbour {index}"));
                chat.backend_account = Some("account".into());
                chat.backend_origin = Some("http://fixture.invalid".into());
                chat.backend_network = Some("telegram".into());
                chat.last_activity = now - 60 * (index + 1);
                chat
            })
            .collect();
        app.favorites = None;
        let ids = app.chats.iter().map(|chat| chat.id.clone()).collect();
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let mut bench = Self {
            app,
            ctx,
            commands,
            time: 10.0,
            ids,
            _clock: clock,
        };
        for _ in 0..4 {
            bench.frame(Vec::new());
        }
        bench
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Painted {
        self.time += FRAME;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, WINDOW)),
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
        let mut painted = Painted {
            texts: Vec::new(),
            pictures: Vec::new(),
        };
        for clipped in &output.shapes {
            collect(&clipped.shape, clipped.clip_rect, &mut painted);
        }
        painted
    }

    /// The frame `seconds` later.
    fn later(&mut self, seconds: f64) -> Painted {
        self.time += seconds - FRAME;
        self.frame(Vec::new())
    }

    /// Runs `action` as the interface would, and paints the frame after it.
    fn act(&mut self, action: Action) -> Painted {
        self.app.actions.push(action);
        self.frame(Vec::new());
        self.frame(Vec::new())
    }

    fn click(&mut self, pos: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![egui::Event::PointerGone]);
    }

    fn row(&self, index: usize) -> Rect {
        self.ctx
            .data(|data| data.get_temp(crate::ui::chats::chat_row_id(&self.ids[index])))
            .expect("the row was drawn")
    }

    fn listed(&self, index: usize) -> bool {
        let id = &self.ids[index];
        self.app.visible_chats().iter().any(|chat| chat.id == *id)
    }

    fn archive_requests(&mut self) -> Vec<(String, bool)> {
        std::iter::from_fn(|| self.commands.try_recv().ok())
            .filter_map(|command| match command {
                Command::SetArchived(chat, archived) => Some((chat, archived)),
                _ => None,
            })
            .collect()
    }

    fn answer(&mut self, index: usize, archived: bool, result: Result<(), String>) {
        let event = Event::MutationResult {
            request: None,
            archived: Some(archived),
            chat: self.ids[index].clone(),
            message: None,
            everyone: false,
            result,
        };
        self.app.apply_backend_event(event, true);
    }

    /// The list as Beeper still has it, with nothing archived.
    fn stale_list(&mut self) {
        let mut chats = self.app.chats.clone();
        for chat in &mut chats {
            chat.archived = false;
        }
        self.app.apply_backend_event(Event::Chats(chats), true);
    }
}

fn collect(shape: &Shape, clip: Rect, painted: &mut Painted) {
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect(shape, clip, painted);
            }
        }
        Shape::Text(text) => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            if clip.intersects(rect) {
                painted.texts.push((text.galley.text().to_owned(), rect));
            }
        }
        Shape::Rect(rect) if rect.brush.is_some() => painted.pictures.push(rect.rect),
        _ => {}
    }
}

/// Neither list waits for Beeper: the chat is out of it on the next frame,
/// and its place says where it went.
#[test]
fn an_archived_row_says_so_where_it_stood_before_beeper_answers() {
    for flat in [true, false] {
        let mut bench = Bench::new(flat);
        let row = bench.row(1);
        let painted = bench.act(Action::SetArchived("row-1".into(), true));
        assert_eq!(bench.archive_requests(), [("row-1".to_owned(), true)]);
        assert!(!bench.listed(1), "flat {flat}: still listed");
        assert!(
            painted.says("Archived", row),
            "flat {flat}: the row's place says nothing"
        );
        assert!(!painted.says("Neighbour 1", row), "flat {flat}");
        // The words stand still for half a second, and so does the row below.
        let word = painted.place_of("Archived").unwrap();
        let below = bench.row(2);
        let painted = bench.later(0.45);
        assert!(painted.says("Archived", row), "flat {flat}: gone too soon");
        assert_eq!(painted.place_of("Archived"), Some(word));
        assert_eq!(bench.row(2), below);
        // Then the gap is closed.
        let painted = bench.later(0.7);
        assert!(!painted.says("Archived", row), "flat {flat}: it stays");
        assert_eq!(bench.row(2), row, "flat {flat}: the gap is not closed");
    }
}

/// A list Beeper read before it archived the chat does not bring it back.
#[test]
fn a_list_read_before_the_archiving_does_not_bring_the_chat_back() {
    let mut bench = Bench::new(true);
    bench.act(Action::SetArchived("row-1".into(), true));
    bench.stale_list();
    assert!(!bench.listed(1), "an old list brought it back");
    // Once Beeper has answered, its lists count again.
    bench.answer(1, true, Err("refused".into()));
    bench.stale_list();
    assert!(bench.listed(1));
}

/// A refusal takes the change back and says so, outside Debug mode too.
#[test]
fn a_refused_archiving_brings_the_row_back_and_says_so() {
    let mut bench = Bench::new(true);
    let row = bench.row(1);
    bench.act(Action::SetArchived("row-1".into(), true));
    assert!(!bench.listed(1), "archived at once");
    bench.answer(1, true, Err("refused".into()));
    let painted = bench.frame(Vec::new());
    assert!(bench.listed(1), "the chat is not back");
    assert!(painted.says("Neighbour 1", row), "the row is not back");
    assert!(!painted.says("Archived", row));
    let said = bench.app.toasts.iter().map(|toast| toast.message.as_str());
    let said: Vec<_> = said.collect();
    assert_eq!(said, ["The chat could not be archived"]);
}

#[test]
fn undo_brings_an_archived_chat_back() {
    let mut bench = Bench::new(true);
    let row = bench.row(1);
    bench.act(Action::SetArchived("row-1".into(), true));
    bench.archive_requests();
    // The toast is placed on its first frames.
    bench.frame(Vec::new());
    let painted = bench.frame(Vec::new());
    assert!(
        painted.place_of("Chat archived").is_some(),
        "nothing says what happened"
    );
    let undo = painted.place_of("Undo").expect("a way back");
    bench.click(undo.center());
    assert_eq!(bench.archive_requests(), [("row-1".to_owned(), false)]);
    assert!(bench.listed(1));
    let painted = bench.frame(Vec::new());
    assert!(painted.says("Neighbour 1", row));
    assert!(painted.place_of("Undo").is_none(), "the toast is still up");
    // The first answer comes late, and does not archive it again.
    bench.answer(1, true, Ok(()));
    assert!(bench.listed(1), "the late answer took it away again");
}

/// Two chats archived one after the other both say so, each in its place.
#[test]
fn two_rows_archived_quickly_both_keep_their_places() {
    for flat in [true, false] {
        let mut bench = Bench::new(flat);
        let rows = [bench.row(0), bench.row(1)];
        bench.act(Action::SetArchived("row-0".into(), true));
        let painted = bench.act(Action::SetArchived("row-1".into(), true));
        for row in rows {
            assert!(painted.says("Archived", row), "flat {flat}: {row:?}");
        }
        assert!(!bench.listed(0) && !bench.listed(1));
    }
}

/// With Reduce motion the row says the same and is then gone at once: the
/// row below is either in its old place or in its new one.
#[test]
fn reduced_motion_closes_the_gap_without_moving_anything() {
    let mut bench = Bench::new(true);
    bench.app.settings.reduce_motion = true;
    let row = bench.row(1);
    let below = bench.row(2);
    let mut painted = bench.act(Action::SetArchived("row-1".into(), true));
    assert!(painted.says("Archived", row), "it says nothing");
    let word = painted.place_of("Archived");
    for _ in 0..70 {
        let place = bench.row(2);
        assert!(place == below || place == row, "it slides: {place:?}");
        if painted.says("Archived", row) {
            assert_eq!(painted.place_of("Archived"), word);
        }
        painted = bench.frame(Vec::new());
    }
    assert_eq!(bench.row(2), row);
}

/// Clearing a mark in the view of the marked takes the row away, and its
/// place says why.
#[test]
fn a_row_unmarked_in_needs_me_says_why_it_leaves() {
    let mut bench = Bench::new(true);
    bench.app.list_mode = crate::model::ListMode::NeedsMe;
    bench
        .app
        .account_mut()
        .settings
        .flat_list
        .insert(crate::model::ListMode::NeedsMe.key().into(), true);
    for index in 0..3 {
        let key = crate::merged::Member::of(&bench.app.chats[index]).unwrap();
        bench.app.settings.beeper.needs_me_chats.push(key);
    }
    bench.frame(Vec::new());
    bench.frame(Vec::new());
    let row = bench.row(1);
    let painted = bench.act(Action::SetNeedsMe("row-1".into(), false));
    assert!(!bench.listed(1));
    assert!(painted.says("Cleared", row), "the row vanished unexplained");
}

/// The marks a row can get leap up large and land at their own size.
#[test]
fn a_new_mark_leaps_and_lands_at_its_own_size() {
    for reduced in [false, true] {
        let mut bench = Bench::new(true);
        bench.app.settings.reduce_motion = reduced;
        let row = bench.row(1);
        let largest = |painted: &Painted| {
            let marks = painted.pictures.iter().filter(|rect| {
                row.contains(rect.center())
                    && rect.width() < 47.0
                    && rect.left() < row.left() + 76.0
            });
            marks.map(|rect| rect.height()).fold(0.0, f32::max)
        };
        bench.act(Action::SetFavorite("row-1".into(), true));
        let high = largest(&bench.later(0.22));
        let landed = largest(&bench.later(0.8));
        assert!(landed > 0.0 && landed < 24.0, "the heart at rest: {landed}");
        if reduced {
            assert_eq!(high, landed, "reduced motion leaves it still");
        } else {
            assert!(high > landed * 2.0, "it does not leap: {high} {landed}");
        }
    }
}

/// egui's own fades and slides stop with Reduce motion, and come back.
#[test]
fn reduced_motion_covers_menus_switches_and_scrolling() {
    let mut bench = Bench::new(true);
    let moves = |bench: &Bench| {
        let style = bench.ctx.global_style();
        (
            style.animation_time > 0.0,
            style.scroll_animation.duration.max > 0.0,
        )
    };
    assert_eq!(moves(&bench), (true, true));
    bench.app.settings.reduce_motion = true;
    bench.frame(Vec::new());
    assert_eq!(
        moves(&bench),
        (false, false),
        "menus and scrolls still move"
    );
    bench.app.settings.reduce_motion = false;
    bench.frame(Vec::new());
    assert_eq!(moves(&bench), (true, true), "they stay still afterwards");
    // The Mac's own setting does the same.
    bench.app.system_reduce_motion = true;
    bench.frame(Vec::new());
    assert_eq!(moves(&bench), (false, false), "the system's choice");
}

/// The last row says so too, before the list says that it is empty.
#[test]
fn the_last_archived_row_still_says_so() {
    let mut bench = Bench::new(true);
    bench.app.chats.truncate(1);
    bench.frame(Vec::new());
    let row = bench.row(0);
    let painted = bench.act(Action::SetArchived("row-0".into(), true));
    assert!(painted.says("Archived", row));
    let painted = bench.later(1.2);
    assert!(painted.place_of("No chats yet").is_some());
}
