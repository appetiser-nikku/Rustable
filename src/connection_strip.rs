//! The strip of open connections down the left edge of the window.
use super::SessionWindow;
use crate::{
    connection_profiles::{ConnectionProfiles, GroupId, ListSection},
    connector_catalog::Connector,
};
use eframe::egui;

const TEXT_WIDTH: f32 = 68.0;
const ICON_WIDTH: f32 = 48.0;
const ADD_HEIGHT: f32 = 44.0;
const UNSAVED_HINT: &str = "This connection is not saved in the manager.";

pub(super) struct Tile {
    pub(super) id: egui::ViewportId,
    /// Position in `SessionWindows::windows`, which keeps each group's own order.
    pub(super) index: usize,
    pub(super) name: String,
    label: String,
    pub(super) group: Option<GroupId>,
    rank: usize,
    logo: Option<Connector>,
    pub(super) failed: bool,
    /// Asked for and not yet connected, or failed.
    connecting: bool,
    saved: bool,
    queries: bool,
    connected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Activate(egui::ViewportId),
    Switcher,
    NewQuery(egui::ViewportId),
    Reconnect(egui::ViewportId),
    Edit(egui::ViewportId),
    /// Swap two connections, by their positions in `SessionWindows::windows`.
    Move(usize, usize),
    Close(egui::ViewportId),
    CloseOthers(egui::ViewportId),
    CloseGroup(GroupId),
    IconsOnly(bool),
}

/// Open connections in strip order: one group's tiles sit together, and the groups
/// and the connections with no group, each under its own name, follow the manager
/// list's order: `order` is that list's sections, as the manager keeps them.
pub(super) fn tiles(
    windows: &[SessionWindow],
    saved: &ConnectionProfiles,
    order: &[ListSection],
) -> Vec<Tile> {
    let section = |group: Option<GroupId>| {
        order
            .iter()
            .position(|section| section.group == group)
            .unwrap_or(order.len())
    };
    let mut tiles: Vec<_> = windows
        .iter()
        .enumerate()
        .filter(|(_, window)| !window.closed)
        .map(|(index, window)| {
            let profile = window.profile_id().and_then(|id| saved.profile(id));
            let group = profile
                .and_then(|profile| profile.group)
                .and_then(|id| saved.groups.iter().position(|group| group.id == id));
            let app = window.app.as_deref();
            Tile {
                id: window.id,
                index,
                name: window.title.clone(),
                label: group.map_or_else(
                    || window.title.clone(),
                    |group| saved.groups[group].name.clone(),
                ),
                group: group.map(|group| saved.groups[group].id),
                rank: section(group.map(|group| saved.groups[group].id)),
                logo: profile.map(|profile| Connector::for_connection(&profile.connection)),
                failed: window.failed(),
                connecting: window.request.is_some()
                    || app.is_some_and(|app| !app.has_connection() && app.close_work_blocked()),
                saved: profile.is_some(),
                queries: app.is_some_and(|app| app.has_query_tabs()),
                connected: app.is_some_and(|app| app.has_connection()),
            }
        })
        .collect();
    tiles.sort_by_key(|tile| tile.rank);
    tiles
}

/// The tile a Move up or Move down swaps with: its neighbour in the same group.
fn neighbour(tiles: &[Tile], position: usize, down: bool) -> Option<&Tile> {
    let other = if down {
        position + 1
    } else {
        position.checked_sub(1)?
    };
    tiles
        .get(other)
        .filter(|other| other.rank == tiles[position].rank)
}

fn starts_group(tiles: &[Tile], position: usize) -> bool {
    position > 0
        && (tiles[position].group.is_none() || tiles[position].group != tiles[position - 1].group)
}

fn label_galley(
    ui: &egui::Ui,
    label: &str,
    width: f32,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        label.to_owned(),
        egui::FontId::proportional(11.0),
        color,
        width,
    );
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn tile(ui: &mut egui::Ui, tile: &Tile, showing: bool, icons_only: bool) -> egui::Response {
    let width = ui.available_width();
    let color = if showing {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let label = (!icons_only).then(|| label_galley(ui, &tile.label, width - 10.0, color));
    let height = label.as_ref().map_or(40.0, |label| 44.0 + label.size().y);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    if showing || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(3.0, 0.0)),
            8.0,
            if showing {
                ui.visuals().widgets.inactive.weak_bg_fill
            } else {
                ui.visuals().faint_bg_color
            },
        );
    }
    let center = egui::pos2(rect.center().x, rect.top() + 20.0);
    if tile.failed {
        let warning = ui.visuals().error_fg_color;
        ui.painter()
            .circle_filled(center, 13.0, warning.gamma_multiply(0.2));
        crate::icons::paint(ui.painter(), center, "circle-alert", 16.0, warning);
    } else if let Some(logo) = tile.logo {
        ui.painter()
            .circle_filled(center, 13.0, egui::Color32::from_rgb(244, 241, 234));
        logo.paint_logo(
            ui,
            egui::Rect::from_center_size(center, egui::vec2(18.0, 18.0)),
        );
    } else {
        crate::icons::paint(ui.painter(), center, "database", 18.0, color);
    }
    if tile.connecting && !tile.failed {
        // Held back until it is connected. A still mark: nothing to animate, so a
        // connection that is not on screen asks for no frames while it waits.
        ui.painter().circle_filled(
            center,
            13.5,
            ui.visuals().extreme_bg_color.gamma_multiply(0.6),
        );
    }
    if let Some(label) = label {
        ui.painter()
            .galley(egui::pos2(rect.center().x, rect.top() + 37.0), label, color);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            showing,
            &tile.name,
        )
    });
    response.on_hover_ui(|ui| {
        // Built only while the pointer rests on the tile.
        ui.label(if tile.failed {
            format!("{} · not connected", tile.name)
        } else if tile.connecting {
            format!("{} · connecting…", tile.name)
        } else {
            tile.name.clone()
        });
    })
}

fn menu(
    ui: &mut egui::Ui,
    tiles: &[Tile],
    position: usize,
    icons_only: bool,
    action: &mut Option<Action>,
) {
    let tile = &tiles[position];
    let mut choose = |ui: &mut egui::Ui, chosen: Action| {
        *action = Some(chosen);
        ui.close();
    };
    ui.set_min_width(200.0);
    crate::controls::section_label(ui, &tile.name);
    if tile.queries
        && ui
            .add_enabled(tile.connected, egui::Button::new("New query"))
            .on_disabled_hover_text("Available once it is connected.")
            .clicked()
    {
        choose(ui, Action::NewQuery(tile.id));
    }
    // A failed connection can always be tried again, saved or not.
    if ui
        .add_enabled(tile.saved || tile.failed, egui::Button::new("Reconnect"))
        .on_disabled_hover_text(UNSAVED_HINT)
        .clicked()
    {
        choose(ui, Action::Reconnect(tile.id));
    }
    if ui
        .add_enabled(tile.saved, egui::Button::new("Edit connection…"))
        .on_disabled_hover_text(UNSAVED_HINT)
        .clicked()
    {
        choose(ui, Action::Edit(tile.id));
    }
    ui.separator();
    for (label, down) in [("Move up", false), ("Move down", true)] {
        let other = neighbour(tiles, position, down);
        if ui
            .add_enabled(other.is_some(), egui::Button::new(label))
            .on_disabled_hover_text("Tiles move among the others of their group.")
            .clicked()
            && let Some(other) = other
        {
            choose(ui, Action::Move(tile.index, other.index));
        }
    }
    ui.separator();
    if ui.button("Close").clicked() {
        choose(ui, Action::Close(tile.id));
    }
    if ui
        .add_enabled(tiles.len() > 1, egui::Button::new("Close the others"))
        .on_disabled_hover_text("No other connection is open.")
        .clicked()
    {
        choose(ui, Action::CloseOthers(tile.id));
    }
    if let Some(group) = tile.group
        && ui.button(format!("Close all in {}", tile.label)).clicked()
    {
        choose(ui, Action::CloseGroup(group));
    }
    ui.separator();
    crate::controls::section_label(ui, "SHOW");
    if crate::controls::menu_check(ui, !icons_only, "Icons and text").clicked() {
        choose(ui, Action::IconsOnly(false));
    }
    if crate::controls::menu_check(ui, icons_only, "Icons only").clicked() {
        choose(ui, Action::IconsOnly(true));
    }
}

/// Draw the strip. Call before any other panel so it takes the window's full height.
pub(super) fn show(
    ctx: &egui::Context,
    tiles: &[Tile],
    showing: Option<egui::ViewportId>,
    icons_only: bool,
    locked: bool,
) -> Option<Action> {
    let mut action = None;
    // The tile of the connection on screen is scrolled into view on the frame that
    // connection changes or another opens, and on no other: the wheel is the user's.
    let reveal = ctx.data_mut(|data| {
        let last = data.get_temp_mut_or_default::<(Option<egui::ViewportId>, usize)>(
            egui::Id::new("connection-strip-revealed"),
        );
        let changed = showing.is_some() && (showing != last.0 || tiles.len() > last.1);
        *last = (showing, tiles.len());
        changed
    });
    egui::SidePanel::left("connection-strip")
        .exact_width(if icons_only { ICON_WIDTH } else { TEXT_WIDTH })
        .resizable(false)
        .frame(egui::Frame::new().fill(ctx.style().visuals.extreme_bg_color))
        .show(ctx, |ui| {
            if locked {
                // The AI working bar owns the window until Stop, as it does the database rail.
                ui.visuals_mut().disabled_alpha = 0.82;
                ui.disable();
            }
            let full = ui.max_rect();
            let add = egui::Rect::from_min_max(
                egui::pos2(full.left(), full.bottom() - ADD_HEIGHT),
                full.max,
            );
            let list = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), add.top()));
            // Whether tiles are scrolled out past the list's top, and its bottom.
            let mut hidden = (false, false);
            ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
                // A scroll area draws a little past its own edges. The tiles stop
                // exactly where the add button's space begins.
                ui.set_clip_rect(list.intersect(ui.clip_rect()));
                let scroll = egui::ScrollArea::vertical()
                    .id_salt("connection-strip-tiles")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(4.0);
                        for (position, tile_data) in tiles.iter().enumerate() {
                            if starts_group(tiles, position) {
                                ui.add_space(8.0);
                            }
                            let response =
                                tile(ui, tile_data, showing == Some(tile_data.id), icons_only);
                            if reveal && showing == Some(tile_data.id) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                action = Some(Action::Activate(tile_data.id));
                            }
                            response.context_menu(|ui| {
                                menu(ui, tiles, position, icons_only, &mut action);
                            });
                        }
                        ui.add_space(4.0);
                    });
                let offset = scroll.state.offset.y;
                hidden = (
                    offset > 0.5,
                    offset + scroll.inner_rect.height() < scroll.content_size.y - 0.5,
                );
            });
            // A hairline on each edge that tiles are scrolled out past.
            let divider = ui.visuals().widgets.noninteractive.bg_stroke;
            if hidden.0 {
                ui.painter()
                    .hline(list.x_range(), list.top() + 0.5, divider);
            }
            if hidden.1 {
                ui.painter()
                    .hline(list.x_range(), list.bottom() - 0.5, divider);
            }
            let response = ui.put(add, |ui: &mut egui::Ui| {
                crate::icons::button(
                    ui,
                    "plus",
                    egui::Vec2::splat(crate::icons::TOOLBAR_GROUP_HEIGHT),
                    false,
                )
            });
            // The shared button reads "Add"; say what this one adds.
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    ui.is_enabled(),
                    "Open a connection",
                )
            });
            let response = response.on_hover_ui(|ui| {
                ui.label(format!(
                    "Open a connection · {}",
                    crate::icons::shortcut(ctx, false, "N")
                ));
            });
            if response.clicked() {
                action = Some(Action::Switcher);
            }
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_profiles::{ConnectionKind, ListOptions, ListView, Profile};

    /// The strip's tiles under the order a list with these options has.
    fn tiles(
        windows: &[SessionWindow],
        saved: &ConnectionProfiles,
        options: &ListOptions,
    ) -> Vec<Tile> {
        let order = ListView::default().sections(saved, options);
        super::tiles(windows, saved, &order)
    }

    fn saved() -> (ConnectionProfiles, Vec<Profile>) {
        let mut saved = ConnectionProfiles::default();
        let first = saved.add_group("Amber".into()).unwrap();
        let second = saved.add_group("Meteor".into()).unwrap();
        for (name, group) in [
            ("Scratch", None),
            ("Meteor MySQL", Some(second)),
            ("Amber MySQL", Some(first)),
            ("Meteor Redis", Some(second)),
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
        let profiles = saved.profiles.clone();
        (saved, profiles)
    }

    fn open(profile: Option<&Profile>, title: &str, id: u64) -> SessionWindow {
        let mut window = super::super::launcher_tests::test_window();
        window.id = egui::ViewportId::from_hash_of(id);
        window.title = title.into();
        window.profile = profile.map(|profile| profile.id);
        window.request = Some(super::super::WindowRequest {
            recover_sql: false,
            identity: profile.map(crate::app::ProfileIdentity::from),
            title: title.into(),
            connection: super::super::WindowConnection::Demo,
        });
        window
    }

    #[test]
    fn tiles_cluster_by_group_in_saved_order_and_ungrouped_show_their_own_name() {
        let (saved, profiles) = saved();
        // Opened in an order that interleaves the groups.
        let windows = vec![
            open(Some(&profiles[0]), "Scratch", 1),
            open(Some(&profiles[1]), "Meteor MySQL", 2),
            open(None, "notes.sqlite", 3),
            open(Some(&profiles[2]), "Amber MySQL", 4),
            open(Some(&profiles[3]), "Meteor Redis", 5),
        ];
        // Groups first, as the manager list shows them with that option on.
        let mut options = ListOptions {
            groups_first: true,
            ..Default::default()
        };
        let tiles = tiles(&windows, &saved, &options);
        let labels: Vec<_> = tiles.iter().map(|tile| tile.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Amber", "Meteor", "Meteor", "Scratch", "notes.sqlite"]
        );
        let names: Vec<_> = tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Amber MySQL",
                "Meteor MySQL",
                "Meteor Redis",
                "Scratch",
                "notes.sqlite"
            ]
        );
        // Extra space separates groups, and every ungrouped connection stands alone.
        let gaps: Vec<_> = (0..tiles.len())
            .map(|position| starts_group(&tiles, position))
            .collect();
        assert_eq!(gaps, [false, true, false, true, true]);
        assert!(tiles[0].saved && !tiles[4].saved);
        assert!(tiles[4].logo.is_none() && tiles[4].group.is_none());
        // The list's own default puts the connections with no group above the groups.
        options.groups_first = false;
        let names = |options: &ListOptions| -> Vec<String> {
            self::tiles(&windows, &saved, options)
                .into_iter()
                .map(|tile| tile.name)
                .collect()
        };
        assert_eq!(
            names(&options),
            [
                "Scratch",
                "notes.sqlite",
                "Amber MySQL",
                "Meteor MySQL",
                "Meteor Redis"
            ]
        );
        // Sorted by name the groups trade places when their names say so; inside a
        // group the strip keeps its own order, which Move up and Move down edit.
        let mut renamed = saved.clone();
        renamed.groups[0].name = "Zenith".into();
        options.sort = crate::connection_profiles::ListSort::Name;
        assert_eq!(
            self::tiles(&windows, &renamed, &options)
                .into_iter()
                .map(|tile| tile.name)
                .collect::<Vec<_>>(),
            [
                "Scratch",
                "notes.sqlite",
                "Meteor MySQL",
                "Meteor Redis",
                "Amber MySQL"
            ]
        );
    }

    #[test]
    fn a_connection_that_did_not_connect_shows_the_warning_mark() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let (saved, _) = saved();
        let mut connecting = open(None, "Connecting", 1);
        connecting.request = None;
        // The demo's first load stays pending until the UI polls its reply.
        connecting.app = Some(Box::new(crate::app::Rustable::new_demo(&cc)));
        // Its folder does not exist, so the file cannot be opened.
        let directory = tempfile::tempdir().unwrap();
        let mut unreachable = crate::app::Rustable::new(&cc).new_window(
            &ctx,
            super::super::WindowRequest {
                recover_sql: false,
                identity: None,
                title: "Unreachable".into(),
                connection: super::super::WindowConnection::Sqlite(
                    directory.path().join("missing").join("shop.db"),
                ),
            },
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while unreachable.close_work_blocked() {
            assert!(std::time::Instant::now() < deadline, "worker timed out");
            unreachable.poll_with_notifications(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(unreachable.connection_unreachable());
        let mut failed = open(None, "Unreachable", 2);
        failed.request = None;
        failed.app = Some(Box::new(unreachable));
        let waiting = open(None, "Not started", 3);
        // A workspace that never tried to connect has not failed either.
        let mut idle = open(None, "Idle", 4);
        idle.request = None;
        idle.app = Some(Box::new(crate::app::Rustable::new(&cc)));
        let tiles = tiles(
            &[connecting, failed, waiting, idle],
            &saved,
            &ListOptions::default(),
        );
        let marks: Vec<_> = tiles.iter().map(|tile| tile.failed).collect();
        assert_eq!(marks, [false, true, false, false]);
        // Waiting to start or still connecting is a state of its own, not a failure.
        let waiting: Vec<_> = tiles.iter().map(|tile| tile.connecting).collect();
        assert_eq!(waiting, [true, false, true, false]);
        // New query is offered for SQL connections, and only once connected.
        assert!(tiles[1].queries && !tiles[1].connected);
    }

    #[test]
    fn move_stays_inside_the_group_and_swaps_the_two_windows() {
        let (saved, profiles) = saved();
        let mut windows = vec![
            open(Some(&profiles[1]), "Meteor MySQL", 1),
            open(Some(&profiles[2]), "Amber MySQL", 2),
            open(Some(&profiles[3]), "Meteor Redis", 3),
        ];
        let order = tiles(&windows, &saved, &ListOptions::default());
        // Amber is alone in its group; Meteor's two tiles can only trade places.
        assert!(neighbour(&order, 0, false).is_none() && neighbour(&order, 0, true).is_none());
        assert!(neighbour(&order, 1, false).is_none());
        let other = neighbour(&order, 1, true).unwrap();
        assert_eq!(other.name, "Meteor Redis");
        assert!(neighbour(&order, 2, true).is_none());
        let (from, to) = (order[1].index, other.index);
        windows.swap(from, to);
        let names: Vec<_> = tiles(&windows, &saved, &ListOptions::default())
            .into_iter()
            .map(|tile| tile.name)
            .collect();
        assert_eq!(names, ["Amber MySQL", "Meteor Redis", "Meteor MySQL"]);
    }

    #[test]
    fn long_labels_take_two_lines_and_then_an_ellipsis() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let short = label_galley(ui, "Meteor", 58.0, egui::Color32::WHITE);
                assert_eq!(short.rows.len(), 1);
                assert!(!short.elided);
                let two = label_galley(ui, "Apex Data Ledger", 58.0, egui::Color32::WHITE);
                assert_eq!(two.rows.len(), 2);
                assert!(!two.elided);
                let long = label_galley(
                    ui,
                    "Borealis internal reporting warehouse",
                    58.0,
                    egui::Color32::WHITE,
                );
                assert_eq!(long.rows.len(), 2);
                assert!(long.elided);
            });
        });
    }

    fn strip_frame(
        ctx: &egui::Context,
        tiles: &[Tile],
        icons_only: bool,
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let showing = tiles.first().map(|tile| tile.id);
        showing_frame(ctx, tiles, showing, icons_only, events)
    }

    /// A frame of the strip with `showing` as the connection on screen.
    fn showing_frame(
        ctx: &egui::Context,
        tiles: &[Tile],
        showing: Option<egui::ViewportId>,
        icons_only: bool,
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 300.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| action = show(ctx, tiles, showing, icons_only, false),
        );
        (action, output)
    }

    fn click(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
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

    /// Every shape of the frame, with the clip it is painted under.
    fn clipped_shapes(output: &egui::FullOutput) -> Vec<(egui::Rect, &egui::Shape)> {
        fn flatten<'a>(
            clip: egui::Rect,
            shape: &'a egui::Shape,
            found: &mut Vec<(egui::Rect, &'a egui::Shape)>,
        ) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| flatten(clip, shape, found))
                }
                shape => found.push((clip, shape)),
            }
        }
        let mut found = Vec::new();
        for clipped in &output.shapes {
            flatten(clipped.clip_rect, &clipped.shape, &mut found);
        }
        found
    }

    /// Where the strip's hairlines are drawn.
    fn hairlines(output: &egui::FullOutput) -> Vec<f32> {
        clipped_shapes(output)
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::LineSegment { points, .. }
                    if points[0].y == points[1].y
                        && points[0].x == 0.0
                        && points[1].x == TEXT_WIDTH =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect()
    }

    /// The wheel turned over the tiles, and the frames the scroll takes to come to rest.
    fn wheel(ctx: &egui::Context, tiles: &[Tile], delta: f32) -> egui::FullOutput {
        wheel_showing(ctx, tiles, tiles.first().map(|tile| tile.id), delta)
    }

    fn wheel_showing(
        ctx: &egui::Context,
        tiles: &[Tile],
        showing: Option<egui::ViewportId>,
        delta: f32,
    ) -> egui::FullOutput {
        showing_frame(
            ctx,
            tiles,
            showing,
            false,
            vec![
                egui::Event::PointerMoved(egui::pos2(TEXT_WIDTH * 0.5, 100.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..60 {
            showing_frame(ctx, tiles, showing, false, vec![]);
        }
        showing_frame(ctx, tiles, showing, false, vec![]).1
    }

    /// Frames with `showing` on screen until the strip asks for no more.
    fn settled(
        ctx: &egui::Context,
        tiles: &[Tile],
        showing: Option<egui::ViewportId>,
    ) -> egui::FullOutput {
        for _ in 0..120 {
            let (_, output) = showing_frame(ctx, tiles, showing, false, vec![]);
            let viewport = &output.viewport_output[&egui::ViewportId::ROOT];
            if viewport.repaint_delay == std::time::Duration::MAX {
                return output;
            }
        }
        panic!("the strip keeps asking for frames");
    }

    /// The tile of the connection on screen, found by its highlight.
    fn shown_tile(ctx: &egui::Context, output: &egui::FullOutput) -> egui::Rect {
        let fill = ctx.style().visuals.widgets.inactive.weak_bg_fill;
        clipped_shapes(output)
            .into_iter()
            .find_map(|(_, shape)| match shape {
                egui::Shape::Rect(rect)
                    if rect.fill == fill && rect.rect.width() == TEXT_WIDTH - 6.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("the highlight of the tile on screen")
    }

    #[test]
    fn the_strip_scrolls_to_the_connection_on_screen_only_when_it_changes() {
        let (saved, _) = saved();
        // More tiles than a 300 point window can show.
        let mut windows: Vec<_> = (0..12)
            .map(|id| open(None, &format!("Tile {id:02}"), id))
            .collect();
        let tiles = tiles(&windows, &saved, &ListOptions::default());
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let fold = 300.0 - ADD_HEIGHT;
        let in_view = |tile: egui::Rect| tile.top() >= 0.0 && tile.bottom() <= fold;
        let output = settled(&ctx, &tiles, Some(tiles[0].id));
        assert!(in_view(shown_tile(&ctx, &output)));
        // Switching to a connection below the fold brings its whole tile into view,
        // and the strip then comes to rest.
        let below = Some(tiles[9].id);
        let (_, output) = showing_frame(&ctx, &tiles, below, false, vec![]);
        assert!(shown_tile(&ctx, &output).top() > fold);
        let output = settled(&ctx, &tiles, below);
        let tile = shown_tile(&ctx, &output);
        assert!(in_view(tile), "{tile:?}");
        // The wheel then takes the tile out of view, and it is left there.
        let output = wheel_showing(&ctx, &tiles, below, 5000.0);
        let scrolled = shown_tile(&ctx, &output);
        assert!(scrolled.top() > fold, "{scrolled:?}");
        let output = settled(&ctx, &tiles, below);
        assert_eq!(shown_tile(&ctx, &output), scrolled);
        // Back to one above the fold of a strip scrolled to its end.
        wheel_showing(&ctx, &tiles, below, -5000.0);
        let above = Some(tiles[1].id);
        let (_, output) = showing_frame(&ctx, &tiles, above, false, vec![]);
        assert!(shown_tile(&ctx, &output).bottom() < 0.0);
        let output = settled(&ctx, &tiles, above);
        let tile = shown_tile(&ctx, &output);
        assert!(in_view(tile), "{tile:?}");
        // A connection that opens takes the last place and the screen.
        windows.push(open(None, "Tile 12", 12));
        let tiles = self::tiles(&windows, &saved, &ListOptions::default());
        let opened = Some(tiles[12].id);
        let output = settled(&ctx, &tiles, opened);
        let tile = shown_tile(&ctx, &output);
        assert!(in_view(tile), "{tile:?}");
        // One that opens behind the connection on screen keeps that one in view.
        wheel_showing(&ctx, &tiles, opened, 5000.0);
        windows.push(open(None, "Tile 13", 13));
        let tiles = self::tiles(&windows, &saved, &ListOptions::default());
        let output = settled(&ctx, &tiles, opened);
        let tile = shown_tile(&ctx, &output);
        assert!(in_view(tile), "{tile:?}");
        // The manager on screen has no tile to show, and moves nothing.
        let output = wheel_showing(&ctx, &tiles, None, 5000.0);
        assert_eq!(hairlines(&output), [fold - 0.5]);
        let output = settled(&ctx, &tiles, None);
        assert_eq!(hairlines(&output), [fold - 0.5]);
    }

    #[test]
    fn tiles_are_cut_off_at_the_add_button_under_a_hairline() {
        let (saved, _) = saved();
        // More tiles than a 300 point window can show. Each did not connect, so
        // each draws the warning's disc.
        let windows: Vec<_> = (0..12)
            .map(|id| open(None, &format!("Tile {id:02}"), id))
            .collect();
        let mut tiles = tiles(&windows, &saved, &ListOptions::default());
        for tile in &mut tiles {
            tile.failed = true;
        }
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        strip_frame(&ctx, &tiles, false, vec![]);
        let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
        let fold = 300.0 - ADD_HEIGHT;
        // Nothing a tile paints is let out over the add button, or over the window's edge.
        let cut_off = |output: &egui::FullOutput| {
            let mut painted = 0;
            for (clip, shape) in clipped_shapes(output) {
                let tile = match shape {
                    egui::Shape::Circle(_) => true,
                    // A tile's own name; its hover text says more and floats above.
                    egui::Shape::Text(text) => {
                        tiles.iter().any(|tile| tile.label == text.galley.text())
                    }
                    _ => false,
                };
                if tile {
                    painted += 1;
                    assert!(clip.top() >= 0.0 && clip.bottom() <= fold, "{clip:?}");
                }
            }
            // A disc and a name for every tile, in view or not.
            assert_eq!(painted, 24);
        };
        cut_off(&output);
        // At the top of the list only the tiles below the fold are marked.
        assert_eq!(hairlines(&output), [fold - 0.5]);
        let output = wheel(&ctx, &tiles, -150.0);
        cut_off(&output);
        assert_eq!(hairlines(&output), [0.5, fold - 0.5]);
        let output = wheel(&ctx, &tiles, -5000.0);
        cut_off(&output);
        assert_eq!(hairlines(&output), [0.5]);
        // A strip that shows all its tiles has no hairline.
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        strip_frame(&ctx, &tiles[..2], false, vec![]);
        let (_, output) = strip_frame(&ctx, &tiles[..2], false, vec![]);
        assert!(hairlines(&output).is_empty());
    }

    #[test]
    fn reconnect_is_offered_to_a_failed_connection_that_has_no_saved_profile() {
        let (saved, _) = saved();
        for (failed, offered) in [(true, true), (false, false)] {
            let windows = [open(None, "notes.sqlite", 1)];
            let mut tiles = tiles(&windows, &saved, &ListOptions::default());
            tiles[0].failed = failed;
            assert!(!tiles[0].saved);
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
            let tile = painted(&output, "notes.sqlite").unwrap().center();
            for pressed in [true, false] {
                strip_frame(
                    &ctx,
                    &tiles,
                    false,
                    click(tile, egui::PointerButton::Secondary, pressed),
                );
            }
            let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
            let item = painted(&output, "Reconnect").unwrap().center();
            let mut action = None;
            for pressed in [true, false] {
                action = strip_frame(
                    &ctx,
                    &tiles,
                    false,
                    click(item, egui::PointerButton::Primary, pressed),
                )
                .0
                .or(action);
            }
            assert_eq!(
                action,
                offered.then_some(Action::Reconnect(tiles[0].id)),
                "failed: {failed}"
            );
        }
    }

    #[test]
    fn strip_switches_on_click_keeps_add_pinned_and_offers_the_tile_menu() {
        let (saved, profiles) = saved();
        // More tiles than a 300 point window can show.
        let windows: Vec<_> = (0..12)
            .map(|id| open(Some(&profiles[1 + (id as usize % 3)]), "Connection", id))
            .collect();
        let tiles = tiles(&windows, &saved, &ListOptions::default());
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
        let first = painted(&output, "Amber").expect("group name under the icon");
        assert!(first.center().x < TEXT_WIDTH);
        // The second tile belongs to the same group, one tile further down.
        let second = first.center() + egui::vec2(0.0, 60.0);
        let mut action = None;
        for pressed in [true, false] {
            action = strip_frame(
                &ctx,
                &tiles,
                false,
                click(second, egui::PointerButton::Primary, pressed),
            )
            .0;
        }
        assert_eq!(action, Some(Action::Activate(tiles[1].id)));
        // The add button stays at the bottom although the tiles overflow.
        let add = egui::pos2(TEXT_WIDTH * 0.5, 300.0 - ADD_HEIGHT * 0.5);
        for pressed in [true, false] {
            action = strip_frame(
                &ctx,
                &tiles,
                false,
                click(add, egui::PointerButton::Primary, pressed),
            )
            .0;
        }
        assert_eq!(action, Some(Action::Switcher));
        for pressed in [true, false] {
            strip_frame(
                &ctx,
                &tiles,
                false,
                click(first.center(), egui::PointerButton::Secondary, pressed),
            );
        }
        let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
        for item in [
            "Reconnect",
            "Edit connection…",
            "Move up",
            "Move down",
            "Close",
            "Close the others",
            "Close all in Amber",
            "Icons and text",
            "Icons only",
        ] {
            assert!(painted(&output, item).is_some(), "missing menu item {item}");
        }
        // The menu's headings are section labels, at the size shared with the lists.
        let headings: Vec<_> = clipped_shapes(&output)
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::Text(text) if ["Connection", "SHOW"].contains(&text.galley.text()) => {
                    Some(text.galley.job.sections[0].format.font_id.size)
                }
                _ => None,
            })
            .collect();
        assert_eq!(headings, [crate::controls::SECTION_LABEL_SIZE; 2]);
        let choice = painted(&output, "Icons only").unwrap().center();
        for pressed in [true, false] {
            action = strip_frame(
                &ctx,
                &tiles,
                false,
                click(choice, egui::PointerButton::Primary, pressed),
            )
            .0;
        }
        assert_eq!(action, Some(Action::IconsOnly(true)));
        // Icons only drops the names and narrows the strip.
        let (_, output) = strip_frame(&ctx, &tiles, true, vec![]);
        assert!(painted(&output, "Amber").is_none());
    }
}
