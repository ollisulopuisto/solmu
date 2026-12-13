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

#[test]
fn the_sign_in_screen_offline_says_what_happens_to_messages() {
    let (mut app, ctx) = login(Some(LinkStatus::Disconnected {
        reason: "Beeper chat refresh failed: transport error".into(),
    }));
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text == "Offline. Messages can’t be sent until Solmu reconnects."),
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
    assert!(
        drawn.iter().any(|text| text
            == "Make sure Beeper is running, then restart Solmu or sign in again."),
        "{drawn:?}"
    );
    assert_no_jargon(&drawn);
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
fn the_offline_banner_keeps_the_reason_in_its_tooltip() {
    let (mut app, ctx) = banner(LinkStatus::Disconnected {
        reason: "stream ended".into(),
    });
    let banner = frame(&mut app, &ctx, Vec::new())
        .into_iter()
        .find(|(text, _)| text.starts_with("Offline"))
        .map(|(_, rect)| rect)
        .expect("the offline banner is painted");
    ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.0;
        style.interaction.show_tooltips_only_when_still = false;
        style.animation_time = 0.0;
    });
    frame(
        &mut app,
        &ctx,
        vec![egui::Event::PointerMoved(banner.center())],
    );
    // The first pass creates the tooltip area; the next lays it out.
    frame(&mut app, &ctx, Vec::new());
    let drawn = drawn(&mut app, &ctx);
    assert!(
        drawn
            .iter()
            .any(|text| text.contains("stream ended") && !text.starts_with("Offline")),
        "{drawn:?}"
    );
}

#[test]
fn the_failed_banner_says_what_to_do_without_jargon() {
    let (mut app, ctx) = banner(LinkStatus::Failed(
        "Beeper endpoint must use HTTPS, except loopback HTTP".into(),
    ));
    let drawn = drawn(&mut app, &ctx);
    let line =
        "Can’t connect to your Beeper account. Make sure Beeper is running, then restart Solmu.";
    assert!(drawn.iter().any(|text| text == line), "{drawn:?}");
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
        .filter(|text| text.to_lowercase().contains("delete"))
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
            "Offline. Messages can’t be sent until Solmu reconnects.",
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
        "Offline. Messages can’t be sent until Solmu reconnects.",
    );
    assert!(icons.contains(&crate::theme::Icon::WifiOff), "{icons:?}");
}
