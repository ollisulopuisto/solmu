//! Issue #688 on screen, with the synthetic `#vikasietotila` group: the
//! info panel's "Name in Solmu" and "Also find by" fields, the own name in
//! the chat list and the header, and a search that finds the chat by an
//! other name while its row keeps the displayed name.

use super::tests::app;
use super::*;
use egui::accesskit::Role;
use egui::epaint::Shape;

const WIDTH: f32 = 1180.0;
const HEIGHT: f32 = 1200.0;
const PANEL: f32 = 340.0;

struct Node {
    label: String,
    value: String,
    role: Role,
    rect: egui::Rect,
}

struct Bench {
    app: App,
    ctx: egui::Context,
    time: f64,
}

impl Bench {
    fn new(flags: &str) -> Self {
        let mut app = app();
        app.settings.info_pane_width = PANEL;
        apply_flags(&mut app, Some(flags));
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let mut bench = Self {
            app,
            ctx,
            time: 10.0,
        };
        for _ in 0..4 {
            bench.frame(Vec::new());
        }
        bench
    }

    /// One frame: its accessibility nodes and its painted texts.
    fn frame(&mut self, events: Vec<egui::Event>) -> (Vec<Node>, Vec<(String, egui::Rect)>) {
        self.time += 0.1;
        self.ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(WIDTH, HEIGHT),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                let ctx = ui.ctx().clone();
                self.app.background_frame(&ctx);
                self.app.frame_ui(ui);
            },
        );
        output.textures_delta.clear();
        let scale = self.ctx.pixels_per_point() as f64;
        let nodes = output
            .platform_output
            .accesskit_update
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        let b = node.bounds()?;
                        Some(Node {
                            label: node.label().unwrap_or_default().to_owned(),
                            value: node.value().unwrap_or_default().to_owned(),
                            role: node.role(),
                            rect: egui::Rect::from_min_max(
                                egui::pos2((b.x0 / scale) as f32, (b.y0 / scale) as f32),
                                egui::pos2((b.x1 / scale) as f32, (b.y1 / scale) as f32),
                            ),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            painted(&clipped.shape, &mut texts);
        }
        (nodes, texts)
    }

    /// A settled frame's nodes and texts.
    fn settled(&mut self) -> (Vec<Node>, Vec<(String, egui::Rect)>) {
        self.frame(Vec::new());
        self.frame(Vec::new())
    }

    fn click(&mut self, at: egui::Pos2) {
        let press = |down| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
    }

    /// Clicks into a field, types `text` and presses Enter.
    fn type_into(&mut self, field: egui::Rect, text: &str) {
        self.click(field.center());
        self.frame(vec![egui::Event::Text(text.into())]);
        self.frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.settled();
    }
}

fn painted(shape: &Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        Shape::Text(text) => out.push((
            text.galley.text().to_owned(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| painted(shape, out)),
        _ => {}
    }
}

fn in_panel(rect: egui::Rect) -> bool {
    rect.left() >= WIDTH - PANEL - 10.0
}

fn panel_texts(texts: &[(String, egui::Rect)]) -> Vec<&str> {
    texts
        .iter()
        .filter(|(_, rect)| in_panel(*rect))
        .map(|(text, _)| text.as_str())
        .collect()
}

/// The panel's text fields, top to bottom.
fn panel_fields(nodes: &[Node]) -> Vec<&Node> {
    let mut fields: Vec<&Node> = nodes
        .iter()
        .filter(|node| node.role == Role::TextInput && in_panel(node.rect))
        .collect();
    fields.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    fields
}

fn describe(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .map(|n| format!("{:?} {:?} {:?}", n.role, n.label, n.value))
        .collect()
}

/// Group info has the name field, holding the own name, with the real name
/// as its placeholder; the real-name line under the title; and the other
/// names, each with a remove button, above an "Add a name" field. All of it
/// sits above the members.
#[test]
fn group_info_has_the_name_field_and_the_other_names_above_the_members() {
    let mut bench = Bench::new("chat-names,info");
    let (nodes, texts) = bench.settled();
    let shown = panel_texts(&texts);
    for text in [
        "Name in Solmu",
        "Also find by",
        "Called #vikasietotila for everyone else",
        "turvatila",
        "Häiriötilanne",
    ] {
        assert!(shown.contains(&text), "{text:?} is shown: {shown:?}");
    }
    let fields = panel_fields(&nodes);
    assert_eq!(
        fields.len(),
        2,
        "the name and the add fields: {:?}",
        describe(&nodes)
    );
    assert_eq!(fields[0].value, NAMED_CHAT_OWN, "the name field holds it");
    for name in NAMED_CHAT_OTHER {
        let label = format!("Remove {name}");
        assert!(
            nodes
                .iter()
                .any(|node| node.role == Role::Button && node.label == label),
            "{label:?}: {:?}",
            describe(&nodes)
        );
    }
    let members = texts
        .iter()
        .find(|(text, rect)| in_panel(*rect) && text.starts_with("Members ("))
        .map(|(_, rect)| rect.top())
        .unwrap_or(f32::INFINITY);
    assert!(
        fields[1].rect.bottom() < members,
        "the fields are above the members"
    );
}

/// The UI copy never names the mechanism.
#[test]
fn the_panel_never_says_alias_local_nickname_or_override() {
    let mut bench = Bench::new("chat-names,info");
    let (nodes, texts) = bench.settled();
    let mut words: Vec<String> = panel_texts(&texts)
        .into_iter()
        .map(str::to_lowercase)
        .collect();
    words.extend(
        nodes
            .iter()
            .filter(|node| in_panel(node.rect))
            .map(|node| node.label.to_lowercase()),
    );
    for banned in ["alias", "local", "nickname", "override"] {
        assert!(
            !words.iter().any(|text| text.contains(banned)),
            "{banned:?} in {words:?}"
        );
    }
}

/// Typing a name into the field gives the chat that name; typing into
/// "Add a name" adds an other name; a remove button takes one away.
#[test]
fn the_fields_set_the_name_and_add_and_remove_other_names() {
    let mut bench = Bench::new("chat-names,info");
    bench.app.set_chat_name(NAMED_CHAT, "");
    for name in NAMED_CHAT_OTHER {
        bench.app.remove_chat_other_name(NAMED_CHAT, name);
    }
    let (nodes, texts) = bench.settled();
    assert!(
        !panel_texts(&texts)
            .iter()
            .any(|text| text.ends_with("for everyone else")),
        "no real-name line without an own name"
    );
    let fields = panel_fields(&nodes);
    assert_eq!(fields.len(), 2, "{:?}", describe(&nodes));
    let (name, add) = (fields[0].rect, fields[1].rect);

    bench.type_into(name, "vikis");
    let chat = bench.app.chat(NAMED_CHAT).cloned().unwrap();
    assert_eq!(bench.app.chat_title(&chat), "vikis", "named from the field");

    let (nodes, _) = bench.settled();
    let add = panel_fields(&nodes).get(1).map_or(add, |node| node.rect);
    bench.type_into(add, "turvatila");
    assert_eq!(bench.app.chat_other_names(&chat), ["turvatila"]);

    let (nodes, _) = bench.settled();
    let remove = nodes
        .iter()
        .find(|node| node.role == Role::Button && node.label == "Remove turvatila")
        .map(|node| node.rect)
        .unwrap_or_else(|| panic!("a remove button: {:?}", describe(&nodes)));
    bench.click(remove.center());
    bench.settled();
    assert!(bench.app.chat_other_names(&chat).is_empty(), "removed");
}

/// The chat list's right edge in these frames; the conversation starts
/// after it.
const LIST_EDGE: f32 = 345.0;

/// Whether a painted text is a title reading `name`, alone or before the
/// network (" · Discord").
fn titled(text: &str, name: &str) -> bool {
    text == name || text.starts_with(&format!("{name} · "))
}

/// The chat list row and the conversation header show the own name; the
/// real name is the title nowhere.
#[test]
fn the_chat_list_and_the_header_show_the_own_name() {
    let mut bench = Bench::new("chat-names");
    let (_, texts) = bench.settled();
    let row = texts
        .iter()
        .any(|(text, rect)| rect.right() < LIST_EDGE && titled(text, NAMED_CHAT_OWN));
    let header = texts
        .iter()
        .any(|(text, rect)| rect.left() > LIST_EDGE && titled(text, NAMED_CHAT_OWN));
    assert!(row, "the row: {texts:?}");
    assert!(header, "the header: {texts:?}");
    assert!(
        !texts.iter().any(|(text, _)| titled(text, NAMED_CHAT_REAL)),
        "the real name is not a title: {texts:?}"
    );
}

/// Searching for an other name, without its capital and dots, lists the
/// chat under its displayed name, not under the name that matched.
#[test]
fn a_search_for_an_other_name_lists_the_chat_under_its_own_name() {
    let mut bench = Bench::new("chat-names-search");
    let (_, texts) = bench.settled();
    let rows: Vec<&str> = texts
        .iter()
        .filter(|(_, rect)| rect.right() < LIST_EDGE)
        .map(|(text, _)| text.as_str())
        .collect();
    assert!(
        rows.iter().any(|text| titled(text, NAMED_CHAT_OWN)),
        "the row is found: {rows:?}"
    );
    assert!(
        !rows.iter().any(|text| text.contains("Häiriötilanne")),
        "the matched name is not the title: {rows:?}"
    );
}
