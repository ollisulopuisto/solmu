//! The keyboard focus ring's geometry (Selkeä S-24): two points wide, two
//! points outside the control's edge, its corners following the control's
//! drawn radius, and never cut off by the scroll area or bar the control
//! sits in. Full-width list rows and menu items, whose neighbours touch
//! them, ring inside their own edge instead. The ring keeps 3:1 against
//! everything it can lie on, in every built-in theme.

use egui::Color32;
use egui::epaint::{ClippedShape, RectShape, Shape};

use super::tests::{app, render};
use crate::app::App;
use crate::model::{Content, MediaState};
use crate::settings::ThemeChoice;
use crate::theme::Palette;

/// The ring's width and its gap from the control's edge.
const WIDTH: f32 = 2.0;
const OFFSET: f32 = 2.0;

/// The built-in themes: the Messages theme follows the system's appearance.
const THEMES: [(ThemeChoice, bool); 4] = [
    (ThemeChoice::Dark, true),
    (ThemeChoice::Light, false),
    (ThemeChoice::Messages, true),
    (ThemeChoice::Messages, false),
];

fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<ClippedShape> {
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
    output.shapes
}

/// An app in `theme`, `dark` when the theme follows the system, with
/// `flags` applied and a few frames laid out.
fn themed(theme: ThemeChoice, dark: bool, flags: Option<&str>) -> (App, egui::Context) {
    let mut app = app();
    app.settings.theme = theme;
    super::apply_flags(&mut app, flags);
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    ctx.options_mut(|options| {
        options.fallback_theme = if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
    });
    app.attach(&ctx);
    render(&mut app, &ctx);
    assert_eq!(app.palette.dark, dark, "{theme:?}: the palette follows it");
    (app, ctx)
}

fn tab() -> Vec<egui::Event> {
    vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]
}

/// Tab, then frames enough for focus, scrolling and the ring to settle.
/// Returns the last frame's shapes.
fn tab_and_settle(app: &mut App, ctx: &egui::Context) -> Vec<ClippedShape> {
    frame(app, ctx, tab());
    frame(app, ctx, Vec::new());
    frame(app, ctx, Vec::new())
}

/// Focus `id` as keyboard navigation would, and settle.
fn focus(app: &mut App, ctx: &egui::Context, id: egui::Id) -> Vec<ClippedShape> {
    ctx.data_mut(|data| data.insert_temp(crate::theme::keyboard_focus_id(), true));
    ctx.memory_mut(|memory| memory.request_focus(id));
    frame(app, ctx, Vec::new());
    frame(app, ctx, Vec::new())
}

/// Every rect painted this frame, with its clip.
fn rects(shapes: &[ClippedShape]) -> Vec<(RectShape, egui::Rect)> {
    fn walk(shape: &Shape, clip: egui::Rect, out: &mut Vec<(RectShape, egui::Rect)>) {
        match shape {
            Shape::Rect(rect) => out.push((rect.clone(), clip)),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, clip, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, clipped.clip_rect, &mut out);
    }
    out
}

/// Whether `shape` is a focus ring's stroke: two points wide, unfilled.
fn is_ring(shape: &RectShape) -> bool {
    shape.stroke.width == WIDTH && shape.fill == Color32::TRANSPARENT
}

fn near(a: egui::Rect, b: egui::Rect, tolerance: f32) -> bool {
    (a.min - b.min).abs().max_elem() <= tolerance && (a.max - b.max).abs().max_elem() <= tolerance
}

/// The element the focus ring goes around this frame.
fn ringed(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|data| data.get_temp::<egui::Rect>(crate::ui::focus_ring_id()))
}

/// What is drawn at `element` this frame, the focus ring aside: a frame or
/// fill at its rect (within a point, as a raised control sits a point up),
/// a disc filling it, or an outline (a Messages-style bubble) filling it.
/// `None` when nothing is drawn there, as for a frameless icon button;
/// `Some(radius)` with the drawn corner radius, unknown for an outline.
fn drawn_radius(shapes: &[ClippedShape], element: egui::Rect) -> Option<Option<f32>> {
    fn walk(shape: &Shape, element: egui::Rect, out: &mut Vec<Option<f32>>) {
        match shape {
            Shape::Rect(rect)
                if !is_ring(rect)
                    && rect.blur_width == 0.0
                    && (rect.fill.a() > 0 || rect.stroke.width > 0.0)
                    && near(rect.rect, element, 1.0) =>
            {
                let corners = rect.corner_radius;
                out.push(Some(f32::from(
                    corners.nw.max(corners.ne).max(corners.sw).max(corners.se),
                )));
            }
            Shape::Circle(circle)
                if (circle.center - element.center()).length() < 0.5
                    && (circle.radius * 2.0 - element.width()).abs() < 1.0
                    && (element.width() - element.height()).abs() < 1.0 =>
            {
                out.push(Some(circle.radius));
            }
            Shape::Path(path)
                if path.fill.a() > 0 && near(path.visual_bounding_rect(), element, 1.0) =>
            {
                out.push(None);
            }
            Shape::Mesh(mesh) if near(mesh.calc_bounds(), element, 1.0) => out.push(None),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, element, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, element, &mut out);
    }
    let radius = out.iter().flatten().copied().reduce(f32::max);
    (!out.is_empty()).then_some(radius)
}

/// `top`, which may be see-through, laid over the opaque `base`.
fn over(top: Color32, base: Color32) -> Color32 {
    // Color32 is premultiplied.
    let keep = 1.0 - f32::from(top.a()) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) + f32::from(b) * keep).round().min(255.0) as u8;
    Color32::from_rgb(
        mix(top.r(), base.r()),
        mix(top.g(), base.g()),
        mix(top.b(), base.b()),
    )
}

/// What an outside ring can lie on in `palette`: the panels, banners and
/// headers (panel), the window, cards and fields (surface), menus and toasts
/// (overlay), the chat, the composer's fill, and in the Messages theme's
/// glass its see-through chat and pills over an opaque window.
fn grounds(palette: &Palette) -> Vec<(&'static str, Color32)> {
    let mut grounds = vec![
        ("panel", palette.panel),
        ("window", palette.window),
        ("surface", palette.surface),
        ("menu", palette.overlay),
        ("chat", palette.chat),
        ("composer", palette.composer_fill()),
    ];
    if palette.vibrant() {
        let chat = over(palette.vibrant_chat(palette.chat), palette.window);
        grounds.push(("glass chat", chat));
        grounds.push(("glass pill", over(palette.glass(), chat)));
        grounds.push((
            "glass header",
            over(palette.vibrant_header(palette.chat), chat),
        ));
    }
    grounds
}

fn assert_ring_contrast(what: &str, color: Color32, grounds: &[(&str, Color32)]) {
    for (ground, background) in grounds {
        let ratio = crate::theme::contrast(color, *background);
        assert!(
            ratio >= 3.0,
            "{what}: ring {color:?} on {ground} {background:?} is {ratio:.2}:1"
        );
    }
}

/// Asserts the outside ring around the focused element: two points wide,
/// two points out, around the focused widget itself or around what it
/// draws, its corners the drawn radius plus the gap, all of it showing,
/// and 3:1 on everything it can lie on.
fn assert_outside_ring(
    what: &str,
    shapes: &[ClippedShape],
    ctx: &egui::Context,
    palette: &Palette,
    need_drawn: bool,
) {
    let focused = ctx
        .memory(|memory| memory.focused())
        .unwrap_or_else(|| panic!("{what}: nothing focused"));
    let response = ctx
        .read_response(focused)
        .unwrap_or_else(|| panic!("{what}: {focused:?} is not drawn"));
    let element = ringed(ctx).unwrap_or_else(|| panic!("{what}: {focused:?} has no ring"));
    let drawn = drawn_radius(shapes, element);
    assert!(
        element == response.rect || drawn.is_some(),
        "{what}: the ring goes around {element:?}, neither the focused widget {:?} \
         nor anything drawn",
        response.rect
    );
    assert!(
        !need_drawn || drawn.is_some(),
        "{what}: nothing drawn at {element:?}"
    );
    let expected = element.expand(OFFSET);
    let found = rects(shapes)
        .into_iter()
        .find(|(shape, _)| is_ring(shape) && near(shape.rect, expected, 0.01))
        .unwrap_or_else(|| {
            panic!(
                "{what}: no two-point ring at {expected:?} around {element:?}; rings: {:?}",
                rects(shapes)
                    .iter()
                    .filter(
                        |(shape, _)| shape.stroke.width > 0.0 && shape.fill == Color32::TRANSPARENT
                    )
                    .map(|(shape, _)| (shape.rect, shape.stroke.width, shape.stroke_kind))
                    .collect::<Vec<_>>()
            )
        });
    let (shape, clip) = found;
    assert_eq!(
        shape.stroke_kind,
        egui::StrokeKind::Outside,
        "{what}: the stroke lies outside its rect"
    );
    if let Some(Some(radius)) = drawn {
        assert_eq!(
            shape.corner_radius,
            egui::CornerRadius::from(radius + OFFSET),
            "{what}: corners follow the drawn radius {radius}"
        );
    }
    let outer = element.expand(OFFSET + WIDTH);
    assert!(
        clip.contains_rect(outer),
        "{what}: the ring {outer:?} is cut by its clip {clip:?}"
    );
    assert_ring_contrast(what, shape.stroke.color, &grounds(palette));
}

/// The widget AccessKit names `label`, as last drawn.
fn widget_labelled(app: &mut App, ctx: &egui::Context, label: &str) -> (egui::Id, egui::LayerId) {
    ctx.enable_accesskit();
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
    let update = output
        .platform_output
        .accesskit_update
        .expect("accessibility tree");
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .map(|(id, _)| *id)
        .unwrap_or_else(|| panic!("nothing is labelled {label:?}"));
    ctx.viewport(|viewport| {
        viewport
            .prev_pass
            .widgets
            .layers()
            .find_map(|(layer, widgets)| {
                widgets
                    .iter()
                    .find(|widget| widget.id.accesskit_id() == node)
                    .map(|widget| (widget.id, *layer))
            })
    })
    .unwrap_or_else(|| panic!("{label:?} is no widget"))
}

/// A toolbar icon button in the chat's header bar: the ring sits two points
/// outside the button, follows its drawn corners, and the bar does not clip
/// it.
#[test]
fn a_toolbar_icon_button_rings_two_points_outside_its_edge() {
    let (mut app, ctx) = themed(ThemeChoice::Dark, true, None);
    let mut shapes = Vec::new();
    let mut found = false;
    for _ in 0..30 {
        shapes = tab_and_settle(&mut app, &ctx);
        let rect = ctx
            .memory(|memory| memory.focused())
            .and_then(|focused| ctx.read_response(focused))
            .map(|response| response.rect);
        if let Some(rect) = rect
            && rect.top() < crate::theme::TOP_BAR_HEIGHT
            && rect.left() > 352.0
        {
            found = true;
            break;
        }
    }
    assert!(found, "Tab reaches a button in the chat's header bar");
    let palette = app.palette;
    assert_outside_ring("header button", &shapes, &ctx, &palette, true);
}

/// Every Tab stop on the main screen, from the composer's buttons and field
/// to the rail, the list's filters and switch, the chat search field and the
/// message list's bubble inside its scroll area, wears the same outside
/// ring, never clipped, in every built-in theme.
#[test]
fn every_tab_stop_on_the_main_screen_rings_two_points_outside() {
    for (theme, dark) in THEMES {
        let (mut app, ctx) = themed(theme, dark, None);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..25 {
            let shapes = tab_and_settle(&mut app, &ctx);
            let Some(focused) = ctx.memory(|memory| memory.focused()) else {
                continue;
            };
            seen.insert(focused);
            let palette = app.palette;
            assert_outside_ring(
                &format!("{theme:?} dark={dark} {focused:?}"),
                &shapes,
                &ctx,
                &palette,
                false,
            );
        }
        assert!(
            seen.len() > 10,
            "{theme:?}: Tab visited {} stops",
            seen.len()
        );
        for id in ["chat-search", "composer-text"] {
            assert!(
                seen.contains(&egui::Id::new(id)),
                "{theme:?}: {id} was among them"
            );
        }
    }
}

/// A chat list row fills the list edge to edge, its neighbours touching
/// it, so its ring goes inside the row's card (the shape a selected or
/// hovered row shows) instead, widened left to the row's edge so that it
/// goes around the favourite heart's gutter: two points wide, the card's
/// corners, and at
/// least 3:1 against the selected card as it shows, the Messages theme's
/// see-through tint over the list included.
#[test]
fn a_focused_chat_row_rings_its_card_inside_with_three_to_one_contrast() {
    for (theme, dark) in THEMES {
        let (mut app, ctx) = themed(theme, dark, None);
        let chat = app.open_chat.clone().expect("a chat is open");
        let widget = ctx
            .data(|data| {
                data.get_temp::<egui::Id>(crate::ui::chats::chat_row_id(&chat).with("widget"))
            })
            .expect("the open chat's row is drawn");
        let shapes = focus(&mut app, &ctx, widget);
        let palette = app.palette;
        let what = format!("{theme:?} dark={dark}");
        let row = ctx
            .data(|data| data.get_temp::<egui::Rect>(crate::ui::chats::chat_row_id(&chat)))
            .expect("the row's rect is kept");
        // The card, widened left to the row's edge around the heart's gutter.
        let mut card = row.shrink2(egui::vec2(8.0, 2.0));
        card.min.x = row.left();
        let (shape, clip) = rects(&shapes)
            .into_iter()
            .find(|(shape, _)| is_ring(shape) && near(shape.rect, card, 0.01))
            .unwrap_or_else(|| panic!("{what}: no two-point ring on the row's card {card:?}"));
        assert_eq!(shape.stroke_kind, egui::StrokeKind::Inside, "{what}");
        assert_eq!(
            shape.corner_radius,
            egui::CornerRadius::same(crate::theme::RADIUS + 2),
            "{what}: the card's corners"
        );
        assert!(clip.contains_rect(card), "{what}: {card:?} cut by {clip:?}");
        let shown = if palette.vibrant() {
            over(palette.tint(crate::theme::TINT_SELECTED), palette.panel)
        } else {
            palette.surface_active
        };
        assert_ring_contrast(&what, shape.stroke.color, &[("selected row", shown)]);
    }
}

/// Menu items are stacked edge to edge in their menu, so a focused item's
/// ring goes inside the item: none of it reaches the items around it or
/// past the menu's edge, and it keeps 3:1 on the menu.
#[test]
fn a_focused_menu_item_rings_inside_the_item_and_its_menu() {
    for (theme, dark) in THEMES {
        let (mut app, ctx) = themed(theme, dark, Some("chat-menu"));
        let what = format!("{theme:?} dark={dark}");
        let (item, layer) = widget_labelled(&mut app, &ctx, "Mute");
        assert_eq!(layer.order, egui::Order::Foreground, "{what}: in a menu");
        let shapes = focus(&mut app, &ctx, item);
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(item),
            "{what}: the item has focus"
        );
        let rect = ctx.read_response(item).expect("the item is drawn").rect;
        let palette = app.palette;
        let menu = rects(&shapes)
            .into_iter()
            .filter(|(shape, _)| {
                shape.fill == palette.overlay
                    && shape.blur_width == 0.0
                    && shape.rect.contains_rect(rect)
            })
            .map(|(shape, _)| shape.rect)
            .max_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{what}: no menu drawn around {rect:?}"));
        let rings: Vec<_> = rects(&shapes)
            .into_iter()
            .filter(|(shape, _)| is_ring(shape) && shape.rect.intersects(rect.expand(OFFSET)))
            .collect();
        assert_eq!(rings.len(), 1, "{what}: one ring on the item");
        let (shape, _) = &rings[0];
        let outer = match shape.stroke_kind {
            egui::StrokeKind::Inside => shape.rect,
            egui::StrokeKind::Middle => shape.rect.expand(WIDTH / 2.0),
            egui::StrokeKind::Outside => shape.rect.expand(WIDTH),
        };
        assert!(
            rect.contains_rect(outer),
            "{what}: the ring {outer:?} reaches past the item {rect:?}"
        );
        assert!(
            menu.contains_rect(outer),
            "{what}: the ring {outer:?} reaches past the menu {menu:?}"
        );
        assert_ring_contrast(&what, shape.stroke.color, &[("menu", palette.overlay)]);
    }
}

/// The download disc on a carousel card's picture keeps its own one-point
/// focus edge in the link colour: the stronger focus ring does not restyle
/// it.
#[test]
fn a_card_picture_download_keeps_its_one_point_focus_edge() {
    let (mut app, ctx) = themed(ThemeChoice::Dark, true, Some("carousel"));
    let chat = app.open_chat.clone().expect("a chat is open");
    let conversation = app
        .conversations
        .get_mut(&chat)
        .expect("the chat is loaded");
    let message = conversation
        .messages
        .iter_mut()
        .find(|message| matches!(message.content, Content::Interactive { .. }))
        .expect("the carousel message");
    if let Content::Interactive {
        card: Some(card), ..
    } = &mut message.content
    {
        for item in &mut card.carousel {
            if let Some(image) = &mut item.image {
                image.path = None;
                image.state = MediaState::Idle;
            }
        }
    }
    render(&mut app, &ctx);
    let (picture, _) = widget_labelled(&mut app, &ctx, "Download card image");
    let shapes = focus(&mut app, &ctx, picture);
    let rect = ctx
        .read_response(picture)
        .expect("the picture is drawn")
        .rect;
    let link = app.conversation_palette().link;
    let edge = rects(&shapes)
        .into_iter()
        .find(|(shape, _)| shape.stroke.color == link && near(shape.rect, rect.shrink(1.0), 0.01))
        .unwrap_or_else(|| panic!("no link-coloured focus edge on the picture {rect:?}"));
    assert_eq!(
        edge.0.stroke.width, 1.0,
        "the download edge stays one point"
    );
}

/// Everything drawn inside `row` this frame, as clipped bounds, other than
/// the row's own full-width card, shadow or line and the focus ring.
fn drawn_in_row(shapes: &[ClippedShape], row: egui::Rect) -> Vec<(String, egui::Rect)> {
    fn walk(shape: &Shape, clip: egui::Rect, row: egui::Rect, out: &mut Vec<(String, egui::Rect)>) {
        if let Shape::Vec(shapes) = shape {
            shapes.iter().for_each(|shape| walk(shape, clip, row, out));
            return;
        }
        if let Shape::Rect(rect) = shape
            && (is_ring(rect) || rect.rect.width() >= row.width() - 20.0)
        {
            return;
        }
        let bounds = shape.visual_bounding_rect().intersect(clip);
        if bounds.is_positive() && row.expand(1.0).contains_rect(bounds) {
            let kind = match shape {
                Shape::Mesh(_) | Shape::Rect(_) => "icon or picture",
                Shape::Text(text) => {
                    out.push((format!("text {:?}", text.galley.text()), bounds));
                    return;
                }
                Shape::Circle(_) => "dot",
                _ => "shape",
            };
            out.push((kind.to_owned(), bounds));
        }
    }
    let mut out = Vec::new();
    for clipped in shapes {
        walk(&clipped.shape, clipped.clip_rect, row, &mut out);
    }
    out
}

/// A focused chat row's ring never crosses anything the row draws: the
/// favourite heart in the left gutter, the avatar, the name, the time and
/// the unread mark each lie wholly inside the ring or wholly outside it,
/// whether the row is plain, hovered or selected. The ring keeps 3:1 on
/// the row's card and on the list around the card.
#[test]
fn a_focused_chat_rows_ring_crosses_none_of_its_icons_or_text() {
    let chat = super::SAMPLES[2].id;
    for (theme, dark) in THEMES {
        for state in ["plain", "hovered", "selected"] {
            let (mut app, ctx) = themed(theme, dark, None);
            let what = format!("{theme:?} dark={dark} {state}");
            assert!(
                app.chats
                    .iter()
                    .any(|listed| listed.id == chat && listed.favorite),
                "{what}: the row shows the favourite heart"
            );
            if state == "selected" {
                app.open_chat = Some(chat.into());
                render(&mut app, &ctx);
            }
            let row = ctx
                .data(|data| data.get_temp::<egui::Rect>(crate::ui::chats::chat_row_id(chat)))
                .expect("the row's rect is kept");
            if state == "hovered" {
                frame(
                    &mut app,
                    &ctx,
                    vec![egui::Event::PointerMoved(
                        row.right_center() - egui::vec2(30.0, 0.0),
                    )],
                );
            }
            let widget = ctx
                .data(|data| {
                    data.get_temp::<egui::Id>(crate::ui::chats::chat_row_id(chat).with("widget"))
                })
                .expect("the row is drawn");
            let shapes = focus(&mut app, &ctx, widget);
            let rings: Vec<_> = rects(&shapes)
                .into_iter()
                .filter(|(shape, _)| is_ring(shape) && shape.rect.intersects(row))
                .collect();
            assert_eq!(rings.len(), 1, "{what}: one ring on the row");
            let ring = &rings[0].0;
            let (outer, inner) = match ring.stroke_kind {
                egui::StrokeKind::Inside => (ring.rect, ring.rect.shrink(WIDTH)),
                egui::StrokeKind::Middle => {
                    (ring.rect.expand(WIDTH / 2.0), ring.rect.shrink(WIDTH / 2.0))
                }
                egui::StrokeKind::Outside => (ring.rect.expand(WIDTH), ring.rect),
            };
            let drawn = drawn_in_row(&shapes, row);
            let heart_gutter = row.left() + 14.0;
            assert!(
                drawn
                    .iter()
                    .any(|(kind, bounds)| kind == "icon or picture"
                        && bounds.right() <= heart_gutter),
                "{what}: the heart is drawn in the row's left gutter: {drawn:?}"
            );
            let palette = app.palette;
            let card = if state == "plain" {
                palette.panel
            } else if palette.vibrant() {
                let tint = if state == "selected" {
                    crate::theme::TINT_SELECTED
                } else {
                    crate::theme::TINT_HOVER
                };
                over(palette.tint(tint), palette.panel)
            } else if state == "selected" {
                palette.surface_active
            } else {
                palette.surface_hover
            };
            assert_ring_contrast(
                &what,
                ring.stroke.color,
                &[("row card", card), ("list beside the card", palette.panel)],
            );
            for (kind, bounds) in &drawn {
                assert!(
                    inner.contains_rect(*bounds) || !outer.intersects(*bounds),
                    "{what}: the ring {outer:?} (row {row:?}, clip {:?}) crosses the {kind} at {bounds:?}",
                    rings[0].1
                );
            }
        }
    }
}
