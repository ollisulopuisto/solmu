//! Shared Preferences geometry: the Forms grid (a right-aligned 200 px
//! label column, then the field column).
use crate::theme::{self, Palette};
use egui::{Align, Layout, Sense, Ui, pos2, vec2};

/// The settings column's width: the Forms dialog width.
pub const COLUMN_WIDTH: f32 = 680.0;
pub const CONTROL_HEIGHT: f32 = 32.0;
pub const TEXT_WIDTH: f32 = 280.0;
pub const MENU_WIDTH: f32 = 200.0;
pub const SHORT_WIDTH: f32 = 120.0;
pub const TYPE_SCALE: [f32; 5] = [12.0, 13.0, 14.0, 18.0, 24.0];
/// The Forms grid's label column, right-aligned.
pub const LABEL_WIDTH: f32 = 200.0;
/// Between the label column and the field column.
pub const COLUMN_GAP: f32 = 12.0;
/// Between rows.
pub const ROW_GAP: f32 = 10.0;
/// Above and below the rule between groups.
pub const GROUP_GAP: f32 = 16.0;
/// Narrower than this, labels go above their fields.
pub const NARROW: f32 = 520.0;
/// A checkbox row's height, so its sentence lines up with its label.
const CHECK_HEIGHT: f32 = 20.0;

/// Where the field column starts in a form `width` wide, from its left edge.
pub fn field_offset(width: f32) -> f32 {
    if width < NARROW {
        0.0
    } else {
        LABEL_WIDTH + COLUMN_GAP
    }
}

pub fn style(ui: &mut Ui) {
    let style = ui.style_mut();
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.spacing.button_padding = vec2(14.0, 7.0);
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

/// A form row: `label` right-aligned in the label column, the control in
/// the field column with `hint` under it. Returns the row's rect.
pub fn row(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    hint: &str,
    control: impl FnOnce(&mut Ui),
) -> egui::Rect {
    field_row(ui, palette, label, control, |ui| {
        help(ui, palette, hint, 0.0)
    })
}

/// A row whose help is a file path: one line, shortened in the middle so
/// both the start and the file name stay readable.
pub fn path_row(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    path: &str,
    control: impl FnOnce(&mut Ui),
) -> egui::Rect {
    field_row(ui, palette, label, control, |ui| {
        let width = ui.available_width().max(1.0);
        let font = theme::regular(TYPE_SCALE[0]);
        let shown = middle_elided(path, |text| {
            ui.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(text.to_owned(), font.clone(), palette.secondary)
                    .size()
                    .x
            }) <= width
        });
        help(ui, palette, &shown, 0.0);
    })
}

/// The longest `text` that `fits`, cutting characters from the middle and
/// putting an ellipsis there.
fn middle_elided(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |keep: usize| -> String {
        let head = keep.div_ceil(2);
        let tail = keep / 2;
        let mut shown: String = chars[..head].iter().collect();
        shown.push('…');
        shown.extend(&chars[chars.len() - tail..]);
        shown
    };
    let (mut low, mut high) = (0, chars.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(&cut(middle)) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    cut(low)
}

fn field_row(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    control: impl FnOnce(&mut Ui),
    help_under: impl FnOnce(&mut Ui),
) -> egui::Rect {
    let key = label.to_owned();
    form_row(ui, palette, label, CONTROL_HEIGHT / 2.0, |ui| {
        let cell = ui.horizontal_wrapped(|ui| {
            ui.set_min_height(CONTROL_HEIGHT);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let width = ui.available_width();
            ui.spacing_mut().text_edit_width = TEXT_WIDTH.min(width);
            ui.spacing_mut().combo_width = MENU_WIDTH.min(width);
            control(ui);
        });
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new(("settings-control-cell", key)),
                cell.response.rect,
            )
        });
        help_under(ui);
    })
    .0
}

/// A setting that is a checkbox: the box at the field column's left edge,
/// `text` after it and `hint` under the text. Returns the row's rect and
/// the checkbox's response.
pub fn check(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    value: &mut bool,
    text: &str,
    hint: &str,
) -> (egui::Rect, egui::Response) {
    form_row(ui, palette, label, CHECK_HEIGHT / 2.0, |ui| {
        ui.spacing_mut().interact_size.y = CHECK_HEIGHT;
        // A box the user can see when it is empty, filled with the accent
        // when it is ticked, like the platform's own checkboxes.
        let checked = *value;
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.corner_radius = egui::CornerRadius::same(theme::RADIUS_SMALL);
            state.expansion = 0.0;
            if checked {
                state.bg_fill = palette.accent;
                state.weak_bg_fill = palette.accent;
                state.bg_stroke = egui::Stroke::new(1.0, palette.accent);
                state.fg_stroke = egui::Stroke::new(2.0, palette.on_accent);
            } else {
                state.bg_fill = palette.surface;
                state.weak_bg_fill = palette.surface;
                state.bg_stroke = egui::Stroke::new(1.0, palette.outline);
            }
        }
        widgets.hovered.bg_stroke = egui::Stroke::new(1.0, palette.accent);
        let response = ui.add(egui::Checkbox::new(
            value,
            egui::RichText::new(text)
                .font(theme::regular(TYPE_SCALE[2]))
                .color(palette.text),
        ));
        theme::reveal_focus(&response);
        let indent = ui.spacing().icon_width + ui.spacing().icon_spacing;
        help(ui, palette, hint, indent);
        response
    })
}

/// Help under a field (`text-xs`, tertiary), indented by `indent`.
pub fn help(ui: &mut Ui, palette: &Palette, text: &str, indent: f32) {
    if text.is_empty() {
        return;
    }
    let width = (ui.available_width() - indent).max(1.0);
    let line = super::widgets::line(
        ui,
        text,
        theme::regular(TYPE_SCALE[0]),
        palette.secondary,
        width,
        usize::MAX,
    );
    ui.add_space(2.0);
    let (rect, _) =
        ui.allocate_exact_size(vec2(indent + line.size().x, line.size().y), Sense::hover());
    if ui.is_rect_visible(rect) {
        line.paint(
            ui,
            pos2(rect.left() + indent, rect.top()),
            palette.secondary,
        );
    }
}

/// The thin rule between groups of rows, with the group gap above and below.
pub fn rule(ui: &mut Ui, palette: &Palette) {
    ui.add_space(GROUP_GAP - ROW_GAP);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        egui::Stroke::new(1.0, palette.outline.gamma_multiply(0.5)),
    );
    ui.add_space(GROUP_GAP);
}

/// Lays a row out on the Forms grid: the label right-aligned in its column
/// with its first line centred on `line` (the field's first text line),
/// the field column top-down from the row's top. Under [`NARROW`] the label
/// goes above the field. Ends with the row gap.
fn form_row<R>(
    ui: &mut Ui,
    palette: &Palette,
    label: &str,
    line: f32,
    field: impl FnOnce(&mut Ui) -> R,
) -> (egui::Rect, R) {
    let width = ui.available_width();
    let top = ui.cursor().min;
    let inner = if width < NARROW {
        if !label.is_empty() {
            super::widgets::rich_text(ui, label, theme::medium(TYPE_SCALE[2]), palette.text);
        }
        ui.scope(|ui| {
            ui.set_width(width);
            field(ui)
        })
        .inner
    } else {
        let offset = field_offset(width);
        let field_rect = egui::Rect::from_min_size(
            pos2(top.x + offset, top.y),
            vec2((width - offset).max(1.0), f32::INFINITY),
        );
        let inner = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .max_rect(field_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    field(ui)
                },
            )
            .inner;
        if !label.is_empty() {
            let text = super::widgets::line(
                ui,
                label,
                theme::regular(TYPE_SCALE[2]),
                palette.text,
                LABEL_WIDTH,
                2,
            );
            let first = ui.fonts_mut(|fonts| fonts.row_height(&theme::regular(TYPE_SCALE[2])));
            let at = pos2(
                top.x + LABEL_WIDTH - text.size().x,
                top.y + line - first / 2.0,
            );
            let rect = egui::Rect::from_min_size(at, text.size());
            if ui.is_rect_visible(rect) {
                text.paint(ui, at, palette.text);
            }
            // A label taller than its field pushes the next row down.
            if rect.bottom() > ui.cursor().top() {
                ui.advance_cursor_after_rect(egui::Rect::from_min_max(top, rect.max));
            }
        }
        inner
    };
    let rect = egui::Rect::from_min_max(top, pos2(top.x + width, ui.min_rect().bottom()));
    ui.add_space(ROW_GAP);
    (rect, inner)
}

/// A one-line text field at the control height, its value centred in it
/// as the label beside it is.
pub fn text(ui: &mut Ui, value: &mut String, width: f32) -> egui::Response {
    edit(ui, egui::TextEdit::singleline(value), width)
}

/// As [`text`], for a field with a hint, an id or a hidden value of its own.
pub fn edit(ui: &mut Ui, field: egui::TextEdit<'_>, width: f32) -> egui::Response {
    ui.add_sized(
        vec2(width.min(ui.available_width()), CONTROL_HEIGHT),
        field.vertical_align(Align::Center),
    )
}

/// A button of a settings row, with an icon before its name where that
/// tells more: every one has the same height and corners.
pub fn button(ui: &mut Ui, icon: Option<theme::Icon>, name: &str) -> egui::Response {
    let button = match icon {
        Some(icon) => {
            let color = ui.visuals().widgets.inactive.fg_stroke.color;
            egui::Button::image_and_text(icon.image(color, 15.0), name)
        }
        None => egui::Button::new(name),
    };
    let response = ui.add(button);
    theme::reveal_focus(&response);
    response
}

/// The button that finishes a form in a settings row.
pub fn primary_button(ui: &mut Ui, palette: &Palette, name: &str) -> egui::Response {
    let response = ui.add(
        egui::Button::new(egui::RichText::new(name).color(palette.on_accent)).fill(palette.accent),
    );
    theme::reveal_focus(&response);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Rect;
    /// A text field's value sits in the middle of the field's height, as
    /// the label beside it does (owner report, 2026-12-20).
    #[test]
    fn a_text_field_centres_its_value_vertically() {
        let ctx = egui::Context::default();
        let mut field = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                style(ui);
                let mut value = String::from("fi");
                field = Some(text(ui, &mut value, SHORT_WIDTH).rect);
            },
        );
        output.textures_delta.clear();
        let field = field.expect("the field is laid out");
        let mut value = None;
        fn find(shape: &egui::Shape, out: &mut Option<Rect>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| find(s, out)),
                egui::Shape::Text(text) if text.galley.text() == "fi" => {
                    *out = Some(text.galley.rect.translate(text.pos.to_vec2()));
                }
                _ => {}
            }
        }
        for clipped in &output.shapes {
            find(&clipped.shape, &mut value);
        }
        let value = value.expect("the value is painted");
        assert_eq!(field.height(), CONTROL_HEIGHT);
        assert!(
            (value.center().y - field.center().y).abs() <= 1.0,
            "value {value:?} is not centred in field {field:?}"
        );
    }

    #[test]
    fn a_long_path_keeps_its_start_and_its_file_name() {
        let path = "/Users/someone/Library/Application Support/Solmu/state/solmu.log";
        let fits = |text: &str| text.chars().count() <= 30;
        let shown = middle_elided(path, fits);
        assert_eq!(shown.chars().count(), 30);
        assert!(shown.starts_with("/Users/someone"));
        assert!(shown.ends_with("solmu.log"));
        assert!(shown.contains('…'));
        assert_eq!(middle_elided("/tmp/a", fits), "/tmp/a");
    }

    #[test]
    fn the_field_column_follows_the_label_column_and_keeps_the_approved_scale() {
        assert_eq!(field_offset(680.0), LABEL_WIDTH + COLUMN_GAP);
        assert_eq!(field_offset(NARROW - 1.0), 0.0);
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
        assert!((rect("First").left() - (LABEL_WIDTH + COLUMN_GAP)).abs() < 0.5);
        assert!(rect("First").height() >= CONTROL_HEIGHT);
    }
}
