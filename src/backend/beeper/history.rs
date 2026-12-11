//! Chat history requests on their own threads.
//!
//! Beeper Desktop may be reached through a slow SSH tunnel, so every request
//! costs at least a round trip. On the control worker, opening a chat waited
//! behind read marks, sends and the timed polls, and the chats of a linked
//! person loaded one after another. Now a router takes the app's history
//! commands (`LoadChat`, `LoadRestoredChat`, `LoadUntil`, `FetchOlder`,
//! `ResolveQuotes`) off the command queue before the control worker sees it
//! and runs them here, on a few threads, with the same Events and waker. The
//! control worker still hears every `LoadChat`, so it polls the chat the app
//! opened.
//!
//! Order: the requests for one chat run one at a time, in the order the app
//! asked for them, so an older page starts from the cursor the page before it
//! left and is never applied before the first page. Different chats load side
//! by side. The control worker polls a chat, and applies its push events,
//! only while no request for it is queued or running here ([`Pool::lane`]):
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
    /// `LoadUntil`: older pages until `id` is loaded.
    Until { chat: ChatId, id: String },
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
            Command::LoadUntil { chat, id, .. } => {
                self.submit(Job::Until { chat, id });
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

    /// Runs `f` on `chat`'s cursors while holding its lane, so no history
    /// request for the chat starts meanwhile. `None`, without running `f`,
    /// when a request for the chat is queued or on the way.
    pub(super) fn lane<R>(
        &self,
        chat: &ChatId,
        f: impl FnOnce(&mut HashMap<ChatId, ChatCursors>) -> R,
    ) -> Option<R> {
        let id = {
            let mut state = self.inner.lock();
            if state.busy(chat) {
                return None;
            }
            state.claim(Some(chat.clone()), None)
        };
        let result = self.inner.with_cursors(chat, f);
        self.inner.release(id);
        Some(result)
    }

    /// Chats Beeper answered 404 for since the last call.
    pub(super) fn take_dead(&self) -> HashSet<ChatId> {
        std::mem::take(&mut self.inner.lock().dead)
    }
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
        Job::Until { chat, id } => {
            let _span = crate::perf::timer("history:until");
            inner.with_cursors(&chat, |cursors| {
                load_until_message(api, cursors, &chat, &id, emit)
            });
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
