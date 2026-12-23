//! The app that opens WhatsApp links, in Settings (#578): the row says where
//! the links open now, and its one button moves them to Solmu or back to the
//! app that had them. Synthetic demo content only; nothing here reaches the
//! system.

use super::tests::app;
use super::*;
use crate::link_handler::{Found, Handler, Outcome, Wish};
use egui::accesskit::Role;

/// A frame's painted texts and its buttons, with whether they are enabled.
struct Shown {
    texts: Vec<String>,
    buttons: Vec<(String, egui::Rect)>,
}

fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Shown {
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
    fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
            egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut texts);
    }
    let buttons = output
        .platform_output
        .accesskit_update
        .map(|tree| {
            tree.nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::Button)
                .filter_map(|(_, node)| {
                    let bounds = node.bounds()?;
                    Some((
                        node.label()?.to_owned(),
                        egui::Rect::from_min_max(
                            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
                        ),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Shown { texts, buttons }
}

fn settings(flag: &str) -> (App, egui::Context) {
    let mut app = app();
    apply_flags(&mut app, Some(flag));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    app.attach(&ctx);
    (app, ctx)
}

fn settle(app: &mut App, ctx: &egui::Context) -> Shown {
    for _ in 0..3 {
        frame(app, ctx, Vec::new());
    }
    frame(app, ctx, Vec::new())
}

/// What a click on the button `label` asks for.
fn click(app: &mut App, ctx: &egui::Context, label: &str) -> Vec<Wish> {
    let shown = settle(app, ctx);
    let Some((_, rect)) = shown.buttons.iter().find(|(text, _)| text == label) else {
        panic!("no button {label:?} among {:?}", shown.buttons);
    };
    let pos = rect.center() / ctx.pixels_per_point();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    app.link_handler.wishes.clear();
    frame(app, ctx, vec![egui::Event::PointerMoved(pos), button(true)]);
    frame(app, ctx, vec![button(false)]);
    settle(app, ctx);
    std::mem::take(&mut app.link_handler.wishes)
}

fn other() -> Handler {
    Handler {
        id: "net.whatsapp.WhatsApp".into(),
        name: "WhatsApp".into(),
    }
}

fn outcome(wish: Wish, ours: bool) -> Outcome {
    let solmu = Handler {
        id: "net.example.solmu".into(),
        name: "Solmu".into(),
    };
    Outcome {
        wish,
        found: Some(Found {
            current: Some(if ours { solmu } else { other() }),
            ours,
            before_installed: true,
        }),
    }
}

#[test]
fn settings_say_which_app_opens_the_links_and_offer_the_other_one() {
    for (flag, opens, note, button) in [
        (
            "links-elsewhere",
            "WhatsApp",
            "macOS asks you before it changes this.",
            Some("Open in Solmu"),
        ),
        (
            "links-here",
            "Solmu",
            "macOS asks you before it changes this.",
            Some("Open in WhatsApp"),
        ),
        (
            "links-stuck",
            "Solmu",
            "WhatsApp, which opened them before, is no longer installed.",
            None,
        ),
    ] {
        let (mut app, ctx) = settings(flag);
        let shown = settle(&mut app, &ctx);
        for expected in ["WhatsApp links", opens, note] {
            assert!(
                shown.texts.iter().any(|text| text == expected),
                "{flag}, {expected:?}: {:?}",
                shown.texts
            );
        }
        let offered: Vec<&str> = shown
            .buttons
            .iter()
            .map(|(label, _)| label.as_str())
            .filter(|label| label.starts_with("Open in "))
            .collect();
        assert_eq!(offered, button.into_iter().collect::<Vec<_>>(), "{flag}");
    }
}

#[test]
fn the_button_asks_for_the_change_it_names() {
    let (mut app, ctx) = settings("links-elsewhere");
    assert_eq!(click(&mut app, &ctx, "Open in Solmu"), [Wish::Take]);
    let (mut app, ctx) = settings("links-here");
    assert_eq!(click(&mut app, &ctx, "Open in WhatsApp"), [Wish::Restore]);
}

/// Nothing is read at launch, and nothing is changed without a click: each
/// time Settings opens, the current app is read once.
#[test]
fn the_app_is_read_when_settings_open_and_never_changed_on_its_own() {
    let mut app = app();
    let ctx = egui::Context::default();
    app.attach(&ctx);
    settle(&mut app, &ctx);
    assert_eq!(app.link_handler.wishes, []);
    for opened in 1..=2 {
        app.page = Page::Settings;
        settle(&mut app, &ctx);
        assert_eq!(app.link_handler.wishes, vec![Wish::Read; opened]);
        app.page = Page::Chats;
        settle(&mut app, &ctx);
    }
}

#[test]
fn keeping_the_old_app_is_told_plainly_and_stores_nothing() {
    let (mut app, ctx) = settings("links-elsewhere");
    app.actions
        .push(crate::model::Action::SetWhatsappLinks(true));
    settle(&mut app, &ctx);
    assert_eq!(
        app.settings.whatsapp_links_before,
        Some(other()),
        "stored before macOS is asked"
    );
    app.finish_link_handler(outcome(Wish::Take, false));
    assert_eq!(app.settings.whatsapp_links_before, None);
    let shown = settle(&mut app, &ctx);
    let told = shown
        .texts
        .iter()
        .any(|text| text == "WhatsApp links still open in WhatsApp.");
    assert!(told, "{:?}", shown.texts);
}

#[test]
fn a_change_updates_the_row_without_a_notice() {
    let (mut app, ctx) = settings("links-elsewhere");
    app.actions
        .push(crate::model::Action::SetWhatsappLinks(true));
    settle(&mut app, &ctx);
    app.finish_link_handler(outcome(Wish::Take, true));
    let shown = settle(&mut app, &ctx);
    let has = |text: &str| shown.texts.iter().any(|shown| shown == text);
    assert!(has("Solmu"), "{:?}", shown.texts);
    assert!(has("Open in WhatsApp"), "{:?}", shown.texts);
    assert!(
        !shown.texts.iter().any(|text| text.contains("still open")),
        "{:?}",
        shown.texts
    );
}
