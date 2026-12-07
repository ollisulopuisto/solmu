//! One entry point for one chat or a local separate-send audience.
use crate::{
    app::App,
    i18n::{gettext, ngettext},
    model::{Action, Dialog},
};
use std::sync::mpsc;
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let mut draft = std::mem::take(&mut app.new_message);
    if let Some(rx) = &draft.picker {
        match rx.try_recv() {
            Ok(files) => {
                draft.files.extend(files);
                draft.picker = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => draft.picker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    ui.heading(gettext(locale, "New message"));
    ui.label(gettext(locale,"One recipient opens a chat. Several recipients receive separate messages, not a network group."));
    ui.add(
        egui::TextEdit::singleline(&mut app.new_chat_search)
            .hint_text(gettext(locale, "Search contacts or groups"))
            .desired_width(f32::INFINITY),
    );
    egui::ScrollArea::vertical()
        .id_salt("new-message-body")
        .max_height((ui.ctx().content_rect().height() - 260.0).max(120.0))
        .show(ui, |ui| {
            let needle = crate::util::search_key(&app.new_chat_search);
            let mut choices: Vec<_> = app
                .chats
                .iter()
                .filter(|chat| {
                    chat.can_send()
                        && !chat.locked
                        && chat.backend_origin.is_some()
                        && chat.backend_account.is_some()
                        && (needle.is_empty()
                            || crate::util::search_key(&app.chat_title(chat)).contains(&needle))
                })
                .map(|chat| {
                    (
                        super::flat_groups::member(app, chat),
                        chat.network
                            .as_ref()
                            .filter(|name| !name.is_empty())
                            .map_or_else(
                                || app.chat_title(chat),
                                |network| format!("{} · {network}", app.chat_title(chat)),
                            ),
                    )
                })
                .collect();
            choices.sort_by(|a, b| a.1.cmp(&b.1));
            egui::ScrollArea::vertical()
                .id_salt("new-message-recipients")
                .max_height(190.0)
                .show(ui, |ui| {
                    for (member, title) in choices {
                        let mut selected = draft.members.contains(&member);
                        if ui.checkbox(&mut selected, title).changed() {
                            if selected {
                                if draft.members.len() < 50 {
                                    draft.members.push(member);
                                }
                            } else {
                                draft.members.retain(|known| known != &member);
                            }
                        }
                    }
                });
            // Keep the original single-contact/self route, including contacts without
            // an existing bridge chat. It never discards a prepared audience draft.
            if draft.members.is_empty() && draft.text.is_empty() && draft.files.is_empty() {
                ui.collapsing(gettext(locale, "Open a contact chat"), |ui| {
                    if app.offers_self(&needle) {
                        super::chats::self_row(app, ui);
                    }
                    for contact in super::dialogs::contact_choices(app, &needle) {
                        ui.push_id(&contact.id, |ui| {
                            super::chats::contact_row(app, ui, &contact)
                        });
                    }
                });
            }
            let mut remove_member = None;
            ui.horizontal_wrapped(|ui| {
                for (index, member) in draft.members.iter().enumerate() {
                    let name = app
                        .chats
                        .iter()
                        .find(|chat| {
                            !chat.locked && super::flat_groups::member(app, chat) == *member
                        })
                        .map(|chat| app.chat_title(chat))
                        .unwrap_or_else(|| gettext(locale, "Unavailable chat").into_owned());
                    if ui
                        .button(format!("{name} ×"))
                        .on_hover_text(gettext(locale, "Remove recipient"))
                        .clicked()
                    {
                        remove_member = Some(index);
                    }
                }
            });
            if let Some(index) = remove_member {
                draft.members.remove(index);
            }
            ui.label(
                ngettext(
                    locale,
                    "{count} recipient selected",
                    "{count} recipients selected",
                    draft.members.len() as u32,
                )
                .replace("{count}", &draft.members.len().to_string()),
            );
            ui.add(
                egui::TextEdit::multiline(&mut draft.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text(gettext(locale, "Write a message…")),
            );
            let mut remove = None;
            for (index, path) in draft.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    if crate::app::Pending::is_picture_file(path) {
                        let image = super::widgets::file_image(ui, path);
                        ui.add(image.fit_to_exact_size(egui::vec2(64.0, 48.0)));
                    }
                    ui.add(
                        egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy())
                            .wrap(),
                    );
                    if ui.button(gettext(locale, "Remove")).clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                draft.files.remove(index);
            }
            if ui
                .add_enabled(
                    draft.picker.is_none(),
                    egui::Button::new(gettext(locale, "Add attachments…")),
                )
                .clicked()
            {
                let (tx, rx) = mpsc::channel();
                let ctx = ui.ctx().clone();
                let title = gettext(locale, "Choose attachments").into_owned();
                if std::thread::Builder::new()
                    .name("audience-file-picker".into())
                    .spawn(move || {
                        let paths = rfd::FileDialog::new()
                            .set_title(title)
                            .pick_files()
                            .unwrap_or_default();
                        let _ = tx.send(paths);
                        ctx.request_repaint();
                    })
                    .is_ok()
                {
                    draft.picker = Some(rx);
                }
            }
            if draft.members.len() > 1 {
                ui.checkbox(
                    &mut draft.keep,
                    gettext(locale, "Save this audience for 7 days without use"),
                );
                if draft.keep {
                    ui.add(
                        egui::TextEdit::singleline(&mut draft.name)
                            .hint_text(gettext(locale, "Audience name")),
                    );
                }
            }
            if let Some(notice) = &draft.notice {
                ui.colored_label(ui.visuals().warn_fg_color, notice);
            }
        });
    let mut done = false;
    ui.horizontal_wrapped(|ui| {
        let label = if draft.members.is_empty() {
            gettext(locale, "Choose recipients").into_owned()
        } else if draft.members.len() == 1 {
            gettext(locale, "Open chat").into_owned()
        } else {
            ngettext(
                locale,
                "Send to {count} chat",
                "Send to {count} chats",
                draft.members.len() as u32,
            )
            .replace("{count}", &draft.members.len().to_string())
        };
        let ready = !draft.members.is_empty()
            && draft.picker.is_none()
            && (draft.members.len() == 1
                || !draft.text.trim().is_empty()
                || !draft.files.is_empty());
        if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
            if draft.members.len() == 1 {
                let member = &draft.members[0];
                if member.account != app.account().id.0
                    || !app.chats.iter().any(|chat| {
                        super::flat_groups::member(app, chat) == *member
                            && chat.can_send()
                            && !chat.locked
                    })
                {
                    draft.notice = Some(
                        gettext(locale, "Selected chat unavailable. Nothing was changed.")
                            .into_owned(),
                    );
                } else {
                    app.actions.push(Action::PrepareNewMessage {
                        member: member.clone(),
                        text: draft.text.clone(),
                        files: draft.files.clone(),
                    });
                }
            } else {
                let mut compose = super::ghost_groups::Compose {
                    group: None,
                    members: draft.members.clone(),
                    name: draft.name.clone(),
                    keep: draft.keep,
                    text: draft.text.clone(),
                    files: draft.files.clone(),
                    notice: None,
                    from_selection: false,
                };
                if super::ghost_groups::submit(app, &mut compose) {
                    done = true;
                    app.actions.push(Action::CloseDialog);
                } else {
                    draft.notice = compose.notice;
                }
            }
        }
        ui.menu_button(gettext(locale, "Other actions"), |ui| {
            if ui.button(gettext(locale, "New group")).clicked() {
                app.actions.push(Action::StartNewGroup);
                ui.close();
            }
            if ui.button(gettext(locale, "Add contact")).clicked() {
                app.actions.push(Action::ShowDialog(Dialog::NewContact));
                ui.close();
            }
        });
    });
    if !done {
        app.new_message = draft;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merged::{Member as Linked, Person};
    use crate::model::{Chat, ChatKind};
    use egui::accesskit::{self, Role};

    struct Node {
        id: accesskit::NodeId,
        label: String,
        role: Role,
        rect: egui::Rect,
    }

    fn chat(id: &str, name: &str, network: &str, activity: i64) -> Chat {
        Chat {
            kind: ChatKind::Direct,
            backend_origin: Some("local".into()),
            backend_account: Some(network.to_lowercase()),
            backend_network: Some(network.into()),
            network: Some(network.into()),
            last_activity: activity,
            ..Chat::new(id.into(), name.into())
        }
    }

    /// Ada is linked across WhatsApp and Telegram; Bob has one chat.
    fn dialog() -> (tempfile::TempDir, App, egui::Context) {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, _events) = App::headless(
            crate::paths::AppDirs::under(directory.path()),
            crate::settings::Settings::default(),
        );
        let wa = chat("ada-wa", "Ada Lovelace", "WhatsApp", 300);
        let tg = chat("ada-tg", "Ada L", "Telegram", 250);
        let bob = chat("bob-wa", "Bob Byron", "WhatsApp", 200);
        app.settings.beeper.people = vec![Person {
            name: "Ada".into(),
            members: vec![Linked::of(&wa).unwrap(), Linked::of(&tg).unwrap()],
            primary: None,
        }];
        app.chats = vec![wa, tg, bob];
        app.dialog = Some(Dialog::NewChat);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        (directory, app, ctx)
    }

    fn member(app: &App, id: &str) -> crate::flat_groups::Member {
        let chat = app.chats.iter().find(|chat| chat.id == id).unwrap();
        crate::ui::flat_groups::member(app, chat)
    }

    /// One frame of the dialog; the labelled accessibility nodes it made.
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<Node> {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 700.0),
                )),
                events,
                ..Default::default()
            },
            |ui| show(app, ui),
        );
        output.textures_delta.clear();
        let scale = f64::from(ctx.pixels_per_point());
        output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(id, node)| {
                        let label = node.label().or_else(|| node.value())?.to_owned();
                        let bounds = node.bounds()?;
                        let rect = egui::Rect::from_min_max(
                            egui::pos2((bounds.x0 / scale) as f32, (bounds.y0 / scale) as f32),
                            egui::pos2((bounds.x1 / scale) as f32, (bounds.y1 / scale) as f32),
                        );
                        Some(Node {
                            id: *id,
                            label,
                            role: node.role(),
                            rect,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn settle(app: &mut App, ctx: &egui::Context) -> Vec<Node> {
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = frame(app, ctx, Vec::new());
        }
        nodes
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// Gives keyboard focus to the list of chats, as Tab or a screen reader
    /// would.
    fn focus_list(app: &mut App, ctx: &egui::Context) {
        let nodes = settle(app, ctx);
        let list = nodes
            .iter()
            .find(|node| node.role == Role::ListBox)
            .unwrap_or_else(|| {
                panic!(
                    "no list of chats to focus in {:?}",
                    nodes
                        .iter()
                        .map(|node| (&node.label, node.role))
                        .collect::<Vec<_>>()
                )
            })
            .id;
        frame(
            app,
            ctx,
            vec![egui::Event::AccessKitActionRequest(
                accesskit::ActionRequest {
                    action: accesskit::Action::Focus,
                    target_node: list,
                    target_tree: accesskit::TreeId::ROOT,
                    data: None,
                },
            )],
        );
        settle(app, ctx);
    }

    fn opened(app: &App) -> Vec<String> {
        app.actions
            .iter()
            .filter_map(|action| match action {
                Action::PrepareNewMessage { member, .. } => Some(member.chat.clone()),
                _ => None,
            })
            .collect()
    }

    /// A person linked across two networks is one row, not one per network.
    #[test]
    fn a_linked_person_is_one_row() {
        let (_dir, mut app, ctx) = dialog();
        let nodes = settle(&mut app, &ctx);
        let rows: Vec<_> = nodes
            .iter()
            .filter(|node| {
                node.label.contains("Ada")
                    && matches!(node.role, Role::ListBoxOption | Role::CheckBox)
            })
            .map(|node| (&node.label, node.role))
            .collect();
        assert_eq!(rows.len(), 1, "Ada's rows: {rows:?}");
        assert!(
            nodes
                .iter()
                .any(|node| node.role == Role::ListBoxOption && node.label.contains("Bob")),
            "Bob has his own row"
        );
    }

    /// A click on a row opens that chat; nothing is selected.
    #[test]
    fn a_click_on_a_row_opens_its_chat() {
        let (_dir, mut app, ctx) = dialog();
        let nodes = settle(&mut app, &ctx);
        let row = nodes
            .iter()
            .find(|node| node.role == Role::ListBoxOption && node.label.contains("Bob"))
            .map(|node| node.rect);
        assert!(row.is_some(), "Bob's row is drawn");
        let row = row.unwrap();
        let pos = egui::pos2(row.left() + row.width() * 0.6, row.center().y);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                &ctx,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert_eq!(opened(&app), ["bob-wa"]);
        assert!(app.new_message.members.is_empty());
    }

    /// Enter opens the row under the list's cursor; the arrows move it.
    #[test]
    fn enter_opens_the_current_row() {
        let (_dir, mut app, ctx) = dialog();
        focus_list(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Enter)]);
        assert_eq!(opened(&app), ["ada-wa"], "the first row is Ada's");
        app.actions.clear();
        frame(&mut app, &ctx, vec![key(egui::Key::ArrowDown)]);
        frame(&mut app, &ctx, vec![key(egui::Key::Enter)]);
        assert_eq!(opened(&app), ["bob-wa"]);
        assert!(app.new_message.members.is_empty());
    }

    /// Space selects the current row and, pressed again, clears it, without
    /// opening anything.
    #[test]
    fn space_toggles_the_selection() {
        let (_dir, mut app, ctx) = dialog();
        focus_list(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Space)]);
        let ada = member(&app, "ada-wa");
        assert_eq!(app.new_message.members, [ada]);
        settle(&mut app, &ctx);
        frame(&mut app, &ctx, vec![key(egui::Key::Space)]);
        assert!(app.new_message.members.is_empty());
        assert!(opened(&app).is_empty(), "Space never opens a chat");
    }

    /// The message field, and the note on separate copies, appear only once
    /// two or more recipients are selected.
    #[test]
    fn the_message_area_waits_for_two_recipients() {
        let (_dir, mut app, ctx) = dialog();
        for count in 0..=2 {
            app.new_message.members = ["ada-wa", "bob-wa"][..count]
                .iter()
                .map(|id| member(&app, id))
                .collect();
            let nodes = settle(&mut app, &ctx);
            let field = nodes
                .iter()
                .any(|node| node.role == Role::MultilineTextInput);
            let note = nodes.iter().any(|node| node.label.contains("own copy"));
            assert_eq!(field, count >= 2, "message field with {count} selected");
            assert_eq!(
                note,
                count >= 2,
                "separate-copies note with {count} selected"
            );
        }
    }
}
