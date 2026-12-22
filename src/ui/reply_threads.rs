//! Local, loaded-history reply relationships. No network lookup or persisted history changes.
pub use crate::reply_graph::Key;
use crate::{app::App, model::Message};
use std::collections::{HashMap, HashSet};
impl Key {
    fn of(m: &Message) -> Self {
        Self {
            chat: m.chat.clone(),
            id: m.id.clone(),
        }
    }
}
use crate::reply_graph::chain;
#[derive(Clone)]
struct Frame {
    scope: egui::Id,
    account: String,
    ids: Vec<String>,
    replies: HashMap<Key, Vec<Key>>,
    parents: HashMap<Key, Key>,
    rects: HashMap<Key, egui::Rect>,
    hover: Option<Key>,
    /// The hover came from a source's stub: draw its replies, not its parent.
    hover_source: bool,
    /// The hover came from the body of a message, not a stub: draw the line
    /// to its parent and to every loaded reply.
    hover_body: bool,
    chains: HashMap<Key, egui::Rect>,
    /// The messages that are the user's own: their tail is on the right.
    own: HashSet<Key>,
    active: bool,
    included: HashSet<Key>,
    /// Resting stubs, painted by `finish` once it knows which pairs a line
    /// joins: those stubs are left out in the very frame the line appears.
    stubs: Vec<DeferredStub>,
    /// Replies whose quoted original is not among the loaded messages.
    originals: HashMap<Key, Original>,
    /// A tooltip in the transcript (a chain icon's, a source stub's, a
    /// reaction chip's), placed by `finish` once every row is laid out.
    tip: Option<Tip>,
    /// The pass (`Context::cumulative_pass_nr`) `begin` set this up in.
    pass: u64,
    /// The transcript the rows are drawn in (their clip rect). `finish`
    /// runs in the pane around it, header included, so it keeps its lines
    /// inside this.
    viewport: Option<egui::Rect>,
}

/// A transcript tooltip waiting for its place.
#[derive(Clone, Debug)]
pub struct Tip {
    pub widget: egui::Id,
    pub layer: egui::LayerId,
    /// The widget the tooltip belongs to.
    pub anchor: egui::Rect,
    pub place: TipPlace,
    pub viewport: egui::Rect,
    pub label: String,
    pub hint: Option<String>,
    pub dim: egui::Color32,
}
/// How a tooltip is placed off the bubbles.
#[derive(Clone, Copy, Debug)]
pub enum TipPlace {
    /// A reply's chain icon, over the reply's `body`
    /// ([`super::reply_tail::tooltip_rect`]).
    Chain { body: egui::Rect, own: bool },
    /// Any other widget, kept off `keep_off` (the widget or its panel) and
    /// beside `body`, its bubble and whether it is the user's own
    /// ([`super::reply_tail::tooltip_beside`]).
    Beside {
        keep_off: egui::Rect,
        body: Option<(egui::Rect, bool)>,
    },
}

/// Where a reply's original stands when it has no loaded parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Original {
    /// Older history may hold it; the chain icon offers to load it.
    Unloaded,
    /// Older history is on its way.
    Loading,
    /// History is complete, or the original is hidden or revoked.
    Unavailable,
}
/// One resting stub waiting for `finish`.
#[derive(Clone)]
struct DeferredStub {
    key: Key,
    reply: bool,
    body: egui::Rect,
    own: bool,
    ink: egui::Color32,
    clip: egui::Rect,
}
impl Default for Frame {
    fn default() -> Self {
        Self {
            scope: egui::Id::NULL,
            account: String::new(),
            ids: vec![],
            replies: HashMap::new(),
            parents: HashMap::new(),
            rects: HashMap::new(),
            hover: None,
            hover_source: false,
            hover_body: false,
            chains: HashMap::new(),
            own: HashSet::new(),
            active: false,
            included: HashSet::new(),
            stubs: Vec::new(),
            originals: HashMap::new(),
            tip: None,
            pass: 0,
            viewport: None,
        }
    }
}
/// A jump's way back, kept outside any view's scope so it survives the
/// cross-chat navigation the jump itself triggers. The first view whose
/// chats include the jump's origin adopts it into its own scope, where the
/// chips restore in place; any other view offers plain navigation back to
/// the origin message instead (see `pending_nav`).
#[derive(Clone)]
struct Pending {
    account: String,
    source: Key,
    scroll: Option<(egui::Id, egui::scroll_area::State)>,
    thread: Option<Key>,
}
fn pending_id() -> egui::Id {
    egui::Id::new("reply-jump-back-pending")
}
type Shared = std::sync::Arc<std::sync::Mutex<Frame>>;
fn frame(ctx: &egui::Context) -> Option<Shared> {
    ctx.data(|d| d.get_temp::<Shared>(frame_id()))
}
fn frame_id() -> egui::Id {
    egui::Id::new("loaded-reply-frame")
}
pub(crate) fn scope(app: &App, ids: &[String]) -> egui::Id {
    egui::Id::new(("reply-scope", &app.account().id.0, ids))
}
fn index(messages: &[&Message]) -> (HashMap<Key, Vec<Key>>, HashMap<Key, Key>) {
    crate::reply_graph::index(messages.iter().map(|m| {
        (
            Key::of(m),
            m.quoted.as_ref().map(|q| Key {
                chat: q.chat.clone().unwrap_or_else(|| m.chat.clone()),
                id: q.id.clone(),
            }),
        )
    }))
}
/// The replies in this chat whose quoted original is not a loaded parent.
/// Only a quote in the reply's own chat can be loaded from here.
fn originals(
    app: &App,
    messages: &[&Message],
    parents: &HashMap<Key, Key>,
) -> HashMap<Key, Original> {
    let mut out = HashMap::new();
    for m in messages {
        let Some(quoted) = &m.quoted else { continue };
        if quoted.chat.as_ref().is_some_and(|chat| chat != &m.chat) {
            continue;
        }
        let key = Key::of(m);
        if parents.contains_key(&key) {
            continue;
        }
        let Some(conversation) = app.conversations.get(&m.chat) else {
            continue;
        };
        out.insert(
            key,
            if conversation.message(&quoted.id).is_some() || conversation.complete {
                Original::Unavailable
            } else if conversation.loading_older {
                Original::Loading
            } else {
                Original::Unloaded
            },
        );
    }
    out
}
/// Whether this reply's original is missing, and what can be done about it.
pub fn original(ctx: &egui::Context, m: &Message) -> Option<Original> {
    let shared = frame(ctx)?;
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    f.originals.get(&Key::of(m)).copied()
}
fn hidden(app: &App, chat: &str, id: &str) -> bool {
    app.chat(chat).is_none_or(|c| {
        crate::hidden_messages::ids_in(&app.settings.beeper.hidden_messages, &app.later_key(c))
            .contains(id)
    })
}
pub fn begin(app: &App, ui: &egui::Ui, ids: &[String]) {
    let messages: Vec<_> = ids
        .iter()
        .filter_map(|id| app.chat(id).filter(|c| !c.locked))
        .flat_map(|c| {
            app.conversations.get(&c.id).into_iter().flat_map(|v| {
                v.messages.iter().filter(|m| {
                    !hidden(app, &c.id, &m.id)
                        && !matches!(m.content, crate::model::Content::Revoked)
                })
            })
        })
        .collect();
    let (replies, parents) = index(&messages);
    let originals = originals(app, &messages, &parents);
    let scope = scope(app, ids);
    #[cfg(feature = "demo")]
    if crate::demo::reply_thread() {
        let marker = scope.with("demo-seeded");
        if !ui
            .ctx()
            .data(|d| d.get_temp::<bool>(marker))
            .unwrap_or(false)
        {
            demo_open(app, ui.ctx());
            if let Some((id, reply)) = crate::demo::quick_look_shot() {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        scope,
                        Key {
                            chat: ids[0].clone(),
                            id: id.into(),
                        },
                    );
                    if reply {
                        d.insert_temp(scope.with("interactive"), true);
                    }
                });
            }
            ui.ctx().data_mut(|d| d.insert_temp(marker, true));
        }
    }
    let root = ui.ctx().data(|d| d.get_temp::<Key>(scope));
    let active = root.is_some();
    let included = root
        .as_ref()
        .map(|root| chain(root, &parents))
        .unwrap_or_default();
    // The composer is drawn before the messages, which set up their frame
    // again: a tooltip it deferred in this pass waits for their `finish`.
    let pass = ui.ctx().cumulative_pass_nr();
    let tip = frame(ui.ctx()).and_then(|shared| {
        let mut f = shared.lock().unwrap_or_else(|e| e.into_inner());
        if f.pass == pass { f.tip.take() } else { None }
    });
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            frame_id(),
            std::sync::Arc::new(std::sync::Mutex::new(Frame {
                tip,
                pass,
                scope,
                account: app.account().id.0.clone(),
                ids: ids.to_vec(),
                replies,
                parents,
                active,
                included,
                originals,
                ..Default::default()
            })),
        )
    });
    // A jump's way back travels out of band because the jump itself may
    // switch chats. The view whose chats contain the jump's origin adopts
    // it into its own scope, replacing any older return point there; a
    // leftover from another account is stale and dropped. Any other view
    // leaves it for `pending_nav` to offer as plain navigation.
    let pending = ui.ctx().data(|d| d.get_temp::<Pending>(pending_id()));
    if let Some(pending) = pending {
        if pending.account != app.account().id.0 {
            ui.ctx().data_mut(|d| d.remove::<Pending>(pending_id()));
        } else if ids.iter().any(|id| id == &pending.source.chat) {
            ui.ctx().data_mut(|d| {
                d.remove::<Pending>(pending_id());
                d.remove::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"));
                d.remove::<Key>(scope.with("jump-back-thread"));
                if let Some(scroll) = pending.scroll {
                    d.insert_temp(scope.with("jump-back"), scroll);
                }
                if let Some(thread) = pending.thread {
                    d.insert_temp(scope.with("jump-back-thread"), thread);
                }
            });
        }
    }
}
pub fn current(ctx: &egui::Context) -> Option<Key> {
    frame(ctx).and_then(|f| {
        let f = f.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data(|d| d.get_temp::<Key>(f.scope))
    })
}
pub fn owns(app: &App, ctx: &egui::Context) -> bool {
    frame(ctx).is_some_and(|shared| {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        app.chat_view()
            && app.open_chat.as_ref().is_some_and(|id| f.ids.contains(id))
            && scope(app, &f.ids) == f.scope
            && ctx.data(|d| d.get_temp::<Key>(f.scope)).is_some()
    })
}
/// Rebuild from loaded messages at send time, so consecutive sends extend
/// the thread even before another rendering frame updates its cached index.
pub fn default_reply(
    app: &App,
    ctx: &egui::Context,
    chat: &str,
) -> Option<crate::model::ReplyTarget> {
    if !owns(app, ctx) || app.editing.is_some() || app.scheduling_draft.is_some() {
        return None;
    }
    if app.open_chat.as_deref() != Some(chat)
        || app.chat(chat).is_none_or(|destination| {
            !destination.can_send() || (destination.locked && !app.locked_folder_open())
        })
    {
        return None;
    }
    let root = current(ctx)?;
    let conversation = app.conversations.get(chat)?;
    let messages: Vec<_> = conversation
        .messages
        .iter()
        .filter(|m| {
            !hidden(app, chat, &m.id)
                && !matches!(m.content, crate::model::Content::Revoked)
                && !app
                    .pending_media
                    .values()
                    .any(|p| p.visible == m.id && p.job.member.chat == chat)
        })
        .collect();
    let (_, parents) = index(&messages);
    let included = chain(&root, &parents);
    let latest = messages
        .into_iter()
        .filter(|m| included.contains(&Key::of(m)))
        .max_by_key(|m| m.timestamp)?;
    Some(crate::model::ReplyTarget {
        id: latest.id.clone(),
        chat: None,
    })
}

/// Explicit navigation and selection take over the full transcript, without restoring an old offset over the jump.
pub fn leave_for_navigation(ctx: &egui::Context) {
    if let Some(shared) = frame(ctx) {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data_mut(|d| {
            d.remove::<Key>(f.scope);
            d.remove::<bool>(f.scope.with("restore"));
            d.remove::<bool>(f.scope.with("interactive"));
        });
    }
}
pub fn close(ctx: &egui::Context) {
    if let Some(f) = frame(ctx) {
        let f = f.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data_mut(|d| {
            d.remove::<Key>(f.scope);
            d.remove::<bool>(f.scope.with("interactive"));
            d.insert_temp(f.scope.with("restore"), true);
        });
        ctx.request_repaint();
    }
}

/// Chat width below which an open thread fills the view instead of floating
/// as a modal over it.
pub const MODAL_MIN_WIDTH: f32 = 560.0;

/// True while the open thread draws as its own inset modal: the caller keeps
/// the background list rendering (dimmed under the overlay) but yields
/// scrolling and keyboard focus to the thread.
pub fn modal(app: &App, ui: &egui::Ui) -> bool {
    ui.available_width() >= MODAL_MIN_WIDTH && owns(app, ui.ctx())
}

/// The quick look is read-only. "Open thread to reply" activates a composer
/// inside the same inset thread. Narrow windows use the full thread view.
pub(crate) fn interactive(ctx: &egui::Context) -> bool {
    frame(ctx).is_some_and(|shared| {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data(|d| d.get_temp::<bool>(f.scope.with("interactive")))
            .unwrap_or(false)
    })
}
fn open_to_reply(ctx: &egui::Context) {
    if let Some(shared) = frame(ctx) {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data_mut(|d| d.insert_temp(f.scope.with("interactive"), true));
        ctx.request_repaint();
    }
}

/// Whether this message takes part in any loaded reply relationship.
#[cfg(test)]
pub fn is_linked(ctx: &egui::Context, chat: &str, id: &str) -> bool {
    let key = Key {
        chat: chat.to_owned(),
        id: id.to_owned(),
    };
    frame(ctx).is_some_and(|shared| {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        f.parents.contains_key(&key) || f.replies.contains_key(&key)
    })
}

/// The reply a jump from `replies`' parent lands on next: after the last
/// landing, wrapping back to the first.
fn next_reply(replies: &[Key], last: Option<usize>) -> usize {
    match last {
        Some(i) if !replies.is_empty() => (i + 1) % replies.len(),
        _ => 0,
    }
}

/// Remember where a jump started, for the chip that offers the way back:
/// the full-chat scroll position, or the open thread the jump leaves.
/// `source` is the bubble the jump started from; it becomes the navigation
/// target when the jump lands in another chat (see `Pending`).
pub fn prepare_jump_back(ctx: &egui::Context, source: &Key) {
    let Some(shared) = frame(ctx) else {
        return;
    };
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    // The open thread is the way back when the jump leaves one; otherwise
    // the saved full-chat scroll position.
    let (scroll, thread) = if let Some(root) = ctx.data(|d| d.get_temp::<Key>(f.scope)) {
        (None, Some(root))
    } else {
        (
            ctx.data(|d| {
                d.get_temp::<(egui::Id, egui::scroll_area::State)>(f.scope.with("full-scroll"))
            }),
            None,
        )
    };
    if scroll.is_none() && thread.is_none() {
        return;
    }
    // Kept outside this view's scope: the jump may land in another chat,
    // whose begin adopts it or offers it as navigation (see `Pending`).
    // Replacing the slot wholesale keeps one way back, never a stale pair.
    ctx.data_mut(|d| {
        d.insert_temp(
            pending_id(),
            Pending {
                account: f.account.clone(),
                source: source.clone(),
                scroll,
                thread,
            },
        )
    });
    ctx.request_repaint();
}

/// Jump to a message the open thread already shows: queue an in-thread
/// scroll and say whether that was possible. False means the jump has to
/// leave the thread (or there is none) and the caller navigates instead.
pub fn jump_within_thread(ctx: &egui::Context, key: &Key) -> bool {
    let Some(shared) = frame(ctx) else {
        return false;
    };
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    if !(f.active && f.included.contains(key)) {
        return false;
    }
    // Only a view that renders `thread_scroll` can deliver the hop; the
    // linked timeline shows the thread in place but never consumes the
    // queue, so there the caller navigates as if no thread were open.
    let scrollable = ctx
        .data(|d| d.get_temp::<bool>(f.scope.with("thread-scroll-here")))
        .unwrap_or(false);
    if !scrollable {
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(f.scope.with("thread-scroll-to"), key.clone()));
    ctx.request_repaint();
    true
}

/// Ctrl/Command-click on a bubble: a reply jumps to its parent, a parent
/// cycles through its replies (a fading chip names the landing), and an
/// unrelated bubble keeps its old meaning, so the caller falls through to
/// selection. True when this handled the click.
pub fn command_click(
    ctx: &egui::Context,
    chat: &str,
    id: &str,
    actions: &mut Vec<crate::model::Action>,
) -> bool {
    let Some(shared) = frame(ctx) else {
        return false;
    };
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    let key = Key {
        chat: chat.to_owned(),
        id: id.to_owned(),
    };
    if let Some(parent) = f.parents.get(&key).cloned() {
        drop(f);
        if !jump_within_thread(ctx, &parent) {
            prepare_jump_back(ctx, &key);
            actions.push(crate::model::Action::OpenMessage {
                chat: parent.chat,
                message: parent.id,
            });
        }
        return true;
    }
    if let Some(replies) = f.replies.get(&key).filter(|r| !r.is_empty()).cloned() {
        // Each parent remembers its own position: coming back to a parent
        // continues its cycle instead of restarting at the first reply.
        let last = ctx.data(|d| d.get_temp::<usize>(f.scope.with(("cycle", &key))));
        let n = next_reply(&replies, last);
        let target = replies[n].clone();
        ctx.data_mut(|d| {
            d.insert_temp(f.scope.with(("cycle", &key)), n);
            d.insert_temp(
                f.scope.with("cycle-chip"),
                (
                    target.clone(),
                    n + 1,
                    replies.len(),
                    std::time::Instant::now(),
                ),
            );
        });
        drop(f);
        if !jump_within_thread(ctx, &target) {
            prepare_jump_back(ctx, &key);
            actions.push(crate::model::Action::OpenMessage {
                chat: target.chat,
                message: target.id,
            });
        }
        return true;
    }
    false
}

/// The way back a pending jump offers while the user stands outside its
/// origin chat: plain navigation to the message the jump started from.
/// `None` once the origin view has adopted the pending state (its chips
/// restore in place), or when there is none.
fn pending_nav(ctx: &egui::Context) -> Option<Key> {
    let shared = frame(ctx)?;
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    ctx.data(|d| d.get_temp::<Pending>(pending_id()))
        .filter(|p| !f.ids.contains(&p.source.chat))
        .map(|p| p.source.clone())
}

/// The chips that follow a jump: a fading "reply N of M" at the landing,
/// and the standing offer to go back to where the jump started. Returns
/// the origin message when the way back needs a cross-chat navigation the
/// chips cannot perform themselves; the caller turns it into an
/// `OpenMessage` action.
pub fn paint_jump_chips(ui: &egui::Ui, locale: crate::i18n::Locale) -> Option<Key> {
    let shared = frame(ui.ctx())?;
    let (scope, rects, active) = {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        (f.scope, f.rects.clone(), f.active)
    };
    let ctx = ui.ctx();
    let cycle: Option<(Key, usize, usize, std::time::Instant)> =
        ctx.data(|d| d.get_temp(scope.with("cycle-chip")));
    if let Some((landed, n, total, since)) = cycle {
        const FADE: f32 = 1.6;
        let t = since.elapsed().as_secs_f32();
        if t >= FADE {
            ctx.data_mut(|d| {
                d.remove::<(Key, usize, usize, std::time::Instant)>(scope.with("cycle-chip"))
            });
        } else if let Some(rect) = rects.get(&landed) {
            let strength = (FADE - t) / FADE;
            egui::Area::new(egui::Id::new(("reply-cycle-chip", &landed)))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.left_bottom() + egui::vec2(8.0, -4.0))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(ui.visuals().window_fill())
                        .stroke(ui.visuals().window_stroke())
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            let count = if total == 1 {
                                crate::i18n::gettext(locale, "1 reply").into_owned()
                            } else {
                                crate::i18n::gettext(locale, "reply {n} of {total}")
                                    .replace("{n}", &n.to_string())
                                    .replace("{total}", &total.to_string())
                            };
                            ui.label(
                                egui::RichText::new(count)
                                    .small()
                                    .color(ui.visuals().text_color().gamma_multiply(strength)),
                            );
                        });
                });
            ctx.request_repaint();
        }
    }
    if active {
        return None;
    }
    let jump_back: Option<(egui::Id, egui::scroll_area::State)> =
        ctx.data(|d| d.get_temp(scope.with("jump-back")));
    let jump_back_thread: Option<Key> = ctx.data(|d| d.get_temp(scope.with("jump-back-thread")));
    // A jump that landed in another chat offers the way back as plain
    // navigation to the origin message; the chips cannot restore a
    // scroll position or a thread in a view they are not part of.
    let nav = pending_nav(ctx);
    let (label, show) = if jump_back.is_some() || nav.is_some() {
        (
            crate::i18n::gettext(locale, "‹ Back to where you were"),
            true,
        )
    } else if jump_back_thread.is_some() {
        (crate::i18n::gettext(locale, "‹ Back to thread"), true)
    } else {
        ("".into(), false)
    };
    if !show {
        return None;
    }
    let top = ui.clip_rect().center_top() + egui::vec2(0.0, 8.0);
    let outcome = egui::Area::new(egui::Id::new(("reply-jump-back", scope)))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(top)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(ui.visuals().window_fill())
                .stroke(ui.visuals().window_stroke())
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let back = ui.button(label).clicked();
                        let dismiss = ui.small_button("×").clicked();
                        (back, dismiss)
                    })
                    .inner
                })
                .inner
        })
        .inner;
    let (back, dismiss) = outcome;
    if back {
        if let Some((saved_id, saved)) = jump_back {
            saved.store(ctx, saved_id);
            ctx.request_discard("return to where the jump started");
            ctx.data_mut(|d| {
                d.remove::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"))
            });
        } else if let Some(root) = jump_back_thread {
            ctx.data_mut(|d| {
                d.remove::<Key>(scope.with("jump-back-thread"));
                d.insert_temp(scope, root);
            });
            ctx.request_repaint();
        } else if let Some(key) = nav {
            ctx.data_mut(|d| d.remove::<Pending>(pending_id()));
            return Some(key);
        }
    } else if dismiss {
        ctx.data_mut(|d| {
            d.remove::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"));
            d.remove::<Key>(scope.with("jump-back-thread"));
            d.remove::<Pending>(pending_id());
        });
    }
    None
}
pub fn complete_full_scroll(
    ctx: &egui::Context,
    id: egui::Id,
    state: egui::scroll_area::State,
) -> bool {
    let Some(shared) = frame(ctx) else {
        return false;
    };
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    let restore = ctx
        .data_mut(|d| d.remove_temp::<bool>(f.scope.with("restore")))
        .unwrap_or(false);
    if restore
        && let Some((saved_id, saved)) = ctx.data(|d| {
            d.get_temp::<(egui::Id, egui::scroll_area::State)>(f.scope.with("full-scroll"))
        })
    {
        saved.store(ctx, saved_id);
        ctx.request_discard("restore full chat position after thread");
        return true;
    }
    if !f.active {
        ctx.data_mut(|d| d.insert_temp(f.scope.with("full-scroll"), (id, state)));
    }
    false
}
#[cfg(feature = "demo")]
pub fn demo_open(app: &App, ctx: &egui::Context) {
    if let Some(chat) = app.current_chat() {
        let key = scope(app, std::slice::from_ref(&chat.id));
        if let Some(m) = app
            .conversations
            .get(&chat.id)
            .and_then(|c| c.messages.iter().find(|m| m.quoted.is_some()))
        {
            let q = m.quoted.as_ref().unwrap();
            ctx.data_mut(|d| {
                d.insert_temp(
                    key,
                    Key {
                        chat: q.chat.clone().unwrap_or_else(|| m.chat.clone()),
                        id: q.id.clone(),
                    },
                )
            });
        }
    }
}
pub fn active(ctx: &egui::Context) -> bool {
    current(ctx).is_some()
}
pub fn includes(ctx: &egui::Context, m: &Message) -> bool {
    frame(ctx).is_none_or(|f| {
        let f = f.lock().unwrap_or_else(|e| e.into_inner());
        !f.active || f.included.contains(&Key::of(m))
    })
}
pub fn bar(ui: &mut egui::Ui, locale: crate::i18n::Locale) -> bool {
    if !active(ui.ctx()) {
        return false;
    }
    let mut back = false;
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dim, text) = (ui.visuals().weak_text_color(), ui.visuals().text_color());
                back = crate::theme::icon_button(
                    ui,
                    crate::theme::Icon::ArrowLeft,
                    16.0,
                    dim,
                    text,
                    &crate::i18n::gettext(locale, "Back to full chat"),
                )
                .clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    crate::theme::icon_button(
                        ui,
                        crate::theme::Icon::Info,
                        16.0,
                        dim,
                        text,
                        &crate::i18n::gettext(locale, "Thread · known loaded replies only"),
                    );
                });
            });
        });
    if back {
        close(ui.ctx());
    }
    active(ui.ctx())
}
/// Whether the pointer is over one of a message's stub targets, or one of
/// them has keyboard focus.
pub fn marker_hovered(pointer: Option<egui::Pos2>, focused: bool, targets: &[egui::Rect]) -> bool {
    focused || pointer.is_some_and(|p| targets.iter().any(|rect| rect.contains(p)))
}
/// Whether the pointer is over a message body that is actually visible, not
/// the part of it scrolled under the header or composer.
fn body_hovered(ui: &egui::Ui, pointer: Option<egui::Pos2>, body: egui::Rect) -> bool {
    pointer.is_some_and(|p| body.contains(p) && ui.clip_rect().contains(p))
}
pub fn row(
    ui: &mut egui::Ui,
    m: &Message,
    response: &egui::Response,
    _color: egui::Color32,
    _locale: crate::i18n::Locale,
) {
    let key = Key::of(m);
    let Some(shared) = frame(ui.ctx()) else {
        return;
    };
    let mut f = shared.lock().unwrap_or_else(|e| e.into_inner());
    let pass = ui.ctx().cumulative_pass_nr();
    let body = ui
        .ctx()
        .data(|d| {
            d.get_temp::<egui::Rect>(super::conversation::bubble_id(&m.chat, &m.id).with("rect"))
        })
        .unwrap_or(response.rect);
    f.rects.insert(key.clone(), body);
    f.viewport = Some(
        f.viewport
            .map_or(ui.clip_rect(), |seen| seen.union(ui.clip_rect())),
    );
    if m.from_me {
        f.own.insert(key.clone());
    }
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let (marker_active, source_active) = ui.ctx().data(|d| {
        let id = super::conversation::bubble_id(&m.chat, &m.id);
        let reply = d.get_temp::<u64>(id.with("quote-pass")) == Some(pass)
            && marker_hovered(
                pointer,
                d.get_temp::<bool>(id.with("quote-focus")).unwrap_or(false),
                &d.get_temp::<egui::Rect>(id.with("quote"))
                    .into_iter()
                    .collect::<Vec<_>>(),
            );
        let source = d.get_temp::<u64>(id.with("source-stub-pass")) == Some(pass)
            && marker_hovered(
                pointer,
                d.get_temp::<bool>(id.with("source-stub-focus"))
                    .unwrap_or(false),
                &d.get_temp::<egui::Rect>(id.with("source-stub"))
                    .into_iter()
                    .collect::<Vec<_>>(),
            );
        (reply, source)
    });
    if let Some(chain) = ui.ctx().data(|d| {
        let id = super::conversation::bubble_id(&m.chat, &m.id);
        (d.get_temp::<u64>(id.with("quote-pass")) == Some(pass))
            .then(|| d.get_temp::<egui::Rect>(id.with("quote")))
            .flatten()
    }) {
        f.chains.insert(key.clone(), chain);
    }
    if marker_active || source_active {
        f.hover = Some(key.clone());
        f.hover_source = source_active && !marker_active;
        f.hover_body = false;
    } else if f.hover.is_none() && body_hovered(ui, pointer, body) {
        // The line shows from either end: over the body of any message with a
        // loaded parent or loaded replies, a stub or the chain icon not needed.
        let linked = f.parents.contains_key(&key)
            || f.replies
                .get(&key)
                .is_some_and(|replies| !replies.is_empty());
        if linked {
            f.hover = Some(key.clone());
            f.hover_source = false;
            f.hover_body = true;
        }
    }
}
/// Keeps a transcript tooltip for `finish` to place once every row is laid
/// out. Hands it back when no conversation frame will run `finish`.
pub fn defer_tip(ctx: &egui::Context, tip: Tip) -> Option<Tip> {
    match frame(ctx) {
        Some(shared) if !active(ctx) => {
            shared.lock().unwrap_or_else(|e| e.into_inner()).tip = Some(tip);
            None
        }
        _ => Some(tip),
    }
}

/// The bubbles laid out so far in this pass, for keeping a popup off them.
pub fn bubble_rects(ctx: &egui::Context) -> Vec<egui::Rect> {
    frame(ctx).map_or_else(Vec::new, |shared| {
        shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rects
            .values()
            .copied()
            .collect()
    })
}

/// Loaded history determines whether thread navigation is available, never a count label.
pub fn has_replies(ctx: &egui::Context, m: &Message) -> bool {
    frame(ctx).is_some_and(|shared| {
        shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replies
            .get(&Key::of(m))
            .is_some_and(|replies| !replies.is_empty())
    })
}

/// Both reply icons and root icons enter the exact loaded thread.
pub fn open_for_message(ctx: &egui::Context, message: &Message) {
    if let Some(shared) = frame(ctx) {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        let mut root = Key::of(message);
        let mut seen = HashSet::new();
        while seen.insert(root.clone()) {
            let Some(parent) = f.parents.get(&root) else {
                break;
            };
            root = parent.clone();
        }
        ctx.data_mut(|d| {
            d.insert_temp(f.scope, root);
            // A newly opened thread starts as a quick look.
            d.remove::<bool>(f.scope.with("interactive"));
        });
        ctx.request_repaint();
    }
}

/// Length over which a line to an unseen parent fades out at the edge.
const FADE: f32 = 120.0;

/// Room kept around the two ends of a line routed past the edge of the
/// view: more than the router's clearance, so its first and last turns fit.
const ROUTE_MARGIN: f32 = 16.0;

/// A line along `points` that is solid at first and fades to nothing over
/// its last stretch (at most `FADE` long, and never more than the second
/// half of a short line).
fn fade_path(painter: &egui::Painter, points: &[egui::Pos2], color: egui::Color32) {
    let total: f32 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    let fade = FADE.min(total / 2.0);
    let solid = total - fade;
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let len = pair[0].distance(pair[1]);
        let steps = (len / 10.0).ceil().max(1.0) as usize;
        for step in 0..steps {
            let near = pair[0].lerp(pair[1], step as f32 / steps as f32);
            let far = pair[0].lerp(pair[1], (step + 1) as f32 / steps as f32);
            let reached = walked + len * (step + 1) as f32 / steps as f32;
            let factor = if reached <= solid {
                1.0
            } else {
                (1.0 - (reached - solid) / fade).max(0.0)
            };
            painter.line_segment(
                [near, far],
                egui::Stroke::new(1.8, color.gamma_multiply(factor)),
            );
        }
        walked += len;
    }
}

fn box2(r: &egui::Rect) -> crate::reply_router::Box2 {
    crate::reply_router::Box2 {
        l: r.left(),
        t: r.top(),
        r: r.right(),
        b: r.bottom(),
    }
}

/// The reply end of a drawn line: the chain icon in its slot and the solid
/// piece from it down to the bubble.
fn paint_reply_end(painter: &egui::Painter, reply: &Key, chain: egui::Rect, color: egui::Color32) {
    let id = super::conversation::bubble_id(&reply.chat, &reply.id);
    let (lines, ink) = painter.ctx().data(|data| {
        (
            data.get_temp::<Vec<[egui::Pos2; 2]>>(id.with("connector-end")),
            data.get_temp::<egui::Color32>(id.with("chain-ink")),
        )
    });
    for line in lines.into_iter().flatten() {
        painter.line_segment(line, egui::Stroke::new(1.8, color));
    }
    super::reply_tail::paint_chain_in(painter, chain, ink.unwrap_or(color));
}

pub fn finish(ui: &egui::Ui, color: egui::Color32) {
    if active(ui.ctx()) {
        return;
    }
    let Some(shared) = frame(ui.ctx()) else {
        return;
    };
    let tip = {
        let mut f = shared.lock().unwrap_or_else(|e| e.into_inner());
        f.tip
            .take()
            .map(|tip| (tip, f.rects.values().copied().collect::<Vec<_>>()))
    };
    if let Some((tip, rects)) = tip {
        super::conversation::show_tooltip(ui, tip, rects);
    }
    let f = shared.lock().unwrap_or_else(|e| e.into_inner());
    // The lines stay in the transcript: `ui` is the whole pane, and a line
    // to a parent scrolled up under the header would otherwise be drawn
    // over the header.
    let clip = f
        .viewport
        .map_or(ui.clip_rect(), |rows| rows.intersect(ui.clip_rect()));
    let painter = ui.painter().with_clip_rect(clip);
    // A reply's hover draws its own line up to its parent. A source's hover
    // (on its stub, or on a message that only has replies) draws a line to
    // every loaded reply. Over a body, both.
    let pairs: Vec<_> = if let Some(hover) = f.hover.as_ref() {
        let to_parent = f.parents.get(hover).map(|parent| vec![(parent, hover)]);
        let to_replies = || {
            f.replies.get(hover).map(|replies| {
                replies
                    .iter()
                    .map(|child| (hover, child))
                    .collect::<Vec<_>>()
            })
        };
        if f.hover_body {
            // Over a body: the line up to its parent and down to every reply.
            let mut both = to_parent.unwrap_or_default();
            both.extend(to_replies().unwrap_or_default());
            Some(both)
        } else if f.hover_source {
            to_replies().or(to_parent)
        } else {
            to_parent.or_else(to_replies)
        }
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut drawn: (Vec<&Key>, Vec<&Key>) = (Vec::new(), Vec::new());
    for (parent, child) in pairs {
        let (Some(a), Some(b)) = (f.rects.get(parent), f.rects.get(child)) else {
            continue;
        };
        if !a.intersects(clip) || !b.intersects(clip) {
            continue;
        }
        let rect = box2;
        let Some(chain) = f.chains.get(child) else {
            continue;
        };
        // Both ends are in view, but either may be partly under the header
        // or the composer: the line is routed between the whole bubbles, in
        // the transcript's width and as tall as both ends need, and only
        // the part in view is painted. Routed in the view alone, a bubble
        // reaching past its edge had no route, so the pair kept its stubs
        // in one scroll position and had its line in the next.
        let route_area = egui::Rect::from_x_y_ranges(
            clip.x_range(),
            (clip.top().min(a.top()).min(chain.top()) - ROUTE_MARGIN)
                ..=(clip.bottom().max(a.bottom()).max(b.bottom()) + ROUTE_MARGIN),
        );
        let obstacles: Vec<_> = f
            .rects
            .iter()
            .filter(|(key, r)| {
                *key != parent && *key != child && r.intersects(route_area.expand(ROUTE_MARGIN))
            })
            .map(|(_, r)| rect(r))
            .collect();
        // The line starts beyond the parent-end icon, right of the parent.
        // It ends on the top of the reply's chain icon, which hangs over the
        // reply's resting stub: the line comes down the stub's column
        // (owner, #709).
        let end = crate::reply_router::Point {
            x: chain.center().x,
            y: chain.center().y - super::reply_tail::CHAIN_ICON_HALF,
        };
        // An own parent's icon sits in the outer gutter beside it: the line
        // drops from the icon down that gutter, past the rest of a run of
        // own messages, before it turns to the reply (owner's pick for
        // issue 3 on #709). Where the gutter is blocked, the router tries.
        let gutter = f.own.contains(parent).then(|| {
            let icon = super::reply_tail::parent_icon_centre(*a);
            crate::reply_router::route_down_gutter(
                crate::reply_router::Point {
                    x: icon.x,
                    y: icon.y + super::reply_tail::CHAIN_ICON_HALF,
                },
                end,
                &obstacles,
                rect(&route_area),
            )
        });
        let mut start = rect(a);
        start.r += super::reply_tail::PARENT_ICON_REACH;
        let Some(points) = gutter.flatten().or_else(|| {
            crate::reply_router::route_to_tip(
                start,
                false,
                rect(b),
                end,
                &obstacles,
                rect(&route_area),
            )
        }) else {
            continue;
        };
        drawn.0.push(parent);
        drawn.1.push(child);
        let points: Vec<_> = points.iter().map(|p| egui::pos2(p.x, p.y)).collect();
        let color = ui
            .ctx()
            .data(|data| {
                data.get_temp::<egui::Color32>(
                    super::conversation::bubble_id(&child.chat, &child.id).with("connector-color"),
                )
            })
            .unwrap_or(color);
        let stroke = egui::Stroke::new(1.8, color);
        let mut previous = points[0];
        for i in 1..points.len() - 1 {
            let a = points[i - 1];
            let corner = points[i];
            let b = points[i + 1];
            let radius = 4.0_f32
                .min(a.distance(corner) / 2.0)
                .min(b.distance(corner) / 2.0);
            let before = corner + (a - corner).normalized() * radius;
            let after = corner + (b - corner).normalized() * radius;
            painter.line_segment([previous, before], stroke);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [
                    before,
                    before + (corner - before) * 0.66,
                    after + (corner - after) * 0.66,
                    after,
                ],
                false,
                egui::Color32::TRANSPARENT,
                stroke,
            ));
            previous = after;
        }
        painter.line_segment([previous, *points.last().unwrap()], stroke);
        // The parent end carries the same chain icon as the reply end.
        let ink = ui
            .ctx()
            .data(|data| {
                data.get_temp::<egui::Color32>(
                    super::conversation::bubble_id(&child.chat, &child.id).with("chain-ink"),
                )
            })
            .unwrap_or(color);
        super::reply_tail::paint_parent_icon(&painter, *a, ink, color);
        // Over the icon itself the bubble has painted its end already.
        if !(f.hover.as_ref() == Some(child) && !f.hover_source && !f.hover_body) {
            paint_reply_end(&painter, child, *chain, color);
        }
    }
    // A reply hovered while its parent is not loaded or not in view: the
    // line runs straight up to the edge of the view and fades out.
    if let Some(hover) = f.hover.as_ref().filter(|_| !f.hover_source)
        && (f.parents.contains_key(hover) || f.originals.contains_key(hover))
        && !drawn.1.contains(&hover)
        && let Some(chain) = f.chains.get(hover)
        && chain.top() - clip.top() > 12.0
        && chain.bottom() < clip.bottom()
    {
        let color = ui
            .ctx()
            .data(|data| {
                data.get_temp::<egui::Color32>(
                    super::conversation::bubble_id(&hover.chat, &hover.id).with("connector-color"),
                )
            })
            .unwrap_or(color);
        // Up the free gutter, never across another bubble.
        let obstacles: Vec<_> = f
            .rects
            .iter()
            .filter(|(key, _)| *key != hover)
            .map(|(_, r)| box2(r))
            .collect();
        if let Some(path) = crate::reply_router::route_to_edge(box2(chain), &obstacles, box2(&clip))
        {
            let path: Vec<_> = path.iter().map(|p| egui::pos2(p.x, p.y)).collect();
            fade_path(&painter, &path, color);
            // The path starts at the top of the chain's slot; the icon
            // hangs a little lower.
            let x = chain.center().x;
            painter.line_segment(
                [
                    egui::pos2(x, chain.top()),
                    egui::pos2(x, chain.center().y - super::reply_tail::CHAIN_ICON_HALF),
                ],
                egui::Stroke::new(1.8, color),
            );
            // Over the icon itself the bubble has painted its end already.
            if f.hover_body {
                paint_reply_end(&painter, hover, *chain, color);
            }
            drawn.1.push(hover);
        }
    }
    // The resting stubs: every one except the ends of a line just drawn.
    for stub in &f.stubs {
        let hidden = if stub.reply {
            drawn.1.contains(&&stub.key)
        } else {
            drawn.0.contains(&&stub.key)
        };
        if hidden {
            continue;
        }
        let painter = painter.with_clip_rect(stub.clip);
        if stub.reply {
            super::reply_tail::paint_resting_stub(&painter, stub.body, stub.own, stub.ink);
        } else {
            super::reply_tail::paint_source_stub(&painter, stub.body, stub.ink);
        }
    }
}

/// A reply's resting stub. The thread view has none, and a line drawn to the
/// reply's chain icon starts there with nothing beside it, so the stub waits
/// for `finish` instead of painting at once.
pub fn reply_stub(ui: &egui::Ui, m: &Message, body: egui::Rect, ink: egui::Color32) {
    defer_stub(ui, m, true, body, m.from_me, ink);
}

/// A source's resting stub, under the same rules.
pub fn source_stub(ui: &egui::Ui, m: &Message, body: egui::Rect, ink: egui::Color32) {
    defer_stub(ui, m, false, body, m.from_me, ink);
}

fn defer_stub(
    ui: &egui::Ui,
    m: &Message,
    reply: bool,
    body: egui::Rect,
    own: bool,
    ink: egui::Color32,
) {
    match frame(ui.ctx()) {
        Some(shared) => shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stubs
            .push(DeferredStub {
                key: Key::of(m),
                reply,
                body,
                own,
                ink,
                clip: ui.clip_rect(),
            }),
        None if reply => super::reply_tail::paint_resting_stub(ui.painter(), body, own, ink),
        None => super::reply_tail::paint_source_stub(ui.painter(), body, ink),
    }
}
pub fn ordinary(app: &mut App, ui: &mut egui::Ui, chat: &crate::model::Chat) -> bool {
    if !bar(ui, app.locale) {
        return false;
    }
    let Some(root) = current(ui.ctx()) else {
        return false;
    };
    thread_scroll(app, ui, chat, &root);
    true
}

/// Side space between the modal border and its bubbles. The full-bleed thread
/// view keeps its edge-to-edge list; only the inset modal gets this margin.
const MODAL_INSET: f32 = 14.0;

fn inset_thread_scroll(app: &mut App, ui: &mut egui::Ui, chat: &crate::model::Chat, root: &Key) {
    let inner = ui
        .available_rect_before_wrap()
        .shrink2(egui::vec2(MODAL_INSET, 0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        thread_scroll(app, ui, chat, root);
    });
}

/// The thread's own scrolling list of linked bubbles, shared by the
/// full-bleed thread view and the modal: only the frame around it differs.
/// Queued in-thread jumps land here, and paged scrolling (PgUp/PgDn, Home,
/// End) moves this list while the thread owns the view.
fn thread_scroll(app: &mut App, ui: &mut egui::Ui, chat: &crate::model::Chat, root: &Key) {
    if let Some(shared) = frame(ui.ctx()) {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        // This view delivers in-thread jumps; the glyph may queue them here.
        ui.ctx()
            .data_mut(|d| d.insert_temp(f.scope.with("thread-scroll-here"), true));
    }
    let rows: Vec<_> = app
        .conversations
        .get(&chat.id)
        .into_iter()
        .flat_map(|c| c.messages.iter())
        .filter(|m| includes(ui.ctx(), m) && !hidden(app, &chat.id, &m.id))
        .cloned()
        .collect();
    let pending = frame(ui.ctx()).and_then(|shared| {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        ui.ctx().data_mut(|d| {
            let pending = d.get_temp::<Key>(f.scope.with("thread-scroll-to"));
            d.remove::<Key>(f.scope.with("thread-scroll-to"));
            pending
        })
    });
    let mut actions = vec![];
    let output = egui::ScrollArea::vertical()
        .id_salt(("reply-thread", root))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            super::conversation::with_bubble_ns(super::conversation::THREAD_BUBBLE_NS, || {
                // The modal follows a full timeline pass. Never route using
                // stale background coordinates, especially for virtualized rows.
                if let Some(shared) = frame(ui.ctx()) {
                    let mut f = shared.lock().unwrap_or_else(|e| e.into_inner());
                    f.rects.clear();
                    f.chains.clear();
                    f.hover = None;
                }
                ui.set_min_width(ui.available_width());
                if rows.is_empty() {
                    ui.label(crate::i18n::gettext(
                        app.locale,
                        "This thread is no longer available in loaded history.",
                    ));
                }
                let mut landing = None;
                for (index, m) in rows.iter().enumerate() {
                    let right = ui.max_rect().right();
                    let rect = super::conversation::linked_bubble(
                        app,
                        ui,
                        chat,
                        m,
                        None,
                        super::conversation::starts_sender_run(
                            m,
                            index.checked_sub(1).map(|i| &rows[i]),
                        ),
                        true,
                        right,
                        None,
                        &mut actions,
                    );
                    if let (Some(rect), Some(target)) = (rect, pending.as_ref())
                        && target.chat == m.chat
                        && target.id == m.id
                    {
                        landing = Some(rect);
                    }
                    ui.add_space(8.0);
                }
                if let Some(rect) = landing {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                }
            })
        });
    if let Some(scroll) = app.scroll_page.take() {
        let mut state = output.state;
        let page = output.inner_rect.height() * 0.9;
        match scroll {
            crate::model::Scroll::PageUp => state.offset.y = (state.offset.y - page).max(0.0),
            crate::model::Scroll::PageDown => state.offset.y += page,
            crate::model::Scroll::Top => state.offset.y = 0.0,
            crate::model::Scroll::Bottom => {
                // Finite: egui lays out from the stored offset before it can
                // clamp, so infinity would put the rows at nonfinite edges.
                state.offset.y = (output.content_size.y - output.inner_rect.height()).max(0.0);
            }
        }
        state.store(ui.ctx(), output.id);
        ui.ctx().request_repaint();
    }
    app.actions.extend(actions);
}

/// The open thread as an inset modal over the dimmed chat: accent border and
/// banner, its own scroll, a click on the dimmed backdrop or Esc to close.
/// Quick look leaves the composer dimmed outside; reply mode embeds it.
/// `backdrop` is everything the dim veil covers, composer included; `area`
/// is the region the panel insets itself into, including the composer in reply mode.
pub fn modal_overlay(
    app: &mut App,
    ui: &mut egui::Ui,
    chat: &crate::model::Chat,
    backdrop: egui::Rect,
    area: egui::Rect,
) {
    if !modal(app, ui) {
        return;
    }
    let Some(root) = current(ui.ctx()) else {
        return;
    };
    let ctx = ui.ctx().clone();
    let palette = app.conversation_palette();
    let dim = egui::Area::new(egui::Id::new("reply-thread-dim"))
        .order(egui::Order::Foreground)
        .fixed_pos(backdrop.min)
        .show(&ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(backdrop.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0, egui::Color32::from_black_alpha(150));
            response
        })
        .inner;
    if dim.clicked() {
        close(&ctx);
        return;
    }
    let composing = interactive(&ctx);
    let rect = egui::Rect::from_min_max(
        area.min + egui::vec2(42.0, 28.0),
        area.max - egui::vec2(42.0, if composing { 12.0 } else { 56.0 }),
    );
    let tint = crate::theme::tinted_strength(palette.window, palette.accent, 0.08);
    let mut back = false;
    let mut reply = false;
    let mut go: Option<Key> = None;
    let (title, position, previous, next) = quick_look_header(app, &ctx, chat, &root);
    // Left and Right step between threads unless a text field has the keys.
    if !ctx.egui_wants_keyboard_input() {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
            go = previous.clone();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
            go = next.clone();
        }
    }
    egui::Area::new(egui::Id::new("reply-thread-modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(&ctx, |ui| {
            // Registered before the content, so clicks in the gaps between
            // widgets land here and never fall through to the dim backdrop.
            let _swallow = ui.interact(rect, ui.id().with("backdrop"), egui::Sense::click());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                egui::Frame::new()
                    .fill(tint)
                    .stroke(egui::Stroke::new(2.5, palette.accent))
                    .corner_radius(egui::CornerRadius::same(14))
                    .show(ui, |ui| {
                        ui.set_min_size(rect.size());
                        ui.set_max_size(rect.size());
                        egui::Frame::new()
                            .fill(palette.accent)
                            .corner_radius(egui::CornerRadius {
                                nw: 12,
                                ne: 12,
                                sw: 0,
                                se: 0,
                            })
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(rect.width() - 4.0);
                                ui.horizontal(|ui| {
                                    let tint = palette.on_accent;
                                    let dim = tint.gamma_multiply(0.4);
                                    let step = |ui: &mut egui::Ui, icon, tip: &str, on: bool| {
                                        let color = if on { tint } else { dim };
                                        crate::theme::icon_button(ui, icon, 16.0, color, tint, tip)
                                            .clicked()
                                            && on
                                    };
                                    if step(
                                        ui,
                                        crate::theme::Icon::ChevronLeft,
                                        &crate::i18n::gettext(app.locale, "Previous thread"),
                                        previous.is_some(),
                                    ) {
                                        go = previous.clone();
                                    }
                                    ui.label(egui::RichText::new(&title).strong().color(tint))
                                        .on_hover_text(crate::i18n::gettext(
                                            app.locale,
                                            "Known loaded replies only",
                                        ));
                                    ui.label(egui::RichText::new(&position).color(tint));
                                    if step(
                                        ui,
                                        crate::theme::Icon::ChevronRight,
                                        &crate::i18n::gettext(app.locale, "Next thread"),
                                        next.is_some(),
                                    ) {
                                        go = next.clone();
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if crate::theme::icon_button(
                                                ui,
                                                crate::theme::Icon::X,
                                                16.0,
                                                tint,
                                                tint,
                                                &crate::i18n::gettext(app.locale, "Close (Esc)"),
                                            )
                                            .clicked()
                                            {
                                                back = true;
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(2.0);
                        let body = ui.available_rect_before_wrap();
                        if composing {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                                super::conversation::composer(app, ui, chat);
                                inset_thread_scroll(app, ui, chat, &root);
                            });
                        } else {
                            let footer = egui::Rect::from_min_max(
                                egui::pos2(body.left() + 8.0, body.bottom() - 40.0),
                                body.max,
                            );
                            let list = body.with_max_y(footer.top());
                            ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                                inset_thread_scroll(app, ui, chat, &root);
                            });
                            ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
                                if crate::theme::icon_button(
                                    ui,
                                    crate::theme::Icon::Reply,
                                    18.0,
                                    palette.accent,
                                    palette.accent_hover,
                                    &crate::i18n::gettext(app.locale, "Open thread to reply"),
                                )
                                .clicked()
                                {
                                    reply = true;
                                }
                            });
                        }
                    });
            });
        });
    if back {
        close(&ctx);
    } else if reply {
        open_to_reply(&ctx);
        app.focus_composer = true;
    } else if let Some(root) = go
        && let Some(shared) = frame(&ctx)
    {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        ctx.data_mut(|d| d.insert_temp(f.scope, root));
        ctx.request_repaint();
    }
}

/// Title (first line of the root message), "n / N" position among the loaded
/// threads, and the neighbouring roots to step to.
fn quick_look_header(
    app: &App,
    ctx: &egui::Context,
    chat: &crate::model::Chat,
    root: &Key,
) -> (String, String, Option<Key>, Option<Key>) {
    let Some(shared) = frame(ctx) else {
        return Default::default();
    };
    let (replies, parents) = {
        let f = shared.lock().unwrap_or_else(|e| e.into_inner());
        (f.replies.clone(), f.parents.clone())
    };
    let messages = app.conversations.get(&chat.id).map(|c| &c.messages);
    let find = |key: &Key| {
        messages.and_then(|all| all.iter().find(|m| m.chat == key.chat && m.id == key.id))
    };
    let roots = crate::reply_graph::thread_roots(&replies, &parents, |key| {
        find(key).map_or(i64::MAX, |m| m.timestamp)
    });
    let position = roots
        .iter()
        .position(|r| r == root)
        .map(|at| format!("{} / {}", at + 1, roots.len()))
        .unwrap_or_default();
    let title = find(root)
        .map(|m| m.content.summary_in(app.locale))
        .unwrap_or_default();
    let title = if title.chars().count() > 36 {
        format!("{}…", title.chars().take(35).collect::<String>().trim_end())
    } else {
        title
    };
    (
        title,
        position,
        crate::reply_graph::neighbour(&roots, root, -1),
        crate::reply_graph::neighbour(&roots, root, 1),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn m(chat: &str, id: &str, parent: Option<(&str, &str)>) -> Message {
        Message {
            id: id.into(),
            chat: chat.into(),
            sender: "s".into(),
            sender_name: None,
            from_me: false,
            timestamp: 1,
            history_order: None,
            content: crate::model::Content::text("x"),
            status: crate::model::Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: parent.map(|(c, i)| crate::model::Quoted {
                chat: Some(c.into()),
                id: i.into(),
                sender: "s".into(),
                sender_name: None,
                summary: "x".into(),
                labelled: None,
                mentions: vec![],
            }),
            reactions: vec![],
            edited: false,
            mentions: vec![],
            forwarded: false,
            thumbnail: None,
            refused: false,
        }
    }
    fn seeded() -> (tempfile::TempDir, App, egui::Context) {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) =
            App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
        let chat = crate::model::Chat::new("a".into(), "Group".into());
        app.chats.push(chat);
        app.open_chat = Some("a".into());
        app.conversations.insert(
            "a".into(),
            crate::app::Conversation {
                messages: vec![m("a", "1", None), m("a", "2", Some(("a", "1")))],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let key = scope(&app, &["a".into()]);
        ctx.data_mut(|d| {
            d.insert_temp(
                key,
                Key {
                    chat: "a".into(),
                    id: "1".into(),
                },
            )
        });
        (dir, app, ctx)
    }
    #[test]
    fn thread_media_send_defaults_and_retry_quotes_are_preserved() {
        use crate::backend::{Backend, Command};
        use crate::model::{Action, Gif};
        use std::path::PathBuf;
        for kind in 0..6 {
            let (_dir, mut app, ctx) = seeded();
            let (backend, mut commands) = Backend::recording();
            app.backend = backend;
            let action = match kind {
                0 => Action::SendGif(Gif {
                    id: "fixture".into(),
                    still: None,
                    mp4: "https://example.invalid/fixture.mp4".into(),
                    width: 2,
                    height: 2,
                }),
                1 => Action::SendSticker(PathBuf::from("synthetic.webp")),
                2 => {
                    app.recording = Some(crate::audio::Recorder::recorded_fixture(vec![
                            0.0;
                            crate::voice::RATE
                                as usize
                        ]));
                    Action::SendRecording
                }
                3 => Action::SendLocation {
                    chat: "a".into(),
                    latitude: 60.0,
                    longitude: 25.0,
                    quoting: None,
                },
                4 => {
                    app.stage(crate::app::Pending::File(PathBuf::from("synthetic.png")));
                    Action::SendPending {
                        account: app.account().id.clone(),
                        chat: "a".into(),
                        caption: "".into(),
                        mentions: vec![],
                    }
                }
                _ => {
                    app.stage(crate::app::Pending::File(PathBuf::from("retry.png")));
                    let id = app.pending[0].id;
                    app.attachment_retry_quotes.insert(id, "1".into());
                    app.reply_to = Some("1".into());
                    Action::SendPending {
                        account: app.account().id.clone(),
                        chat: "a".into(),
                        caption: "".into(),
                        mentions: vec![],
                    }
                }
            };
            app.apply(action, &ctx);
            let expected = if kind == 5 { "1" } else { "2" };
            let sent: Vec<_> = std::iter::from_fn(|| commands.try_recv().ok()).collect();
            assert!(
                sent.iter().any(|c| matches!(c,
                    Command::SendGif { quoting: Some(q), .. } |
                    Command::SendSticker { quoting: Some(q), .. } |
                    Command::SendVoice { quoting: Some(q), .. } |
                    Command::SendLocation { quoting: Some(q), .. } |
                    Command::SendFiles { quoting: Some(q), .. } if q.id == expected
                )),
                "media kind {kind}"
            );
        }
    }

    #[test]
    fn stale_attachment_account_cannot_set_current_thread_reply() {
        let (_dir, mut app, ctx) = seeded();
        let chat = app.open_chat.clone().unwrap();
        app.apply(
            crate::model::Action::SendPending {
                account: crate::model::AccountId("other-account".into()),
                chat,
                caption: "stale".into(),
                mentions: vec![],
            },
            &ctx,
        );
        assert!(app.reply_to.is_none());
    }
    #[test]
    fn thread_default_rechecks_locked_destination_and_edit_state() {
        let (_dir, mut app, ctx) = seeded();
        assert!(default_reply(&app, &ctx, "a").is_some());
        app.editing = Some("2".into());
        assert!(default_reply(&app, &ctx, "a").is_none());
        app.editing = None;
        app.chats.iter_mut().find(|c| c.id == "a").unwrap().locked = true;
        assert!(default_reply(&app, &ctx, "a").is_none());
    }
    #[test]
    fn thread_default_preserves_explicit_quote_and_tracks_new_members_without_render() {
        let (_dir, mut app, ctx) = seeded();
        let chat = app.open_chat.clone().unwrap();
        let (backend, mut commands) = crate::backend::Backend::recording();
        app.backend = backend;
        app.apply(
            crate::model::Action::SendText {
                chat: chat.clone(),
                text: "first".into(),
                quoting: Some("1".into()),
            },
            &ctx,
        );
        assert!(std::iter::from_fn(|| commands.try_recv().ok()).any(
            |c| matches!(c,crate::backend::Command::SendText {quoting:Some(q),..} if q.id=="1")
        ));
        let mut latest = m("a", "3", Some(("a", "2")));
        latest.timestamp = 999999;
        app.conversations
            .get_mut(&chat)
            .unwrap()
            .messages
            .push(latest);
        app.apply(
            crate::model::Action::SendText {
                chat: chat.clone(),
                text: "next".into(),
                quoting: None,
            },
            &ctx,
        );
        assert!(std::iter::from_fn(|| commands.try_recv().ok()).any(
            |c| matches!(c,crate::backend::Command::SendText {quoting:Some(q),..} if q.id=="3")
        ));
    }
    #[test]
    fn reply_mode_keeps_wide_thread_inset_and_places_composer_inside_it() {
        let (_dir, mut app, ctx) = seeded();
        crate::theme::install(&ctx);
        let chat = app.current_chat().unwrap().clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 700.),
            )),
            ..Default::default()
        };
        let mut quick = ctx.run_ui(input.clone(), |ui| {
            assert!(modal(&app, ui));
            assert!(!interactive(ui.ctx()));
            let area = ui.available_rect_before_wrap();
            modal_overlay(&mut app, ui, &chat, area, area);
        });
        quick.textures_delta.clear();
        let modal_rect = egui::Rect::from_min_max(
            egui::pos2(42.0, 28.0),
            egui::pos2(900.0 - 42.0, 700.0 - 56.0),
        );
        let rects: Vec<egui::Rect> = frame(&ctx)
            .map(|f| f.lock().unwrap().rects.values().copied().collect())
            .unwrap_or_default();
        assert!(!rects.is_empty(), "the thread draws its bubbles");
        for rect in rects {
            assert!(
                rect.left() >= modal_rect.left() + MODAL_INSET - 0.5
                    && rect.right() <= modal_rect.right() - MODAL_INSET + 0.5,
                "bubble {rect:?} must keep space from the modal border {modal_rect:?}"
            );
        }
        assert!(!quick.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Replying in this thread"))));
        open_to_reply(&ctx);
        let mut composing = ctx.run_ui(input, |ui| {
            assert!(interactive(ui.ctx()));
            assert!(
                modal(&app, ui),
                "Reply must keep the inset thread, not escape into full chat"
            );
            let area = ui.available_rect_before_wrap();
            modal_overlay(&mut app, ui, &chat, area, area);
        });
        composing.textures_delta.clear();
        assert!(composing.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Replying in this thread"))));
        close(&ctx);
        assert!(!interactive(&ctx));
        assert!(!owns(&app, &ctx));
    }

    #[test]
    fn a_reply_to_one_message_in_a_thread_shows_it_once_in_the_composer() {
        let (_dir, mut app, ctx) = seeded();
        crate::theme::install(&ctx);
        app.conversations.get_mut("a").unwrap().messages[0].content =
            crate::model::Content::text("Root words");
        let chat = app.current_chat().unwrap().clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 700.),
            )),
            ..Default::default()
        };
        open_to_reply(&ctx);
        let render = |app: &mut App| {
            let mut output = ctx.run_ui(input.clone(), |ui| {
                let area = ui.available_rect_before_wrap();
                modal_overlay(app, ui, &chat, area, area);
            });
            output.textures_delta.clear();
            output
        };
        let label = |output: &egui::FullOutput| {
            output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Replying in this thread")))
        };
        let summaries = |output: &egui::FullOutput| -> Vec<egui::Rect> {
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().contains("Root words") => {
                        Some(t.galley.rect.translate(t.pos.to_vec2()))
                    }
                    _ => None,
                })
                .collect()
        };

        // A reply to one message: only the composer's reply line names it.
        app.reply_to = Some("1".into());
        render(&mut app);
        let replying = render(&mut app);
        let line = ctx
            .data(|d| d.get_temp::<egui::Rect>(crate::ui::conversation::reply_strip_id()))
            .expect("the composer draws its reply line");
        assert!(
            !label(&replying),
            "the thread's own reply label repeats the composer's reply line"
        );
        let bubbles: Vec<egui::Rect> = frame(&ctx)
            .map(|f| f.lock().unwrap().rects.values().copied().collect())
            .unwrap_or_default();
        // The header above the thread titles it by its root's first line.
        let list_top = bubbles
            .iter()
            .map(|b| b.top())
            .fold(f32::INFINITY, f32::min);
        let shown: Vec<egui::Rect> = summaries(&replying)
            .into_iter()
            .filter(|r| r.top() >= list_top - 1.0)
            .collect();
        assert!(
            shown.iter().any(|r| line.expand(1.0).contains_rect(*r)),
            "the reply line shows the replied message: {shown:?} vs {line:?}"
        );
        for rect in &shown {
            assert!(
                line.expand(1.0).contains_rect(*rect)
                    || bubbles.iter().any(|b| {
                        // A bubble's galley spans the list's wrap width.
                        b.expand(1.0).y_range().contains(rect.top())
                            && b.expand(1.0).y_range().contains(rect.bottom())
                    }),
                "the replied message is named only in the reply line and its own bubble, \
                 not again at {rect:?}"
            );
        }

        // Cancelled (or sent): the thread's own label returns as before.
        app.reply_to = None;
        let writing = render(&mut app);
        assert!(
            label(&writing),
            "without a specific reply the thread keeps its own label"
        );
    }

    #[test]
    fn thread_send_defaults_to_latest_loaded_member_and_stops_after_close() {
        let (_dir, app, ctx) = seeded();
        let chat = app.open_chat.clone().unwrap();
        let target = default_reply(&app, &ctx, &chat).expect("thread has a default");
        let root = current(&ctx).unwrap();
        let rows: Vec<_> = app.conversations[&chat].messages.iter().collect();
        let (_, parents) = index(&rows);
        let included = chain(&root, &parents);
        assert!(included.contains(&Key {
            chat: chat.clone(),
            id: target.id.clone()
        }));
        assert_eq!(
            target.id,
            rows.iter()
                .filter(|m| included.contains(&Key::of(m)))
                .max_by_key(|m| m.timestamp)
                .unwrap()
                .id
        );
        close(&ctx);
        assert!(default_reply(&app, &ctx, &chat).is_none());
    }
    #[test]
    fn chain_entry_on_reply_opens_exact_ancestor_not_only_its_descendants() {
        let (_dir, app, ctx) = seeded();
        let reply = app.conversations["a"].message("2").unwrap();
        open_for_message(&ctx, reply);
        assert_eq!(current(&ctx).unwrap().id, "1");
    }
    #[test]
    fn thread_bar_is_icons_only_with_no_text() {
        let ctx = egui::Context::default();
        let scope = egui::Id::new("thread-bar-test-scope");
        let f = Frame {
            scope,
            active: true,
            ..Default::default()
        };
        ctx.data_mut(|d| d.insert_temp(frame_id(), std::sync::Arc::new(std::sync::Mutex::new(f))));
        ctx.data_mut(|d| {
            d.insert_temp(
                scope,
                Key {
                    chat: "chat".into(),
                    id: "root".into(),
                },
            )
        });
        assert!(active(&ctx));
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., 400.),
            )),
            ..Default::default()
        };
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(input, |ui| {
            assert!(bar(ui, crate::i18n::Locale::default()));
        });
        out.textures_delta.clear();
        let drawn: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(
            !drawn
                .iter()
                .any(|t| t.contains("Back to full chat") || t.contains("known loaded replies")),
            "the thread bar draws no text: {drawn:?}"
        );
        let labels: Vec<String> = out
            .platform_output
            .accesskit_update
            .iter()
            .flat_map(|u| u.nodes.iter())
            .filter_map(|(_, n)| n.label().map(str::to_owned))
            .collect();
        assert!(
            labels.iter().any(|l| l == "Back to full chat"),
            "{labels:?}"
        );
    }
    #[test]
    fn thread_has_no_routes_even_for_non_root_replies_and_hover() {
        let ctx = egui::Context::default();
        let scope = egui::Id::new("thread-route-test-scope");
        let mut f = Frame {
            scope,
            active: true,
            ..Default::default()
        };
        let parent = Key {
            chat: "chat".into(),
            id: "parent".into(),
        };
        let child = Key {
            chat: "chat".into(),
            id: "child".into(),
        };
        f.parents.insert(child.clone(), parent.clone());
        f.parents.insert(
            parent.clone(),
            Key {
                chat: "chat".into(),
                id: "root".into(),
            },
        );
        f.hover = Some(child.clone());
        f.rects.insert(
            parent.clone(),
            egui::Rect::from_min_size(egui::pos2(50., 50.), egui::vec2(150., 50.)),
        );
        f.rects.insert(
            child.clone(),
            egui::Rect::from_min_size(egui::pos2(50., 220.), egui::vec2(150., 50.)),
        );
        f.chains.insert(
            child.clone(),
            egui::Rect::from_min_size(egui::pos2(65., 220.), egui::Vec2::ZERO),
        );
        ctx.data_mut(|d| d.insert_temp(frame_id(), std::sync::Arc::new(std::sync::Mutex::new(f))));
        ctx.data_mut(|data| {
            data.insert_temp(
                scope,
                Key {
                    chat: "chat".into(),
                    id: "root".into(),
                },
            )
        });
        assert!(active(&ctx), "the fixture opens an actual scoped thread");
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(500., 400.),
            )),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input.clone(), |ui| finish(ui, egui::Color32::WHITE));
        output.textures_delta.clear();
        assert!(
            !output.shapes.iter().any(|shape| matches!(
                shape.shape,
                egui::Shape::LineSegment { .. } | egui::Shape::CubicBezier(_)
            )),
            "thread routes must not paint, including non-root replies and hover"
        );
        ctx.data_mut(|data| data.remove::<Key>(scope));
        frame(&ctx).unwrap().lock().unwrap().active = false;
        assert!(!active(&ctx), "normal chat has no scoped thread");
        let mut normal = ctx.run_ui(input, |ui| {
            finish(ui, egui::Color32::WHITE);
        });
        normal.textures_delta.clear();
        assert!(
            normal
                .shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::LineSegment { .. })),
            "normal chat hover route remains"
        );
    }
    #[test]
    fn a_source_hover_draws_a_line_to_every_loaded_reply_and_a_reply_hover_only_its_own() {
        let key = |id: &str| Key {
            chat: "chat".into(),
            id: id.into(),
        };
        let draw = |replies: &[&str], hover: &str| {
            let ctx = egui::Context::default();
            let mut f = Frame::default();
            f.rects.insert(
                key("parent"),
                egui::Rect::from_min_size(egui::pos2(50., 40.), egui::vec2(150., 50.)),
            );
            for (i, id) in replies.iter().enumerate() {
                let top = 160. + 160. * i as f32;
                f.rects.insert(
                    key(id),
                    egui::Rect::from_min_size(egui::pos2(250., top), egui::vec2(150., 50.)),
                );
                f.chains.insert(
                    key(id),
                    egui::Rect::from_min_size(egui::pos2(370., top - 36.), egui::vec2(30., 30.)),
                );
                f.parents.insert(key(id), key("parent"));
            }
            f.replies
                .insert(key("parent"), replies.iter().map(|id| key(id)).collect());
            f.hover = Some(key(hover));
            ctx.data_mut(|d| {
                d.insert_temp(frame_id(), std::sync::Arc::new(std::sync::Mutex::new(f)))
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(500., 600.),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| finish(ui, egui::Color32::WHITE));
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter(|s| {
                    matches!(
                        s.shape,
                        egui::Shape::LineSegment { .. } | egui::Shape::CubicBezier(_)
                    )
                })
                .count()
        };
        let one = draw(&["a"], "parent");
        let two_from_parent = draw(&["a", "b"], "parent");
        let two_from_reply = draw(&["a", "b"], "a");
        assert!(one > 0, "a source with one reply draws its line");
        assert!(
            two_from_parent > one,
            "two replies draw more than one: {two_from_parent} vs {one}"
        );
        assert_eq!(two_from_reply, one, "a reply draws only its own line");
    }

    #[test]
    fn the_pointer_or_focus_on_any_stub_target_counts_as_a_hover() {
        let target = egui::Rect::from_min_size(egui::pos2(100., 100.), egui::vec2(24., 16.));
        let other = egui::Rect::from_min_size(egui::pos2(300., 300.), egui::vec2(24., 16.));
        let inside = Some(egui::pos2(110., 108.));
        let outside = Some(egui::pos2(200., 200.));
        assert!(marker_hovered(inside, false, &[other, target]));
        assert!(!marker_hovered(outside, false, &[other, target]));
        assert!(!marker_hovered(None, false, &[target]));
        assert!(marker_hovered(None, true, &[target]), "keyboard focus");
        assert!(!marker_hovered(inside, false, &[]));
    }
    #[test]
    fn explicit_quote_search_and_selection_actions_leave_thread_without_scroll_restore() {
        for action in [
            crate::model::Action::ScrollTo("1".into()),
            crate::model::Action::OpenMessage {
                chat: "a".into(),
                message: "1".into(),
            },
            crate::model::Action::SelectMessage("1".into()),
        ] {
            let (_dir, mut app, ctx) = seeded();
            assert!(active(&ctx));
            app.apply(action, &ctx);
            assert!(!active(&ctx));
            let f = frame(&ctx).unwrap();
            let f = f.lock().unwrap();
            assert!(
                ctx.data(|d| d.get_temp::<bool>(f.scope.with("restore")))
                    .is_none()
            );
        }
    }
    #[test]
    fn stale_thread_frame_does_not_own_settings_or_another_chat() {
        let (_dir, mut app, ctx) = seeded();
        assert!(owns(&app, &ctx));
        app.page = crate::model::Page::Settings;
        assert!(!owns(&app, &ctx));
        app.page = crate::model::Page::Chats;
        app.open_chat = Some("other".into());
        assert!(!owns(&app, &ctx));
    }
    #[test]
    fn index_requires_loaded_exact_chat_and_deduplicates() {
        let a = m("a", "same", None);
        let b = m("b", "same", None);
        let c = m("a", "reply", Some(("b", "same")));
        let missing = m("a", "missing", Some(("c", "same")));
        let (r, p) = index(&[&a, &b, &c, &c, &missing]);
        assert!(!r.contains_key(&Key::of(&a)));
        assert_eq!(r[&Key::of(&b)].len(), 1);
        assert_eq!(p.len(), 1);
    }
    #[test]
    fn thread_includes_descendants_not_unrelated_and_terminates_cycles() {
        let a = m("a", "1", Some(("a", "2")));
        let b = m("a", "2", Some(("a", "1")));
        let c = m("a", "3", Some(("a", "2")));
        let d = m("a", "4", None);
        let (_, p) = index(&[&a, &b, &c, &d]);
        let set = chain(&Key::of(&a), &p);
        assert_eq!(set.len(), 3);
        assert!(!set.contains(&Key::of(&d)));
    }
    #[test]
    fn next_reply_advances_and_wraps() {
        let replies: Vec<Key> = (0..3)
            .map(|i| Key {
                chat: "a".into(),
                id: format!("r{i}"),
            })
            .collect();
        assert_eq!(next_reply(&replies, None), 0);
        assert_eq!(next_reply(&replies, Some(0)), 1);
        assert_eq!(next_reply(&replies, Some(2)), 0);
        assert_eq!(next_reply(&[], None), 0);
        assert_eq!(next_reply(&[], Some(5)), 0);
    }
    #[test]
    fn is_linked_marks_replies_and_parents_only() {
        let (_dir, _app, ctx) = seeded();
        assert!(is_linked(&ctx, "a", "1"), "a parent is linked");
        assert!(is_linked(&ctx, "a", "2"), "a reply is linked");
        assert!(!is_linked(&ctx, "a", "elsewhere"));
        assert!(
            !is_linked(&ctx, "other", "2"),
            "the chat is part of the key"
        );
    }
    #[test]
    fn command_click_on_a_reply_jumps_to_its_parent() {
        let (_dir, _app, ctx) = seeded();
        let mut actions = vec![];
        assert!(command_click(&ctx, "a", "2", &mut actions));
        assert_eq!(
            actions,
            [crate::model::Action::OpenMessage {
                chat: "a".into(),
                message: "1".into(),
            }]
        );
        assert!(command_click(&ctx, "a", "1", &mut actions));
        assert_eq!(actions.len(), 2, "the parent jumps to its reply");
        assert!(!command_click(&ctx, "a", "unrelated", &mut actions));
        assert_eq!(actions.len(), 2, "an unlinked bubble keeps its click");
    }
    #[test]
    fn command_click_on_a_parent_cycles_its_replies() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) =
            App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
        app.chats
            .push(crate::model::Chat::new("a".into(), "Group".into()));
        app.open_chat = Some("a".into());
        app.conversations.insert(
            "a".into(),
            crate::app::Conversation {
                messages: vec![
                    m("a", "1", None),
                    m("a", "2", Some(("a", "1"))),
                    m("a", "3", Some(("a", "1"))),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let mut actions = vec![];
        for expected in ["2", "3", "2"] {
            assert!(command_click(&ctx, "a", "1", &mut actions));
            let Some(crate::model::Action::OpenMessage { message, .. }) = actions.last() else {
                panic!("each click jumps to a reply");
            };
            assert_eq!(message, expected, "the cycle advances and wraps");
        }
    }
    #[test]
    fn jump_within_thread_queues_a_scroll_only_for_shown_messages() {
        // seeded() inserts the root after its first begin; rebuild the
        // frame so it sees the open thread.
        let (_dir, app, ctx) = seeded();
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let f = frame(&ctx).unwrap();
        let scope = f.lock().unwrap().scope;
        // Only a view that renders `thread_scroll` consumes the queued jump;
        // mark one present, as the thread's scroll area does while open.
        ctx.data_mut(|d| d.insert_temp(scope.with("thread-scroll-here"), true));
        let root = Key {
            chat: "a".into(),
            id: "1".into(),
        };
        assert!(jump_within_thread(&ctx, &root), "the root is in the thread");
        assert_eq!(
            ctx.data(|d| d.get_temp::<Key>(scope.with("thread-scroll-to"))),
            Some(root)
        );
        let outside = Key {
            chat: "a".into(),
            id: "unrelated".into(),
        };
        assert!(!jump_within_thread(&ctx, &outside));
    }
    #[test]
    fn command_click_remembers_each_parents_own_cycle_position() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) =
            App::headless(crate::paths::AppDirs::under(dir.path()), Default::default());
        app.chats
            .push(crate::model::Chat::new("a".into(), "Group".into()));
        app.open_chat = Some("a".into());
        app.conversations.insert(
            "a".into(),
            crate::app::Conversation {
                messages: vec![
                    m("a", "1", None),
                    m("a", "2", Some(("a", "1"))),
                    m("a", "3", Some(("a", "1"))),
                    m("a", "4", None),
                    m("a", "5", Some(("a", "4"))),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let mut actions = vec![];
        let mut clicked = |parent: &str| {
            assert!(command_click(&ctx, "a", parent, &mut actions));
            let Some(crate::model::Action::OpenMessage { message, .. }) = actions.last() else {
                panic!("each click jumps to a reply");
            };
            message.clone()
        };
        assert_eq!(clicked("1"), "2");
        assert_eq!(clicked("4"), "5");
        assert_eq!(
            clicked("1"),
            "3",
            "returning to the first parent continues its cycle",
        );
    }
    #[test]
    fn prepare_jump_back_replaces_the_older_return_point() {
        let (_dir, app, ctx) = seeded();
        let source = Key {
            chat: "a".into(),
            id: "2".into(),
        };
        let scope = scope(&app, &["a".into()]);
        // A jump out of the thread leaves only the thread as the way back:
        // an older transcript position must not win in the chips.
        ctx.data_mut(|d| {
            d.insert_temp(
                scope.with("jump-back"),
                (egui::Id::new("scroll"), egui::scroll_area::State::default()),
            );
        });
        prepare_jump_back(&ctx, &source);
        // The way back settles into the view's scope across a frame.
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope.with("jump-back-thread")))
                .is_some()
        );
        assert!(
            ctx.data(
                |d| d.get_temp::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"))
            )
            .is_none(),
            "leaving a thread replaces the stale transcript return point",
        );
        // And the other way: a jump in the transcript clears the thread.
        ctx.data_mut(|d| {
            d.remove::<Key>(scope);
            d.insert_temp(
                scope.with("full-scroll"),
                (egui::Id::new("scroll"), egui::scroll_area::State::default()),
            );
        });
        prepare_jump_back(&ctx, &source);
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        assert!(
            ctx.data(
                |d| d.get_temp::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"))
            )
            .is_some()
        );
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope.with("jump-back-thread")))
                .is_none(),
            "a transcript jump replaces the stale thread return point",
        );
    }
    #[test]
    fn prepare_jump_back_captures_the_open_thread_or_the_full_scroll() {
        let (_dir, app, ctx) = seeded();
        let source = Key {
            chat: "a".into(),
            id: "2".into(),
        };
        let scope = scope(&app, &["a".into()]);
        // The seeded frame has an open thread: the way back is the thread.
        prepare_jump_back(&ctx, &source);
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope.with("jump-back-thread")))
                .is_some()
        );
        // With no thread open, the saved full-chat scroll becomes the way back.
        ctx.data_mut(|d| {
            d.remove::<Key>(scope);
            d.insert_temp(
                scope.with("full-scroll"),
                (egui::Id::new("scroll"), egui::scroll_area::State::default()),
            );
        });
        prepare_jump_back(&ctx, &source);
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        assert!(
            ctx.data(
                |d| d.get_temp::<(egui::Id, egui::scroll_area::State)>(scope.with("jump-back"))
            )
            .is_some()
        );
    }
    /// A jump that lands in another chat cannot restore in place there:
    /// the chip offers plain navigation back to the origin message.
    #[test]
    fn a_cross_chat_jump_offers_navigation_back() {
        let (_dir, app, ctx) = seeded();
        let source = Key {
            chat: "a".into(),
            id: "2".into(),
        };
        prepare_jump_back(&ctx, &source);
        // The jump lands in chat b: its frame must not adopt a's way back.
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["b".into()]));
        output.textures_delta.clear();
        assert_eq!(
            pending_nav(&ctx),
            Some(source),
            "another chat offers navigation back to the origin message",
        );
        let scope_b = scope(&app, &["b".into()]);
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope_b.with("jump-back-thread")))
                .is_none()
        );
        assert!(
            ctx.data(
                |d| d.get_temp::<(egui::Id, egui::scroll_area::State)>(scope_b.with("jump-back"))
            )
            .is_none(),
            "a non-origin view never adopts the way back",
        );
    }
    /// The origin view adopts the pending way back into its own scope,
    /// where the same-chat restore reads it.
    #[test]
    fn the_origin_view_adopts_a_pending_jump_back() {
        let (_dir, app, ctx) = seeded();
        let source = Key {
            chat: "a".into(),
            id: "2".into(),
        };
        prepare_jump_back(&ctx, &source);
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let scope_a = scope(&app, &["a".into()]);
        assert!(
            ctx.data(|d| d.get_temp::<Pending>(pending_id())).is_none(),
            "adopted, not pending",
        );
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope_a.with("jump-back-thread")))
                .is_some()
        );
        assert!(
            pending_nav(&ctx).is_none(),
            "the origin restores in place, no navigation offer",
        );
    }
    /// A pending way back from another account is stale: dropped, never
    /// adopted, never shown.
    #[test]
    fn a_pending_jump_back_from_another_account_is_dropped() {
        let (_dir, app, ctx) = seeded();
        ctx.data_mut(|d| {
            d.insert_temp(
                pending_id(),
                Pending {
                    account: "another-account".into(),
                    source: Key {
                        chat: "a".into(),
                        id: "2".into(),
                    },
                    scroll: None,
                    thread: Some(Key {
                        chat: "a".into(),
                        id: "1".into(),
                    }),
                },
            )
        });
        let mut output = ctx.run_ui(Default::default(), |ui| begin(&app, ui, &["a".into()]));
        output.textures_delta.clear();
        let scope_a = scope(&app, &["a".into()]);
        assert!(ctx.data(|d| d.get_temp::<Pending>(pending_id())).is_none());
        assert!(
            ctx.data(|d| d.get_temp::<Key>(scope_a.with("jump-back-thread")))
                .is_none(),
            "another account's way back is never adopted",
        );
    }
}
