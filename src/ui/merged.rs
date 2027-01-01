//! One local person timeline, with exact member routing and no remote merge calls.
use crate::{
    app::App,
    merged::{Member, Person},
    model::{Action, Chat, ChatKind},
};
/// A selection holds the messages of one chat, so selecting messages stays
/// in single chats. Every other row action names its message's own chat.
fn selects_messages(action: &Action) -> bool {
    matches!(
        action,
        Action::SelectMessage(_) | Action::SweepMessages { .. }
    )
}

/// What a linked row could not do, said once after the rows are drawn.
#[derive(Clone, Copy)]
enum Refused {
    Selecting,
    ComposerBusy,
}

#[derive(Clone, Default)]
struct RowCache {
    width: f32,
    /// Row heights by chat and message id, so a lookup borrows the two
    /// strings instead of copying them for every loaded row of every frame.
    heights: std::collections::HashMap<String, std::collections::HashMap<String, f32>>,
    count: usize,
    widths: crate::run_widths::WidthBook,
}

impl RowCache {
    fn height(&self, chat: &str, id: &str) -> Option<f32> {
        self.heights.get(chat)?.get(id).copied()
    }

    fn note_height(&mut self, chat: &str, id: &str, height: f32) {
        let by_id = self.heights.entry(chat.to_owned()).or_default();
        self.count += usize::from(!by_id.contains_key(id));
        by_id.insert(id.to_owned(), height);
    }

    fn clear(&mut self) {
        self.heights.clear();
        self.count = 0;
    }
}

/// The local calendar day a timestamp falls on, for day headers.
fn day_stamp(timestamp: i64) -> String {
    crate::util::day_key(timestamp)
        .map(|date| date.to_string())
        .unwrap_or_default()
}
#[derive(Clone, Default)]
struct State {
    catch_up: Option<crate::merged::CatchUp>,
    /// Which chats could not load older messages, after the last attempt.
    older_note: Option<String>,
    destination: Option<Member>,
    reply: Option<(Member, String)>,
    explicit: bool,
    /// The destination and whether it was chosen, from before an edit
    /// moved the composer to the edited message's chat.
    before_edit: Option<(Option<Member>, bool)>,
}
/// Cancel the displayed person's cached reply at the deferred action boundary.
/// Clearing only App::reply_to lets the next linked frame restore the quote.
/// An explicitly chosen destination remains useful for the unquoted draft.
pub(crate) fn cancel_reply(app: &App, ctx: &egui::Context) {
    let Some(current) = app
        .open_chat
        .as_deref()
        .and_then(|id| app.chat(id))
        .and_then(Member::of)
    else {
        return;
    };
    let Some(person) = app
        .settings
        .beeper
        .people
        .iter()
        .find(|person| person.members.contains(&current))
    else {
        return;
    };
    let key = egui::Id::new(("linked-person-state", &person.members));
    ctx.data_mut(|data| {
        if let Some(mut state) = data.get_temp::<State>(key) {
            state.reply = None;
            if !state.explicit {
                state.destination = None;
            }
            data.insert_temp(key, state);
        }
    });
}

/// Reply-only drafts also own their existing source and quote.
pub(crate) fn has_reply(app: &App, ctx: &egui::Context, source: &Member) -> bool {
    app.settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(source))
        .filter(|person| {
            app.chat(&source.chat)
                .is_some_and(|chat| valid_members(app, person, chat).len() >= 2)
        })
        .is_some_and(|p| {
            let key = egui::Id::new(("linked-person-state", &p.members));
            ctx.data(|data| data.get_temp::<State>(key))
                .is_some_and(|state| state.reply.is_some())
        })
}

/// Explicit New message source selection, never a primary-source fallback.
pub(crate) fn prepare_destination(app: &App, ctx: &egui::Context, source: &Member) {
    let Some(person) = app
        .settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(source))
    else {
        return;
    };
    let key = egui::Id::new(("linked-person-state", &person.members));
    ctx.data_mut(|data| {
        let mut state = data.get_temp::<State>(key).unwrap_or_default();
        state.destination = Some(source.clone());
        state.explicit = true;
        state.reply = None;
        data.insert_temp(key, state);
    });
}

/// Resolve attachments through the same exact source picker as new text.
/// The visible member is only the draft owner, never an implicit fallback.
pub(crate) fn attachment_destination(
    app: &App,
    ctx: &egui::Context,
) -> Result<Option<String>, std::borrow::Cow<'static, str>> {
    let Some(chat) = app.open_chat.as_deref().and_then(|id| app.chat(id)) else {
        return Ok(None);
    };
    let Some(current) = Member::of(chat) else {
        return Ok(None);
    };
    let Some(person) = app
        .settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(&current))
    else {
        return Ok(None);
    };
    let valid = valid_members(app, person, chat);
    // A degraded link renders the ordinary chat. Never use its old destination
    // or cached reply state, but keep refusing an invalid visible source.
    if valid.len() < 2 && valid.contains(&current) {
        return Ok(None);
    }
    if !(2..=8).contains(&valid.len()) {
        return Err(crate::i18n::gettext(
            app.locale,
            "Linked person unavailable. Open a source chat separately.",
        ));
    }
    let key = egui::Id::new(("linked-person-state", &person.members));
    let state = ctx
        .data(|data| data.get_temp::<State>(key))
        .unwrap_or_default();
    let destination = if state.destination.is_some() {
        state.destination.as_ref()
    } else {
        person
            .default_destination(&valid)
            .map_err(|_| crate::i18n::gettext(app.locale, "Primary chat unavailable. Choose a destination explicitly; no fallback was selected."))?
    };
    let Some(destination) = destination.filter(|member| valid.contains(member)) else {
        return Err(crate::i18n::gettext(
            app.locale,
            "Choose a destination for this linked chat before attaching files.",
        ));
    };
    if !app.chat(&destination.chat).is_some_and(Chat::can_send) {
        return Err(crate::i18n::gettext(
            app.locale,
            "The selected source chat cannot send messages.",
        ));
    }
    Ok(Some(destination.chat.clone()))
}

pub(crate) fn valid_members(app: &App, person: &Person, chat: &Chat) -> Vec<Member> {
    person
        .members
        .iter()
        .filter(|m| {
            app.chats.iter().any(|c| {
                m.matches(c)
                    && c.kind == ChatKind::Direct
                    && c.backend_origin == chat.backend_origin
                    && app.chats.iter().filter(|known| known.id == c.id).count() == 1
            })
        })
        .cloned()
        .collect()
}

/// What "Load older" could not do, once it stopped: the networks whose older
/// messages did not come, and why. `None` when every chat caught up or ran out.
fn older_note(app: &App, catch_up: &crate::merged::CatchUp) -> Option<String> {
    let mut not_now = Vec::new();
    let mut empty = Vec::new();
    for (chat, why) in catch_up.stopped() {
        let source = app.chat(chat).map(network_label).unwrap_or("Chat");
        let list = match why {
            crate::merged::Stopped::NotNow => &mut not_now,
            crate::merged::Stopped::NoProgress => &mut empty,
        };
        if !list.contains(&source) {
            list.push(source);
        }
    }
    let mut parts = Vec::new();
    if !not_now.is_empty() {
        parts.push(format!(
            "{}: older messages can't be requested right now (phone not connected, or waiting after an empty answer). Press Load older to try again.",
            not_now.join(", ")
        ));
    }
    if !empty.is_empty() {
        parts.push(format!(
            "{}: {}",
            empty.join(", "),
            crate::i18n::gettext(app.locale, "No older messages returned.")
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}
// Drive the real no-progress planner, not a separately drawn screenshot label.
#[cfg(any(test, feature = "demo"))]
fn empty_page_fixture(app: &App, person: &Person, ctx: &egui::Context) {
    let Some(member) = person.members.first() else {
        return;
    };
    let mut catch_up = crate::merged::CatchUp::new(100);
    catch_up.asked(&member.chat, 100);
    catch_up.plan(&[crate::merged::Paging {
        chat: member.chat.clone(),
        oldest: Some(100),
        exhausted: false,
        busy: false,
    }]);
    let key = egui::Id::new(("linked-person-state", &person.members));
    ctx.data_mut(|data| {
        let mut state = data.get_temp::<State>(key).unwrap_or_default();
        state.catch_up = None;
        state.older_note = older_note(app, &catch_up);
        data.insert_temp(key, state);
    });
}

/// Command maps to Cmd on macOS and Ctrl elsewhere, matching the rest of the app.
pub fn latest_reply_shortcut() -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT | egui::Modifiers::ALT,
        egui::Key::R,
    )
}
/// A plain reply resumes the conversation on the other person's latest source.
pub fn incoming_bridge_shortcut() -> egui::KeyboardShortcut {
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::R)
}

fn incoming_reply(app: &App, valid: &[Member]) -> Option<(Member, String)> {
    let latest = valid
        .iter()
        .filter_map(|member| app.conversations.get(&member.chat))
        .flat_map(|conversation| &conversation.messages)
        .filter(|message| {
            !message.from_me && !matches!(message.content, crate::model::Content::Revoked)
        })
        .max_by(|a, b| {
            a.timestamp
                .cmp(&b.timestamp)
                .then(a.chat.cmp(&b.chat))
                .then(a.history_order.cmp(&b.history_order))
                .then(a.id.cmp(&b.id))
        })?;
    valid
        .iter()
        .find(|member| member.chat == latest.chat)
        .cloned()
        .map(|member| (member, latest.id.clone()))
}

/// Saved exact membership, independent of whether the timeline can render.
fn saved_person_for_view<'a>(app: &'a App, chat: &Chat) -> Option<&'a Person> {
    if chat.backend_account.is_none()
        || chat.kind != ChatKind::Direct
        || app.chats.iter().filter(|c| c.id == chat.id).count() != 1
    {
        return None;
    }
    let current = Member::of(chat)?;
    app.settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(&current))
}

/// Only an available linked timeline owns shortcuts and message routing.
pub(crate) fn person_for_view<'a>(app: &'a App, chat: &Chat) -> Option<&'a Person> {
    saved_person_for_view(app, chat).filter(|person| valid_members(app, person, chat).len() >= 2)
}

pub fn show(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> bool {
    let Some(person) = saved_person_for_view(app, chat).cloned() else {
        // Linking lives in Contact info; the conversation top stays clean.
        return false;
    };
    let valid = valid_members(app, &person, chat);
    if valid.len() < 2 {
        app.ensure_person_loaded(&[]);
        return false;
    }
    if valid.len() > 8 {
        ui.label("Linked view supports up to 8 exact member chats.");
        return true;
    }
    let ids: Vec<_> = valid.iter().map(|m| m.chat.clone()).collect();
    app.ensure_person_loaded(&ids);
    super::reply_threads::begin(app, ui, &ids);
    #[cfg(feature = "demo")]
    if crate::demo::older_empty() {
        empty_page_fixture(app, &person, ui.ctx());
    }
    let key = egui::Id::new(("linked-person-state", &person.members));
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<State>(key))
        .unwrap_or_default();
    // Demo captures seed a reply through a real route.
    #[cfg(feature = "demo")]
    if crate::demo::linked_reply() {
        let mut latest: Option<(Member, String, i64)> = None;
        for member in &valid {
            if let Some(conversation) = app.conversations.get(&member.chat) {
                for message in &conversation.messages {
                    if latest
                        .as_ref()
                        .is_none_or(|(_, _, ts)| message.timestamp > *ts)
                    {
                        latest = Some((member.clone(), message.id.clone(), message.timestamp));
                    }
                }
            }
        }
        if let Some((member, id, _)) = latest {
            state.reply = Some((member.clone(), id));
            state.destination = Some(member);
        }
    }
    if state
        .destination
        .as_ref()
        .is_some_and(|m| !valid.contains(m))
    {
        state = State::default();
    }
    // A reply whose source left the link is dropped, never re-routed, and
    // the note below says so.
    let mut reply_cleared = false;
    if state
        .reply
        .as_ref()
        .is_some_and(|(source, _)| !valid.contains(source))
    {
        state.reply = None;
        reply_cleared = true;
    }
    // An edit is saved in its message's own chat: while it lasts the
    // composer writes there, and afterwards what was chosen before returns.
    let edited = app
        .edit_chat()
        .and_then(|chat| valid.iter().find(|member| member.chat == chat))
        .cloned();
    if let Some(member) = edited {
        if state.before_edit.is_none() {
            state.before_edit = Some((state.destination.clone(), state.explicit));
        }
        state.reply = None;
        state.destination = Some(member);
        state.explicit = true;
    } else if let Some((destination, explicit)) = state.before_edit.take() {
        // A reply's own route ended with the reply, as in a single chat.
        state.destination = destination.filter(|member| explicit && valid.contains(member));
        state.explicit = explicit && state.destination.is_some();
    }
    let mut routing_error = reply_cleared.then_some(
        "The chat you were replying in is no longer linked, so that reply was cleared. Pick a destination or reply again.",
    );
    if state.destination.is_none() && state.reply.is_none() {
        match person.default_destination(&valid) {
            Ok(primary) => state.destination = primary.cloned(),
            Err(error) => routing_error = Some(error),
        }
    }
    if let Some(mut catch_up) = state.catch_up.take() {
        let paging: Vec<_> = valid
            .iter()
            .map(|m| {
                let conversation = app.conversations.get(&m.chat);
                crate::merged::Paging {
                    chat: m.chat.clone(),
                    oldest: conversation
                        .and_then(|c| c.messages.first())
                        .map(|message| message.timestamp),
                    exhausted: conversation.is_none_or(|c| c.complete && c.phone_exhausted),
                    busy: conversation.is_some_and(|c| c.loading_older || c.fetching_phone),
                }
            })
            .collect();
        let (requests, waiting) = catch_up.plan(&paging);
        for chat in &requests {
            let oldest = app
                .conversations
                .get(chat)
                .and_then(|c| c.messages.first())
                .map_or(0, |message| message.timestamp);
            app.load_older(chat, true);
            let went_out = app
                .conversations
                .get(chat)
                .is_some_and(|c| c.loading_older || c.fetching_phone);
            if went_out {
                catch_up.asked(chat, oldest);
            } else {
                catch_up.unavailable(chat);
            }
        }
        if waiting || !requests.is_empty() {
            // No polling: each answered page arrives as a backend event,
            // and events wake the window, so the next pass plans the next
            // request. The header spinner shows the wait meanwhile.
            state.catch_up = Some(catch_up);
        } else {
            state.older_note = older_note(app, &catch_up);
        }
    }
    let message_count: usize = valid
        .iter()
        .map(|m| {
            app.conversations
                .get(&m.chat)
                .map_or(0, |c| c.messages.len())
        })
        .sum();
    // Identity only: management and the explanatory notes live in the
    // Contact info panel, so the timeline keeps its room.
    // Where the link is kept is said once, in Contact info's notes.
    let tail = crate::i18n::ngettext(
        app.locale,
        "{} linked chat",
        "{} linked chats",
        valid.len() as u32,
    )
    .replace("{}", &valid.len().to_string());
    let load_older = crate::i18n::gettext(app.locale, "Load older messages");
    let loaded = crate::i18n::ngettext(
        app.locale,
        "{} message loaded",
        "{} messages loaded",
        message_count as u32,
    )
    .replace("{}", &message_count.to_string());
    let search = crate::i18n::gettext(app.locale, "Search messages");
    let actions = |ui: &mut egui::Ui, app: &mut App, state: &mut State| {
        // A load over the tunnel is otherwise invisible: while one runs, the
        // button rests and a spinner beside it says the fetch is on its way.
        let fetching = state.catch_up.is_some()
            || valid.iter().any(|member| {
                app.conversations
                    .get(&member.chat)
                    .is_some_and(|c| c.loading_older || c.fetching_phone)
            });
        if ui
            .add_enabled_ui(!fetching, |ui| {
                super::conversation::header_icon(
                    ui,
                    &app.conversation_palette(),
                    crate::theme::Icon::Clock,
                    fetching,
                    &load_older,
                )
            })
            .inner
            .on_hover_text(&loaded)
            .clicked()
        {
            let oldest = valid
                .iter()
                .filter_map(|m| app.conversations.get(&m.chat))
                .filter_map(|c| c.messages.first().map(|message| message.timestamp))
                .min();
            state.older_note = None;
            state.catch_up = oldest.map(crate::merged::CatchUp::new);
        }
        if fetching {
            crate::theme::spinner(ui, 14.0, app.conversation_palette().accent);
        }
        let searching = app.chat_search_open;
        if super::conversation::header_icon(
            ui,
            &app.conversation_palette(),
            crate::theme::Icon::Search,
            searching,
            &search,
        )
        .clicked()
        {
            app.actions.push(if searching {
                Action::CloseChatSearch
            } else {
                Action::OpenChatSearch
            });
        }
    };
    egui::Frame::new()
        .fill(app.conversation_palette().surface)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Linked chats have their own header. When the list is
                // collapsed, the traffic lights extend beyond the icon rail.
                let lights = if crate::theme::macos_chrome(ui.ctx()) {
                    (crate::theme::traffic_light_inset(ui.ctx()) - ui.cursor().left()).max(0.0)
                } else {
                    0.0
                };
                ui.add_space(lights);
                let has_error = valid
                    .iter()
                    .any(|member| app.beeper_live_errors.contains_key(&member.chat));
                let palette = app.conversation_palette();
                let actions_width = if has_error { 224.0 } else { 192.0 }
                    + super::conversation::view_group_width(&palette);
                let identity_width = (ui.available_width() - actions_width).max(30.0);
                // The Incognito chip follows the line, for the account that
                // sends receipts and typing from the chat in focus. Linked
                // chats all live in one account, so they share its settings.
                let focus = state
                    .destination
                    .as_ref()
                    .map_or(chat.id.as_str(), |member| member.chat.as_str());
                let chip_label = super::conversation::incognito(app, focus).then(|| {
                    ui.painter().layout_no_wrap(
                        crate::i18n::gettext(app.locale, "Incognito").into_owned(),
                        crate::theme::medium(if palette.vibrant() { 11.0 } else { 11.5 }),
                        egui::Color32::PLACEHOLDER,
                    )
                });
                let mut chip_rect = egui::Rect::NOTHING;
                ui.allocate_ui_with_layout(
                    egui::vec2(identity_width, 40.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let name = ui
                            .add(
                                egui::Label::new(egui::RichText::new(&person.name).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&person.name);
                        if chip_label.is_none() {
                            ui.add(egui::Label::new(&tail).truncate())
                                .on_hover_text(&tail);
                            return;
                        }
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let color = ui.visuals().text_color();
                        let line = super::conversation::status_line(
                            ui,
                            &tail,
                            font,
                            color,
                            chip_label.as_ref(),
                        );
                        chip_rect = line.chip;
                        // A line the chip left no room for is still read
                        // out with the name.
                        if line.hidden {
                            let label = format!("{}, {tail}", person.name);
                            name.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label)
                            });
                        }
                    },
                );
                if let Some(label) = chip_label
                    && chip_rect.is_positive()
                {
                    super::conversation::incognito_chip(app, ui, &palette, chip_rect, label, focus);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    // The view group, Info and More, as a plain chat's
                    // header draws it: the same helper, at the right end.
                    super::conversation::view_group(app, ui, &palette, chat);
                    actions(ui, app, &mut state);
                    super::conversation::chat_actions_toolbar(app, ui, chat, true);
                    super::conversation::connection_status(
                        app,
                        ui,
                        &valid.iter().map(|m| m.chat.as_str()).collect::<Vec<_>>(),
                    );
                });
            });
        });
    if crate::theme::chrome_in_headers(ui.ctx()) {
        super::banner(app, ui);
    }
    let linked: Vec<&Chat> = valid.iter().filter_map(|m| app.chat(&m.chat)).collect();
    super::conversation::network_notice(app, ui, &linked);
    if let Some(error) = routing_error {
        ui.colored_label(egui::Color32::YELLOW, error);
    }
    if let Some(note) = &state.older_note {
        let warning = app.conversation_palette().warning;
        ui.colored_label(warning, note);
    }
    for member in &valid {
        if app.person_history_error(&member.chat).is_none() {
            continue;
        }
        let source = source_label(app, &valid, member);
        let note = crate::i18n::gettext(app.locale, "Some {source} messages could not be loaded.")
            .replace("{source}", &source);
        // Wrapped: a row wider than the window would widen the whole chat
        // and push the own messages out of view.
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(app.conversation_palette().warning, note);
                    if ui
                        .button(crate::i18n::gettext(app.locale, "Retry"))
                        .clicked()
                    {
                        app.retry_person_history(&member.chat);
                    }
                });
            });
    }
    if valid.len() != person.members.len() {
        ui.label(crate::i18n::gettext(
            app.locale,
            "Some linked chats are unavailable or locked; they are excluded.",
        ));
    }
    // Handle before the composer so Enter in the same frame cannot use the old
    // route.
    let can_resume = app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && app.image_preview.is_none()
        && app.picture_edit.is_none()
        && app.sticker_view.is_none()
        && !egui::Popup::is_any_open(ui.ctx());
    let incoming_shortcut = can_resume
        && ui.input_mut(|input| {
            let shortcut = incoming_bridge_shortcut();
            let mut pressed = false;
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && *key == shortcut.logical_key
                    && modifiers.matches_exact(shortcut.modifiers)
                {
                    pressed = true;
                    return false;
                }
                true
            });
            pressed
        });
    if incoming_shortcut {
        if app.editing.is_some() || state.reply.is_some() || !app.pending.is_empty() {
            app.toast(crate::i18n::gettext(app.locale,
                "Finish or cancel the current reply, edit or attachment before changing bridges").as_ref());
        } else if let Some((member, id)) = match super::reply_threads::open_replies(app, ui.ctx()) {
            // Only the open thread's messages are on show.
            Some(thread) => thread.newest().and_then(|(chat, id)| {
                let member = valid.iter().find(|member| member.chat == chat)?;
                Some((member.clone(), id.to_owned()))
            }),
            None => incoming_reply(app, &valid),
        } {
            state.reply = Some((member.clone(), id.clone()));
            state.destination = Some(member.clone());
            state.explicit = false;
            app.reply_to = crate::merged::reply_route(&member, &member, &id);
            app.focus_composer = true;
        } else {
            app.toast(
                crate::i18n::gettext(
                    app.locale,
                    "No incoming message is loaded in this linked chat",
                )
                .as_ref(),
            );
        }
    }
    if state.reply.is_none()
        && let Some(source) = app.unsent_voice_source.as_ref()
        && let Some(quote) = app.unsent_voice_quote.as_ref()
        && valid.contains(source)
    {
        state.reply = Some((source.clone(), quote.id.clone()));
        state.destination = Some(source.clone());
    }
    // Seed a recovered quote only on its exact original source. Each staged
    // item retains its quote independently; a newer reply cannot replace it.
    if state.reply.is_none()
        && let Some((source, quote)) = app.pending.iter().find_map(|item| {
            Some((
                app.attachment_retry_sources.get(&item.id)?,
                app.attachment_retry_quotes.get(&item.id)?,
            ))
        })
        && valid.contains(source)
    {
        state.reply = Some((source.clone(), quote.id.clone()));
        state.destination = Some(source.clone());
    }
    // Routing safety: no reply target and no chosen destination means no
    // route at all - new text goes nowhere without an explicit choice.
    if state.reply.is_none() {
        app.reply_to = None;
    }
    let cross_over = if let Some((source, id)) = &state.reply {
        app.reply_to = state
            .destination
            .as_ref()
            .and_then(|destination| crate::merged::reply_route(source, destination, id));
        state.destination.as_ref() != Some(source)
    } else {
        false
    };
    // The composer pins to the bottom of the view; the destination and
    // Send Later ride its right end, grouped beside Send. The first bottom
    // panel shown lands lowest.
    let destination = state
        .destination
        .as_ref()
        .and_then(|m| app.chat(&m.chat))
        .cloned();
    if let Some(destination) = &destination {
        let had_quote = app.reply_to.is_some();
        let before = app.actions.len();
        let chosen = destination_label(app, state.destination.as_ref());
        let extras_width = SELECTOR_SIZE + 10.0;
        let mut render = |app: &mut App, ui: &mut egui::Ui| {
            destination_extras(app, ui, &mut state, &valid, &person, cross_over, &chosen);
        };
        super::conversation::composer_with_capabilities(
            app,
            ui,
            destination,
            true,
            Some(super::conversation::ComposerExtras {
                width: extras_width,
                render: &mut render,
            }),
            super::conversation::COMPOSER_MARGIN,
        );
        if had_quote && app.reply_to.is_none() {
            state.reply = None;
            if !state.explicit {
                state.destination = None;
            }
        }
        if app.actions[before..]
            .iter()
            .any(|a| matches!(a, Action::SendText { .. }))
        {
            state.reply = None;
            if !state.explicit {
                state.destination = None;
            }
        }
    } else {
        // No route yet: the composer stays visible but inert, and says why.
        egui::Panel::bottom("linked-composer-off")
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin {
                        left: super::conversation::COMPOSER_MARGIN,
                        right: super::conversation::COMPOSER_MARGIN,
                        top: 0,
                        bottom: super::conversation::COMPOSER_MARGIN,
                    }),
            )
            .show(ui, |ui| {
                // An inert frame shaped like the input: no disabled fade,
                // no cursor, muted theme-aware text that stays legible in
                // both themes while reading as inactive.
                let palette = app.conversation_palette();
                egui::Frame::new()
                    .fill(palette.bubble_in)
                    .stroke(egui::Stroke::new(1.0, palette.outline))
                    .corner_radius(egui::CornerRadius::same(
                        super::conversation::COMPOSER_RADIUS,
                    ))
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 8,
                        bottom: 8,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Choose a destination to write")
                                    .color(palette.secondary),
                            );
                            let right = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(right, |ui| {
                                egui::ComboBox::from_id_salt("person-destination")
                                    .selected_text("Choose destination")
                                    .show_ui(ui, |ui| {
                                        destination_entries(app, ui, &mut state, &valid, &person)
                                    });
                            });
                        });
                    });
            });
    }
    if destination.is_none() {
        egui::Panel::bottom("message-key-dock-no-destination")
            .show_separator_line(false)
            .show(ui, |ui| {
                super::message_key_menu::show(app, ui);
                if !super::message_key_menu::is_open(ui.ctx()) {
                    super::message_key_menu::buttons(app, ui);
                }
            });
    }
    // Home/End and PageUp/PageDown from the key map land here: the linked
    // timeline owns its scroll area, and the single-chat message list never
    // runs while this view is up.
    let pending_scroll = app.scroll_page.take();
    let hover_hold = super::conversation::reaction_bar_open(ui.ctx());
    let forced_bottom = std::mem::take(&mut app.scroll_to_bottom_forced);

    // Caching the merged timeline order avoids collecting and sorting O(N log N)
    // messages across member chats on every frame while scrolling. We track the
    // member conversation lengths, first message timestamps, and last message
    // timestamps as a composite fingerprint. Storing (chat_id, index) pairs allows
    // O(1) index lookup into member conversations without linear search or string churn.
    let timeline_fingerprint: Vec<(String, usize, Option<i64>, Option<i64>)> = valid
        .iter()
        .map(|m| {
            let conv = app.conversations.get(&m.chat);
            let len = conv.map_or(0, |c| c.messages.len());
            let first = conv
                .and_then(|c| c.messages.first())
                .map(|msg| msg.timestamp);
            let last = conv
                .and_then(|c| c.messages.last())
                .map(|msg| msg.timestamp);
            (m.chat.clone(), len, first, last)
        })
        .collect();

    let cached_order_key = key.with("timeline-order");
    type CachedTimeline = (
        Vec<(String, usize, Option<i64>, Option<i64>)>,
        Vec<(String, usize)>,
    );

    let cached_order = ui
        .ctx()
        .data(|d| d.get_temp::<CachedTimeline>(cached_order_key));
    let ordered_indices: Vec<(String, usize)> = match cached_order {
        Some((fp, indices)) if fp == timeline_fingerprint => indices,
        _ => {
            let mut flat_indexed: Vec<(String, usize, &crate::model::Message)> = valid
                .iter()
                .flat_map(|m| {
                    app.conversations.get(&m.chat).into_iter().flat_map(|c| {
                        c.messages
                            .iter()
                            .enumerate()
                            .map(|(idx, msg)| (m.chat.clone(), idx, msg))
                    })
                })
                .collect();
            flat_indexed.sort_unstable_by(|a, b| {
                a.2.timestamp
                    .cmp(&b.2.timestamp)
                    .then(a.2.chat.cmp(&b.2.chat))
                    .then(a.2.history_order.cmp(&b.2.history_order))
                    .then(a.2.id.cmp(&b.2.id))
            });
            flat_indexed.dedup_by(|a, b| a.2.chat == b.2.chat && a.2.id == b.2.id);
            let indices: Vec<(String, usize)> = flat_indexed
                .into_iter()
                .map(|(chat, idx, _)| (chat, idx))
                .collect();
            ui.ctx().data_mut(|d| {
                d.insert_temp(cached_order_key, (timeline_fingerprint, indices.clone()))
            });
            indices
        }
    };

    let messages: Vec<&crate::model::Message> = ordered_indices
        .iter()
        .filter_map(|(chat_id, idx)| {
            app.conversations
                .get(chat_id)
                .and_then(|conv| conv.messages.get(*idx))
                .filter(|message| {
                    super::conversation::hover_keeps_message(ui.ctx(), &message.chat, &message.id)
                })
        })
        .collect();
    super::reply_threads::bar(ui, app.locale);
    let thread_root = super::reply_threads::current(ui.ctx());
    let filtered = thread_root.is_some();
    let visible: Vec<_> = messages
        .iter()
        .copied()
        .filter(|message| super::reply_threads::includes(ui.ctx(), message))
        .collect();
    let mut selected_reply = None;
    let shortcut = latest_reply_shortcut();
    let keyboard_reply = ui.input_mut(|input| input.consume_shortcut(&shortcut));
    if keyboard_reply
        && let Some(message) = crate::merged::latest_replyable(&visible)
        && let Some(member) = valid.iter().find(|member| member.chat == message.chat)
    {
        selected_reply = Some((member.clone(), message.id.clone()));
    }
    let mut actions = Vec::new();
    let mut refused: Option<Refused> = None;
    let redo = ui.ctx().current_pass_index() > 0;
    let rows_key = key.with(("row-heights", &thread_root));
    let mut cache = ui
        .ctx()
        .data_mut(|data| data.remove_temp::<RowCache>(rows_key).unwrap_or_default());
    let timeline = ui
        .available_rect_before_wrap()
        .shrink2(egui::vec2(super::conversation::TIMELINE_SIDE, 0.0));
    let scroll_rect = egui::Rect::from_min_max(
        timeline.min,
        timeline.max + egui::vec2(super::conversation::TIMELINE_SIDE, 0.0),
    );
    if (cache.width - timeline.width()).abs() > 0.5 {
        cache.width = timeline.width();
        cache.clear();
    }
    // Cap retained layout metadata, not the user's loaded history.
    if cache.count > 20_000 {
        cache.clear();
    }
    let mut grew_above = 0.0;
    let mut previous: Option<&crate::model::Message> = None;
    let mut previous_laid_out = false;
    let mut previous_on_screen = false;
    // As in a single chat, "latest" is the newest message the reader can
    // see. Set when hidden ones follow it: the first of those, and how far
    // they go on below it.
    let first_hidden_after = visible
        .iter()
        .rposition(|message| {
            app.chat(&message.chat)
                .is_none_or(|chat| !app.is_message_hidden(chat, &message.id))
        })
        .map(|shown| shown + 1)
        .filter(|next| *next < visible.len());
    let mut below_shown = 0.0;
    let held_id = key.with(("held-at-newest-shown", &thread_root));
    let held_at = ui.ctx().data(|data| data.get_temp::<f32>(held_id));
    let mut displayed_sources = std::collections::HashSet::new();
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new("linked-chip-geometry"),
            Vec::<(egui::Rect, egui::Rect, bool)>::new(),
        )
    });
    let output = ui
        // The scroll area runs to the pane's edge so its overlay bar sits in
        // the side margin; rows keep the inset width and never sit under it.
        .scope_builder(egui::UiBuilder::new().max_rect(scroll_rect), |ui| {
            crate::theme::shot_bars(ui);
            let remaining = ui.available_height().max(100.0);
            let salt = if thread_root.is_some() {
                egui::IdSalt::new(key.with(("thread", &thread_root)))
            } else {
                egui::IdSalt::new(("person-timeline", &person.members))
            };
            // The bottom jump applies after the pass, once the content's
            // height is known; everything else is an offset the area can
            // clamp itself.
            if pending_scroll.is_some() || forced_bottom {
                // The area hashes the salt it is given once more.
                let scroll_id = ui.make_persistent_id(egui::IdSalt::new(salt));
                let mut state =
                    egui::scroll_area::State::load(ui.ctx(), scroll_id).unwrap_or_default();
                let page = remaining * 0.9;
                match pending_scroll {
                    Some(crate::model::Scroll::Top) => state.offset.y = 0.0,
                    Some(crate::model::Scroll::PageUp) => {
                        state.offset.y = (state.offset.y - page).max(0.0)
                    }
                    Some(crate::model::Scroll::PageDown) => state.offset.y += page,
                    _ => {}
                }
                state.store(ui.ctx(), scroll_id);
            }
            egui::ScrollArea::vertical()
                .id_salt(salt)
                // A scroll area that was at its end would go back there, over
                // an offset that Home, PageUp or a jump has just stored.
                .stick_to_bottom(
                    !filtered
                        && !hover_hold
                        && held_at.is_none()
                        && !matches!(
                            pending_scroll,
                            Some(crate::model::Scroll::Top | crate::model::Scroll::PageUp)
                        ),
                )
                .min_scrolled_height(remaining)
                .max_height(remaining)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(timeline.width());
                    super::reply_threads::reserve_lines(ui);
                    let mut book = std::mem::take(&mut cache.widths);
                    let mut run_widths =
                        super::conversation::linked_run_widths(app, ui, &messages, &mut book);
                    // Where the last visible row is among all the messages.
                    let mut place = 0;
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let viewport = ui.clip_rect();
                    if visible.is_empty() {
                        ui.label(if filtered {
                            "No matches in loaded history."
                        } else {
                            "Loading linked histories…"
                        });
                    }
                    let mut shown_bottom = None;
                    for (visible_index, original_message) in visible.iter().copied().enumerate() {
                        let top = ui.cursor().top();
                        if first_hidden_after == Some(visible_index) {
                            shown_bottom = Some(top);
                        }
                        // A row the reader cannot see costs its cached or
                        // estimated height and nothing else: no timezone
                        // math and no string copies. The day and the header
                        // boundary are computed only for rows actually laid
                        // out, from the previous row's message whether that
                        // row was laid out or skipped.
                        let height =
                            match cache.height(&original_message.chat, &original_message.id) {
                                Some(height) => height,
                                None => {
                                    let height = super::conversation::linked_estimated_height(
                                        original_message,
                                        cache.width,
                                    );
                                    cache.note_height(
                                        &original_message.chat,
                                        &original_message.id,
                                        height,
                                    );
                                    height
                                }
                            };
                        let keyboard_target = super::message_key_menu::target_is(
                            ui.ctx(),
                            &original_message.chat,
                            &original_message.id,
                        ) || super::conversation::reaction_bar_requested(
                            ui.ctx(),
                            &original_message.chat,
                            &original_message.id,
                        );
                        if !keyboard_target
                            && !crate::merged::row_near_view(
                                top,
                                height,
                                viewport.top(),
                                viewport.bottom(),
                                250.0,
                            )
                        {
                            ui.add_space(height);
                            previous_laid_out = false;
                            previous_on_screen = false;
                            previous = Some(original_message);
                            continue;
                        }
                        place += messages[place..]
                            .iter()
                            .position(|message| std::ptr::eq(*message, original_message))
                            .expect("the visible rows are some of the messages, in order");
                        let run_width = run_widths.at(ui, place);
                        let day = day_stamp(original_message.timestamp);
                        let previous_fields = previous.map(|message| {
                            (
                                message.chat.as_str(),
                                message.sender.as_str(),
                                day_stamp(message.timestamp),
                                message.from_me,
                            )
                        });
                        let boundary = crate::merged::header_boundary(
                            previous_fields
                                .as_ref()
                                .map(|(chat, sender, day, from_me)| {
                                    (*chat, *sender, day.as_str(), *from_me)
                                }),
                            (
                                original_message.chat.as_str(),
                                original_message.sender.as_str(),
                                day.as_str(),
                                original_message.from_me,
                            ),
                        );
                        let day_boundary = previous_fields
                            .as_ref()
                            .is_none_or(|(_, _, previous_day, _)| previous_day != &day);
                        previous = Some(original_message);
                        let mut updated;
                        let message = if let Some(quote) = &original_message.quoted {
                            if quote
                                .chat
                                .as_deref()
                                .is_none_or(|source| source == original_message.chat)
                            {
                                if let Some(original) = app
                                    .conversations
                                    .get(&original_message.chat)
                                    .and_then(|history| history.message(&quote.id))
                                {
                                    updated = original_message.clone();
                                    let quote = updated.quoted.as_mut().unwrap();
                                    quote.sender = original.sender.clone();
                                    quote.sender_name = original.sender_name.clone();
                                    quote.summary = original.content.full_summary();
                                    quote.labelled = Some(original.content.labelled());
                                    quote.mentions = original.mentions.clone();
                                    &updated
                                } else {
                                    original_message
                                }
                            } else {
                                original_message
                            }
                        } else {
                            original_message
                        };
                        let Some(member) = valid.iter().find(|m| m.chat == message.chat) else {
                            continue;
                        };
                        let source_chat = app.chat(&message.chat).unwrap().clone();
                        let on_screen = top >= viewport.top();
                        // The day alone earns a text line, where it changes.
                        // The source reads from the bubble's network tint,
                        // and from the small network icon beside the bubble
                        // where the network changes (or history starts), so
                        // colour is never the only cue; the icon's hover
                        // carries the full label with the exact time.
                        ui.push_id((&message.chat, &message.id), |ui| {
                            let sender = if message.from_me {
                                "You"
                            } else {
                                message.sender_name.as_deref().unwrap_or("Sender")
                            };
                            if day_boundary {
                                ui.add_space(super::conversation::DAY_SPACE_ABOVE);
                                ui.small(crate::util::day_label(app.locale, message.timestamp));
                                ui.add_space(super::conversation::DAY_SPACE_BELOW);
                            } else if boundary {
                                ui.add_space(10.0);
                            }
                            // The mark earns its place only where the
                            // network changes from the previous message (or
                            // history starts); a sender or direction change
                            // alone never repeats it. The gutter room below
                            // stays reserved either way, so every bubble
                            // keeps the same column.
                            let network = network_label(&source_chat);
                            let show_mark = crate::merged::shows_network_mark(
                                previous_fields
                                    .as_ref()
                                    .and_then(|(chat, _, _, _)| app.chat(chat))
                                    .map(network_label),
                                network,
                            );
                            // The hover label is computed only for a row
                            // that shows the mark.
                            let meta = show_mark.then(|| {
                                let exact = jiff::Timestamp::from_second(message.timestamp)
                                    .map(|t| {
                                        let zoned = t.to_zoned(jiff::tz::TimeZone::system());
                                        format!(
                                            "{} {:02}:{:02}",
                                            zoned.date(),
                                            zoned.time().hour(),
                                            zoned.time().minute()
                                        )
                                    })
                                    .unwrap_or_default();
                                format!(
                                    "{exact} · {}{} · {sender}",
                                    network,
                                    account_name(app, &source_chat),
                                )
                            });
                            let tint = crate::theme::network_tint(network)
                                .unwrap_or(app.conversation_palette().secondary);
                            let icon = crate::theme::network_icon(network);
                            let before = actions.len();
                            // The bubble is laid out in the plain column, as in an
                            // ordinary chat, so rows keep its rhythm. The chip is
                            // painted beside it afterwards, in the room set aside
                            // on the chip's side; it never adds to the row height.
                            let chip = 20.0;
                            let room = chip + ui.spacing().item_spacing.x;
                            let mut area = ui.available_rect_before_wrap();
                            if message.from_me {
                                area.max.x -= room;
                            } else {
                                area.min.x += room;
                            }
                            let bubble_rect = ui
                                .scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(area)
                                        .layout(egui::Layout::top_down(egui::Align::Min)),
                                    |ui| {
                                        super::conversation::linked_bubble(
                                            app,
                                            ui,
                                            &source_chat,
                                            message,
                                            visible_index
                                                .checked_sub(1)
                                                .and_then(|i| visible.get(i).copied()),
                                            super::conversation::starts_sender_run(
                                                message,
                                                visible_index
                                                    .checked_sub(1)
                                                    .and_then(|i| visible.get(i).copied()),
                                            ),
                                            super::conversation::last_minute_in_run(
                                                original_message,
                                                visible.get(visible_index + 1).copied(),
                                            ),
                                            // The shared renderer also aligns outgoing bubbles to
                                            // this edge. Do not restore the full timeline width:
                                            // that would reclaim the network chip's reserved lane.
                                            area.right(),
                                            Some(run_width),
                                            &mut actions,
                                        )
                                    },
                                )
                                .inner;
                            if keyboard_target
                                && let Some(rect) = bubble_rect
                                && (super::message_key_menu::take_reveal(
                                    ui.ctx(),
                                    &message.chat,
                                    &message.id,
                                ) || super::conversation::reaction_bar_requested(
                                    ui.ctx(),
                                    &message.chat,
                                    &message.id,
                                ))
                            {
                                ui.scroll_to_rect(rect, Some(egui::Align::Center));
                            }
                            if bubble_rect.is_some_and(|rect| rect.intersects(viewport)) {
                                displayed_sources.insert(message.chat.clone());
                            }
                            if show_mark && let Some(rect) = bubble_rect {
                                let side = if message.from_me {
                                    area.max.x + ui.spacing().item_spacing.x
                                } else {
                                    area.min.x - room
                                };
                                let y = rect.top() + (rect.height() / 2.0).min(chip);
                                let centre = egui::pos2(side + chip / 2.0, y);
                                let slot =
                                    egui::Rect::from_center_size(centre, egui::Vec2::splat(chip));
                                #[cfg(test)]
                                ui.ctx().data_mut(|data| {
                                    let mut geometry = data
                                        .get_temp::<Vec<(egui::Rect, egui::Rect, bool)>>(
                                            egui::Id::new("linked-chip-geometry"),
                                        )
                                        .unwrap_or_default();
                                    geometry.push((rect, slot, message.from_me));
                                    data.insert_temp(
                                        egui::Id::new("linked-chip-geometry"),
                                        geometry,
                                    );
                                });
                                let response = ui.interact(
                                    slot,
                                    ui.id().with(("network-chip", &message.chat, &message.id)),
                                    egui::Sense::hover(),
                                );
                                crate::theme::paint_network_mark(ui, icon, slot, chip, tint);
                                if let Some(meta) = &meta {
                                    response.on_hover_text(meta);
                                }
                            }
                            let reply = actions.drain(before..).collect::<Vec<_>>();
                            for action in reply {
                                match action {
                                    Action::Reply(id) => {
                                        selected_reply = Some((member.clone(), id));
                                    }
                                    Action::Edit(id) => actions.push(Action::EditIn {
                                        chat: member.chat.clone(),
                                        id,
                                    }),
                                    Action::PrefillComposer { text, mentions, .. } => {
                                        if app.composer.trim().is_empty()
                                            && app.reply_to.is_none()
                                            && app.editing.is_none()
                                            && app.recording.is_none()
                                            && !app.drafts.contains_key(&chat.id)
                                        {
                                            state.destination = Some(member.clone());
                                            state.explicit = true;
                                            actions.push(Action::PrefillComposer {
                                                chat: chat.id.clone(),
                                                text,
                                                mentions,
                                            });
                                        } else {
                                            refused = Some(Refused::ComposerBusy);
                                        }
                                    }
                                    action if selects_messages(&action) => {
                                        refused = Some(Refused::Selecting);
                                    }
                                    other => actions.push(other),
                                }
                            }
                        });
                        previous_laid_out = true;
                        previous_on_screen = on_screen;
                        let measured = (ui.cursor().top() - top).max(1.0);
                        if top < viewport.top() {
                            grew_above += measured - height;
                        }
                        cache.note_height(&message.chat, &message.id, measured);
                    }
                    drop(run_widths);
                    cache.widths = book;
                    // Keep the last bubble/hover actions above the fixed composer.
                    ui.add_space(20.0);
                    below_shown = shown_bottom.map_or(0.0, |bottom| ui.cursor().top() - bottom);
                })
        })
        .inner;
    super::reply_threads::finish(ui, app.conversation_palette().accent);
    // The linked timeline shows the thread in place, so it never gets the
    // modal; the jump chips still apply, and a way back into another chat
    // becomes plain navigation.
    if let Some(key) = super::reply_threads::paint_jump_chips(ui, app.locale) {
        actions.push(Action::OpenMessage {
            chat: key.chat,
            message: key.id,
        });
    }
    if thread_root.is_none() {
        super::reply_threads::complete_full_scroll(ui.ctx(), output.id, output.state);
    }
    let bottom = (output.content_size.y - output.inner_rect.height()).max(0.0);
    // Above the hidden rows the scroll area does not hold on to the end by
    // itself. The offset a jump left is remembered, and while nobody has
    // moved the view from it, it goes on to where the newest shown message is.
    let held =
        !hover_hold && held_at.is_some_and(|held| (held - output.state.offset.y).abs() <= 0.5);
    let to_end = matches!(pending_scroll, Some(crate::model::Scroll::Bottom));
    let target = if to_end {
        bottom
    } else {
        (bottom - below_shown).max(0.0)
    };
    let jumps = to_end || forced_bottom;
    let follows = held && (target - output.state.offset.y).abs() > 0.5;
    if jumps || !hover_hold {
        let hold = !to_end && (forced_bottom || held) && below_shown > 0.0;
        ui.ctx().data_mut(|data| {
            if hold {
                data.insert_temp(held_id, target);
            } else {
                data.remove::<f32>(held_id);
            }
        });
    }
    if jumps || follows {
        let mut scroll = output.state;
        scroll.offset.y = target;
        scroll.store(ui.ctx(), output.id);
        ui.ctx()
            .request_discard("linked view jumps to the newest message");
    } else if !hover_hold
        && grew_above.abs() > 0.5
        && !redo
        && output.state.offset.y > 1.0
        && output.state.offset.y < bottom - 2.0
    {
        let mut scroll = output.state;
        scroll.offset.y = (scroll.offset.y + grew_above).max(0.0);
        scroll.store(ui.ctx(), output.id);
        ui.ctx()
            .request_discard("linked row height changed above viewport");
    }
    if hover_hold
        && valid.iter().any(|member| {
            app.conversations.get(&member.chat).is_some_and(|c| {
                c.messages.iter().any(|m| {
                    !super::conversation::hover_keeps_message(ui.ctx(), &m.chat, &m.id)
                        && app
                            .chat(&m.chat)
                            .is_none_or(|chat| !app.is_message_hidden(chat, &m.id))
                })
            })
        })
    {
        let rect = egui::Rect::from_center_size(
            egui::pos2(
                output.inner_rect.center().x,
                output.inner_rect.bottom() - 26.0,
            ),
            egui::vec2(180.0, 34.0),
        );
        if ui
            .put(
                rect,
                egui::Button::new(crate::i18n::gettext(app.locale, "\u{2193} Jump to latest")),
            )
            .clicked()
        {
            app.actions.push(Action::ScrollToBottom);
        }
    }
    ui.ctx().data_mut(|data| data.insert_temp(rows_key, cache));
    if let Some((member, id)) = selected_reply {
        apply_selected_reply(app, &mut state, member, id);
    }
    match refused {
        Some(Refused::Selecting) => app.toast(crate::i18n::gettext(
            app.locale,
            "You can't select several messages in a linked chat. Use each message's own menu.",
        )),
        // The same words as a single chat's refusal.
        Some(Refused::ComposerBusy) => app.toast(crate::i18n::gettext(
            app.locale,
            "Keep or clear your current draft before restoring this text.",
        )),
        None => {}
    }
    app.finish_deferred_linked_reads(&displayed_sources.into_iter().collect::<Vec<_>>());
    app.actions.extend(actions);
    ui.ctx().data_mut(|d| d.insert_temp(key, state));
    true
}

/// A retained hover overlay is painted outside virtualized rows. Route its
/// stored source explicitly, using the same linked reply state as row actions.
pub(crate) fn reply_to_hover_target(
    app: &mut App,
    ctx: &egui::Context,
    chat: &Chat,
    id: &str,
) -> bool {
    let Some(member) = Member::of(chat) else {
        return false;
    };
    let Some(current) = app
        .open_chat
        .as_deref()
        .and_then(|id| app.chat(id))
        .and_then(Member::of)
    else {
        return false;
    };
    let Some(person) = app
        .settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(&current) && p.members.contains(&member))
    else {
        return false;
    };
    let key = egui::Id::new(("linked-person-state", &person.members));
    let Some(mut state) = ctx.data(|d| d.get_temp::<State>(key)) else {
        return false;
    };
    apply_selected_reply(app, &mut state, member, id.to_owned());
    ctx.data_mut(|d| d.insert_temp(key, state));
    true
}

/// The newest own message in the open linked chat that can still be edited,
/// with its chat, for Arrow Up and Ctrl+E. `None` outside a linked view.
pub(crate) fn latest_own_editable(app: &App) -> Option<(String, String)> {
    let chat = app.current_chat()?;
    let person = person_for_view(app, chat)?;
    let valid = valid_members(app, person, chat);
    if valid.len() < 2 {
        return None;
    }
    valid
        .iter()
        .filter_map(|member| {
            let chat = app.chat(&member.chat)?;
            let conversation = app.conversations.get(&member.chat)?;
            let hidden = crate::hidden_messages::ids_in(
                &app.settings.beeper.hidden_messages,
                &app.later_key(chat),
            );
            conversation
                .messages
                .iter()
                .rev()
                .find(|message| {
                    !hidden.contains(message.id.as_str()) && app.can_edit(chat, message)
                })
                .map(|message| (message.timestamp, &member.chat, &message.id))
        })
        .max_by_key(|(timestamp, ..)| *timestamp)
        .map(|(_, chat, id)| (chat.clone(), id.clone()))
}

/// Starts the reply a bubble's arrow, a double-click or the latest-message
/// shortcut picked, and hands the composer focus like the Cmd-R path does.
fn apply_selected_reply(app: &mut App, state: &mut State, member: Member, id: String) {
    state.reply = Some((member.clone(), id.clone()));
    // Each reply routes home by default: the source's own network and
    // account. Picking another destination afterwards is the explicit
    // cross-over, and the warning says the reply reference does not travel.
    state.explicit = false;
    state.destination = Some(member.clone());
    app.reply_to = state
        .destination
        .as_ref()
        .and_then(|destination| crate::merged::reply_route(&member, destination, &id));
    app.focus_composer = true;
}

/// The saved default destination for new messages, kept per linked person
/// (the same setting Contact info shows). `None` means choose each time.
fn set_default(app: &mut App, person: &Person, primary: Option<Member>) {
    if let Some(link) = app
        .settings
        .beeper
        .people
        .iter_mut()
        .find(|p| **p == *person)
    {
        link.primary = primary;
    }
    app.mark_settings_dirty();
}

/// The dropdown's rows: each exact member (the saved default is marked),
/// then the saved-default controls. Picking a member is a one-off choice for
/// the message being written; the default only changes through the button.
fn destination_entries(
    app: &mut App,
    ui: &mut egui::Ui,
    state: &mut State,
    valid: &[Member],
    person: &Person,
) {
    for member in valid {
        let Some(c) = app.chat(&member.chat) else {
            continue;
        };
        let marker = if person.primary.as_ref() == Some(member) {
            "  (default)"
        } else {
            ""
        };
        let label = format!("{} · {}{marker}", c.name, source_label(app, valid, member));
        if ui
            .selectable_label(state.destination.as_ref() == Some(member), label)
            .clicked()
        {
            state.explicit = true;
            state.destination = Some(member.clone());
            let returned_here = app.unsent_voice.as_ref().is_some_and(|(source, _)| {
                app.open_chat.as_deref() == Some(app.linked_draft_owner(source).as_str())
            });
            if returned_here
                && app.unsent_voice_quote.is_none()
                && let Some((source, _)) = &mut app.unsent_voice
            {
                *source = member.chat.clone();
                app.unsent_voice_source = Some(member.clone());
            }
            // Choosing a route is explicit approval to move a returned draft.
            for staged in &app.pending {
                if !app.attachment_retry_quotes.contains_key(&staged.id) {
                    app.attachment_retry_sources.remove(&staged.id);
                }
            }
            app.reply_to = state
                .reply
                .as_ref()
                .and_then(|(source, id)| crate::merged::reply_route(source, member, id));
        }
    }
    ui.separator();
    if let Some(current) = state
        .destination
        .clone()
        .filter(|member| person.primary.as_ref() != Some(member))
        && ui
            .button("Make this the default for new messages")
            .on_hover_text(
                "Saved for this person. Replies still go to the message's own network and account.",
            )
            .clicked()
    {
        set_default(app, person, Some(current));
    }
    if person.primary.is_some() && ui.button("Clear default").clicked() {
        set_default(app, person, None);
    }
}

/// The destination selector's caption: the member's network and account,
/// capped so the composer keeps its field.
fn destination_label(app: &App, destination: Option<&Member>) -> String {
    let Some(member) = destination else {
        return "Choose destination".into();
    };
    let Some(chat) = app.chat(&member.chat) else {
        return "Choose destination".into();
    };
    let label = format!("{}{}", network_label(chat), account_name(app, chat));
    let mut short: String = label.chars().take(26).collect();
    if label.chars().count() > 26 {
        short.push('\u{2026}');
    }
    short
}

/// The destination selector is the network's icon alone; the network and
/// account names stay on its tooltip, accessible label and menu rows.
const SELECTOR_SIZE: f32 = 28.0;

/// The composer's right-end controls in the linked view: Send Later, then
/// the destination, which names the network and account until Send.
fn destination_extras(
    app: &mut App,
    ui: &mut egui::Ui,
    state: &mut State,
    valid: &[Member],
    person: &Person,
    cross_over: bool,
    chosen: &str,
) {
    let palette = app.conversation_palette();
    let full = state
        .destination
        .as_ref()
        .and_then(|member| app.chat(&member.chat))
        .map(|chat| format!("{}{}", network_label(chat), account_name(app, chat)))
        .unwrap_or_else(|| chosen.to_owned());
    let network = state
        .destination
        .as_ref()
        .and_then(|member| app.chat(&member.chat))
        .map(|chat| network_label(chat).to_owned())
        .unwrap_or_default();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(SELECTOR_SIZE, SELECTOR_SIZE),
        egui::Sense::click(),
    );
    crate::theme::reveal_focus(&response);
    crate::theme::focus_outline(ui, response.id, rect, 6.0);
    let hint = format!(
        "{full}\n{}",
        if cross_over {
            "Cross-over: a plain new message on the selected destination, without the reply reference"
        } else {
            "The network and account new messages send from"
        }
    );
    let label = format!("Send to {full}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 6.0, palette.surface_hover);
    }
    let tint = if cross_over {
        palette.warning
    } else {
        crate::theme::network_tint(&network).unwrap_or(palette.secondary)
    };
    crate::theme::paint_network_mark(
        ui,
        crate::theme::network_icon(&network),
        rect.shrink(4.0),
        20.0,
        tint,
    );
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint);
    #[cfg(feature = "demo")]
    if crate::demo::attachment_picker() {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
    }
    egui::Popup::menu(&response).show(|ui| destination_entries(app, ui, state, valid, person));
}

/// The account's own name from the Beeper inventory, for "Sending via":
/// " · name" when the inventory knows it, nothing otherwise.
fn account_name(app: &App, chat: &Chat) -> String {
    app.beeper_accounts
        .values()
        .flatten()
        .find(|account| Some(&account.id) == chat.backend_account.as_ref())
        .filter(|account| !account.name.is_empty())
        .map(|account| format!(" · {}", account.name))
        .unwrap_or_default()
}

/// The network a Beeper chat shows: the canonical API name first, then the
/// decorated bridge label, then the generic fallback. Matches the field the
/// bubble tint reads, so colour and text never disagree.
pub(crate) fn network_label(chat: &Chat) -> &str {
    chat.backend_network
        .as_deref()
        .or(chat.network.as_deref())
        .unwrap_or("Beeper")
}

/// How a member reads in the linked view: its network, with the account's
/// own name appended only when another member shares that network.
fn source_label(app: &App, valid: &[Member], member: &Member) -> String {
    let chat = app.chat(&member.chat);
    let network = chat.map(network_label).unwrap_or("Beeper").to_owned();
    let shared = valid.iter().any(|other| {
        other != member && app.chat(&other.chat).map(network_label) == Some(network.as_str())
    });
    if shared {
        if let Some(chat) = chat {
            let label = account_name(app, chat);
            if !label.is_empty() {
                return format!("{network}{label}");
            }
        }
        format!("{network} [{}]", member.account)
    } else {
        network
    }
}

/// Fuzzy name matching for link suggestions: 0 exact, 1 prefix, 2
/// substring, 3 subsequence; None when nothing matches. Case and accents
/// do not matter.
pub(crate) fn name_score(query: &str, candidate: &str) -> Option<u32> {
    let query = crate::util::search_needle(query);
    let candidate = crate::util::search_key(candidate.trim());
    if query.is_empty() || candidate.is_empty() {
        return None;
    }
    if candidate == query {
        return Some(0);
    }
    if candidate.starts_with(&query) {
        return Some(1);
    }
    if candidate.contains(&query) {
        return Some(2);
    }
    let mut chars = candidate.chars();
    if query
        .chars()
        .all(|wanted| chars.by_ref().any(|have| have == wanted))
    {
        return Some(3);
    }
    None
}

/// Chats the picker may offer for linking with `chat`: the same backend's
/// unlocked direct chats, each known once, not already linked to anyone.
fn link_candidates(app: &App, chat: &Chat) -> Vec<Chat> {
    app.chats
        .iter()
        .filter(|c| {
            c.kind == ChatKind::Direct
                && c.id != chat.id
                && c.backend_account.is_some()
                && c.backend_origin == chat.backend_origin
                && app.chats.iter().filter(|known| known.id == c.id).count() == 1
                && !app
                    .settings
                    .beeper
                    .people
                    .iter()
                    .any(|p| p.members.iter().any(|m| m.matches(c)))
        })
        .cloned()
        .collect()
}

#[derive(Clone, Default)]
struct Picker {
    open: bool,
    search: String,
    selected: Vec<String>,
}

/// One checkbox row per candidate, grouped as suggestions first, then a
/// tree by network; the selection survives searching and folding.
fn picker(
    app: &App,
    ui: &mut egui::Ui,
    chat: &Chat,
    base_name: &str,
    state: &mut Picker,
    already: usize,
) -> Vec<Member> {
    let candidates = link_candidates(app, chat);
    if candidates.is_empty() {
        ui.label("No other chats on this Beeper server can be linked.");
        return Vec::new();
    }
    ui.add(
        egui::TextEdit::singleline(&mut state.search)
            .hint_text("Search chats")
            .desired_width(f32::INFINITY),
    );
    // The action stays visible at the top; a long candidate list
    // must not scroll it out of reach.
    let room = 8_usize.saturating_sub(already);
    let over = state.selected.len() > room;
    let names: Vec<_> = state
        .selected
        .iter()
        .filter_map(|id| app.chat(id))
        .map(|c| c.name.clone())
        .collect();
    if !state.selected.is_empty() {
        ui.small(format!(
            "{} selected: {}",
            state.selected.len(),
            names.join(", ")
        ));
    }
    if over {
        ui.colored_label(
            egui::Color32::YELLOW,
            format!("A linked person supports up to 8 chats; {room} left."),
        );
    }
    // The main action of an open picker: filled accent, faded only while
    // nothing is ticked.
    let palette = app.palette;
    if ui
        .add_enabled_ui(!state.selected.is_empty() && !over, |ui| {
            crate::theme::pill_button(ui, &palette, "Link selected", true)
        })
        .inner
        .clicked()
    {
        return state
            .selected
            .iter()
            .filter_map(|id| app.chat(id))
            .filter_map(Member::of)
            .collect();
    }
    let query = crate::util::search_needle(&state.search);
    let matches = |c: &&Chat| {
        query.is_empty()
            || crate::util::search_key(&c.name).contains(&query)
            || crate::util::search_key(network_label(c)).contains(&query)
    };
    let row = |ui: &mut egui::Ui, state: &mut Picker, c: &Chat| {
        let account = account_name(app, c);
        let network = network_label(c);
        let mut on = state.selected.contains(&c.id);
        if ui
            .checkbox(&mut on, format!("{} · {network}{account}", c.name))
            .changed()
        {
            if on {
                state.selected.push(c.id.clone());
            } else {
                state.selected.retain(|id| id != &c.id);
            }
        }
    };
    if query.is_empty() {
        let mut suggested: Vec<_> = candidates
            .iter()
            .filter_map(|c| name_score(base_name, &c.name).map(|score| (score, c)))
            .collect();
        suggested.sort_by_key(|(score, _)| *score);
        suggested.truncate(3);
        if !suggested.is_empty() {
            ui.label("Suggested by name:");
            for (_, c) in suggested {
                row(ui, state, c);
            }
            ui.add_space(4.0);
        }
    }
    let mut networks: Vec<_> = candidates
        .iter()
        .filter(matches)
        .map(|c| network_label(c).to_owned())
        .collect();
    networks.sort();
    networks.dedup();
    for network in networks {
        let chats: Vec<_> = candidates
            .iter()
            .filter(|c| network_label(c) == network)
            .filter(matches)
            .collect();
        egui::CollapsingHeader::new(format!("{network} ({})", chats.len()))
            .id_salt(("link-picker-network", &network))
            .default_open(true)
            .show(ui, |ui| {
                for c in chats {
                    row(ui, state, c);
                }
            });
    }
    Vec::new()
}

/// Whether this is a Beeper direct chat: one that keeps a local name and may
/// be linked to the same person's other chats.
pub(crate) fn linkable(app: &App, chat: &Chat) -> bool {
    chat.backend_account.is_some()
        && chat.kind == ChatKind::Direct
        && app.chats.iter().filter(|c| c.id == chat.id).count() == 1
}

/// The saved person this chat belongs to, if any.
fn person_of(app: &App, chat: &Chat) -> Option<Person> {
    let current = Member::of(chat)?;
    app.settings
        .beeper
        .people
        .iter()
        .find(|p| p.members.contains(&current))
        .cloned()
}

/// How many of the person's chats can be shown together (0 when unlinked).
pub(crate) fn linked_count(app: &App, chat: &Chat) -> usize {
    person_of(app, chat).map_or(0, |person| valid_members(app, &person, chat).len())
}

fn reason_text(reason: &crate::suggest::Reason) -> &'static str {
    match reason {
        crate::suggest::Reason::Name(_) => "has the same name",
        crate::suggest::Reason::Handle(_) => "has the same phone number or username",
    }
}

/// "Same person?" cards for this chat: exact name or handle matches on other
/// networks. Nothing is linked until the user says so.
fn suggestion_cards(app: &mut App, ui: &mut egui::Ui, chat: &Chat) {
    let mine: Vec<_> = app
        .link_suggestions()
        .into_iter()
        .filter(|s| s.involves(&chat.id))
        .take(3)
        .collect();
    let palette = app.palette;
    for suggestion in mine {
        let other = if suggestion.a.chat == chat.id {
            &suggestion.b
        } else {
            &suggestion.a
        };
        let Some(other) = app.chat(&other.chat).cloned() else {
            continue;
        };
        ui.add_space(4.0);
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, palette.outline))
            .corner_radius(6)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Same person?").strong());
                ui.label(format!(
                    "{} on {} {}.",
                    other.name,
                    network_label(&other),
                    reason_text(&suggestion.reason)
                ));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Link").clicked() {
                        app.accept_link_suggestion(&suggestion);
                    }
                    if ui.button("Not the same person").clicked() {
                        app.dismiss_link_suggestion(&suggestion);
                    }
                });
            });
    }
}

/// "Linked chats" over a row, with an info icon whose tooltip carries what
/// used to be paragraphs.
fn linked_label(app: &App, ui: &mut egui::Ui, tooltip: &str) {
    let palette = app.palette;
    ui.horizontal(|ui| {
        super::info::field_label(
            ui,
            &palette,
            &crate::i18n::gettext(app.locale, "Linked chats"),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::click());
            crate::theme::reveal_focus(&response);
            let label = crate::i18n::gettext(app.locale, "About linked chats");
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.as_ref())
            });
            if ui.is_rect_visible(rect) {
                let tint = if response.hovered() || response.has_focus() {
                    palette.text
                } else {
                    palette.dim
                };
                crate::theme::paint_icon(ui, crate::theme::Icon::Info, rect, 16.0, tint);
            }
            response
                .on_hover_cursor(egui::CursorIcon::Help)
                .on_hover_text(tooltip);
        });
    });
}

/// The row's network icons, left to right. The default for new messages is
/// ringed. Each icon is its own hover target so it can be named.
fn network_icons(
    app: &App,
    ui: &mut egui::Ui,
    row: egui::Rect,
    valid: &[Member],
    primary: Option<&Member>,
    interactive: bool,
) {
    let palette = app.palette;
    let size = 20.0;
    let mut x = row.left() + 16.0;
    for (index, member) in valid.iter().enumerate() {
        let Some(chat) = app.chat(&member.chat) else {
            continue;
        };
        let network = network_label(chat);
        let rect = egui::Rect::from_center_size(
            egui::pos2(x + size / 2.0, row.center().y),
            egui::Vec2::splat(size),
        );
        let default = primary == Some(member);
        let name = source_label(app, valid, member);
        let label = if default {
            format!(
                "{name}, {}",
                crate::i18n::gettext(app.locale, "default for new messages")
            )
        } else {
            name
        };
        if default {
            ui.painter().rect_stroke(
                rect.expand(3.0),
                egui::CornerRadius::same(8),
                egui::Stroke::new(2.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        let tint = crate::theme::network_tint(network).unwrap_or(palette.secondary);
        crate::theme::paint_network_mark(ui, crate::theme::network_icon(network), rect, size, tint);
        if interactive {
            let response = ui.interact(
                rect.expand(3.0),
                egui::Id::new(("linked-icon", &chat.id, index)),
                egui::Sense::hover(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Image, true, label.as_str())
            });
            response.on_hover_text(label.as_str());
        }
        x += size + 8.0;
    }
}

/// The Contact info section owning person links: the Linked chats row and,
/// behind its "N chats" expander, the chats with the default for new
/// messages, Add chats and Unlink, and the searchable picker. Returns false
/// when the chat is not a linkable Beeper direct chat.
pub(crate) fn sidebar(app: &mut App, ui: &mut egui::Ui, chat: &Chat) -> bool {
    if !linkable(app, chat) {
        return false;
    }
    let current = Member::of(chat);
    let person = person_of(app, chat);
    let palette = app.palette;
    let locale = app.locale;
    suggestion_cards(app, ui, chat);
    ui.add_space(super::info::UNIT);
    let key = egui::Id::new(("link-picker", &chat.id));
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<Picker>(key))
        .unwrap_or_else(|| {
            #[cfg(feature = "demo")]
            if let Some((search, selected)) = crate::demo::link_picker_seed() {
                return Picker {
                    open: true,
                    search,
                    selected,
                };
            }
            Picker::default()
        });
    if let Some(person) = &person {
        let valid = valid_members(app, person, chat);
        if valid.len() < 2 {
            // Keep recovery local and quiet. Never guess replacement identities
            // after a bridge re-link; removing the link enables the normal picker.
            let label = crate::i18n::gettext(locale, "Remove local link");
            let (rect, response) =
                super::info::row_button(ui, &palette, ui.available_width(), label.as_ref());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label.as_ref(),
                crate::theme::medium(13.0),
                palette.text,
            );
            if response.clicked() {
                app.ensure_person_loaded(&[]);
                app.unlink_person(person);
                ui.ctx().data_mut(|d| d.insert_temp(key, Picker::default()));
            }
            return true;
        }
        // The link's scope belongs here, not in the conversation header.
        let notes = format!(
            "{}\n{}",
            crate::i18n::gettext(
                locale,
                "One timeline. Reply keeps its source. Choosing another destination sends a new message.\nText sends only in linked view. Attachments and typing indicators are disabled here until source routing is verified.",
            ),
            crate::i18n::gettext(locale, "These chats are linked on this computer only."),
        );
        linked_label(app, ui, &notes);
        let width = ui.available_width();
        let open_key = egui::Id::new(("linked-expanded", &person.members));
        let mut expanded =
            ui.ctx().data(|d| d.get_temp::<bool>(open_key)) == Some(true) || state.open;
        let count = crate::i18n::ngettext(locale, "{} chat", "{} chats", valid.len() as u32)
            .replace("{}", &valid.len().to_string());
        let primary = person
            .primary
            .as_ref()
            .filter(|m| valid.contains(m))
            .cloned();
        let (rect, response) = super::info::row_button(ui, &palette, width, &count);
        network_icons(app, ui, rect, &valid, primary.as_ref(), true);
        let chevron = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 16.0, rect.center().y),
            egui::Vec2::splat(16.0),
        );
        crate::theme::paint_icon(
            ui,
            if expanded {
                crate::theme::Icon::ChevronUp
            } else {
                crate::theme::Icon::ChevronDown
            },
            chevron,
            16.0,
            palette.dim,
        );
        ui.painter().text(
            egui::pos2(chevron.left() - 4.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            &count,
            crate::theme::regular(12.5),
            palette.secondary,
        );
        if response.clicked() {
            expanded = !expanded;
            if !expanded {
                state.open = false;
            }
        }
        if expanded {
            // The chats, one row each.
            for member in &valid {
                let Some(source) = app.chat(&member.chat) else {
                    continue;
                };
                let label = format!("{} · {}", source.name, source_label(app, &valid, member));
                let network = network_label(source);
                let (rect, _) = ui
                    .allocate_exact_size(egui::vec2(width, super::info::ROW), egui::Sense::hover());
                if ui.is_rect_visible(rect) {
                    let tint = crate::theme::network_tint(network).unwrap_or(palette.secondary);
                    crate::theme::paint_network_mark(
                        ui,
                        crate::theme::network_icon(network),
                        egui::Rect::from_center_size(
                            egui::pos2(rect.left() + 16.0, rect.center().y),
                            egui::Vec2::splat(20.0),
                        ),
                        20.0,
                        tint,
                    );
                    let line = super::widgets::line(
                        ui,
                        &label,
                        crate::theme::regular(13.0),
                        palette.text,
                        rect.width() - 56.0,
                        1,
                    );
                    line.paint(
                        ui,
                        egui::pos2(rect.left() + 40.0, rect.center().y - line.size().y / 2.0),
                        palette.text,
                    );
                }
            }
            // The primary destination new messages fall back to.
            let state_key = egui::Id::new(("linked-person-state", &person.members));
            let mut linked = ui
                .ctx()
                .data_mut(|d| d.get_temp::<State>(state_key).unwrap_or_default());
            let primary_label = person
                .primary
                .as_ref()
                .and_then(|m| app.chat(&m.chat).filter(|c| m.matches(c)))
                .map(|c| format!("{}{}", network_label(c), account_name(app, c)))
                .unwrap_or_else(|| "none, choose each time".to_owned());
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = super::info::ROW;
                egui::ComboBox::from_id_salt("person-primary")
                    .width(width)
                    .selected_text(format!("Default for new messages: {primary_label}"))
                    .show_ui(ui, |ui| {
                        let mut set = |app: &mut App, primary: Option<Member>| {
                            if let Some(link) = app
                                .settings
                                .beeper
                                .people
                                .iter_mut()
                                .find(|p| **p == *person)
                            {
                                link.primary = primary;
                            }
                            if !linked.explicit && linked.reply.is_none() {
                                linked.destination = None;
                            }
                            app.mark_settings_dirty();
                        };
                        if ui
                            .selectable_label(
                                person.primary.is_none(),
                                "No default (choose each time)",
                            )
                            .clicked()
                        {
                            set(app, None);
                        }
                        for member in &valid {
                            let c = app.chat(&member.chat).unwrap();
                            if ui
                                .selectable_label(
                                    person.primary.as_ref() == Some(member),
                                    format!("{} · {}", c.name, source_label(app, &valid, member)),
                                )
                                .clicked()
                            {
                                set(app, Some(member.clone()));
                            }
                        }
                    });
            });
            ui.ctx().data_mut(|d| d.insert_temp(state_key, linked));
            // Add chats and Unlink: two equal buttons on the grid.
            let half = (width - super::info::UNIT) / 2.0;
            let mut unlink = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = super::info::UNIT;
                for (label, danger) in [
                    (crate::i18n::gettext(locale, "Add chats"), false),
                    (crate::i18n::gettext(locale, "Unlink"), true),
                ] {
                    let (rect, response) =
                        super::info::row_button(ui, &palette, half, label.as_ref());
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label.as_ref(),
                        crate::theme::medium(13.0),
                        if danger { palette.danger } else { palette.text },
                    );
                    if response.clicked() {
                        if danger {
                            unlink = true;
                        } else {
                            state.open = !state.open;
                        }
                    }
                }
            });
            if unlink {
                app.ensure_person_loaded(&[]);
                app.unlink_person(person);
                ui.ctx().data_mut(|d| d.insert_temp(key, Picker::default()));
                return true;
            }
            if state.open {
                let base = person.name.clone();
                let already = person.members.len();
                let chosen = picker(app, ui, chat, &base, &mut state, already);
                if !chosen.is_empty() {
                    if let Some(link) = app
                        .settings
                        .beeper
                        .people
                        .iter_mut()
                        .find(|p| **p == *person)
                    {
                        link.members.extend(chosen);
                    }
                    app.mark_settings_dirty();
                    state = Picker::default();
                }
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(open_key, expanded));
    } else {
        linked_label(
            app,
            ui,
            "Local link only: combine this chat with the same person's other chats on this Beeper server.",
        );
        let label = crate::i18n::gettext(locale, "Link person…");
        let (rect, response) =
            super::info::row_button(ui, &palette, ui.available_width(), label.as_ref());
        ui.painter().text(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label.as_ref(),
            crate::theme::medium(13.0),
            palette.text,
        );
        if response.clicked() {
            state.open = !state.open;
        }
        if state.open {
            let chosen = picker(app, ui, chat, &chat.name, &mut state, 1);
            if !chosen.is_empty()
                && let Some(first) = current.clone()
            {
                app.settings.beeper.people.push(Person {
                    name: chat.name.clone(),
                    members: std::iter::once(first).chain(chosen).collect(),
                    primary: None,
                    other_names: Vec::new(),
                });
                app.mark_settings_dirty();
                state = Picker::default();
            }
        }
    };
    // Demo captures show the open picker without a manual scroll.
    #[cfg(feature = "demo")]
    if crate::demo::link_picker_seed().is_some() {
        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, state));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_score_ignores_accents_in_either_direction() {
        assert_eq!(name_score("PÄIVÄ", "Päivä Öljy"), Some(1));
        assert_eq!(name_score("paiva", "Päivä Öljy"), None);
        assert_eq!(name_score("PÄIVÄ", "Paiva Oljy"), None);
        assert_eq!(name_score("creme", "Crème Brûlée"), Some(1));
        assert_eq!(name_score("CRÉME", "Crème Brûlée"), Some(1));
        assert_eq!(name_score("strasse", "Die Straße"), Some(2));
        assert_eq!(name_score("aydin", "Aydın"), Some(0));
        assert_eq!(name_score("satama", "Päivä"), None);
    }

    fn member_chat(id: &str, account: &str) -> Chat {
        Chat {
            kind: ChatKind::Direct,
            backend_origin: Some("local".into()),
            poll_capability: None,
            backend_account: Some(account.into()),
            ..Chat::new(id.into(), format!("Ada {account}"))
        }
    }

    fn linked_app(
        chats: Vec<Chat>,
        people: Vec<Person>,
    ) -> (tempfile::TempDir, App, egui::Context) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        app.chats = chats;
        app.settings.beeper.people = people;
        let ctx = egui::Context::default();
        app.attach(&ctx);
        (directory, app, ctx)
    }

    /// One frame of the conversation view's merged-person gate.
    fn handled(app: &mut App, ctx: &egui::Context, chat: &Chat) -> bool {
        let mut handled = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..Default::default()
            },
            |ui| handled = show(app, ui, chat),
        );
        output.textures_delta.clear();
        handled
    }

    #[test]
    fn linked_translation_stages_exact_text_without_source_routing_or_send() {
        let chats = same_name_pair();
        let source = chats[1].clone();
        let destination = Member::of(&chats[0]).unwrap();
        let person = Person {
            name: "Ada".into(),
            members: chats.iter().map(|c| Member::of(c).unwrap()).collect(),
            primary: Some(destination.clone()),
            other_names: Vec::new(),
        };
        let (_directory, mut app, ctx) = linked_app(chats, vec![person]);
        app.open_chat = Some(source.id.clone());
        app.composer = "existing draft must survive".into();
        let (backend, mut inbox) = crate::backend::Backend::recording();
        app.backend = backend;
        let text = "Vain tämä viesti, ei koko keskustelua.";
        let action = Action::TranslateLocally(text.into());
        assert!(!selects_messages(&action));
        app.apply(action, &ctx);
        assert_eq!(app.local_ai.input, text);
        assert!(!app.local_ai.busy());
        assert_eq!(app.page, crate::model::Page::Settings);
        assert_eq!(app.settings_search, "Local AI");
        assert_eq!(app.composer, "existing draft must survive");
        assert_eq!(app.open_chat.as_deref(), Some(source.id.as_str()));
        assert_eq!(app.settings.beeper.people[0].primary, Some(destination));
        assert!(
            inbox.try_recv().is_err(),
            "staging must not contact a bridge"
        );
        assert!(!selects_messages(&Action::Edit("id".into())));
        assert!(selects_messages(&Action::SelectMessage("id".into())));
    }

    fn same_name_pair() -> Vec<Chat> {
        let mut wa = member_chat("ada-wa@s.whatsapp.net", "whatsapp");
        wa.name = "Ada Lovelace".into();
        wa.backend_network = Some("WhatsApp".into());
        let mut tg = member_chat("ada-tg@telegram", "telegram");
        tg.name = "Ada Lovelace".into();
        tg.backend_network = Some("Telegram".into());
        vec![wa, tg]
    }

    #[test]
    fn accepting_a_suggestion_links_the_pair_and_undo_restores_it() {
        let (_directory, mut app, ctx) = linked_app(same_name_pair(), Vec::new());
        let found = app.link_suggestions();
        assert_eq!(found.len(), 1);
        app.accept_link_suggestion(&found[0]);
        assert_eq!(app.settings.beeper.people.len(), 1);
        assert_eq!(app.settings.beeper.people[0].members.len(), 2);
        assert!(app.link_suggestions().is_empty());
        let before = match &app.toasts.last().expect("an Undo toast").kind {
            crate::model::ToastKind::Undo(added) => added.clone(),
            other => panic!("expected an Undo toast, got {other:?}"),
        };
        app.apply(crate::model::Action::UndoLinks(before), &ctx);
        assert!(app.settings.beeper.people.is_empty());
        assert_eq!(app.link_suggestions().len(), 1);
    }

    #[test]
    fn undo_takes_back_only_its_own_link() {
        let mut chats = same_name_pair();
        for (id, account, network) in [
            ("bob-wa@s.whatsapp.net", "whatsapp", "WhatsApp"),
            ("bob-tg@telegram", "telegram", "Telegram"),
        ] {
            let mut chat = member_chat(id, account);
            chat.name = "Bob Berg".into();
            chat.backend_network = Some(network.into());
            chats.push(chat);
        }
        let (_directory, mut app, ctx) = linked_app(chats, Vec::new());
        let found = app.link_suggestions();
        assert_eq!(found.len(), 2);
        let alice = found
            .iter()
            .find(|s| s.a.chat.starts_with("ada"))
            .unwrap()
            .clone();
        let bob = found
            .iter()
            .find(|s| s.a.chat.starts_with("bob"))
            .unwrap()
            .clone();
        app.accept_link_suggestion(&alice);
        app.accept_link_suggestion(&bob);
        assert_eq!(app.settings.beeper.people.len(), 2);
        let first = app
            .toasts
            .iter()
            .find_map(|t| match &t.kind {
                crate::model::ToastKind::Undo(added) if added.contains(&alice.a) => {
                    Some(added.clone())
                }
                _ => None,
            })
            .expect("Alice's Undo toast");
        app.apply(crate::model::Action::UndoLinks(first), &ctx);
        assert_eq!(app.settings.beeper.people.len(), 1);
        assert!(app.settings.beeper.people[0].members.contains(&bob.a));
        assert!(
            app.toasts
                .iter()
                .any(|t| matches!(&t.kind, crate::model::ToastKind::Undo(a) if a.contains(&bob.a))),
            "Bob's Undo toast stays"
        );
    }

    #[test]
    fn joining_a_linked_person_retires_the_earlier_undo() {
        let mut chats = same_name_pair();
        let mut signal = member_chat("ada-sg@signal", "signal");
        signal.name = "Ada Lovelace".into();
        signal.backend_network = Some("Signal".into());
        chats.push(signal);
        let (_directory, mut app, ctx) = linked_app(chats, Vec::new());
        let first = app.link_suggestions()[0].clone();
        app.accept_link_suggestion(&first);
        assert_eq!(app.settings.beeper.people.len(), 1);
        assert_eq!(app.settings.beeper.people[0].members.len(), 2);
        let second = app.link_suggestions()[0].clone();
        app.accept_link_suggestion(&second);
        assert_eq!(app.settings.beeper.people.len(), 1);
        assert_eq!(app.settings.beeper.people[0].members.len(), 3);
        let undos: Vec<_> = app
            .toasts
            .iter()
            .filter_map(|t| match &t.kind {
                crate::model::ToastKind::Undo(added) => Some(added.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(undos.len(), 1, "only the newest Undo survives");
        assert_eq!(undos[0].len(), 1, "it takes back just the third chat");
        app.apply(crate::model::Action::UndoLinks(undos[0].clone()), &ctx);
        assert_eq!(app.settings.beeper.people.len(), 1);
        assert_eq!(
            app.settings.beeper.people[0].members.len(),
            2,
            "the first link is still there"
        );
    }

    #[test]
    fn a_dismissed_suggestion_is_saved_and_not_offered_again() {
        let (_directory, mut app, _ctx) = linked_app(same_name_pair(), Vec::new());
        let found = app.link_suggestions();
        app.dismiss_link_suggestion(&found[0]);
        assert_eq!(app.settings.beeper.dismissed_links, vec![found[0].pair()]);
        assert!(app.link_suggestions().is_empty());
        assert!(app.settings.beeper.people.is_empty());
    }

    fn ada_pair() -> (Chat, Chat, Person) {
        let wa = member_chat("ada-wa@s.whatsapp.net", "whatsapp");
        let tg = member_chat("ada-tg@telegram", "telegram");
        let person = Person {
            name: "Ada".into(),
            members: vec![Member::of(&wa).unwrap(), Member::of(&tg).unwrap()],
            primary: None,
            other_names: Vec::new(),
        };
        (wa, tg, person)
    }

    #[test]
    fn stopped_history_note_reaches_the_real_linked_view_pixels() {
        let (wa, tg, person) = ada_pair();
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg], vec![person.clone()]);
        empty_page_fixture(&app, &person, &ctx);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024.0, 677.0),
                )),
                ..Default::default()
            },
            |ui| {
                assert!(show(&mut app, ui, &wa));
            },
        );
        let expected = format!("{}: No older messages returned.", network_label(&wa));
        assert!(
            output.shapes.iter().any(|shape| matches!(
                &shape.shape, egui::Shape::Text(text) if text.galley.text() == expected
            )),
            "stopped-history note must be painted by the actual linked view"
        );
        output.textures_delta.clear();
    }

    #[test]
    fn empty_older_page_note_is_short_without_claiming_exhaustion() {
        let (wa, tg, person) = ada_pair();
        let (_dir, app, _ctx) = linked_app(vec![wa.clone(), tg], vec![person]);
        let mut catch_up = crate::merged::CatchUp::new(100);
        assert!(older_note(&app, &catch_up).is_none());
        catch_up.asked(&wa.id, 100);
        catch_up.plan(&[crate::merged::Paging {
            chat: wa.id.clone(),
            oldest: Some(100),
            exhausted: false,
            busy: false,
        }]);
        let expected = format!("{}: No older messages returned.", network_label(&wa));
        assert_eq!(older_note(&app, &catch_up), Some(expected));
    }

    #[test]
    fn linked_attachments_use_explicit_picker_then_default_without_fallback() {
        let (wa, tg, mut person) = ada_pair();
        person.primary = Some(person.members[1].clone());
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
        app.open_chat = Some(wa.id.clone());
        assert_eq!(attachment_destination(&app, &ctx), Ok(Some(tg.id.clone())));
        let key = egui::Id::new(("linked-person-state", &person.members));
        ctx.data_mut(|data| {
            data.insert_temp(
                key,
                State {
                    destination: Some(person.members[0].clone()),
                    explicit: true,
                    ..Default::default()
                },
            )
        });
        assert_eq!(attachment_destination(&app, &ctx), Ok(Some(wa.id.clone())));
        // Explicit valid choice still works if the saved default is unavailable.
        app.settings.beeper.people[0]
            .primary
            .as_mut()
            .unwrap()
            .account = "stale-account".into();
        assert_eq!(attachment_destination(&app, &ctx), Ok(Some(wa.id.clone())));
        ctx.data_mut(|data| data.remove::<State>(key));
        assert!(attachment_destination(&app, &ctx).is_err());
        app.settings.beeper.people[0].primary = None;
        assert!(
            attachment_destination(&app, &ctx).is_err(),
            "no visible-chat fallback"
        );
        app.chats[1].backend_account = Some("replacement-account".into());
        assert_eq!(attachment_destination(&app, &ctx), Ok(None));
    }

    #[test]
    fn cancelling_only_clears_the_displayed_reply_and_keeps_explicit_routes() {
        for explicit in [false, true] {
            let (wa, tg, person) = ada_pair();
            let mut other = person.clone();
            other.members[0].chat = "another-person".into();
            let (_dir, mut app, ctx) =
                linked_app(vec![wa.clone(), tg], vec![person.clone(), other.clone()]);
            app.open_chat = Some(wa.id.clone());
            let key = egui::Id::new(("linked-person-state", &person.members));
            let other_key = egui::Id::new(("linked-person-state", &other.members));
            let state = State {
                reply: Some((person.members[0].clone(), "original".into())),
                destination: Some(person.members[0].clone()),
                explicit,
                ..Default::default()
            };
            ctx.data_mut(|data| {
                data.insert_temp(key, state.clone());
                data.insert_temp(other_key, state.clone());
            });
            cancel_reply(&app, &ctx);
            let cleared = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
            assert!(cleared.reply.is_none());
            assert_eq!(
                cleared.destination,
                if explicit { state.destination } else { None }
            );
            assert!(
                ctx.data(|data| data.get_temp::<State>(other_key))
                    .unwrap()
                    .reply
                    .is_some()
            );
        }
    }

    #[test]
    fn name_suggestions_rank_exact_prefix_substring_subsequence() {
        assert_eq!(name_score("ada", "Ada"), Some(0));
        assert_eq!(name_score("ada", "Ada Lovelace"), Some(1));
        assert_eq!(name_score("love", "Ada Lovelace"), Some(2));
        assert_eq!(name_score("aal", "Ada Lovelace"), Some(3));
        assert_eq!(name_score("zzz", "Ada Lovelace"), None);
        assert_eq!(name_score("", "Ada"), None);
    }

    #[test]
    fn the_picker_offers_only_linkable_chats() {
        let (wa, tg, person) = ada_pair();
        let group = Chat {
            kind: ChatKind::Group,
            backend_origin: Some("local".into()),
            poll_capability: None,
            backend_account: Some("whatsapp".into()),
            ..Chat::new("family@g.us".into(), "Family".into())
        };
        let other_origin = Chat {
            backend_origin: Some("elsewhere".into()),
            poll_capability: None,
            ..member_chat("ada-elsewhere@s.whatsapp.net", "whatsapp")
        };
        let free = member_chat("ada-free@signal", "signal");
        let (_dir, app, _ctx) = linked_app(
            vec![wa.clone(), tg, group, other_origin, free.clone()],
            vec![person],
        );
        let candidates = link_candidates(&app, &wa);
        assert_eq!(
            candidates.iter().map(|c| &c.id).collect::<Vec<_>>(),
            vec![&free.id],
            "groups, other origins and linked chats stay out"
        );
    }

    #[test]
    fn a_linked_chat_opens_the_combined_view() {
        let (wa, tg, person) = ada_pair();
        let plain = member_chat("bob@s.whatsapp.net", "whatsapp");
        let (_dir, mut app, ctx) =
            linked_app(vec![wa.clone(), tg.clone(), plain.clone()], vec![person]);
        assert!(
            handled(&mut app, &ctx, &wa),
            "a linked chat takes the combined view"
        );
        assert!(
            handled(&mut app, &ctx, &tg),
            "either member opens the same person"
        );
        assert!(
            !handled(&mut app, &ctx, &plain),
            "an unlinked chat stays a plain conversation"
        );
    }

    #[test]
    fn the_source_label_names_the_canonical_network() {
        let (mut wa, mut tg, person) = ada_pair();
        wa.backend_network = Some("WhatsApp".into());
        tg.backend_network = Some("Telegram".into());
        let (_dir, app, _ctx) = linked_app(vec![wa, tg], vec![person]);
        let valid = app.settings.beeper.people[0].members.clone();
        assert_eq!(source_label(&app, &valid, &valid[0]), "WhatsApp");
        assert_eq!(source_label(&app, &valid, &valid[1]), "Telegram");
    }

    #[test]
    fn unavailable_links_fall_through_without_removing_saved_members() {
        for reason in ["missing", "account", "origin", "duplicate"] {
            let (wa, mut tg, person) = ada_pair();
            match reason {
                "account" => tg.backend_account = Some("relinked-account".into()),
                "origin" => tg.backend_origin = Some("replacement-server".into()),
                _ => {}
            }
            let mut chats = vec![wa.clone()];
            if reason != "missing" {
                chats.push(tg.clone());
            }
            if reason == "duplicate" {
                chats.push(tg);
            }
            let (_dir, mut app, ctx) = linked_app(chats, vec![person.clone()]);
            app.open_chat = Some(wa.id.clone());
            let key = egui::Id::new(("linked-person-state", &person.members));
            ctx.data_mut(|data| {
                data.insert_temp(
                    key,
                    State {
                        reply: Some((person.members[0].clone(), "old-reply".into())),
                        ..Default::default()
                    },
                );
            });
            assert!(!has_reply(&app, &ctx, &person.members[0]), "{reason}");
            assert!(!handled(&mut app, &ctx, &wa), "{reason}");
            assert!(person_for_view(&app, &wa).is_none(), "{reason}");
            assert!(!super::super::keys::linked_view(&app), "{reason}");
            assert_eq!(attachment_destination(&app, &ctx), Ok(None), "{reason}");
            assert_eq!(app.settings.beeper.people, vec![person], "{reason}");
        }
    }

    #[test]
    fn restored_member_reenables_the_saved_link_without_repairing_identity() {
        let (wa, mut tg, person) = ada_pair();
        let account = tg.backend_account.replace("replacement".into());
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg], vec![person]);
        assert!(!handled(&mut app, &ctx, &wa));
        app.chats[1].backend_account = account;
        assert!(handled(&mut app, &ctx, &wa));
    }

    fn sample_message(chat: &str, id: &str, timestamp: i64) -> crate::model::Message {
        crate::model::Message {
            id: id.into(),
            chat: chat.into(),
            sender: chat.into(),
            sender_name: None,
            from_me: false,
            timestamp,
            content: crate::model::Content::text(id),
            status: crate::model::Delivery::None,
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
    fn linked_day_headers_use_shared_labels_not_iso_keys() {
        let now = "2026-03-07T12:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        let _clock = crate::util::fixed_clock::set(crate::util::fixed_clock::Clock {
            now,
            zone: jiff::tz::TimeZone::UTC,
            twelve_hour: false,
        });
        let (wa, tg, person) = ada_pair();
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg], vec![person]);
        app.conversations.insert(
            wa.id.clone(),
            crate::app::Conversation {
                messages: vec![
                    sample_message(&wa.id, "older", now - 2 * 86_400),
                    sample_message(&wa.id, "newer", now),
                ],
                complete: true,
                ..Default::default()
            },
        );
        handled(&mut app, &ctx, &wa);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..Default::default()
            },
            |ui| {
                assert!(show(&mut app, ui, &wa));
            },
        );
        output.textures_delta.clear();
        let text: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.text())
                } else {
                    None
                }
            })
            .collect();
        for timestamp in [now - 2 * 86_400, now] {
            let label = crate::util::day_label(app.locale, timestamp);
            assert!(
                text.contains(&label.as_str()),
                "missing day header: {label}"
            );
            assert!(
                !text.contains(&day_stamp(timestamp).as_str()),
                "ISO day key leaked into the UI"
            );
        }
    }

    #[test]
    fn cached_timeline_order_persists_across_passes_and_invalidates_on_new_messages() {
        let (wa, tg, person) = ada_pair();
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
        app.conversations.insert(
            wa.id.clone(),
            crate::app::Conversation {
                messages: vec![
                    sample_message(&wa.id, "m1", 10),
                    sample_message(&wa.id, "m3", 30),
                ],
                ..Default::default()
            },
        );
        app.conversations.insert(
            tg.id.clone(),
            crate::app::Conversation {
                messages: vec![
                    sample_message(&tg.id, "m2", 20),
                    sample_message(&tg.id, "m4", 40),
                ],
                ..Default::default()
            },
        );

        // First pass populates the cached order
        assert!(handled(&mut app, &ctx, &wa));

        let key = egui::Id::new(("linked-person-state", &person.members)).with("timeline-order");
        type CachedTimeline = (
            Vec<(String, usize, Option<i64>, Option<i64>)>,
            Vec<(String, usize)>,
        );
        let cached = ctx.data(|d| d.get_temp::<CachedTimeline>(key));
        assert!(cached.is_some(), "timeline order should be cached");
        let (_, indices) = cached.unwrap();
        assert_eq!(
            indices,
            vec![
                (wa.id.clone(), 0),
                (tg.id.clone(), 0),
                (wa.id.clone(), 1),
                (tg.id.clone(), 1)
            ]
        );

        // Second pass reuses the cached order
        assert!(handled(&mut app, &ctx, &wa));
        let cached2 = ctx.data(|d| d.get_temp::<CachedTimeline>(key)).unwrap();
        assert_eq!(cached2.1, indices);

        // Adding an older message (as when loading history backwards) invalidates and reorders
        app.conversations
            .get_mut(&wa.id)
            .unwrap()
            .messages
            .insert(0, sample_message(&wa.id, "m0", 5));
        assert!(handled(&mut app, &ctx, &wa));
        let cached3 = ctx.data(|d| d.get_temp::<CachedTimeline>(key)).unwrap();
        assert_eq!(
            cached3.1,
            vec![
                (wa.id.clone(), 0),
                (wa.id.clone(), 1),
                (tg.id.clone(), 0),
                (wa.id.clone(), 2),
                (tg.id.clone(), 1)
            ]
        );
    }
    fn command_r(app: &mut App, ctx: &egui::Context, chat: &Chat) {
        reply_key(app, ctx, chat, egui::Modifiers::COMMAND);
    }

    fn reply_key(app: &mut App, ctx: &egui::Context, chat: &Chat, modifiers: egui::Modifiers) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::R,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ui| {
                show(app, ui, chat);
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn new_message_keeps_linked_reply_only_draft_and_refuses_prepared_replacement() {
        for prepared in [false, true] {
            let (wa, tg, person) = ada_pair();
            let members = person.members.clone();
            let (_dir, mut app, ctx) =
                linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
            app.open_chat = Some(wa.id.clone());
            let key = egui::Id::new(("linked-person-state", &person.members));
            ctx.data_mut(|data| {
                data.insert_temp(
                    key,
                    State {
                        destination: Some(members[0].clone()),
                        reply: Some((members[0].clone(), "quoted".into())),
                        explicit: true,
                        ..Default::default()
                    },
                )
            });
            app.reply_to = Some("quoted".to_owned().into());
            let member = crate::ui::flat_groups::member(&app, &tg);
            app.apply(
                Action::PrepareNewMessage {
                    member,
                    text: if prepared {
                        "replacement".into()
                    } else {
                        String::new()
                    },
                    files: vec![],
                },
                &ctx,
            );
            let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
            assert_eq!(state.reply, Some((members[0].clone(), "quoted".into())));
            assert_eq!(state.destination, Some(members[0].clone()));
            assert_eq!(app.reply_to, Some("quoted".to_owned().into()));
            assert!(app.composer.is_empty());
            if prepared {
                assert!(app.new_message.notice.is_some());
            }
        }
    }

    #[test]
    fn command_r_quotes_latest_incoming_exact_source_despite_outgoing() {
        let (wa, tg, mut person) = ada_pair();
        person.primary = Member::of(&wa);
        let valid = person.members.clone();
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
        app.composer = "unsent draft".into();
        let mut outgoing = sample_message(&wa.id, "outgoing", 40);
        outgoing.from_me = true;
        let mut revoked = sample_message(&wa.id, "deleted", 50);
        revoked.content = crate::model::Content::Revoked;
        app.conversations.insert(
            wa.id.clone(),
            crate::app::Conversation {
                messages: vec![sample_message(&wa.id, "same-id", 10), outgoing, revoked],
                complete: true,
                ..Default::default()
            },
        );
        app.conversations.insert(
            tg.id.clone(),
            crate::app::Conversation {
                messages: vec![sample_message(&tg.id, "same-id", 30)],
                complete: true,
                ..Default::default()
            },
        );
        assert_eq!(
            incoming_reply(&app, &valid),
            Some((valid[1].clone(), "same-id".into()))
        );
        let key = egui::Id::new(("linked-person-state", &person.members));
        ctx.data_mut(|data| {
            data.insert_temp(
                key,
                State {
                    destination: Some(valid[0].clone()),
                    explicit: true,
                    ..Default::default()
                },
            )
        });
        command_r(&mut app, &ctx, &wa);
        let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
        assert_eq!(state.destination, Some(valid[1].clone()));
        assert_eq!(state.reply, Some((valid[1].clone(), "same-id".into())));
        assert_eq!(
            app.reply_to,
            crate::merged::reply_route(&valid[1], &valid[1], "same-id")
        );
        assert_eq!(app.composer, "unsent draft");
        assert_eq!(
            app.settings.beeper.people[0].primary,
            Some(valid[0].clone())
        );
        assert!(
            !app.actions.iter().any(|action| matches!(
                action,
                Action::SendText { .. } | Action::SendPending { .. }
            ))
        );
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(egui::Id::new("composer-text"))
        );
    }

    /// With a thread open, Cmd+R answers its newest incoming message, not a
    /// newer one the thread does not show.
    #[test]
    fn command_r_in_a_linked_chats_thread_quotes_the_threads_newest_incoming() {
        let (wa, tg, person) = ada_pair();
        let valid = person.members.clone();
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
        app.open_chat = Some(wa.id.clone());
        let mut reply = sample_message(&wa.id, "reply", 20);
        reply.quoted = Some(crate::model::Quoted {
            chat: Some(wa.id.clone()),
            id: "root".into(),
            sender: wa.id.clone(),
            sender_name: None,
            summary: "root".into(),
            labelled: None,
            mentions: vec![],
        });
        for (chat, messages) in [
            (&wa, vec![sample_message(&wa.id, "root", 10), reply.clone()]),
            (&tg, vec![sample_message(&tg.id, "outside", 30)]),
        ] {
            app.conversations.insert(
                chat.id.clone(),
                crate::app::Conversation {
                    messages,
                    complete: true,
                    ..Default::default()
                },
            );
        }
        assert!(handled(&mut app, &ctx, &wa));
        super::super::reply_threads::open_for_message(&ctx, &reply);
        assert!(super::super::reply_threads::active(&ctx));
        command_r(&mut app, &ctx, &wa);
        let key = egui::Id::new(("linked-person-state", &person.members));
        let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
        assert_eq!(state.reply, Some((valid[0].clone(), "reply".into())));
    }

    #[test]
    fn clicking_a_reply_arrow_focuses_the_composer_like_command_r() {
        let (wa, tg, person) = ada_pair();
        let valid = person.members.clone();
        let (_dir, mut app, _ctx) = linked_app(vec![wa, tg], vec![person]);
        let mut state = State::default();
        assert!(!app.focus_composer);
        apply_selected_reply(&mut app, &mut state, valid[0].clone(), "same-id".into());
        assert!(app.focus_composer);
        assert_eq!(state.reply, Some((valid[0].clone(), "same-id".into())));
        assert_eq!(state.destination, Some(valid[0].clone()));
        assert_eq!(
            app.reply_to,
            crate::merged::reply_route(&valid[0], &valid[0], "same-id")
        );
    }

    #[test]
    fn incoming_reply_stays_within_valid_exact_accounts_and_orders_ties() {
        let first = member_chat("ada-personal", "wa-personal");
        let second = member_chat("ada-work", "wa-work");
        let valid = vec![Member::of(&first).unwrap(), Member::of(&second).unwrap()];
        let (_dir, mut app, _ctx) = linked_app(vec![first.clone(), second.clone()], vec![]);
        for chat in [&second, &first] {
            app.conversations.insert(
                chat.id.clone(),
                crate::app::Conversation {
                    messages: vec![sample_message(&chat.id, "same-id", 20)],
                    complete: true,
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            incoming_reply(&app, &valid),
            Some((valid[1].clone(), "same-id".into()))
        );
        assert_eq!(
            incoming_reply(&app, &valid[..1]),
            Some((valid[0].clone(), "same-id".into()))
        );
        assert!(incoming_reply(&app, &[]).is_none());
    }

    #[test]
    fn modified_r_keeps_filtered_reply_shortcut_and_other_modifiers() {
        for modifiers in [
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT | egui::Modifiers::ALT,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        ] {
            let (wa, tg, mut person) = ada_pair();
            person.primary = Member::of(&wa);
            let (_dir, mut app, ctx) =
                linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
            app.open_chat = Some(wa.id.clone());
            // An open thread leaves the newer message of the other chat out.
            let mut meeting = sample_message(&wa.id, "meeting", 10);
            meeting.quoted = Some(crate::model::Quoted {
                chat: Some(wa.id.clone()),
                id: "root".into(),
                sender: wa.id.clone(),
                sender_name: None,
                summary: "root".into(),
                labelled: None,
                mentions: vec![],
            });
            for (chat, messages) in [
                (
                    &wa,
                    vec![sample_message(&wa.id, "root", 5), meeting.clone()],
                ),
                (&tg, vec![sample_message(&tg.id, "unrelated", 20)]),
            ] {
                app.conversations.insert(
                    chat.id.clone(),
                    crate::app::Conversation {
                        messages,
                        complete: true,
                        ..Default::default()
                    },
                );
            }
            let key = egui::Id::new(("linked-person-state", &person.members));
            assert!(handled(&mut app, &ctx, &wa));
            super::super::reply_threads::open_for_message(&ctx, &meeting);
            assert!(super::super::reply_threads::active(&ctx));
            reply_key(&mut app, &ctx, &wa, modifiers);
            let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
            if modifiers == latest_reply_shortcut().modifiers {
                assert_eq!(
                    state.reply,
                    Some((person.members[0].clone(), "meeting".into()))
                );
                assert_eq!(state.destination, Some(person.members[0].clone()));
            } else {
                assert!(state.reply.is_none());
                assert_eq!(state.destination, person.primary);
            }
        }
    }

    #[test]
    fn the_filtered_reply_shortcut_focuses_the_composer_after_the_view_draws() {
        let (wa, tg, mut person) = ada_pair();
        person.primary = Member::of(&wa);
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg], vec![person.clone()]);
        let mut message = sample_message(&wa.id, "meeting", 10);
        message.content = crate::model::Content::text("meeting");
        app.conversations.insert(
            wa.id.clone(),
            crate::app::Conversation {
                messages: vec![message],
                complete: true,
                ..Default::default()
            },
        );
        assert!(!app.focus_composer);
        // The same selection path as the reply arrow and a double-click: the
        // view picks a message, then draws.
        reply_key(&mut app, &ctx, &wa, latest_reply_shortcut().modifiers);
        assert!(app.reply_to.is_some(), "the shortcut starts a reply");
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..Default::default()
            },
            |ui| {
                show(&mut app, ui, &wa);
            },
        );
        output.textures_delta.clear();
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(egui::Id::new("composer-text")),
            "the reply starts with the composer focused"
        );
    }

    #[test]
    fn command_r_without_incoming_keeps_destination_and_no_quote() {
        let (wa, tg, mut person) = ada_pair();
        person.primary = Member::of(&wa);
        let (_dir, mut app, ctx) = linked_app(vec![wa.clone(), tg], vec![person.clone()]);
        let mut outgoing = sample_message(&wa.id, "ours", 20);
        outgoing.from_me = true;
        app.conversations.insert(
            wa.id.clone(),
            crate::app::Conversation {
                messages: vec![outgoing],
                complete: true,
                ..Default::default()
            },
        );
        command_r(&mut app, &ctx, &wa);
        let key = egui::Id::new(("linked-person-state", &person.members));
        let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
        assert_eq!(state.destination, person.primary);
        assert!(state.reply.is_none());
        assert!(app.reply_to.is_none());
    }

    #[test]
    fn command_r_does_not_retarget_an_edit_or_modal() {
        for modal in [false, true] {
            let (wa, tg, mut person) = ada_pair();
            person.primary = Member::of(&wa);
            let (_dir, mut app, ctx) =
                linked_app(vec![wa.clone(), tg.clone()], vec![person.clone()]);
            app.conversations.insert(
                tg.id.clone(),
                crate::app::Conversation {
                    messages: vec![sample_message(&tg.id, "incoming", 30)],
                    complete: true,
                    ..Default::default()
                },
            );
            if modal {
                app.show_update = true;
            } else {
                app.editing = Some("ours".into());
            }
            command_r(&mut app, &ctx, &wa);
            let key = egui::Id::new(("linked-person-state", &person.members));
            let state = ctx.data(|data| data.get_temp::<State>(key)).unwrap();
            assert_eq!(state.destination, person.primary);
            assert!(state.reply.is_none());
        }
    }
}

#[cfg(test)]
mod hover_grid_localization_regression {
    #[test]
    fn jump_to_latest_uses_the_same_translated_label_as_plain_chat() {
        let source = include_str!("merged.rs");
        assert!(!source.contains(concat!("Button::new(\"", "↓ Jump to latest", "\")")));
        for locale in crate::i18n::Locale::ALL {
            assert!(!crate::i18n::gettext(locale, "\u{2193} Jump to latest").is_empty());
        }
    }
}

/// The linked-chat header speaks from the user's side, through gettext
/// (AGENTS.md UI rules): a counted subtitle with no "local only", plain
/// button labels, and the link's scope stated once in Contact info.
#[cfg(test)]
mod linked_header_copy_tests {
    use super::*;
    use crate::i18n::Locale;

    /// `count` direct chats of one person on different networks.
    fn people(count: usize) -> (Vec<Chat>, Person) {
        let chats: Vec<Chat> = ["WhatsApp", "Telegram", "Signal", "Matrix"]
            .iter()
            .take(count)
            .map(|network| {
                let account = network.to_lowercase();
                Chat {
                    kind: ChatKind::Direct,
                    backend_origin: Some("local".into()),
                    poll_capability: None,
                    backend_account: Some(account.clone()),
                    backend_network: Some((*network).into()),
                    ..Chat::new(format!("ada-{account}"), "Ada Lovelace".into())
                }
            })
            .collect();
        let members: Vec<Member> = chats.iter().map(|c| Member::of(c).unwrap()).collect();
        let person = Person {
            name: "Ada Lovelace".into(),
            primary: members.first().cloned(),
            members,
            other_names: Vec::new(),
        };
        (chats, person)
    }

    fn app_with(count: usize, locale: Locale) -> (tempfile::TempDir, App, egui::Context, Chat) {
        let (chats, person) = people(count);
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let open = chats[0].clone();
        app.chats = chats;
        app.settings.beeper.people = vec![person];
        app.open_chat = Some(open.id.clone());
        // Without a connection the macOS header has a banner of its own.
        app.link = crate::backend::LinkStatus::Connected;
        app.locale = locale;
        let ctx = egui::Context::default();
        app.attach(&ctx);
        ctx.all_styles_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
            style.animation_time = 0.0;
        });
        (directory, app, ctx, open)
    }

    /// Every painted text and every accessible label or value of one frame.
    struct Seen {
        painted: Vec<String>,
        labels: Vec<(String, egui::Rect)>,
    }

    impl Seen {
        fn all(&self) -> impl Iterator<Item = &str> {
            self.painted
                .iter()
                .map(String::as_str)
                .chain(self.labels.iter().map(|(label, _)| label.as_str()))
        }

        fn rect_of(&self, label: &str) -> egui::Rect {
            self.labels
                .iter()
                .find(|(seen, _)| seen == label)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| panic!("no node labelled {label:?}: {:?}", self.labels))
        }
    }

    fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }

    fn frame(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        draw: impl FnOnce(&mut App, &mut egui::Ui),
    ) -> Seen {
        ctx.enable_accesskit();
        let mut draw = Some(draw);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                if let Some(draw) = draw.take() {
                    draw(app, ui);
                }
            },
        );
        output.textures_delta.clear();
        let mut painted = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut painted);
        }
        let labels = output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        let label = node.label().or_else(|| node.value())?;
                        let rect = node.bounds().map_or(egui::Rect::NOTHING, |b| {
                            egui::Rect::from_min_max(
                                egui::pos2(b.x0 as f32, b.y0 as f32),
                                egui::pos2(b.x1 as f32, b.y1 as f32),
                            )
                        });
                        Some((label.to_owned(), rect))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Seen { painted, labels }
    }

    fn header(app: &mut App, ctx: &egui::Context, chat: &Chat, events: Vec<egui::Event>) -> Seen {
        let chat = chat.clone();
        frame(app, ctx, events, move |app, ui| {
            assert!(show(app, ui, &chat), "the linked view must own this chat");
        })
    }

    /// The header after the pointer rests on the control labelled `label`.
    fn hovered_header(app: &mut App, ctx: &egui::Context, chat: &Chat, label: &str) -> Seen {
        let target = header(app, ctx, chat, Vec::new()).rect_of(label).center();
        header(app, ctx, chat, vec![egui::Event::PointerMoved(target)]);
        // The first pass opens the tooltip; the next lays it out.
        header(app, ctx, chat, Vec::new())
    }

    #[test]
    fn the_header_counts_linked_chats_with_a_plural_and_no_local_only() {
        for count in [2, 3, 4] {
            let (_directory, mut app, ctx, chat) = app_with(count, Locale::English);
            let seen = header(&mut app, &ctx, &chat, Vec::new());
            let expected = format!("{count} linked chats");
            assert!(
                seen.all().any(|text| text == expected),
                "subtitle {expected:?} missing: {:?}",
                seen.painted
            );
            for text in seen.all() {
                assert!(
                    !text.to_lowercase().contains("local only"),
                    "{text:?} leaks how the link is stored"
                );
            }
        }
    }

    #[test]
    fn the_header_subtitle_is_one_ngettext_plural_with_a_singular_form() {
        let source = include_str!("merged.rs");
        let product: String = source
            .split("#[cfg(test)]")
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        assert!(
            !product.contains(concat!("format!(\"{}", "linkedchats")),
            "the subtitle is still a bare format!"
        );
        let plural = concat!("\"{}", "linkedchat\",\"{}", "linkedchats\"");
        let at = product
            .find(plural)
            .expect("the subtitle's singular and plural msgids");
        assert!(
            product[..at].ends_with("ngettext(app.locale,"),
            "the subtitle must go through ngettext with the app's locale"
        );
        // The same msgids as Contact info's sub line, so both read alike.
        let one = crate::i18n::ngettext(Locale::English, "{} linked chat", "{} linked chats", 1);
        assert_eq!(one.replace("{}", "1"), "1 linked chat");
    }

    #[test]
    fn header_buttons_use_short_translated_labels_without_internals() {
        let (_directory, mut app, ctx, chat) = app_with(2, Locale::German);
        let seen = header(&mut app, &ctx, &chat, Vec::new());
        // The same label and catalog entry as a plain chat's search button.
        let search = crate::i18n::gettext(Locale::German, "Search messages");
        assert_ne!(search, "Search messages", "German has this entry");
        assert!(
            seen.labels.iter().any(|(label, _)| *label == search),
            "search button not translated: {:?}",
            seen.labels
        );
        let (_directory, mut app, ctx, chat) = app_with(2, Locale::English);
        let seen = header(&mut app, &ctx, &chat, Vec::new());
        assert!(
            seen.labels
                .iter()
                .any(|(label, _)| label == "Load older messages"),
            "{:?}",
            seen.labels
        );
        for text in seen.all() {
            assert!(!text.contains("Beeper"), "{text:?} names a transport");
        }
    }

    #[test]
    fn a_history_error_names_the_network_and_nothing_internal() {
        let (_directory, mut app, ctx, chat) = app_with(2, Locale::English);
        app.beeper_history_errors.insert(
            "ada-telegram".into(),
            "Search result not reached: an older-history cursor repeated.".into(),
        );
        let seen = header(&mut app, &ctx, &chat, Vec::new());
        assert!(
            seen.painted
                .iter()
                .any(|text| text == "Some Telegram messages could not be loaded."),
            "{:?}",
            seen.painted
        );
        for text in seen.all() {
            for internal in ["cursor", "timeline", "Beeper", "Search result"] {
                assert!(!text.contains(internal), "{text:?} mentions {internal:?}");
            }
        }
        let retry = seen.rect_of("Retry").center();
        let button = egui::PointerButton::Primary;
        let modifiers = egui::Modifiers::NONE;
        for pressed in [true, false] {
            let press = egui::Event::PointerButton {
                pos: retry,
                button,
                pressed,
                modifiers,
            };
            header(
                &mut app,
                &ctx,
                &chat,
                vec![egui::Event::PointerMoved(retry), press],
            );
        }
        assert!(app.beeper_history_errors.is_empty(), "Retry asks again");
    }

    #[test]
    fn the_load_older_tooltip_states_the_loaded_count_and_nothing_internal() {
        let (_directory, mut app, ctx, chat) = app_with(2, Locale::English);
        let seen = hovered_header(&mut app, &ctx, &chat, "Load older messages");
        assert!(
            seen.painted.iter().any(|text| text == "0 messages loaded"),
            "tooltip: {:?}",
            seen.painted
        );
        for text in &seen.painted {
            for internal in ["member", "pages independently", "remote history", "Beeper"] {
                assert!(!text.contains(internal), "{text:?} mentions {internal:?}");
            }
        }
    }

    #[test]
    fn contact_info_says_the_link_is_on_this_computer_only() {
        let (_directory, mut app, ctx, chat) = app_with(2, Locale::English);
        let draw = |chat: Chat| {
            move |app: &mut App, ui: &mut egui::Ui| {
                sidebar(app, ui, &chat);
            }
        };
        let info = frame(&mut app, &ctx, Vec::new(), draw(chat.clone()))
            .rect_of("About linked chats")
            .center();
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(info)],
            draw(chat.clone()),
        );
        let seen = frame(&mut app, &ctx, Vec::new(), draw(chat));
        assert!(
            seen.painted
                .iter()
                .any(|text| text.contains("These chats are linked on this computer only.")),
            "tooltip: {:?}",
            seen.painted
        );
    }
}

/// A linked chat's header carries the same view group as a plain chat's
/// (issue #643, sketch A): Info opens the sidebar and shows it open, More
/// holds the chat's actions, and both sit at the right end in one order.
#[cfg(test)]
mod linked_header_view_group_tests {
    use super::*;
    use egui::accesskit::{Role, Toggled};

    /// Two direct chats of one person, linked, the first one open, beside
    /// one plain direct chat of somebody else.
    fn app_with_plain() -> (tempfile::TempDir, App, egui::Context, Chat, Chat) {
        let linked: Vec<Chat> = ["WhatsApp", "Telegram"]
            .iter()
            .map(|network| {
                let account = network.to_lowercase();
                Chat {
                    kind: ChatKind::Direct,
                    backend_origin: Some("local".into()),
                    poll_capability: None,
                    backend_account: Some(account.clone()),
                    backend_network: Some((*network).into()),
                    ..Chat::new(format!("ada-{account}"), "Ada Lovelace".into())
                }
            })
            .collect();
        let plain = Chat {
            kind: ChatKind::Direct,
            backend_origin: Some("local".into()),
            poll_capability: None,
            backend_account: Some("signal".into()),
            backend_network: Some("Signal".into()),
            ..Chat::new("grace-signal".into(), "Grace Hopper".into())
        };
        let members: Vec<Member> = linked.iter().map(|c| Member::of(c).unwrap()).collect();
        let person = Person {
            name: "Ada Lovelace".into(),
            primary: members.first().cloned(),
            members,
            other_names: Vec::new(),
        };
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let open = linked[0].clone();
        app.chats = linked;
        app.chats.push(plain.clone());
        app.settings.beeper.people = vec![person];
        app.open_chat = Some(open.id.clone());
        let ctx = egui::Context::default();
        app.attach(&ctx);
        ctx.all_styles_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.animation_time = 0.0;
        });
        (directory, app, ctx, open, plain)
    }

    /// One accessible control of a frame.
    #[derive(Debug, Clone)]
    struct Node {
        label: String,
        rect: egui::Rect,
        button: bool,
        toggled: Option<bool>,
    }

    /// One frame of the open chat's conversation view, plain or linked,
    /// with every labelled accessible node it produced.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<Node> {
        ctx.enable_accesskit();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ui| crate::ui::conversation::show(app, ui),
        );
        output.textures_delta.clear();
        output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        let label = node.label().or_else(|| node.value())?.to_owned();
                        let rect = node.bounds().map_or(egui::Rect::NOTHING, |b| {
                            egui::Rect::from_min_max(
                                egui::pos2(b.x0 as f32, b.y0 as f32),
                                egui::pos2(b.x1 as f32, b.y1 as f32),
                            )
                        });
                        Some(Node {
                            label,
                            rect,
                            button: node.role() == Role::Button,
                            toggled: node.toggled().map(|t| t == Toggled::True),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Clicks the centre of `rect`, then runs the actions the click queued.
    /// Returns the actions, for the tests to check what was asked for.
    fn click(app: &mut App, ctx: &egui::Context, rect: egui::Rect) -> Vec<Action> {
        let at = rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
        frame(app, ctx, vec![button(true)]);
        frame(app, ctx, vec![button(false)]);
        let actions = std::mem::take(&mut app.actions);
        for action in actions.clone() {
            app.apply(action, ctx);
        }
        actions
    }

    /// The header's buttons, left to right: the controls in the header's
    /// band, above the first message.
    fn header_buttons(nodes: &[Node]) -> Vec<Node> {
        let mut buttons: Vec<Node> = nodes
            .iter()
            .filter(|node| node.button && node.rect.is_positive() && node.rect.bottom() < 80.0)
            .cloned()
            .collect();
        buttons.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        buttons
    }

    /// The Info button's label in a plain chat's header: Info and its chord.
    fn info_tip() -> String {
        match crate::ui::keys::hint("info-sidebar") {
            Some(chord) => format!("Info ({chord})"),
            None => "Info".to_owned(),
        }
    }

    fn find<'a>(nodes: &'a [Node], label: &str) -> Option<&'a Node> {
        nodes.iter().find(|node| node.label == label)
    }

    fn labels(nodes: &[Node]) -> Vec<&str> {
        nodes.iter().map(|node| node.label.as_str()).collect()
    }

    #[test]
    fn the_linked_header_info_button_opens_and_closes_the_sidebar_and_shows_it_open() {
        let (_directory, mut app, ctx, open, _plain) = app_with_plain();
        let tip = info_tip();
        let buttons = header_buttons(&frame(&mut app, &ctx, Vec::new()));
        let info = find(&buttons, &tip).cloned();
        assert!(
            info.is_some(),
            "the linked header has no {tip:?} button: {:?}",
            labels(&buttons)
        );
        let info = info.unwrap();
        assert_eq!(info.toggled, Some(false), "Info rests while closed");
        assert!(!app.info_visible());

        let actions = click(&mut app, &ctx, info.rect);
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::ToggleInfoSidebar)),
            "Info toggles the sidebar like a plain chat's: {actions:?}"
        );
        assert!(app.info_visible(), "Info opens the sidebar");
        assert_eq!(
            app.info.as_ref().map(|info| info.chat.as_str()),
            Some(open.id.as_str()),
            "the sidebar is the open chat's, which holds the linked chats"
        );
        let buttons = header_buttons(&frame(&mut app, &ctx, Vec::new()));
        let info = find(&buttons, &tip).cloned();
        assert_eq!(
            info.as_ref().and_then(|info| info.toggled),
            Some(true),
            "Info is marked active while the sidebar is open: {info:?}"
        );

        click(&mut app, &ctx, info.unwrap().rect);
        assert!(!app.info_visible(), "Info closes the sidebar again");
        let buttons = header_buttons(&frame(&mut app, &ctx, Vec::new()));
        assert_eq!(
            find(&buttons, &tip).and_then(|info| info.toggled),
            Some(false),
            "Info rests again once the sidebar is closed"
        );
    }

    #[test]
    fn the_linked_header_more_menu_holds_the_open_chats_actions() {
        let (_directory, mut app, ctx, open, _plain) = app_with_plain();
        let buttons = header_buttons(&frame(&mut app, &ctx, Vec::new()));
        let more = find(&buttons, "More").cloned();
        assert!(
            more.is_some(),
            "the linked header has no More button: {:?}",
            labels(&buttons)
        );
        let more = more.unwrap().rect;
        click(&mut app, &ctx, more);
        let menu = frame(&mut app, &ctx, Vec::new());
        let seen = labels(&menu);
        for item in ["Info", "Add to favorites", "Archive", "Mute", "Close chat"] {
            assert!(seen.contains(&item), "More lacks {item:?}: {seen:?}");
        }
        // The linked timeline has no message selection, and a Beeper chat
        // cannot be cleared (the chat list does not offer it either).
        for absent in ["Select messages", "Clear chat"] {
            assert!(
                !seen.contains(&absent),
                "More offers {absent:?}, which a linked chat cannot do: {seen:?}"
            );
        }
        let archive = find(&menu, "Archive").unwrap().rect;
        let actions = click(&mut app, &ctx, archive);
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::SetArchived(id, true) if *id == open.id)),
            "Archive archives the open chat: {actions:?}"
        );

        // The menu's Info item opens the sidebar, as the button does.
        click(&mut app, &ctx, more);
        let menu = frame(&mut app, &ctx, Vec::new());
        let info = menu
            .iter()
            .find(|node| node.label == "Info" && node.rect.top() > more.bottom())
            .map(|node| node.rect)
            .expect("More's Info item");
        let actions = click(&mut app, &ctx, info);
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::OpenInfo(id) if *id == open.id)),
            "More's Info opens the open chat's sidebar: {actions:?}"
        );
        assert!(app.info_visible());
    }

    #[test]
    fn both_headers_end_in_the_same_view_group_after_their_find_group() {
        let (_directory, mut app, ctx, _open, plain) = app_with_plain();
        let view = [info_tip(), "More".to_owned()];
        let mut ends = Vec::new();
        for linked in [true, false] {
            if !linked {
                app.open_chat = Some(plain.id.clone());
            }
            frame(&mut app, &ctx, Vec::new());
            let buttons: Vec<String> = header_buttons(&frame(&mut app, &ctx, Vec::new()))
                .into_iter()
                .map(|button| button.label)
                .collect();
            assert!(
                buttons.len() >= 3 && buttons[buttons.len() - 2..] == view,
                "linked {linked}: the header ends in {view:?}: {buttons:?}"
            );
            let before = &buttons[buttons.len() - 3];
            assert!(
                before.starts_with("Search messages") || before == "Load older messages",
                "linked {linked}: the find group sits just before the view group: {buttons:?}"
            );
            ends.push(buttons[buttons.len() - 2..].to_vec());
        }
        assert_eq!(ends[0], ends[1], "both headers order the view group alike");
    }

    #[test]
    fn the_linked_header_search_button_shows_the_search_open_and_closes_it() {
        let (_directory, mut app, ctx, _open, _plain) = app_with_plain();
        // Without a connection the macOS header has a banner of its own.
        app.link = crate::backend::LinkStatus::Connected;
        let search = |app: &mut App| {
            let buttons = header_buttons(&frame(app, &ctx, Vec::new()));
            let found = buttons
                .iter()
                .find(|node| node.label.starts_with("Search"))
                .cloned();
            found.unwrap_or_else(|| panic!("no Search button: {:?}", labels(&buttons)))
        };
        let button = search(&mut app);
        assert_eq!(button.toggled, Some(false));
        click(&mut app, &ctx, button.rect);
        assert!(app.chat_search_open);
        let button = search(&mut app);
        assert_eq!(
            button.toggled,
            Some(true),
            "it is lit while the search is open"
        );
        click(&mut app, &ctx, button.rect);
        assert!(!app.chat_search_open, "and a second click closes it");
    }
}
