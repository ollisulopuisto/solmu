//! One-level local list groups. Every alias opens the original chat.
use crate::{
    app::{App, ListedChat},
    flat_groups::Member,
    model::{Action, Chat, ChatId},
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct State {
    pub name: String,
    /// Popup sizing passes cannot keep text focus; wait for its visible pass.
    focus_name: bool,
    pub assigning: Option<(Member, Vec<u64>)>,
    /// Headings folded shut this session: a group's id, or `None` for Other.
    pub collapsed: HashSet<Option<u64>>,
    /// Recent sections opened past their unread filter this session: a
    /// group's id, or `None` for Other.
    pub show_all: HashSet<Option<u64>>,
    /// The heading the group jump last landed on: a group's id, or `None`
    /// for Other.
    pub jumped: Option<Option<u64>>,
    /// A queued jump direction (true: next, false: previous), consumed by
    /// the list pass that knows the section order.
    pub jump: Option<bool>,
    /// A queued fold-everything request from a menu entry or the toggle
    /// chord, consumed by the list pass that owns the sections.
    pub fold: Option<Fold>,
    /// The heading a jump must still scroll to and focus: the list pass
    /// clears it when that heading is drawn.
    jump_pending: Option<Option<u64>>,
    /// Demo/test instrumentation: actual alias widgets built in the last frame.
    #[cfg(any(test, feature = "demo"))]
    pub built_rows: usize,
}

/// Who a chat is, borrowed from the chat or from a saved `Member`. The list
/// asks for every chat on every frame, so asking must not copy.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Identity<'a> {
    account: &'a str,
    origin: Option<&'a str>,
    bridge_account: Option<&'a str>,
    chat: &'a str,
}
impl<'a> Identity<'a> {
    fn of(app: &'a App, chat: &'a Chat) -> Self {
        Self {
            account: &app.account().id.0,
            origin: chat.backend_origin.as_deref(),
            bridge_account: chat.backend_account.as_deref(),
            chat: &chat.id,
        }
    }
    fn saved(member: &'a Member) -> Self {
        Self {
            account: &member.account,
            origin: member.origin.as_deref(),
            bridge_account: member.bridge_account.as_deref(),
            chat: &member.chat,
        }
    }
    fn to_member(self) -> Member {
        Member {
            account: self.account.into(),
            origin: self.origin.map(Into::into),
            bridge_account: self.bridge_account.map(Into::into),
            chat: self.chat.into(),
        }
    }
}

pub fn member(app: &App, chat: &Chat) -> Member {
    Identity::of(app, chat).to_member()
}

/// A linked chat: its origin, its account and its id.
type Linked<'a> = (&'a str, &'a str, &'a str);

fn linked_key(chat: &Chat) -> Option<Linked<'_>> {
    Some((
        chat.backend_origin.as_deref()?,
        chat.backend_account.as_deref()?,
        &chat.id,
    ))
}

/// Build once per navigation/draw pass. No per-group full-chat scans.
struct IdentityIndex<'a> {
    app: &'a App,
    /// Each linked person's listed chats.
    people: Vec<Vec<Identity<'a>>>,
    /// The place in `people` of every linked chat.
    linked: HashMap<Linked<'a>, usize>,
}
impl<'a> IdentityIndex<'a> {
    fn new(app: &'a App) -> Self {
        #[cfg(test)]
        super::tally::add("people indexed");
        let mut index = Self {
            app,
            people: Vec::new(),
            linked: HashMap::new(),
        };
        let people = &app.settings.beeper.people;
        if people.is_empty() {
            return index;
        }
        let available: HashMap<_, _> = app
            .chats
            .iter()
            .filter(|chat| !chat.locked)
            .filter_map(|chat| Some((linked_key(chat)?, Identity::of(app, chat))))
            .collect();
        for (place, person) in people.iter().enumerate() {
            let keys = person
                .members
                .iter()
                .map(|id| (id.origin.as_str(), id.account.as_str(), id.chat.as_str()));
            index.people.push(
                keys.clone()
                    .filter_map(|key| available.get(&key).copied())
                    .collect(),
            );
            for key in keys {
                // Existing lookup chose the first person containing an identity.
                index.linked.entry(key).or_insert(place);
            }
        }
        index
    }
    /// The chats of the linked person `chat` belongs to.
    fn linked(&self, chat: &Chat) -> Option<&[Identity<'a>]> {
        if chat.locked {
            return None;
        }
        let place = self.linked.get(&linked_key(chat)?)?;
        Some(&self.people[*place])
    }
    fn identities(&self, chat: &Chat) -> Vec<Member> {
        match self.linked(chat) {
            Some(members) => members.iter().map(|key| key.to_member()).collect(),
            None => vec![member(self.app, chat)],
        }
    }
}
fn identities(app: &App, chat: &Chat) -> Vec<Member> {
    IdentityIndex::new(app).identities(chat)
}
/// Who each listed chat is. Only a chat dropped on a heading asks for this.
fn listed_identities(app: &App, chats: &[ChatId]) -> Vec<Vec<Member>> {
    let index = IdentityIndex::new(app);
    chats
        .iter()
        .map(|id| {
            app.chat(id)
                .map(|chat| index.identities(chat))
                .unwrap_or_default()
        })
        .collect()
}
/// Shared ordered membership plan: the rows of each saved group. A chat goes
/// to the first group that holds any of its identities.
fn membership_rows<'a>(app: &App, chats: impl Iterator<Item = &'a Chat>) -> Vec<Vec<usize>> {
    let groups = &app.settings.flat_groups.items;
    let mut rows = vec![Vec::new(); groups.len()];
    if groups.is_empty() {
        return rows;
    }
    let mut homes = HashMap::new();
    for (place, group) in groups.iter().enumerate() {
        for key in &group.members {
            homes.entry(Identity::saved(key)).or_insert(place);
        }
    }
    let index = IdentityIndex::new(app);
    for (row, chat) in chats.enumerate() {
        let own = Identity::of(app, chat);
        let keys = index
            .linked(chat)
            .unwrap_or_else(|| std::slice::from_ref(&own));
        if let Some(place) = keys.iter().filter_map(|key| homes.get(key)).min() {
            rows[*place].push(row);
        }
    }
    rows
}

fn belongs(group: &crate::flat_groups::Group, keys: &[Member]) -> bool {
    keys.iter().any(|key| group.members.contains(key))
}

/// What the row under a filtered Recent section offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expander {
    /// The section shows only its unread and just-opened rows; open it to
    /// every member.
    ShowAll,
    /// The section was opened to every member; fold it back to unread rows.
    UnreadOnly,
}

/// One section of the grouped list in display order: its member rows, the
/// rows on screen now, and the expander under them if any. Row numbers are
/// indexes into the rows the plan was built from.
struct Section {
    /// The group's id; `None` for Other.
    id: Option<u64>,
    name: String,
    /// Every member row, in list order.
    all: Vec<usize>,
    /// The unread ones among them, for the heading.
    unread: usize,
    /// The rows drawn and walked by the keyboard right now.
    shown: Vec<usize>,
    /// `shown` holds the unread subset: just-opened rows in it stay dimmed.
    filtering: bool,
    expander: Option<Expander>,
}

/// Recent's unread filter for one section: quiet sections list every chat;
/// a section with something unread - or just opened from it - lists only
/// those rows, Other included. The unread test is the folded heading's:
/// counted or marked, and never a muted chat.
fn recent_filtered(app: &App, rows: &[ListedChat], indices: &[usize]) -> Vec<usize> {
    let now = crate::util::now();
    indices
        .iter()
        .copied()
        .filter(|index| {
            let row = &rows[*index];
            counts_unread(row, now) || app.unread_kept_contains(&row.chat.id)
        })
        .collect()
}

/// Sections in display order. Other modes keep the saved drag order; Recent
/// sorts sections by their freshest chat - a new message lifts its section
/// to the top - and keeps Other last.
fn plan_sections(app: &App, rows: &[ListedChat]) -> Vec<Section> {
    let recent = app.list_mode == crate::model::ListMode::Recent;
    let section = |id: Option<u64>, name: String, all: Vec<usize>| {
        let filtered = if recent {
            recent_filtered(app, rows, &all)
        } else {
            Vec::new()
        };
        let active = !filtered.is_empty();
        let expanded = app.flat_group_ui.show_all.contains(&id);
        let (shown, filtering, expander) = if !active {
            (all.clone(), false, None)
        } else if expanded {
            (all.clone(), false, Some(Expander::UnreadOnly))
        } else {
            let expander = (filtered.len() < all.len()).then_some(Expander::ShowAll);
            (filtered, true, expander)
        };
        Section {
            id,
            name,
            unread: unread_count(all.iter().map(|index| &rows[*index])),
            all,
            shown,
            filtering,
            expander,
        }
    };
    let mut sections: Vec<Section> = app
        .settings
        .flat_groups
        .items
        .iter()
        .zip(membership_rows(app, rows.iter().map(|row| row.chat)))
        .map(|(group, all)| section(Some(group.id), group.name.clone(), all))
        .collect();
    let grouped: HashSet<usize> = sections
        .iter()
        .flat_map(|section| section.all.iter().copied())
        .collect();
    let other: Vec<usize> = (0..rows.len())
        .filter(|index| !grouped.contains(index))
        .collect();
    if recent {
        // Stable: a tie keeps the saved order. Empty sections sink.
        sections.sort_by_key(|section| {
            std::cmp::Reverse(
                section
                    .all
                    .iter()
                    .map(|index| rows[*index].last_activity)
                    .max()
                    .unwrap_or(i64::MIN),
            )
        });
    }
    sections.push(section(
        None,
        crate::i18n::gettext(app.locale, "Other").into_owned(),
        other,
    ));
    sections
}
fn draw_row(app: &mut App, ui: &mut egui::Ui, chat: &Chat, dim_kept: bool) {
    #[cfg(any(test, feature = "demo"))]
    {
        app.flat_group_ui.built_rows += 1;
    }
    // A chat opened from a filtered section stays dimmed until the view
    // changes (Action::KeepUnread); it is no longer unread itself.
    if dim_kept && !chat.looks_unread() && app.unread_kept_contains(&chat.id) {
        ui.multiply_opacity(0.55);
    }
    let response = super::chats::row(app, ui, chat);
    ui.ctx().data_mut(|data| {
        data.insert_temp(super::chats::chat_row_id(&chat.id), response.rect);
        data.insert_temp(
            super::chats::chat_row_id(&chat.id).with("widget"),
            response.id,
        );
    });
    if app.scroll_chat_into_view.as_ref() == Some(&chat.id) && ui.is_enabled() {
        response.scroll_to_me(Some(egui::Align::Center));
        app.scroll_chat_into_view = None;
    }
    if response.clicked() && !app.show_archived {
        // A keep from a quiet section would filter it to just this row:
        // send only where the list is filtered - a Recent section showing
        // its unread rows, or the modes that list unread chats throughout.
        if dim_kept
            || app.list_mode != crate::model::ListMode::Recent
            || app.chat_filter == crate::model::ChatFilter::Unread
        {
            app.actions.push(Action::KeepUnread(chat.id.clone()));
        }
    }
}

/// The name of the group a chat lives in, for the tag a flat list shows: the
/// first group holding any of its linked identities, as the sections choose.
pub fn home_name(app: &App, chat: &Chat) -> Option<String> {
    let linked = app
        .settings
        .beeper
        .people
        .iter()
        .any(|person| person.members.iter().any(|m| m.matches(chat)));
    let keys = if linked {
        identities(app, chat)
    } else {
        vec![member(app, chat)]
    };
    app.settings
        .flat_groups
        .items
        .iter()
        .find(|group| belongs(group, &keys))
        .map(|group| group.name.clone())
}

pub fn assign(app: &mut App, chat: &Chat) {
    let target = member(app, chat);
    let targets = identities(app, chat);
    let selected = app
        .settings
        .flat_groups
        .items
        .iter()
        .filter(|g| belongs(g, &targets))
        .map(|g| g.id)
        .collect();
    app.flat_group_ui.assigning = Some((target, selected));
}

/// Puts a chat (with every linked alias) in one group, or in Other for
/// `None`, and queues the settings save.
fn set_home(app: &mut App, chat: &Chat, home: Option<u64>) {
    let target = member(app, chat);
    let targets = identities(app, chat);
    let selected: Vec<u64> = home.into_iter().collect();
    app.settings
        .flat_groups
        .assign_linked(&target, &targets, &selected);
    app.actions.push(Action::SettingsChanged);
}

/// Dropping a chat on the Other heading takes it, and its aliases, out of
/// its group.
fn drop_on_other(groups: &mut crate::flat_groups::Groups, target: &Member, sources: &[Member]) {
    groups.assign_linked(target, sources, &[]);
}

/// The name of the chat's home group, or "Other" when it has none.
pub fn section_name(app: &App, chat: &Chat) -> String {
    let targets = identities(app, chat);
    app.settings
        .flat_groups
        .items
        .iter()
        .find(|group| belongs(group, &targets))
        .map(|group| group.name.clone())
        .unwrap_or_else(|| crate::i18n::gettext(app.locale, "Other").into_owned())
}

/// "Section: Work" for the chat's home group, "Section: Other" when it has none.
/// One label for the header chip and the pinned open-chat row (S2, S5).
pub fn section_chip_label(app: &App, chat: &Chat) -> String {
    let name = section_name(app, chat);
    crate::i18n::gettext(app.locale, "Section: {name}").replace("{name}", &name)
}

/// The chat menu's "Assign section" submenu: every group at once, one click to
/// pick (it opens on hover). A chat has one home group, so this replaces the
/// current one; "Other" removes it. Same effect as the assign window.
pub fn assign_menu(app: &mut App, ui: &mut egui::Ui, chat: &Chat) {
    let label = crate::i18n::gettext(app.locale, "Assign section");
    assign_menu_labeled(app, ui, chat, &label);
}

/// The section picker with a caller-chosen button label, so the context menu
/// and the pinned open-chat row share one menu builder.
pub fn assign_menu_labeled(app: &mut App, ui: &mut egui::Ui, chat: &Chat, label: &str) {
    assign_menu_button(app, ui, chat, egui::Button::new(label));
}

/// The same menu behind a caller-built button, so Contact info can draw it
/// as a full-width row. Inside a menu it becomes a submenu that opens on
/// hover, with the submenu arrow added after the button's text.
pub fn assign_menu_button(app: &mut App, ui: &mut egui::Ui, chat: &Chat, button: egui::Button<'_>) {
    let locale = app.locale;
    // Worked out only while the menu is open: the button itself needs none
    // of it, and one is on screen in every frame.
    let content = |ui: &mut egui::Ui| {
        let targets = identities(app, chat);
        let current = app
            .settings
            .flat_groups
            .items
            .iter()
            .find(|group| belongs(group, &targets))
            .map(|group| group.id);
        let groups: Vec<(u64, String)> = app
            .settings
            .flat_groups
            .items
            .iter()
            .map(|group| (group.id, group.name.clone()))
            .collect();
        let mut choice: Option<Option<u64>> = None;
        for (id, name) in &groups {
            if ui.selectable_label(current == Some(*id), name).clicked() {
                choice = Some(Some(*id));
            }
        }
        if groups.is_empty() {
            ui.label(crate::i18n::gettext(locale, "Create a section first."));
        } else {
            ui.separator();
        }
        if ui
            .selectable_label(current.is_none(), crate::i18n::gettext(locale, "Other"))
            .clicked()
        {
            choice = Some(None);
        }
        ui.separator();
        if ui
            .button(crate::i18n::gettext(locale, "Choose in a window…"))
            .clicked()
        {
            assign(app, chat);
            ui.close();
        }
        if let Some(choice) = choice {
            set_home(app, chat, choice);
            ui.close();
        }
    };
    // Inside a menu (the chat list's and the chat header's), the button is
    // a submenu row like "Move to…": it carries the arrow and opens on
    // hover. A top-level menu button there opened nothing useful.
    if egui::containers::menu::is_in_menu(ui) {
        let arrow = egui::containers::menu::SubMenuButton::RIGHT_ARROW;
        egui::containers::menu::SubMenuButton::from_button(button.right_text(arrow))
            .ui(ui, content);
    } else {
        egui::containers::menu::MenuButton::from_button(button).ui(ui, content);
    }
}

/// Keyboard order follows group order, then Ungrouped, deduplicating aliases.
/// Headers are static and never change the navigation order.
pub fn navigation_chats(app: &App) -> Vec<&Chat> {
    let chats = app.visible_chats();
    if app.list_is_flat()
        || app.show_archived
        || app.show_starred
        || app.locked_folder_open()
        || app.secret_code_matched()
        || !app.search.trim().is_empty()
    {
        return chats;
    }
    // The order list() draws: sections by freshest chat in Recent, and only
    // the rows each section actually shows. Plan on the same rows list()
    // draws - a linked person is her freshest, summed preview.
    let rows: Vec<ListedChat> = chats.iter().map(|chat| app.listed_chat(chat)).collect();
    let sections = plan_sections(app, &rows);
    let mut ordered = Vec::with_capacity(chats.len());
    let mut seen = HashSet::new();
    // A folded group's rows are not on screen, so the keyboard skips them.
    for section in &sections {
        if app.flat_group_ui.collapsed.contains(&section.id) {
            continue;
        }
        for index in &section.shown {
            if seen.insert(&chats[*index].id) {
                ordered.push(chats[*index]);
            }
        }
    }
    ordered
}

/// Reserve all alias geometry, but build only rows intersecting the viewport.
/// This is one scroll area, not one nested scroll area per group.
fn visible_range(
    top: f32,
    row_height: f32,
    count: usize,
    clip: egui::Rect,
) -> std::ops::Range<usize> {
    let first = ((clip.top() - top) / row_height).floor().max(0.0) as usize;
    let end = ((clip.bottom() - top) / row_height).ceil().max(0.0) as usize;
    first.min(count)..end.min(count).max(first.min(count))
}
/// Takes the room of `count` rows of `height`, scrolls to the row `reveal`
/// names, and draws the rows in view.
pub(super) fn rows_in_view(
    ui: &mut egui::Ui,
    height: f32,
    count: usize,
    salt: impl std::hash::Hash + std::fmt::Debug,
    reveal: Option<(usize, Option<egui::Align>)>,
    mut row: impl FnMut(&mut egui::Ui, usize),
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height * count as f32),
        egui::Sense::hover(),
    );
    if let Some((index, align)) = reveal {
        let row = egui::Rect::from_min_size(
            rect.min + egui::vec2(0.0, index as f32 * height),
            egui::vec2(rect.width(), height),
        );
        ui.scroll_to_rect(row, align);
    }
    // Outside the main chat cycle egui walks ordinary row widgets. Keep
    // their geometry while a row holds focus so Tab can reach the next row.
    let range = visible_range(
        rect.top(),
        height,
        count,
        ui.clip_rect().expand2(egui::vec2(0.0, height * 3.0)),
    );
    if range.is_empty() {
        return;
    }
    let visible = egui::Rect::from_min_max(
        rect.min + egui::vec2(0.0, range.start as f32 * height),
        egui::pos2(rect.right().min(ui.clip_rect().right()), rect.bottom()),
    );
    ui.scope_builder(
        egui::UiBuilder::new().id_salt(salt).max_rect(visible),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in range {
                row(ui, index);
            }
        },
    );
}

fn virtual_aliases(
    app: &mut App,
    ui: &mut egui::Ui,
    chats: &[&ChatId],
    salt: (&str, u64),
    dim_kept: bool,
) {
    let height = super::chats::chat_row_height(app.settings.beeper.compact_list);
    let reveal = app
        .scroll_chat_into_view
        .as_ref()
        .filter(|_| ui.is_enabled())
        .and_then(|target| chats.iter().position(|id| *id == target));
    if reveal.is_some() {
        app.scroll_chat_into_view = None;
    }
    let reveal = reveal.map(|index| (index, Some(egui::Align::Center)));
    rows_in_view(ui, height, chats.len(), salt, reveal, |ui, index| {
        let id = chats[index];
        if let Some(chat) = app.chat(id).map(|chat| app.beeper_person_preview(chat)) {
            ui.push_id(id, |ui| draw_row(app, ui, &chat, dim_kept));
        }
    });
}

/// Height of a section's Show-all row.
const EXPANDER_H: f32 = 28.0;

/// The row under a filtered Recent section: open it to every member, or
/// fold it back to the unread rows.
fn expander_row(app: &mut App, ui: &mut egui::Ui, section: &Section) {
    let label = match section.expander {
        Some(Expander::ShowAll) => {
            crate::i18n::gettext(app.locale, "Show all {count} in {section}")
                .replace("{count}", &section.all.len().to_string())
                .replace("{section}", &section.name)
        }
        Some(Expander::UnreadOnly) => {
            crate::i18n::gettext(app.locale, "Show unread only in {section}")
                .replace("{section}", &section.name)
        }
        None => return,
    };
    let palette = app.palette;
    // Stay inside the clip so a focused row is fully visible.
    let width = ui
        .available_width()
        .min(ui.clip_rect().right() - ui.next_widget_position().x);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, EXPANDER_H), egui::Sense::click());
    crate::theme::reveal_focus(&response);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label.clone())
    });
    let card = if response.hovered() {
        palette.surface_hover
    } else {
        palette.panel
    };
    super::widgets::row_focus(ui, &palette, response.id, rect, card);
    if response.hovered() {
        super::widgets::row_highlight(ui, &palette, rect, palette.surface_hover);
    }
    // A chevron matching the section headings: right to open, down to fold.
    let center = egui::pos2(rect.left() + 30.0, rect.center().y);
    let points = match section.expander {
        Some(Expander::ShowAll) => vec![
            center + egui::vec2(-2.0, -4.0),
            center + egui::vec2(3.0, 0.0),
            center + egui::vec2(-2.0, 4.0),
        ],
        _ => vec![
            center + egui::vec2(-4.0, -2.0),
            center + egui::vec2(4.0, -2.0),
            center + egui::vec2(0.0, 3.0),
        ],
    };
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        palette.dim,
        egui::Stroke::NONE,
    ));
    ui.painter().text(
        egui::pos2(rect.left() + 44.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &label,
        crate::theme::regular(12.0),
        palette.dim,
    );
    if response.clicked() {
        match section.expander {
            Some(Expander::ShowAll) => {
                app.flat_group_ui.show_all.insert(section.id);
            }
            Some(Expander::UnreadOnly) => {
                app.flat_group_ui.show_all.remove(&section.id);
            }
            None => {}
        }
    }
}

/// What a dragged group heading carries, so dropping it on another heading
/// reorders the groups. Chats dragged onto a heading carry a `Member` instead.
struct GroupDrag(u64);

/// A 16-point divider with a fold chevron. It accepts a drop and a click:
/// a click folds or unfolds the section. A folded heading carries the number
/// of unread chats hidden under it.
fn section_header(
    ui: &mut egui::Ui,
    name: &str,
    palette: &crate::theme::Palette,
    collapsed: bool,
    unread: usize,
    draggable: bool,
) -> egui::Response {
    let sense = if draggable {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    // Stay inside the clip so a focused heading is fully visible.
    let width = ui
        .available_width()
        .min(ui.clip_rect().right() - ui.next_widget_position().x);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 16.0), sense);
    // Tab can land on a heading now; keep it scrolled into view.
    crate::theme::reveal_focus(&response);
    #[cfg(test)]
    {
        let key = egui::Id::new(("group-heading-rect", name.to_owned()));
        ui.ctx().data_mut(|data| data.insert_temp(key, rect));
    }
    let painter = ui.painter();
    let text = if collapsed && unread > 0 {
        format!("{name}  {unread}")
    } else {
        name.to_owned()
    };
    let color = if collapsed && unread > 0 {
        palette.accent
    } else {
        palette.secondary
    };
    let label = painter.layout_no_wrap(text, crate::theme::regular(11.0), color);
    let at = egui::pos2(rect.left() + 28.0, rect.center().y - label.size().y * 0.5);
    let gap = egui::Rect::from_min_size(
        egui::pos2(at.x - 6.0, rect.top()),
        egui::vec2(label.size().x + 12.0, rect.height()),
    );
    // Chevron: points right when folded, down when open.
    let center = egui::pos2(rect.left() + 14.0, rect.center().y);
    let points = if collapsed {
        vec![
            center + egui::vec2(-2.0, -4.0),
            center + egui::vec2(3.0, 0.0),
            center + egui::vec2(-2.0, 4.0),
        ]
    } else {
        vec![
            center + egui::vec2(-4.0, -2.0),
            center + egui::vec2(4.0, -2.0),
            center + egui::vec2(0.0, 3.0),
        ]
    };
    painter.add(egui::Shape::convex_polygon(
        points,
        palette.secondary,
        egui::Stroke::NONE,
    ));
    let stroke = egui::Stroke::new(1.0, palette.dim);
    if gap.left() > rect.left() + 20.0 {
        painter.line_segment(
            [
                egui::pos2(rect.left() + 20.0, rect.center().y),
                egui::pos2(gap.left(), rect.center().y),
            ],
            stroke,
        );
    }
    if gap.right() < rect.right() {
        painter.line_segment(
            [
                egui::pos2(gap.right(), rect.center().y),
                rect.right_center(),
            ],
            stroke,
        );
    }
    painter.galley(at, label, color);
    response
}

/// The heading a jump lands on: the next or previous visible section from
/// the current one, wrapping at both ends. With no current position, or one
/// no longer on screen, forward starts at the first section and backward at
/// the last.
fn jump_target(
    jumped: Option<Option<u64>>,
    visible: &[Option<u64>],
    forward: bool,
) -> Option<Option<u64>> {
    if visible.is_empty() {
        return None;
    }
    let pos = jumped.and_then(|current| visible.iter().position(|id| *id == current));
    let next = match (pos, forward) {
        (Some(pos), true) => (pos + 1) % visible.len(),
        (Some(pos), false) => (pos + visible.len() - 1) % visible.len(),
        (None, true) => 0,
        (None, false) => visible.len() - 1,
    };
    Some(visible[next])
}

/// The unread test of a heading: the same one Needs me uses, so a muted chat
/// does not count.
fn counts_unread(row: &ListedChat, now: i64) -> bool {
    row.unread && !row.chat.muted(now)
}
fn unread_count<'a>(rows: impl Iterator<Item = &'a ListedChat<'a>>) -> usize {
    let now = crate::util::now();
    rows.filter(|row| counts_unread(row, now)).count()
}

/// A fold-everything request queued for the list pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// Collapse every heading.
    Collapse,
    /// Expand every heading.
    Expand,
    /// Collapse all, or expand all when everything is folded already.
    Toggle,
}

/// The headings on screen: the jump cycles these, and the fold toggle
/// judges its direction by them. Empty headings stay out, as the view hides
/// them outside Recent, Other included unless a dragged chat needs it.
fn visible_headings(app: &App, sections: &[Section], other_hidden: bool) -> Vec<Option<u64>> {
    sections
        .iter()
        .filter(|section| match section.id {
            Some(_) => !header_hidden(app, section.all.is_empty()),
            None => !other_hidden,
        })
        .map(|section| section.id)
        .collect()
}

/// The toggle's direction: collapse everything, unless every heading is
/// folded already — then expand.
fn toggle_target(
    collapsed: &HashSet<Option<u64>>,
    mut ids: impl Iterator<Item = Option<u64>>,
) -> bool {
    !ids.all(|id| collapsed.contains(&id))
}

/// Other's heading follows the empty-heading rule, except while a chat is
/// being dragged: then it stays as the drop target that ungroups.
fn other_header_hidden(app: &App, empty: bool, dragging_chat: bool) -> bool {
    header_hidden(app, empty) && !dragging_chat
}

/// Folds every section shut, or unfolds them all.
fn fold_all(app: &mut App, groups: &[crate::flat_groups::Group], fold: bool) {
    app.flat_group_ui.collapsed.clear();
    if fold {
        app.flat_group_ui
            .collapsed
            .extend(groups.iter().map(|group| Some(group.id)));
        app.flat_group_ui.collapsed.insert(None);
    }
}

/// The heading menu's fold-everything entries. Shift-click on a chevron does
/// the same as the entry that applies.
fn fold_menu(app: &mut App, ui: &mut egui::Ui, groups: &[crate::flat_groups::Group]) {
    if ui
        .button(crate::i18n::gettext(app.locale, "Collapse all sections"))
        .clicked()
    {
        fold_all(app, groups, true);
        ui.close();
    }
    if ui
        .button(crate::i18n::gettext(app.locale, "Expand all sections"))
        .clicked()
    {
        fold_all(app, groups, false);
        ui.close();
    }
}

/// Whether an empty section's heading is dropped: only Recent keeps the
/// empty ones, since they are drop targets for assigning chats.
fn header_hidden(app: &App, empty: bool) -> bool {
    empty && app.list_mode != crate::model::ListMode::Recent
}

/// Local group creation belongs beside the group heading, not after the rows.
/// It stays available in either grouped or flat layout, including an empty list.
pub fn controls(app: &mut App, ui: &mut egui::Ui) {
    use super::focus::{Stop, TabStop};
    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        let label = crate::i18n::gettext(app.locale, "Group by section");
        let tooltip = format!(
            "{} ({})",
            label,
            super::keys::hint("list-layout").unwrap_or_default()
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let response = ui
                .push_id("new-local-group", |ui| {
                    crate::theme::icon_button(
                        ui,
                        crate::theme::Icon::Plus,
                        18.0,
                        app.palette.secondary,
                        app.palette.text,
                        &crate::i18n::gettext(app.locale, "New section"),
                    )
                })
                .inner
                .tab_stop(Stop::NewLocalGroup);
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("new-local-group-rect"), response.rect));
            if response.clicked() {
                app.flat_group_ui.name.clear();
                app.flat_group_ui.focus_name = true;
            }
            egui::Popup::menu(&response)
                .width(220.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    // TextEdit may consume Escape; capture it before the field.
                    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.label(crate::i18n::gettext(app.locale, "New section"));
                    let name = ui.add(
                        egui::TextEdit::singleline(&mut app.flat_group_ui.name)
                            .id(egui::Id::new("new-local-group-name"))
                            .hint_text(crate::i18n::gettext(app.locale, "Section name"))
                            .char_limit(80)
                            .desired_width(200.0),
                    );
                    if app.flat_group_ui.focus_name && ui.is_visible() {
                        name.request_focus();
                        app.flat_group_ui.focus_name = false;
                    }
                    let enter = name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let mut create = false;
                    ui.horizontal(|ui| {
                        let button = ui.add_enabled(
                            !app.flat_group_ui.name.trim().is_empty(),
                            egui::Button::new(crate::i18n::gettext(app.locale, "Create")),
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("create-local-group-rect"), button.rect)
                        });
                        create = button.clicked() || enter;
                        if ui
                            .button(crate::i18n::gettext(app.locale, "Cancel"))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                    if escaped {
                        app.flat_group_ui.name.clear();
                        ui.close();
                    }
                    if !escaped
                        && create
                        && app
                            .settings
                            .flat_groups
                            .create(&app.flat_group_ui.name)
                            .is_some()
                    {
                        app.flat_group_ui.name.clear();
                        app.actions.push(Action::SettingsChanged);
                        ui.close();
                    }
                });
            let mut grouped = !app.list_is_flat();
            let response = super::widgets::switch(ui, &app.palette, &mut grouped)
                .tab_stop(Stop::ListLayout)
                .on_hover_text(&tooltip);
            crate::theme::reveal_focus(&response);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    ui.is_enabled(),
                    grouped,
                    &label,
                )
            });
            if response.changed() {
                app.actions.push(crate::model::Action::ToggleListLayout);
            }
            // The open chat, when it has scrolled out of sight, is one click
            // away: the list reveals it and unfolds its section.
            if let Some(open) = app.open_chat.clone() {
                let show = crate::i18n::gettext(app.locale, "Show the open chat in the list");
                if crate::theme::icon_button(
                    ui,
                    crate::theme::Icon::MapPin,
                    18.0,
                    app.palette.secondary,
                    app.palette.text,
                    &show,
                )
                .clicked()
                {
                    app.scroll_chat_into_view = Some(open);
                }
            }
            // Reserve both controls before sizing the label. A longer translation
            // truncates on one line rather than pushing + outside the sidebar.
            let label_response = ui
                .allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(label.as_ref())
                                .truncate()
                                .sense(egui::Sense::click()),
                        )
                    },
                )
                .inner
                .on_hover_text(&tooltip);
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("list-layout-label"), label_response.rect)
            });
            if label_response.clicked() {
                app.actions.push(crate::model::Action::ToggleListLayout);
            }
        });
    });
}

/// The listed chats and the sections they fall in.
fn plan(app: &App) -> (Vec<ChatId>, Vec<Section>) {
    let rows = app.listed_chats();
    let sections = plan_sections(app, &rows);
    (
        rows.iter().map(|row| row.chat.id.clone()).collect(),
        sections,
    )
}

pub fn list(app: &mut App, ui: &mut egui::Ui, to_top: bool) {
    #[cfg(any(test, feature = "demo"))]
    {
        app.flat_group_ui.built_rows = 0;
    }
    // Only the ids: a chat is copied when its row is on screen.
    let (chats, mut sections) = plan(app);
    // Membership plan owns row indexes; do not clone every saved Member just
    // to retain group heading metadata while widgets mutate App.
    let groups: Vec<_> = app
        .settings
        .flat_groups
        .items
        .iter()
        .map(|group| crate::flat_groups::Group {
            id: group.id,
            name: group.name.clone(),
            members: Vec::new(),
        })
        .collect();
    let recent = app.list_mode == crate::model::ListMode::Recent;
    let mut changed = false;
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("chat-list")
        .auto_shrink([false, false]);
    let row_height = super::chats::chat_row_height(app.settings.beeper.compact_list);
    if to_top && super::chats::near_top(ui, "chat-list", row_height) {
        area = area.vertical_scroll_offset(0.0);
    }
    // Revealing a chat unfolds the section holding it, and lifts a Recent
    // section's unread filter when the chat sits outside the filtered rows.
    if ui.is_enabled()
        && let Some(target) = app.scroll_chat_into_view.clone()
        && let Some(index) = chats.iter().position(|id| *id == target)
        && let Some(pos) = sections
            .iter()
            .position(|section| section.all.contains(&index))
    {
        let id = sections[pos].id;
        let mut recalc = app.flat_group_ui.collapsed.remove(&id);
        if sections[pos].expander == Some(Expander::ShowAll)
            && !sections[pos].shown.contains(&index)
        {
            recalc |= app.flat_group_ui.show_all.insert(id);
        }
        if recalc {
            sections = plan(app).1;
        }
    }
    let other_empty = sections.last().is_none_or(|section| section.all.is_empty());
    // While a chat is being dragged, Other stays on screen as a drop target
    // even when it holds nothing, so the chat can always be ungrouped.
    let dragging_chat = egui::DragAndDrop::has_payload_of_type::<Member>(ui.ctx());
    let other_hidden = other_header_hidden(app, other_empty, dragging_chat);
    // Option+Tab queues a group jump; the section order lives here. Landing
    // unfolds the group: the jump exists to look at a group, so arriving
    // folded would show nothing new. The fold toggle below judges its
    // direction by the same on-screen headings.
    let visible = visible_headings(app, &sections, other_hidden);
    if ui.is_enabled()
        && let Some(forward) = app.flat_group_ui.jump.take()
        && let Some(target) = jump_target(app.flat_group_ui.jumped, &visible, forward)
    {
        app.flat_group_ui.jumped = Some(target);
        app.flat_group_ui.collapsed.remove(&target);
        app.flat_group_ui.jump_pending = Some(target);
    }
    // The View menu's fold entries and the toggle chord queue here, where
    // the sections and their folded state live.
    if ui.is_enabled()
        && let Some(fold) = app.flat_group_ui.fold.take()
    {
        let fold = match fold {
            Fold::Collapse => true,
            Fold::Expand => false,
            Fold::Toggle => toggle_target(&app.flat_group_ui.collapsed, visible.iter().copied()),
        };
        fold_all(app, &groups, fold);
    }
    if ui.is_enabled()
        && let Some(target) = app.scroll_chat_into_view.as_ref()
    {
        let mut top = 0.0;
        let mut target_top = None;
        for section in &sections {
            let hidden = match section.id {
                Some(_) => header_hidden(app, section.all.is_empty()),
                None => other_hidden,
            };
            if hidden {
                continue;
            }
            top += 16.0;
            if app.flat_group_ui.collapsed.contains(&section.id) {
                continue;
            }
            for index in &section.shown {
                if &chats[*index] == target {
                    target_top = Some(top);
                }
                top += row_height;
            }
            if section.expander.is_some() {
                top += EXPANDER_H;
            }
        }
        if let Some(top) = target_top {
            let id = ui.make_persistent_id(egui::IdSalt::new("chat-list"));
            let current = egui::scroll_area::State::load(ui.ctx(), id)
                .unwrap_or_default()
                .offset
                .y;
            area = area.vertical_scroll_offset(super::chats::reveal_bounds(
                current,
                ui.available_height(),
                top,
                top + row_height,
            ));
            app.scroll_chat_into_view = None;
        }
    }
    let copy = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(super::chats::slide_copy_id()))
        .is_some();
    if copy
        && let Some(offset) = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(super::chats::shared_offset_id()))
    {
        area = area.vertical_scroll_offset(offset);
    }
    let carried = if ui.is_enabled() {
        app.scroll_route.take(crate::app::ScrollPane::Chats)
    } else {
        0.0
    };
    let output = area.show(ui, |ui| {
        if carried != 0.0 {
            ui.scroll_with_delta_animation(
                egui::vec2(0.0, carried),
                egui::style::ScrollAnimation::none(),
            );
        }
        // The plan always ends with Other; every earlier section is a group.
        let (other, sections) = sections.split_last().expect("Other is always planned");
        for section in sections {
            if header_hidden(app, section.all.is_empty()) {
                continue;
            }
            let id = section.id.expect("sections before Other are groups");
            let heading = section.name.as_str();
            let folded = app.flat_group_ui.collapsed.contains(&Some(id));
            // Recent's sections order themselves by activity: drag-reordering
            // headings stays for the modes that keep the saved order.
            let response =
                section_header(ui, heading, &app.palette, folded, section.unread, !recent);
            if app.flat_group_ui.jump_pending == Some(Some(id)) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
                response.request_focus();
                app.flat_group_ui.jump_pending = None;
            }
            if !recent {
                response.dnd_set_drag_payload(GroupDrag(id));
                if let Some(moving) = response.dnd_hover_payload::<GroupDrag>()
                    && moving.0 != id
                {
                    let items = &app.settings.flat_groups.items;
                    let moving_from = items.iter().position(|g| g.id == moving.0);
                    let here = items.iter().position(|g| g.id == id);
                    let y = if moving_from < here {
                        response.rect.bottom()
                    } else {
                        response.rect.top()
                    };
                    ui.painter().hline(
                        response.rect.x_range(),
                        y,
                        egui::Stroke::new(2.0, app.palette.accent),
                    );
                }
                if let Some(moving) = response.dnd_release_payload::<GroupDrag>()
                    && app.settings.flat_groups.move_to(moving.0, id)
                {
                    changed = true;
                }
            }
            if response.clicked() {
                if ui.input(|input| input.modifiers.shift) {
                    fold_all(app, &groups, !folded);
                } else if folded {
                    app.flat_group_ui.collapsed.remove(&Some(id));
                } else {
                    app.flat_group_ui.collapsed.insert(Some(id));
                }
            }
            if let Some(target) = response.dnd_release_payload::<Member>() {
                let keys = listed_identities(app, &chats);
                // A stale drag from another account must not mutate the current view.
                if keys.iter().any(|row| row.contains(target.as_ref()))
                    && !section
                        .all
                        .iter()
                        .any(|index| keys[*index].contains(target.as_ref()))
                {
                    let sources = keys
                        .iter()
                        .find(|row| row.contains(target.as_ref()))
                        .cloned()
                        .unwrap_or_default();
                    app.settings
                        .flat_groups
                        .assign_linked(target.as_ref(), &sources, &[id]);
                    changed = true;
                }
            }
            response.context_menu(|ui| {
                ui.label(crate::i18n::gettext(
                    app.locale,
                    "Deleting a section never deletes chats or messages.",
                ));
                if ui
                    .button(crate::i18n::gettext(app.locale, "Delete section"))
                    .clicked()
                {
                    app.settings.flat_groups.delete(id);
                    changed = true;
                    ui.close();
                }
                fold_menu(app, ui, &groups);
            });
            if !folded {
                let shown: Vec<&ChatId> =
                    section.shown.iter().map(|index| &chats[*index]).collect();
                ui.push_id(("flat-group", id), |ui| {
                    virtual_aliases(app, ui, &shown, ("flat-group", id), section.filtering);
                });
                if section.expander.is_some() {
                    expander_row(app, ui, section);
                }
            }
        }
        if !other_hidden {
            let folded = app.flat_group_ui.collapsed.contains(&None);
            let response =
                section_header(ui, &other.name, &app.palette, folded, other.unread, false);
            if app.flat_group_ui.jump_pending == Some(None) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
                response.request_focus();
                app.flat_group_ui.jump_pending = None;
            }
            if response.clicked() {
                if ui.input(|input| input.modifiers.shift) {
                    fold_all(app, &groups, !folded);
                } else if folded {
                    app.flat_group_ui.collapsed.remove(&None);
                } else {
                    app.flat_group_ui.collapsed.insert(None);
                }
            }
            if let Some(target) = response.dnd_release_payload::<Member>() {
                // Dropping a chat on Other takes it out of its group.
                let keys = listed_identities(app, &chats);
                if let Some(sources) = keys.iter().find(|row| row.contains(target.as_ref())) {
                    drop_on_other(&mut app.settings.flat_groups, target.as_ref(), sources);
                    changed = true;
                }
            }
            response.context_menu(|ui| fold_menu(app, ui, &groups));
            if !folded {
                let shown: Vec<&ChatId> = other.shown.iter().map(|index| &chats[*index]).collect();
                virtual_aliases(app, ui, &shown, ("other", 0), other.filtering);
                if other.expander.is_some() {
                    expander_row(app, ui, other);
                }
            }
        }
    });
    if !copy {
        ui.ctx()
            .data_mut(|d| d.insert_temp(super::chats::shared_offset_id(), output.state.offset.y));
    }
    app.scroll_route
        .place(crate::app::ScrollPane::Chats, output.inner_rect);
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(super::chats::list_offset_id(), output.state.offset.y);
        d.insert_temp(super::chats::list_offset_id().with("id"), output.id);
    });
    if changed {
        app.actions.push(Action::SettingsChanged);
    }
}

pub fn dialogs(app: &mut App, ctx: &egui::Context) {
    let Some((target, mut selected)) = app.flat_group_ui.assigning.clone() else {
        return;
    };
    if !app.chats.iter().any(|chat| member(app, chat) == target) {
        app.flat_group_ui.assigning = None;
        return;
    }
    let mut close = false;
    let mut apply = false;
    egui::Modal::new(egui::Id::new("assign-flat-groups")).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.heading(crate::i18n::gettext(app.locale, "Assign section"));
        ui.label(crate::i18n::gettext(
            app.locale,
            "Choose one section. Chat history stays where it is.",
        ));
        let mut home = selected.first().copied();
        ui.radio_value(&mut home, None, crate::i18n::gettext(app.locale, "Other"));
        for group in &app.settings.flat_groups.items {
            ui.radio_value(&mut home, Some(group.id), &group.name);
        }
        selected = home.into_iter().collect();
        if app.settings.flat_groups.items.is_empty() {
            ui.label(crate::i18n::gettext(app.locale, "Create a section first."));
        }
        ui.horizontal(|ui| {
            apply = ui
                .button(crate::i18n::gettext(app.locale, "Apply"))
                .clicked();
            close = ui
                .button(crate::i18n::gettext(app.locale, "Cancel"))
                .clicked();
        });
    });
    if apply {
        let targets = app
            .chats
            .iter()
            .find(|chat| member(app, chat) == target)
            .map(|chat| identities(app, chat))
            .unwrap_or_default();
        app.settings
            .flat_groups
            .assign_linked(&target, &targets, &selected);
        app.actions.push(Action::SettingsChanged);
    }
    app.flat_group_ui.assigning = (!(close || apply)).then_some((target, selected));
}

#[cfg(test)]
mod tests {
    /// The strip under the list has a button that asks the list to show the
    /// open chat, unfolding its section: a chat scrolled out of sight is one
    /// click away.
    #[test]
    fn the_strip_has_a_button_that_shows_the_open_chat() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            crate::settings::Settings::default(),
        );
        crate::demo::populate(&mut app);
        let open = app.open_chat.clone().unwrap();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        app.attach(&ctx);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 640.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| controls(app, ui),
            );
            output.textures_delta.clear();
            output
        };
        let output = frame(&mut app, Vec::new());
        let scale = f64::from(ctx.pixels_per_point());
        let tree = output.platform_output.accesskit_update.unwrap();
        let pos = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Show the open chat in the list"))
            .map(|(_, node)| node.bounds().unwrap())
            .map(|bounds| {
                egui::pos2(
                    ((bounds.x0 + bounds.x1) / 2.0 / scale) as f32,
                    ((bounds.y0 + bounds.y1) / 2.0 / scale) as f32,
                )
            })
            .expect("the strip has a button for the open chat");
        app.scroll_chat_into_view = None;
        frame(&mut app, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &mut app,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert_eq!(
            app.scroll_chat_into_view.as_deref(),
            Some(open.as_str()),
            "clicking asks the list to show the open chat"
        );
    }

    use super::*;
    #[test]
    fn jump_target_wraps_and_starts_at_the_edges() {
        let visible = [Some(1), Some(2), None];
        assert_eq!(jump_target(None, &visible, true), Some(Some(1)));
        assert_eq!(jump_target(None, &visible, false), Some(None));
        assert_eq!(jump_target(Some(Some(1)), &visible, true), Some(Some(2)));
        assert_eq!(jump_target(Some(None), &visible, true), Some(Some(1)));
        assert_eq!(jump_target(Some(Some(1)), &visible, false), Some(None));
        assert_eq!(jump_target(Some(Some(9)), &visible, true), Some(Some(1)));
        assert_eq!(jump_target(None, &[], true), None);
    }
    #[test]
    fn divider_header_is_dense_and_folds_on_click() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let palette = crate::theme::Palette::dark();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let open = section_header(ui, "Work", &palette, false, 0, true);
            let folded = section_header(ui, "Work", &palette, true, 3, false);
            assert_eq!(open.rect.height(), 16.0);
            assert_eq!(folded.rect.height(), 16.0);
            assert_eq!(open.sense, egui::Sense::click_and_drag());
            assert_eq!(folded.sense, egui::Sense::click());
        });
        out.textures_delta.clear();
    }

    /// Dragging a heading onto another one reorders the groups and asks the
    /// app to save the settings; the pointer path covers the real gesture.
    #[test]
    fn dragging_a_heading_onto_another_reorders_groups_and_saves() {
        let (mut app, _root) =
            recent_app(vec![recent_chat("u1", 100, 1), recent_chat("u2", 90, 1)]);
        // Recent computes its section order, so headings drag in the modes
        // that keep the saved order; empty groups show only in Recent, so
        // the dragged headings hold a member each.
        app.list_mode = crate::model::ListMode::Unread;
        let a = app.settings.flat_groups.create("Alpha").unwrap();
        let b = app.settings.flat_groups.create("Beta").unwrap();
        let c = app.settings.flat_groups.create("Gamma").unwrap();
        app.settings.flat_groups.add(a, member(&app, &app.chats[0]));
        app.settings.flat_groups.add(c, member(&app, &app.chats[1]));
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| list(app, ui, false),
            );
            out.textures_delta.clear();
        };
        let center = |name: &str| {
            let key = egui::Id::new(("group-heading-rect", name.to_owned()));
            let rect = ctx.data(|data| data.get_temp::<egui::Rect>(key));
            rect.expect("heading was laid out").center()
        };
        frame(&mut app, Vec::new());
        frame(&mut app, Vec::new());
        let (from, to) = (center("Alpha"), center("Gamma"));
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![egui::Event::PointerMoved(from)]);
        frame(&mut app, vec![button(from, true)]);
        for step in 1..=4 {
            let pos = from + (to - from) * (step as f32 / 4.0);
            frame(&mut app, vec![egui::Event::PointerMoved(pos)]);
        }
        frame(&mut app, vec![button(to, false)]);
        frame(&mut app, Vec::new());
        let items = &app.settings.flat_groups.items;
        let order: Vec<u64> = items.iter().map(|g| g.id).collect();
        assert_eq!(order, vec![b, c, a]);
        let saved = app
            .actions
            .iter()
            .any(|action| matches!(action, Action::SettingsChanged));
        assert!(saved);
    }

    #[test]
    fn unread_count_skips_read_and_muted_chats() {
        let mut unread = Chat::new("a".into(), "A".into());
        unread.unread = 2;
        let read = Chat::new("b".into(), "B".into());
        let mut marked = Chat::new("c".into(), "C".into());
        marked.marked_unread = true;
        let (app, _root) = recent_app(vec![unread, read, marked]);
        let count = |chats: &[Chat]| {
            let rows: Vec<_> = chats.iter().map(|chat| app.listed_chat(chat)).collect();
            unread_count(rows.iter())
        };
        assert_eq!(count(&app.chats), 2);
        assert_eq!(count(&[]), 0);
    }

    #[test]
    fn fold_toggle_collapses_unless_everything_is_folded() {
        let mut collapsed = HashSet::new();
        assert!(toggle_target(&collapsed, [Some(1), None].into_iter()));
        collapsed.insert(Some(1));
        assert!(toggle_target(&collapsed, [Some(1), None].into_iter()));
        collapsed.insert(None);
        assert!(!toggle_target(&collapsed, [Some(1), None].into_iter()));
    }

    #[test]
    fn the_fold_toggle_judges_only_visible_headings() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.list_mode = crate::model::ListMode::Unread;
        let section = |id: Option<u64>, empty: bool| Section {
            id,
            name: "s".into(),
            unread: 0,
            all: if empty { Vec::new() } else { vec![0] },
            shown: Vec::new(),
            filtering: false,
            expander: None,
        };
        // One group with chats, an empty group and an empty Other: outside
        // Recent only the first heading is on screen.
        let sections = [
            section(Some(1), false),
            section(Some(2), true),
            section(None, true),
        ];
        let visible = visible_headings(&app, &sections, true);
        assert_eq!(visible, [Some(1)]);
        // The visible heading is collapsed; the hidden ones stay
        // uncollapsed. Their state must not hold the toggle at collapse.
        let mut collapsed = HashSet::new();
        collapsed.insert(Some(1));
        assert!(!toggle_target(&collapsed, visible.into_iter()));
    }

    #[test]
    fn fold_all_folds_every_section_and_unfold_clears_them() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let groups = vec![
            crate::flat_groups::Group {
                id: 1,
                name: "One".into(),
                members: Vec::new(),
            },
            crate::flat_groups::Group {
                id: 2,
                name: "Two".into(),
                members: Vec::new(),
            },
        ];
        fold_all(&mut app, &groups, true);
        assert_eq!(app.flat_group_ui.collapsed.len(), 3);
        assert!(app.flat_group_ui.collapsed.contains(&None));
        fold_all(&mut app, &groups, false);
        assert!(app.flat_group_ui.collapsed.is_empty());
    }

    fn linked_pair() -> (App, tempfile::TempDir, Chat, Chat) {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let mut a = Chat::new("a".into(), "Person".into());
        a.backend_origin = Some("server".into());
        a.backend_account = Some("signal".into());
        let mut b = a.clone();
        b.id = "b".into();
        b.backend_account = Some("whatsapp".into());
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Person".into(),
            members: vec![
                crate::merged::Member::of(&a).unwrap(),
                crate::merged::Member::of(&b).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![a.clone(), b.clone()];
        (app, root, a, b)
    }

    /// The assign dialog speaks of sections, like the chip and the switch
    /// (#615): one word for the sidebar groupings.
    #[test]
    fn the_assign_dialog_calls_the_groupings_sections() {
        let (mut app, _root, a, _b) = linked_pair();
        assign(&mut app, &a);
        let ctx = egui::Context::default();
        app.attach(&ctx);
        // A window is sized on its first pass and painted on the next.
        let mut output = egui::FullOutput::default();
        for _ in 0..3 {
            let mut pass = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 800.0),
                    )),
                    ..Default::default()
                },
                |ui| dialogs(&mut app, &ui.ctx().clone()),
            );
            // Every pass carries texture deltas that must be handled before
            // the output is dropped.
            pass.textures_delta.clear();
            output = pass;
        }
        fn texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::epaint::Shape::Vec(inner) => inner.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut painted = Vec::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut painted);
        }
        for expected in [
            "Assign section",
            "Choose one section",
            "Create a section first.",
        ] {
            assert!(
                painted.iter().any(|text| text.contains(expected)),
                "{expected:?} missing from {painted:?}"
            );
        }
        assert!(
            !painted.iter().any(|text| text.contains("Assign group")),
            "the old label is gone: {painted:?}"
        );
    }

    #[test]
    fn menu_choice_moves_a_chat_and_its_alias_between_groups() {
        let (mut app, _root, a, b) = linked_pair();
        let work = app.settings.flat_groups.create("Work").unwrap();
        let family = app.settings.flat_groups.create("Family").unwrap();
        set_home(&mut app, &a, Some(work));
        let refs: Vec<&Chat> = app.chats.iter().collect();
        assert_eq!(
            membership_rows(&app, refs.iter().copied()),
            vec![vec![0, 1], vec![]]
        );
        // Choosing another group replaces the first; the alias follows.
        set_home(&mut app, &b, Some(family));
        let refs: Vec<&Chat> = app.chats.iter().collect();
        assert_eq!(
            membership_rows(&app, refs.iter().copied()),
            vec![vec![], vec![0, 1]]
        );
        assert!(matches!(app.actions.last(), Some(Action::SettingsChanged)));
    }

    #[test]
    fn section_chip_label_names_the_home_group_or_other() {
        let (mut app, _root, a, b) = linked_pair();
        // Ungrouped chats read "Other".
        assert_eq!(section_chip_label(&app, &a), "Section: Other");
        let work = app.settings.flat_groups.create("Work").unwrap();
        set_home(&mut app, &a, Some(work));
        assert_eq!(section_chip_label(&app, &a), "Section: Work");
        // The linked alias shares the home, as the menu does.
        assert_eq!(section_chip_label(&app, &b), "Section: Work");
        set_home(&mut app, &a, None);
        assert_eq!(section_chip_label(&app, &b), "Section: Other");
    }

    #[test]
    fn menu_other_and_drop_on_other_ungroup_the_chat_and_its_alias() {
        let (mut app, _root, a, b) = linked_pair();
        let work = app.settings.flat_groups.create("Work").unwrap();
        set_home(&mut app, &a, Some(work));
        set_home(&mut app, &b, None);
        let refs: Vec<&Chat> = app.chats.iter().collect();
        assert_eq!(
            membership_rows(&app, refs.iter().copied()),
            vec![Vec::<usize>::new()]
        );
        // Same result for a drop on the Other heading.
        set_home(&mut app, &a, Some(work));
        let target = member(&app, &a);
        let sources = identities(&app, &a);
        assert!(sources.len() == 2);
        drop_on_other(&mut app.settings.flat_groups, &target, &sources);
        let refs: Vec<&Chat> = app.chats.iter().collect();
        assert_eq!(
            membership_rows(&app, refs.iter().copied()),
            vec![Vec::<usize>::new()]
        );
        assert!(app.settings.flat_groups.items[0].members.is_empty());
    }

    #[test]
    fn other_stays_a_drop_target_during_a_chat_drag_outside_recent() {
        use crate::model::ListMode;
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.list_mode = ListMode::Unread;
        // Every visible chat grouped means Other is empty: hidden at rest.
        assert!(header_hidden(&app, true));
        // The list keeps it while a chat is being dragged, so a chat can
        // always be dropped on Other to ungroup it.
        assert!(other_header_hidden(&app, true, false));
        assert!(!other_header_hidden(&app, true, true));
        assert!(!other_header_hidden(&app, false, false));
        let ctx = egui::Context::default();
        let chat = Chat::new("a".into(), "A".into());
        egui::DragAndDrop::set_payload(&ctx, member(&app, &chat));
        assert!(egui::DragAndDrop::has_payload_of_type::<Member>(&ctx));
        egui::DragAndDrop::clear_payload(&ctx);
        assert!(!egui::DragAndDrop::has_payload_of_type::<Member>(&ctx));
    }

    #[test]
    fn empty_headers_hide_outside_recent_only() {
        use crate::model::ListMode;
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.list_mode = ListMode::Recent;
        assert!(!header_hidden(&app, true));
        app.list_mode = ListMode::Unread;
        assert!(header_hidden(&app, true));
        assert!(!header_hidden(&app, false));
        app.list_mode = ListMode::NeedsMe;
        assert!(header_hidden(&app, true));
    }

    #[test]
    fn alias_virtual_range_skips_far_rows_and_keeps_partial_rows() {
        let clip = egui::Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(300.0, 500.0));
        assert_eq!(visible_range(0.0, 80.0, 1000, clip), 1..7);
        assert_eq!(visible_range(1000.0, 80.0, 1000, clip), 0..0);
        assert_eq!(visible_range(-100000.0, 80.0, 10, clip), 10..10);
        assert_eq!(visible_range(100.0, 80.0, 0, clip), 0..0);
    }
    #[test]
    fn membership_plan_matches_exact_linked_identities_without_group_scans() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let mut a = Chat::new("a".into(), "A".into());
        a.backend_origin = Some("origin".into());
        a.backend_account = Some("one".into());
        let mut b = a.clone();
        b.id = "b".into();
        b.backend_account = Some("two".into());
        let mut locked = a.clone();
        locked.id = "locked".into();
        locked.locked = true;
        app.settings.beeper.people.push(crate::merged::Person {
            name: "A".into(),
            members: vec![
                crate::merged::Member::of(&a).unwrap(),
                crate::merged::Member::of(&b).unwrap(),
                crate::merged::Member::of(&locked).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![a, b, locked];
        let group = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(group, member(&app, &app.chats[0]));
        let group = app.settings.flat_groups.create("Private").unwrap();
        app.settings
            .flat_groups
            .add(group, member(&app, &app.chats[2]));
        assert_eq!(
            membership_rows(&app, app.chats.iter()),
            vec![vec![0, 1], vec![2]]
        );
    }
    #[test]
    fn linked_membership_and_unread_survive_representative_changes() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let mut a = Chat::new("a".into(), "Person".into());
        a.backend_origin = Some("server".into());
        a.backend_account = Some("signal".into());
        let mut b = a.clone();
        b.id = "b".into();
        b.backend_account = Some("whatsapp".into());
        b.unread = 2;
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Person".into(),
            members: vec![
                crate::merged::Member::of(&a).unwrap(),
                crate::merged::Member::of(&b).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![a.clone(), b.clone()];
        let group = app.settings.flat_groups.create("Work").unwrap();
        let target = member(&app, &a);
        app.settings.flat_groups.add(group, target);
        let saved = &app.settings.flat_groups.items[0];
        assert!(belongs(saved, &identities(&app, &a)));
        assert!(belongs(saved, &identities(&app, &b)));
        assert_eq!(app.beeper_person_preview(&a).unread, 2);
        assert_eq!(app.beeper_person_preview(&b).unread, 2);
        assign(&mut app, &b);
        assert_eq!(app.flat_group_ui.assigning.as_ref().unwrap().1, vec![group]);
    }
    #[test]
    fn a_flat_list_steps_in_activity_order_and_tags_rows_with_their_group() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.chats = vec![
            Chat::new("ungrouped".into(), "Ungrouped".into()),
            Chat::new("work".into(), "Work chat".into()),
        ];
        app.chats[0].last_activity = 200;
        app.chats[1].last_activity = 100;
        let group = app.settings.flat_groups.create("Work").unwrap();
        let work = member(&app, &app.chats[1]);
        app.settings.flat_groups.add(group, work);
        let order = |app: &App| {
            navigation_chats(app)
                .iter()
                .map(|c| c.id.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        // Grouped: the group's chat comes first, though it is older.
        assert_eq!(order(&app), ["work", "ungrouped"]);
        app.apply(Action::ToggleListLayout, &egui::Context::default());
        assert_eq!(order(&app), ["ungrouped", "work"]);
        // Only the grouped chat carries a tag.
        assert_eq!(home_name(&app, &app.chats[1]).as_deref(), Some("Work"));
        assert_eq!(home_name(&app, &app.chats[0]), None);
    }

    #[test]
    fn a_linked_chat_is_tagged_with_the_group_of_any_of_its_aliases() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let mut a = Chat::new("a".into(), "Person".into());
        a.backend_origin = Some("server".into());
        a.backend_account = Some("signal".into());
        let mut b = a.clone();
        b.id = "b".into();
        b.backend_account = Some("whatsapp".into());
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Person".into(),
            members: vec![
                crate::merged::Member::of(&a).unwrap(),
                crate::merged::Member::of(&b).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![a.clone(), b.clone()];
        // Only the alias is saved in the group; the row shows the first one.
        let group = app.settings.flat_groups.create("Work").unwrap();
        let alias = member(&app, &b);
        app.settings.flat_groups.add(group, alias);
        assert_eq!(home_name(&app, &a).as_deref(), Some("Work"));
    }

    #[test]
    fn grouped_keyboard_order_and_reveal_expand_collapsed_rows() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.chats = vec![
            Chat::new("ungrouped".into(), "Ungrouped".into()),
            Chat::new("work".into(), "Work".into()),
        ];
        for chat in &mut app.chats {
            chat.last_activity = 100;
        }
        let group = app.settings.flat_groups.create("Work").unwrap();
        let work = member(&app, &app.chats[1]);
        app.settings.flat_groups.add(group, work);
        app.settings.flat_groups.grouped_view = true;
        assert_eq!(
            navigation_chats(&app)
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["work", "ungrouped"]
        );
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        for target in ["work", "ungrouped"] {
            app.scroll_chat_into_view = Some(target.into());
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| list(&mut app, ui, false));
            output.textures_delta.clear();
            assert!(
                app.scroll_chat_into_view.is_none(),
                "keyboard target must be drawn and reveal request consumed"
            );
        }
        app.scroll_chat_into_view = Some("work".into());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.disable();
            list(&mut app, ui, false);
        });
        output.textures_delta.clear();
        assert_eq!(app.scroll_chat_into_view.as_deref(), Some("work"));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| list(&mut app, ui, false));
        output.textures_delta.clear();
        assert!(app.scroll_chat_into_view.is_none());
    }

    #[test]
    fn locked_assignment_is_exact_and_unlocked_membership_does_not_leak() {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        let mut a = Chat::new("locked".into(), "Private".into());
        a.backend_origin = Some("server".into());
        a.backend_account = Some("signal".into());
        a.locked = true;
        let mut b = a.clone();
        b.id = "public".into();
        b.locked = false;
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Person".into(),
            members: vec![
                crate::merged::Member::of(&a).unwrap(),
                crate::merged::Member::of(&b).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![a.clone(), b.clone()];
        let private_key = member(&app, &a);
        let public_key = member(&app, &b);
        assert_eq!(identities(&app, &a), vec![private_key]);
        assert_eq!(identities(&app, &b), vec![public_key]);
    }

    fn recent_app(chats: Vec<Chat>) -> (App, tempfile::TempDir) {
        let root = tempfile::tempdir().unwrap();
        let (mut app, _) = App::headless(
            crate::paths::AppDirs::under(root.path()),
            Default::default(),
        );
        app.chats = chats;
        (app, root)
    }

    fn recent_chat(id: &str, activity: i64, unread: u32) -> Chat {
        let mut chat = Chat::new(id.into(), id.into());
        chat.last_activity = activity;
        chat.unread = unread;
        chat
    }

    fn recent_plan(app: &App) -> Vec<Section> {
        let rows: Vec<_> = app.chats.iter().map(|chat| app.listed_chat(chat)).collect();
        plan_sections(app, &rows)
    }

    #[test]
    fn recent_sections_sort_by_freshest_chat_with_other_last() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("old-work", 100, 0),
            recent_chat("fresh-play", 300, 0),
            recent_chat("other", 200, 0),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        let play = app.settings.flat_groups.create("Play").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(play, member(&app, &app.chats[1]));
        let sections = recent_plan(&app);
        let names: Vec<&str> = sections
            .iter()
            .map(|section| section.name.as_str())
            .collect();
        // A fresher chat lifts its whole section; Other stays last even
        // though its chat is newer than Work's.
        assert_eq!(names, vec!["Play", "Work", "Other"]);
    }

    #[test]
    fn other_modes_keep_the_saved_section_order() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("old-work", 100, 0),
            recent_chat("fresh-play", 300, 0),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        let play = app.settings.flat_groups.create("Play").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(play, member(&app, &app.chats[1]));
        app.apply(
            Action::SetListMode(crate::model::ListMode::Unread),
            &egui::Context::default(),
        );
        let sections = recent_plan(&app);
        let names: Vec<&str> = sections
            .iter()
            .map(|section| section.name.as_str())
            .collect();
        assert_eq!(names, vec!["Work", "Play", "Other"]);
    }

    #[test]
    fn recent_sections_filter_to_unread_and_expand_on_demand() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("unread-b", 200, 2),
            recent_chat("quiet-c", 300, 0),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[1]));
        let play = app.settings.flat_groups.create("Play").unwrap();
        app.settings
            .flat_groups
            .add(play, member(&app, &app.chats[2]));
        let sections = recent_plan(&app);
        // Play is quiet: every member listed, and it is the freshest section.
        assert_eq!(sections[0].name, "Play");
        assert_eq!(sections[0].shown, vec![2]);
        assert!(!sections[0].filtering);
        assert_eq!(sections[0].expander, None);
        // Work filters to its unread row, with a Show-all row under it.
        assert_eq!(sections[1].name, "Work");
        assert_eq!(sections[1].shown, vec![1]);
        assert!(sections[1].filtering);
        assert_eq!(sections[1].expander, Some(Expander::ShowAll));
        drop(sections);
        // Show-all opens the section to every member and offers the way back.
        app.flat_group_ui.show_all.insert(Some(work));
        let sections = recent_plan(&app);
        assert_eq!(sections[1].shown, vec![0, 1]);
        assert!(!sections[1].filtering);
        assert_eq!(sections[1].expander, Some(Expander::UnreadOnly));
    }

    #[test]
    fn recent_opened_chat_stays_dimmed_until_the_view_changes() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("unread-b", 200, 2),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[1]));
        let ctx = egui::Context::default();
        // Reading "unread-b" from the list keeps its row (KeepUnread).
        app.apply(Action::KeepUnread("unread-b".into()), &ctx);
        assert!(app.unread_kept_contains(&"unread-b".into()));
        app.chats[1].unread = 0;
        let sections = recent_plan(&app);
        // No unread left, but the kept row holds the filtered list open.
        assert_eq!(sections[0].name, "Work");
        assert_eq!(sections[0].shown, vec![1]);
        assert!(sections[0].filtering);
        drop(sections);
        // Leaving Recent clears the keep: the section lists every member again.
        app.apply(Action::SetListMode(crate::model::ListMode::Unread), &ctx);
        app.apply(Action::SetListMode(crate::model::ListMode::Recent), &ctx);
        assert!(!app.unread_kept_contains(&"unread-b".into()));
        let sections = recent_plan(&app);
        assert_eq!(sections[0].shown, vec![0, 1]);
        assert!(!sections[0].filtering);
        assert_eq!(sections[0].expander, None);
    }

    #[test]
    fn recent_flat_list_keeps_nothing() {
        let (mut app, _root) = recent_app(vec![recent_chat("a", 100, 1)]);
        let ctx = egui::Context::default();
        app.apply(Action::ToggleListLayout, &ctx);
        assert!(app.list_is_flat());
        app.apply(Action::KeepUnread("a".into()), &ctx);
        assert!(!app.unread_kept_contains(&"a".into()));
    }

    #[test]
    fn keyboard_walks_only_shown_rows_in_plan_order() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("unread-b", 200, 2),
            recent_chat("quiet-c", 300, 0),
            recent_chat("other", 50, 0),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[1]));
        let play = app.settings.flat_groups.create("Play").unwrap();
        app.settings
            .flat_groups
            .add(play, member(&app, &app.chats[2]));
        let order = |app: &App| {
            navigation_chats(app)
                .iter()
                .map(|c| c.id.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        // Sections by freshest chat; the filtered section lists only unread.
        assert_eq!(order(&app), ["quiet-c", "unread-b", "other"]);
        // A folded section is skipped, as before.
        app.flat_group_ui.collapsed.insert(Some(play));
        assert_eq!(order(&app), ["unread-b", "other"]);
    }

    #[test]
    fn reveal_lifts_a_sections_unread_filter() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("unread-b", 200, 2),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[1]));
        app.settings.flat_groups.grouped_view = true;
        // Revealing a read chat opens its filtered section to every member,
        // and the reveal request is consumed.
        app.scroll_chat_into_view = Some("read-a".into());
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| list(&mut app, ui, false));
        output.textures_delta.clear();
        assert!(app.scroll_chat_into_view.is_none());
        assert!(app.flat_group_ui.show_all.contains(&Some(work)));
        let sections = recent_plan(&app);
        assert_eq!(sections[0].shown, vec![0, 1]);
        assert_eq!(sections[0].expander, Some(Expander::UnreadOnly));
    }

    #[test]
    fn clicking_a_quiet_sections_read_chat_keeps_nothing() {
        let (mut app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("read-b", 200, 0),
            recent_chat("unread-c", 300, 2),
        ]);
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[1]));
        let play = app.settings.flat_groups.create("Play").unwrap();
        app.settings
            .flat_groups
            .add(play, member(&app, &app.chats[2]));
        app.settings.flat_groups.grouped_view = true;
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| list(app, ui, false),
            );
            out.textures_delta.clear();
        };
        let center = |id: &str| {
            ctx.data(|d| d.get_temp::<egui::Rect>(crate::ui::chats::chat_row_id(id)))
                .expect("row was laid out")
                .center()
        };
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |app: &mut App, at: egui::Pos2| {
            frame(app, vec![egui::Event::PointerMoved(at)]);
            frame(app, vec![button(at, true)]);
            frame(app, vec![button(at, false)]);
        };
        frame(&mut app, Vec::new());
        frame(&mut app, Vec::new());
        // A read chat in a quiet section: no keep, the section stays full.
        let at = center("read-a");
        click(&mut app, at);
        assert!(
            !app.actions
                .iter()
                .any(|action| matches!(action, Action::KeepUnread(_)))
        );
        let sections = recent_plan(&app);
        assert_eq!(sections[1].name, "Work");
        assert_eq!(sections[1].shown, vec![0, 1]);
        assert!(!sections[1].filtering);
        drop(sections);
        // An unread chat in a filtered section is kept, exactly as before.
        app.actions.clear();
        let at = center("unread-c");
        click(&mut app, at);
        assert!(
            app.actions
                .iter()
                .any(|action| matches!(action, Action::KeepUnread(id) if id == "unread-c"))
        );
    }

    #[test]
    fn keyboard_order_matches_drawn_rows_for_a_linked_person() {
        let (mut app, _root) = recent_app(Vec::new());
        // The representative sorts first on the id tie-break and is read;
        // her linked member carries the unread message.
        let mut ada = recent_chat("ada", 400, 0);
        ada.backend_origin = Some("server".into());
        ada.backend_account = Some("signal".into());
        let mut ada_alt = recent_chat("ada-alt", 300, 1);
        ada_alt.backend_origin = Some("server".into());
        ada_alt.backend_account = Some("whatsapp".into());
        let ben = recent_chat("ben", 200, 1);
        app.settings.beeper.people.push(crate::merged::Person {
            name: "Ada".into(),
            members: vec![
                crate::merged::Member::of(&ada).unwrap(),
                crate::merged::Member::of(&ada_alt).unwrap(),
            ],
            primary: None,
            other_names: Vec::new(),
        });
        app.chats = vec![ada, ada_alt, ben];
        let work = app.settings.flat_groups.create("Work").unwrap();
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(work, member(&app, &app.chats[2]));
        app.settings.flat_groups.grouped_view = true;
        // The drawn plan: the linked person shows as her summed preview.
        let (listed, sections) = plan(&app);
        let drawn: Vec<&str> = sections
            .iter()
            .flat_map(|section| section.shown.iter().map(|index| listed[*index].as_str()))
            .collect();
        let keyboard: Vec<&str> = navigation_chats(&app)
            .iter()
            .map(|chat| chat.id.as_str())
            .collect();
        // Regression: the raw representative reads as quiet, and the
        // keyboard used to skip her while the drawn list kept her.
        assert_eq!(drawn, vec!["ada", "ben"]);
        assert_eq!(keyboard, drawn);
    }

    #[test]
    fn other_filters_like_any_section() {
        let (app, _root) = recent_app(vec![
            recent_chat("read-a", 100, 0),
            recent_chat("unread-b", 200, 2),
        ]);
        let sections = recent_plan(&app);
        let other = sections.last().expect("Other is always planned");
        assert_eq!(other.name, "Other");
        assert_eq!(other.shown, vec![1]);
        assert!(other.filtering);
        assert_eq!(other.expander, Some(Expander::ShowAll));
    }

    #[test]
    fn a_chat_claimed_by_two_groups_appears_in_the_first() {
        // One key of a linked pair in each group: both groups claim the
        // pair's chats, and the first group in the saved order wins.
        let (mut app, _root, _a, _b) = linked_pair();
        let one = app.settings.flat_groups.create("One").unwrap();
        let two = app.settings.flat_groups.create("Two").unwrap();
        app.settings
            .flat_groups
            .add(one, member(&app, &app.chats[0]));
        app.settings
            .flat_groups
            .add(two, member(&app, &app.chats[1]));
        let refs: Vec<&Chat> = app.chats.iter().collect();
        assert_eq!(
            membership_rows(&app, refs.iter().copied()),
            vec![vec![0, 1], vec![]]
        );
    }
}
