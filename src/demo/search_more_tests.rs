//! The chat list's search, while message search has more pages: one quiet
//! "Load more messages" link at the end of the Messages section, where the
//! list continues, and no warning-coloured note about it. A failed page is
//! an exception: its error stays visible and the same spot offers a retry.
//! The page limit is a limit, not a failure: a quiet line where the list
//! stops. Every heading and note here goes through gettext.

use super::tests::app;
use super::*;
use egui::epaint::Shape;

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 900.0;
const LOAD_MORE: &str = "Load more messages";
const RETRY: &str = "Retry loading messages";
/// The failed page's note, worded by the app.
const FAILED: &str = "Message search is not available right now.";
/// The page limit's note, worded by the app.
const LIMIT: &str = "Older messages were not searched. Narrow the search to find them.";
/// The words the worker used to send, which never reach the screen.
const WORKER_WORDS: [&str; 2] = ["Message search unavailable", "Showing the first 50 pages"];

/// One painted text: its string, rect and colour as drawn.
struct Text {
    text: String,
    rect: egui::Rect,
    colour: egui::Color32,
}

struct Frame {
    texts: Vec<Text>,
    /// The actions the interface queued this frame, before they ran.
    actions: Vec<crate::model::Action>,
}

impl Frame {
    fn find(&self, text: &str) -> Option<&Text> {
        self.texts.iter().find(|painted| painted.text == text)
    }
}

struct Bench {
    app: App,
    ctx: egui::Context,
    time: f64,
}

impl Bench {
    /// The demo's search page (`search` and `extra` flags), with the
    /// message search for `query` either done or with more pages.
    fn new(extra: &str, query: &str, truncated: bool) -> Self {
        let page = if extra.is_empty() {
            "search".to_owned()
        } else {
            format!("search,{extra}")
        };
        Self::with(&page, |app| {
            app.search = query.into();
            app.beeper_search_state = Some((query.into(), None, truncated));
        })
    }

    /// A demo page as it is, such as `search-more-error`.
    fn page(flags: &str) -> Self {
        Self::with(flags, |_| {})
    }

    fn with(flags: &str, setup: impl FnOnce(&mut App)) -> Self {
        let mut app = app();
        apply_flags(&mut app, Some(flags));
        setup(&mut app);
        let ctx = egui::Context::default();
        app.attach(&ctx);
        let mut bench = Self {
            app,
            ctx,
            time: 10.0,
        };
        for _ in 0..4 {
            bench.frame(vec![egui::Event::PointerGone]);
        }
        bench
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Frame {
        self.run(events, false)
    }

    fn settled(&mut self) -> Frame {
        self.frame(Vec::new());
        self.frame(Vec::new())
    }

    fn run(&mut self, events: Vec<egui::Event>, keep_actions: bool) -> Frame {
        let mut actions = Vec::new();
        self.time += 0.1;
        self.ctx.all_styles_mut(|style| style.animation_time = 0.0);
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
                if keep_actions {
                    crate::ui::show(&mut self.app, ui);
                    actions = self.app.actions.clone();
                    self.app.apply_queued_for_test(&ctx);
                } else {
                    self.app.frame_ui(ui);
                }
            },
        );
        output.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            painted(&clipped.shape, &mut texts);
        }
        Frame { texts, actions }
    }

    /// Clicks at `at`; returns the actions the press and release queued.
    fn click(&mut self, at: egui::Pos2) -> Vec<crate::model::Action> {
        let press = |down| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        let mut actions = self.run(vec![press(true)], true).actions;
        actions.extend(self.run(vec![press(false)], true).actions);
        actions
    }
}

fn painted(shape: &Shape, out: &mut Vec<Text>) {
    match shape {
        Shape::Text(text) => {
            let section = text
                .galley
                .job
                .sections
                .first()
                .map(|section| section.format.color)
                .unwrap_or(egui::Color32::PLACEHOLDER);
            let colour =
                text.override_text_color
                    .unwrap_or(if section == egui::Color32::PLACEHOLDER {
                        text.fallback_color
                    } else {
                        section
                    });
            out.push(Text {
                text: text.galley.text().to_owned(),
                rect: text.galley.rect.translate(text.pos.to_vec2()),
                colour,
            });
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted(shape, out)),
        _ => {}
    }
}

/// The chat list's texts from the Messages heading down to the next
/// heading (or the list's end): the Messages section, top to bottom.
fn messages_section(frame: &Frame) -> (egui::Rect, Vec<&Text>) {
    let heading = frame
        .texts
        .iter()
        .find(|painted| painted.text == "Messages")
        .expect("the results have a Messages section")
        .rect;
    // The list's column: from the heading's inset to the list's width.
    let column = heading.left() - 20.0..heading.left() + 280.0;
    let end = frame
        .texts
        .iter()
        .filter(|painted| painted.text == "Contacts" && painted.rect.top() > heading.bottom())
        .map(|painted| painted.rect.top())
        .fold(f32::INFINITY, f32::min);
    let mut section: Vec<&Text> = frame
        .texts
        .iter()
        .filter(|painted| {
            column.contains(&painted.rect.left())
                && painted.rect.top() > heading.bottom()
                && painted.rect.bottom() <= end
        })
        .collect();
    section.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    // The section's rows follow one another; a gap of more than a row
    // ends it (the list's floating New message button sits further down).
    let mut last = heading.bottom();
    let rows = section
        .iter()
        .take_while(|text| {
            let near = text.rect.top() - last <= crate::theme::ROW_HEIGHT;
            if near {
                last = last.max(text.rect.bottom());
            }
            near
        })
        .count();
    section.truncate(rows);
    (heading, section)
}

/// The link sits after every message hit, as the section's last line.
fn assert_last_in_messages(frame: &Frame, label: &str) -> egui::Rect {
    let (heading, section) = messages_section(frame);
    let shown: Vec<&str> = section.iter().map(|text| text.text.as_str()).collect();
    let link = section
        .iter()
        .find(|text| text.text == label)
        .unwrap_or_else(|| panic!("{label:?} is in the Messages section: {shown:?}"))
        .rect;
    assert!(link.top() > heading.bottom(), "{label:?} is under Messages");
    for text in &section {
        if text.text != label {
            assert!(
                text.rect.bottom() <= link.top() + 0.5,
                "{label:?} {link:?} sits below the hit text {:?} {:?}",
                text.text,
                text.rect
            );
        }
    }
    link
}

/// With more pages, the link follows the last message hit.
#[test]
fn load_more_follows_the_last_message_hit() {
    for theme in ["", "light"] {
        let mut bench = Bench::new(theme, "do", true);
        assert!(
            !bench.app.scoped_search_hits().is_empty(),
            "the demo search has message hits"
        );
        let frame = bench.settled();
        assert_last_in_messages(&frame, LOAD_MORE);
        assert!(
            frame
                .find("More message results are available. Load more to search older matches.")
                .is_none(),
            "no sentence explains the link"
        );
    }
}

/// More pages are a normal state: nothing in the results is drawn in the
/// warning colour, in either theme.
#[test]
fn more_pages_draw_no_warning_coloured_text() {
    for theme in ["", "light"] {
        let mut bench = Bench::new(theme, "do", true);
        let warning = bench.app.palette.warning;
        let frame = bench.settled();
        let warned: Vec<&str> = frame
            .texts
            .iter()
            .filter(|text| text.colour == warning)
            .map(|text| text.text.as_str())
            .collect();
        assert!(
            warned.is_empty(),
            "{theme:?}: no warning-coloured text while more pages wait: {warned:?}"
        );
        let link = frame.find(LOAD_MORE).expect("the link is drawn");
        assert_eq!(
            link.colour, bench.app.palette.link,
            "the link is drawn in the link colour"
        );
    }
}

/// Clicking the link asks for the next page.
#[test]
fn clicking_load_more_asks_for_the_next_page() {
    let mut bench = Bench::new("", "do", true);
    let frame = bench.settled();
    let link = frame.find(LOAD_MORE).expect("the link is drawn").rect;
    let actions = bench.click(link.center());
    assert!(
        actions.contains(&crate::model::Action::SearchMore),
        "the click queues SearchMore: {actions:?}"
    );
}

/// With no message hit yet but more pages, the Messages section still
/// shows, holding only the link, instead of "No results".
#[test]
fn load_more_shows_where_the_messages_would_be() {
    let mut bench = Bench::new("", "do", true);
    bench.app.search_hits.clear();
    let frame = bench.settled();
    assert_last_in_messages(&frame, LOAD_MORE);

    let mut bench = Bench::new("", "zqxv", true);
    bench.app.search_hits.clear();
    let frame = bench.settled();
    assert!(
        frame.find("No results").is_none(),
        "more pages wait, so the search is not over"
    );
    assert_last_in_messages(&frame, LOAD_MORE);
}

/// A failed page stays an exception: the app's note says so in the
/// warning colour, and the same spot at the end of the messages offers a
/// retry that asks for the page again.
#[test]
fn a_failed_page_keeps_its_error_and_retries_from_the_end_of_the_messages() {
    for theme in ["", ",light"] {
        let mut bench = Bench::page(&format!("search-more-error{theme}"));
        let warning = bench.app.palette.warning;
        let frame = bench.settled();
        let error = frame
            .find(FAILED)
            .unwrap_or_else(|| panic!("{theme:?}: the failure is shown: {}", shown(&frame)));
        assert_eq!(error.colour, warning, "the error keeps the warning colour");
        assert_no_worker_words(&frame);
        assert!(frame.find(LOAD_MORE).is_none(), "the link offers a retry");
        let retry = assert_last_in_messages(&frame, RETRY);
        let actions = bench.click(retry.center());
        assert!(
            actions.contains(&crate::model::Action::SearchMore),
            "the retry queues SearchMore: {actions:?}"
        );
    }
}

/// The page limit is where the list stops, not a failure: one quiet line
/// in the secondary text colour after the last message hit, and nothing
/// in the warning colour, in either theme.
#[test]
fn the_page_limit_ends_the_messages_quietly() {
    for theme in ["", ",light"] {
        let mut bench = Bench::page(&format!("search-more-limit{theme}"));
        let palette = bench.app.palette;
        let frame = bench.settled();
        let warned: Vec<&str> = frame
            .texts
            .iter()
            .filter(|text| text.colour == palette.warning)
            .map(|text| text.text.as_str())
            .collect();
        assert!(
            warned.is_empty(),
            "{theme:?}: the limit draws no warning-coloured text: {warned:?}"
        );
        assert_no_worker_words(&frame);
        let limit = frame
            .find(LIMIT)
            .unwrap_or_else(|| panic!("{theme:?}: the limit is shown: {}", shown(&frame)));
        assert_eq!(
            limit.colour, palette.secondary,
            "{theme:?}: the limit is in the secondary text colour"
        );
        assert_last_in_messages(&frame, LIMIT);
        assert!(frame.find(LOAD_MORE).is_none(), "nothing more to load");
        assert!(frame.find(RETRY).is_none(), "nothing failed");
    }
}

/// With every message hit filtered out at the limit, the Messages section
/// still holds the limit line instead of a failure.
#[test]
fn the_page_limit_without_hits_is_not_a_failure() {
    let mut bench = Bench::page("search-more-limit");
    bench.app.search_hits.clear();
    let frame = bench.settled();
    assert!(
        frame.find("Message search failed").is_none(),
        "the limit is not a failure: {}",
        shown(&frame)
    );
    assert_last_in_messages(&frame, LIMIT);
}

/// The results' headings go through gettext: in Portuguese the Chats
/// heading reuses the catalogued "Chats" ("Conversas"), so no English
/// "Chats" is drawn.
#[test]
fn the_result_headings_are_translated() {
    let mut bench = Bench::with("search-more", |app| {
        app.locale = crate::i18n::Locale::PortugueseBrazil;
    });
    let frame = bench.settled();
    assert!(
        frame.find("Conversas").is_some(),
        "the Chats heading is translated: {}",
        shown(&frame)
    );
    assert!(
        frame.find("Chats").is_none(),
        "no English Chats heading: {}",
        shown(&frame)
    );
}

/// The msgids extraction finds in `source`: the first string literal after
/// the locale argument of each `gettext(` call, as `xgettext` reads them.
fn extracted(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in source.match_indices("gettext(") {
        let rest = &source[at + "gettext(".len()..];
        let Some(comma) = rest.find(',') else {
            continue;
        };
        let rest = rest[comma + 1..].trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let mut literal = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    if let Some(next) = chars.next() {
                        literal.push(next);
                    }
                }
                c => literal.push(c),
            }
        }
        found.push(literal);
    }
    found
}

/// Every heading and note of the search results, and the in-chat search's
/// notes, is a literal inside a gettext call, so the catalogs can carry it.
/// "Chats" is reused from the existing catalogue entry.
#[test]
fn the_search_words_are_gettext_literals() {
    let chats = extracted(include_str!("../ui/chats.rs"));
    let app = extracted(include_str!("../app.rs"));
    let pane = extracted(include_str!("../ui/pane.rs"));
    let all: Vec<&str> = chats
        .iter()
        .chain(&app)
        .chain(&pane)
        .map(String::as_str)
        .collect();
    for text in [
        "Chats",
        "Messages",
        "Contacts",
        "No results",
        "Message search failed",
        "Try another name, number, or message text.",
        FAILED,
        LIMIT,
        "Older messages were not searched. Narrow the search or pick a day to find them.",
    ] {
        assert!(all.contains(&text), "{text:?} goes through gettext");
    }
    // The extractor itself reads a call split over lines.
    assert_eq!(
        extracted("gettext(\n    app.locale,\n    \"Split \\\"call\\\"\",\n)"),
        ["Split \"call\""]
    );
}

fn shown(frame: &Frame) -> String {
    let texts: Vec<&str> = frame.texts.iter().map(|text| text.text.as_str()).collect();
    format!("{texts:?}")
}

fn assert_no_worker_words(frame: &Frame) {
    for text in &frame.texts {
        for words in WORKER_WORDS {
            assert!(
                !text.text.contains(words),
                "the worker's own words reach the screen: {:?}",
                text.text
            );
        }
    }
}

/// Without more pages nothing is added under the hits.
#[test]
fn the_last_page_adds_no_link() {
    let mut bench = Bench::new("", "do", false);
    let frame = bench.settled();
    assert!(frame.find(LOAD_MORE).is_none());
    assert!(frame.find(RETRY).is_none());
}

/// Types `query` into the chat list's search, connected.
fn search(bench: &mut Bench, query: &str) {
    bench.app.link = crate::backend::LinkStatus::Connected;
    let action = crate::model::Action::Search(query.into());
    bench.app.actions.push(action);
    let ctx = bench.ctx.clone();
    bench.app.apply_queued_for_test(&ctx);
}

/// "No results" is an answer, so it waits for one.
#[test]
fn a_search_that_is_still_running_does_not_say_there_is_nothing() {
    use crate::backend::{Event, SearchStop};
    const QUERY: &str = "zebra crossing";
    const NOTHING: &str = "No results";
    let answered = |stop| {
        let mut bench = Bench::page("search");
        search(&mut bench, "");
        search(&mut bench, QUERY);
        let running = bench.settled();
        assert!(running.find(NOTHING).is_none(), "nothing has answered yet");
        let state = Event::BeeperSearchState {
            query: QUERY.into(),
            error: stop,
            truncated: false,
        };
        bench.app.apply_backend_event(state, true);
        if stop.is_none() {
            let hits = Event::SearchHits {
                query: QUERY.into(),
                messages: Vec::new(),
            };
            bench.app.apply_backend_event(hits, true);
        }
        bench.settled()
    };
    assert!(answered(None).find(NOTHING).is_some());
    let failed = answered(Some(SearchStop::Failed));
    assert!(failed.find("Message search failed").is_some());
}

/// Until the answer comes, the last search's messages stay only where they
/// have the new words too.
#[test]
fn messages_found_with_other_words_are_not_shown_under_the_new_ones() {
    let mut bench = Bench::new("", "do", false);
    assert!(
        !bench.app.scoped_search_hits().is_empty(),
        "found with \"do\""
    );
    search(&mut bench, "d");
    assert!(!bench.app.scoped_search_hits().is_empty(), "they have a d");
    search(&mut bench, "zebra crossing");
    assert_eq!(bench.app.scoped_search_hits().len(), 0);
}

/// Nothing answers once the connection is lost, so nothing is waited for.
#[test]
fn a_lost_connection_ends_the_wait() {
    use crate::backend::{Event, LinkStatus};
    let mut bench = Bench::page("search");
    search(&mut bench, "zebra crossing");
    assert!(bench.app.search_running());
    for link in [LinkStatus::Connecting, LinkStatus::Connected] {
        bench.app.apply_backend_event(Event::Link(link), true);
        assert!(!bench.app.search_running());
    }
}

/// A search that got no answer has found nothing yet: neither what the last
/// one found nor "No results" may stand for it.
#[test]
fn messages_of_the_last_search_do_not_come_back_when_the_new_one_fails() {
    use crate::backend::{Event, LinkStatus, SearchStop};
    const QUERY: &str = "zebra crossing";
    let failed = Event::BeeperSearchState {
        query: QUERY.into(),
        error: Some(SearchStop::Failed),
        truncated: false,
    };
    for end in [failed, Event::Link(LinkStatus::Connecting)] {
        let mut bench = Bench::new("", "do", false);
        assert!(!bench.app.scoped_search_hits().is_empty(), "with \"do\"");
        search(&mut bench, QUERY);
        bench.app.apply_backend_event(end, true);
        assert!(!bench.app.search_running());
        assert_eq!(bench.app.scoped_search_hits().len(), 0);
        let shown = bench.settled();
        assert!(shown.find("No results").is_none());
        assert!(shown.find("Message search failed").is_some());
    }
}

/// The list's search and "Jump to chat" can have the same words typed.
#[test]
fn an_answer_reaches_the_list_while_jump_to_chat_is_open() {
    use crate::backend::Event;
    const QUERY: &str = "zebra crossing";
    let mut bench = Bench::page("search");
    search(&mut bench, QUERY);
    bench.app.dialog = Some(crate::model::Dialog::JumpToChat);
    bench.app.jump_query = QUERY.into();
    let hits = Event::SearchHits {
        query: QUERY.into(),
        messages: Vec::new(),
    };
    bench.app.apply_backend_event(hits, true);
    assert!(!bench.app.search_running(), "the list has its answer");
}
