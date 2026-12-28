//! The timed reads on a thread of their own.
//!
//! The control worker takes the app's commands one at a time and waits for
//! each answer, so sends leave in the order they were written. The reads that
//! repeat on a timer (new messages of the open chats, how unconfirmed sends
//! are doing, the chat list, and the receipts of what is loaded) used to run
//! between commands on the same thread, and one slow answer held up every
//! send behind it. They run here instead, one at a time.
//!
//! What both threads need is in [`State`]: which chats to poll, which are
//! gone, what is due, and the sends to follow. The control worker never waits
//! for a request made here.
//!
//! Two things keep the results in order. A chat's messages are read only
//! while this thread holds the chat's lane ([`history::Lanes`]), as before.
//! And a list asked for before a change may still say what was true before
//! it: when a request that changes something finishes meanwhile
//! ([`Api::changes`]), the answer is dropped and asked for again.
use super::history::{Lanes, Pool};
use super::*;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// How often an answer that a change overtook is asked for again before it is
/// shown anyway: a steady stream of changes must not keep the list from ever
/// arriving.
pub(super) const RETRIES: usize = 3;

/// What a send that Beeper accepted is followed as.
pub(super) enum Follow {
    /// A text; with the draft it came from, if any.
    Text(Option<(ChatId, u64)>),
    /// A file, with the row that shows it.
    Media(String, crate::merged::Member),
    /// A forwarded message, with the account it went out on.
    Forward(String),
}

/// A send whose outcome Beeper has not told yet.
struct Pending {
    chat: ChatId,
    id: String,
    since: Instant,
    follow: Follow,
}

/// When each read ran last. A read is due once its interval has passed.
struct Timers {
    messages: Instant,
    chats: Instant,
    receipts: Instant,
}

impl Timers {
    /// At the start the chat list is due and the rest wait their turn.
    fn new() -> Self {
        Self {
            messages: Instant::now(),
            chats: Instant::now() - CHAT_REFRESH,
            receipts: Instant::now(),
        }
    }

    /// `Command::Resumed`: after a wake every poll is due at once. A link
    /// open across sleep can look established while nothing arrives, so
    /// everything is read again instead of waiting the timers out.
    fn all_due(&mut self) {
        self.messages = Instant::now() - MSG_POLL;
        self.chats = Instant::now() - CHAT_REFRESH;
        self.receipts = Instant::now() - RECEIPT_REFRESH;
    }
}

struct State {
    open: Option<ChatId>,
    watched: Vec<ChatId>,
    /// Chats the Server answered 404 for: they are not polled again before
    /// the chat list has them.
    dead: HashSet<ChatId>,
    accounts: Vec<BeeperAccount>,
    timers: Timers,
    /// The push feed reported something: the chat list is due as soon as the
    /// throttle allows.
    feed_refresh: bool,
    /// Sends to follow that this thread has not taken yet.
    new: Vec<Pending>,
    /// How the last read of the chat list ended, for the control worker.
    connected: Option<bool>,
    /// What the app last heard about the live updates of each chat.
    told: HashMap<ChatId, Option<LiveTrouble>>,
    closed: bool,
}

struct Inner {
    state: Mutex<State>,
    ready: Condvar,
    /// Base ids of messages already shown and notified for, per chat, by
    /// either live path: the push feed applies an event at once while the
    /// forward poll catches up right behind it, so both record what they
    /// notified and the later sighting stays silent. Only whoever holds the
    /// chat's lane uses its set.
    applied: Mutex<HashMap<ChatId, HashSet<String>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Inner {
    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut locked(&self.state));
        self.ready.notify_all();
    }

    /// Whether the control worker has ended. The lock is let go before this
    /// returns, so no request is ever made while it is held.
    fn closed(&self) -> bool {
        locked(&self.state).closed
    }

    fn is_live(&self, chat: &ChatId) -> bool {
        let state = locked(&self.state);
        state.open.as_ref() == Some(chat) || state.watched.contains(chat)
    }

    /// The open chat and the watched ones.
    fn live(&self) -> Vec<ChatId> {
        let state = locked(&self.state);
        let mut chats = state.watched.clone();
        if let Some(open) = &state.open
            && !chats.contains(open)
        {
            chats.push(open.clone());
        }
        chats
    }

    fn with_applied<R>(&self, chat: &ChatId, f: impl FnOnce(&mut HashSet<String>) -> R) -> R {
        let mut own = locked(&self.applied).remove(chat).unwrap_or_default();
        let result = f(&mut own);
        locked(&self.applied).insert(chat.clone(), own);
        result
    }
}

/// The control worker's side. Dropping it ends the thread; a request on the
/// way finishes on its own and is not waited for.
pub(super) struct Polls {
    inner: Arc<Inner>,
}

impl Polls {
    pub(super) fn new(
        api: Api,
        accounts: Vec<BeeperAccount>,
        history: &Pool,
        events: std::sync::mpsc::Sender<Event>,
        waker: Waker,
    ) -> Self {
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                open: None,
                watched: Vec::new(),
                dead: HashSet::new(),
                accounts,
                timers: Timers::new(),
                feed_refresh: false,
                new: Vec::new(),
                connected: None,
                told: HashMap::new(),
                closed: false,
            }),
            ready: Condvar::new(),
            applied: Mutex::default(),
        });
        let (own, lanes) = (inner.clone(), history.lanes());
        std::thread::Builder::new()
            .name("beeper-polls".into())
            .spawn(move || {
                let emit = |event: Event| {
                    // An answer that comes after the end is nobody's.
                    if !own.closed() && events.send(event).is_ok() {
                        waker.wake();
                    }
                };
                serve(&own, &api, &lanes, &emit);
            })
            .expect("Beeper poll worker");
        Self { inner }
    }

    pub(super) fn accounts(&self) -> Vec<BeeperAccount> {
        locked(&self.inner.state).accounts.clone()
    }

    pub(super) fn open(&self, chat: ChatId) {
        self.inner.change(|state| state.open = Some(chat));
    }

    pub(super) fn watch(&self, chats: Vec<ChatId>) {
        self.inner.change(|state| state.watched = chats);
    }

    /// Whether the chat is open or watched: its new messages show at once.
    pub(super) fn is_live(&self, chat: &ChatId) -> bool {
        self.inner.is_live(chat)
    }

    pub(super) fn is_dead(&self, chat: &ChatId) -> bool {
        locked(&self.inner.state).dead.contains(chat)
    }

    pub(super) fn bury(&self, chats: impl IntoIterator<Item = ChatId>) {
        locked(&self.inner.state).dead.extend(chats);
    }

    /// Follows a send until Beeper tells how it ended.
    pub(super) fn follow(&self, chat: ChatId, id: String, follow: Follow) {
        self.inner.change(|state| {
            state.new.push(Pending {
                chat,
                id,
                since: Instant::now(),
                follow,
            });
        });
    }

    pub(super) fn messages_due(&self) {
        self.inner
            .change(|state| state.timers.messages = Instant::now() - MSG_POLL);
    }

    pub(super) fn chats_due(&self) {
        self.inner
            .change(|state| state.timers.chats = Instant::now() - CHAT_REFRESH);
    }

    pub(super) fn all_due(&self) {
        self.inner.change(|state| state.timers.all_due());
    }

    /// The push feed reported something.
    pub(super) fn feed_woke(&self) {
        self.inner.change(|state| {
            state.timers.messages = Instant::now() - MSG_POLL;
            state.feed_refresh = true;
        });
    }

    /// How the chat list's last read ended, once per read.
    pub(super) fn take_connected(&self) -> Option<bool> {
        locked(&self.inner.state).connected.take()
    }

    /// Runs `f` on the ids already shown in `chat`. Only while holding its
    /// lane.
    pub(super) fn with_applied<R>(
        &self,
        chat: &ChatId,
        f: impl FnOnce(&mut HashSet<String>) -> R,
    ) -> R {
        self.inner.with_applied(chat, f)
    }
}

impl Drop for Polls {
    fn drop(&mut self) {
        self.inner.change(|state| state.closed = true);
    }
}

/// A kind of timed read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    Messages,
    Chats,
    Receipts,
}

impl State {
    /// The next read to do, with its timer started again.
    fn take_due(&mut self) -> Option<Due> {
        // Events inside the throttle wait for it instead of being dropped.
        if self.feed_refresh && self.timers.chats.elapsed() >= WS_REFRESH_MIN {
            self.feed_refresh = false;
            self.timers.chats = Instant::now() - CHAT_REFRESH;
        }
        // The longest overdue goes first, so slow answers to one kind of
        // read never keep the others from their turn.
        let over = |last: Instant, every: Duration| last.elapsed().checked_sub(every);
        let due = [
            (over(self.timers.messages, MSG_POLL), Due::Messages),
            (over(self.timers.chats, CHAT_REFRESH), Due::Chats),
            (over(self.timers.receipts, RECEIPT_REFRESH), Due::Receipts),
        ]
        .into_iter()
        .filter_map(|(over, due)| Some((over?, due)))
        .max_by_key(|(over, _)| *over)?
        .1;
        let timer = match due {
            Due::Messages => &mut self.timers.messages,
            Due::Chats => &mut self.timers.chats,
            Due::Receipts => &mut self.timers.receipts,
        };
        *timer = Instant::now();
        Some(due)
    }

    /// How long until a read is due by its timer.
    fn wait(&self) -> Duration {
        let left = |last: Instant, every: Duration| every.saturating_sub(last.elapsed());
        let mut wait = left(self.timers.messages, MSG_POLL)
            .min(left(self.timers.chats, CHAT_REFRESH))
            .min(left(self.timers.receipts, RECEIPT_REFRESH));
        if self.feed_refresh {
            wait = wait.min(left(self.timers.chats, WS_REFRESH_MIN));
        }
        wait.max(Duration::from_millis(1))
    }
}

fn serve(inner: &Inner, api: &Api, lanes: &Lanes, emit: &dyn Fn(Event)) {
    let mut pending: Vec<Pending> = Vec::new();
    let mut listed = None;
    // The chats whose receipts could not be read at their turn.
    let mut late: Vec<ChatId> = Vec::new();
    loop {
        let due = {
            let mut state = locked(&inner.state);
            loop {
                if state.closed {
                    return;
                }
                if let Some(due) = state.take_due() {
                    break due;
                }
                let wait = state.wait();
                state = inner
                    .ready
                    .wait_timeout(state, wait)
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0;
            }
        };
        match due {
            Due::Messages => {
                let _span = crate::perf::timer("poll:messages");
                poll_messages(inner, api, lanes, emit);
                for new in std::mem::take(&mut locked(&inner.state).new) {
                    // A forward already followed is not followed twice.
                    let known = matches!(new.follow, Follow::Forward(_))
                        && pending.iter().any(|old| {
                            matches!(old.follow, Follow::Forward(_))
                                && old.chat == new.chat
                                && old.id == new.id
                        });
                    if !known {
                        pending.push(new);
                    }
                }
                pending.retain(|send| !inner.closed() && keeps_following(api, send, emit));
                late.retain(|chat| inner.is_live(chat));
                late = refresh_receipts(late, api, lanes, emit);
            }
            Due::Chats => {
                let _span = crate::perf::timer("poll:inventory");
                let mut accounts = locked(&inner.state).accounts.clone();
                let (connected, chats) = read_inventory(api, &mut accounts, emit);
                {
                    let mut state = locked(&inner.state);
                    state.accounts = accounts;
                    state.connected = Some(connected);
                }
                revive_listed(inner, &chats, emit);
                announce_listed(inner, api, lanes, &mut listed, chats, emit);
            }
            Due::Receipts => {
                let _span = crate::perf::timer("poll:receipts");
                late = refresh_receipts(inner.live(), api, lanes, emit);
            }
        }
    }
}

/// A chat on the list is not gone, whatever Beeper answered for it before:
/// while it starts, it does not know every chat yet. The app hears so too, and
/// asks for the page that failed.
fn revive_listed(inner: &Inner, chats: &[ListedChat], emit: &dyn Fn(Event)) {
    let back: Vec<ChatId> = {
        let dead = &mut locked(&inner.state).dead;
        chats
            .iter()
            .filter_map(|listed| dead.take(&listed.chat))
            .collect()
    };
    for chat in back {
        emit(Event::BeeperHistoryState { chat, error: None });
    }
}

/// Announces the chats' newest messages that the last list did not have. The
/// push feed tells of a message sooner; this is for when it is missing or its
/// payload could not be used. The first list tells only where to start from.
fn announce_listed(
    inner: &Inner,
    api: &Api,
    lanes: &Lanes,
    listed: &mut Option<HashMap<ChatId, String>>,
    chats: Vec<ListedChat>,
    emit: &dyn Fn(Event),
) {
    let newest: Vec<_> = chats
        .into_iter()
        .filter_map(|listed| Some((listed.chat, listed.unread, listed.newest?)))
        .collect();
    if newest.is_empty() {
        return;
    }
    let ids = newest
        .iter()
        .map(|(chat, _, message)| (chat.clone(), message.id.clone()));
    let Some(before) = listed.replace(ids.collect()) else {
        return;
    };
    for (chat, unread, message) in newest {
        // The open chats are read on their own timer.
        if unread && before.get(&chat) != Some(&message.id) && !inner.is_live(&chat) {
            lanes.hold(&chat, |_| {
                inner.with_applied(&chat, |told| {
                    announce(api, &chat, &[message], told, emit);
                });
            });
        }
    }
}

fn poll_messages(inner: &Inner, api: &Api, lanes: &Lanes, emit: &dyn Fn(Event)) {
    let targets: Vec<ChatId> = {
        let state = locked(&inner.state);
        let targets = if state.watched.is_empty() {
            state.open.clone().into_iter().collect()
        } else {
            state.watched.clone()
        };
        targets
            .into_iter()
            .filter(|chat| !state.dead.contains(chat))
            .collect()
    };
    // Each event wakes the window, so "all is well" is told only once.
    let emit = &|event: Event| {
        if let Event::BeeperLiveState { chat, error } = &event
            && locked(&inner.state)
                .told
                .insert(chat.clone(), error.clone())
                .is_some_and(|last| last == *error)
        {
            return;
        }
        emit(event);
    };
    for chat in targets {
        // A chat whose page is still loading is polled after it, from the
        // cursor that page leaves.
        let gone = lanes.hold(&chat, |cursors| {
            inner.with_applied(&chat, |applied| {
                poll_newer(api, &chat, cursors, applied, emit)
            })
        });
        if gone == Some(true) {
            locked(&inner.state).dead.insert(chat);
        }
    }
}

fn keeps_following(api: &Api, send: &Pending, emit: &dyn Fn(Event)) -> bool {
    let elapsed = send.since.elapsed();
    match &send.follow {
        Follow::Media(local, member) => {
            poll_media_send(api, local, member, &send.id, elapsed, emit)
        }
        Follow::Forward(account) => {
            poll_forward_mark(api, &send.chat, &send.id, account, elapsed, emit)
        }
        Follow::Text(draft) => {
            poll_draft_send(api, &send.chat, &send.id, elapsed, draft.as_ref(), emit)
        }
    }
}

/// Receipt refresh: the forward-only poll never re-returns already loaded
/// messages, so their delivery/read ticks stall. Refetch the open chat's
/// newest page on a slow cadence; the UI merge upserts by id, so scroll
/// position, composer and read state are untouched and no extra notifications
/// fire (no Incoming events here). A linked person's other chats are watched,
/// not open, and their ticks stall the same way, so every watched chat is
/// refreshed. Returns the chats that were busy with another request, to be
/// read as soon as it is over.
fn refresh_receipts(
    mut chats: Vec<ChatId>,
    api: &Api,
    lanes: &Lanes,
    emit: &dyn Fn(Event),
) -> Vec<ChatId> {
    chats.retain(|chat| {
        let read = lanes.hold(chat, |_| {
            let page = api.settled(RETRIES, || api.list_messages(chat, None, None));
            let Ok(page) = page else {
                return;
            };
            // The forward-only poll never tells that a loaded message went.
            emit_deleted(chat, &page.items, emit);
            let mut messages: Vec<Message> = page
                .items
                .iter()
                .filter(|m| !m.is_hidden && !m.is_deleted)
                .flat_map(|m| api.map_messages(m, chat))
                .collect();
            messages.sort_by_key(|m| m.timestamp);
            if !messages.is_empty() {
                emit(Event::Messages {
                    chat: chat.clone(),
                    messages,
                    older: false,
                    complete: false,
                });
            }
        });
        read.is_none()
    });
    chats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wake_makes_every_poll_due_at_once() {
        let mut timers = Timers::new();
        timers.all_due();
        assert!(timers.chats.elapsed() >= CHAT_REFRESH);
        assert!(timers.messages.elapsed() >= MSG_POLL);
        assert!(timers.receipts.elapsed() >= RECEIPT_REFRESH);
    }

    #[test]
    fn a_read_that_is_always_due_leaves_the_others_their_turn() {
        let mut state = State {
            open: None,
            watched: Vec::new(),
            dead: HashSet::new(),
            accounts: Vec::new(),
            timers: Timers::new(),
            feed_refresh: false,
            new: Vec::new(),
            connected: None,
            told: HashMap::new(),
            closed: false,
        };
        state.timers.all_due();
        let mut done = Vec::new();
        for _ in 0..3 {
            done.push(state.take_due().expect("a read is due"));
            state.timers.messages = Instant::now() - MSG_POLL;
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(done.contains(&Due::Chats), "{done:?}");
        assert!(done.contains(&Due::Receipts), "{done:?}");
    }
}
