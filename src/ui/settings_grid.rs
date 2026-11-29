//! Shared Preferences geometry. Values are the approved P1–P4 design grid.
use crate::theme::{self, Palette};
use egui::{Align, Layout, Ui, vec2};

pub const COLUMN_WIDTH: f32 = 720.0;
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const TEXT_WIDTH: f32 = 280.0;
pub const MENU_WIDTH: f32 = 200.0;
pub const SHORT_WIDTH: f32 = 120.0;
pub const GUTTER: f32 = 16.0;
pub const ROW_HEIGHT: f32 = 56.0;
pub const TYPE_SCALE: [f32; 5] = [12.0, 13.0, 14.0, 18.0, 24.0];

/// Five of twelve columns, with the seven remaining columns holding labels.
pub fn control_width(width: f32) -> f32 {
    ((width - 11.0 * GUTTER).max(0.0) / 12.0 * 5.0 + 4.0 * GUTTER)
        .min(TEXT_WIDTH)
        .min((width - GUTTER).max(0.0) * 0.5)
}

pub fn style(ui: &mut Ui) {
    let style = ui.style_mut();
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.spacing.button_padding = vec2(14.0, 8.0);
    style.spacing.item_spacing = vec2(8.0, 4.0);
    style.spacing.combo_width = MENU_WIDTH;
    style.spacing.text_edit_width = TEXT_WIDTH;
    for (kind, size) in [
        (egui::TextStyle::Small, TYPE_SCALE[0]),
        (egui::TextStyle::Body, TYPE_SCALE[2]),
        (egui::TextStyle::Button, TYPE_SCALE[2]),
        (egui::TextStyle::Monospace, TYPE_SCALE[1]),
        (egui::TextStyle::Heading, TYPE_SCALE[3]),
    ] {
        style.text_styles.insert(kind, theme::regular(size));
    }
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(6);
    }
}

pub fn begin_card(ui: &mut Ui) {
    let key = ui.id().with("settings-row-seen");
    ui.data_mut(|data| data.insert_temp(key, false));
}

pub fn row(ui: &mut Ui, palette: &Palette, label: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let key = ui.id().with("settings-row-seen");
    let seen = ui.data_mut(|data| {
        let seen = data.get_temp::<bool>(key).unwrap_or(false);
        data.insert_temp(key, true);
        seen
    });
    if seen {
        let (rule, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().hline(
            rule.x_range(),
            rule.center().y,
            egui::Stroke::new(1.0, palette.outline.gamma_multiply(0.5)),
        );
    }
    ui.add_space(12.0);
    let width = ui.available_width();
    let controls = control_width(width);
    let labels = (width - controls - GUTTER).max(0.0);
    let response = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GUTTER;
        let left = ui.allocate_ui_with_layout(
            vec2(labels, CONTROL_HEIGHT),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(labels);
                super::widgets::rich_text(ui, label, theme::medium(14.0), palette.text);
                if !hint.is_empty() {
                    let line = super::widgets::line(
                        ui,
                        hint,
                        theme::regular(13.0),
                        palette.secondary,
                        labels,
                        usize::MAX,
                    );
                    let (rect, _) = ui.allocate_exact_size(line.size(), egui::Sense::hover());
                    if ui.is_rect_visible(rect) {
                        line.paint(ui, rect.min, palette.secondary);
                    }
                }
            },
        );
        let height = left.response.rect.height().max(CONTROL_HEIGHT);
        let right = ui.allocate_ui_with_layout(
            vec2(controls, height),
            Layout::right_to_left(Align::Center).with_main_wrap(true),
            |ui| {
                ui.set_width(controls);
                ui.spacing_mut().text_edit_width = TEXT_WIDTH.min(controls);
                ui.spacing_mut().combo_width = MENU_WIDTH.min(controls);
                control(ui);
            },
        );
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new(("settings-control-cell", label)),
                right.response.rect,
            )
        });
    });
    ui.add_space((ROW_HEIGHT - response.response.rect.height() - 12.0).max(12.0));
}

pub fn text(ui: &mut Ui, value: &mut String, width: f32) -> egui::Response {
    ui.add_sized(
        vec2(width.min(ui.available_width()), CONTROL_HEIGHT),
        egui::TextEdit::singleline(value),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;
    #[test]
    fn grid_shrinks_control_cells_and_keeps_the_approved_scale() {
        assert!(control_width(680.0) <= TEXT_WIDTH);
        assert!(control_width(280.0) < control_width(680.0));
        assert!(control_width(8.0) >= 0.0);
        assert_eq!(TYPE_SCALE, [12.0, 13.0, 14.0, 18.0, 24.0]);
        assert_eq!(CONTROL_HEIGHT, 32.0);
    }
    #[test]
    fn settings_rows_share_control_edges_and_height() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let palette = crate::theme::Palette::dark();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(680.0);
            style(ui);
            begin_card(ui);
            row(ui, &palette, "First", "", |ui| {
                let _ = ui.button("One");
            });
            row(ui, &palette, "Second", "A wrapping hint", |ui| {
                let _ = ui.button("Two");
            });
        });
        output.textures_delta.clear();
        let rect = |label| {
            ctx.data(|data| {
                data.get_temp::<Rect>(egui::Id::new(("settings-control-cell", label)))
                    .unwrap()
            })
        };
        assert_eq!(rect("First").left(), rect("Second").left());
        assert_eq!(rect("First").right(), rect("Second").right());
        assert!(rect("First").height() >= CONTROL_HEIGHT);
    }
}
