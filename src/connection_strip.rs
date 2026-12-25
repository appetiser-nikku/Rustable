//! The strip of open connections down the left edge of the window.
use super::SessionWindow;
use crate::{
    connection_profiles::{ConnectionProfiles, GroupId},
    connector_catalog::Connector,
};
use eframe::egui;

const TEXT_WIDTH: f32 = 68.0;
const ICON_WIDTH: f32 = 48.0;
const ADD_HEIGHT: f32 = 44.0;
const UNSAVED_HINT: &str = "This connection is not saved in the manager.";

pub(super) struct Tile {
    pub(super) id: egui::ViewportId,
    /// Position in `SessionWindows::windows`, which is the strip's order.
    pub(super) index: usize,
    pub(super) name: String,
    label: String,
    pub(super) group: Option<GroupId>,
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
    /// Take the connection at the first position in `SessionWindows::windows` and
    /// put it at the second.
    Move(usize, usize),
    Close(egui::ViewportId),
    CloseOthers(egui::ViewportId),
    IconsOnly(bool),
}

/// Open connections in strip order, which is the order they were opened in until
/// a tile is moved: the order of `windows`. A grouped connection shows its
/// group's name, one with no group its own.
pub(super) fn tiles(windows: &[SessionWindow], saved: &ConnectionProfiles) -> Vec<Tile> {
    windows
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
                logo: profile.map(|profile| Connector::for_connection(&profile.connection)),
                failed: window.failed(),
                connecting: window.request.is_some()
                    || app.is_some_and(|app| !app.has_connection() && app.close_work_blocked()),
                saved: profile.is_some(),
                queries: app.is_some_and(|app| app.has_query_tabs()),
                connected: app.is_some_and(|app| app.has_connection()),
            }
        })
        .collect()
}

/// The tile a Move up or Move down takes the place of.
fn neighbour(tiles: &[Tile], position: usize, down: bool) -> Option<&Tile> {
    tiles.get(if down {
        position + 1
    } else {
        position.checked_sub(1)?
    })
}

fn starts_group(tiles: &[Tile], position: usize) -> bool {
    position > 0
        && (tiles[position].group.is_none() || tiles[position].group != tiles[position - 1].group)
}

/// One line, cut short with an ellipsis where the name does not fit.
fn label_galley(
    ui: &egui::Ui,
    label: &str,
    width: f32,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        egui::FontId::proportional(11.0),
        color,
    );
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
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
    let label = (!icons_only).then(|| label_galley(ui, &tile.label, width - 8.0, color));
    let height = label.as_ref().map_or(40.0, |label| 44.0 + label.size().y);
    // A click shows the connection; a drag moves its tile along the strip.
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
    if showing || response.hovered() || response.has_focus() || response.dragged() {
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
    // The hover names the connection. A group's name that was cut short here is
    // given under it.
    let mut group = None;
    if let Some(label) = label {
        group = (label.elided && tile.label != tile.name).then_some(tile.label.as_str());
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
        if let Some(group) = group {
            ui.weak(group);
        }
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
    for (label, down, hint) in [
        ("Move up", false, "This one is already first."),
        ("Move down", true, "This one is already last."),
    ] {
        let other = neighbour(tiles, position, down);
        if ui
            .add_enabled(other.is_some(), egui::Button::new(label))
            .on_disabled_hover_text(hint)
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
                        let pointer = ui.ctx().pointer_interact_pos();
                        // The tile being dragged, and whether it was let go this frame.
                        let mut dragged = None;
                        // The first tile whose middle is below the pointer, and the
                        // middle of the gap above it. None is past the last tile.
                        let mut gap = None;
                        let mut end = ui.cursor().top();
                        for (position, tile_data) in tiles.iter().enumerate() {
                            if starts_group(tiles, position) {
                                ui.add_space(8.0);
                            }
                            let response =
                                tile(ui, tile_data, showing == Some(tile_data.id), icons_only);
                            if gap.is_none()
                                && pointer
                                    .is_some_and(|pointer| pointer.y < response.rect.center().y)
                            {
                                gap = Some((position, (end + response.rect.top()) * 0.5));
                            }
                            end = response.rect.bottom();
                            let released = response.drag_stopped_by(egui::PointerButton::Primary);
                            if released || response.dragged_by(egui::PointerButton::Primary) {
                                dragged = Some((position, released));
                            }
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
                        if let Some((from, released)) = dragged {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            let (gap, y) = gap.unwrap_or((tiles.len(), end + 1.0));
                            // Taking the tile out moves the ones after it up a place.
                            let to = gap - usize::from(gap > from);
                            if to != from && released {
                                action = Some(Action::Move(tiles[from].index, tiles[to].index));
                            } else if to != from {
                                // Where the tile lands if it is let go now.
                                ui.painter().hline(
                                    ui.max_rect().x_range().shrink(6.0),
                                    y,
                                    egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color),
                                );
                            }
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
    use crate::connection_profiles::{ConnectionKind, Profile};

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
    fn tiles_keep_the_order_the_connections_opened_in_whatever_their_groups() {
        let (saved, profiles) = saved();
        // Opened in an order that interleaves the groups, and not the saved list's.
        let windows = vec![
            open(Some(&profiles[3]), "Meteor Redis", 1),
            open(Some(&profiles[0]), "Scratch", 2),
            open(None, "notes.sqlite", 3),
            open(Some(&profiles[2]), "Amber MySQL", 4),
            open(Some(&profiles[1]), "Meteor MySQL", 5),
        ];
        let tiles = tiles(&windows, &saved);
        let names: Vec<_> = tiles.iter().map(|tile| tile.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Meteor Redis",
                "Scratch",
                "notes.sqlite",
                "Amber MySQL",
                "Meteor MySQL"
            ]
        );
        // A grouped connection shows its group's name, the others their own.
        let labels: Vec<_> = tiles.iter().map(|tile| tile.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Meteor", "Scratch", "notes.sqlite", "Amber", "Meteor"]
        );
        let places: Vec<_> = tiles.iter().map(|tile| tile.index).collect();
        assert_eq!(places, [0, 1, 2, 3, 4]);
        assert!(tiles[1].saved && !tiles[2].saved);
        assert!(tiles[2].logo.is_none() && tiles[2].group.is_none());
        // A connection that is closing has no tile, and the others keep their places.
        let mut windows = windows;
        windows[1].closed = true;
        let places: Vec<_> = super::tiles(&windows, &saved)
            .iter()
            .map(|tile| tile.index)
            .collect();
        assert_eq!(places, [0, 2, 3, 4]);
        // Two tiles of one group that stand together share their space; every
        // other tile stands alone.
        windows.swap(0, 3);
        let tiles = super::tiles(&windows, &saved);
        let labels: Vec<_> = tiles.iter().map(|tile| tile.label.as_str()).collect();
        assert_eq!(labels, ["Amber", "notes.sqlite", "Meteor", "Meteor"]);
        let gaps: Vec<_> = (0..tiles.len())
            .map(|position| starts_group(&tiles, position))
            .collect();
        assert_eq!(gaps, [false, true, true, false]);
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
        let tiles = tiles(&[connecting, failed, waiting, idle], &saved);
        let marks: Vec<_> = tiles.iter().map(|tile| tile.failed).collect();
        assert_eq!(marks, [false, true, false, false]);
        // Waiting to start or still connecting is a state of its own, not a failure.
        let waiting: Vec<_> = tiles.iter().map(|tile| tile.connecting).collect();
        assert_eq!(waiting, [true, false, true, false]);
        // New query is offered for SQL connections, and only once connected.
        assert!(tiles[1].queries && !tiles[1].connected);
    }

    #[test]
    fn a_tile_moves_up_or_down_past_any_other_until_it_is_first_or_last() {
        let (saved, profiles) = saved();
        let windows = vec![
            open(Some(&profiles[1]), "Meteor MySQL", 1),
            open(Some(&profiles[2]), "Amber MySQL", 2),
            open(None, "notes.sqlite", 3),
        ];
        let order = tiles(&windows, &saved);
        // Groups do not fence a tile in: only the ends of the strip stop it.
        assert!(neighbour(&order, 0, false).is_none());
        assert_eq!(neighbour(&order, 0, true).unwrap().name, "Amber MySQL");
        assert_eq!(neighbour(&order, 1, false).unwrap().name, "Meteor MySQL");
        assert_eq!(neighbour(&order, 1, true).unwrap().name, "notes.sqlite");
        assert_eq!(neighbour(&order, 2, false).unwrap().name, "Amber MySQL");
        assert!(neighbour(&order, 2, true).is_none());
    }

    #[test]
    fn a_label_stays_on_one_line_and_ends_in_an_ellipsis_when_it_does_not_fit() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                // The width a tile with names has for its own.
                let width = TEXT_WIDTH - 8.0;
                let label = |text: &str| label_galley(ui, text, width, egui::Color32::WHITE);
                let line = label("Meteor").size().y;
                for whole in ["Meteor", "Borealises", "Production", "Atlas west"] {
                    let galley = label(whole);
                    assert_eq!(galley.rows.len(), 1, "{whole}");
                    assert!(!galley.elided, "{whole}");
                    assert_eq!(galley.rows[0].text(), whole);
                }
                // One word too long for the tile is cut, never carried over to a
                // second line; so are several words.
                for long in [
                    "Warehouses",
                    "Counterweights",
                    "Apex Data Ledger",
                    "Borealis internal reporting warehouse",
                ] {
                    let galley = label(long);
                    assert_eq!(galley.rows.len(), 1, "{long}");
                    assert!(galley.elided, "{long}");
                    assert!(galley.size().x <= width, "{long}: {}", galley.size().x);
                    assert_eq!(galley.size().y, line, "{long}");
                    let row = galley.rows[0].text();
                    assert!(row.ends_with('…'), "{long}: {row}");
                    // As much of the name as fits, not only its first word.
                    let kept = row.trim_end_matches('…');
                    assert!(long.starts_with(kept) && kept.chars().count() >= 7, "{row}");
                }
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
        let tiles = tiles(&windows, &saved);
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
        let tiles = super::tiles(&windows, &saved);
        let opened = Some(tiles[12].id);
        let output = settled(&ctx, &tiles, opened);
        let tile = shown_tile(&ctx, &output);
        assert!(in_view(tile), "{tile:?}");
        // One that opens behind the connection on screen keeps that one in view.
        wheel_showing(&ctx, &tiles, opened, 5000.0);
        windows.push(open(None, "Tile 13", 13));
        let tiles = super::tiles(&windows, &saved);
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
        let mut tiles = tiles(&windows, &saved);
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
            let mut tiles = tiles(&windows, &saved);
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
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
        let first = painted(&output, "Amber").expect("group name under the icon");
        assert!(first.center().x < TEXT_WIDTH);
        // The first of that group's tiles is the second connection that opened.
        let mut action = None;
        for pressed in [true, false] {
            action = strip_frame(
                &ctx,
                &tiles,
                false,
                click(first.center(), egui::PointerButton::Primary, pressed),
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
            "Icons and text",
            "Icons only",
        ] {
            assert!(painted(&output, item).is_some(), "missing menu item {item}");
        }
        // Closing a whole group at once is not offered.
        assert!(painted(&output, "Close all in Amber").is_none());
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

    #[test]
    fn the_hover_gives_the_whole_name_of_a_label_that_was_cut() {
        let (mut saved, _) = saved();
        let long = "Borealis reporting warehouses";
        let group = saved.add_group(long.into()).unwrap();
        let mut profile = Profile::draft(
            "Cobalt replica".into(),
            ConnectionKind::SQLite {
                path: "fixture.sqlite".into(),
            },
        );
        profile.group = Some(group);
        saved.add_profile(profile).unwrap();
        let profiles = saved.profiles.clone();
        let windows = vec![
            open(profiles.last(), "Cobalt replica", 1),
            open(Some(&profiles[1]), "Meteor MySQL", 2),
            open(None, "Atlas scratch database", 3),
        ];
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        ctx.style_mut(|style| {
            style.interaction.tooltip_delay = 0.0;
            style.interaction.show_tooltips_only_when_still = false;
        });
        let names = names_of(&ctx, &tiles, |tile| &tile.label);
        // How often each text is painted while the pointer rests on a tile.
        let hovered = |position: usize, texts: [&str; 3]| {
            let mut output = None;
            for _ in 0..4 {
                let events = vec![egui::Event::PointerMoved(names[position])];
                output = Some(tall_frame(&ctx, &tiles, events).1);
            }
            let shapes = output.unwrap();
            texts.map(|value| {
                clipped_shapes(&shapes)
                    .into_iter()
                    .filter(|(_, shape)| {
                        matches!(shape, egui::Shape::Text(text) if text.galley.text() == value)
                    })
                    .count()
            })
        };
        // A group's name that did not fit: the connection's name and state, then
        // the group's name in full, beside the tile's own cut label.
        assert_eq!(
            hovered(0, ["Cobalt replica · connecting…", long, "Meteor"]),
            [1, 2, 1]
        );
        // One that fits is not repeated.
        assert_eq!(
            hovered(1, ["Meteor MySQL · connecting…", "Meteor", long]),
            [1, 1, 1]
        );
        // A connection with no group shows its own name, which the hover has whole.
        let name = "Atlas scratch database";
        assert_eq!(
            hovered(2, ["Atlas scratch database · connecting…", name, long]),
            [1, 1, 1]
        );
    }

    /// Four connections with no group, in the order they opened.
    fn four() -> Vec<SessionWindow> {
        ["Acme", "Apex", "Atlas", "Cobalt"]
            .iter()
            .zip(1..)
            .map(|(name, id)| open(None, name, id))
            .collect()
    }

    /// A frame of the strip in a window tall enough to show four tiles whole.
    fn tall_frame(
        ctx: &egui::Context,
        tiles: &[Tile],
        events: Vec<egui::Event>,
    ) -> (Option<Action>, egui::FullOutput) {
        let mut action = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| action = show(ctx, tiles, tiles.first().map(|tile| tile.id), false, false),
        );
        (action, output)
    }

    /// Where each tile's name is painted, by position: a little below the tile's
    /// middle. Its icon is 24 points higher, above the middle.
    fn names(ctx: &egui::Context, tiles: &[Tile]) -> Vec<egui::Pos2> {
        names_of(ctx, tiles, |tile| &tile.name)
    }

    /// The same for tiles that show a group's name: `label` is what each shows.
    fn names_of(
        ctx: &egui::Context,
        tiles: &[Tile],
        label: impl Fn(&Tile) -> &String,
    ) -> Vec<egui::Pos2> {
        tall_frame(ctx, tiles, vec![]);
        let (_, output) = tall_frame(ctx, tiles, vec![]);
        tiles
            .iter()
            .map(|tile| painted(&output, label(tile)).unwrap().center())
            .collect()
    }

    /// Press on `from`, carry the pointer to `to` and let go there. Returns what
    /// the strip asked for on the way, then on release, and the frame before it.
    fn drag(
        ctx: &egui::Context,
        tiles: &[Tile],
        from: egui::Pos2,
        to: egui::Pos2,
    ) -> (Option<Action>, Option<Action>, egui::FullOutput) {
        let press = click(from, egui::PointerButton::Primary, true);
        let mut carried = tall_frame(ctx, tiles, press).0;
        let mut output = None;
        for step in [0.25, 0.5, 0.75, 1.0, 1.0] {
            let pos = from + (to - from) * step;
            let frame = tall_frame(ctx, tiles, vec![egui::Event::PointerMoved(pos)]);
            carried = carried.or(frame.0);
            output = Some(frame.1);
        }
        let release = click(to, egui::PointerButton::Primary, false);
        let released = tall_frame(ctx, tiles, release).0;
        (carried, released, output.unwrap())
    }

    /// Where the mark of the place a dragged tile would land is drawn.
    fn landing_marks(output: &egui::FullOutput) -> Vec<f32> {
        clipped_shapes(output)
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::LineSegment { points, stroke }
                    if points[0].y == points[1].y && stroke.width == 2.0 =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn dragging_a_tile_moves_it_to_where_it_is_dropped() {
        let (saved, _) = saved();
        let windows = four();
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let names = names(&ctx, &tiles);
        let icon = egui::vec2(0.0, -24.0);
        // The first tile, let go between the third and the fourth: nothing moves
        // until then, and a mark between those two shows where it will land.
        let (carried, released, output) = drag(&ctx, &tiles, names[0] + icon, names[2]);
        assert_eq!(carried, None);
        assert_eq!(released, Some(Action::Move(0, 2)));
        let marks = landing_marks(&output);
        assert_eq!(marks.len(), 1, "{marks:?}");
        assert!(names[2].y < marks[0] && marks[0] < names[3].y + icon.y);
        // The last tile, let go above the middle of the second.
        let (carried, released, output) = drag(&ctx, &tiles, names[3], names[1] + icon);
        assert_eq!((carried, released), (None, Some(Action::Move(3, 1))));
        let marks = landing_marks(&output);
        assert_eq!(marks.len(), 1, "{marks:?}");
        assert!(names[0].y < marks[0] && marks[0] < names[1].y + icon.y);
        // Past the last tile is the last place, and above the first the first.
        let below = egui::pos2(names[3].x, 590.0);
        assert_eq!(
            drag(&ctx, &tiles, names[1], below).1,
            Some(Action::Move(1, 3))
        );
        let above = egui::pos2(names[0].x, 1.0);
        assert_eq!(
            drag(&ctx, &tiles, names[2], above).1,
            Some(Action::Move(2, 0))
        );
        // Let go on either side of its own place, the tile stays: no mark, no move.
        for to in [names[1] + icon * 2.0, names[1] + egui::vec2(0.0, 20.0)] {
            let (carried, released, output) = drag(&ctx, &tiles, names[1] + icon, to);
            assert_eq!((carried, released), (None, None));
            assert!(landing_marks(&output).is_empty());
        }
        // A press and release in one place is still a click, with no mark.
        let mut action = None;
        for pressed in [true, false] {
            let events = click(names[2], egui::PointerButton::Primary, pressed);
            let (clicked, output) = tall_frame(&ctx, &tiles, events);
            assert!(landing_marks(&output).is_empty());
            action = clicked;
        }
        assert_eq!(action, Some(Action::Activate(tiles[2].id)));
        // The other mouse button carries nothing.
        let mut carried = None;
        for events in [
            click(names[0], egui::PointerButton::Secondary, true),
            vec![egui::Event::PointerMoved(names[2])],
            click(names[2], egui::PointerButton::Secondary, false),
        ] {
            let (action, output) = tall_frame(&ctx, &tiles, events);
            assert!(landing_marks(&output).is_empty());
            carried = carried.or(action);
        }
        assert_eq!(carried, None);
        // With nothing held the strip comes to rest.
        let rests = (0..120).any(|_| {
            let (_, output) = tall_frame(&ctx, &tiles, vec![]);
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                == std::time::Duration::MAX
        });
        assert!(rests, "the strip keeps asking for frames");
    }

    #[test]
    fn the_menu_moves_a_tile_up_or_down_wherever_that_is_possible() {
        let (saved, profiles) = saved();
        // Two groups and a connection with none, interleaved.
        let windows = vec![
            open(Some(&profiles[1]), "Meteor MySQL", 1),
            open(Some(&profiles[2]), "Amber MySQL", 2),
            open(None, "notes.sqlite", 3),
        ];
        let tiles = tiles(&windows, &saved);
        let choose = |position: usize, item: &str| {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            strip_frame(&ctx, &tiles, false, vec![]);
            let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
            let tile = painted(&output, &tiles[position].label).unwrap().center();
            for pressed in [true, false] {
                strip_frame(
                    &ctx,
                    &tiles,
                    false,
                    click(tile, egui::PointerButton::Secondary, pressed),
                );
            }
            let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
            let item = painted(&output, item).unwrap().center();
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
            action
        };
        assert_eq!(choose(0, "Move up"), None);
        assert_eq!(choose(0, "Move down"), Some(Action::Move(0, 1)));
        // Past a tile of another group, either way.
        assert_eq!(choose(1, "Move up"), Some(Action::Move(1, 0)));
        assert_eq!(choose(1, "Move down"), Some(Action::Move(1, 2)));
        assert_eq!(choose(2, "Move up"), Some(Action::Move(2, 1)));
        assert_eq!(choose(2, "Move down"), None);
    }

    /// CPU cost of the strip while a tile is carried along it: the pointer moves on
    /// every frame, so every frame works out and marks the place it would land.
    #[test]
    #[ignore = "manual connection strip drag CPU benchmark"]
    fn connection_strip_drag_frame_benchmark() {
        let (saved, _) = saved();
        for open_count in [2_u64, 12] {
            let windows: Vec<_> = (0..open_count)
                .map(|id| open(None, &format!("Tile {id:02}"), id))
                .collect();
            let tiles = tiles(&windows, &saved);
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
            let mut samples = Vec::new();
            for frame in 0..180_usize {
                // Frame 100 follows a 30 second pause: the first move after idle.
                let time = frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 };
                let pos = egui::pos2(34.0, 30.0 + (frame * 7 % 700) as f32);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if frame == 0 {
                    let pos = egui::pos2(34.0, 30.0);
                    events = click(pos, egui::PointerButton::Primary, true);
                }
                let start = std::time::Instant::now();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        show(ctx, &tiles, tiles.first().map(|tile| tile.id), false, false);
                    },
                );
                let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(&format!("shell/strip-drag/{open_count}-open"), &samples);
        }
    }
}
