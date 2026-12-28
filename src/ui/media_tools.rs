//! Whether the programs that read some videos and GIFs work: one row, in
//! Settings and at the first sign-in.
use super::settings_grid as grid;
use crate::{app::App, i18n::gettext, media_tool_setup::Request};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let locale = app.locale;
    let palette = app.palette;
    if app.media_tool_setup.ffmpeg.is_none() && !app.media_tool_setup.busy() {
        app.check_media_tools(Request::Recheck);
    }
    let busy = app.media_tool_setup.busy();
    let tools = [&app.media_tool_setup.ffmpeg, &app.media_tool_setup.ffprobe];
    let missing = tools
        .iter()
        .any(|tool| tool.as_ref().is_some_and(|tool| tool.error.is_some()));
    let status = if missing {
        gettext(locale, "Unavailable")
    } else if tools.iter().all(|tool| tool.is_some()) {
        gettext(locale, "Available")
    } else {
        gettext(locale, "Not checked yet")
    };
    // Where they are, or what is wrong with them, for whoever looks for it.
    let detail = tools
        .iter()
        .filter_map(|tool| tool.as_ref())
        .filter_map(|tool| match (&tool.error, &tool.path) {
            (Some(error), _) => Some(crate::media_tool_setup::error_text(locale, error)),
            (None, Some(path)) => Some(path.display().to_string()),
            (None, None) => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let help = if missing {
        gettext(
            locale,
            "Some videos and GIFs cannot play, and videos cannot be turned into text. Install ffmpeg, or choose its file.",
        )
    } else {
        gettext(
            locale,
            "For some videos and GIFs, and for turning a video's speech into text.",
        )
    };
    super::widgets::setting_row(ui, &palette, &gettext(locale, "Media tools"), &help, |ui| {
        let response = crate::theme::text(ui, status, crate::theme::medium(14.0), palette.text);
        if !detail.is_empty() {
            response.on_hover_text(detail);
        }
        ui.add_enabled_ui(!busy, |ui| {
            if app.settings.ffmpeg_path.is_some()
                && grid::button(ui, None, &gettext(locale, "Use automatic detection")).clicked()
            {
                app.check_media_tools(Request::Automatic);
            }
            if grid::button(ui, None, &gettext(locale, "Recheck")).clicked() {
                app.check_media_tools(Request::Recheck);
            }
            if grid::button(ui, None, &gettext(locale, "Choose file…")).clicked() {
                app.check_media_tools(Request::Choose);
            }
        });
        if busy {
            crate::theme::spinner(ui, 14.0, palette.accent);
        }
    });
    if let Some(error) = &app.media_tool_setup.error {
        crate::theme::text(
            ui,
            crate::media_tool_setup::error_text(locale, error),
            crate::theme::regular(13.0),
            palette.danger,
        );
    }
}
