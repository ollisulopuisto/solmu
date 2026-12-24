//! The sign-in screen: the user's Beeper account and how its connection
//! stands, in plain words.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Stroke, Vec2};

use crate::app::App;
use crate::backend::LinkStatus;
use crate::theme::{self, Icon};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    if !app.settings.media_tools_onboarding_done {
        let tagline = crate::i18n::gettext(app.locale, "Voice and video transcription");
        card(
            app,
            ui,
            "media-tools-onboarding",
            Some(&tagline),
            |app, ui| {
                super::media_tools::show(app, ui);
                let busy = app.media_tool_setup.busy();
                ui.add_enabled_ui(!busy, |ui| {
                    if ui
                        .button(crate::i18n::gettext(app.locale, "Continue"))
                        .clicked()
                        || ui
                            .button(crate::i18n::gettext(app.locale, "Skip for now"))
                            .clicked()
                    {
                        app.settings.media_tools_onboarding_done = true;
                        app.mark_settings_dirty();
                    }
                });
            },
        );
        return;
    }
    card(app, ui, "login", None, body);
}

/// The centred card of the sign-in and lock screens: the logo, the name,
/// a line under it when there is one, and `body`.
pub(super) fn card(
    app: &mut App,
    ui: &mut egui::Ui,
    salt: &str,
    tagline: Option<&str>,
    body: impl FnOnce(&mut App, &mut egui::Ui),
) {
    let palette = app.palette;
    egui::CentralPanel::default()
        .frame(Frame::new().fill(palette.window))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            let top = theme::blend(palette.window, palette.accent, 0.10);
            super::widgets::paint_vertical_gradient(ui, rect, top, palette.window);
            let card_width = (460.0_f32.min(rect.width() - 24.0)).max(0.0);
            // Center the card using its previous height. Its content determines
            // the next frame's height.
            let height_id = ui.id().with(format!("{salt}-card-height"));
            let known_height = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(height_id))
                .unwrap_or(560.0);
            let card_height = (known_height.min(rect.height() - 24.0)).max(0.0);
            let card =
                egui::Rect::from_center_size(rect.center(), Vec2::new(card_width, card_height));
            let mut card_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(card)
                    .layout(Layout::top_down(Align::Center)),
            );
            let shown = Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.outline))
                .corner_radius(CornerRadius::same(theme::RADIUS + 8))
                .inner_margin(Margin::same(32))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 16],
                    blur: 48,
                    spread: 0,
                    color: palette.shadow,
                })
                .show(&mut card_ui, |ui| {
                    ui.set_width((card_width - 64.0).max(0.0));
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let (logo, _) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::hover());
                    theme::mark(ui, logo.center(), 64.0);
                    ui.add_space(4.0);
                    theme::text(ui, "Solmu", theme::bold(28.0), palette.text);
                    if let Some(tagline) = tagline {
                        theme::text(ui, tagline, theme::regular(14.5), palette.secondary);
                    }
                    ui.add_space(16.0);
                    body(app, ui);
                });
            let height = shown.response.rect.height();
            if (height - known_height).abs() > 2.0 {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(height_id, height.round()));
                ui.ctx().request_repaint();
            }
        });
}

fn body(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    // The state first, so the card says where the user stands before it
    // offers the way forward.
    let link = app.link.clone();
    let line = link.sign_in_copy(locale);
    match &link {
        LinkStatus::Starting | LinkStatus::Connecting | LinkStatus::Connected => {
            busy(ui, palette.accent, &line);
        }
        LinkStatus::Disconnected { .. } => {
            theme::icon(ui, Icon::WifiOff, 28.0, palette.warning);
            theme::paragraph(ui, line, theme::regular(13.5), palette.text);
            why(ui, locale, &palette, &link);
        }
        // Nothing reconnects a signed-out account: no spinner, and no
        // network icon, since it is not a network problem. The button
        // below is the way back.
        LinkStatus::LoggedOut => {
            theme::paragraph(ui, line, theme::regular(14.0), palette.text);
        }
        LinkStatus::Failed(_) => {
            theme::icon(ui, Icon::CircleAlert, 28.0, palette.danger);
            theme::paragraph(ui, line, theme::regular(13.5), palette.danger);
            why(ui, locale, &palette, &link);
        }
    }
    // The sign-in comes with the connection, so there is nothing to press.
    if link.cause() == Some(crate::backend::ConnectionCause::ServerAway) {
        return;
    }
    ui.add_space(12.0);
    if ui
        .button(crate::i18n::gettext(locale, "Sign in with Beeper"))
        .clicked()
    {
        app.beeper_signin.open = true;
    }
}

/// Under an offline or failed line: the cause when Solmu knows it, in
/// the user's words, and the technical detail behind Details. Nothing
/// is hover-only, and an unknown cause is not guessed at.
fn why(
    ui: &mut egui::Ui,
    locale: crate::i18n::Locale,
    palette: &theme::Palette,
    link: &LinkStatus,
) {
    if let Some(cause) = link.cause() {
        ui.add_space(4.0);
        theme::paragraph(
            ui,
            cause.copy(locale),
            theme::regular(13.0),
            palette.secondary,
        );
    }
    // That line already says all the detail does.
    if link.cause() == Some(crate::backend::ConnectionCause::ServerAway) {
        return;
    }
    if let Some(detail) = link.detail() {
        details(ui, locale, palette, "sign-in", detail);
    }
}

/// A Details control that shows `detail` below it while open. A plain
/// button, so the keyboard and screen readers reach and open it.
pub(super) fn details(
    ui: &mut egui::Ui,
    locale: crate::i18n::Locale,
    palette: &theme::Palette,
    salt: &str,
    detail: &str,
) {
    let id = egui::Id::new(("connection-details", salt));
    let open = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or(false);
    let label = if open {
        crate::i18n::gettext(locale, "Hide details")
    } else {
        crate::i18n::gettext(locale, "Details")
    };
    let toggle = ui.add(
        egui::Button::new(
            egui::RichText::new(label.as_ref())
                .font(theme::regular(12.5))
                .color(palette.secondary),
        )
        .frame(false),
    );
    if toggle.clicked() {
        ui.ctx().data_mut(|data| data.insert_temp(id, !open));
    }
    if open {
        ui.add(
            egui::Label::new(
                egui::RichText::new(detail)
                    .font(theme::regular(12.0))
                    .color(palette.secondary),
            )
            .wrap()
            .selectable(true),
        );
    }
}

pub(super) fn busy(ui: &mut egui::Ui, color: egui::Color32, label: &str) {
    ui.horizontal(|ui| {
        let width = 24.0
            + 8.0
            + ui.painter()
                .layout_no_wrap(label.to_owned(), theme::medium(14.0), color)
                .size()
                .x;
        ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
        theme::spinner(ui, 18.0, color);
        theme::text(ui, label, theme::medium(14.0), color);
    });
}
