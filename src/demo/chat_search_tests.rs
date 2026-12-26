//! Search inside a chat says what it knows: "No messages found" only when the
//! whole search is done, a way on while there are older messages to look in,
//! and a way to try again when a page fails. Synthetic demo content only.

use super::tests::{accessible_nodes, app, render};
use super::*;
use crate::backend::{Command, Event, SearchStop};
use crate::model::Action;

const WORDS: &str = "zebra crossing";
const NOTHING: &str = "No messages found";
const MORE: &str = "Load more messages";
const RETRY: &str = "Retry loading messages";
const FAILED: &str = "Message search is not available right now.";

struct Pane {
    app: App,
    ctx: egui::Context,
    chat: String,
}

impl Pane {
    /// The search of the open chat, with `WORDS` typed and not answered.
    fn searching() -> Self {
        Self::with(|_| {})
    }

    fn with(setup: impl FnOnce(&mut App)) -> Self {
        let mut app = app();
        apply_flags(&mut app, Some("networks"));
        setup(&mut app);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        app.backend.record_demo_commands();
        let chat = app.open_chat.clone().expect("a chat is open");
        let mut pane = Self { app, ctx, chat };
        pane.act(Action::OpenChatSearch);
        pane.search(WORDS);
        pane
    }

    fn act(&mut self, action: Action) {
        self.app.actions.push(action);
        render(&mut self.app, &self.ctx);
    }

    fn search(&mut self, words: &str) {
        self.act(Action::ChatSearch(words.into()));
    }

    /// The searches sent since the last time this was asked.
    fn sent(&mut self) -> Vec<&'static str> {
        self.app
            .backend
            .take_demo_commands()
            .iter()
            .filter_map(|command| match command {
                Command::SearchChatMessages { .. } => Some("search"),
                Command::SearchChatMessagesMore { .. } => Some("more"),
                Command::SearchLinkedMessages { .. } => Some("linked"),
                _ => None,
            })
            .collect()
    }

    /// A page of the answer to what is typed now.
    fn page(&mut self, ids: &[&str], truncated: bool) {
        let query = self.app.chat_search.clone();
        let messages = ids
            .iter()
            .map(|id| {
                let mut row = crate::model::tests::message(&self.chat, id, 1_700_000_000, false);
                row.content = crate::model::Content::text(format!("{query} {id}"));
                row
            })
            .collect();
        self.hear(Event::ChatHits {
            chat: self.chat.clone(),
            query,
            from: None,
            until: None,
            messages,
            truncated,
        });
    }

    fn fail(&mut self, error: SearchStop) {
        self.hear(Event::BeeperChatSearchError {
            chat: self.chat.clone(),
            query: self.app.chat_search.clone(),
            from: None,
            until: None,
            error,
        });
    }

    fn hear(&mut self, event: Event) {
        self.app.apply_backend_event(event, true);
        render(&mut self.app, &self.ctx);
    }

    fn find(&mut self, name: &str) -> Option<egui::Pos2> {
        accessible_nodes(&mut self.app, &self.ctx, Vec::new())
            .into_iter()
            .find(|(label, _, _)| label == name)
            .map(|(_, _, at)| at)
    }

    fn click(&mut self, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![button(false)],
        ] {
            accessible_nodes(&mut self.app, &self.ctx, events);
        }
        render(&mut self.app, &self.ctx);
    }
}

/// The first page can hold no match while older messages do.
#[test]
fn an_empty_page_in_a_chat_is_not_the_end_of_its_search() {
    let mut pane = Pane::searching();
    assert_eq!(pane.sent(), ["search"]);
    pane.page(&[], true);
    assert!(pane.find(NOTHING).is_none(), "older messages are left");
    let more = pane.find(MORE).expect("a way to look in them");
    pane.click(more);
    assert_eq!(pane.sent(), ["more"]);
    pane.page(&[], false);
    assert!(pane.find(NOTHING).is_some(), "now everything was searched");
    assert!(pane.find(MORE).is_none());
}

/// The button waits for its answer: a second click would ask for the page
/// after that.
#[test]
fn the_next_matches_in_a_chat_are_asked_for_once() {
    let mut pane = Pane::searching();
    pane.page(&["m1", "m2"], true);
    pane.sent();
    let button = |pane: &mut Pane| pane.find(MORE).or_else(|| pane.find("Load more matches"));
    let more = button(&mut pane).expect("a way to more matches");
    pane.click(more);
    pane.click(more);
    assert_eq!(pane.sent(), ["more"]);
    assert!(button(&mut pane).is_none(), "it is being looked for");
}

/// It said that search is not available and left nothing to press.
#[test]
fn a_failed_search_in_a_chat_can_be_tried_again() {
    let mut pane = Pane::searching();
    pane.page(&["m1", "m2"], false);
    pane.search("another word");
    pane.sent();
    pane.fail(SearchStop::Failed);
    assert!(pane.find(FAILED).is_some());
    assert!(pane.find(NOTHING).is_none());
    assert!(
        pane.app.chat_search_results().is_empty(),
        "what other words found is not listed under these"
    );
    let retry = pane.find(RETRY).expect("a way to try again");
    pane.click(retry);
    assert_eq!(pane.sent(), ["search"], "from the start");
    assert!(pane.find(FAILED).is_none(), "not while it is trying");
}

#[test]
fn a_failed_later_page_in_a_chat_is_asked_for_again() {
    let mut pane = Pane::searching();
    pane.page(&["m1", "m2"], true);
    pane.act(Action::ChatSearchMore);
    pane.sent();
    pane.fail(SearchStop::Failed);
    assert_eq!(pane.app.chat_search_results().len(), 2, "they still match");
    let retry = pane.find(RETRY).expect("a way to try again");
    pane.click(retry);
    assert_eq!(pane.sent(), ["more"], "the page that failed");
    assert!(pane.find(FAILED).is_none(), "not while it is trying");
}

/// A search of a person's chats says nothing about a chat linked since.
#[test]
fn a_changed_person_was_not_searched() {
    let member = |app: &App, index: usize| {
        crate::merged::Member::of(&app.chats[index]).expect("a chat on a network")
    };
    let mut pane = Pane::with(|app| {
        for index in 0..3 {
            app.chats[index].kind = crate::model::ChatKind::Direct;
            app.chats[index].locked = false;
        }
        app.open_chat = Some(app.chats[0].id.clone());
        let members = vec![member(app, 0), member(app, 1)];
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Ada".into(),
            members,
            primary: None,
            other_names: Vec::new(),
        });
    });
    assert_eq!(pane.sent(), ["linked"]);
    let members = pane.app.linked_search_sources();
    pane.hear(Event::LinkedSearch {
        request: pane.app.linked_search_request,
        total: members.len(),
        completed: members.len(),
        members,
        messages: Vec::new(),
        pages: 2,
        running: false,
        partial: false,
        error: None,
    });
    assert!(pane.find(NOTHING).is_some(), "both chats were searched");
    let third = member(&pane.app, 2);
    pane.app.settings.beeper.people[0].members.push(third);
    render(&mut pane.app, &pane.ctx);
    assert!(pane.find(NOTHING).is_none(), "the third chat was not");
    assert!(pane.find("Retry").is_some());
}

/// The search stops after a number of pages. There is no next one to offer.
#[test]
fn the_page_limit_in_a_chat_offers_no_more() {
    let mut pane = Pane::searching();
    pane.page(&["m1"], false);
    pane.fail(SearchStop::PageLimit);
    assert!(pane.find(MORE).is_none() && pane.find(RETRY).is_none());
    assert_eq!(pane.app.chat_search_results().len(), 1);
}
