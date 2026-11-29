//! Shared Preferences and first-sign-in media-tool check.
use crate::{app::App, i18n::gettext, media_tool_setup::Request};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let palette = app.palette;
    if app.media_tool_setup.ffmpeg.is_none() && !app.media_tool_setup.busy() {
        app.check_media_tools(Request::Recheck);
    }
    super::settings_grid::begin_card(ui);
    for (name, tool) in [
        ("ffmpeg", &app.media_tool_setup.ffmpeg),
        ("ffprobe", &app.media_tool_setup.ffprobe),
    ] {
        let detail = tool
            .as_ref()
            .and_then(|tool| tool.path.as_ref())
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        super::widgets::setting_row(ui, &palette, name, &detail, |ui| {
            let label = match tool {
                Some(tool) if tool.error.is_none() => gettext(locale, "Available"),
                Some(_) => gettext(locale, "Unavailable"),
                None => gettext(locale, "Not checked yet"),
            };
            let response =
                crate::theme::text(ui, label, crate::theme::regular(13.0), palette.secondary);
            if let Some(error) = tool.as_ref().and_then(|tool| tool.error.as_ref()) {
                response.on_hover_text(crate::media_tool_setup::error_text(locale, error));
            }
        });
    }
    if let Some(error) = &app.media_tool_setup.error {
        crate::theme::text(
            ui,
            crate::media_tool_setup::error_text(locale, error),
            crate::theme::regular(13.0),
            palette.danger,
        );
    }
    let busy = app.media_tool_setup.busy();
    super::widgets::setting_row(ui, &palette, &gettext(locale, "Media tools"), "", |ui| {
        ui.add_enabled_ui(!busy, |ui| {
            ui.vertical(|ui| {
                if app.settings.ffmpeg_path.is_some()
                    && ui
                        .button(gettext(locale, "Use automatic detection"))
                        .clicked()
                {
                    app.check_media_tools(Request::Automatic);
                }
                if ui.button(gettext(locale, "Recheck")).clicked() {
                    app.check_media_tools(Request::Recheck);
                }
                if ui.button(gettext(locale, "Choose file…")).clicked() {
                    app.check_media_tools(Request::Choose);
                }
            });
        });
        if busy {
            crate::theme::spinner(ui, 14.0, palette.accent);
        }
    });
}
