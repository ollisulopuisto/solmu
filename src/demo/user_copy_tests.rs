//! Sign-in, connection and delete-for-everyone copy, as the user reads it:
//! what happens to their messages and what they can do, never how Solmu
//! talks to Beeper. Rendered from synthetic demo states only.

use super::tests::render;
use super::*;
use crate::backend::LinkStatus;

/// Words that describe Solmu's plumbing rather than the user's messages.
const JARGON: [&str; 13] = [
    "endpoint",
    "endpoints",
    "server",
    "api",
    "token",
    "tokens",
    "client",
    "bridge",
    "bridges",
    "loopback",
    "tunnel",
    "transport",
    "cache",
];

fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => out.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, out)),
        _ => {}
    }
}

/// Runs one frame with `events` and returns every text it painted, with
/// where it was painted.
fn frame(
    app: &mut App,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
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
    let mut out = Vec::new();
    for clipped in &output.shapes {
        texts(&clipped.shape, &mut out);
    }
    out
}

fn drawn(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    frame(app, ctx, Vec::new())
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

/// The plumbing words in `text`, matched as whole words.
fn jargon(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|word| JARGON.contains(&word.as_str()))
        .collect()
}

fn assert_no_jargon(texts: &[String]) {
    for text in texts {
        assert!(jargon(text).is_empty(), "jargon in {text:?}");
    }
}

/// The sign-in screen with `link`, and no chats yet.
fn login(link: Option<LinkStatus>) -> (App, egui::Context) {
    let mut app = tests::app();
    apply_flags(&mut app, Some("login"));
    // Past the media tools card, which opens the first launch.
    app.settings.media_tools_onboarding_done = true;
    if let Some(link) = link {
        app.link = link;
    }
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    (app, ctx)
}

#[test]
fn the_sign_in_screen_names_the_beeper_account_without_a_slogan() {
    let (mut app, ctx) = login(None);
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn.iter().any(|text| text == "Sign in with Beeper"),
        "{drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .any(|text| text == "You’re signed out of Beeper."),
        "{drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("One client")),
        "{drawn:?}"
    );
    // Nothing reconnects a signed-out account by itself.
    assert!(
        !drawn.iter().any(|text| text.contains("Reconnecting")),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

#[test]
fn the_sign_in_screen_says_it_is_connecting_to_beeper() {
    let (mut app, ctx) = login(Some(LinkStatus::Connecting));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn.iter().any(|text| text == "Connecting to Beeper…"),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

/// Raw transport failure, as the backend words it.
const UNREACHABLE: &str = "Beeper chat refresh failed: transport failed before an HTTP response. Check the existing API endpoint and local network/TLS settings";

#[test]
fn the_sign_in_screen_offline_says_what_happens_and_why() {
    let (mut app, ctx) = login(Some(LinkStatus::Disconnected {
        reason: UNREACHABLE.into(),
    }));
    let drawn = drawn(&mut app, &ctx);
    // No messages to send here: the chats are what is waiting.
    assert!(
        drawn
            .iter()
            .any(|text| text == "Offline. Your chats will load when Solmu reconnects."),
        "{drawn:?}"
    );
    // A known cause is visible, not hover-only.
    assert!(
        drawn
            .iter()
            .any(|text| text == "Solmu can’t reach Beeper. Make sure Beeper is running."),
        "{drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("refresh failed")),
        "the technical reason stays out of the screen: {drawn:?}"
    );
    assert_no_jargon(&drawn);
}

#[test]
fn the_sign_in_screen_failure_says_what_to_do() {
    let (mut app, ctx) = login(Some(LinkStatus::Failed(
        "Beeper endpoint must use HTTPS, except loopback HTTP".into(),
    )));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Can’t connect to your Beeper account."),
        "{drawn:?}"
    );
    // The address setting is the known cause, so the guidance names it
    // and does not guess at another one.
    assert!(
        drawn
            .iter()
            .any(|text| text == "The Beeper address in Settings isn’t valid."),
        "{drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("Beeper is running")),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

#[test]
fn an_unknown_failure_guesses_no_cause_and_offers_its_details() {
    let (mut app, ctx) = login(Some(LinkStatus::Failed(
        "unexpected state 42 from the token bridge".into(),
    )));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Can’t connect to your Beeper account."),
        "{drawn:?}"
    );
    for guess in ["running", "restart", "Settings"] {
        assert!(
            !drawn.iter().any(|text| text.contains(guess)),
            "no guessed cause ({guess}): {drawn:?}"
        );
    }
    assert!(drawn.iter().any(|text| text == "Details"), "{drawn:?}");
    assert!(
        !drawn.iter().any(|text| text.contains("state 42")),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

#[test]
fn a_rejected_sign_in_says_to_sign_in_again() {
    let (mut app, ctx) = login(Some(LinkStatus::Disconnected {
        reason: "Beeper accounts unavailable: Beeper API GET returned 401 Unauthorized".into(),
    }));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Beeper didn’t accept the saved sign-in. Sign in again."),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

/// The accessibility tree's node for the visible control `label`.
fn node(app: &mut App, ctx: &egui::Context, label: &str) -> Option<egui::accesskit::NodeId> {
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
        .platform_output
        .accesskit_update?
        .nodes
        .into_iter()
        .find(|(_, node)| node.label() == Some(label))
        .map(|(id, _)| id)
}

/// Opens the Details control as a keyboard or screen reader user does:
/// focus it through the accessibility tree, then press Enter. No hover.
fn open_details(app: &mut App, ctx: &egui::Context) -> Vec<String> {
    ctx.enable_accesskit();
    let target = node(app, ctx, "Details").expect("a Details control in the tree");
    frame(
        app,
        ctx,
        vec![egui::Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Focus,
                target_node: target,
                target_tree: egui::accesskit::TreeId::ROOT,
                data: None,
            },
        )],
    );
    frame(
        app,
        ctx,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(app, ctx, Vec::new());
    drawn(app, ctx)
}

#[test]
fn the_sign_in_failure_details_open_without_hover() {
    let (mut app, ctx) = login(Some(LinkStatus::Failed(
        "unexpected state 42 from the token bridge".into(),
    )));
    let drawn = open_details(&mut app, &ctx);
    assert!(
        drawn.iter().any(|text| text.contains("state 42")),
        "{drawn:?}"
    );
}

/// The demo with chats and `link`, and the banner's texts.
fn banner(link: LinkStatus) -> (App, egui::Context) {
    let mut app = tests::app();
    apply_flags(&mut app, Some("offline"));
    app.link = link;
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    (app, ctx)
}

#[test]
fn the_offline_banner_leads_with_what_happens_to_messages() {
    let (mut app, ctx) = banner(LinkStatus::Disconnected {
        reason: "stream ended".into(),
    });
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Offline. Messages can’t be sent until Solmu reconnects."),
        "{drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("stream ended")),
        "the reason is not in the banner itself: {drawn:?}"
    );
}

#[test]
fn the_offline_banner_details_open_without_hover() {
    let (mut app, ctx) = banner(LinkStatus::Disconnected {
        reason: "stream ended".into(),
    });
    let drawn = open_details(&mut app, &ctx);
    assert!(
        drawn.iter().any(|text| text.contains("stream ended")),
        "{drawn:?}"
    );
}

#[test]
fn the_failed_banner_says_what_to_do_without_jargon() {
    let (mut app, ctx) = banner(LinkStatus::Failed(
        "Beeper endpoint must use HTTPS, except loopback HTTP".into(),
    ));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Can’t connect to your Beeper account."),
        "{drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .any(|text| text == "The Beeper address in Settings isn’t valid."),
        "{drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("Beeper is running")),
        "no guessed cause: {drawn:?}"
    );
    assert!(
        !drawn.iter().any(|text| text.contains("HTTPS")),
        "the technical failure stays out of the banner: {drawn:?}"
    );
}

/// The delete review for everyone, its for-everyone age limit `limit`
/// seconds, and what it paints that talks about deleting.
fn delete_review(limit: i64, old: bool) -> Vec<String> {
    let mut app = tests::app();
    apply_flags(&mut app, Some("delete-review"));
    let chat = app.open_chat.clone().unwrap();
    let known = app.chats.iter_mut().find(|c| c.id == chat).unwrap();
    known.mutation_capabilities.delete_max_age = Some(limit);
    if old {
        let Some(Dialog::ConfirmDeleteSelection { messages, .. }) = &app.dialog else {
            panic!("the delete review is open");
        };
        let first = messages[0].clone();
        let conversation = app.conversations.get_mut(&chat).unwrap();
        let message = conversation
            .messages
            .iter_mut()
            .find(|m| m.id == first)
            .unwrap();
        message.timestamp = crate::util::now() - limit - 600;
    }
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    drawn(&mut app, &ctx)
        .into_iter()
        .filter(|text| text.to_lowercase().contains("delet"))
        .collect()
}

#[test]
fn the_delete_limit_reads_in_human_units() {
    for (limit, line) in [
        (
            86_400,
            "You can delete a message for everyone only within 1 day of sending it.",
        ),
        (
            172_800,
            "You can delete a message for everyone only within 2 days of sending it.",
        ),
        (
            7_200,
            "You can delete a message for everyone only within 2 hours of sending it.",
        ),
        (
            3_600,
            "You can delete a message for everyone only within 1 hour of sending it.",
        ),
        (
            300,
            "You can delete a message for everyone only within 5 minutes of sending it.",
        ),
        (
            45,
            "You can delete a message for everyone only within 45 seconds of sending it.",
        ),
        // Not whole units: never rounded into a promise that is false.
        (
            36 * 3_600,
            "You can delete a message for everyone only within 1 day and 12 hours of sending it.",
        ),
        (
            119 * 60,
            "You can delete a message for everyone only within 1 hour and 59 minutes of sending it.",
        ),
        (
            61,
            "You can delete a message for everyone only within 1 minute and 1 second of sending it.",
        ),
        (
            1,
            "You can delete a message for everyone only within 1 second of sending it.",
        ),
        // The backend refuses every delete for everyone at 0 or below
        // (`MutationCapabilities::delete_refusal`).
        (0, "This chat doesn’t allow deleting for everyone."),
        (-1, "This chat doesn’t allow deleting for everyone."),
    ] {
        let drawn = delete_review(limit, false);
        assert!(
            drawn.iter().any(|text| text == line),
            "{limit} s: {drawn:?}"
        );
        assert_no_jargon(&drawn);
    }
}

#[test]
fn a_message_past_the_delete_limit_says_it_is_too_old() {
    let drawn = delete_review(3_600, true);
    assert!(
        drawn
            .iter()
            .any(|text| text.ends_with("This message is too old to delete for everyone.")),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
}

/// The sign-in card with `link`: where the state line and the button are
/// painted, and which icons the card laid out.
fn login_layout(
    link: Option<LinkStatus>,
    line: &str,
) -> (egui::Rect, egui::Rect, Vec<crate::theme::Icon>) {
    let (mut app, ctx) = login(link);
    let painted = frame(&mut app, &ctx, Vec::new());
    let find = |text: &str| {
        painted
            .iter()
            .find(|(painted, _)| painted == text)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("{text:?} is painted: {painted:?}"))
    };
    let icons = crate::theme::drawn_icons(&ctx)
        .into_iter()
        .map(|(icon, _)| icon)
        .collect();
    (find(line), find("Sign in with Beeper"), icons)
}

#[test]
fn the_state_line_comes_before_the_sign_in_button() {
    for (link, line) in [
        (None, "You’re signed out of Beeper."),
        (Some(LinkStatus::Connecting), "Connecting to Beeper…"),
        (
            Some(LinkStatus::Disconnected {
                reason: "stream ended".into(),
            }),
            "Offline. Your chats will load when Solmu reconnects.",
        ),
        (
            Some(LinkStatus::Failed("no token".into())),
            "Can’t connect to your Beeper account.",
        ),
    ] {
        let (state, button, _) = login_layout(link, line);
        assert!(
            state.bottom() <= button.top(),
            "{line:?} at {state:?} is above the button at {button:?}"
        );
    }
}

#[test]
fn signed_out_is_not_shown_as_a_network_problem() {
    let (_, _, icons) = login_layout(None, "You’re signed out of Beeper.");
    assert!(
        !icons.contains(&crate::theme::Icon::WifiOff),
        "signed out draws {icons:?}"
    );
    // Offline still is one.
    let (_, _, icons) = login_layout(
        Some(LinkStatus::Disconnected {
            reason: "stream ended".into(),
        }),
        "Offline. Your chats will load when Solmu reconnects.",
    );
    assert!(icons.contains(&crate::theme::Icon::WifiOff), "{icons:?}");
}

#[test]
fn an_unknown_refusal_never_shows_its_raw_reason() {
    let raw = "The bridge refused the token for this action";
    let text = crate::ui::batch_actions::refusal_text(crate::i18n::Locale::English, raw);
    assert!(
        !text.contains("bridge") && !text.contains("token"),
        "{text:?}"
    );
    assert!(jargon(&text).is_empty(), "{text:?}");
    for known in [
        "Archive support not confirmed by this chat's bridge",
        "Message age could not be verified",
    ] {
        let text = crate::ui::batch_actions::refusal_text(crate::i18n::Locale::English, known);
        assert!(jargon(&text).is_empty(), "{known:?} reads {text:?}");
    }
}

#[test]
fn whatsapp_copy_points_at_retry_and_hides_the_raw_failure() {
    let en = crate::i18n::Locale::English;
    let offline = LinkStatus::Disconnected {
        reason: "stream ended".into(),
    }
    .connection_copy(en, false);
    assert_eq!(
        offline,
        "Offline. Messages can’t be sent until Solmu reconnects. Retry to reconnect now."
    );
    let failed = LinkStatus::Failed("token store bridge error".into()).connection_copy(en, false);
    assert_eq!(failed, "Can’t connect to WhatsApp.");
}

#[test]
fn the_beeper_offline_banner_offers_details_but_no_retry() {
    let (mut app, ctx) = banner(LinkStatus::Disconnected {
        reason: "stream ended".into(),
    });
    let drawn = drawn(&mut app, &ctx);
    assert!(drawn.iter().any(|text| text == "Details"), "{drawn:?}");
    // Beeper reconnects by itself; Retry is the WhatsApp banner's.
    assert!(!drawn.iter().any(|text| text == "Retry"), "{drawn:?}");
}

/// The demo on connected networks, with the sample group open.
fn network_group() -> (App, egui::Context, String) {
    let mut app = tests::app();
    let group = SAMPLES
        .iter()
        .find(|sample| sample.id.ends_with("@g.us"))
        .expect("a sample group")
        .id;
    apply_flags(&mut app, Some(&format!("networks,{group}")));
    app.open_chat = Some(group.to_owned());
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    (app, ctx, group.to_owned())
}

/// The connected account `chat` is on.
fn account_of<'a>(app: &'a mut App, chat: &str) -> &'a mut crate::backend::BeeperAccountInfo {
    let id = app.chat(chat).unwrap().backend_account.clone().unwrap();
    app.beeper_accounts
        .values_mut()
        .flatten()
        .find(|account| account.id == id)
        .expect("the chat's account")
}

/// The quote of our own message is ours on every account, whatever name the
/// network gives us there.
#[test]
fn a_reply_to_us_quotes_you_on_every_account() {
    const OURS: &str = "@alan-turing:local";
    let (mut app, ctx, group) = network_group();
    app.me = Some("@me-first:local".into());
    account_of(&mut app, &group).own_user_id = Some(OURS.into());
    let messages = &mut app.conversations.get_mut(&group).unwrap().messages;
    let reply = messages
        .iter_mut()
        .rfind(|message| matches!(message.content, crate::model::Content::Text { .. }))
        .expect("a text message");
    reply.quoted = Some(crate::model::Quoted {
        chat: None,
        id: "earlier".into(),
        sender: OURS.into(),
        sender_name: Some("Alan Turing".into()),
        summary: "Lunch at noon?".into(),
        labelled: Some(false),
        mentions: Vec::new(),
    });
    ctx.enable_accesskit();
    render(&mut app, &ctx);
    let read: Vec<String> = tests::accessible_nodes(&mut app, &ctx, Vec::new())
        .into_iter()
        .map(|(label, _, _)| label)
        .filter(|label| label.contains("Lunch at noon?"))
        .collect();
    assert!(!read.is_empty(), "the reply is read out with its quote");
    for label in read {
        assert!(label.contains("replying to You: Lunch at noon?"), "{label}");
    }
}

/// Beeper says that a chat takes no messages, not why: neither that we left
/// nor that only admins may write.
#[test]
fn a_chat_that_takes_no_messages_says_just_that() {
    let (mut app, ctx, group) = network_group();
    app.me = Some("@me-first:local".into());
    let chat = app.chat_mut(&group).unwrap();
    chat.read_only = true;
    chat.participants = vec!["@grace:local".into(), "@alan:local".into()];
    let drawn = drawn(&mut app, &ctx);
    assert!(
        !drawn
            .iter()
            .any(|text| text == "You left this group" || text == "admins"),
        "{drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .any(|text| text == "You can’t send messages in this chat"),
        "{drawn:?}"
    );
}

/// On macOS the banner goes under the open chat's header, and the header of
/// linked chats is one of its own.
#[test]
fn linked_chats_show_the_offline_banner_under_a_macos_header() {
    let mut app = tests::app();
    apply_flags(&mut app, Some("linked"));
    app.link = LinkStatus::Disconnected {
        reason: "stream ended".into(),
    };
    let ctx = egui::Context::default();
    crate::theme::preview_macos(&ctx);
    app.attach(&ctx);
    render(&mut app, &ctx);
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn.iter().any(|text| text.ends_with("linked chats")),
        "linked chats are open: {drawn:?}"
    );
    let banners = drawn
        .iter()
        .filter(|text| text.starts_with("Offline. Messages can’t be sent"))
        .count();
    assert_eq!(banners, 1, "{drawn:?}");
}

/// An account that lost its network brings nothing new, though Beeper itself
/// is connected.
#[test]
fn an_open_chat_says_that_its_network_is_not_connected() {
    let (mut app, ctx, group) = network_group();
    let mut says = |status: &str| {
        account_of(&mut app, &group).status = status.into();
        render(&mut app, &ctx);
        drawn(&mut app, &ctx)
            .iter()
            .any(|text| text.contains("is not connected"))
    };
    for fine in ["connected", "connecting", "backfilling", "Not supplied"] {
        assert!(!says(fine), "{fine} is no fault");
    }
    for down in [
        "disconnected",
        "connection_required",
        "reconnect_required",
        "attention_required",
        "disabled",
    ] {
        assert!(says(down), "{down} goes unsaid");
    }
}

#[test]
fn the_account_list_says_which_network_is_not_connected() {
    let mut app = tests::app();
    apply_flags(&mut app, Some("networks,settings-pane=accounts"));
    let ctx = egui::Context::default();
    app.attach(&ctx);
    render(&mut app, &ctx);
    let said = |app: &mut App| {
        render(app, &ctx);
        let drawn = drawn(app, &ctx);
        assert!(drawn.iter().any(|text| text == "Telegram"), "{drawn:?}");
        drawn.iter().filter(|text| *text == "Not connected").count()
    };
    assert_eq!(said(&mut app), 0);
    let accounts = app.beeper_accounts.values_mut().flatten();
    for account in accounts.filter(|account| account.id == "telegram") {
        account.status = "reconnect_required".into();
    }
    assert_eq!(said(&mut app), 1);
}
