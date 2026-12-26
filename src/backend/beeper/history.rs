//! Chat history requests on their own threads.
//!
//! Beeper Desktop may be reached through a slow SSH tunnel, so every request
//! costs at least a round trip. On the control worker, opening a chat waited
//! behind read marks, sends and the timed polls, and the chats of a linked
//! person loaded one after another. Now a router takes the app's history
//! commands (`LoadChat`, `LoadLatest`, `LoadRestoredChat`, `LoadUntil`, `FetchOlder`,
//! `ResolveQuotes`) off the command queue before the control worker sees it
//! and runs them here, on a few threads, with the same Events and waker. The
//! control worker still hears every `LoadChat`, so the chat the app opened is
//! polled.
//!
//! Order: the requests for one chat run one at a time, in the order the app
//! asked for them, so an older page starts from the cursor the page before it
//! left and is never applied before the first page. Different chats load side
//! by side. A chat is polled (polls.rs), and its push events are applied, only
//! while no request for it is queued or running here ([`Lanes::hold`]):
//! nothing live lands ahead of the first page, and a page waits for at most
//! the one poll request of its own chat that was already on the way.
use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// Threads that load history. A linked person usually has two to four
/// chats, so each of them loads in one round trip; more would only add load
/// on Beeper Desktop and its tunnel. The gallery, shared-media and linked
/// search workers have threads of their own.
const THREADS: usize = 4;

pub(super) enum Job {
    /// `LoadChat`: the newest page, or with `before` the next older one.
    /// `tokens` are the `LoadRestoredChat` requests this page answers.
    Page {
        chat: ChatId,
        before: Option<(i64, String)>,
        tokens: Vec<u64>,
    },
    /// `FetchOlder`.
    Older { chat: ChatId },
    /// `LoadUntil`: older pages until `id` is loaded. `before` is the app's
    /// oldest loaded message when it asked.
    Until {
        chat: ChatId,
        id: String,
        before: crate::backend::PageKey,
    },
    /// `ResolveQuotes`: originals fetched by id; nothing a page depends on.
    Quotes {
        chat: ChatId,
        refs: Vec<(String, String)>,
    },
}

impl Job {
    /// The chat whose cursors this job moves. Its jobs run one at a time.
    fn lane(&self) -> Option<&ChatId> {
        match self {
            Job::Page { chat, .. } | Job::Older { chat } | Job::Until { chat, .. } => Some(chat),
            Job::Quotes { .. } => None,
        }
    }

    /// The page a `LoadChat` asks for: its chat and the message it pages
    /// back from, if any.
    fn page(&self) -> Option<(&ChatId, Option<&str>)> {
        match self {
            Job::Page { chat, before, .. } => {
                Some((chat, before.as_ref().map(|(_, id)| id.as_str())))
            }
            _ => None,
        }
    }
}

/// A job on its way, or the control worker using a chat's lane.
struct Running {
    id: u64,
    lane: Option<ChatId>,
    page: Option<(ChatId, Option<String>)>,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Job>,
    running: Vec<Running>,
    started: u64,
    closed: bool,
    cursors: HashMap<ChatId, ChatCursors>,
    /// Chats Beeper answered 404 for, until the control worker takes them.
    dead: HashSet<ChatId>,
    /// The search jump of each chat that last stopped at the page limit.
    /// It lives here, beside the cursors, so a new connection, which starts
    /// a new pool, never continues the old one's jump.
    stops: HashMap<ChatId, JumpStop>,
}

impl State {
    fn busy(&self, chat: &ChatId) -> bool {
        self.queue.iter().any(|job| job.lane() == Some(chat))
            || self
                .running
                .iter()
                .any(|run| run.lane.as_ref() == Some(chat))
    }

    fn claim(&mut self, lane: Option<ChatId>, page: Option<(ChatId, Option<String>)>) -> u64 {
        self.started += 1;
        self.running.push(Running {
            id: self.started,
            lane,
            page,
        });
        self.started
    }

    /// The next job a thread may start: the oldest whose chat has nothing
    /// running, pages before quoted originals.
    fn next(&mut self) -> Option<(u64, Job)> {
        let free = |job: &Job| {
            job.lane()
                .is_none_or(|chat| !self.running.iter().any(|r| r.lane.as_ref() == Some(chat)))
        };
        let at = self
            .queue
            .iter()
            .position(|job| job.lane().is_some() && free(job))
            .or_else(|| self.queue.iter().position(|job| job.lane().is_none()))?;
        let job = self.queue.remove(at)?;
        let page = job
            .page()
            .map(|(chat, before)| (chat.clone(), before.map(str::to_owned)));
        let id = self.claim(job.lane().cloned(), page);
        Some((id, job))
    }
}

struct Inner {
    state: Mutex<State>,
    ready: Condvar,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn release(&self, id: u64) {
        self.lock().running.retain(|run| run.id != id);
        self.ready.notify_all();
    }

    /// Runs `f` on `chat`'s cursors without holding the lock, so a slow
    /// request for one chat never blocks another. Only whoever holds the
    /// chat's lane calls this.
    fn with_cursors<R>(
        &self,
        chat: &ChatId,
        f: impl FnOnce(&mut HashMap<ChatId, ChatCursors>) -> R,
    ) -> R {
        let mut own = HashMap::new();
        if let Some(cursors) = self.lock().cursors.remove(chat) {
            own.insert(chat.clone(), cursors);
        }
        let result = f(&mut own);
        if let Some(cursors) = own.remove(chat) {
            self.lock().cursors.insert(chat.clone(), cursors);
        }
        result
    }

    /// Queues a job. A `LoadChat` for a page already queued or on the way
    /// is answered by that one instead of asking Beeper again.
    fn submit(&self, job: Job) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        if let Job::Page {
            chat,
            before,
            tokens,
        } = &job
        {
            let key = before.as_ref().map(|(_, id)| id.as_str());
            let queued = state
                .queue
                .iter_mut()
                .find(|queued| queued.page() == Some((chat, key)));
            if let Some(Job::Page {
                tokens: waiting, ..
            }) = queued
            {
                waiting.extend(tokens);
                return;
            }
            // A restored chat's token needs an answer of its own.
            let on_the_way = state.running.iter().any(|run| {
                run.page
                    .as_ref()
                    .is_some_and(|(c, b)| c == chat && b.as_deref() == key)
            });
            if on_the_way && tokens.is_empty() {
                return;
            }
        }
        state.queue.push_back(job);
        drop(state);
        self.ready.notify_all();
    }

    /// Takes a history command, or hands back any other one for the control
    /// worker. `LoadChat` is also handed back, as the chat to poll.
    fn route(&self, command: Command) -> Option<Command> {
        match command {
            Command::LoadChat { chat, before } => {
                self.submit(Job::Page {
                    chat: chat.clone(),
                    before: before.clone(),
                    tokens: Vec::new(),
                });
                Some(Command::LoadChat { chat, before })
            }
            Command::LoadRestoredChat { chat, token } => {
                self.submit(Job::Page {
                    chat: chat.clone(),
                    before: None,
                    tokens: vec![token],
                });
                Some(Command::LoadChat { chat, before: None })
            }
            Command::LoadLatest(chat) => {
                self.submit(Job::Page {
                    chat,
                    before: None,
                    tokens: Vec::new(),
                });
                None
            }
            Command::LoadUntil { chat, id, before } => {
                self.submit(Job::Until { chat, id, before });
                None
            }
            Command::FetchOlder { chat, .. } => {
                self.submit(Job::Older { chat });
                None
            }
            Command::ResolveQuotes { chat, refs } => {
                self.submit(Job::Quotes { chat, refs });
                None
            }
            command => Some(command),
        }
    }
}

/// The history threads. Dropping the pool drops the requests not yet
/// started; a request on the way finishes on its own and is not waited for.
pub(super) struct Pool {
    inner: Arc<Inner>,
}

impl Pool {
    pub(super) fn new(api: Api, events: std::sync::mpsc::Sender<Event>, waker: Waker) -> Self {
        let inner = Arc::new(Inner {
            state: Mutex::new(State::default()),
            ready: Condvar::new(),
        });
        for n in 0..THREADS {
            let (inner, api, events, waker) =
                (inner.clone(), api.clone(), events.clone(), waker.clone());
            std::thread::Builder::new()
                .name(format!("beeper-history-{n}"))
                .spawn(move || serve(&inner, &api, &events, &waker))
                .expect("Beeper history worker");
        }
        Self { inner }
    }

    /// Puts a router between the app and the control worker: history
    /// commands go to this pool as they arrive, even while the control
    /// worker waits on a request, and the rest go on to the returned queue
    /// in their order. Each one passed on wakes `control`.
    pub(super) fn split(
        &self,
        mut incoming: UnboundedReceiver<Command>,
        control: std::thread::Thread,
    ) -> UnboundedReceiver<Command> {
        let (tx, rx) = unbounded_channel();
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("beeper-commands".into())
            .spawn(move || {
                while let Some(command) = incoming.blocking_recv() {
                    let Some(command) = inner.route(command) else {
                        continue;
                    };
                    let shutdown = matches!(command, Command::Shutdown);
                    if tx.send(command).is_err() || shutdown {
                        control.unpark();
                        return;
                    }
                    control.unpark();
                }
            })
            .expect("Beeper command router");
        rx
    }

    /// The chats' lanes, for a thread that polls them.
    pub(super) fn lanes(&self) -> Lanes {
        Lanes(self.inner.clone())
    }

    /// [`Lanes::hold`] for the control worker.
    pub(super) fn lane<R>(
        &self,
        chat: &ChatId,
        f: impl FnOnce(&mut HashMap<ChatId, ChatCursors>) -> R,
    ) -> Option<R> {
        hold(&self.inner, chat, f)
    }

    /// Chats Beeper answered 404 for since the last call.
    pub(super) fn take_dead(&self) -> HashSet<ChatId> {
        std::mem::take(&mut self.inner.lock().dead)
    }
}

/// The lanes of the chats, shared with the thread that polls them.
pub(super) struct Lanes(Arc<Inner>);

impl Lanes {
    /// Runs `f` on `chat`'s cursors while holding its lane, so no other
    /// request for the chat starts meanwhile. `None`, without running `f`,
    /// when one is queued or on the way.
    pub(super) fn hold<R>(
        &self,
        chat: &ChatId,
        f: impl FnOnce(&mut HashMap<ChatId, ChatCursors>) -> R,
    ) -> Option<R> {
        hold(&self.0, chat, f)
    }
}

fn hold<R>(
    inner: &Inner,
    chat: &ChatId,
    f: impl FnOnce(&mut HashMap<ChatId, ChatCursors>) -> R,
) -> Option<R> {
    let id = {
        let mut state = inner.lock();
        if state.busy(chat) {
            return None;
        }
        state.claim(Some(chat.clone()), None)
    };
    let result = inner.with_cursors(chat, f);
    inner.release(id);
    Some(result)
}

impl Drop for Pool {
    fn drop(&mut self) {
        let mut state = self.inner.lock();
        state.closed = true;
        state.queue.clear();
        drop(state);
        self.inner.ready.notify_all();
    }
}

fn serve(inner: &Inner, api: &Api, events: &std::sync::mpsc::Sender<Event>, waker: &Waker) {
    let emit = |event: Event| {
        if events.send(event).is_ok() {
            waker.wake();
        }
    };
    loop {
        let (id, job) = {
            let mut state = inner.lock();
            loop {
                if state.closed {
                    return;
                }
                if let Some(next) = state.next() {
                    break next;
                }
                state = inner
                    .ready
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        run(inner, api, job, &emit);
        inner.release(id);
    }
}

fn run(inner: &Inner, api: &Api, job: Job, emit: &dyn Fn(Event)) {
    match job {
        Job::Page {
            chat,
            before,
            tokens,
        } => {
            let _span = crate::perf::timer("history:page");
            let dead = inner.with_cursors(&chat, |cursors| {
                load_page(api, cursors, &chat, before.is_some(), &tokens, emit)
            });
            if dead {
                inner.lock().dead.insert(chat);
            }
        }
        Job::Older { chat } => {
            let _span = crate::perf::timer("history:older");
            inner.with_cursors(&chat, |cursors| fetch_older(api, cursors, &chat, emit));
        }
        Job::Until { chat, id, before } => {
            let _span = crate::perf::timer("history:until");
            // Opening the result again continues the jump that stopped at
            // the page limit, from where it stopped.
            let stopped = inner.lock().stops.remove(&chat);
            let stop = inner.with_cursors(&chat, |cursors| {
                if let Some(stopped) = stopped {
                    stopped.resume(cursors, &chat, &before.1);
                }
                load_until_message(api, cursors, &chat, &id, emit)
            });
            if let Some(stop) = stop {
                inner.lock().stops.insert(chat, stop);
            }
        }
        Job::Quotes { chat, refs } => {
            let _span = crate::perf::timer("history:quotes");
            resolve_quotes(api, &chat, refs, emit);
        }
    }
}

/// `LoadChat`. Returns whether Beeper no longer knows the chat.
fn load_page(
    api: &Api,
    chat_cursors: &mut HashMap<ChatId, ChatCursors>,
    chat: &ChatId,
    older: bool,
    tokens: &[u64],
    emit: &dyn Fn(Event),
) -> bool {
    let restored = |success: bool| {
        for &token in tokens {
            emit(Event::BeeperRestoredHistory {
                chat: chat.clone(),
                token,
                success,
            });
        }
    };
    if older && chat_cursors.get(chat).is_some_and(|c| !c.has_more_older) {
        emit(Event::Messages {
            chat: chat.clone(),
            messages: Vec::new(),
            older: true,
            complete: true,
        });
        return false;
    }
    let cursor = if older {
        chat_cursors.get(chat).and_then(|c| c.oldest.clone())
    } else {
        None
    };
    if older && cursor.is_none() {
        emit(Event::BeeperHistoryState {chat:chat.clone(),error:Some("Older history cursor unavailable; completeness is unknown. Retry history after the service recovers.".into())});
        emit(Event::Error(
            "Beeper older history cursor unavailable; completeness is unknown".into(),
        ));
        emit(Event::Messages {
            chat: chat.clone(),
            messages: Vec::new(),
            older: true,
            complete: false,
        });
        return false;
    }
    match api.list_messages(
        chat,
        cursor.as_deref(),
        if older { Some("before") } else { None },
    ) {
        Ok(page) => {
            let next = history_cursor(
                page.oldest_cursor.as_deref(),
                cursor.as_deref(),
                page.has_more,
            );
            let error = next.as_ref().err().cloned();
            if older {
                if let Some(c) = chat_cursors.get_mut(chat) {
                    if let Ok(next) = next {
                        c.oldest = next;
                    }
                    c.has_more_older = page.has_more;
                }
            } else {
                chat_cursors.insert(
                    chat.clone(),
                    ChatCursors {
                        oldest: next.ok().flatten(),
                        newest: page.newest_cursor.clone(),
                        has_more_older: page.has_more,
                    },
                );
            }
            if let Some(error) = &error {
                emit(Event::Error(error.clone()));
            }
            let successful = error.is_none();
            emit(Event::BeeperHistoryState {
                chat: chat.clone(),
                error,
            });
            emit_deleted(chat, &page.items, emit);
            let mut messages: Vec<Message> = page
                .items
                .iter()
                .filter(|m| !m.is_hidden && !m.is_deleted)
                .flat_map(|m| api.map_messages(m, chat))
                .collect();
            messages.sort_by_key(|m| m.timestamp);
            // Opening a chat moves its forward cursor past this page, so the
            // poll never reports these messages as new; the row must hear
            // about them here.
            if !older && let Some(event) = api.preview_of(chat, &page.items) {
                emit(event);
            }
            if !older
                && page.has_more
                && let Some(first) = messages.first()
            {
                emit(Event::HistoryFrom {
                    chat: chat.clone(),
                    first: (first.timestamp, first.id.clone()),
                });
            }
            emit(Event::Messages {
                chat: chat.clone(),
                messages,
                older,
                complete: !page.has_more,
            });
            restored(successful);
            false
        }
        Err(e) => {
            let copy = history_error_copy(&e);
            emit(Event::BeeperHistoryState {
                chat: chat.clone(),
                error: Some(copy.clone()),
            });
            emit(Event::Messages {
                chat: chat.clone(),
                messages: Vec::new(),
                older,
                complete: false,
            });
            restored(false);
            emit(Event::Error(copy));
            not_found(&e)
        }
    }
}

/// `FetchOlder`.
fn fetch_older(
    api: &Api,
    chat_cursors: &mut HashMap<ChatId, ChatCursors>,
    chat: &ChatId,
    emit: &dyn Fn(Event),
) {
    if chat_cursors.get(chat).is_some_and(|c| !c.has_more_older) {
        emit(Event::OlderFetched {
            chat: chat.clone(),
            more: false,
            silent: false,
        });
        return;
    }
    let Some(cursor) = chat_cursors.get(chat).and_then(|c| c.oldest.clone()) else {
        emit(Event::BeeperHistoryState { chat: chat.clone(), error: Some("Older history cursor unavailable; completeness is unknown. Retry history after the service recovers.".into()) });
        emit(Event::OlderFetched {
            chat: chat.clone(),
            more: true,
            silent: false,
        });
        return;
    };
    match api.list_messages(chat, Some(&cursor), Some("before")) {
        Ok(page) => {
            let next = history_cursor(page.oldest_cursor.as_deref(), Some(&cursor), page.has_more);
            let error = next.as_ref().err().cloned();
            if let Some(c) = chat_cursors.get_mut(chat) {
                if let Ok(next) = next {
                    c.oldest = next;
                }
                c.has_more_older = page.has_more;
            }
            if let Some(error) = &error {
                emit(Event::Error(error.clone()));
            }
            emit(Event::BeeperHistoryState {
                chat: chat.clone(),
                error,
            });
            emit_deleted(chat, &page.items, emit);
            let mut messages: Vec<Message> = page
                .items
                .iter()
                .filter(|m| !m.is_hidden && !m.is_deleted)
                .flat_map(|m| api.map_messages(m, chat))
                .collect();
            messages.sort_by_key(|m| m.timestamp);
            emit(Event::Messages {
                chat: chat.clone(),
                messages,
                older: true,
                complete: !page.has_more,
            });
            emit(Event::OlderFetched {
                chat: chat.clone(),
                more: page.has_more,
                silent: false,
            });
        }
        Err(e) => {
            emit(Event::BeeperHistoryState {
                chat: chat.clone(),
                error: Some(e.clone()),
            });
            emit(Event::OlderFetched {
                chat: chat.clone(),
                more: true,
                silent: false,
            });
            emit(Event::Error(format!("Beeper older history failed: {e}")));
        }
    }
}

/// `ResolveQuotes`.
fn resolve_quotes(api: &Api, chat: &ChatId, refs: Vec<(String, String)>, emit: &dyn Fn(Event)) {
    for (message_id, quoted_id) in refs {
        let Ok(fetched) = api.get_message(chat, &quoted_id) else {
            // Deleted or unreachable quoted message: keep the generic
            // placeholder rather than guessing.
            continue;
        };
        let (body, labelled) = body_of(&fetched);
        let summary: String = body.chars().take(120).collect();
        emit(Event::QuoteResolved {
            chat: chat.clone(),
            message: message_id,
            quoted: crate::model::Quoted {
                chat: None,
                id: quoted_id,
                sender: fetched.sender_id.clone(),
                sender_name: readable_name(&fetched.sender_name),
                summary,
                labelled: Some(labelled),
                mentions: Vec::new(),
            },
        });
    }
}

/// A search jump that stops at the page limit continues on the next try,
/// from where it stopped, only while the app still holds every page down to
/// that stop. Otherwise it starts again from the newest page.
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The page that holds each chat's search result: past one jump's
    /// page limit, inside two.
    const TARGET_PAGE: usize = 600;

    type Request = (String, Option<String>);

    /// A stand-in history: page `n` of a chat holds one message, `<chat>-m<n>`
    /// (`<chat>-target` on [`TARGET_PAGE`]), a minute older than page
    /// `n - 1`. The newest page answers without a cursor; `c<n>` asks for the
    /// page before page `n`.
    struct History {
        url: String,
        /// Each request's chat and cursor, in order.
        requests: Arc<Mutex<Vec<Request>>>,
        stop: Arc<AtomicBool>,
    }

    impl History {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let (log, done) = (requests.clone(), stop.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if done.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let mut request = [0u8; 4096];
                    let n = stream.read(&mut request).unwrap_or(0);
                    let head = String::from_utf8_lossy(&request[..n]).to_string();
                    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let chat = path
                        .strip_prefix("/v1/chats/")
                        .and_then(|rest| rest.split('/').next())
                        .unwrap_or("")
                        .to_owned();
                    let cursor = path
                        .split(['?', '&'])
                        .find_map(|part| part.strip_prefix("cursor=").map(str::to_owned));
                    log.lock().unwrap().push((chat.clone(), cursor.clone()));
                    let page = cursor
                        .as_deref()
                        .and_then(|c| c.strip_prefix('c'))
                        .and_then(|n| n.parse::<usize>().ok())
                        .map_or(0, |n| n + 1);
                    let id = if page == TARGET_PAGE {
                        format!("{chat}-target")
                    } else {
                        format!("{chat}-m{page}")
                    };
                    let at = jiff::Timestamp::from_second(1_780_000_000 - 60 * page as i64)
                        .unwrap()
                        .to_string();
                    let body = serde_json::json!({
                        "items": [
                            {"id": id, "chatID": chat, "senderID": "@bob:beeper.local", "senderName": "Bob", "timestamp": at, "text": "fixture", "type": "TEXT", "isSender": false},
                            {"id": format!("{chat}-deleted{page}"), "chatID": chat, "senderID": "@bob:beeper.local", "senderName": "Bob", "timestamp": at, "type": "TEXT", "isSender": false, "isDeleted": true},
                        ],
                        "hasMore": true,
                        "oldestCursor": format!("c{page}"),
                        "newestCursor": "newest",
                    })
                    .to_string();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            Self {
                url,
                requests,
                stop,
            }
        }
    }

    impl Drop for History {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(self.url.trim_start_matches("http://"));
        }
    }

    /// One account's history threads, driven one job at a time.
    struct Session<'a> {
        history: &'a History,
        inner: Inner,
        api: Api,
        events: Mutex<Vec<Event>>,
    }

    /// What one search jump asked for and what it reached.
    struct Attempt {
        /// The older-history cursors it paged from, in order.
        cursors: Vec<String>,
        reached: bool,
        /// The oldest message it delivered: the app's oldest loaded one.
        oldest: String,
        error: Option<String>,
    }

    impl<'a> Session<'a> {
        /// A new connection to `history`, as after signing in again.
        fn connect(history: &'a History) -> Self {
            Self {
                history,
                inner: Inner {
                    state: Mutex::new(State::default()),
                    ready: Condvar::new(),
                },
                api: Api::new(&BeeperConfig {
                    base_url: history.url.clone(),
                    token: "fixture".into(),
                })
                .unwrap(),
                events: Mutex::new(Vec::new()),
            }
        }

        fn send(&self, command: Command) {
            let _ = self.inner.route(command);
            loop {
                let next = self.inner.lock().next();
                let Some((id, job)) = next else { break };
                run(&self.inner, &self.api, job, &|event| {
                    self.events.lock().unwrap().push(event);
                });
                self.inner.release(id);
            }
        }

        /// The deleted messages the app was told about since the last call.
        fn deleted(&self) -> Vec<String> {
            self.events
                .lock()
                .unwrap()
                .drain(..)
                .filter_map(|event| match event {
                    Event::MessageDeleted { id, .. } => Some(id),
                    _ => None,
                })
                .collect()
        }

        /// Opening the chat: the app asks for its newest page again.
        fn open(&self, chat: &str) {
            self.send(Command::LoadChat {
                chat: chat.into(),
                before: None,
            });
        }

        /// A search jump to `target`, sent while the app's oldest loaded
        /// message is `oldest`.
        fn jump(&self, chat: &str, target: &str, oldest: &str) -> Attempt {
            let request_mark = self.history.requests.lock().unwrap().len();
            let event_mark = self.events.lock().unwrap().len();
            self.send(Command::LoadUntil {
                chat: chat.into(),
                id: target.into(),
                before: (0, oldest.into()),
            });
            let cursors = self.history.requests.lock().unwrap()[request_mark..]
                .iter()
                .filter(|(c, _)| c == chat)
                .filter_map(|(_, cursor)| cursor.clone())
                .collect();
            let events = self.events.lock().unwrap();
            let delivered: Vec<&Message> = events[event_mark..]
                .iter()
                .filter_map(|event| match event {
                    Event::Messages {
                        chat: c, messages, ..
                    } if c == chat => Some(messages),
                    _ => None,
                })
                .flatten()
                .collect();
            let error = events[event_mark..]
                .iter()
                .rev()
                .find_map(|event| match event {
                    Event::BeeperHistoryState { chat: c, error } if c == chat => {
                        Some(error.clone())
                    }
                    _ => None,
                });
            Attempt {
                cursors,
                reached: delivered.iter().any(|m| m.id == target),
                oldest: delivered
                    .iter()
                    .min_by_key(|m| m.timestamp)
                    .map(|m| m.id.clone())
                    .unwrap_or_default(),
                error: error.flatten(),
            }
        }

        /// Opens `chat` and jumps to its result, which the page limit stops.
        fn capped_jump(&self, chat: &str) -> Attempt {
            self.open(chat);
            let attempt = self.jump(chat, &format!("{chat}-target"), &format!("{chat}-m0"));
            assert!(!attempt.reached);
            assert_eq!(attempt.cursors.len(), SEARCH_JUMP_MAX_PAGES);
            assert_eq!(attempt.cursors.first().map(String::as_str), Some("c0"));
            assert!(
                attempt
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("safety limit")),
                "{:?}",
                attempt.error
            );
            assert_eq!(attempt.oldest, format!("{chat}-m{SEARCH_JUMP_MAX_PAGES}"));
            attempt
        }
    }

    /// The app's second open of the result: the newest page first, then the
    /// jump from the oldest message the app still holds.
    fn reopen(session: &Session, chat: &str, oldest: &str) -> Attempt {
        session.open(chat);
        session.jump(chat, &format!("{chat}-target"), oldest)
    }

    fn assert_resumed(first: &Attempt, second: &Attempt) {
        assert_eq!(
            second.cursors.first().map(String::as_str),
            Some(format!("c{SEARCH_JUMP_MAX_PAGES}").as_str()),
            "the second jump starts where the first stopped"
        );
        assert!(
            second.cursors.iter().all(|c| !first.cursors.contains(c)),
            "no page is fetched twice"
        );
        assert!(second.reached, "{:?}", second.error);
        assert_eq!(second.error, None);
    }

    #[test]
    fn every_page_tells_which_of_its_messages_were_deleted() {
        let history = History::start();
        let session = Session::connect(&history);
        session.open("a");
        assert_eq!(session.deleted(), ["a-deleted0"], "opening the chat");
        session.send(Command::FetchOlder {
            chat: "a".into(),
            explicit: false,
        });
        assert_eq!(session.deleted(), ["a-deleted1"], "fetching older ones");
        session.jump("a", "a-m2", "a-m1");
        assert_eq!(session.deleted(), ["a-deleted2"], "jumping to a result");
    }

    #[test]
    fn opening_a_capped_result_again_continues_where_the_jump_stopped() {
        let history = History::start();
        let session = Session::connect(&history);
        let first = session.capped_jump("a");
        let second = reopen(&session, "a", &first.oldest);
        assert_resumed(&first, &second);
    }

    #[test]
    fn a_trimmed_transcript_starts_the_jump_again_from_the_newest_page() {
        let history = History::start();
        let session = Session::connect(&history);
        session.capped_jump("a");
        // Leaving the chat kept only its newest 200 messages.
        let restart = reopen(&session, "a", "a-m199");
        assert_eq!(
            restart.cursors.first().map(String::as_str),
            Some("c0"),
            "the pages the app let go of are fetched again, none skipped"
        );
        assert!(!restart.reached);
        assert_eq!(restart.oldest, format!("a-m{SEARCH_JUMP_MAX_PAGES}"));
        // That walk stopped at the limit too: the next open continues it.
        let resumed = reopen(&session, "a", &restart.oldest);
        assert_resumed(&restart, &resumed);
    }

    #[test]
    fn another_chats_jump_neither_takes_nor_drops_a_capped_jump() {
        let history = History::start();
        let session = Session::connect(&history);
        let first = session.capped_jump("a");
        session.open("b");
        let other = session.jump("b", "b-m3", "b-m0");
        assert!(other.reached);
        assert_eq!(
            other.cursors,
            ["c0", "c1", "c2"],
            "the other chat pages from its own newest page"
        );
        let second = reopen(&session, "a", &first.oldest);
        assert_resumed(&first, &second);
    }

    #[test]
    fn a_new_connection_starts_a_capped_jump_again() {
        let history = History::start();
        let before = Session::connect(&history);
        let first = before.capped_jump("a");
        drop(before);
        let after = Session::connect(&history);
        let restart = reopen(&after, "a", &first.oldest);
        assert_eq!(
            restart.cursors.first().map(String::as_str),
            Some("c0"),
            "no cursor carries over from the earlier connection"
        );
        assert!(!restart.reached);
        let resumed = reopen(&after, "a", &restart.oldest);
        assert_resumed(&restart, &resumed);
    }
}
