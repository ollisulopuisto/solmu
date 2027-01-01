//! "Jump to latest" goes to the newest message the reader can see. Messages
//! hidden in Solmu below it count neither for where the jump lands nor for
//! whether the button is shown. Synthetic text only.

use super::tests::{app, frame_with, render};
use super::*;
use crate::model::Action;
use eframe::egui;

const HIDDEN: usize = 12;

fn settle(app: &mut App, ctx: &egui::Context) {
    for _ in 0..8 {
        render(app, ctx);
    }
}

/// Adds `count` short messages to the end of `chat`, named `prefix-N`.
fn append(app: &mut App, chat: &str, prefix: &str, count: usize) {
    let history = app.conversations.get_mut(chat).expect("a loaded chat");
    let after = history.messages.last().map_or(0, |last| last.timestamp);
    for n in 0..count {
        history.messages.push(message(
            chat,
            &format!("{prefix}-{n}"),
            n % 2 == 0,
            after + 1 + n as i64,
            Content::text(format!("Line {n}")),
        ));
    }
}

fn hide(app: &mut App, chat: &str, prefix: &str, count: usize) {
    let member = app.later_key(app.chat(chat).unwrap());
    for n in 0..count {
        assert!(crate::hidden_messages::set(
            &mut app.settings.beeper.hidden_messages,
            member.clone(),
            format!("{prefix}-{n}"),
            true,
        ));
    }
}

/// A long open chat, its newest `hidden` messages hidden. `linked` opens the
/// demo's linked person instead, with the long part in the second chat.
fn long_chat(linked: bool, hidden: usize) -> (App, egui::Context, String) {
    let mut app = app();
    let chat = if linked {
        apply_flags(&mut app, Some("linked"));
        "393331234567@signal".to_owned()
    } else {
        app.open_chat.clone().expect("the demo opens a chat")
    };
    append(&mut app, &chat, "shown", 60);
    append(&mut app, &chat, "hidden", hidden);
    hide(&mut app, &chat, "hidden", hidden);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    settle(&mut app, &ctx);
    (app, ctx, chat)
}

fn bottom_of(ctx: &egui::Context, chat: &str, id: &str) -> f32 {
    let rect = crate::ui::conversation::bubble_id(chat, id).with("rect");
    ctx.data(|data| data.get_temp::<egui::Rect>(rect))
        .unwrap_or_else(|| panic!("{id} was laid out"))
        .bottom()
}

/// By the wheel, which also takes the linked view away from its end.
fn go_to_top(app: &mut App, ctx: &egui::Context) {
    for _ in 0..20 {
        wheel(app, ctx, 600.0);
    }
    // The wheel's turns are eased over the frames after them.
    for _ in 0..12 {
        settle(app, ctx);
    }
}

fn jump(app: &mut App, ctx: &egui::Context) {
    app.actions.push(Action::ScrollToBottom);
    settle(app, ctx);
}

/// One turn of the wheel over the messages; up is positive.
fn wheel(app: &mut App, ctx: &egui::Context, by: f32) {
    frame_with(
        app,
        ctx,
        vec![
            egui::Event::PointerMoved(egui::pos2(800.0, 400.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, by),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
}

fn pill_shown(app: &mut App, ctx: &egui::Context) -> bool {
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 780.0),
            )),
            ..Default::default()
        },
        |ui| app.frame_ui(ui),
    );
    let tree = output.platform_output.accesskit_update.expect("a tree");
    tree.nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|label| label.contains("Jump to latest"))
    })
}

/// Where the newest shown message rests after a jump in the same chat with
/// nothing hidden below it.
fn resting_place(linked: bool) -> f32 {
    let (mut app, ctx, chat) = long_chat(linked, 0);
    go_to_top(&mut app, &ctx);
    jump(&mut app, &ctx);
    bottom_of(&ctx, &chat, "shown-59")
}

fn assert_rests(ctx: &egui::Context, chat: &str, id: &str, expected: f32) {
    let bottom = bottom_of(ctx, chat, id);
    assert!(
        (bottom - expected).abs() < 25.0,
        "{id} ends at {bottom}, expected about {expected}"
    );
}

#[test]
fn the_jump_lands_on_the_newest_shown_message() {
    for linked in [false, true] {
        let expected = resting_place(linked);
        let (mut app, ctx, chat) = long_chat(linked, HIDDEN);
        go_to_top(&mut app, &ctx);
        assert!(bottom_of(&ctx, &chat, "shown-0") > 0.0, "left the end");
        jump(&mut app, &ctx);
        assert_rests(&ctx, &chat, "shown-59", expected);
    }
}

#[test]
fn no_button_when_only_hidden_messages_are_below() {
    let expected = resting_place(false);
    let (mut app, ctx, chat) = long_chat(false, HIDDEN);
    go_to_top(&mut app, &ctx);
    assert!(pill_shown(&mut app, &ctx), "shown messages are below");
    jump(&mut app, &ctx);
    // By hand to where the newest shown message rests, whatever the jump did.
    for _ in 0..40 {
        let left = expected - bottom_of(&ctx, &chat, "shown-59");
        if left.abs() < 5.0 {
            break;
        }
        wheel(&mut app, &ctx, left.clamp(-60.0, 60.0));
        settle(&mut app, &ctx);
    }
    assert_rests(&ctx, &chat, "shown-59", expected);
    assert!(!pill_shown(&mut app, &ctx));
}

/// The view stays on the newest message after the jump, as it does when
/// nothing is hidden.
#[test]
fn a_new_message_is_followed_after_the_jump() {
    for linked in [false, true] {
        let expected = resting_place(linked);
        let (mut app, ctx, chat) = long_chat(linked, HIDDEN);
        go_to_top(&mut app, &ctx);
        jump(&mut app, &ctx);
        append(&mut app, &chat, "arrival", 3);
        settle(&mut app, &ctx);
        assert_rests(&ctx, &chat, "arrival-2", expected);
    }
}

/// The hidden rows stay within reach: the wheel goes on past the newest
/// shown message and is not pulled back.
#[test]
fn the_wheel_still_reaches_the_hidden_messages() {
    for linked in [false, true] {
        let expected = resting_place(linked);
        let (mut app, ctx, chat) = long_chat(linked, HIDDEN);
        go_to_top(&mut app, &ctx);
        jump(&mut app, &ctx);
        for _ in 0..20 {
            wheel(&mut app, &ctx, -60.0);
        }
        settle(&mut app, &ctx);
        let bottom = bottom_of(&ctx, &chat, "shown-59");
        assert!(
            bottom < expected - 200.0,
            "linked {linked}: still at {bottom}, the jump's place is {expected}"
        );
    }
}

/// End in the focused list stands on the last row, hidden or not, since its
/// "Show message" is reached from there. The view goes with it.
#[test]
fn end_in_the_message_list_still_shows_a_hidden_last_row() {
    let (mut app, ctx, chat) = long_chat(false, HIDDEN);
    app.actions.push(Action::FocusMessages);
    settle(&mut app, &ctx);
    app.actions
        .push(Action::MessageCursor(crate::ui::list_nav::Step::First));
    settle(&mut app, &ctx);
    app.actions
        .push(Action::MessageCursor(crate::ui::list_nav::Step::Last));
    settle(&mut app, &ctx);
    let (offset, height): (f32, f32) = ctx
        .data(|data| data.get_temp(crate::ui::conversation::scroll_metrics_id(&chat)))
        .unwrap();
    app.message_cursor.remove(&chat);
    app.actions
        .push(Action::ScrollPage(crate::model::Scroll::Bottom));
    for _ in 0..3 {
        settle(&mut app, &ctx);
    }
    let (end, _): (f32, f32) = ctx
        .data(|data| data.get_temp(crate::ui::conversation::scroll_metrics_id(&chat)))
        .unwrap();
    assert!(
        (offset - end).abs() < 1.0,
        "End left the view at {offset} of {end}, {height} high"
    );
}

/// These keys set the offset of the view before it is drawn. It was kept
/// under another id than the view's own, and the view, which holds on to its
/// end, would have gone back there.
#[test]
fn home_and_page_up_leave_the_end_of_a_linked_chat() {
    use crate::model::Scroll;
    for hidden in [0, HIDDEN] {
        for scroll in [Scroll::PageUp, Scroll::Top] {
            let (mut app, ctx, chat) = long_chat(true, hidden);
            let (chat, reached) = match scroll {
                // The timeline starts in the other linked chat.
                Scroll::Top => {
                    let other = app.open_chat.clone().unwrap();
                    let first = app.conversations[&other].messages[0].id.clone();
                    (other, first)
                }
                _ if hidden == 0 => (chat, "shown-42".to_owned()),
                _ => (chat, "shown-56".to_owned()),
            };
            // Rows far from the view are not laid out.
            let in_view = || {
                let rect = crate::ui::conversation::bubble_id(&chat, &reached).with("rect");
                ctx.data(|data| data.get_temp::<egui::Rect>(rect))
                    .is_some_and(|rect| rect.bottom() > 0.0)
            };
            // The first frames, before the view reaches its end, draw the top.
            ctx.data_mut(|data| {
                data.remove::<egui::Rect>(
                    crate::ui::conversation::bubble_id(&chat, &reached).with("rect"),
                )
            });
            render(&mut app, &ctx);
            assert!(!in_view(), "{reached} starts above the view");
            app.actions.push(Action::ScrollPage(scroll));
            settle(&mut app, &ctx);
            assert!(in_view(), "{scroll:?} with {hidden} hidden");
        }
    }
}
