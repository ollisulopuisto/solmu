//! Keyboard shortcuts.

use egui::{Key, Modifiers};

use crate::app::App;
use crate::model::{Action, Chat, Dialog, InfoView, Page, Scroll};

/// Whether Home, End and Ctrl+End scroll the open chat rather than move the
/// cursor of the focused text field (#456).
fn jump_keys_reach_chat(editing_text: bool, composer_focused: bool, composer_empty: bool) -> bool {
    !editing_text || (composer_focused && composer_empty)
}

/// The macOS menu accelerators for the scroll jumps bypass the key handler:
/// AppKit turns Command-Up/Down into a menu event before egui sees the key.
/// This re-applies the text-field rule to the menu route so the chord keeps
/// its caret meaning while the composer or another field holds text.
pub(crate) fn menu_scroll_reaches_chat(app: &App, ctx: &egui::Context) -> bool {
    jump_keys_reach_chat(
        ctx.text_edit_focused(),
        ctx.memory(|memory| memory.has_focus(egui::Id::new("composer-text"))),
        app.composer.is_empty(),
    )
}

/// Routes keyboard commands to actions, respecting overlays and text focus.
pub fn handle(app: &mut App, ctx: &egui::Context) {
    // Results own keyboard input, even after the new-message dialog closes.
    if let Some(queue) = app.audience_queue.as_mut().filter(|queue| queue.visible) {
        if !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            queue.visible = false;
        }
        return;
    }
    if super::send_later::keyboard(ctx) {
        return;
    }
    if app.batch_ui.reviewing_archive {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.batch_ui.reviewing_archive = false;
        }
        return;
    }
    if app.flat_group_ui.assigning.is_some() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.flat_group_ui.assigning = None;
        }
        return;
    }
    if app.pending_picture_preview.is_some() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.pending_picture_preview = None;
        }
        return;
    }
    if app.picture_edit.is_some() {
        editor_keys(app, ctx);
        return;
    }
    if app.image_preview.is_some() {
        video_keys(app, ctx);
        preview_keys(app, ctx);
        return;
    }
    if app.sticker_view.is_some() {
        sticker_view_keys(app, ctx);
        return;
    }
    if message_shortcuts_allowed(app, ctx)
        && !super::message_key_menu::is_open(ctx)
        && super::conversation::has_reply_highlight(app, ctx)
        && take_exact(ctx, Modifiers::COMMAND, Key::R)
    {
        super::conversation::reply_to_highlight(app, ctx);
        return;
    }
    if super::conversation::reaction_bar_keyboard(app, ctx) {
        return;
    }
    if super::message_labels::keyboard(app, ctx) {
        return;
    }
    if super::message_key_menu::keyboard(app, ctx) {
        return;
    }
    // An open context menu owns its explicit target and consumes its own
    // exact chords. Global shortcuts must not act on the background chat.
    if egui::Popup::is_any_open(ctx) {
        return;
    }
    // The draft shelf is above the transcript, so Escape closes it before
    // the ordinary chat/reply escape path. Higher overlays and menus won above.
    if app.chat_view()
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && let Some(chat) = app.open_chat.clone()
        && app.draft_states.get(&chat).is_some_and(|s| s.shelf_open)
        && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        app.draft_states.get_mut(&chat).unwrap().shelf_open = false;
        return;
    }
    if app.page == Page::Chats
        && app.dialog.is_none()
        && !app.show_update
        && app.editing.is_none()
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && app.pending.is_empty()
        && (!ctx.text_edit_focused() || ctx.memory(|m| m.has_focus(egui::Id::new("composer-text"))))
        && app.composer_holds_draft()
        && let Some(chat) = app.open_chat.clone()
        && take_exact(ctx, COMMAND_SHIFT, Key::S)
    {
        let current = app.composer.clone();
        let loaded = app.draft_shelves_loaded;
        let state = app.draft_states.entry(chat).or_default();
        state.loaded |= loaded;
        state.recovery_fraction(std::time::Instant::now());
        if state.shelf_open && state.auto_draft().is_some() {
            state.pin_auto();
        } else if !current.trim().is_empty() {
            state.keep_text(&current, true);
        } else {
            state.pin_auto();
        }
        return;
    }
    if app.page == Page::Chats
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && app.image_preview.is_none()
        && !egui::Popup::is_any_open(ctx)
    {
        let networks = app.beeper_browse_networks();
        if !networks.is_empty() {
            let shortcut = ctx.input_mut(|input| {
                let keys = [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                    Key::Num0,
                ];
                let mut found = None;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    {
                        let mode = if modifiers.matches_exact(Modifiers::COMMAND) {
                            Some(0)
                        } else if (cfg!(target_os = "macos")
                            && modifiers.command
                            && modifiers.ctrl
                            && !modifiers.alt
                            && !modifiers.shift)
                            || (!cfg!(target_os = "macos")
                                && modifiers.matches_exact(Modifiers::COMMAND | Modifiers::SHIFT))
                        {
                            Some(2)
                        } else {
                            None
                        };
                        if let Some(mode) = mode
                            && let Some(index) = keys.iter().position(|candidate| candidate == key)
                        {
                            // Ctrl+Shift+1 is the documented Chats destination
                            // off macOS, not the hidden visible-row shortcut.
                            if !cfg!(target_os = "macos") && mode == 2 && index == 0 {
                                return true;
                            }
                            found = Some((mode, index));
                            return false;
                        }
                    }
                    true
                });
                found
            });
            if let Some((mode, index)) = shortcut {
                match mode {
                    // Command+digit belongs to the favorites bar, as it does
                    // without networks; the bar order is the shared helper's.
                    0 => {
                        if let Some(chat) = super::chats::favorite_bar_chats(app).get(index) {
                            app.actions.push(Action::OpenChat(chat.id.clone()));
                        }
                    }
                    2 => {
                        let ids: Vec<_> = app
                            .visible_chats()
                            .into_iter()
                            .map(|chat| chat.id.clone())
                            .collect();
                        if let Some(id) = ids.get(index) {
                            app.actions.push(Action::OpenChat(id.clone()));
                        }
                    }
                    _ => {}
                }
                return;
            }
        }
    }
    let editing_text = ctx.text_edit_focused();
    let find = find_action(app);
    let archive = archive_action(app);
    let next_account = account_switch_action(app, true);
    let prev_account = account_switch_action(app, false);
    let composer_focused = ctx.memory(|memory| memory.has_focus(egui::Id::new("composer-text")));
    // Home/End (and Ctrl+End) move the text cursor in a field with text in
    // it, as in any editor; they scroll the chat only from an empty composer
    // or with no field focused.
    let jump_allowed =
        jump_keys_reach_chat(editing_text, composer_focused, app.composer.is_empty());
    let menu_open = egui::Popup::is_any_open(ctx);
    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        // Shifted digits report symbols on Finnish and other layouts;
        // focus uses the physical digit, with exactly Command-Shift.
        #[cfg(target_os = "macos")]
        if app.dialog.is_none()
            && !app.show_update
            && app.picker.is_none()
            && app.reaction_target.is_none()
            && app.recording.is_none()
            && take_message_focus(input)
        {
            actions.push(Action::FocusMessages);
        }
        // Cmd+Shift+G folds every group heading (unfolds when all are
        // folded). Consumed before plain Cmd+G below: consume_key also
        // matches an event carrying extra modifiers, so the layout toggle
        // would swallow the chord. In a flat list the chord is reserved and
        // does nothing. The list pass owns the sections, so this only queues.
        if input.consume_key(COMMAND_SHIFT, Key::G)
            && app.grouped_list_showing()
            && app.dialog.is_none()
            && !app.show_update
            && app.picker.is_none()
            && app.reaction_target.is_none()
            && !menu_open
        {
            actions.push(Action::ToggleFoldAllGroups);
        }
        let mut key = |modifiers: Modifiers, key: Key, action: Action| {
            if input.consume_key(modifiers, key) {
                actions.push(action);
            }
        };
        // Checked first: a plain Ctrl+F binding also matches Ctrl+Shift+F.
        let (modifiers, key_code) = SEARCH_CHATS.keys[0];
        key(modifiers, key_code, Action::FocusSearch);
        key(
            Modifiers::COMMAND | Modifiers::ALT,
            Key::F,
            Action::FindEverywhere,
        );
        let (modifiers, key_code) = FIND.keys[0];
        key(modifiers, key_code, find);
        // App lock lives on the Option variant, when a PIN is set.
        if app.settings.app_lock_hash.is_some() {
            key(
                Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
                Key::L,
                Action::LockApp,
            );
        }
        let (modifiers, key_code) = JUMP_TO_CHAT.keys[0];
        key(modifiers, key_code, Action::ShowDialog(Dialog::JumpToChat));
        let (modifiers, key_code) = PALETTE.keys[0];
        key(modifiers, key_code, Action::ShowDialog(Dialog::Palette));
        let (modifiers, key_code) = INFO_SIDEBAR.keys[0];
        key(modifiers, key_code, Action::ToggleInfoSidebar);
        if let Some(next_account) = next_account {
            let (modifiers, key_code) = NEXT_ACCOUNT.keys[0];
            key(modifiers, key_code, next_account);
        }
        if let Some(prev_account) = prev_account {
            let (modifiers, key_code) = NEXT_ACCOUNT.keys[1];
            key(modifiers, key_code, prev_account);
        }
        if app.is_linked() {
            let (modifiers, key_code) = NEW_CHAT.keys[0];
            key(modifiers, key_code, Action::ShowDialog(Dialog::NewChat));
        }
        if !editing_text {
            let (modifiers, key_code) = SHORTCUTS_DIALOG.keys[0];
            key(modifiers, key_code, Action::ShowDialog(Dialog::Shortcuts));
        }
        if let Some(archive) = archive {
            let (modifiers, key_code) = ARCHIVE.keys[0];
            key(modifiers, key_code, archive);
        }
        // Cmd+Shift+B opens Bookmarks (the Saved list) and closes it again. It is
        // consumed before plain Cmd+B: consume_key also matches extra modifiers,
        // so the sidebar toggle would otherwise swallow it.
        let (modifiers, key_code) = BOOKMARKS.keys[0];
        key(modifiers, key_code, Action::ToggleSaved);
        let (modifiers, key_code) = SIDEBAR.keys[0];
        key(modifiers, key_code, Action::ToggleSidebar);
        // Cmd+D steps the chat list through Recent, Unread and Needs me.
        let (modifiers, key_code) = LIST_MODE.keys[0];
        key(
            modifiers,
            key_code,
            Action::SetListMode(app.list_mode.next()),
        );
        // Cmd+G switches the list between group sections and one flat list.
        let (modifiers, key_code) = LIST_LAYOUT.keys[0];
        key(modifiers, key_code, Action::ToggleListLayout);
        let (modifiers, key_code) = SETTINGS.keys[0];
        key(modifiers, key_code, Action::ToggleSettings);
        let (modifiers, key_code) = QUIT.keys[0];
        key(modifiers, key_code, Action::Quit);
        let (modifiers, key_code) = CLOSE_WINDOW.keys[0];
        key(modifiers, key_code, Action::CloseWindow);
        // Cmd+W owns CloseWindow everywhere; plain Ctrl+W closes the active
        // chat only where it is not the same physical shortcut.
        if cfg!(target_os = "macos") {
            let (modifiers, key_code) = CLOSE_CHAT.keys[0];
            key(modifiers, key_code, Action::CloseChat);
        }
        let (modifiers, key_code) = SHORTCUTS_DIALOG.keys[1];
        key(modifiers, key_code, Action::ShowDialog(Dialog::Shortcuts));
        if jump_allowed {
            // Cmd+Down and the Cmd+End alias both reach the newest message;
            // Cmd+Up mirrors Home to the oldest loaded one.
            for &(modifiers, key_code) in SCROLL_BOTTOM.keys {
                key(modifiers, key_code, Action::ScrollToBottom);
            }
            let (modifiers, key_code) = SCROLL_TOP.keys[0];
            key(modifiers, key_code, Action::ScrollPage(Scroll::Top));
        }
        // The rail's Chats, by the digit's place on the keyboard: with
        // Shift held, layouts report the digit as its symbol.
        // Ctrl+1..0 without Shift open favorites by their place in the bar.
        if app.is_linked()
            && let Some(1) = take_destination(input)
        {
            actions.extend(super::rail::Destination::Chats.actions(app));
        }
    });
    // Exact modifiers keep the linked search variant and app-lock binding
    // separate. Linked Cmd-R is handled before its composer in merged::show.
    if message_shortcuts_allowed(app, ctx) {
        for (binding, templates) in [(&MESSAGE_REACT_MENU, false), (&MESSAGE_TEMPLATE_MENU, true)] {
            let (modifiers, key) = binding.keys[0];
            if take_exact(ctx, modifiers, key) {
                if templates {
                    super::message_key_menu::open(app, ctx, true);
                } else {
                    super::message_key_menu::react(app, ctx);
                }
            }
        }
        let (modifiers, key) = MESSAGE_LABELS.keys[0];
        if take_exact(ctx, modifiers, key) {
            super::message_labels::open(app, ctx);
        }
        let ordinary_reply = latest_incoming_action(app, ctx);
        if let Some(ordinary_reply) = ordinary_reply
            && take_exact(ctx, Modifiers::COMMAND, Key::R)
        {
            if app.selection.is_some() {
                actions.push(Action::CancelSelection);
            }
            actions.push(ordinary_reply);
        }
        if take_exact(ctx, Modifiers::COMMAND, Key::L)
            && let Some(forward) = forward_action(app)
        {
            actions.push(forward);
        }
    }
    drop_shortcut_text(ctx);
    // Escape cancels the topmost state. Menus handle Escape themselves.
    let search_focused = ctx.memory(|memory| memory.has_focus(egui::Id::new("chat-search")));
    if app.chat_view()
        && app.selection.as_ref().is_some_and(|(chat, selected)| {
            app.open_chat.as_ref() == Some(chat) && !selected.is_empty()
        })
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && !app.chat_search_calendar
        && !menu_open
        // The selection bar replaces the composer. Its previous frame's
        // focus must not swallow Copy before egui drops that hidden field.
        && (!editing_text || composer_focused)
        && ctx.input(|input| input.events.iter().any(is_copy_event))
        && let Some(text) = super::conversation::selected_text(app)
    {
        // Native clipboard commands arrive as Event::Copy, including Copy
        // from the macOS menu. Consume only when we have text to export;
        // otherwise leave Copy available to egui's text-selection hook.
        ctx.input_mut(|input| {
            input.events.retain(|event| !is_copy_event(event));
        });
        actions.push(Action::CopyText(text));
    }
    // The focused message list takes the arrows, Home, End and the page keys
    // to move its current message, ahead of the scrolling below.
    if app.chat_view()
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && !menu_open
        && let Some(chat) = app.open_chat.clone()
        && ctx.memory(|memory| memory.has_focus(crate::ui::conversation::messages_list_id(&chat)))
        && let Some(step) =
            crate::ui::list_nav::take_step(ctx, || app.message_page_rows(ctx, &chat))
    {
        actions.push(Action::MessageCursor(step));
    }
    // Option+Tab (and Shift) cycles the sidebar's group headings; the list
    // pass owns the section order. On macOS the combination has no system
    // meaning, unlike Command+Tab. A focused text field keeps it: the jump
    // focuses a heading, which would steal the field's typing focus. The
    // grouped list must be on screen: queued in a heading-free view (search
    // results, starred, saved, locked, archived), the jump would sit pending
    // and fire when the grouped list returns.
    if app.grouped_list_showing()
        && !editing_text
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && !menu_open
    {
        ctx.input_mut(|input| {
            // Shift with Alt is consumed first: consume_key also matches an
            // event carrying extra modifiers, so plain Alt would take it.
            if input.consume_key(ALT_SHIFT, Key::Tab) {
                app.flat_group_ui.jump = Some(false);
            }
            if input.consume_key(Modifiers::ALT, Key::Tab) {
                app.flat_group_ui.jump = Some(true);
            }
        });
    }
    // PgUp/PgDn/Home/End scroll the open chat. PgUp/PgDn also work while the
    // composer has focus, since egui's TextEdit does not handle them itself;
    // Home/End keep moving the text cursor in a non-empty field, as ↑ keeps
    // its normal meaning outside an empty composer.
    if app.chat_view()
        && app.open_chat.is_some()
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && !menu_open
    {
        ctx.input_mut(|input| {
            if take_plain(input, Key::PageUp) {
                actions.push(Action::ScrollPage(Scroll::PageUp));
            }
            if take_plain(input, Key::PageDown) {
                actions.push(Action::ScrollPage(Scroll::PageDown));
            }
            if jump_allowed {
                if take_plain(input, Key::Home) {
                    actions.push(Action::ScrollPage(Scroll::Top));
                }
                if take_plain(input, Key::End) {
                    actions.push(Action::ScrollPage(Scroll::Bottom));
                }
            }
        });
    }
    let escape = (!menu_open || app.reaction_target.is_some())
        // The ghost-group dialog closes itself on Escape.
        && app.ghost_ui.compose.is_none()
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if escape {
        if app.show_update {
            actions.push(Action::CloseUpdate);
        } else if app.dialog.is_some() {
            actions.push(Action::CloseDialog);
        } else if app.recording.is_some() {
            actions.push(Action::CancelRecording);
        } else if app.picker.is_some() || app.reaction_target.is_some() {
            actions.push(Action::ClosePicker);
        } else if app.selection.is_some() {
            // Taken here, the key never reaches the selection bar, and
            // would otherwise fall through to closing the chat.
            actions.push(Action::CancelSelection);
        } else if app.show_starred {
            actions.push(Action::ToggleStarred);
        } else if app.show_saved {
            actions.push(Action::ToggleSaved);
        } else if app.chat_search_visible() && app.chat_search_calendar {
            // The day filter first, then the pane it hangs from.
            app.chat_search_calendar = false;
        } else if app.chat_search_visible() && !composer_focused {
            actions.push(Action::CloseChatSearch);
        } else if app.emoji_start.is_some() {
            actions.push(Action::CloseEmojiSuggestions);
        } else if app.mention_start.is_some() {
            actions.push(Action::CloseMentions);
        } else if !app.pending.is_empty() {
            actions.push(Action::ClearPending);
        } else if app.editing.is_some() {
            actions.push(Action::CancelEdit);
        } else if app.reply_to.is_some() {
            actions.push(Action::CancelReply);
        } else if app.info_visible() && app.group_name_edit.is_some() {
            // Cancels the group rename and keeps the panel open.
            actions.push(Action::CloseGroupName);
        } else if app.info_visible() && app.contact_edit.is_some() {
            actions.push(Action::CloseContactEdit);
        } else if app.info_visible() {
            // After what the composer was in the middle of: the media view
            // goes back to the overview, and the overview closes the panel.
            let media = matches!(
                app.info.as_ref().map(|info| info.view),
                Some(InfoView::Media(_))
            );
            actions.push(if media {
                Action::ShowInfo(InfoView::Overview)
            } else {
                Action::CloseInfo
            });
        } else if super::reply_threads::owns(app, ctx) {
            super::reply_threads::close(ctx);
        } else if app.page == Page::Wallpaper {
            actions.push(Action::Open(Page::Settings));
        } else if app.page == Page::Settings && !app.settings_search.is_empty() {
            actions.push(Action::SearchSettings(String::new()));
        } else if app.page == Page::Settings {
            actions.push(Action::Open(Page::Chats));
        } else if search_focused || !app.search.is_empty() {
            if !app.search.is_empty() {
                actions.push(Action::Search(String::new()));
            }
            if app.open_chat.is_some() {
                actions.push(Action::FocusComposer);
            }
        } else if app.chat_search_visible() {
            actions.push(Action::CloseChatSearch);
        } else if app.open_chat.is_some() {
            actions.push(Action::CloseChat);
        } else if app.locked_folder {
            actions.push(Action::CloseLockedFolder);
        }
    }
    if escape {
        keep_focus_on_escape(app, ctx);
    }
    // Enter sends a recording because the text field is hidden.
    if app.recording.is_some()
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
    {
        actions.push(Action::SendRecording);
    }
    // Alt+Up/Down switches chats without leaving the composer, and so do
    // Ctrl+Shift+[ and Ctrl+Shift+], WhatsApp's own keys, and Control+Tab
    // with Shift for back, the tab cycling of Safari and Terminal. With
    // Shift held, US-style layouts report the brackets as braces, so both
    // spellings count; a layout with another character on the shifted key
    // has Alt.
    let step = ctx.input_mut(|input| {
        let brackets = Modifiers::COMMAND | Modifiers::SHIFT;
        let tab = take_control_tab(input);
        let mut pressed = |modifiers: Modifiers, keys: &[Key]| {
            keys.iter().any(|key| input.consume_key(modifiers, *key))
        };
        if tab == Some(1)
            || pressed(Modifiers::ALT, &[Key::ArrowDown])
            || pressed(brackets, &[Key::CloseBracket, Key::CloseCurlyBracket])
        {
            1
        } else if tab == Some(-1)
            || pressed(Modifiers::ALT, &[Key::ArrowUp])
            || pressed(brackets, &[Key::OpenBracket, Key::OpenCurlyBracket])
        {
            -1
        } else {
            0
        }
    });
    // Numbered shortcuts: Command+1..0 opens the favorites bar's nth
    // chat, Command+Option+1..9 picks the sidebar's nth filter (9 toggles
    // Unreplied), and Option+1..0 picks a network. Command and
    // Command+Option digits are free even mid-typing; Option+digit types
    // characters some layouts need, so it yields to a focused text field.
    let (number, network_number, filter_number) = if app.page == Page::Chats
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && !menu_open
    {
        let network = (!editing_text)
            .then(|| ctx.input_mut(take_network_number))
            .flatten();
        (
            ctx.input_mut(take_chat_number),
            network,
            ctx.input_mut(take_filter_number),
        )
    } else {
        (None, None, None)
    };
    if let Some(index) = network_number {
        let networks = app.beeper_browse_networks();
        if let Some(network) = networks.get(index) {
            app.select_beeper_scope(Some(network.clone()), None);
        }
    }
    match filter_number {
        // The ninth slot is the layered Unreplied toggle, as on the rail.
        Some(8) => {
            app.beeper_unreplied = !app.beeper_unreplied;
        }
        Some(index) => {
            if let Some(filter) = crate::model::ChatFilter::EVERY.get(index) {
                actions.push(Action::SetChatFilter(*filter));
            }
        }
        None => {}
    }
    // Queue the keep that holds a chat in a filtered list. Recent's
    // grouped sections keep a row only when its destination is unread now;
    // a read row in a quiet section keeps nothing, so the section stays
    // full. The Unread queue filter and the non-Recent modes list unread
    // rows throughout, so every destination is kept, as before.
    fn push_keep_unread(app: &App, id: &str, actions: &mut Vec<Action>) {
        let keep = app.chat_filter == crate::model::ChatFilter::Unread
            || app.list_mode != crate::model::ListMode::Recent
            || app.chat(id).is_some_and(|chat| {
                let preview = app.beeper_person_preview(chat);
                preview.looks_unread() && !preview.muted(crate::util::now())
            });
        if keep {
            actions.push(Action::KeepUnread(id.into()));
        }
    }
    if step != 0 || number.is_some() {
        // Switching chats from the keyboard is keyboard navigation, as Tab
        // is: a chat without a message field then hands its focus to the
        // message list rather than to nothing.
        ctx.data_mut(|data| data.insert_temp(crate::theme::keyboard_focus_id(), true));
        if let Some(index) = number
            && let Some(next) = super::chats::favorite_bar_chats(app)
                .get(index)
                .map(|chat| chat.id.clone())
        {
            app.search_selected = None;
            // Opening a chat must not shift a filtered list underfoot.
            if app.search.trim().is_empty() && !app.show_archived {
                push_keep_unread(app, &next, &mut actions);
            }
            app.scroll_chat_into_view = Some(next.clone());
            actions.push(Action::OpenChat(next));
        }
        if step != 0 {
            let visible = super::flat_groups::navigation_chats(app);
            if !visible.is_empty() {
                let current = app
                    .open_chat
                    .as_ref()
                    .and_then(|open| visible.iter().position(|chat| chat.id == *open));
                let next = match current {
                    Some(index) => (index as i64 + step).rem_euclid(visible.len() as i64) as usize,
                    None => 0,
                };
                if let Some(next) = visible.get(next).map(|chat| chat.id.clone()) {
                    // Stepping through a filtered list must not shift it underfoot.
                    if app.search.trim().is_empty() && !app.show_archived {
                        push_keep_unread(app, &next, &mut actions);
                    }
                    app.scroll_chat_into_view = Some(next.clone());
                    actions.push(Action::OpenChat(next));
                }
            }
        }
    }
    // Arrow Up in an empty, focused composer edits the user's most recent
    // message, as WhatsApp does; Ctrl+E does the same wherever the focus
    // is. The key keeps its normal meaning everywhere else: it navigates
    // open overlays and moves the cursor in a non-empty field.
    let can_edit_latest = app.chat_view()
        && app.open_chat.is_some()
        && app
            .open_chat
            .as_deref()
            .and_then(|id| app.chat(id))
            .is_some_and(Chat::can_send)
        && app.composer.is_empty()
        && app.pending.is_empty()
        && app.editing.is_none()
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.dialog.is_none()
        && !app.show_update
        && app.recording.is_none()
        && !menu_open;
    let edit_previous = can_edit_latest
        && ((composer_focused && ctx.input_mut(|input| take_plain(input, Key::ArrowUp)))
            || take_exact(ctx, Modifiers::COMMAND, Key::E));
    if edit_previous {
        // A linked chat edits the newest own message of any of its chats,
        // in that chat.
        if let Some((chat, id)) = super::merged::latest_own_editable(app) {
            actions.push(Action::EditIn { chat, id });
        } else if let Some(id) = app.previous_own_editable() {
            actions.push(Action::Edit(id));
        }
    }
    app.actions.extend(actions);
}

/// Recognizes native Copy and plain Command/Ctrl+C presses.
fn is_copy_event(event: &egui::Event) -> bool {
    matches!(event, egui::Event::Copy)
        || matches!(event, egui::Event::Key {
            key: Key::C, pressed: true, modifiers, ..
        } if (modifiers.command || modifiers.ctrl)
            && !modifiers.alt && !modifiers.shift)
}

/// The digit of a press with Option/Alt held, which types a symbol on most
/// layouts. A symbol with a key name of its own, such as the `|` of Option+7
/// on a Finnish Mac, hides the digit, so it is read from the key's place.
pub(crate) fn digit_key(key: Key, physical_key: Option<Key>) -> Key {
    let digit = |key: Key| key.name().parse::<u8>().is_ok();
    physical_key
        .filter(|physical| !digit(key) && digit(*physical))
        .unwrap_or(key)
}

/// Takes an exact Command/Ctrl+1..0 press, leaving modified number keys alone.
fn take_chat_number(input: &mut egui::InputState) -> Option<usize> {
    let keys = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
        Key::Num0,
    ];
    let mut number = None;
    input.events.retain(|event| {
        if number.is_none()
            && let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            && modifiers.matches_exact(Modifiers::COMMAND)
            && let Some(index) = keys.iter().position(|candidate| candidate == key)
        {
            number = Some(index);
            return false;
        }
        true
    });
    number
}

/// Takes an exact Command+Option+1..9 press, the sidebar filter's place,
/// leaving modified number keys alone.
fn take_filter_number(input: &mut egui::InputState) -> Option<usize> {
    let keys = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    let mut number = None;
    input.events.retain(|event| {
        if number.is_none()
            && let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            && modifiers.matches_exact(Modifiers::COMMAND | Modifiers::ALT)
            && let Some(index) = keys
                .iter()
                .position(|candidate| *candidate == digit_key(*key, *physical_key))
        {
            number = Some(index);
            return false;
        }
        true
    });
    number
}

/// Takes an exact Alt/Option+1..0 press, the network's place in the rail,
/// leaving modified number keys alone.
fn take_network_number(input: &mut egui::InputState) -> Option<usize> {
    let keys = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
        Key::Num0,
    ];
    let mut number = None;
    input.events.retain(|event| {
        if number.is_none()
            && let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            && modifiers.matches_exact(Modifiers::ALT)
            && let Some(index) = keys
                .iter()
                .position(|candidate| *candidate == digit_key(*key, *physical_key))
        {
            number = Some(index);
            return false;
        }
        true
    });
    number
}

/// Takes Ctrl+Shift+1 (Cmd on macOS), the rail's Chats. It goes by the
/// key's place on the keyboard: with Shift held, each layout reports the
/// digit as a symbol of its own.
fn take_destination(input: &mut egui::InputState) -> Option<u8> {
    let (wanted_modifiers, wanted_key) = RAIL_CHATS.keys[0];
    let mut destination = None;
    input.events.retain(|event| {
        if destination.is_none()
            && let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            && modifiers.matches_exact(wanted_modifiers)
        {
            destination = match physical_key.unwrap_or(*key) {
                found if found == wanted_key => Some(1),
                _ => None,
            };
            return destination.is_none();
        }
        true
    });
    destination
}

/// Removes this frame's first plain (unmodified) press of `key`, if any, and
/// reports whether one was found. `consume_key` is unsuitable here: it also
/// matches the key with Shift or Alt held, and a plain binding must leave
/// those combinations, such as Shift+Home for text selection, alone.
pub(crate) fn take_plain(input: &mut egui::InputState, key: Key) -> bool {
    let mut taken = false;
    input.events.retain(|event| {
        if taken {
            return true;
        }
        let matches = matches!(
            event,
            egui::Event::Key {
                key: found,
                pressed: true,
                modifiers,
                ..
            } if *found == key && *modifiers == Modifiers::NONE
        );
        taken |= matches;
        !matches
    });
    taken
}

/// Removes this frame's first Control+Tab press and reports the step it
/// asks for: forward, or back with Shift. This is the physical Control key
/// on every platform, as in Safari's and Terminal's tab cycling: macOS
/// keeps Command+Tab for its own switcher, and `consume_key` would read
/// Command as Control, so the match is by hand.
fn take_control_tab(input: &mut egui::InputState) -> Option<i32> {
    let mut step = None;
    input.events.retain(|event| {
        if step.is_some() {
            return true;
        }
        if let egui::Event::Key {
            key: Key::Tab,
            pressed: true,
            modifiers,
            ..
        } = event
            && modifiers.ctrl
            && !modifiers.command
            && !modifiers.mac_cmd
            && !modifiers.alt
        {
            step = Some(if modifiers.shift { -1 } else { 1 });
            return false;
        }
        true
    });
    step
}

/// Handles keys while the image preview is open. No chat shortcut runs, and
/// typing and clipboard input are swallowed; Left/Right browse photos and videos, while
/// Tab, Enter, Space and Up/Down stay for the preview's own controls.
fn preview_keys(app: &mut App, ctx: &egui::Context) {
    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Escape) {
            actions.push(Action::CloseImagePreview);
        }
        let copy_shortcut = input.consume_key(Modifiers::COMMAND, Key::C)
            || input.consume_key(Modifiers::CTRL, Key::C);
        // The header leaves the copy action out while a clip is on screen, so
        // the shortcut does the same: copying a clip would decode a video as an
        // image and fail.
        if copy_shortcut
            && let Some(preview) = &app.image_preview
            && let Some(path) = preview.path()
            && !preview.shows_video(&app.viewer_media)
        {
            actions.push(Action::CopyImage(path.to_owned()));
        }
        let mut event_actions = Vec::new();
        for event in &input.events {
            if let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                ..
            } = event
            {
                event_actions.extend(crate::image_preview::preview_action(*key, *modifiers));
            }
        }
        // A clip has no zoom, as its header has no zoom controls.
        let clip = app
            .image_preview
            .as_ref()
            .is_some_and(|preview| preview.shows_video(&app.viewer_media));
        if clip {
            event_actions.retain(|action| {
                !matches!(
                    action,
                    Action::ZoomImageIn
                        | Action::ZoomImageOut
                        | Action::FitImage
                        | Action::ImageActualSize
                )
            });
        }
        actions.extend(event_actions);
        input
            .events
            .retain(|event| !crate::image_preview::consumes_key(event));
    });
    app.actions.extend(actions);
}

/// Keeps keyboard focus where it was on an Escape in the window itself,
/// anywhere in the app, after keyboard navigation or with a screen reader
/// attached; a dialog or the update notice keep their own handling of it.
/// egui lets go of focus on a plain Escape at the start of the pass, before
/// anything is drawn, unless the focused widget claims the key, and a screen
/// reader then hears focus fall to the window. Given back in this pass,
/// which draws the widget again, focus stays on it while Escape still does
/// what `handle` gives it to do: it closes or clears the topmost thing, up
/// to the open chat itself. When that takes the focused widget away, as
/// closing the chat does, focus goes with it once the widget is no longer
/// drawn, as before; with nothing to close, focus stays where it was.
fn keep_focus_on_escape(app: &App, ctx: &egui::Context) {
    if app.dialog.is_some() || app.show_update || ctx.memory(|memory| memory.focused().is_some()) {
        return;
    }
    // Only for the keyboard: a pointer user who clicked into a field sees
    // it let go on Escape, as egui does.
    if escape_keeps_focus(ctx)
        && let Some(id) = focus_before_escape(ctx)
    {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

/// The widget that had focus when this pass began, among those the last
/// pass drew.
fn focus_before_escape(ctx: &egui::Context) -> Option<egui::Id> {
    let drawn: Vec<egui::Id> = ctx.viewport(|viewport| {
        viewport
            .prev_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets.iter().map(|widget| widget.id))
            .collect()
    });
    ctx.memory(|memory| {
        drawn
            .into_iter()
            .find(|id| memory.had_focus_last_frame(*id))
    })
}

/// Whether Escape keeps focus where it was: after keyboard navigation, or
/// with a screen reader attached, which always hears where focus goes.
fn escape_keeps_focus(ctx: &egui::Context) -> bool {
    let keyboard = ctx.data(|data| {
        data.get_temp::<bool>(crate::theme::keyboard_focus_id())
            .unwrap_or(false)
    });
    // A node builder exists only while AccessKit is on.
    let screen_reader = ctx
        .accesskit_node_builder(egui::accesskit_root_id(), |_| ())
        .is_some();
    keyboard || screen_reader
}

/// Drops the text of a digit shortcut taken this frame: a digit with Alt,
/// or with Control on macOS, such as Alt+2. Windows delivers Alt+2 as the
/// key and as the text "2": with the key taken by its shortcut, the text
/// would still reach a focused field and be typed there. Control with a
/// digit types nothing.
fn drop_shortcut_text(ctx: &egui::Context) {
    let held = |modifiers: &Modifiers| {
        if cfg!(target_os = "macos") {
            modifiers.ctrl
        } else {
            modifiers.alt
        }
    };
    ctx.input_mut(|input| {
        // Taken: in this frame's input, but no longer among its events.
        let taken: Vec<&str> = input
            .raw
            .events
            .iter()
            .filter(|event| !input.events.contains(event))
            .filter_map(|event| match event {
                egui::Event::Key {
                    key:
                        key @ (Key::Num0
                        | Key::Num1
                        | Key::Num2
                        | Key::Num3
                        | Key::Num4
                        | Key::Num5
                        | Key::Num6
                        | Key::Num7
                        | Key::Num8
                        | Key::Num9),
                    pressed: true,
                    modifiers,
                    ..
                } if held(modifiers) => Some(key.name()),
                _ => None,
            })
            .collect();
        for digit in taken {
            if let Some(index) = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::Text(text) if text == digit))
            {
                input.events.remove(index);
            }
        }
    });
}

/// Handles keys while the cropper covers the window: Escape leaves the
/// staged picture alone, Enter keeps the crop.
fn editor_keys(app: &mut App, ctx: &egui::Context) {
    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Escape) {
            actions.push(Action::CancelPictureEdit);
        }
        if input.consume_key(Modifiers::NONE, Key::Enter) {
            actions.push(Action::ApplyPictureEdit);
        }
    });
    app.actions.extend(actions);
}

/// Handles a playing clip's keys while the viewer shows it: Space plays or
/// pauses, M mutes, S changes the speed, and Alt+arrows jump five seconds.
/// Plain arrows step through the album for both photos and videos. Escape
/// closes the viewer, which puts a video back in its message.
fn video_keys(app: &mut App, ctx: &egui::Context) {
    let Some((message, path)) = app
        .video
        .message()
        .map(str::to_owned)
        .zip(app.video.path().map(std::path::Path::to_owned))
    else {
        return;
    };
    // Only the clip on the viewer: anything else was stopped as it opened.
    let on_screen = app.image_preview.as_ref().is_some_and(|preview| {
        preview.message() == message
            && preview.shows_video(&app.viewer_media)
            && preview.clip_path() == Some(path.as_path())
    });
    if !on_screen {
        return;
    }
    let status = app.video.status(&message);
    let jump = |seconds: f32| {
        let status = status.as_ref()?;
        let total = status.total.as_secs_f32();
        (total > 0.0).then(|| Action::SeekVideo {
            message: message.clone(),
            fraction: ((status.position.as_secs_f32() + seconds) / total).clamp(0.0, 1.0),
        })
    };
    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Space) {
            actions.push(Action::PlayVideo {
                message: message.clone(),
                path: path.clone(),
            });
        }
        if input.consume_key(Modifiers::NONE, Key::M) {
            actions.push(Action::ToggleVideoSound);
        }
        if input.consume_key(Modifiers::NONE, Key::S) {
            actions.push(Action::CycleVideoSpeed);
        }
        if input.consume_key(Modifiers::ALT, Key::ArrowLeft) {
            actions.extend(jump(-5.0));
        }
        if input.consume_key(Modifiers::ALT, Key::ArrowRight) {
            actions.extend(jump(5.0));
        }
    });
    app.actions.extend(actions);
}

/// Handles keys while a sticker is shown large: Escape closes it, and no
/// chat shortcut or typing reaches the chat behind it.
fn sticker_view_keys(app: &mut App, ctx: &egui::Context) {
    let close = ctx.input_mut(|input| {
        let close = input.consume_key(Modifiers::NONE, Key::Escape);
        input
            .events
            .retain(|event| !crate::image_preview::consumes_key(event));
        close
    });
    if close {
        app.actions.push(Action::CloseStickerPreview);
    }
}

/// Consume one exact modifier chord without swallowing its shifted variants.
pub(crate) fn take_exact(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> bool {
    ctx.input_mut(|input| {
        let mut pressed = false;
        input.events.retain(|event| {
            if matches!(event, egui::Event::Key { key: found, pressed: true, modifiers: actual, .. }
                if *found == key && actual.matches_exact(modifiers))
            {
                pressed = true;
                false
            } else {
                true
            }
        });
        pressed
    })
}

/// Whether this is the shortcut that puts letters on the messages.
pub(crate) fn labels_messages(key: Key, modifiers: Modifiers) -> bool {
    MESSAGE_LABELS
        .keys
        .iter()
        .any(|(with, of)| *of == key && modifiers.matches_exact(*with))
}

/// Whether this is the shortcut of the reaction bar.
pub(crate) fn opens_reaction_bar(key: Key, modifiers: Modifiers) -> bool {
    MESSAGE_REACT_MENU
        .keys
        .iter()
        .any(|(with, of)| *of == key && modifiers.matches_exact(*with))
}

fn message_shortcuts_allowed(app: &App, ctx: &egui::Context) -> bool {
    app.chat_view()
        && app.current_chat().is_some()
        && app.dialog.is_none()
        && !app.show_update
        && app.picker.is_none()
        && app.reaction_target.is_none()
        && app.recording.is_none()
        && !egui::Popup::is_any_open(ctx)
}

/// Whether the open chat is a linked person's view. Its Cmd+R reply is
/// routed by the view's own state, which a menu command cannot reach.
pub fn linked_view(app: &App) -> bool {
    app.current_chat()
        .is_some_and(|chat| linked_person(app, chat).is_some())
}

fn linked_person<'a>(app: &'a App, chat: &Chat) -> Option<&'a crate::merged::Person> {
    super::merged::person_for_view(app, chat)
}

/// The message Cmd+R quotes when none is pointed at. An open thread shows only
/// its own messages, so only they can be quoted.
fn latest_incoming_action(app: &App, ctx: &egui::Context) -> Option<Action> {
    let chat = app.current_chat()?;
    // Preserve the linked view's exact-source reply state and routing.
    if linked_person(app, chat).is_some() {
        return None;
    }
    let conversation = app.conversations.get(&chat.id)?;
    let thread = super::reply_threads::open_replies(app, ctx);
    if app.messages_focused
        && let Some(message) = app.message_cursor.get(&chat.id).and_then(|id| {
            conversation
                .messages
                .iter()
                .find(|m| &m.id == id && m.chat == chat.id)
        })
        && thread
            .as_ref()
            .is_none_or(|thread| thread.includes(message))
    {
        // A highlighted outgoing bubble is just as intentional as an incoming one.
        // Do not silently reply elsewhere when the highlighted row cannot be quoted.
        return (!matches!(
            message.content,
            crate::model::Content::Revoked
                | crate::model::Content::Call { .. }
                | crate::model::Content::PhoneOnly { .. }
        ))
        .then(|| Action::Reply(message.id.clone()));
    }
    if let Some(thread) = thread {
        return thread.newest().map(|(_, id)| Action::Reply(id.into()));
    }
    conversation
        .messages
        .iter()
        .filter(|message| {
            message.chat == chat.id
                && !message.from_me
                && !matches!(
                    message.content,
                    crate::model::Content::Revoked | crate::model::Content::Call { .. }
                )
        })
        .max_by_key(|message| (message.timestamp, message.history_order, &message.id))
        .map(|message| Action::Reply(message.id.clone()))
}

fn forward_action(app: &App) -> Option<Action> {
    let chat = app.current_chat()?;
    if let Some((selected_chat, selected)) = &app.selection
        && selected_chat == &chat.id
    {
        return (!selected.is_empty()).then(|| {
            Action::ShowDialog(Dialog::Forward {
                chat: chat.id.clone(),
                messages: selected.clone(),
            })
        });
    }
    let candidates =
        linked_person(app, chat).map(|person| super::merged::valid_members(app, person, chat));
    let latest = app
        .conversations
        .iter()
        .filter(|(id, _)| {
            candidates.as_ref().map_or(*id == &chat.id, |members| {
                members.iter().any(|member| &member.chat == *id)
            })
        })
        .flat_map(|(id, history)| {
            history
                .messages
                .iter()
                .filter(move |message| &message.chat == id)
        })
        .filter(|message| crate::app::can_select(&message.content))
        .max_by_key(|message| {
            (
                message.timestamp,
                &message.chat,
                message.history_order,
                &message.id,
            )
        })?;
    Some(Action::ShowDialog(Dialog::Forward {
        chat: latest.chat.clone(),
        messages: vec![latest.id.clone()],
    }))
}

/// First find searches the chat; a second find widens globally.
fn find_action(app: &App) -> Action {
    if app.chat_search_visible() || app.open_chat.is_none() {
        Action::FindEverywhere
    } else {
        Action::OpenChatSearch
    }
}

/// Ctrl+Shift+E archives the open chat, or unarchives an archived one, as
/// in WhatsApp. Archiving closes the chat, as the chat menus do.
fn archive_action(app: &App) -> Option<Action> {
    if !app.chat_view()
        || app.dialog.is_some()
        || app.show_update
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
    {
        return None;
    }
    let chat = app.chat(app.open_chat.as_deref()?)?;
    Some(Action::SetArchived(chat.id.clone(), !chat.archived))
}

/// Ctrl+Alt+Right shows the next linked number, Ctrl+Alt+Left the
/// previous, in the switcher's order and wrapping around. An account
/// still being added is left through its own Cancel, not by these keys.
fn account_switch_action(app: &App, forward: bool) -> Option<Action> {
    if !app.has_several_accounts()
        || app.adding_account
        || app.dialog.is_some()
        || app.show_update
        || app.picker.is_some()
        || app.reaction_target.is_some()
        || app.recording.is_some()
    {
        return None;
    }
    let next = if forward {
        (app.active + 1) % app.accounts.len()
    } else {
        (app.active + app.accounts.len() - 1) % app.accounts.len()
    };
    Some(Action::SwitchAccount(app.accounts[next].id.clone()))
}

/// Exact Command-Shift on macOS, never physical Control (Spaces).
#[cfg(any(target_os = "macos", test))]
fn messages_modifier_alone(modifiers: Modifiers) -> bool {
    modifiers.command && modifiers.shift && !modifiers.ctrl && !modifiers.alt
}

#[cfg(any(target_os = "macos", test))]
fn take_message_focus(input: &mut egui::InputState) -> bool {
    let mut taken = false;
    input.events.retain(|event| {
        if !taken
            && let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            && physical_key.unwrap_or(*key) == FOCUS_MESSAGES.keys[0].1
            && messages_modifier_alone(*modifiers)
        {
            taken = true;
            return false;
        }
        true
    });
    taken
}

/// The message list uses Command-Shift-2 on macOS. Control-2 stays with
/// Spaces; Command-2 opens a favorite, Option-2 picks a network.
#[cfg(any(target_os = "macos", test))]
const MESSAGES_KEYS: &str = "Ctrl+Shift+2";

/// Command (Ctrl elsewhere) with Shift held, as a constant for the table:
/// `Modifiers::COMMAND | Modifiers::SHIFT` is not a const expression.
const COMMAND_SHIFT: Modifiers = Modifiers {
    shift: true,
    command: true,
    ..Modifiers::NONE
};

/// Command (Ctrl elsewhere) with Alt held, for the table.
const COMMAND_ALT: Modifiers = Modifiers {
    alt: true,
    command: true,
    ..Modifiers::NONE
};

/// Alt with Shift held, for the table.
const ALT_SHIFT: Modifiers = Modifiers {
    alt: true,
    shift: true,
    ..Modifiers::NONE
};

/// One keyboard shortcut, defined once: the handler's binding, the help
/// dialog's row and the macOS menu's accelerator all come from this entry,
/// so the three surfaces cannot drift.
pub struct Shortcut {
    /// A stable name for looking the entry up from the handler and menus.
    pub id: &'static str,
    /// Every physical spelling that triggers it, in matching order.
    pub keys: &'static [(Modifiers, Key)],
    /// The help dialog's keys column, before platform relabeling. None when
    /// the binding has no row of its own (documented with a sibling).
    pub label: Option<&'static str>,
    /// The help dialog's description column.
    pub description: Option<&'static str>,
    /// The macOS menu item mirroring it: id, text and accelerator string.
    pub menu: Option<MenuItem>,
}

/// A macOS menu entry carrying a keyboard accelerator.
pub struct MenuItem {
    pub id: &'static str,
    pub text: &'static str,
    pub accelerator: &'static str,
}

/// A row of the registry: either a binding or a help-only gesture such as
/// arrows, Enter and digit ranges, which have no single binding to consume.
pub enum Row {
    Binding(&'static Shortcut),
    Help(&'static str, &'static str),
}

const JUMP_TO_CHAT: Shortcut = Shortcut {
    id: "jump-to-chat",
    keys: &[(Modifiers::COMMAND, Key::K)],
    label: Some("Ctrl+K"),
    description: Some("Jump between recent chats"),
    menu: Some(MenuItem {
        id: "go-jump",
        text: "Jump to Chat\u{2026}",
        accelerator: "Super+KeyK",
    }),
};
const SEARCH_CHATS: Shortcut = Shortcut {
    id: "search-chats",
    keys: &[(COMMAND_SHIFT, Key::F)],
    label: Some("Ctrl+Shift+F"),
    description: Some("Search all messages and chats"),
    menu: Some(MenuItem {
        id: "search-all",
        text: "Search All Messages and Chats\u{2026}",
        accelerator: "Super+Shift+KeyF",
    }),
};
const PALETTE: Shortcut = Shortcut {
    id: "palette",
    keys: &[(Modifiers::COMMAND, Key::P)],
    label: Some("Ctrl+P"),
    description: Some("Command palette: filters, actions"),
    menu: Some(MenuItem {
        id: "go-palette",
        text: "Command Palette\u{2026}",
        accelerator: "Super+KeyP",
    }),
};
const FIND: Shortcut = Shortcut {
    id: "find",
    keys: &[(Modifiers::COMMAND, Key::F)],
    label: Some("Ctrl+F"),
    description: Some("Search within this chat"),
    menu: Some(MenuItem {
        id: "search",
        text: "Search Within This Chat\u{2026}",
        accelerator: "Super+KeyF",
    }),
};
const INCOMING_BRIDGE: Shortcut = Shortcut {
    id: "incoming-bridge",
    keys: &[(Modifiers::COMMAND, Key::R)],
    label: Some("Ctrl+R"),
    description: Some("Quote-reply to the latest incoming message (on its source in linked chats)"),
    menu: None,
};
const MESSAGE_REACT_MENU: Shortcut = Shortcut {
    id: "message-react-menu",
    keys: &[(Modifiers::COMMAND, Key::T)],
    label: Some("Ctrl+T"),
    description: Some("React to the message you point at, or the latest incoming, then Alt+1 to 6"),
    menu: Some(MenuItem {
        id: "chat-react-menu",
        text: "React to Message",
        accelerator: "Super+KeyT",
    }),
};
const MESSAGE_LABELS: Shortcut = Shortcut {
    id: "message-labels",
    keys: &[(Modifiers::COMMAND, Key::J)],
    label: Some("Ctrl+J"),
    description: Some("Show a letter on each message in view, then type one to pick it"),
    menu: Some(MenuItem {
        id: "chat-label-messages",
        text: "Pick Message by Letter",
        accelerator: "Super+KeyJ",
    }),
};
const MESSAGE_TEMPLATE_MENU: Shortcut = Shortcut {
    id: "message-template-menu",
    keys: &[(Modifiers::COMMAND, Key::Y)],
    label: Some("Ctrl+Y"),
    description: Some("Quick Reply to latest incoming message, then 1-3"),
    menu: Some(MenuItem {
        id: "chat-template-menu",
        text: "Quick Replies to Latest Incoming Message",
        accelerator: "Super+KeyY",
    }),
};
const SAVE_DRAFT: Shortcut = Shortcut {
    id: "save-draft",
    keys: &[(COMMAND_SHIFT, Key::S)],
    label: Some("Ctrl+Shift+S"),
    description: Some("Save composer or cleared text as a draft"),
    menu: None,
};
const MESSAGE_STAR: Shortcut = Shortcut {
    id: "message-star",
    keys: &[(COMMAND_ALT, Key::S)],
    label: Some("Ctrl+Alt+S"),
    description: Some("Star or unstar the context-menu message"),
    menu: None,
};
const MESSAGE_SAVE: Shortcut = Shortcut {
    id: "message-save",
    keys: &[(COMMAND_ALT, Key::B)],
    label: Some("Ctrl+Alt+B"),
    description: Some("Save or unsave the context-menu message"),
    menu: None,
};
const FORWARD: Shortcut = Shortcut {
    id: "forward-message",
    keys: &[(Modifiers::COMMAND, Key::L)],
    label: Some("Ctrl+L"),
    description: Some("Forward selected messages, or the latest message"),
    menu: None,
};
const SCROLL_BOTTOM: Shortcut = Shortcut {
    id: "scroll-bottom",
    keys: &[
        (Modifiers::COMMAND, Key::ArrowDown),
        (Modifiers::COMMAND, Key::End),
    ],
    label: Some("Ctrl+\u{2193}"),
    description: Some("Jump to the newest message"),
    menu: Some(MenuItem {
        id: "chat-newest",
        text: "Jump to Newest",
        accelerator: "Super+ArrowDown",
    }),
};
const SCROLL_TOP: Shortcut = Shortcut {
    id: "scroll-top",
    keys: &[(Modifiers::COMMAND, Key::ArrowUp)],
    label: Some("Ctrl+\u{2191}"),
    description: Some("Jump to the oldest loaded message"),
    menu: Some(MenuItem {
        id: "chat-oldest",
        text: "Jump to Oldest Loaded",
        accelerator: "Super+ArrowUp",
    }),
};
const GROUP_CYCLE: Shortcut = Shortcut {
    id: "group-cycle",
    keys: &[(Modifiers::ALT, Key::Tab), (ALT_SHIFT, Key::Tab)],
    label: Some("Alt+Tab / Alt+Shift+Tab"),
    description: Some("Jump to the next section in the sidebar (Shift: previous)"),
    menu: None,
};
const FOLD_TOGGLE: Shortcut = Shortcut {
    id: "fold-toggle",
    keys: &[(COMMAND_SHIFT, Key::G)],
    label: Some("Ctrl+Shift+G"),
    description: Some("Collapse all sections in the sidebar (again: expand)"),
    menu: None,
};
const RAIL_CHATS: Shortcut = Shortcut {
    id: "rail-chats",
    keys: &[(COMMAND_SHIFT, Key::Num1)],
    label: Some("Ctrl+Shift+1"),
    description: Some("Chats"),
    menu: None,
};
const NEW_CHAT: Shortcut = Shortcut {
    id: "new-chat",
    keys: &[(Modifiers::COMMAND, Key::N)],
    label: Some("Ctrl+N"),
    description: Some("New chat or message yourself"),
    menu: Some(MenuItem {
        id: "new",
        text: "New Chat\u{2026}",
        accelerator: "Super+KeyN",
    }),
};
const ARCHIVE: Shortcut = Shortcut {
    id: "archive",
    keys: &[(COMMAND_SHIFT, Key::E)],
    label: Some("Ctrl+Shift+E"),
    description: Some("Archive or unarchive the open chat"),
    menu: Some(MenuItem {
        id: "chat-archive",
        text: "Archive Chat",
        accelerator: "Super+Shift+KeyE",
    }),
};
const MESSAGE_EDIT: Shortcut = Shortcut {
    id: "message-edit",
    keys: &[(Modifiers::COMMAND, Key::E)],
    label: Some("Ctrl+E"),
    description: Some("Edit the context-menu message, or the latest own message"),
    menu: None,
};
const NEXT_ACCOUNT: Shortcut = Shortcut {
    id: "next-account",
    keys: &[
        (COMMAND_ALT, Key::ArrowRight),
        (COMMAND_ALT, Key::ArrowLeft),
    ],
    label: Some("Ctrl+Alt+\u{2192} / Ctrl+Alt+\u{2190}"),
    description: Some("Switch to the next / previous linked number"),
    menu: None,
};
const SIDEBAR: Shortcut = Shortcut {
    id: "sidebar",
    keys: &[(Modifiers::COMMAND, Key::B)],
    label: Some("Ctrl+B"),
    description: Some("Collapse or expand the chat list"),
    menu: Some(MenuItem {
        id: "sidebar",
        text: "Toggle Chat List",
        accelerator: "Super+KeyB",
    }),
};
const LIST_MODE: Shortcut = Shortcut {
    id: "list-mode",
    keys: &[(Modifiers::COMMAND, Key::D)],
    label: Some("Ctrl+D"),
    description: Some("Switch the chat list between Recent, Unread and Needs me"),
    menu: Some(MenuItem {
        id: "view-mode-next",
        text: "Next List Mode",
        accelerator: "Super+KeyD",
    }),
};
const LIST_LAYOUT: Shortcut = Shortcut {
    id: "list-layout",
    keys: &[(Modifiers::COMMAND, Key::G)],
    label: Some("Ctrl+G"),
    description: Some("Show the chat list as sections or as one flat list"),
    menu: Some(MenuItem {
        id: "view-layout",
        text: "Sections or Flat List",
        accelerator: "Super+KeyG",
    }),
};
const BOOKMARKS: Shortcut = Shortcut {
    id: "bookmarks",
    // Cmd+B already collapses the chat list, so Bookmarks takes Shift.
    keys: &[(COMMAND_SHIFT, Key::B)],
    label: Some("Ctrl+Shift+B"),
    description: Some("Open or close Bookmarks"),
    menu: Some(MenuItem {
        id: "go-bookmarks",
        text: "Bookmarks",
        accelerator: "Super+Shift+KeyB",
    }),
};
const INFO_SIDEBAR: Shortcut = Shortcut {
    id: "info-sidebar",
    // Shared Postilaatikko/Solmu keymap: the info sidebar lives on
    // Cmd+Alt+I; Cmd+D cycles the chat-list mode.
    keys: &[(COMMAND_ALT, Key::I)],
    label: Some("Ctrl+Alt+I"),
    description: Some("Show or hide the info sidebar"),
    menu: Some(MenuItem {
        id: "info-sidebar",
        text: "Toggle Info Sidebar",
        accelerator: "Super+Alt+KeyI",
    }),
};
const SETTINGS: Shortcut = Shortcut {
    id: "settings",
    keys: &[(Modifiers::COMMAND, Key::Comma)],
    label: Some("Ctrl+,"),
    description: Some("Settings"),
    menu: Some(MenuItem {
        id: "settings",
        text: "Settings\u{2026}",
        accelerator: "Super+Comma",
    }),
};
const SHORTCUTS_DIALOG: Shortcut = Shortcut {
    id: "shortcuts",
    keys: &[
        (Modifiers::NONE, Key::Questionmark),
        (Modifiers::COMMAND, Key::Slash),
    ],
    label: Some("? / Ctrl+/"),
    description: Some("Keyboard shortcuts (? when not typing)"),
    menu: Some(MenuItem {
        id: "shortcuts",
        text: "Keyboard Shortcuts",
        accelerator: "Super+Slash",
    }),
};
const CLOSE_WINDOW: Shortcut = Shortcut {
    id: "close-window",
    keys: &[(Modifiers::COMMAND, Key::W)],
    label: Some("Ctrl+W"),
    description: Some("Close the window (Solmu remains in the tray)"),
    menu: Some(MenuItem {
        id: "close",
        text: "Close Window",
        accelerator: "Super+KeyW",
    }),
};
const QUIT: Shortcut = Shortcut {
    id: "quit",
    keys: &[(Modifiers::COMMAND, Key::Q)],
    label: Some("Ctrl+Q"),
    description: Some("Quit"),
    menu: Some(MenuItem {
        id: "quit",
        text: "Quit Solmu",
        accelerator: "Super+KeyQ",
    }),
};
#[cfg(any(target_os = "macos", test))]
const FOCUS_MESSAGES: Shortcut = Shortcut {
    id: "focus-messages",
    keys: &[(COMMAND_SHIFT, Key::Num2)],
    label: Some(MESSAGES_KEYS),
    description: Some("Go to the message list"),
    menu: None,
};
/// Bindings without a help row of their own.
const CLOSE_CHAT: Shortcut = Shortcut {
    id: "close-chat",
    keys: &[(Modifiers::CTRL, Key::W)],
    label: None,
    description: None,
    menu: None,
};
/// Menu accelerators that edit text natively rather than through `handle`:
/// winit's view is no NSTextView, so the menu sends the events itself.
const EDIT_UNDO: Shortcut = Shortcut {
    id: "undo",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "undo",
        text: "Undo",
        accelerator: "Super+KeyZ",
    }),
};
const EDIT_REDO: Shortcut = Shortcut {
    id: "redo",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "redo",
        text: "Redo",
        accelerator: "Super+Shift+KeyZ",
    }),
};
const EDIT_CUT: Shortcut = Shortcut {
    id: "cut",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "cut",
        text: "Cut",
        accelerator: "Super+KeyX",
    }),
};
const EDIT_COPY: Shortcut = Shortcut {
    id: "copy",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "copy",
        text: "Copy",
        accelerator: "Super+KeyC",
    }),
};
const EDIT_PASTE: Shortcut = Shortcut {
    id: "paste",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "paste",
        text: "Paste",
        accelerator: "Super+KeyV",
    }),
};
const EDIT_SELECT_ALL: Shortcut = Shortcut {
    id: "select-all",
    keys: &[],
    label: None,
    description: None,
    menu: Some(MenuItem {
        id: "select-all",
        text: "Select All",
        accelerator: "Super+KeyA",
    }),
};

/// Control+Tab's help label: the physical Control key on every platform,
/// named "Control" so macOS relabels it as its own symbol, not Command's.
#[cfg(target_os = "macos")]
const TAB_STEP_KEYS: &str = "Control+Tab / Control+Shift+Tab";
#[cfg(not(target_os = "macos"))]
const TAB_STEP_KEYS: &str = "Ctrl+Tab / Ctrl+Shift+Tab";

/// Every shortcut, in the order the help dialog shows them; entries without
/// a help row follow at the end.
pub static REGISTRY: &[Row] = &[
    Row::Binding(&JUMP_TO_CHAT),
    Row::Binding(&SEARCH_CHATS),
    Row::Binding(&PALETTE),
    Row::Binding(&FIND),
    Row::Binding(&INCOMING_BRIDGE),
    Row::Binding(&MESSAGE_REACT_MENU),
    Row::Binding(&MESSAGE_LABELS),
    Row::Binding(&MESSAGE_TEMPLATE_MENU),
    Row::Binding(&FORWARD),
    Row::Binding(&MESSAGE_STAR),
    Row::Binding(&MESSAGE_SAVE),
    Row::Binding(&SAVE_DRAFT),
    Row::Help(
        "\u{2191} / \u{2193}, Enter",
        "Walk the open chat's search results and jump to one",
    ),
    Row::Help(
        "PageUp / PageDown",
        "Scroll the open chat a screen at a time",
    ),
    Row::Help(
        "Home / End",
        "Jump to the oldest loaded / newest message (with the input empty)",
    ),
    Row::Binding(&SCROLL_BOTTOM),
    Row::Binding(&SCROLL_TOP),
    Row::Binding(&GROUP_CYCLE),
    Row::Binding(&FOLD_TOGGLE),
    Row::Help("Alt+\u{2191} / Alt+\u{2193}", "Previous / next chat"),
    Row::Help("Ctrl+Shift+[ / ]", "Previous / next chat, as in WhatsApp"),
    Row::Help(TAB_STEP_KEYS, "Next / previous chat, as in Safari's tabs"),
    Row::Help("Ctrl+1..0", "Open a favorite by its place in the sidebar"),
    Row::Help(
        "Alt+1..0",
        "Filter to a network by its place in the sidebar (outside text fields)",
    ),
    Row::Help(
        "Ctrl+Alt+1..9",
        "All, Unread, Reply later, Read later, Favorites, Private, Groups, Channels; 9 toggles Unreplied",
    ),
    Row::Help(
        "Ctrl+Alt+Shift+R",
        "Reply to the latest matching message in linked-person search",
    ),
    Row::Binding(&RAIL_CHATS),
    Row::Help(
        "\u{2191}",
        "Edit the previous message (when the input is empty)",
    ),
    Row::Binding(&MESSAGE_EDIT),
    Row::Help("Enter", "Send (Shift+Enter for a new line)"),
    Row::Help("*bold* _italic_ ~strike~", "Format text"),
    Row::Help(
        "Escape",
        "Dismiss the current action, return from search or Starred, or close the chat",
    ),
    Row::Binding(&NEW_CHAT),
    Row::Binding(&ARCHIVE),
    Row::Binding(&NEXT_ACCOUNT),
    Row::Help(
        "Ctrl+V",
        "Paste text, or stage a picture from the clipboard",
    ),
    Row::Help("Ctrl+C", "Copy the selected messages"),
    Row::Binding(&SIDEBAR),
    Row::Binding(&LIST_MODE),
    Row::Binding(&LIST_LAYOUT),
    Row::Binding(&BOOKMARKS),
    Row::Binding(&INFO_SIDEBAR),
    Row::Help(
        "Ctrl+End",
        "Jump to the newest message (when the input is empty)",
    ),
    #[cfg(target_os = "macos")]
    Row::Binding(&FOCUS_MESSAGES),
    Row::Help(
        "\u{2191} / \u{2193}, Home / End, PgUp / PgDn",
        "Move through messages (in the message list)",
    ),
    Row::Help("PgUp / PgDn", "Scroll the open chat by a page"),
    Row::Help(
        "Home / End",
        "Top / bottom of the open chat (when the input is empty)",
    ),
    Row::Binding(&SETTINGS),
    Row::Help(
        "\u{2190} / \u{2192}",
        "Previous / next item in the media viewer",
    ),
    Row::Binding(&SHORTCUTS_DIALOG),
    Row::Help("Ctrl+Alt+Shift+L", "Lock the app, when a PIN is set"),
    Row::Binding(&CLOSE_WINDOW),
    Row::Binding(&QUIT),
    Row::Binding(&CLOSE_CHAT),
    Row::Binding(&EDIT_UNDO),
    Row::Binding(&EDIT_REDO),
    Row::Binding(&EDIT_CUT),
    Row::Binding(&EDIT_COPY),
    Row::Binding(&EDIT_PASTE),
    Row::Binding(&EDIT_SELECT_ALL),
];

/// The chord of binding `id` in the platform's notation, for menu hints.
/// None when the binding has no label of its own.
pub fn hint(id: &str) -> Option<String> {
    shortcut(id).label.map(label)
}

/// Looks a registry entry up by its stable id.
pub fn shortcut(id: &str) -> &'static Shortcut {
    REGISTRY
        .iter()
        .find_map(|row| match row {
            Row::Binding(shortcut) if shortcut.id == id => Some(*shortcut),
            _ => None,
        })
        .unwrap_or_else(|| panic!("unknown shortcut: {id}"))
}

/// The help dialog's rows, in registry order.
pub fn help_rows() -> impl Iterator<Item = (&'static str, &'static str)> {
    REGISTRY.iter().filter_map(|row| match row {
        Row::Binding(shortcut) => shortcut.label.zip(shortcut.description),
        Row::Help(label, description) => Some((*label, *description)),
    })
}

/// Every command the macOS Go, Chat and View menus send beyond the registry's
/// own accelerators. `menu_actions` builds each one.
pub const MENU_COMMANDS: &[&str] = &[
    "check-for-updates",
    "go-chats",
    "go-bookmarks",
    "go-starred",
    "go-archived",
    "go-locked",
    "go-jump",
    "go-palette",
    "go-next-number",
    "go-previous-number",
    "view-mode-all",
    "view-mode-unread",
    "view-mode-unread-7d",
    "view-mode-needs-me",
    "view-mode-next",
    "view-layout",
    "chat-archive",
    "chat-favorite",
    "chat-quote-reply",
    "chat-react-menu",
    "chat-label-messages",
    "chat-template-menu",
    "chat-forward",
    "chat-newest",
    "chat-oldest",
    "view-page-up",
    "view-page-down",
    "view-next-group",
    "view-previous-group",
    "view-collapse-all",
    "view-expand-all",
    "chat-clear",
    "chat-leave",
];

/// AppKit consumes registered menu accelerators before egui receives a key.
/// Re-inject the matching chord while a popup is open so the popup, not the
/// background chat, owns the target. Kept platform-independent for regression
/// coverage of the exact native-action route.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn route_native_actions(ctx: &egui::Context, actions: Vec<Action>) -> Vec<Action> {
    if !egui::Popup::is_any_open(ctx) {
        return actions;
    }
    actions
        .into_iter()
        .filter_map(|action| {
            let binding = match &action {
                Action::MenuCommand(id) => match id.as_str() {
                    "chat-archive" => "archive",
                    "chat-quote-reply" => "incoming-bridge",
                    "chat-forward" => "forward-message",
                    "chat-react-menu" => "message-react-menu",
                    "chat-label-messages" => "message-labels",
                    "chat-template-menu" => "message-template-menu",
                    _ => return Some(action),
                },
                Action::ToggleInfoSidebar => "info-sidebar",
                _ => return Some(action),
            };
            let (modifiers, key) = shortcut(binding).keys[0];
            ctx.input_mut(|input| {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                })
            });
            None
        })
        .collect()
}

/// The actions behind a menu command, from the helpers the keys use, so a
/// menu click and its key cannot differ. Empty while a viewer, editor or
/// recording owns the window, as the keys are.
/// True while a viewer, editor, picker, dialog or recording owns the window:
/// menu commands and shortcuts stay out of the background then.
pub(crate) fn window_owned(app: &App) -> bool {
    app.pending_picture_preview.is_some()
        || app.picture_edit.is_some()
        || app.image_preview.is_some()
        || app.sticker_view.is_some()
        || app.recording.is_some()
        || app.picker.is_some()
        || app.dialog.is_some()
}

/// The native macOS menu maps some items straight to actions, bypassing the
/// keyboard guards. While a viewer, editor or recording owns the window, drop
/// the actions that would act behind it; window management stays.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn guard_native_menu(app: &App, actions: Vec<Action>) -> Vec<Action> {
    if !window_owned(app) {
        return actions;
    }
    actions
        .into_iter()
        .filter(|action| {
            !match action {
                // The caret chords go on to the dispatcher, which hands them
                // to a focused dialog or picker field; menu_actions still
                // blocks the background chat jump while the window is owned.
                Action::MenuCommand(id) => id != "chat-newest" && id != "chat-oldest",
                // Help opens an external browser behind the preview, so it
                // is blocked like the dialogs.
                action => matches!(
                    action,
                    Action::ShowDialog(_)
                        | Action::Open(_)
                        | Action::OpenUrl(_)
                        | Action::OpenChatSearch
                        | Action::FocusSearch
                        | Action::ToggleSidebar
                        | Action::ToggleInfoSidebar
                        | Action::ToggleFlatGroups
                ),
            }
        })
        .collect()
}

pub fn menu_actions(app: &App, ctx: &egui::Context, id: &str) -> Vec<Action> {
    use super::rail::Destination;
    use crate::model::ListMode;
    if window_owned(app) {
        return Vec::new();
    }
    let chat = app.current_chat();
    let action = match id {
        "check-for-updates" => Some(Action::CheckForUpdates),
        "go-chats" => return Destination::Chats.actions(app),
        "go-starred" => return Destination::Starred.actions(app),
        "go-archived" => return Destination::Archived.actions(app),
        "go-locked" => return Destination::Locked.actions(app),
        "go-bookmarks" => Some(Action::ToggleSaved),
        "go-jump" => Some(Action::ShowDialog(Dialog::JumpToChat)),
        "go-palette" => Some(Action::ShowDialog(Dialog::Palette)),
        "go-next-number" => account_switch_action(app, true),
        "go-previous-number" => account_switch_action(app, false),
        "view-mode-all" => Some(Action::SetListMode(ListMode::Recent)),
        "view-mode-unread" => Some(Action::SetListMode(ListMode::Unread)),
        "view-mode-unread-7d" => Some(Action::SetListMode(ListMode::Recent)),
        "view-mode-needs-me" => Some(Action::SetListMode(ListMode::NeedsMe)),
        "view-mode-next" => Some(Action::SetListMode(app.list_mode.next())),
        "view-layout" => Some(Action::ToggleListLayout),
        "chat-archive" => archive_action(app),
        "chat-favorite" => chat.map(|chat| Action::SetFavorite(chat.id.clone(), !chat.favorite)),
        "chat-quote-reply" => {
            // As Cmd+R: leave selection mode first, or the toolbar hides the composer.
            let mut actions = Vec::new();
            if let Some(reply) = latest_incoming_action(app, ctx) {
                if app.selection.is_some() {
                    actions.push(Action::CancelSelection);
                }
                actions.push(reply);
            }
            return actions;
        }
        "chat-forward" => forward_action(app),
        "chat-newest" => chat.map(|_| Action::ScrollToBottom),
        "chat-oldest" => chat.map(|_| Action::ScrollPage(Scroll::Top)),
        "view-page-up" => chat.map(|_| Action::ScrollPage(Scroll::PageUp)),
        "view-page-down" => chat.map(|_| Action::ScrollPage(Scroll::PageDown)),
        "view-next-group" => app
            .grouped_list_showing()
            .then_some(Action::JumpGroup(true)),
        "view-previous-group" => app
            .grouped_list_showing()
            .then_some(Action::JumpGroup(false)),
        "view-collapse-all" => app
            .grouped_list_showing()
            .then_some(Action::FoldAllGroups(true)),
        "view-expand-all" => app
            .grouped_list_showing()
            .then_some(Action::FoldAllGroups(false)),
        "chat-clear" => chat
            .filter(|_| app.is_connected())
            .map(|chat| Action::ShowDialog(Dialog::ConfirmClearChat(chat.id.clone()))),
        "chat-leave" => chat
            .filter(|chat| chat.can_leave(&app.our_ids()))
            .map(|chat| Action::ShowDialog(Dialog::ConfirmLeaveGroup(chat.id.clone()))),
        _ => None,
    };
    action.into_iter().collect()
}

/// The muda accelerator string for a binding, for the menu keys the
/// registry carries: letters name their `Key` code, digits their `Digit`.
pub fn menu_accelerator(modifiers: Modifiers, key: Key) -> Option<String> {
    let mut parts = Vec::new();
    if modifiers.command {
        parts.push("Super");
    }
    if modifiers.ctrl {
        parts.push("Control");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    let code = match key {
        Key::A => "KeyA",
        Key::B => "KeyB",
        Key::C => "KeyC",
        Key::D => "KeyD",
        Key::E => "KeyE",
        Key::F => "KeyF",
        Key::G => "KeyG",
        Key::J => "KeyJ",
        Key::I => "KeyI",
        Key::K => "KeyK",
        Key::N => "KeyN",
        Key::P => "KeyP",
        Key::Q => "KeyQ",
        Key::T => "KeyT",
        Key::Y => "KeyY",
        Key::U => "KeyU",
        Key::V => "KeyV",
        Key::W => "KeyW",
        Key::X => "KeyX",
        Key::Z => "KeyZ",
        Key::Comma => "Comma",
        Key::Equals => "Equal",
        Key::Minus => "Minus",
        Key::Slash => "Slash",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowRight => "ArrowRight",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Num0 => "Digit0",
        _ => return None,
    };
    parts.push(code);
    Some(parts.join("+"))
}

/// A modifier word in a key label: "Ctrl" is the platform's Command key
/// (Command on macOS, Control elsewhere), "Control" the literal key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Control,
    Option,
    Shift,
    Command,
}

impl Modifier {
    fn symbol(self) -> char {
        match self {
            // The Mac convention's glyphs.
            Self::Control => '⌃',
            Self::Option => '⌥',
            Self::Shift => '⇧',
            Self::Command => '⌘',
        }
    }
}

/// Reads a modifier word and its separator ("Ctrl+", "Alt + ") at the
/// start of `text`, returning the modifier and where the rest begins.
fn take_modifier(text: &str) -> Option<(Modifier, &str)> {
    let (word, modifier) = [
        ("Control", Modifier::Control),
        ("Ctrl", Modifier::Command),
        ("Strg", Modifier::Command),
        ("Alt", Modifier::Option),
        ("Shift", Modifier::Shift),
    ]
    .into_iter()
    .find(|(word, _)| text.starts_with(word))?;
    let rest = text[word.len()..].trim_start();
    let rest = rest.strip_prefix('+')?.trim_start();
    Some((modifier, rest))
}

/// Relabels a modifier chain at the start of `text` the Mac way: glyphs in
/// Control, Option, Shift, Command order with no separators, so "Ctrl+Shift+F"
/// and "Shift+Ctrl+Enter" alike come out with Shift before Command. Returns
/// the glyphs and the unconsumed tail, or `None` when no chain starts here.
/// A mouse gesture ("Ctrl + click") keeps a space: "⌘ click" reads as a
/// click, not a key.
fn relabel_chain(text: &str) -> Option<(String, &str)> {
    const ORDER: [Modifier; 4] = [
        Modifier::Control,
        Modifier::Option,
        Modifier::Shift,
        Modifier::Command,
    ];
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((modifier, after)) = take_modifier(rest) {
        if !found.contains(&modifier) {
            found.push(modifier);
        }
        rest = after;
    }
    if found.is_empty() {
        return None;
    }
    let mut out: String = ORDER
        .into_iter()
        .filter(|modifier| found.contains(modifier))
        .map(Modifier::symbol)
        .collect();
    if rest.starts_with("click") {
        out.push(' ');
    }
    Some((out, rest))
}

/// Uses the Mac modifier convention on macOS ("⌘K", "⇧⌘F", literal Control
/// as "⌃"), for chains anywhere in the string, so tooltips and hints that
/// embed a shortcut in a sentence relabel too. Other platforms keep the
/// label as written.
pub fn label(keys: &str) -> String {
    label_for(keys, cfg!(target_os = "macos"))
}

fn label_for(keys: &str, macos: bool) -> String {
    if !macos {
        return keys.to_owned();
    }
    let mut out = String::with_capacity(keys.len());
    let mut rest = keys;
    while !rest.is_empty() {
        if let Some((glyphs, tail)) = relabel_chain(rest) {
            out.push_str(&glyphs);
            rest = tail;
            continue;
        }
        // The next chain can start after any non-alphanumeric boundary.
        let next = rest
            .char_indices()
            .skip(1)
            .find(|(index, _)| {
                !rest[..*index].ends_with(|c: char| c.is_alphanumeric())
                    && relabel_chain(&rest[*index..]).is_some()
            })
            .map(|(index, _)| index);
        match next {
            Some(index) => {
                out.push_str(&rest[..index]);
                rest = &rest[index..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_bindings_have_no_same_platform_collision() {
        for macos in [false, true] {
            let mut seen = Vec::new();
            for row in REGISTRY {
                let Row::Binding(binding) = row else { continue };
                if !macos && binding.id == "close-chat" {
                    continue;
                }
                for (modifiers, key) in binding.keys {
                    let physical = (
                        if macos {
                            modifiers.ctrl
                        } else {
                            modifiers.ctrl || modifiers.command
                        },
                        macos && (modifiers.command || modifiers.mac_cmd),
                        modifiers.alt,
                        modifiers.shift,
                        *key,
                    );
                    assert!(
                        !seen.iter().any(|(found, _)| *found == physical),
                        "duplicate binding {} on macOS={macos}",
                        binding.id
                    );
                    seen.push((physical, binding.id));
                }
            }
        }
    }

    #[test]
    fn linked_reply_help_uses_the_actual_shortcut() {
        let shortcut = super::super::merged::latest_reply_shortcut();
        assert_eq!(
            shortcut,
            egui::KeyboardShortcut::new(
                Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
                Key::R
            )
        );
        assert!(help_rows().any(|(keys, _)| keys == "Ctrl+Alt+Shift+R"));
    }

    /// Needs me belongs to messages: the chat-level Cmd+U and Cmd+I no
    /// longer mark the open chat.
    #[test]
    fn cmd_u_and_cmd_i_no_longer_mark_the_open_chat() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        app.attach(&ctx);
        for key in [Key::U, Key::I] {
            app.actions.clear();
            press(&mut app, &ctx, key, Modifiers::COMMAND);
            assert!(
                !app.actions
                    .iter()
                    .any(|action| matches!(action, Action::SetNeedsMe(..))),
                "{key:?} must not queue the chat: {:?}",
                app.actions
            );
        }
    }

    #[test]
    fn the_help_rows_stay_exactly_as_written() {
        let expected: Vec<(&str, &str)> = vec![
            ("Ctrl+K", "Jump between recent chats"),
            ("Ctrl+Shift+F", "Search all messages and chats"),
            ("Ctrl+P", "Command palette: filters, actions"),
            ("Ctrl+F", "Search within this chat"),
            (
                "Ctrl+R",
                "Quote-reply to the latest incoming message (on its source in linked chats)",
            ),
            (
                "Ctrl+T",
                "React to the message you point at, or the latest incoming, then Alt+1 to 6",
            ),
            (
                "Ctrl+J",
                "Show a letter on each message in view, then type one to pick it",
            ),
            ("Ctrl+Y", "Quick Reply to latest incoming message, then 1-3"),
            ("Ctrl+L", "Forward selected messages, or the latest message"),
            ("Ctrl+Alt+S", "Star or unstar the context-menu message"),
            ("Ctrl+Alt+B", "Save or unsave the context-menu message"),
            ("Ctrl+Shift+S", "Save composer or cleared text as a draft"),
            (
                "\u{2191} / \u{2193}, Enter",
                "Walk the open chat's search results and jump to one",
            ),
            (
                "PageUp / PageDown",
                "Scroll the open chat a screen at a time",
            ),
            (
                "Home / End",
                "Jump to the oldest loaded / newest message (with the input empty)",
            ),
            ("Ctrl+\u{2193}", "Jump to the newest message"),
            ("Ctrl+\u{2191}", "Jump to the oldest loaded message"),
            (
                "Alt+Tab / Alt+Shift+Tab",
                "Jump to the next section in the sidebar (Shift: previous)",
            ),
            (
                "Ctrl+Shift+G",
                "Collapse all sections in the sidebar (again: expand)",
            ),
            ("Alt+\u{2191} / Alt+\u{2193}", "Previous / next chat"),
            ("Ctrl+Shift+[ / ]", "Previous / next chat, as in WhatsApp"),
            (TAB_STEP_KEYS, "Next / previous chat, as in Safari's tabs"),
            ("Ctrl+1..0", "Open a favorite by its place in the sidebar"),
            (
                "Alt+1..0",
                "Filter to a network by its place in the sidebar (outside text fields)",
            ),
            (
                "Ctrl+Alt+1..9",
                "All, Unread, Reply later, Read later, Favorites, Private, Groups, Channels; 9 toggles Unreplied",
            ),
            (
                "Ctrl+Alt+Shift+R",
                "Reply to the latest matching message in linked-person search",
            ),
            ("Ctrl+Shift+1", "Chats"),
            (
                "\u{2191}",
                "Edit the previous message (when the input is empty)",
            ),
            (
                "Ctrl+E",
                "Edit the context-menu message, or the latest own message",
            ),
            ("Enter", "Send (Shift+Enter for a new line)"),
            ("*bold* _italic_ ~strike~", "Format text"),
            (
                "Escape",
                "Dismiss the current action, return from search or Starred, or close the chat",
            ),
            ("Ctrl+N", "New chat or message yourself"),
            ("Ctrl+Shift+E", "Archive or unarchive the open chat"),
            (
                "Ctrl+Alt+\u{2192} / Ctrl+Alt+\u{2190}",
                "Switch to the next / previous linked number",
            ),
            (
                "Ctrl+V",
                "Paste text, or stage a picture from the clipboard",
            ),
            ("Ctrl+C", "Copy the selected messages"),
            ("Ctrl+B", "Collapse or expand the chat list"),
            (
                "Ctrl+D",
                "Switch the chat list between Recent, Unread and Needs me",
            ),
            (
                "Ctrl+G",
                "Show the chat list as sections or as one flat list",
            ),
            ("Ctrl+Shift+B", "Open or close Bookmarks"),
            ("Ctrl+Alt+I", "Show or hide the info sidebar"),
            (
                "Ctrl+End",
                "Jump to the newest message (when the input is empty)",
            ),
            #[cfg(target_os = "macos")]
            (MESSAGES_KEYS, "Go to the message list"),
            (
                "\u{2191} / \u{2193}, Home / End, PgUp / PgDn",
                "Move through messages (in the message list)",
            ),
            ("PgUp / PgDn", "Scroll the open chat by a page"),
            (
                "Home / End",
                "Top / bottom of the open chat (when the input is empty)",
            ),
            ("Ctrl+,", "Settings"),
            (
                "\u{2190} / \u{2192}",
                "Previous / next item in the media viewer",
            ),
            ("? / Ctrl+/", "Keyboard shortcuts (? when not typing)"),
            ("Ctrl+Alt+Shift+L", "Lock the app, when a PIN is set"),
            ("Ctrl+W", "Close the window (Solmu remains in the tray)"),
            ("Ctrl+Q", "Quit"),
        ];
        assert_eq!(help_rows().collect::<Vec<_>>(), expected);
    }

    /// The message box shows its keys on hover only until the first send;
    /// the keyboard help keeps listing its formatting marks, as typed on
    /// every platform.
    #[test]
    fn the_help_lists_message_formatting() {
        let marks = "*bold* _italic_ ~strike~";
        assert!(
            help_rows().any(|row| row == (marks, "Format text")),
            "the help lists the formatting marks"
        );
        assert_eq!(label_for(marks, true), marks);
        assert_eq!(label_for(marks, false), marks);
    }

    #[test]
    fn menu_hints_come_from_the_registry_and_skip_unlabelled_bindings() {
        assert_eq!(hint("archive"), Some(label("Ctrl+Shift+E")));
        assert_eq!(hint("message-edit"), Some(label("Ctrl+E")));
        assert_eq!(hint("info-sidebar"), Some(label("Ctrl+Alt+I")));
        assert_eq!(hint("close-chat"), None);
    }

    #[test]
    fn mac_labels_follow_the_modifier_convention() {
        for (written, mac) in [
            ("Ctrl+K", "⌘K"),
            ("Ctrl+Shift+F", "⇧⌘F"),
            ("Shift+Ctrl+Enter", "⇧⌘Enter"),
            ("Ctrl+Alt+Shift+1", "⌥⇧⌘1"),
            ("Control+2", "⌃2"),
            ("Alt+\u{2191} / Alt+\u{2193}", "⌥↑ / ⌥↓"),
            ("Ctrl+1..9", "⌘1..9"),
            ("Ctrl++ / Ctrl+-", "⌘+ / ⌘-"),
            ("Ctrl+Tab / Control+Shift+Tab", "⌘Tab / ⌃⇧Tab"),
            ("Enter", "Enter"),
            ("PgUp / PgDn", "PgUp / PgDn"),
            ("? / Ctrl+/", "? / ⌘/"),
        ] {
            assert_eq!(label_for(written, true), mac, "{written}");
            assert_eq!(label_for(written, false), written, "{written}");
        }
    }

    #[test]
    fn mac_labels_relabel_shortcuts_inside_sentences() {
        assert_eq!(
            label_for("Show the chat list (Ctrl+B)", true),
            "Show the chat list (⌘B)"
        );
        assert_eq!(
            label_for(
                "Ctrl+K for recent chats · Ctrl+Shift+F to search · ? for keyboard shortcuts",
                true
            ),
            "⌘K for recent chats · ⇧⌘F to search · ? for keyboard shortcuts"
        );
        // A mouse gesture keeps its space: "⌘ click" is a click, not a key.
        assert_eq!(
            label_for("Ctrl + click · Select a message", true),
            "⌘ click · Select a message"
        );
        // Words that merely contain a modifier's letters stay untouched.
        assert_eq!(
            label_for("Alternative layouts", true),
            "Alternative layouts"
        );
        // German Control follows Command, as before.
        assert_eq!(label_for("Strg+F", true), "⌘F");
    }

    #[test]
    fn control_tab_steps_chats_like_alt_arrows() {
        let (_root, mut app, ids) = app_with_chats(3);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        // Physical Control: forward, and back with Shift.
        assert!(!press(&mut app, &ctx, Key::Tab, Modifiers::CTRL));
        assert!(matches!(
            app.actions.as_slice(),
            [.., Action::OpenChat(chat)] if *chat == ids[1]
        ));
        app.open_chat = Some(ids[1].clone());
        app.actions.clear();
        assert!(!press(
            &mut app,
            &ctx,
            Key::Tab,
            Modifiers::CTRL | Modifiers::SHIFT
        ));
        assert!(matches!(
            app.actions.as_slice(),
            [.., Action::OpenChat(chat)] if *chat == ids[0]
        ));
        // Command+Tab is the platform's own switcher, never this binding,
        // and plain Tab stays with focus traversal.
        for modifiers in [Modifiers::COMMAND, Modifiers::NONE] {
            app.actions.clear();
            press(&mut app, &ctx, Key::Tab, modifiers);
            assert!(
                !app.actions
                    .iter()
                    .any(|action| matches!(action, Action::OpenChat(_))),
                "{modifiers:?} moved chats"
            );
        }
    }

    #[test]
    fn every_menu_accelerator_matches_a_binding() {
        for row in REGISTRY {
            let Row::Binding(entry) = row else { continue };
            let Some(menu) = &entry.menu else { continue };
            if entry.keys.is_empty() {
                // Native edit items reach egui as clipboard events instead.
                continue;
            }
            assert!(
                entry.keys.iter().any(|(modifiers, key)| {
                    menu_accelerator(*modifiers, *key).as_deref() == Some(menu.accelerator)
                }),
                "{}: the menu accelerator matches no binding",
                entry.id
            );
        }
    }

    /// Bindings with keys whose menu item carries no accelerator, because the
    /// handler owns the key (it depends on focus or an exact modifier), with
    /// the menu command offering the same action. None: no menu item fits;
    /// a context menu owns the chord for its own target instead.
    const KEYLESS_MENU: &[(&str, Option<&str>)] = &[
        ("rail-chats", Some("go-chats")),
        ("next-account", Some("go-next-number")),
        ("group-cycle", Some("view-next-group")),
        ("group-cycle", None),
        ("fold-toggle", None),
        ("forward-message", Some("chat-forward")),
        ("focus-messages", None),
        ("close-chat", None),
        ("incoming-bridge", None),
        ("message-edit", None),
        ("message-star", None),
        ("message-save", None),
        // Contextual composer action, also shown on recovery's Save button.
        ("save-draft", None),
    ];

    #[test]
    fn every_key_binding_has_a_menu_item_or_a_named_reason() {
        for row in REGISTRY {
            let Row::Binding(entry) = row else { continue };
            if entry.keys.is_empty() || entry.menu.is_some() {
                continue;
            }
            let (_, command) = KEYLESS_MENU
                .iter()
                .find(|(id, _)| *id == entry.id)
                .unwrap_or_else(|| panic!("{}: no menu item and no listed reason", entry.id));
            if let Some(command) = command {
                assert!(MENU_COMMANDS.contains(command), "{command} is not built");
            }
        }
    }

    #[test]
    fn menu_commands_do_nothing_while_a_dialog_is_open() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        assert!(!menu_actions(&app, &egui::Context::default(), "chat-favorite").is_empty());
        app.dialog = Some(Dialog::Palette);
        for id in ["chat-favorite", "chat-clear", "chat-leave", "go-jump"] {
            assert!(
                menu_actions(&app, &egui::Context::default(), id).is_empty(),
                "{id}"
            );
        }
    }

    #[test]
    fn menu_quote_reply_leaves_selection_mode_as_command_r_does() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "older", true, 10),
                    shortcut_message(&chat, "latest-incoming", true, 20),
                ],
                ..Default::default()
            },
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "chat-quote-reply"),
            [Action::Reply("latest-incoming".into())]
        );
        app.selection = Some((chat, vec!["older".into()]));
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "chat-quote-reply"),
            [
                Action::CancelSelection,
                Action::Reply("latest-incoming".into())
            ]
        );
    }

    #[test]
    fn menu_commands_queue_what_their_keys_queue() {
        let (_root, mut app, ids) = app_with_chats(2);
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "go-bookmarks"),
            [Action::ToggleSaved]
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "view-mode-unread"),
            [Action::SetListMode(crate::model::ListMode::Unread)]
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "view-mode-next"),
            [Action::SetListMode(app.list_mode.next())]
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "go-palette"),
            [Action::ShowDialog(Dialog::Palette)]
        );
        // Chat commands need an open chat, as the keys do.
        assert!(menu_actions(&app, &egui::Context::default(), "chat-archive").is_empty());
        assert!(menu_actions(&app, &egui::Context::default(), "chat-favorite").is_empty());
        app.open_chat = Some(ids[0].clone());
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "chat-archive"),
            [Action::SetArchived(ids[0].clone(), true)]
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "chat-favorite"),
            [Action::SetFavorite(ids[0].clone(), true)]
        );
        assert!(menu_actions(&app, &egui::Context::default(), "no-such-command").is_empty());
        for id in MENU_COMMANDS {
            menu_actions(&app, &egui::Context::default(), id);
        }
    }

    #[test]
    fn shortcut_ids_are_unique() {
        let mut ids: Vec<&str> = REGISTRY
            .iter()
            .filter_map(|row| match row {
                Row::Binding(entry) => Some(entry.id),
                Row::Help(_, _) => None,
            })
            .collect();
        let before = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate shortcut ids");
    }

    #[test]
    fn search_shortcuts_have_distinct_keys_and_menu_scopes() {
        assert_eq!(FIND.keys, &[(Modifiers::COMMAND, Key::F)]);
        assert_eq!(SEARCH_CHATS.keys, &[(COMMAND_SHIFT, Key::F)]);
        assert_eq!(JUMP_TO_CHAT.keys, &[(Modifiers::COMMAND, Key::K)]);
        assert_eq!(FIND.menu.as_ref().unwrap().accelerator, "Super+KeyF");
        assert_eq!(
            SEARCH_CHATS.menu.as_ref().unwrap().accelerator,
            "Super+Shift+KeyF"
        );
        assert_ne!(
            FIND.menu.as_ref().unwrap().id,
            SEARCH_CHATS.menu.as_ref().unwrap().id
        );
    }

    #[test]
    fn ctrl_f_widens_after_the_chat_search_is_open() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        assert!(matches!(find_action(&app), Action::FindEverywhere));
        app.open_chat = Some("1@s.whatsapp.net".into());
        app.page = Page::Chats;
        assert!(matches!(find_action(&app), Action::OpenChatSearch));
        app.page = Page::Settings;
        assert!(matches!(find_action(&app), Action::OpenChatSearch));
        app.page = Page::Wallpaper;
        assert!(matches!(find_action(&app), Action::OpenChatSearch));
    }

    #[test]
    fn escape_clears_the_settings_search_before_leaving_settings() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Settings;
        app.settings_search = "sound".into();
        let ctx = egui::Context::default();
        escape(&mut app, &ctx);
        assert!(
            matches!(app.actions.as_slice(), [Action::SearchSettings(text)] if text.is_empty())
        );
        app.actions.clear();
        app.settings_search.clear();
        escape(&mut app, &ctx);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    /// Copy is for a picture. The header leaves the action out while a clip is
    /// on screen, and the shortcut follows the same rule rather than decoding a
    /// video as an image and failing.
    #[test]
    fn ctrl_c_does_not_copy_a_clip_from_the_viewer() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let ctx = egui::Context::default();
        let copy = |app: &mut App, ctx: &egui::Context| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: Key::C,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::CTRL,
                    }],
                    ..Default::default()
                },
                |ui| handle(app, ui.ctx()),
            );
            output.textures_delta.clear();
        };
        let showing = |path: &str, message: &str| {
            Some(crate::image_preview::PreviewState::new(
                Some(std::path::PathBuf::from(path)),
                "fixture".into(),
                message.into(),
            ))
        };
        app.image_preview = showing("/cache/photo.png", "m1");
        copy(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CopyImage(_)]));
        app.actions.clear();
        app.image_preview = showing("/cache/clip.mp4", "m2");
        copy(&mut app, &ctx);
        assert!(app.actions.is_empty(), "a clip is played, not copied");
    }

    fn escape(app: &mut App, ctx: &egui::Context) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| handle(app, ui.ctx()),
        );
        output.textures_delta.clear();
    }

    #[test]
    fn escape_folds_the_day_filter_then_the_search_pane_then_the_chat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.chat_search_open = true;
        app.chat_search_calendar = true;
        let ctx = egui::Context::default();
        escape(&mut app, &ctx);
        assert!(!app.chat_search_calendar);
        assert!(app.actions.is_empty(), "the pane stays for now");
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CloseChatSearch]));
        app.actions.clear();
        // Settings hide the pane, so Escape leaves them instead.
        app.page = Page::Settings;
        escape(&mut app, &ctx);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::Open(Page::Chats)]
        ));
    }

    #[test]
    fn escape_returns_from_the_media_view_then_closes_the_info_panel() {
        use crate::model::{InfoPanel, InfoView, MediaTab};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Media(MediaTab::Links),
        });
        let ctx = egui::Context::default();
        escape(&mut app, &ctx);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::ShowInfo(InfoView::Overview)]
        ));
        app.actions.clear();
        app.info.as_mut().unwrap().view = InfoView::Overview;
        // A group rename in the panel is cancelled before the panel closes.
        app.group_name_edit = Some("Rust".into());
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CloseGroupName]));
        app.actions.clear();
        app.group_name_edit = None;
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CloseInfo]));
    }

    /// What the composer is in the middle of goes first: a reply, an edit,
    /// staged files and suggestions are cancelled before the panel closes,
    /// and a focused composer with nothing to cancel still closes the panel
    /// rather than the chat.
    #[test]
    fn escape_cancels_composer_state_before_closing_the_info_panel() {
        use crate::model::{InfoPanel, InfoView};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Overview,
        });
        let ctx = egui::Context::default();
        app.reply_to = Some("reply".into());
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CancelReply]));
        assert!(app.info.is_some(), "the panel stays");
        app.actions.clear();
        app.reply_to = None;
        app.emoji_start = Some(0);
        escape(&mut app, &ctx);
        assert!(matches!(
            app.actions.as_slice(),
            [Action::CloseEmojiSuggestions]
        ));
        app.actions.clear();
        app.emoji_start = None;
        app.stage(crate::app::Pending::File("unsent.png".into()));
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::ClearPending]));
        app.actions.clear();
        app.pending.clear();
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("composer-text")));
        escape(&mut app, &ctx);
        assert!(
            matches!(app.actions.as_slice(), [Action::CloseInfo]),
            "the panel, not the chat: {:?}",
            app.actions
        );
    }

    #[test]
    fn escape_cancels_a_contact_rename_and_keeps_the_info_panel() {
        use crate::model::{InfoPanel, InfoView};
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        app.info = Some(InfoPanel {
            chat: "fixture".into(),
            view: InfoView::Overview,
        });
        app.contact_edit = Some(("Ada".into(), String::new()));
        let ctx = egui::Context::default();
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CloseContactEdit]));
    }

    #[test]
    fn escape_returns_from_search_and_reply_before_closing_the_chat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.page = Page::Chats;
        app.open_chat = Some("fixture".into());
        let ctx = egui::Context::default();
        app.reply_to = Some("reply".into());
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CancelReply]));
        app.actions.clear();
        app.reply_to = None;
        app.search = "Ada".into();
        escape(&mut app, &ctx);
        assert!(
            matches!(app.actions.as_slice(), [Action::Search(text), Action::FocusComposer] if text.is_empty())
        );
        app.actions.clear();
        app.search.clear();
        escape(&mut app, &ctx);
        assert!(matches!(app.actions.as_slice(), [Action::CloseChat]));
    }

    #[test]
    fn escape_closes_the_update_before_touching_an_unfinished_message() {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        app.show_update = true;
        app.page = Page::Settings;
        app.reply_to = Some("reply-fixture".into());
        app.stage(crate::app::Pending::File("unsent.png".into()));
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| handle(&mut app, ui.ctx()),
        );
        output.textures_delta.clear();
        assert!(matches!(app.actions.as_slice(), [Action::CloseUpdate]));
    }

    /// Marks every chat a favorites-bar favorite in creation order.
    fn favorite_all(app: &mut App) {
        for (index, chat) in app.chats.iter_mut().enumerate() {
            chat.favorite = true;
            chat.favorite_position = index as u32;
            chat.backend_account = Some("wa-personal".into());
        }
    }

    fn app_with_chats(count: usize) -> (tempfile::TempDir, App, Vec<String>) {
        let root = tempfile::tempdir().unwrap();
        let mut app = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        )
        .0;
        let ids: Vec<String> = (0..count)
            .map(|index| format!("49170000{index:04}@s.whatsapp.net"))
            .collect();
        for (index, id) in ids.iter().enumerate() {
            let mut chat = Chat::new(id.clone(), format!("Chat {index:02}"));
            chat.last_activity = 100 - index as i64;
            app.chats.push(chat);
        }
        app.page = Page::Chats;
        (root, app, ids)
    }

    /// Runs `handle` on one key press and reports whether the press was left
    /// for the views, as every press that is not a shortcut must be.
    fn press(app: &mut App, ctx: &egui::Context, key: Key, modifiers: Modifiers) -> bool {
        press_at(app, ctx, key, None, modifiers)
    }

    /// `press` of the key at `physical`, on a layout that calls it `key`.
    fn press_at(
        app: &mut App,
        ctx: &egui::Context,
        key: Key,
        physical_key: Option<Key>,
        modifiers: Modifiers,
    ) -> bool {
        let mut survived = false;
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ui| {
                handle(app, ui.ctx());
                survived = ui.ctx().input(|input| {
                    input.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Key {
                                key: found,
                                pressed: true,
                                ..
                            } if *found == key
                        )
                    })
                });
            },
        );
        output.textures_delta.clear();
        survived
    }

    fn shortcut_message(
        chat: &str,
        id: &str,
        incoming: bool,
        timestamp: i64,
    ) -> crate::model::Message {
        crate::model::Message {
            id: id.into(),
            chat: chat.into(),
            sender: "synthetic-sender".into(),
            sender_name: None,
            from_me: !incoming,
            timestamp,
            history_order: None,
            content: crate::model::Content::text(id),
            status: crate::model::Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: vec![],
            edited: false,
            mentions: vec![],
            forwarded: false,
            thumbnail: None,
            refused: false,
        }
    }

    #[test]
    fn quick_reply_registry_uses_owner_selected_command_y() {
        assert_eq!(MESSAGE_TEMPLATE_MENU.keys, &[(Modifiers::COMMAND, Key::Y)]);
        assert_eq!(MESSAGE_TEMPLATE_MENU.label, Some("Ctrl+Y"));
        assert_eq!(
            MESSAGE_TEMPLATE_MENU.menu.as_ref().unwrap().accelerator,
            "Super+KeyY"
        );
        assert_eq!(
            EDIT_REDO.menu.as_ref().unwrap().accelerator,
            "Super+Shift+KeyZ"
        );
        assert!(!EDIT_REDO.keys.contains(&(Modifiers::COMMAND, Key::Y)));
    }

    #[test]
    fn save_draft_shortcut_stages_current_or_cleared_text_and_respects_modal() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.draft_shelves_loaded = true;
        app.composer = "current message".into();
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::S, COMMAND_SHIFT));
        assert_eq!(app.composer, "current message", "wait for durable success");
        let state = &app.draft_states[&chat];
        assert_eq!(
            state.staged_shelf.as_ref().unwrap()[0].text,
            "current message"
        );
        assert_eq!(state.clear_after_save.as_deref(), Some("current message"));
        app.draft_states.remove(&chat);
        app.composer.clear();
        app.draft_states
            .entry(chat.clone())
            .or_default()
            .capture_auto("cleared message");
        assert!(!press(&mut app, &ctx, Key::S, COMMAND_SHIFT));
        assert_eq!(
            app.draft_states[&chat].staged_shelf.as_ref().unwrap()[0].text,
            "cleared message"
        );
        app.draft_states.remove(&chat);
        app.composer = "behind modal".into();
        app.dialog = Some(Dialog::Shortcuts);
        press(&mut app, &ctx, Key::S, COMMAND_SHIFT);
        assert!(!app.draft_states.contains_key(&chat));
    }
    #[test]
    fn message_menu_does_not_take_redo_shift_command_z() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.composer = "draft".into();
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(press(&mut app, &ctx, Key::Z, COMMAND_SHIFT));
        assert!(!super::super::message_key_menu::is_open(&ctx));
        assert!(!press(&mut app, &ctx, Key::Y, Modifiers::COMMAND));
        assert!(super::super::message_key_menu::is_open(&ctx));
        assert_eq!(app.composer, "draft");
    }
    #[test]
    fn message_key_menu_snapshots_its_target() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.composer = "keep draft".into();
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "incoming", true, 10),
                    shortcut_message(&chat, "own", false, 20),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::Y, Modifiers::COMMAND));
        assert!(super::super::message_key_menu::is_open(&ctx));
        app.conversations
            .get_mut(&chat)
            .unwrap()
            .messages
            .push(shortcut_message(&chat, "arrived-after-open", true, 30));
        assert!(!press(&mut app, &ctx, Key::Num1, Modifiers::NONE));
        assert!(
            matches!(app.actions.as_slice(),[Action::SendQuickReply{message,..}] if message=="incoming")
        );
        assert_eq!(app.composer, "keep draft");
        assert!(!super::super::message_key_menu::is_open(&ctx));
    }
    #[test]
    fn discovery_icons_open_the_bar_and_the_dock() {
        for templates in [false, true] {
            let (_root, mut app, ids) = app_with_chats(1);
            let chat = ids[0].clone();
            app.open_chat = Some(chat.clone());
            app.conversations.insert(
                chat.clone(),
                crate::app::Conversation {
                    messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                    ..Default::default()
                },
            );
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let mut draw = |events: Vec<egui::Event>| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(500.0, 300.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| super::super::message_key_menu::buttons(&mut app, ui),
                );
                output.textures_delta.clear();
            };
            draw(vec![]);
            let at = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new("message-key-menu").with(templates))
                })
                .unwrap()
                .center();
            for pressed in [true, false] {
                draw(vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(super::super::message_key_menu::is_open(&ctx), templates);
            assert_eq!(
                super::super::conversation::reaction_bar_requested(&ctx, &chat, "incoming"),
                !templates
            );
        }
    }
    #[test]
    fn context_keyboard_dock_keeps_its_explicit_older_target() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "older", true, 10),
                    shortcut_message(&chat, "newer", true, 20),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        app.apply(
            Action::OpenMessageKeyMenu {
                chat: chat.clone(),
                message: "older".into(),
                templates: true,
            },
            &ctx,
        );
        assert!(super::super::message_key_menu::is_open(&ctx));
        assert_eq!(app.scroll_anchor.as_deref(), Some("older"));
        assert!(super::super::message_key_menu::take_reveal(
            &ctx, &chat, "older"
        ));
        assert!(!super::super::message_key_menu::take_reveal(
            &ctx, &chat, "older"
        ));
        assert!(super::super::message_key_menu::target_is(
            &ctx, &chat, "older"
        ));
        press(&mut app, &ctx, Key::Num1, Modifiers::NONE);
        assert!(
            matches!(app.actions.as_slice(),[Action::SendQuickReply{message,..}] if message=="older")
        );
    }
    #[test]
    fn invalidated_message_dock_consumes_digit_and_text_in_that_frame() {
        let (_root, mut app, ids) = app_with_chats(2);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        super::super::message_key_menu::open(&mut app, &ctx, true);
        app.open_chat = Some(ids[1].clone());
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::Text("1".into()),
                    egui::Event::Key {
                        key: Key::Num1,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                assert!(super::super::message_key_menu::keyboard(&mut app, ui.ctx()));
                assert!(ui.input(|i| i.events.is_empty()));
            },
        );
        output.textures_delta.clear();
        assert!(app.actions.is_empty());
    }
    #[test]
    fn message_key_menu_cancels_on_chat_change_and_escape() {
        let (_root, mut app, ids) = app_with_chats(2);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        press(&mut app, &ctx, Key::Y, Modifiers::COMMAND);
        app.open_chat = Some(ids[1].clone());
        press(&mut app, &ctx, Key::Num1, Modifiers::NONE);
        assert!(app.actions.is_empty());
        assert!(!super::super::message_key_menu::is_open(&ctx));
        app.open_chat = Some(chat);
        press(&mut app, &ctx, Key::Y, Modifiers::COMMAND);
        press(&mut app, &ctx, Key::Escape, Modifiers::NONE);
        assert!(app.actions.is_empty());
        assert!(!super::super::message_key_menu::is_open(&ctx));
    }
    #[test]
    fn message_key_template_sends_exact_reply_and_preserves_existing_draft() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        press(&mut app, &ctx, Key::Y, Modifiers::COMMAND);
        press(&mut app, &ctx, Key::Num2, Modifiers::NONE);
        assert_eq!(
            app.actions,
            [Action::SendQuickReply {
                member: crate::ui::flat_groups::member(&app, app.chat(&chat).unwrap()),
                message: "incoming".into(),
                text: "No".into(),
            }]
        );
        let action = app.actions.pop().unwrap();
        app.link = crate::backend::LinkStatus::Connected;
        app.backend.record_demo_commands();
        app.composer = "keep draft".into();
        app.apply(action, &ctx);
        assert_eq!(app.composer, "keep draft");
        assert!(matches!(app.backend.take_demo_commands().as_slice(),
            [crate::backend::Command::SendQuickReply { chat: actual, text, quoting }]
            if actual == &chat && text == "No" && quoting.id == "incoming"));
    }
    #[test]
    fn message_menu_rejects_replaced_source_identity_and_revoked_target() {
        for replace in [true, false] {
            let (_root, mut app, ids) = app_with_chats(1);
            let chat = ids[0].clone();
            app.open_chat = Some(chat.clone());
            app.chats[0].backend_origin = Some("origin".into());
            app.chats[0].backend_account = Some("before".into());
            app.conversations.insert(
                chat.clone(),
                crate::app::Conversation {
                    messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                    ..Default::default()
                },
            );
            let ctx = egui::Context::default();
            press(&mut app, &ctx, Key::Y, Modifiers::COMMAND);
            if replace {
                app.chats[0].backend_account = Some("after".into());
            } else {
                app.conversations.get_mut(&chat).unwrap().messages[0].content =
                    crate::model::Content::Revoked;
            }
            press(&mut app, &ctx, Key::Num1, Modifiers::NONE);
            assert!(app.actions.is_empty());
            assert!(!super::super::message_key_menu::is_open(&ctx));
        }
    }
    #[test]
    fn command_r_prefers_highlighted_message_and_native_menu_agrees() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "highlighted", false, 10),
                    shortcut_message(&chat, "latest-incoming", true, 20),
                ],
                ..Default::default()
            },
        );
        app.message_cursor.insert(chat, "highlighted".into());
        app.messages_focused = true;
        let ctx = egui::Context::default();
        press(&mut app, &ctx, Key::R, Modifiers::COMMAND);
        assert_eq!(app.actions, [Action::Reply("highlighted".into())]);
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "chat-quote-reply"),
            [Action::Reply("highlighted".into())]
        );
    }

    #[test]
    fn command_r_stale_or_unfocused_cursor_falls_back_but_revoked_highlight_does_not() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "older", true, 10),
                    shortcut_message(&chat, "latest", true, 20),
                ],
                ..Default::default()
            },
        );
        app.message_cursor.insert(chat.clone(), "missing".into());
        app.messages_focused = true;
        assert_eq!(
            latest_incoming_action(&app, &egui::Context::default()),
            Some(Action::Reply("latest".into()))
        );
        app.message_cursor.insert(chat.clone(), "older".into());
        app.messages_focused = false;
        assert_eq!(
            latest_incoming_action(&app, &egui::Context::default()),
            Some(Action::Reply("latest".into()))
        );
        app.messages_focused = true;
        app.conversations.get_mut(&chat).unwrap().messages[0].content =
            crate::model::Content::Revoked;
        assert_eq!(
            latest_incoming_action(&app, &egui::Context::default()),
            None
        );
    }

    #[test]
    fn command_r_quotes_latest_incoming_in_ordinary_chat_despite_later_outgoing() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.composer = "preserve draft".into();
        let mut revoked = shortcut_message(&chat, "revoked", true, 40);
        revoked.content = crate::model::Content::Revoked;
        let mut call = shortcut_message(&chat, "call-entry", true, 50);
        call.content = crate::model::Content::Call {
            video: false,
            status: crate::model::CallStatus::Missed,
            duration: 0,
            group: false,
        };
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "older", true, 10),
                    shortcut_message(&chat, "latest-incoming", true, 20),
                    shortcut_message(&chat, "outgoing-quote", false, 30),
                    revoked,
                    call,
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::R, Modifiers::COMMAND));
        assert_eq!(app.actions, [Action::Reply("latest-incoming".into())]);
        app.actions.clear();
        assert_eq!(app.composer, "preserve draft");
        app.selection = Some((chat.clone(), vec!["older".into()]));
        assert!(!press(&mut app, &ctx, Key::R, Modifiers::COMMAND));
        assert_eq!(
            app.actions,
            [
                Action::CancelSelection,
                Action::Reply("latest-incoming".into())
            ]
        );
        app.actions.clear();
        assert!(press(
            &mut app,
            &ctx,
            Key::R,
            Modifiers::COMMAND | Modifiers::ALT
        ));
        assert!(app.actions.is_empty());
    }

    #[test]
    fn ordinary_reply_works_when_saved_link_cannot_render() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.chats[0].backend_origin = Some("origin".into());
        app.chats[0].backend_account = Some("account".into());
        let member = crate::merged::Member::of(&app.chats[0]).unwrap();
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Person".into(),
            members: vec![member],
            primary: None,
            other_names: Vec::new(),
        });
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "incoming", true, 10)],
                ..Default::default()
            },
        );
        assert!(
            latest_incoming_action(&app, &egui::Context::default())
                == Some(Action::Reply("incoming".into())),
            "the ordinary chat owns reply when the linked view cannot render"
        );
        let duplicate = app.chats[0].clone();
        app.chats.push(duplicate);
        assert_eq!(
            latest_incoming_action(&app, &egui::Context::default()),
            Some(Action::Reply("incoming".into()))
        );
        app.chats.pop();
        app.chats[0].kind = crate::model::ChatKind::Group;
        assert_eq!(
            latest_incoming_action(&app, &egui::Context::default()),
            Some(Action::Reply("incoming".into()))
        );
    }

    #[test]
    fn command_l_opens_existing_forward_dialog_for_selection_or_latest_without_sending() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "first", true, 10),
                    shortcut_message(&chat, "last", false, 20),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::L, Modifiers::COMMAND));
        assert_eq!(
            app.actions,
            [Action::ShowDialog(Dialog::Forward {
                chat: chat.clone(),
                messages: vec!["last".into()]
            })]
        );
        app.actions.clear();
        app.selection = Some((chat.clone(), vec!["first".into(), "last".into()]));
        assert!(!press(&mut app, &ctx, Key::L, Modifiers::COMMAND));
        assert_eq!(
            app.actions,
            [Action::ShowDialog(Dialog::Forward {
                chat: chat.clone(),
                messages: vec!["first".into(), "last".into()]
            })]
        );
        app.actions.clear();
        app.dialog = Some(Dialog::Shortcuts);
        assert!(press(&mut app, &ctx, Key::L, Modifiers::COMMAND));
        assert!(app.actions.is_empty());
    }

    /// The modifiers a real Ctrl+Shift press carries on Linux and Windows,
    /// and a real Cmd+Shift press on macOS.
    fn ctrl_shift() -> [Modifiers; 3] {
        [
            COMMAND_SHIFT,
            Modifiers {
                ctrl: true,
                command: true,
                shift: true,
                ..Modifiers::NONE
            },
            Modifiers {
                mac_cmd: true,
                command: true,
                shift: true,
                ..Modifiers::NONE
            },
        ]
    }

    #[test]
    fn command_alt_i_opens_info_and_command_d_cycles_the_list_mode() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        // Info stays on Cmd+Alt+I. Cmd+D steps Recent > Unread > Needs me.
        assert!(!press(&mut app, &ctx, Key::D, Modifiers::COMMAND));
        assert!(matches!(
            app.actions.as_slice(),
            [Action::SetListMode(crate::model::ListMode::Unread)]
        ));
        app.actions.clear();
        // The extra Alt must not leak the press into plain Cmd+I (Reply
        // later): the info binding is consumed before that one.
        assert!(!press(
            &mut app,
            &ctx,
            Key::I,
            Modifiers::COMMAND | Modifiers::ALT
        ));
        assert!(matches!(
            app.actions.as_slice(),
            [Action::ToggleInfoSidebar]
        ));
        assert!(
            app.sidebar_visible,
            "Cmd+Alt+I does not toggle the left list"
        );
        assert_eq!(
            INFO_SIDEBAR.keys,
            &[(Modifiers::COMMAND | Modifiers::ALT, Key::I)]
        );
        assert_eq!(SIDEBAR.keys, &[(Modifiers::COMMAND, Key::B)]);
        // Bookmarks takes Cmd+Shift+B because plain Cmd+B collapses the list.
        app.actions.clear();
        assert!(!press(&mut app, &ctx, Key::B, COMMAND_SHIFT));
        assert!(matches!(app.actions.as_slice(), [Action::ToggleSaved]));
        assert_eq!(BOOKMARKS.keys, &[(COMMAND_SHIFT, Key::B)]);
        assert!(!REGISTRY.iter().any(|row| matches!(
            row,
            Row::Binding(entry)
                if entry.id == "flat-groups" && entry.keys.contains(&(Modifiers::COMMAND, Key::D))
        )));
        assert_eq!(
            menu_accelerator(Modifiers::COMMAND, Key::D).as_deref(),
            Some("Super+KeyD")
        );
        assert_eq!(
            menu_accelerator(Modifiers::COMMAND | Modifiers::ALT, Key::I).as_deref(),
            Some("Super+Alt+KeyI")
        );
    }

    #[test]
    fn bracket_shortcuts_step_to_the_previous_and_next_chat() {
        let (_root, mut app, ids) = app_with_chats(3);
        app.open_chat = Some(ids[1].clone());
        let ctx = egui::Context::default();
        // With Shift held, US-style layouts report the brackets as braces.
        for modifiers in ctrl_shift() {
            for (key, expected) in [
                (Key::CloseBracket, &ids[2]),
                (Key::CloseCurlyBracket, &ids[2]),
                (Key::OpenBracket, &ids[0]),
                (Key::OpenCurlyBracket, &ids[0]),
            ] {
                app.actions.clear();
                app.scroll_chat_into_view = None;
                let survived = press(&mut app, &ctx, key, modifiers);
                assert!(!survived, "{key:?} with {modifiers:?} reached the views");
                assert!(
                    app.actions.contains(&Action::OpenChat(expected.clone())),
                    "{key:?} with {modifiers:?} opens {expected}: {:?}",
                    app.actions
                );
                assert_eq!(app.scroll_chat_into_view.as_ref(), Some(expected));
            }
        }
    }

    #[test]
    fn message_focus_matches_physical_two_with_shifted_layout_symbols() {
        let ctx = egui::Context::default();
        for (key, physical, modifiers, expected) in [
            (Key::Exclamationmark, Some(Key::Num2), COMMAND_SHIFT, true),
            (Key::Num2, None, COMMAND_SHIFT, true),
            (Key::Num2, Some(Key::Num2), Modifiers::CTRL, false),
            (
                Key::Exclamationmark,
                Some(Key::Num2),
                COMMAND_SHIFT | Modifiers::ALT,
                false,
            ),
            (Key::Num1, Some(Key::Num1), COMMAND_SHIFT, false),
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: physical,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ui| {
                    ui.input_mut(|input| {
                        assert_eq!(take_message_focus(input), expected);
                        assert_eq!(input.events.is_empty(), expected);
                    });
                },
            );
            output.textures_delta.clear();
        }
    }

    #[test]
    fn message_focus_uses_command_shift_not_spaces_control_digit() {
        assert!(messages_modifier_alone(COMMAND_SHIFT));
        assert!(messages_modifier_alone(Modifiers {
            mac_cmd: true,
            ..COMMAND_SHIFT
        }));
        assert!(!messages_modifier_alone(Modifiers::CTRL));
        assert!(!messages_modifier_alone(Modifiers::COMMAND));
        assert!(!messages_modifier_alone(COMMAND_SHIFT | Modifiers::CTRL));
        assert!(!messages_modifier_alone(COMMAND_SHIFT | Modifiers::ALT));
    }

    #[test]
    fn numbered_shortcuts_open_each_position_with_platform_command_modifiers() {
        let (_root, mut app, ids) = app_with_chats(9);
        favorite_all(&mut app);
        let ctx = egui::Context::default();
        for modifiers in ctrl_shift().map(|modifiers| Modifiers {
            shift: false,
            ..modifiers
        }) {
            for (key, expected) in [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ]
            .into_iter()
            .zip(&ids)
            {
                app.actions.clear();
                app.scroll_chat_into_view = None;
                assert!(!press(&mut app, &ctx, key, modifiers));
                assert!(app.actions.contains(&Action::OpenChat(expected.clone())));
                assert_eq!(app.scroll_chat_into_view.as_ref(), Some(expected));
            }
        }
    }

    /// Recent's sections keep a row only while its chat is waiting there. A
    /// muted chat is not, so nothing holds its row.
    #[test]
    fn a_numbered_shortcut_keeps_an_unread_row_but_not_a_muted_one() {
        for (muted, kept) in [(None, true), (Some(0), false)] {
            let (_root, mut app, ids) = app_with_chats(1);
            favorite_all(&mut app);
            app.chats[0].unread = 1;
            app.chats[0].muted_until = muted;
            press(
                &mut app,
                &egui::Context::default(),
                Key::Num1,
                Modifiers::COMMAND,
            );
            assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
            assert_eq!(
                app.actions.contains(&Action::KeepUnread(ids[0].clone())),
                kept,
                "muted: {muted:?}"
            );
        }
    }
    #[test]
    fn numbered_shortcuts_follow_the_favorites_bar_not_the_list() {
        let (_root, mut app, ids) = app_with_chats(4);
        favorite_all(&mut app);
        let ctx = egui::Context::default();
        // Archived and locked favorites leave the bar; a pinned one stays,
        // a favorite among favorites, and keeps its digit.
        app.chats[3].pinned = true;
        app.chats[2].archived = true;
        app.chats[1].locked = true;
        assert!(!press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
        app.actions.clear();
        assert!(!press(&mut app, &ctx, Key::Num2, Modifiers::COMMAND));
        assert!(app.actions.contains(&Action::OpenChat(ids[3].clone())));

        app.chat_filter = crate::model::ChatFilter::Unread;
        app.chats[0].unread = 1;
        app.actions.clear();
        press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND);
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
        assert!(app.actions.contains(&Action::KeepUnread(ids[0].clone())));

        app.search = "Chat 00".into();
        app.search_selected = Some(ids[0].clone());
        app.actions.clear();
        press(&mut app, &ctx, Key::Num9, Modifiers::COMMAND);
        assert!(app.actions.is_empty());
        assert_eq!(app.search_selected.as_ref(), Some(&ids[0]));
        press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND);
        assert_eq!(app.actions, [Action::OpenChat(ids[0].clone())]);
        assert!(app.search_selected.is_none());

        app.search.clear();
        app.show_archived = true;
        app.actions.clear();
        press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND);
        assert_eq!(app.actions, [Action::OpenChat(ids[0].clone())]);
    }

    #[test]
    fn numbered_shortcuts_do_not_wrap_missing_positions() {
        let (_root, mut app, ids) = app_with_chats(2);
        favorite_all(&mut app);
        let ctx = egui::Context::default();
        app.open_chat = Some(ids[0].clone());
        for key in [Key::Num3, Key::Num9] {
            assert!(!press(&mut app, &ctx, key, Modifiers::COMMAND));
            assert!(app.actions.is_empty());
            assert!(app.scroll_chat_into_view.is_none());
        }
        app.chats.clear();
        press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND);
        assert!(app.actions.is_empty());
        // Command+0 is the favorites bar's tenth slot, empty with two.
        press(&mut app, &ctx, Key::Num0, Modifiers::COMMAND);
        assert!(app.actions.is_empty());
    }

    #[test]
    fn numbered_shortcuts_leave_plain_and_modified_numbers_alone() {
        let (_root, mut app, _ids) = app_with_chats(2);
        let ctx = egui::Context::default();
        for modifiers in [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
        ] {
            assert!(press(&mut app, &ctx, Key::Num1, modifiers));
            assert!(app.actions.is_empty());
        }
    }

    /// Command+Option+1..8 picks the sidebar's nth filter in the chips'
    /// order, 9 toggles Unreplied over the list, and 0 stays free.
    #[test]
    fn filter_digits_follow_the_visible_queue_before_facets() {
        assert_eq!(
            crate::model::ChatFilter::EVERY,
            [
                crate::model::ChatFilter::All,
                crate::model::ChatFilter::Unread,
                crate::model::ChatFilter::ReplyLater,
                crate::model::ChatFilter::ReadLater,
                crate::model::ChatFilter::Favorites,
                crate::model::ChatFilter::Private,
                crate::model::ChatFilter::Groups,
                crate::model::ChatFilter::Channels,
            ]
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn chats_destination_is_not_shadowed_by_numbered_network_navigation() {
        let (_root, mut app, _ids) = app_with_chats(2);
        app.link = crate::backend::LinkStatus::Connected;
        app.show_archived = true;
        for chat in &mut app.chats {
            chat.backend_network = Some("whatsapp".into());
        }
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::Num1, COMMAND_SHIFT));
        assert!(app.actions.contains(&Action::ShowArchived(false)));
        assert!(
            !app.actions
                .iter()
                .any(|action| matches!(action, Action::OpenChat(_)))
        );
    }

    #[test]
    fn command_option_numbered_shortcuts_pick_sidebar_filters() {
        let (_root, mut app, _ids) = app_with_chats(2);
        let ctx = egui::Context::default();
        use crate::model::ChatFilter;
        let modifiers = Modifiers::COMMAND | Modifiers::ALT;
        assert!(!press(&mut app, &ctx, Key::Num1, modifiers));
        assert!(
            app.actions
                .contains(&Action::SetChatFilter(ChatFilter::All))
        );
        app.actions.clear();
        assert!(!press(&mut app, &ctx, Key::Num3, modifiers));
        assert!(
            app.actions
                .contains(&Action::SetChatFilter(ChatFilter::ReplyLater))
        );
        app.actions.clear();
        assert!(!press(&mut app, &ctx, Key::Num5, modifiers));
        assert_eq!(
            app.actions,
            vec![Action::SetChatFilter(ChatFilter::Favorites)]
        );
        app.actions.clear();
        // 9 is the layered Unreplied toggle, as the rail's icon does it.
        assert!(!press(&mut app, &ctx, Key::Num9, modifiers));
        assert!(app.beeper_unreplied);
        assert!(app.actions.is_empty(), "Unreplied layers over the queue");
        app.actions.clear();
        app.beeper_unreplied = false;
        // 0 is free: nothing takes it.
        assert!(press(&mut app, &ctx, Key::Num0, modifiers));
        assert!(app.actions.is_empty());
    }

    /// Option+digit picks a network, and a focused text field keeps it:
    /// layouts type characters with it, such as @ or brackets, that must
    /// reach the field.
    #[test]
    fn option_numbered_shortcuts_pick_networks_outside_text_fields() {
        let (_root, mut app, _ids) = app_with_chats(2);
        for chat in &mut app.chats {
            chat.backend_network = Some("whatsapp".into());
        }
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::Num1, Modifiers::ALT));
        assert_eq!(app.beeper_network_filter.as_deref(), Some("whatsapp"));
        app.beeper_network_filter = None;
        let field = egui::Id::new("composer-text");
        egui::widgets::text_edit::TextEditState::default().store(&ctx, field);
        ctx.memory_mut(|memory| memory.request_focus(field));
        assert!(press(&mut app, &ctx, Key::Num1, Modifiers::ALT));
        assert!(app.beeper_network_filter.is_none());
    }

    /// With Beeper networks present, Command+digit still opens the
    /// favorites bar; networks live on Option+digit, so the bar's promise
    /// holds in every account setup.
    #[test]
    fn beeper_shortcuts_keep_command_digit_on_the_favorites_bar() {
        let (_root, mut app, ids) = app_with_chats(3);
        favorite_all(&mut app);
        for chat in &mut app.chats {
            chat.backend_network = Some("whatsapp".into());
        }
        let ctx = egui::Context::default();
        // Command+1 opens the bar's first favorite, not the first network.
        assert!(!press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        assert!(app.actions.contains(&Action::OpenChat(ids[0].clone())));
        assert!(app.beeper_network_filter.is_none());
        app.actions.clear();
        // Option+1 picks the first network.
        assert!(!press(&mut app, &ctx, Key::Num1, Modifiers::ALT));
        assert_eq!(app.beeper_network_filter.as_deref(), Some("whatsapp"));
        app.beeper_network_filter = None;
        // Command+Alt+Shift+digit no longer opens pins: they are favorites
        // now, on plain Command+digit.
        app.chats[1].pinned = true;
        press(
            &mut app,
            &ctx,
            Key::Num1,
            Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
        );
        assert!(!app.actions.contains(&Action::OpenChat(ids[1].clone())));
    }

    /// Option+7 is `|` on a Finnish Mac and Option+8 and 9 are brackets, keys
    /// with names of their own: the network is still picked by the digit.
    #[test]
    fn option_digits_pick_networks_on_layouts_that_type_symbols_with_them() {
        let (_root, mut app, _) = app_with_chats(9);
        for (index, chat) in app.chats.iter_mut().enumerate() {
            chat.backend_network = Some(format!("network-{}", index + 1));
        }
        let ctx = egui::Context::default();
        for (key, digit, place) in [
            (Key::Pipe, Key::Num7, 7),
            (Key::OpenBracket, Key::Num8, 8),
            (Key::CloseBracket, Key::Num9, 9),
        ] {
            press_at(&mut app, &ctx, key, Some(digit), Modifiers::ALT);
            assert_eq!(
                app.beeper_network_filter,
                Some(format!("network-{place}")),
                "Option+{place}, which types {key:?}"
            );
            app.beeper_network_filter = None;
        }
        // The same symbol from another key is no digit.
        press_at(
            &mut app,
            &ctx,
            Key::Pipe,
            Some(Key::Backslash),
            Modifiers::ALT,
        );
        assert_eq!(app.beeper_network_filter, None);
    }

    /// The sidebar's filters by the same digits, with Command held too.
    #[test]
    fn filter_digits_work_on_layouts_that_type_symbols_with_them() {
        let (_root, mut app, _) = app_with_chats(1);
        let ctx = egui::Context::default();
        press_at(
            &mut app,
            &ctx,
            Key::Pipe,
            Some(Key::Num7),
            Modifiers::COMMAND | Modifiers::ALT,
        );
        assert_eq!(
            app.actions,
            [Action::SetChatFilter(crate::model::ChatFilter::EVERY[6])]
        );
    }

    /// Ctrl+Shift+1 (Cmd on macOS) leads to the rail's Chats by where the
    /// digit sits, whatever symbol the layout puts on it with Shift held;
    /// Ctrl+1 still opens chats.
    #[test]
    fn shifted_digits_lead_to_the_chats() {
        let (_root, mut app, ids) = app_with_chats(2);
        app.link = crate::backend::LinkStatus::Connected;
        // Chats is not a toggle: from a Chats page the digit changes
        // nothing, so the check begins away from it.
        app.page = Page::Settings;
        let ctx = egui::Context::default();
        let shifted = |app: &mut App, key: Key, physical: Key| {
            app.actions.clear();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: Some(physical),
                        pressed: true,
                        repeat: false,
                        modifiers: COMMAND_SHIFT,
                    }],
                    ..Default::default()
                },
                |ui| handle(app, ui.ctx()),
            );
            output.textures_delta.clear();
            std::mem::take(&mut app.actions)
        };
        // US layouts report Shift+1 as "!".
        assert_eq!(
            shifted(&mut app, Key::Exclamationmark, Key::Num1),
            [Action::Open(Page::Chats)]
        );
        app.page = Page::Chats;
        app.show_starred = true;
        assert_eq!(
            shifted(&mut app, Key::Exclamationmark, Key::Num1),
            [Action::ToggleStarred]
        );
        app.show_starred = false;
        // Command+digit jumps to the favorites bar's nth chat, not the
        // list's; with all chats favorited in list order, Command+2 keeps
        // opening the second one.
        favorite_all(&mut app);
        assert!(!press(&mut app, &ctx, Key::Num2, Modifiers::COMMAND));
        assert!(app.actions.contains(&Action::OpenChat(ids[1].clone())));
    }

    #[test]
    fn numbered_shortcuts_leave_settings_and_overlays_alone() {
        let (_root, mut app, _ids) = app_with_chats(2);
        let ctx = egui::Context::default();
        app.page = Page::Settings;
        assert!(press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        app.page = Page::Chats;
        app.dialog = Some(Dialog::Shortcuts);
        assert!(press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        app.dialog = None;
        app.show_update = true;
        assert!(press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        app.show_update = false;
        app.reaction_target = Some(("chat-fixture".into(), "message-fixture".into()));
        assert!(press(&mut app, &ctx, Key::Num1, Modifiers::COMMAND));
        assert!(app.actions.is_empty());
    }

    /// One number on screen and a second linked beside it.
    fn app_with_two_numbers() -> (tempfile::TempDir, App) {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path());
        let mut app = App::headless(dirs.clone(), crate::settings::Settings::default()).0;
        let second = crate::account::Account::detached(
            &dirs,
            crate::model::AccountId::parse("2").unwrap(),
            crate::settings::AccountSettings::default(),
        )
        .unwrap()
        .0;
        app.accounts.push(second);
        app.active = 0;
        app.page = Page::Chats;
        (root, app)
    }

    #[test]
    fn command_option_arrows_step_through_linked_numbers_and_wrap() {
        let (_root, mut app) = app_with_two_numbers();
        let ids: Vec<_> = app
            .accounts
            .iter()
            .map(|account| account.id.clone())
            .collect();
        let ctx = egui::Context::default();
        let modifiers = Modifiers::COMMAND | Modifiers::ALT;
        // With two numbers both arrows wrap to the other one.
        for (active, expected) in [(0, &ids[1]), (1, &ids[0])] {
            for key in [Key::ArrowRight, Key::ArrowLeft] {
                app.active = active;
                app.actions.clear();
                assert!(!press(&mut app, &ctx, key, modifiers));
                assert_eq!(app.actions, [Action::SwitchAccount(expected.clone())]);
            }
        }
    }

    #[test]
    fn command_option_arrows_need_a_second_number_that_is_not_being_added() {
        let (_root, mut single, _ids) = app_with_chats(1);
        let ctx = egui::Context::default();
        let modifiers = Modifiers::COMMAND | Modifiers::ALT;
        assert!(press(&mut single, &ctx, Key::ArrowRight, modifiers));
        assert!(
            single.actions.is_empty(),
            "one number has nothing to switch to"
        );
        let (_root, mut app) = app_with_two_numbers();
        app.adding_account = true;
        assert!(press(&mut app, &ctx, Key::ArrowRight, modifiers));
        assert!(
            app.actions.is_empty(),
            "a number being added keeps its Cancel"
        );
    }

    #[test]
    fn command_option_arrows_leave_dialogs_and_other_combinations_alone() {
        let (_root, mut app) = app_with_two_numbers();
        let ctx = egui::Context::default();
        app.dialog = Some(Dialog::Shortcuts);
        assert!(press(
            &mut app,
            &ctx,
            Key::ArrowRight,
            Modifiers::COMMAND | Modifiers::ALT
        ));
        app.dialog = None;
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::COMMAND] {
            assert!(press(&mut app, &ctx, Key::ArrowRight, modifiers));
        }
        assert!(
            !app.actions
                .iter()
                .any(|action| matches!(action, Action::SwitchAccount(_))),
            "{:?}",
            app.actions
        );
    }

    #[test]
    fn ctrl_shift_e_archives_and_unarchives_the_open_chat() {
        let (_root, mut app, ids) = app_with_chats(2);
        app.open_chat = Some(ids[1].clone());
        let ctx = egui::Context::default();
        for modifiers in ctrl_shift() {
            app.chats[1].archived = false;
            app.actions.clear();
            assert!(!press(&mut app, &ctx, Key::E, modifiers));
            assert_eq!(app.actions, [Action::SetArchived(ids[1].clone(), true)]);
            app.chats[1].archived = true;
            app.actions.clear();
            assert!(!press(&mut app, &ctx, Key::E, modifiers));
            assert_eq!(app.actions, [Action::SetArchived(ids[1].clone(), false)]);
        }
    }

    #[test]
    fn ctrl_e_edits_the_latest_own_editable_message() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        let now = crate::util::now();
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![
                    shortcut_message(&chat, "incoming", true, now),
                    shortcut_message(&chat, "own-older", false, now - 60),
                    shortcut_message(&chat, "own-latest", false, now - 10),
                ],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        assert_eq!(app.actions, [Action::Edit("own-latest".into())]);
    }

    #[test]
    fn ctrl_e_skips_messages_outside_the_edit_window() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        let now = crate::util::now();
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(
                    &chat,
                    "own-stale",
                    false,
                    now - crate::app::EDIT_WINDOW.as_secs() as i64 - 1,
                )],
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        assert!(app.actions.is_empty(), "nothing editable: no edit action");
    }

    #[test]
    fn ctrl_e_leaves_a_nonempty_composer_alone() {
        let (_root, mut app, ids) = app_with_chats(1);
        let chat = ids[0].clone();
        app.open_chat = Some(chat.clone());
        app.conversations.insert(
            chat.clone(),
            crate::app::Conversation {
                messages: vec![shortcut_message(&chat, "own", false, crate::util::now())],
                ..Default::default()
            },
        );
        app.composer = "draft".into();
        let ctx = egui::Context::default();
        assert!(press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        assert!(
            app.actions.is_empty(),
            "a draft must survive: no edit starts"
        );
    }

    #[test]
    fn ctrl_e_needs_an_open_chat_and_no_overlay() {
        let (_root, mut app, ids) = app_with_chats(1);
        let ctx = egui::Context::default();
        assert!(press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        assert!(app.actions.is_empty(), "no chat is open");
        app.open_chat = Some(ids[0].clone());
        app.dialog = Some(Dialog::Shortcuts);
        assert!(press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        app.dialog = None;
        app.page = Page::Settings;
        assert!(press(&mut app, &ctx, Key::E, Modifiers::COMMAND));
        app.page = Page::Chats;
        assert!(press(&mut app, &ctx, Key::E, Modifiers::NONE));
        assert!(app.actions.is_empty());
    }

    #[test]
    fn a_bracket_without_ctrl_and_shift_together_stays_typed() {
        let (_root, mut app, ids) = app_with_chats(3);
        app.open_chat = Some(ids[1].clone());
        let ctx = egui::Context::default();
        let typed = [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::COMMAND,
            Modifiers {
                ctrl: true,
                command: true,
                ..Modifiers::NONE
            },
            Modifiers {
                mac_cmd: true,
                command: true,
                ..Modifiers::NONE
            },
            Modifiers::ALT,
            Modifiers::ALT | Modifiers::SHIFT,
        ];
        for modifiers in typed {
            for key in [
                Key::OpenBracket,
                Key::OpenCurlyBracket,
                Key::CloseBracket,
                Key::CloseCurlyBracket,
            ] {
                app.actions.clear();
                let survived = press(&mut app, &ctx, key, modifiers);
                assert!(survived, "{key:?} with {modifiers:?} was consumed");
                assert!(
                    !app.actions
                        .iter()
                        .any(|action| matches!(action, Action::OpenChat(_))),
                    "{key:?} with {modifiers:?} switched chats"
                );
            }
        }
    }

    #[test]
    fn page_keys_scroll_the_open_chat_and_are_consumed() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        for (key, expected) in [
            (Key::PageUp, Action::ScrollPage(Scroll::PageUp)),
            (Key::PageDown, Action::ScrollPage(Scroll::PageDown)),
            (Key::Home, Action::ScrollPage(Scroll::Top)),
            (Key::End, Action::ScrollPage(Scroll::Bottom)),
        ] {
            app.actions.clear();
            let survived = press(&mut app, &ctx, key, Modifiers::NONE);
            assert!(!survived, "{key:?} reached the views");
            assert_eq!(
                app.actions,
                [expected],
                "{key:?} did not push the expected action"
            );
        }
    }

    /// The focused message list takes the arrows, Home, End and the page
    /// keys for its cursor; unfocused, the page keys still scroll.
    #[test]
    fn a_focused_message_list_takes_the_navigation_keys() {
        use crate::ui::list_nav::Step;
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let list = crate::ui::conversation::messages_list_id(&ids[0]);
        for (key, expected) in [
            (Key::ArrowUp, Step::Previous),
            (Key::ArrowDown, Step::Next),
            (Key::Home, Step::First),
            (Key::End, Step::Last),
            (Key::PageUp, Step::PageUp(8)),
            (Key::PageDown, Step::PageDown(8)),
        ] {
            app.actions.clear();
            ctx.memory_mut(|memory| memory.request_focus(list));
            let survived = press(&mut app, &ctx, key, Modifiers::NONE);
            assert!(!survived, "{key:?} reached the views");
            assert_eq!(app.actions, [Action::MessageCursor(expected)], "{key:?}");
        }
        // Shift+Home and the like are not list keys.
        app.actions.clear();
        ctx.memory_mut(|memory| memory.request_focus(list));
        assert!(press(&mut app, &ctx, Key::Home, Modifiers::SHIFT));
        assert!(app.actions.is_empty(), "{:?}", app.actions);
        // Unfocused, PgUp scrolls as before and the arrows are left alone.
        ctx.memory_mut(|memory| memory.surrender_focus(list));
        app.actions.clear();
        assert!(!press(&mut app, &ctx, Key::PageUp, Modifiers::NONE));
        assert_eq!(app.actions, [Action::ScrollPage(Scroll::PageUp)]);
        app.actions.clear();
        assert!(press(&mut app, &ctx, Key::ArrowDown, Modifiers::NONE));
        assert!(app.actions.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_messages_shortcut_focuses_the_list() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        assert!(!press(&mut app, &ctx, Key::Num2, COMMAND_SHIFT));
        assert_eq!(app.actions, [Action::FocusMessages]);
        app.actions.clear();
        assert!(press(&mut app, &ctx, Key::Num2, Modifiers::CTRL));
        assert!(app.actions.is_empty());
    }

    /// Ctrl+Alt+2 picks the second sidebar filter, and keeps working with
    /// a field focused: the combo types no characters to steal.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_filter_digits_pick_filters_even_while_typing() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let modifiers = Modifiers::COMMAND | Modifiers::ALT;
        assert!(!press(&mut app, &ctx, Key::Num2, modifiers));
        assert_eq!(
            app.actions,
            [Action::SetChatFilter(crate::model::ChatFilter::Unread)]
        );
        app.actions.clear();
        let field = egui::Id::new("composer-text");
        egui::widgets::text_edit::TextEditState::default().store(&ctx, field);
        ctx.memory_mut(|memory| memory.request_focus(field));
        assert!(!press(&mut app, &ctx, Key::Num2, modifiers));
        assert_eq!(
            app.actions,
            [Action::SetChatFilter(crate::model::ChatFilter::Unread)]
        );
    }

    /// Message focus and rail destinations never take extra modifiers.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_messages_shortcut_and_the_rail_keys_stay_apart() {
        let (_root, mut app, ids) = app_with_chats(2);
        app.link = crate::backend::LinkStatus::Connected;
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let messages = COMMAND_SHIFT;
        press(&mut app, &ctx, Key::Num2, messages);
        assert_eq!(app.actions, [Action::FocusMessages]);
        app.actions.clear();
        press(&mut app, &ctx, Key::Num2, messages | Modifiers::ALT);
        assert!(
            !app.actions.contains(&Action::FocusMessages),
            "{:?}",
            app.actions
        );
    }

    #[test]
    fn page_keys_leave_shift_and_ctrl_combinations_alone() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        for (key, modifiers) in [
            (Key::Home, Modifiers::SHIFT),
            (Key::PageUp, Modifiers::SHIFT),
            (Key::Home, Modifiers::COMMAND),
        ] {
            app.actions.clear();
            let survived = press(&mut app, &ctx, key, modifiers);
            assert!(survived, "{key:?} with {modifiers:?} was consumed");
            assert!(app.actions.is_empty(), "{key:?} with {modifiers:?} acted");
        }
        // Ctrl+End (Cmd+End on macOS) still jumps to the newest message.
        app.actions.clear();
        let survived = press(&mut app, &ctx, Key::End, Modifiers::COMMAND);
        assert!(!survived);
        assert_eq!(app.actions, [Action::ScrollToBottom]);
    }

    #[test]
    fn option_tab_stays_with_a_focused_text_field() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let field = egui::Id::new("composer-text");
        egui::widgets::text_edit::TextEditState::default().store(&ctx, field);
        ctx.memory_mut(|memory| memory.request_focus(field));
        let survived = press(&mut app, &ctx, Key::Tab, Modifiers::ALT);
        assert!(survived, "a text field keeps Option+Tab");
        assert_eq!(app.flat_group_ui.jump, None);
    }

    #[test]
    fn menu_group_jump_routes_like_the_key() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "view-next-group"),
            [Action::JumpGroup(true)]
        );
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "view-previous-group"),
            [Action::JumpGroup(false)]
        );
        // The flat list has no groups to jump between.
        let ctx = egui::Context::default();
        app.apply(Action::ToggleListLayout, &ctx);
        assert!(app.list_is_flat());
        assert!(menu_actions(&app, &egui::Context::default(), "view-next-group").is_empty());
        assert!(menu_actions(&app, &egui::Context::default(), "view-previous-group").is_empty());
    }

    #[test]
    fn shift_command_g_queues_a_fold_toggle() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let survived = press(&mut app, &ctx, Key::G, COMMAND_SHIFT);
        assert!(!survived);
        assert_eq!(app.actions, [Action::ToggleFoldAllGroups]);
        // Plain Cmd+G still switches the list layout.
        app.actions.clear();
        let survived = press(&mut app, &ctx, Key::G, Modifiers::COMMAND);
        assert!(!survived);
        assert_eq!(app.actions, [Action::ToggleListLayout]);
    }

    #[test]
    fn group_jump_waits_for_the_grouped_list() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        // Search results replace the headings: no jump queues, by key or menu.
        app.search = "Alice".into();
        let survived = press(&mut app, &ctx, Key::Tab, Modifiers::ALT);
        assert!(survived, "search results own the sidebar");
        assert_eq!(app.flat_group_ui.jump, None);
        assert!(menu_actions(&app, &egui::Context::default(), "view-next-group").is_empty());
        // Back on the grouped list, both routes queue again.
        app.search.clear();
        assert_eq!(
            menu_actions(&app, &egui::Context::default(), "view-next-group"),
            [Action::JumpGroup(true)]
        );
        let survived = press(&mut app, &ctx, Key::Tab, Modifiers::ALT);
        assert!(!survived);
        assert_eq!(app.flat_group_ui.jump, Some(true));
    }

    #[test]
    fn option_tab_queues_a_group_jump() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let survived = press(&mut app, &ctx, Key::Tab, Modifiers::ALT);
        assert!(!survived);
        assert_eq!(app.flat_group_ui.jump, Some(true));
        let survived = press(&mut app, &ctx, Key::Tab, Modifiers::ALT | Modifiers::SHIFT);
        assert!(!survived);
        assert_eq!(app.flat_group_ui.jump, Some(false));
        // Plain and Ctrl+Tab never queue a jump: focus traversal and chat
        // switching own them.
        app.flat_group_ui.jump = None;
        press(&mut app, &ctx, Key::Tab, Modifiers::NONE);
        press(&mut app, &ctx, Key::Tab, Modifiers::COMMAND);
        assert_eq!(app.flat_group_ui.jump, None);
    }

    #[test]
    fn command_arrows_jump_to_the_end_and_the_oldest_loaded() {
        let (_root, mut app, ids) = app_with_chats(1);
        app.open_chat = Some(ids[0].clone());
        let ctx = egui::Context::default();
        let survived = press(&mut app, &ctx, Key::ArrowDown, Modifiers::COMMAND);
        assert!(!survived);
        assert_eq!(app.actions, [Action::ScrollToBottom]);
        app.actions.clear();
        let survived = press(&mut app, &ctx, Key::ArrowUp, Modifiers::COMMAND);
        assert!(!survived);
        assert_eq!(app.actions, [Action::ScrollPage(Scroll::Top)]);
    }

    #[test]
    fn ctrl_end_and_home_end_leave_a_field_with_text_alone() {
        // No field focused, or an empty composer: the keys scroll the chat.
        assert!(jump_keys_reach_chat(false, false, false));
        assert!(jump_keys_reach_chat(true, true, true));
        // A composer with text, or any other field (search, dialogs): the
        // keys move the text cursor (#456).
        assert!(!jump_keys_reach_chat(true, true, false));
        assert!(!jump_keys_reach_chat(true, false, true));
        assert!(!jump_keys_reach_chat(true, false, false));
    }

    #[test]
    fn page_keys_do_nothing_without_an_open_chat_a_dialog_or_off_the_chats_page() {
        let (_root, mut app, ids) = app_with_chats(1);
        let ctx = egui::Context::default();
        let keys = [Key::PageUp, Key::PageDown, Key::Home, Key::End];
        // No chat open.
        for key in keys {
            app.actions.clear();
            assert!(
                press(&mut app, &ctx, key, Modifiers::NONE),
                "{key:?} survived with no chat open"
            );
            assert!(app.actions.is_empty());
        }
        app.open_chat = Some(ids[0].clone());
        // A dialog is open.
        app.dialog = Some(Dialog::Shortcuts);
        for key in keys {
            app.actions.clear();
            assert!(press(&mut app, &ctx, key, Modifiers::NONE));
            assert!(app.actions.is_empty());
        }
        app.dialog = None;
        // Off the Chats page.
        app.page = Page::Settings;
        for key in keys {
            app.actions.clear();
            assert!(press(&mut app, &ctx, key, Modifiers::NONE));
            assert!(app.actions.is_empty());
        }
    }
}
