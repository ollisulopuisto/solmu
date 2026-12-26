//! One bounded, cancellable, read-only linked-search worker per Beeper endpoint.
use super::*;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicU64, Ordering},
};

#[allow(clippy::type_complexity)]
type Job = (
    u64,
    u64,
    Vec<crate::merged::Member>,
    String,
    Option<i64>,
    Option<i64>,
);
struct Shared {
    generation: AtomicU64,
    job: Mutex<Option<Job>>,
    ready: Condvar,
    shutdown: std::sync::atomic::AtomicBool,
}
pub(super) struct Worker(Arc<Shared>);
impl Worker {
    pub fn new(api: Api, events: std::sync::mpsc::Sender<Event>, waker: Waker) -> Self {
        let shared = Arc::new(Shared {
            generation: AtomicU64::new(0),
            job: Mutex::new(None),
            ready: Condvar::new(),
            shutdown: std::sync::atomic::AtomicBool::new(false),
        });
        let state = shared.clone();
        std::thread::Builder::new()
            .name("beeper-linked-search".into())
            .spawn(move || {
                loop {
                    let job = {
                        let mut pending = state.job.lock().unwrap_or_else(|e| e.into_inner());
                        while pending.is_none() && !state.shutdown.load(Ordering::SeqCst) {
                            pending = state.ready.wait(pending).unwrap_or_else(|e| e.into_inner());
                        }
                        if state.shutdown.load(Ordering::SeqCst) {
                            break;
                        }
                        pending.take()
                    };
                    if let Some(job) = job {
                        // Pause across job boundaries as well as between pages.
                        // Replaced queries cannot burst requests while typing.
                        if !pause(&state, job.0) {
                            continue;
                        }
                        run(&api, &state, job, &|event| {
                            let _ = events.send(event);
                            waker.wake();
                        });
                    }
                }
            })
            .expect("linked search worker");
        Self(shared)
    }
    pub fn start(
        &self,
        request: u64,
        members: Vec<crate::merged::Member>,
        query: String,
        from: Option<i64>,
        until: Option<i64>,
    ) {
        let generation = self
            .0
            .generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        *self.0.job.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((generation, request, members, query, from, until));
        self.0.ready.notify_one();
    }
    pub fn stop(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        self.0.job.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.0.ready.notify_one();
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
        self.0.shutdown.store(true, Ordering::SeqCst);
        self.0.ready.notify_one();
    }
}

const PAGES_PER_MEMBER: usize = 5;
const MAX_MATCHES: usize = 1000;
const PAUSE: Duration = Duration::from_millis(500);
const RUN_BUDGET: Duration = Duration::from_secs(120);
fn current(state: &Shared, generation: u64) -> bool {
    !state.shutdown.load(Ordering::SeqCst) && state.generation.load(Ordering::SeqCst) == generation
}
/// Why a search ended early. The window translates these.
pub const CHAT_NOT_OPENED: &str = "One of the linked chats could not be opened, so the search stopped. What it found before that is listed.";
pub const STOPPED: &str =
    "The search stopped before it was done. What it found before that is listed.";
pub const LIMIT: &str =
    "Older messages were not searched. Narrow the search or pick a day to find them.";

fn pause(state: &Shared, generation: u64) -> bool {
    for _ in 0..10 {
        if !current(state, generation) {
            return false;
        }
        std::thread::sleep(PAUSE / 10);
    }
    current(state, generation)
}
fn run(api: &Api, state: &Shared, job: Job, emit: &dyn Fn(Event)) {
    let (generation, request, members, query, from, until) = job;
    if members.is_empty()
        || members.len() > 8
        || members.iter().any(|m| m.origin != api.base_url)
        || members
            .iter()
            .map(|m| &m.chat)
            .collect::<HashSet<_>>()
            .len()
            != members.len()
        || !current(state, generation)
    {
        return;
    }
    let mut caches: Vec<CachedSearch> = members.iter().map(|_| CachedSearch::default()).collect();
    let mut done = vec![false; members.len()];
    let mut checked = vec![false; members.len()];
    let mut messages = Vec::<Message>::new();
    let mut seen = HashSet::new();
    let started = Instant::now();
    let mut pages = 0;
    let report = |messages: &Vec<Message>, done: &[bool], pages, running, partial, error| {
        if current(state, generation) {
            emit(Event::LinkedSearch {
                request,
                members: members.clone(),
                messages: messages.clone(),
                completed: done.iter().filter(|d| **d).count(),
                total: members.len(),
                pages,
                running,
                partial,
                error,
            });
        }
    };
    report(&messages, &done, pages, true, true, None);
    'search: for _ in 0..PAGES_PER_MEMBER {
        for (index, member) in members.iter().enumerate() {
            if done[index] {
                continue;
            }
            if !current(state, generation) {
                return;
            }
            if started.elapsed() >= RUN_BUDGET || messages.len() >= MAX_MATCHES {
                break 'search;
            }
            // Bind each saved source to the live endpoint account before querying.
            if !checked[index] {
                match api.get_chat(&member.chat) {
                    Ok(chat) if chat.id == member.chat && chat.account_id == member.account => {
                        checked[index] = true
                    }
                    _ => {
                        report(
                            &messages,
                            &done,
                            pages,
                            false,
                            true,
                            Some(CHAT_NOT_OPENED.into()),
                        );
                        return;
                    }
                }
                if !pause(state, generation) {
                    return;
                }
            }
            let result = chat_search_params(&member.chat, &query, from, until)
                .and_then(|params| caches[index].next(api, params));
            if !current(state, generation) {
                return;
            }
            match result {
                Ok(page) => {
                    pages += 1;
                    for wire in page.items.iter().filter(|m| {
                        !m.is_hidden
                            && !m.is_deleted
                            && m.chat_id == member.chat
                            && (m.account_id.is_empty() || m.account_id == member.account)
                    }) {
                        let message = api.map_message(wire, &member.chat);
                        if from.is_none_or(|from| message.timestamp >= from)
                            && until.is_none_or(|until| message.timestamp < until)
                            && seen.insert((
                                member.account.clone(),
                                message.chat.clone(),
                                message.id.clone(),
                            ))
                        {
                            messages.push(message);
                            if messages.len() >= MAX_MATCHES {
                                break;
                            }
                        }
                    }
                    messages.sort_by(|a, b| {
                        b.timestamp
                            .cmp(&a.timestamp)
                            .then(a.chat.cmp(&b.chat))
                            .then(a.id.cmp(&b.id))
                    });
                    done[index] = !page.has_more;
                    let finished = done.iter().all(|d| *d);
                    report(&messages, &done, pages, !finished, !finished, None);
                    if finished {
                        return;
                    }
                }
                Err(error) => {
                    // Includes 429: no automatic retries, preserve partial results.
                    log::warn!("search in linked chats stopped: {error}");
                    report(&messages, &done, pages, false, true, Some(STOPPED.into()));
                    return;
                }
            }
            if !pause(state, generation) {
                return;
            }
        }
    }
    report(&messages, &done, pages, false, true, Some(LIMIT.into()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn shared() -> Shared {
        Shared {
            generation: AtomicU64::new(1),
            job: Mutex::new(None),
            ready: Condvar::new(),
            shutdown: std::sync::atomic::AtomicBool::new(false),
        }
    }
    fn member(base: &str, chat: &str) -> crate::merged::Member {
        crate::merged::Member {
            origin: base.into(),
            account: format!("account-{chat}"),
            chat: chat.into(),
        }
    }
    #[test]
    fn linked_search_merges_distinct_sources_and_pages_with_exact_cursors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (path, body) in [
                ("/v1/chats/a", r#"{"id":"a","accountID":"account-a"}"#),
                (
                    "chatIDs=a",
                    r#"{"items":[{"id":"same","chatID":"a","accountID":"account-a","text":"draft a","timestamp":"2026-11-20T12:00:00Z"}],"hasMore":true,"oldestCursor":"a-next"}"#,
                ),
                ("/v1/chats/b", r#"{"id":"b","accountID":"account-b"}"#),
                (
                    "chatIDs=b",
                    r#"{"items":[{"id":"same","chatID":"b","accountID":"account-b","text":"draft b","timestamp":"2026-11-21T12:00:00Z"}],"hasMore":false}"#,
                ),
                ("cursor=a-next", r#"{"items":[],"hasMore":false}"#),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request.starts_with("GET "));
                assert!(request.contains(path), "{request}");
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url: base.clone(),
            token: "fixture".into(),
        })
        .unwrap();
        let events = std::cell::RefCell::new(Vec::new());
        run(
            &api,
            &shared(),
            (
                1,
                42,
                vec![member(&base, "a"), member(&base, "b")],
                "draft".into(),
                None,
                None,
            ),
            &|e| events.borrow_mut().push(e),
        );
        let events = events.into_inner();
        assert!(events.iter().any(|e| matches!(e,Event::LinkedSearch {running:false,partial:false,completed:2,pages:3,messages,..} if messages.len()==2 && messages[0].chat=="b" && messages[1].chat=="a")));
        server.join().unwrap();
    }
    #[test]
    fn stop_after_first_page_keeps_partial_results_and_makes_no_more_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for body in [
                r#"{"id":"a","accountID":"account-a"}"#,
                r#"{"items":[],"hasMore":true,"oldestCursor":"more"}"#,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap();
                assert!(n > 0);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(listener.accept().is_err());
        });
        let api = Api::new(&BeeperConfig {
            base_url: base.clone(),
            token: "fixture".into(),
        })
        .unwrap();
        let state = shared();
        let seen = std::cell::Cell::new(0);
        run(
            &api,
            &state,
            (1, 42, vec![member(&base, "a")], "draft".into(), None, None),
            &|e| {
                if matches!(e, Event::LinkedSearch { pages: 1, .. }) {
                    seen.set(seen.get() + 1);
                    state.generation.fetch_add(1, Ordering::SeqCst);
                }
            },
        );
        assert_eq!(seen.get(), 1);
        server.join().unwrap();
    }
    #[test]
    fn api_rate_limit_pauses_without_retry() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (status, body) in [
                ("200 OK", r#"{"id":"a","accountID":"account-a"}"#),
                ("429 Too Many Requests", r#"{}"#),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap();
                assert!(n > 0);
                write!(stream,"HTTP/1.1 {status}\r\nRetry-After: 60\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(listener.accept().is_err());
        });
        let api = Api::new(&BeeperConfig {
            base_url: base.clone(),
            token: "fixture".into(),
        })
        .unwrap();
        let paused = std::cell::Cell::new(false);
        run(
            &api,
            &shared(),
            (1, 4, vec![member(&base, "a")], "draft".into(), None, None),
            &|e| {
                if let Event::LinkedSearch {
                    running: false,
                    partial: true,
                    error: Some(error),
                    ..
                } = e
                {
                    assert_eq!(error, STOPPED);
                    paused.set(true);
                }
            },
        );
        assert!(paused.get());
        server.join().unwrap();
    }

    #[test]
    fn stale_generation_and_wrong_endpoint_do_not_fetch() {
        let api = Api::new(&BeeperConfig {
            base_url: "http://127.0.0.1:9".into(),
            token: "fixture".into(),
        })
        .unwrap();
        let state = shared();
        for (generation, origin) in [(0, "http://127.0.0.1:9"), (1, "http://different")] {
            run(
                &api,
                &state,
                (
                    generation,
                    4,
                    vec![member(origin, "a")],
                    "draft".into(),
                    None,
                    None,
                ),
                &|_| panic!("invalid job must not emit"),
            );
        }
    }
}
