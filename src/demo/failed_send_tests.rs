//! A message that never went out: the footer says why when a retry cannot
//! help (too long for the network, refused for good), and the message can
//! always be discarded here, its text coming back rather than being lost.
//! Synthetic text only.

use super::tests::{frame_with, render};
use super::*;
use crate::backend::Event;

const FAILED: &str = "never-sent";

/// A synthetic draft of about 4,000 characters: over Discord's 2,000.
fn long_text() -> String {
    (1..=60)
        .map(|n| {
            format!("Synthetic paragraph {n} about the summer rota and the shared calendar.\n")
        })
        .collect()
}

/// The demo, with the open chat turned into a bridged chat of `network`
/// whose capabilities come from `capabilities` (the Server's JSON), and a
/// failed outgoing `text` at its end. The events sender stands in for the
/// bridge's later refreshes.
fn bridged(
    network: &str,
    capabilities: serde_json::Value,
    text: &str,
    refused: bool,
) -> (
    App,
    std::sync::mpsc::Sender<Event>,
    tempfile::TempDir,
    String,
    Message,
) {
    let root = tempfile::tempdir().unwrap();
    let (mut app, events) = App::headless(
        crate::paths::AppDirs::under(root.path()),
        crate::settings::Settings::default(),
    );
    populate(&mut app);
    let chat = app.open_chat.clone().expect("the demo opens a chat");
    let known = app.chats.iter_mut().find(|c| c.id == chat).unwrap();
    known.backend_account = Some("synthetic-account".into());
    known.backend_origin = Some("http://127.0.0.1:23374".into());
    known.backend_network = Some(network.into());
    known.network = Some(network.into());
    known.mutation_capabilities = serde_json::from_value(capabilities).unwrap();
    let mut failed = message(
        &chat,
        FAILED,
        true,
        crate::util::now() - 60,
        Content::text(text),
    );
    failed.status = Delivery::Failed;
    if refused {
        // The bridge's FAIL_PERMANENT, as the message carries it.
        let mut wire = serde_json::to_value(&failed).unwrap();
        wire["refused"] = true.into();
        failed = serde_json::from_value(wire).unwrap();
    }
    app.conversations
        .get_mut(&chat)
        .unwrap()
        .messages
        .push(failed.clone());
    app.scroll_to_bottom = true;
    (app, events, root, chat, failed)
}

fn texts(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    render(app, ctx);
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 780.0),
            )),
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

/// Accessible labels and centres, and the text the frame copied.
fn nodes(app: &mut App, ctx: &egui::Context) -> Vec<(String, egui::Pos2)> {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 780.0),
            )),
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    let scale = ctx.pixels_per_point() as f64;
    output
        .platform_output
        .accesskit_update
        .map(|tree| {
            tree.nodes
                .iter()
                .filter_map(|(_, node)| {
                    let label = node.label()?.to_owned();
                    let bounds = node.bounds()?;
                    Some((
                        label,
                        egui::pos2(
                            ((bounds.x0 + bounds.x1) / 2.0 / scale) as f32,
                            ((bounds.y0 + bounds.y1) / 2.0 / scale) as f32,
                        ),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Clicks at `pos` and returns the text copied while the click lands.
fn click(app: &mut App, ctx: &egui::Context, pos: egui::Pos2) -> Vec<String> {
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut copied = Vec::new();
    for events in [
        vec![egui::Event::PointerMoved(pos), press(true)],
        vec![press(false)],
        Vec::new(),
        Vec::new(),
    ] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1180.0, 780.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                app.background_frame(&ctx);
                app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        copied.extend(output.platform_output.commands.into_iter().filter_map(
            |command| match command {
                egui::OutputCommand::CopyText(text) => Some(text),
                _ => None,
            },
        ));
    }
    copied
}

/// A message over the network's length limit says so in the footer and
/// offers no "Try again": sending the same text again fails the same way.
/// Discord's 2,000 holds when the bridge reports no limit; a limit the
/// bridge reports wins.
#[test]
fn a_message_too_long_for_its_network_says_so_and_offers_no_retry() {
    let (mut app, _events, _root, _, _) =
        bridged("Discord", serde_json::json!({}), &long_text(), false);
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let shown = texts(&mut app, &ctx);
    assert!(
        shown
            .iter()
            .any(|text| text == "Not sent: too long for Discord (2000 characters)"),
        "{shown:?}"
    );
    assert!(
        !shown.iter().any(|text| text.contains("Try again")),
        "{shown:?}"
    );

    let text = "Synthetic note. ".repeat(30);
    let (mut app, _events, _root, _, _) = bridged(
        "Telegram",
        serde_json::json!({"maxTextLength": 300}),
        &text,
        false,
    );
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let shown = texts(&mut app, &ctx);
    assert!(
        shown
            .iter()
            .any(|text| text == "Not sent: too long for Telegram (300 characters)"),
        "{shown:?}"
    );
}

/// A failure that sending again can fix keeps "Try again": a short text,
/// within the limit, that the bridge did not refuse for good.
#[test]
fn a_retriable_failure_keeps_try_again() {
    let (mut app, _events, _root, _, _) = bridged(
        "Discord",
        serde_json::json!({}),
        "Synthetic short note.",
        false,
    );
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let shown = texts(&mut app, &ctx);
    assert!(
        shown.iter().any(|text| text == "Not sent · Try again"),
        "{shown:?}"
    );
}

/// The bridge refused the message for good (FAIL_PERMANENT): the footer
/// says it was not sent and offers no retry that cannot work.
#[test]
fn a_message_the_network_refused_for_good_offers_no_retry() {
    let (mut app, _events, _root, _, _) = bridged(
        "Discord",
        serde_json::json!({}),
        "Synthetic short note.",
        true,
    );
    let ctx = egui::Context::default();
    app.attach(&ctx);
    let shown = texts(&mut app, &ctx);
    assert!(shown.iter().any(|text| text == "Not sent"), "{shown:?}");
    assert!(
        !shown.iter().any(|text| text.contains("Try again")),
        "{shown:?}"
    );
}

/// A message that never went out has nothing to delete on the network: its
/// menu offers Discard instead of Delete for everyone or Delete for me.
/// Discarding removes it here at once, puts its text back in an empty
/// composer, and it stays gone when the bridge lists its copy again.
#[test]
fn a_message_that_was_never_sent_can_be_discarded_and_its_text_comes_back() {
    let text = long_text();
    let (mut app, events, _root, chat, failed) = bridged(
        "Discord",
        serde_json::json!({"delete": 2, "deleteForMe": true, "deleteMaxAge": 86400}),
        &text,
        false,
    );
    app.backend.record_demo_commands();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    app.open_message_menu = Some(FAILED.into());
    render(&mut app, &ctx);
    let menu = nodes(&mut app, &ctx);
    for server in ["Delete for everyone", "Delete for me"] {
        assert!(
            !menu.iter().any(|(label, _)| label == server),
            "{server} cannot remove a message the network never got"
        );
    }
    let discard = menu
        .iter()
        .find(|(label, _)| label == "Discard")
        .map(|(_, pos)| *pos)
        .expect("the menu offers Discard");
    click(&mut app, &ctx, discard);
    assert!(
        app.conversations[&chat].message(FAILED).is_none(),
        "discarded at once"
    );
    assert_eq!(app.composer, text, "its text comes back to the composer");
    assert!(
        !app.backend
            .take_demo_commands()
            .iter()
            .any(|command| matches!(
                command,
                crate::backend::Command::DeleteLocal { .. }
                    | crate::backend::Command::Revoke { .. }
                    | crate::backend::Command::SendText { .. }
            )),
        "nothing goes to the network"
    );
    // The bridge keeps its failed copy and lists it again on a refresh.
    events
        .send(Event::Messages {
            chat: chat.clone(),
            messages: vec![failed],
            older: false,
            complete: false,
        })
        .unwrap();
    render(&mut app, &ctx);
    assert!(
        app.conversations[&chat].message(FAILED).is_none(),
        "a discarded message stays gone"
    );
}

/// With a draft in the composer, discarding never replaces it: the
/// message's text goes to the clipboard instead, and the message is gone.
#[test]
fn discarding_beside_a_draft_copies_the_text_and_keeps_the_draft() {
    let text = "Synthetic short note.";
    let (mut app, _events, _root, chat, _) = bridged("Discord", serde_json::json!({}), text, true);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    app.composer = "Keep this draft".into();
    app.open_message_menu = Some(FAILED.into());
    render(&mut app, &ctx);
    let discard = nodes(&mut app, &ctx)
        .into_iter()
        .find(|(label, _)| label == "Discard")
        .map(|(_, pos)| pos)
        .expect("the menu offers Discard");
    let copied = click(&mut app, &ctx, discard);
    assert!(app.conversations[&chat].message(FAILED).is_none());
    assert_eq!(app.composer, "Keep this draft");
    assert_eq!(copied, vec![text.to_owned()]);
    frame_with(&mut app, &ctx, Vec::new());
}
