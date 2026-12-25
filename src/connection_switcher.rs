//! The connection switcher: open and saved connections in a popup that stands
//! beside the strip's add button and reaches upward from it.
use crate::connection_profiles::{ConnectionProfiles, GroupId, ListSection, Profile, ProfileId};
use eframe::egui;
use std::collections::HashSet;

const WIDTH: f32 = 320.0;
/// Room at the end of an open connection's row for its mark, the tick or the close
/// button: the row's text stops short of it.
const MARK_SPACE: f32 = 32.0;
/// The popup opens no shorter than this where the window allows it: a search
/// lists more rows than the collapsed list the popup opens on.
const MIN_HEIGHT: f32 = 420.0;

pub(super) struct OpenConnection {
    pub(super) id: egui::ViewportId,
    pub(super) name: String,
    pub(super) profile: Option<ProfileId>,
    pub(super) active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Activate(egui::ViewportId),
    Close(egui::ViewportId),
    /// Open this saved connection, or switch to it if it is already open.
    Open(ProfileId),
    New,
    Manage,
    Dismiss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Open(usize),
    Group(GroupId),
    Profile(ProfileId),
}

pub(super) struct Switcher {
    search: String,
    selected: usize,
    expanded: HashSet<GroupId>,
    focus_search: bool,
    /// The height the list is shown at, decided on the frame the popup opens and
    /// kept until it closes. The popup stands on its bottom edge, so a list whose
    /// height followed its rows would move the search field while it is typed in:
    /// rows that do not fit scroll instead.
    list_height: f32,
    /// The popup's height less its list's: the search field, the buttons and the
    /// frame. Zero until the popup has been laid out once.
    chrome: f32,
}

impl Switcher {
    /// `selected` is the open connection to start on: the active one.
    pub(super) fn new(selected: usize) -> Self {
        Self {
            search: String::new(),
            selected,
            expanded: HashSet::new(),
            focus_search: true,
            list_height: 0.0,
            chrome: 0.0,
        }
    }

    fn toggle(&mut self, group: GroupId) {
        if !self.expanded.remove(&group) {
            self.expanded.insert(group);
        }
    }

    /// Open connections, then saved ones grouped and ordered as the manager lists
    /// them: `order` is that list's sections, as the manager keeps them. Groups
    /// start collapsed; a search lists every match under its group.
    fn rows(
        &self,
        open: &[OpenConnection],
        saved: &ConnectionProfiles,
        order: &[ListSection],
    ) -> Vec<Row> {
        let query = self.search.trim().to_lowercase();
        let filtering = !query.is_empty();
        let visible: HashSet<_> = saved.matching_profiles(&self.search).into_iter().collect();
        let mut rows: Vec<_> = open
            .iter()
            .enumerate()
            .filter(|(_, connection)| !filtering || connection.name.to_lowercase().contains(&query))
            .map(|(index, _)| Row::Open(index))
            .collect();
        for section in order {
            let mut members = section
                .members
                .iter()
                .map(|index| saved.profiles[*index].id)
                .filter(|id| visible.contains(id))
                .peekable();
            if let Some(group) = section.group {
                if members.peek().is_none() {
                    continue;
                }
                rows.push(Row::Group(group));
                if !filtering && !self.expanded.contains(&group) {
                    continue;
                }
            }
            rows.extend(members.map(Row::Profile));
        }
        rows
    }

    /// `anchor` is the popup's bottom-left corner, beside the strip's add button.
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        anchor: egui::Pos2,
        open: &[OpenConnection],
        saved: &ConnectionProfiles,
        order: &[ListSection],
    ) -> Option<Action> {
        // The list answers these keys even while the search field has focus.
        let (down, up, enter) = ctx.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
            )
        });
        let mut action = None;
        // The list may fill the window above the popup's bottom edge, less the
        // search field and the buttons.
        let room = (anchor.y - ctx.content_rect().top() - 130.0).max(120.0);
        // An area is placed before it is laid out, by the size it had on the frame
        // before, and this one reaches upward. So its height is settled here: the
        // list is shown at the height the opening frame decided, and the popup's
        // top is that and the rest of the popup above its bottom edge.
        let measuring = self.chrome == 0.0;
        let shown = self.list_height.min(room);
        let top = anchor.y - self.chrome - shown;
        let mut needed = 0.0;
        let id = egui::Id::new("connection-switcher");
        let modal = egui::Modal::new(id)
            .area(
                egui::Modal::default_area(id)
                    .anchor(
                        egui::Align2::LEFT_TOP,
                        egui::pos2(anchor.x, top) - ctx.content_rect().min,
                    )
                    // Measured, not shown, on the frame it opens: every time, as an
                    // area is the first time.
                    .sizing_pass(measuring),
            )
            .backdrop_color(egui::Color32::from_black_alpha(70))
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(10)
                    .corner_radius(12),
            )
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                // The manager list's search field.
                let (search, changed) = crate::controls::search_field(
                    ui,
                    egui::Id::new("connection-switcher-search"),
                    "Search connections…",
                    &mut self.search,
                );
                // Opening the switcher and clearing its search both leave the
                // caret in the field.
                if std::mem::take(&mut self.focus_search) || (changed && self.search.is_empty()) {
                    search.request_focus();
                }
                let rows = self.rows(open, saved, order);
                // A search lists every match under its group, which is then only a
                // heading: the highlight starts on a connection, and the arrow keys
                // step from one connection to the next.
                let filtering = !self.search.trim().is_empty();
                let stop = |index: &usize| !(filtering && matches!(rows[*index], Row::Group(_)));
                if changed {
                    self.selected = (0..rows.len()).find(stop).unwrap_or(0);
                }
                let listed_open = rows
                    .iter()
                    .filter(|row| matches!(row, Row::Open(_)))
                    .count();
                let mut reveal = false;
                if down && let Some(next) = (self.selected + 1..rows.len()).find(stop) {
                    self.selected = next;
                    reveal = true;
                }
                if up && let Some(previous) = (0..self.selected.min(rows.len())).rev().find(stop) {
                    self.selected = previous;
                    reveal = true;
                }
                self.selected = self.selected.min(rows.len().saturating_sub(1));
                let mut chosen = enter.then(|| rows.get(self.selected).copied()).flatten();
                ui.add_space(6.0);
                let list = egui::ScrollArea::vertical()
                    .id_salt("connection-switcher-rows")
                    .auto_shrink([true, false])
                    .max_height(shown)
                    .min_scrolled_height(shown)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if rows.is_empty() {
                            ui.add_space(8.0);
                            ui.weak(if self.search.trim().is_empty() {
                                "No connections yet. Choose New to add one."
                            } else {
                                "No connections match this search."
                            });
                            ui.add_space(8.0);
                        }
                        let mut previous = None;
                        for (index, row) in rows.iter().copied().enumerate() {
                            let selected = index == self.selected;
                            let response = match row {
                                Row::Open(open_index) => {
                                    if previous.is_none() {
                                        crate::controls::section_label(
                                            ui,
                                            format!("Open ({listed_open})"),
                                        );
                                    }
                                    let connection = &open[open_index];
                                    let profile =
                                        connection.profile.and_then(|id| saved.profile(id));
                                    let response =
                                        open_row(ui, connection, profile, selected, &mut action);
                                    previous = Some(0);
                                    response
                                }
                                Row::Group(group) => {
                                    if previous.is_some_and(|previous| previous != 1) {
                                        ui.separator();
                                    }
                                    previous = Some(1);
                                    let name = saved
                                        .groups
                                        .iter()
                                        .find(|candidate| candidate.id == group)
                                        .map_or("", |group| group.name.as_str());
                                    group_row(
                                        ui,
                                        name,
                                        saved.in_group(Some(group)).count(),
                                        filtering || self.expanded.contains(&group),
                                        selected,
                                    )
                                }
                                Row::Profile(profile) => {
                                    let Some(profile) = saved.profile(profile) else {
                                        continue;
                                    };
                                    let section = if profile.group.is_some() { 1 } else { 2 };
                                    // The ungrouped ones come before or after the groups.
                                    if previous.is_some_and(|previous| previous != section) {
                                        ui.separator();
                                    }
                                    previous = Some(section);
                                    saved_row(ui, profile, selected)
                                }
                            };
                            if reveal && selected {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                self.selected = index;
                                chosen = Some(row);
                            }
                        }
                    });
                needed = list.content_size.y;
                match chosen {
                    Some(Row::Open(index)) => action = Some(Action::Activate(open[index].id)),
                    Some(Row::Profile(profile)) => action = Some(Action::Open(profile)),
                    Some(Row::Group(group)) => self.toggle(group),
                    None => {}
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if crate::controls::new_button(ui, "New", false)
                        .on_hover_text("New connection")
                        .clicked()
                    {
                        action = Some(Action::New);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let manage = egui::Button::new("Manage connections…")
                            .min_size(egui::vec2(0.0, crate::controls::BUTTON_HEIGHT));
                        if ui.add(manage).clicked() {
                            action = Some(Action::Manage);
                        }
                    });
                });
            });
        let chrome = modal.response.rect.height() - shown;
        if measuring {
            // Decided once: what the rows need as the popup opens, with room for a
            // search's results, as far as the window allows.
            self.list_height = needed.max(MIN_HEIGHT - chrome).min(room);
        }
        if (chrome - self.chrome).abs() > 0.5 {
            self.chrome = chrome;
            ctx.request_repaint();
        }
        if action.is_none() && modal.should_close() {
            action = Some(Action::Dismiss);
        }
        action
    }
}

/// Paint a single line no wider than `width`, cut short with an ellipsis as the
/// manager's list does. True when it did not fit, so the caller can offer the whole
/// text on hover.
fn clipped_text(
    ui: &egui::Ui,
    left_center: egui::Pos2,
    width: f32,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
) -> bool {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let clipped = galley.elided;
    ui.painter().galley(
        egui::pos2(left_center.x, left_center.y - galley.size().y * 0.5),
        galley,
        color,
    );
    clipped
}

fn row_fill(ui: &egui::Ui, rect: egui::Rect, response: &egui::Response, selected: bool) {
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            8.0,
            if selected {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            },
        );
    }
}

fn row_text_color(ui: &egui::Ui, selected: bool) -> egui::Color32 {
    if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().strong_text_color()
    }
}

fn saved_row(ui: &mut egui::Ui, profile: &Profile, selected: bool) -> egui::Response {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: if profile.group.is_some() { 16 } else { 0 },
            ..Default::default()
        })
        .show(ui, |ui| {
            crate::app::connections::saved_connection_row(ui, profile, selected, 0.0)
        })
        .inner
}

/// An open connection: the manager's row, with a mark on the active one and a close
/// button on the others.
fn open_row(
    ui: &mut egui::Ui,
    connection: &OpenConnection,
    profile: Option<&Profile>,
    selected: bool,
    action: &mut Option<Action>,
) -> egui::Response {
    // Filled in below while the pointer is on the close button, where the row
    // itself is no longer hovered: its highlight must not drop out under it.
    let highlight = ui.painter().add(egui::Shape::Noop);
    let response = match profile {
        Some(profile) => {
            crate::app::connections::saved_connection_row(ui, profile, selected, MARK_SPACE)
        }
        // Opened without a saved profile, or its profile has since been removed.
        None => {
            let (rect, response) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 55.0), egui::Sense::click());
            row_fill(ui, rect, &response, selected);
            let color = row_text_color(ui, selected);
            crate::icons::paint(
                ui.painter(),
                egui::pos2(rect.left() + 23.0, rect.center().y),
                "database",
                20.0,
                color,
            );
            let clipped = clipped_text(
                ui,
                egui::pos2(rect.left() + 47.0, rect.center().y),
                rect.width() - 47.0 - 8.0 - MARK_SPACE,
                &connection.name,
                egui::FontId::new(14.0, egui::TextStyle::Button.resolve(ui.style()).family),
                color,
            );
            if clipped {
                response.on_hover_text(&connection.name)
            } else {
                response
            }
        }
    };
    let mark = egui::Rect::from_center_size(
        egui::pos2(response.rect.right() - 18.0, response.rect.center().y),
        egui::vec2(24.0, 24.0),
    );
    let color = row_text_color(ui, selected);
    if connection.active {
        crate::icons::paint(ui.painter(), mark.center(), "check", 16.0, color);
    } else {
        // Registered after the row, so it takes the click instead of switching.
        let close = ui
            .interact(
                mark,
                ui.id().with(("close-connection", connection.id)),
                egui::Sense::click(),
            )
            .on_hover_text("Close connection");
        close.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                "Close connection",
            )
        });
        if close.hovered() {
            if !selected {
                ui.painter().set(
                    highlight,
                    egui::Shape::rect_filled(
                        response.rect,
                        8.0,
                        ui.visuals().widgets.hovered.weak_bg_fill,
                    ),
                );
            }
            ui.painter()
                .rect_filled(mark, 12.0, ui.visuals().widgets.hovered.bg_fill);
        }
        crate::icons::paint(ui.painter(), mark.center(), "x", 16.0, color);
        if close.clicked() {
            *action = Some(Action::Close(connection.id));
        }
    }
    response
}

fn group_row(
    ui: &mut egui::Ui,
    name: &str,
    count: usize,
    expanded: bool,
    selected: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
    row_fill(ui, rect, &response, selected);
    let color = row_text_color(ui, selected);
    crate::icons::paint(
        ui.painter(),
        egui::pos2(rect.left() + 23.0, rect.center().y),
        match (response.hovered() || expanded, expanded) {
            (true, true) => "chevron-down",
            (true, false) => "chevron-right",
            _ => "folder",
        },
        18.0,
        if selected {
            color
        } else {
            ui.visuals().weak_text_color()
        },
    );
    let clipped = clipped_text(
        ui,
        egui::pos2(rect.left() + 47.0, rect.center().y),
        rect.width() - 47.0 - 36.0,
        name,
        egui::FontId::new(14.0, egui::TextStyle::Button.resolve(ui.style()).family),
        color,
    );
    ui.painter().text(
        egui::pos2(rect.right() - 12.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        count,
        egui::FontId::proportional(12.0),
        if selected {
            color
        } else {
            ui.visuals().weak_text_color()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, ui.is_enabled(), name)
    });
    if clipped {
        response.on_hover_text(name)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_profiles::{ConnectionKind, ListOptions, ListView};

    fn saved() -> ConnectionProfiles {
        let mut saved = ConnectionProfiles::default();
        let amber = saved.add_group("Amber".into()).unwrap();
        let meteor = saved.add_group("Meteor".into()).unwrap();
        saved.add_group("Empty".into()).unwrap();
        for (name, group) in [
            ("Scratch SQLite", None),
            ("Amber local MySQL", Some(amber)),
            ("Meteor local MySQL", Some(meteor)),
            ("Meteor local Redis", Some(meteor)),
        ] {
            let mut profile = Profile::draft(
                name.into(),
                ConnectionKind::SQLite {
                    path: "fixture.sqlite".into(),
                },
            );
            profile.group = group;
            saved.add_profile(profile).unwrap();
        }
        saved
    }

    fn id(saved: &ConnectionProfiles, name: &str) -> ProfileId {
        saved
            .profiles
            .iter()
            .find(|profile| profile.name == name)
            .unwrap()
            .id
    }

    fn open(saved: &ConnectionProfiles) -> Vec<OpenConnection> {
        vec![
            OpenConnection {
                id: egui::ViewportId::from_hash_of(1),
                name: "Meteor local MySQL".into(),
                profile: Some(id(saved, "Meteor local MySQL")),
                active: true,
            },
            OpenConnection {
                id: egui::ViewportId::from_hash_of(2),
                name: "notes.sqlite".into(),
                profile: None,
                active: false,
            },
        ]
    }

    /// Groups above the connections with no group, as the manager list shows them
    /// with that option on.
    fn groups_first() -> ListOptions {
        ListOptions {
            groups_first: true,
            ..Default::default()
        }
    }

    /// The sections of a list with these options, as the manager keeps them.
    fn order(saved: &ConnectionProfiles, options: &ListOptions) -> std::sync::Arc<[ListSection]> {
        ListView::default().sections(saved, options)
    }

    #[test]
    fn rows_list_open_connections_then_collapsed_groups_then_ungrouped() {
        let saved = saved();
        let open = open(&saved);
        let (amber, meteor) = (saved.groups[0].id, saved.groups[1].id);
        let mut switcher = Switcher::new(0);
        let options = groups_first();
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options)),
            [
                Row::Open(0),
                Row::Open(1),
                Row::Group(amber),
                Row::Group(meteor),
                Row::Profile(id(&saved, "Scratch SQLite")),
            ]
        );
        switcher.expanded.insert(meteor);
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options))[3..6],
            [
                Row::Group(meteor),
                Row::Profile(id(&saved, "Meteor local MySQL")),
                Row::Profile(id(&saved, "Meteor local Redis")),
            ]
        );
        // A search opens every group that has a match and drops the rest.
        switcher.expanded.clear();
        switcher.search = "redis".into();
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options)),
            [
                Row::Group(meteor),
                Row::Profile(id(&saved, "Meteor local Redis"))
            ]
        );
        switcher.search = "notes".into();
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options)),
            [Row::Open(1)]
        );
    }

    #[test]
    fn saved_rows_follow_the_manager_list_options() {
        use crate::connection_profiles::ListSort;
        let mut saved = saved();
        let open = open(&saved);
        let (amber, meteor) = (saved.groups[0].id, saved.groups[1].id);
        let scratch = Row::Profile(id(&saved, "Scratch SQLite"));
        let mut switcher = Switcher::new(0);
        // The list's default: connections with no group above the groups.
        let mut options = ListOptions::default();
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options)),
            [
                Row::Open(0),
                Row::Open(1),
                scratch,
                Row::Group(amber),
                Row::Group(meteor),
            ]
        );
        // Sorted by name, groups and the connections inside them both reorder.
        saved.groups[0].name = "Zenith".into();
        options.sort = ListSort::Name;
        switcher.expanded.insert(meteor);
        let (mysql, redis) = (
            id(&saved, "Meteor local MySQL"),
            id(&saved, "Meteor local Redis"),
        );
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options))[2..],
            [
                scratch,
                Row::Group(meteor),
                Row::Profile(mysql),
                Row::Profile(redis),
                Row::Group(amber),
            ]
        );
        // Recently used first, and the group that holds it before the others.
        options.sort = ListSort::Recent;
        options.groups_first = true;
        options.mark_used(redis, &saved);
        assert_eq!(
            switcher.rows(&open, &saved, &order(&saved, &options))[2..],
            [
                Row::Group(meteor),
                Row::Profile(redis),
                Row::Profile(mysql),
                Row::Group(amber),
                scratch,
            ]
        );
        // The same order the manager list is drawn from.
        let listed: Vec<_> = saved
            .list_order(&options)
            .into_iter()
            .filter(|(_, members)| !members.is_empty())
            .map(|(group, _)| group)
            .collect();
        assert_eq!(listed, [Some(meteor), Some(amber), None]);
    }

    fn frame(
        ctx: &egui::Context,
        switcher: &mut Switcher,
        saved: &ConnectionProfiles,
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        frame_with(ctx, switcher, saved, &open(saved), events)
    }

    fn frame_with(
        ctx: &egui::Context,
        switcher: &mut Switcher,
        saved: &ConnectionProfiles,
        open: &[OpenConnection],
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        sized_frame(
            ctx,
            switcher,
            saved,
            open,
            egui::vec2(1200.0, 800.0),
            events,
        )
    }

    /// A frame in a window of this size, with the popup's bottom-left corner 80
    /// points in and 20 above the window's bottom edge.
    fn sized_frame(
        ctx: &egui::Context,
        switcher: &mut Switcher,
        saved: &ConnectionProfiles,
        open: &[OpenConnection],
        size: egui::Vec2,
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| {
                egui_extras::install_image_loaders(ctx);
                action = switcher.show(
                    ctx,
                    egui::pos2(80.0, size.y - 20.0),
                    open,
                    saved,
                    &order(saved, &groups_first()),
                );
            },
        );
        (action, output)
    }

    /// Where the popup is, frame and all.
    fn popup(ctx: &egui::Context) -> egui::Rect {
        ctx.memory(|memory| memory.area_rect(egui::Id::new("connection-switcher")))
            .expect("the switcher's popup")
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    fn painted(output: &egui::FullOutput, value: &str) -> Option<egui::Rect> {
        fn find(shape: &egui::Shape, value: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == value => {
                    Some(text.visual_bounding_rect())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, value)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape, value))
    }

    fn click(
        ctx: &egui::Context,
        switcher: &mut Switcher,
        saved: &ConnectionProfiles,
        pos: egui::Pos2,
    ) -> Option<Action> {
        let mut action = None;
        for pressed in [true, false] {
            action = frame(
                ctx,
                switcher,
                saved,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .0
            .or(action);
        }
        action
    }

    #[test]
    fn a_long_group_name_ends_in_an_ellipsis_before_its_count() {
        let mut saved = saved();
        let name = "A group whose name is far too long for one row of the switcher";
        let group = saved.add_group(name.into()).unwrap();
        for index in 0..17 {
            let mut profile = Profile::draft(
                format!("Member {index}"),
                ConnectionKind::SQLite {
                    path: "fixture.sqlite".into(),
                },
            );
            profile.group = Some(group);
            saved.add_profile(profile).unwrap();
        }
        let ctx = egui::Context::default();
        let mut switcher = Switcher::new(0);
        frame(&ctx, &mut switcher, &saved, vec![]);
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        let (name, count) = (
            painted(&output, name).unwrap(),
            painted(&output, "17").unwrap(),
        );
        assert!(name.right() < count.left(), "{name:?} runs into {count:?}");
    }

    /// Every text of the frame, with the bounds it is laid out in.
    fn texts(output: &egui::FullOutput) -> Vec<(egui::Rect, std::sync::Arc<egui::Galley>)> {
        fn collect(
            shape: &egui::Shape,
            found: &mut Vec<(egui::Rect, std::sync::Arc<egui::Galley>)>,
        ) {
            match shape {
                egui::Shape::Text(text) => found.push((
                    egui::Rect::from_min_size(text.pos, text.galley.size()),
                    text.galley.clone(),
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut found);
        }
        found
    }

    #[test]
    fn long_text_in_an_open_row_ends_before_the_tick_or_the_close_button() {
        let mut saved = saved();
        let names = [
            "Quarry warehouse management reporting replica",
            "Quarry warehouse management archive of the first region",
        ];
        // Both are open, the first on screen: it has the tick, the other the close button.
        let open: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let mut profile = Profile::draft(
                    (*name).into(),
                    ConnectionKind::SQLite {
                        path: format!("/fixtures/a/long/folder/of/databases/{name}.sqlite").into(),
                    },
                );
                profile.environment = "Production".into();
                OpenConnection {
                    id: egui::ViewportId::from_hash_of(index),
                    name: (*name).into(),
                    profile: Some(saved.add_profile(profile).unwrap()),
                    active: index == 0,
                }
            })
            .collect();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        frame_with(&ctx, &mut switcher, &saved, &open, vec![]);
        let (_, output) = frame_with(&ctx, &mut switcher, &saved, &open, vec![]);
        let texts = texts(&output);
        // Where every row ends, inside the popup's margin.
        let end = 80.0 + 10.0 + WIDTH;
        for name in names {
            // Listed twice: among the open connections, then among the saved ones.
            let mut titles: Vec<_> = texts
                .iter()
                .filter(|(_, galley)| galley.text() == name)
                .collect();
            titles.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()));
            assert_eq!(titles.len(), 2, "{name}");
            for ((title, galley), limit) in titles.into_iter().zip([end - MARK_SPACE, end]) {
                assert!(galley.elided && galley.rows.len() == 1, "{name}");
                // The name, its tag and the address under them.
                let row: Vec<_> = texts
                    .iter()
                    .filter(|(text, _)| {
                        text.left() >= title.left()
                            && text.top() >= title.top() - 1.0
                            && text.top() < title.top() + 30.0
                    })
                    .collect();
                let painted: Vec<_> = row.iter().map(|(_, galley)| galley.text()).collect();
                assert_eq!(painted.len(), 3, "{painted:?}");
                assert!(painted.contains(&"production"), "{painted:?}");
                for (text, galley) in row {
                    assert!(
                        text.right() <= limit,
                        "{:?} ends at {}, past {limit}",
                        galley.text(),
                        text.right()
                    );
                }
            }
        }
    }

    #[test]
    fn keyboard_searches_opens_and_dismisses() {
        let saved = saved();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        // A popup is laid out once before it is first painted.
        frame(&ctx, &mut switcher, &saved, vec![]);
        let (action, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        assert_eq!(action, None);
        // It stands on its bottom-left corner, not centred like other dialogs.
        let heading = painted(&output, "Open (2)").expect("open section with its count");
        let popup = popup(&ctx);
        assert_eq!(popup.left(), 80.0);
        assert!((popup.bottom() - 780.0).abs() < 1.0, "{popup:?}");
        assert!(popup.contains_rect(heading));
        // The heading is a section label, at the size shared with the other lists.
        let (_, heading) = texts(&output)
            .into_iter()
            .find(|(_, galley)| galley.text() == "Open (2)")
            .unwrap();
        assert_eq!(
            heading.job.sections[0].format.font_id.size,
            crate::controls::SECTION_LABEL_SIZE
        );
        assert!(painted(&output, "Manage connections…").is_some());
        // Enter on the starting row returns to the active connection.
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(
            action,
            Some(Action::Activate(egui::ViewportId::from_hash_of(1)))
        );
        // Down to the second open connection, then to the first group, which Enter expands.
        frame(&ctx, &mut switcher, &saved, key(egui::Key::ArrowDown));
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(
            action,
            Some(Action::Activate(egui::ViewportId::from_hash_of(2)))
        );
        frame(&ctx, &mut switcher, &saved, key(egui::Key::ArrowDown));
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(action, None);
        assert!(switcher.expanded.contains(&saved.groups[0].id));
        frame(&ctx, &mut switcher, &saved, key(egui::Key::ArrowDown));
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(action, Some(Action::Open(id(&saved, "Amber local MySQL"))));
        // Typing filters; Enter opens the first match.
        let (_, output) = frame(
            &ctx,
            &mut switcher,
            &saved,
            vec![egui::Event::Text("redis".into())],
        );
        assert_eq!(switcher.search, "redis");
        assert!(painted(&output, "Open (2)").is_none());
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(action, Some(Action::Open(id(&saved, "Meteor local Redis"))));
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Escape));
        assert_eq!(action, Some(Action::Dismiss));
    }

    #[test]
    fn a_search_starts_on_its_first_connection_and_the_arrows_skip_group_headings() {
        let saved = saved();
        let (amber, meteor) = (saved.groups[0].id, saved.groups[1].id);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        frame(&ctx, &mut switcher, &saved, vec![]);
        frame(&ctx, &mut switcher, &saved, vec![]);
        let typed = |text: &str| vec![egui::Event::Text(text.into())];
        // The only match sits in a group: the highlight is on it, not on the group.
        frame(&ctx, &mut switcher, &saved, typed("redis"));
        let redis = Row::Profile(id(&saved, "Meteor local Redis"));
        let order = order(&saved, &groups_first());
        let rows = switcher.rows(&open(&saved), &saved, &order);
        assert_eq!(rows, [Row::Group(meteor), redis]);
        assert_eq!(rows[switcher.selected], redis);
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        // With no pointer over the list, the only row with a fill is the selected one.
        let highlights: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(8) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        let (group, row) = (
            painted(&output, "Meteor").unwrap(),
            painted(&output, "Meteor local Redis").unwrap(),
        );
        assert_eq!(highlights.len(), 1);
        assert!(highlights[0].contains(row.center()) && !highlights[0].contains(group.center()));
        // The keys have no other connection to go to, and Enter opens this one.
        for arrow in [egui::Key::ArrowUp, egui::Key::ArrowDown] {
            frame(&ctx, &mut switcher, &saved, key(arrow));
            assert_eq!(rows[switcher.selected], redis);
        }
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(action, Some(Action::Open(id(&saved, "Meteor local Redis"))));
        assert!(switcher.expanded.is_empty());

        // Matches in the open section and in two groups: the arrows go from one
        // connection to the next, over the groups' rows.
        let mut switcher = Switcher::new(0);
        // Opened anew, the popup is measured before it is shown and typed in.
        frame(&ctx, &mut switcher, &saved, vec![]);
        frame(&ctx, &mut switcher, &saved, typed("mysql"));
        let rows = switcher.rows(&open(&saved), &saved, &order);
        let (first, second) = (
            Row::Profile(id(&saved, "Amber local MySQL")),
            Row::Profile(id(&saved, "Meteor local MySQL")),
        );
        assert_eq!(
            rows,
            [
                Row::Open(0),
                Row::Group(amber),
                first,
                Row::Group(meteor),
                second
            ]
        );
        assert_eq!(rows[switcher.selected], Row::Open(0));
        for (arrow, expected) in [
            (egui::Key::ArrowUp, Row::Open(0)),
            (egui::Key::ArrowDown, first),
            (egui::Key::ArrowDown, second),
            (egui::Key::ArrowDown, second),
            (egui::Key::ArrowUp, first),
        ] {
            frame(&ctx, &mut switcher, &saved, key(arrow));
            assert_eq!(rows[switcher.selected], expected, "{arrow:?}");
        }
        let (action, _) = frame(&ctx, &mut switcher, &saved, key(egui::Key::Enter));
        assert_eq!(action, Some(Action::Open(id(&saved, "Amber local MySQL"))));
        frame(&ctx, &mut switcher, &saved, key(egui::Key::ArrowUp));
        assert_eq!(rows[switcher.selected], Row::Open(0));
    }

    #[test]
    fn clearing_the_search_lists_everything_again_and_keeps_the_caret() {
        let saved = saved();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        frame(&ctx, &mut switcher, &saved, vec![]);
        frame(&ctx, &mut switcher, &saved, vec![]);
        let typed = vec![egui::Event::Text("redis".into())];
        frame(&ctx, &mut switcher, &saved, typed);
        frame(&ctx, &mut switcher, &saved, key(egui::Key::ArrowDown));
        assert_eq!((switcher.search.as_str(), switcher.selected), ("redis", 1));
        // The clear button ends the search field, inside the popup's margin.
        let clear = egui::pos2(80.0 + 10.0 + WIDTH - 16.0, popup(&ctx).top() + 24.0);
        assert_eq!(click(&ctx, &mut switcher, &saved, clear), None);
        assert_eq!((switcher.search.as_str(), switcher.selected), ("", 0));
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        assert!(painted(&output, "Open (2)").is_some());
        let search = egui::Id::new("connection-switcher-search");
        assert!(ctx.memory(|memory| memory.has_focus(search)));
    }

    #[test]
    fn pointer_switches_closes_others_and_reaches_the_manager() {
        let saved = saved();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        frame(&ctx, &mut switcher, &saved, vec![]);
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        let other = painted(&output, "notes.sqlite").unwrap();
        assert_eq!(
            click(&ctx, &mut switcher, &saved, other.center()),
            Some(Action::Activate(egui::ViewportId::from_hash_of(2)))
        );
        // The close button sits at the right end of every open row but the active one.
        let close = egui::pos2(80.0 + 10.0 + WIDTH - 18.0, other.center().y);
        assert_eq!(
            click(&ctx, &mut switcher, &saved, close),
            Some(Action::Close(egui::ViewportId::from_hash_of(2)))
        );
        let active = painted(&output, "Meteor local MySQL").unwrap();
        let mark = egui::pos2(close.x, active.center().y + 10.0);
        assert_eq!(
            click(&ctx, &mut switcher, &saved, mark),
            Some(Action::Activate(egui::ViewportId::from_hash_of(1)))
        );
        // A group opens in place; its connections open or switch through the caller.
        let group = painted(&output, "Meteor").unwrap();
        assert_eq!(click(&ctx, &mut switcher, &saved, group.center()), None);
        // Its rows are listed from the next frame on, in the list's own height.
        frame(&ctx, &mut switcher, &saved, vec![]);
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        let redis = painted(&output, "Meteor local Redis").unwrap();
        assert_eq!(
            click(&ctx, &mut switcher, &saved, redis.center()),
            Some(Action::Open(id(&saved, "Meteor local Redis")))
        );
        for (label, expected) in [
            ("New", Action::New),
            ("Manage connections…", Action::Manage),
        ] {
            let button = painted(&output, label).unwrap();
            assert_eq!(
                click(&ctx, &mut switcher, &saved, button.center()),
                Some(expected)
            );
        }
        // A click on the dimmed window behind the popup closes it.
        assert_eq!(
            click(&ctx, &mut switcher, &saved, egui::pos2(900.0, 600.0)),
            Some(Action::Dismiss)
        );
    }

    /// `count` saved connections with no group, and the first `open` of them open.
    fn many(count: usize, open: usize) -> (ConnectionProfiles, Vec<OpenConnection>) {
        let mut saved = saved();
        let mut connections = Vec::new();
        for index in 0..count {
            let name = format!("Cobalt replica {index:02}");
            let profile = saved
                .add_profile(Profile::draft(
                    name.clone(),
                    ConnectionKind::SQLite {
                        path: "fixture.sqlite".into(),
                    },
                ))
                .unwrap();
            if index < open {
                connections.push(OpenConnection {
                    id: egui::ViewportId::from_hash_of(("open", index)),
                    name,
                    profile: Some(profile),
                    active: index == 0,
                });
            }
        }
        (saved, connections)
    }

    #[test]
    fn the_popup_stands_on_its_corner_and_stays_inside_the_window_at_every_size() {
        // A list of one row, one that fits, and one far longer than any window.
        for (count, open) in [(0, 0), (3, 2), (60, 12)] {
            let (saved, connections) = many(count, open);
            for size in [
                egui::vec2(960.0, 640.0),
                egui::vec2(1280.0, 820.0),
                egui::vec2(1920.0, 1200.0),
            ] {
                let case = format!("{count} saved in {size}");
                let ctx = egui::Context::default();
                crate::fonts::install(&ctx);
                let mut switcher = Switcher::new(0);
                let mut output = None;
                for _ in 0..4 {
                    output = Some(
                        sized_frame(&ctx, &mut switcher, &saved, &connections, size, vec![]).1,
                    );
                }
                let output = output.unwrap();
                let popup = popup(&ctx);
                let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
                assert_eq!(popup.left(), 80.0, "{case}");
                assert!(
                    (popup.bottom() - (size.y - 20.0)).abs() < 1.0,
                    "{case}: {popup:?}"
                );
                assert!(window.contains_rect(popup), "{case}: {popup:?}");
                assert!(popup.width() >= WIDTH + 20.0, "{case}: {popup:?}");
                // What it draws is where it says it is: the search field at its
                // top, the buttons at its bottom.
                let search = painted(&output, "Search connections…").expect("search hint");
                let manage = painted(&output, "Manage connections…").unwrap();
                assert!(
                    popup.contains_rect(search) && popup.contains_rect(manage),
                    "{case}"
                );
                assert!(search.top() - popup.top() < 30.0, "{case}");
                assert!(popup.bottom() - manage.bottom() < 30.0, "{case}");
                // A short list leaves the popup at the height it opens with at the
                // least; a long one fills the window above it and scrolls.
                assert_eq!(popup.top() < 60.0, count == 60, "{case}: {popup:?}");
                assert!(popup.height() > MIN_HEIGHT - 1.0, "{case}: {popup:?}");
                if count == 0 {
                    assert!(popup.height() < MIN_HEIGHT + 1.0, "{case}: {popup:?}");
                }
            }
        }
    }

    /// Frames until the popup has stopped asking for one at once.
    fn rest(
        ctx: &egui::Context,
        switcher: &mut Switcher,
        saved: &ConnectionProfiles,
        open: &[OpenConnection],
    ) -> egui::FullOutput {
        for _ in 0..20 {
            let (_, output) = frame_with(ctx, switcher, saved, open, vec![]);
            let viewport = &output.viewport_output[&egui::ViewportId::ROOT];
            if viewport.repaint_delay > std::time::Duration::ZERO {
                return output;
            }
        }
        panic!("the switcher keeps asking for frames");
    }

    /// Where the search field is drawn: its own rounded frame, inside the popup's.
    fn search_field(output: &egui::FullOutput) -> egui::Rect {
        fn find(shape: &egui::Shape) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(12)
                        && rect.rect.width() <= WIDTH + 1.0 =>
                {
                    Some(rect.rect)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(find),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape))
            .expect("the search field")
    }

    #[test]
    fn the_popup_keeps_the_size_it_opens_with_until_it_closes() {
        let saved = saved();
        let open = open(&saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut switcher = Switcher::new(0);
        // Measured, not shown, on the frame it opens; in place from the next.
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        assert!(painted(&output, "Manage connections…").is_none());
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        let before = popup(&ctx);
        let field = search_field(&output);
        assert!(before.contains_rect(field) && field.top() - before.top() < 20.0);
        let buttons = painted(&output, "Manage connections…").unwrap();
        assert!((before.bottom() - 780.0).abs() < 1.0, "{before:?}");
        assert!((before.height() - MIN_HEIGHT).abs() < 1.0, "{before:?}");
        // Every frame from here on has the popup, the search field and the buttons
        // exactly where the first one drew them.
        let same = |switcher: &mut Switcher, events: Vec<egui::Event>, step: &str| {
            let (action, output) = frame(&ctx, switcher, &saved, events);
            assert_eq!(action, None, "{step}");
            assert_eq!(popup(&ctx), before, "{step}");
            assert_eq!(search_field(&output), field, "{step}");
            assert_eq!(
                painted(&output, "Manage connections…").unwrap(),
                buttons,
                "{step}"
            );
            output
        };
        let group = painted(&same(&mut switcher, vec![], "at rest"), "Meteor").unwrap();
        // A search, from its first letter, and clearing it again.
        for letter in ["r", "e", "d"] {
            let typed = vec![egui::Event::Text(letter.into())];
            same(&mut switcher, typed, "typing");
            same(&mut switcher, vec![], "typed");
        }
        assert_eq!(switcher.search, "red");
        let output = same(&mut switcher, vec![], "searched");
        assert!(painted(&output, "Open (2)").is_none());
        assert!(painted(&output, "Meteor local Redis").is_some());
        switcher.search.clear();
        for _ in 0..3 {
            same(&mut switcher, vec![], "cleared");
        }
        // A group that opens, with more rows than the list has room for: they
        // scroll inside it. And closing it again.
        for round in ["opening a group", "closing it"] {
            for pressed in [true, false] {
                let pos = group.center();
                let events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ];
                same(&mut switcher, events, round);
            }
            for _ in 0..4 {
                same(&mut switcher, vec![], round);
            }
            let expanded = switcher.expanded.contains(&saved.groups[1].id);
            assert_eq!(expanded, round == "opening a group");
        }
        // Opened anew it is measured again, and comes out the same.
        let mut switcher = Switcher::new(0);
        let (_, output) = frame(&ctx, &mut switcher, &saved, vec![]);
        assert!(painted(&output, "Manage connections…").is_none());
        let output = rest(&ctx, &mut switcher, &saved, &open);
        assert_eq!(popup(&ctx), before);
        assert_eq!(search_field(&output), field);
    }

    #[test]
    fn one_letter_of_a_search_and_an_opened_group_leave_the_search_field_where_it_is() {
        // Three open connections and four collapsed groups of five: a search
        // lists every match under its group, far more rows than the popup opens on.
        let mut saved = ConnectionProfiles::default();
        let mut open = Vec::new();
        for group in ["Acme", "Apex", "Atlas", "Cobalt"] {
            let id = saved.add_group(group.into()).unwrap();
            for index in 0..5 {
                let name = format!("{group} replica {index}");
                let mut profile = Profile::draft(
                    name.clone(),
                    ConnectionKind::SQLite {
                        path: "fixture.sqlite".into(),
                    },
                );
                profile.group = Some(id);
                let profile = saved.add_profile(profile).unwrap();
                if index == 0 && open.len() < 3 {
                    open.push(OpenConnection {
                        id: egui::ViewportId::from_hash_of(("open", group)),
                        name,
                        profile: Some(profile),
                        active: open.is_empty(),
                    });
                }
            }
        }
        for size in [egui::vec2(1280.0, 820.0), egui::vec2(1920.0, 1200.0)] {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let mut switcher = Switcher::new(0);
            sized_frame(&ctx, &mut switcher, &saved, &open, size, vec![]);
            let (_, output) = sized_frame(&ctx, &mut switcher, &saved, &open, size, vec![]);
            let (before, field) = (popup(&ctx), search_field(&output));
            let buttons = painted(&output, "Manage connections…").unwrap();
            let group = painted(&output, "Cobalt").expect("a collapsed group");
            assert!(painted(&output, "Cobalt replica 3").is_none());
            // The window has room for more, and the popup does not take it later.
            assert!(before.top() > 200.0, "{size}: {before:?}");
            let same = |switcher: &mut Switcher, events: Vec<egui::Event>, step: &str| {
                let (_, output) = sized_frame(&ctx, switcher, &saved, &open, size, events);
                assert_eq!(popup(&ctx), before, "{size}, {step}");
                assert_eq!(search_field(&output), field, "{size}, {step}");
                assert_eq!(
                    painted(&output, "Manage connections…").unwrap(),
                    buttons,
                    "{size}, {step}"
                );
                output
            };
            // Expanding a group by a click on its row.
            for pressed in [true, false] {
                let pos = group.center();
                let events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ];
                same(&mut switcher, events, "opening a group");
            }
            for _ in 0..4 {
                same(&mut switcher, vec![], "a group open");
            }
            assert_eq!(switcher.expanded.len(), 1, "{size}");
            // One letter that every connection's name has.
            let mut switcher = Switcher::new(0);
            sized_frame(&ctx, &mut switcher, &saved, &open, size, vec![]);
            let (_, output) = sized_frame(&ctx, &mut switcher, &saved, &open, size, vec![]);
            assert_eq!(
                (popup(&ctx), search_field(&output)),
                (before, field),
                "{size}"
            );
            let output = same(
                &mut switcher,
                vec![egui::Event::Text("e".into())],
                "one letter",
            );
            assert_eq!(switcher.search, "e");
            assert!(painted(&output, "Open (3)").is_some(), "{size}");
            for _ in 0..4 {
                same(&mut switcher, vec![], "one letter typed");
            }
            let rows = switcher.rows(&open, &saved, &order(&saved, &groups_first()));
            assert_eq!(rows.len(), 3 + 4 + 20, "{size}");
        }
    }
}
