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
/// How near the list's top or bottom edge a carried tile's pointer scrolls it.
const SCROLL_EDGE: f32 = 28.0;
/// The most a carried tile scrolls the list, in points a second.
const SCROLL_SPEED: f32 = 600.0;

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

/// Whether `tile` stands a little apart from the one before it: two tiles of one
/// group share their space, every other tile stands alone.
fn apart(previous: &Tile, tile: &Tile) -> bool {
    tile.group.is_none() || tile.group != previous.group
}

/// A tile on its way to another place on the strip. It lives from the frame the
/// drag starts to the frame the button is let go.
#[derive(Clone, Copy)]
struct Carry {
    id: egui::ViewportId,
    /// The place it has among the tiles as they are drawn now, and takes if it is
    /// let go.
    to: usize,
    /// How far below the tile's top it was picked up.
    grab: f32,
    height: f32,
    /// Escape put everything back; nothing more happens until the button is let go.
    cancelled: bool,
}

fn carry_id() -> egui::Id {
    egui::Id::new("connection-strip-carry")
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

/// A tile's icon, its mark and its label, in `rect`. True when the label was cut
/// short.
fn paint_tile(
    ui: &egui::Ui,
    rect: egui::Rect,
    tile: &Tile,
    color: egui::Color32,
    label: Option<std::sync::Arc<egui::Galley>>,
) -> bool {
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
    let Some(label) = label else {
        return false;
    };
    let cut = label.elided;
    ui.painter()
        .galley(egui::pos2(rect.center().x, rect.top() + 37.0), label, color);
    cut
}

/// The tile that is carried, drawn above the others in `rect`: lifted off the
/// strip, with the fill of the connection on screen.
fn paint_carried(ui: &egui::Ui, rect: egui::Rect, tile: &Tile, icons_only: bool) {
    let lifted = rect.shrink2(egui::vec2(3.0, 0.0));
    let visuals = ui.visuals();
    ui.painter().add(visuals.popup_shadow.as_shape(lifted, 8.0));
    // The strip's own colour first: the fill may let what is under it through.
    ui.painter()
        .rect_filled(lifted, 8.0, visuals.extreme_bg_color);
    ui.painter().rect(
        lifted,
        8.0,
        visuals.widgets.inactive.weak_bg_fill,
        visuals.selection.stroke,
        egui::StrokeKind::Inside,
    );
    let color = visuals.strong_text_color();
    let label = (!icons_only).then(|| label_galley(ui, &tile.label, rect.width() - 8.0, color));
    paint_tile(ui, rect, tile, color, label);
}

/// One tile in its place on the strip. A click shows the connection; a drag
/// carries the tile along the strip. `carried` leaves its place empty: the tile
/// itself is drawn where the pointer has it.
fn tile(
    ui: &mut egui::Ui,
    tile: &Tile,
    showing: bool,
    icons_only: bool,
    carried: bool,
) -> egui::Response {
    let width = ui.available_width();
    let color = if showing {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let label = (!icons_only).then(|| label_galley(ui, &tile.label, width - 8.0, color));
    let height = label.as_ref().map_or(40.0, |label| 44.0 + label.size().y);
    let (_, rect) = ui.allocate_space(egui::vec2(width, height));
    // Known by its connection, not by its place: the drag stays with the tile
    // while the others move aside.
    let response = ui.interact(
        rect,
        ui.id().with(("connection-tile", tile.id)),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            showing,
            &tile.name,
        )
    });
    if carried {
        // Where it lands if it is let go now.
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(3.0, 0.0)),
            8.0,
            ui.visuals().faint_bg_color,
        );
        return response;
    }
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
    // The hover names the connection. A group's name that was cut short here is
    // given under it.
    let cut = paint_tile(ui, rect, tile, color, label);
    let group = (cut && tile.label != tile.name).then_some(tile.label.as_str());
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

/// The tile that is carried, if one is, with its place among `tiles`. Nothing is
/// looked up while no button is held.
fn carried(ui: &egui::Ui, tiles: &[Tile]) -> Option<(Carry, usize)> {
    if !ui.input(|input| input.pointer.any_down() || input.pointer.any_released()) {
        return None;
    }
    let mut carry = ui.data(|data| data.get_temp::<Carry>(carry_id()))?;
    let Some(from) = tiles.iter().position(|tile| tile.id == carry.id) else {
        // Its connection closed under it.
        ui.data_mut(|data| data.remove::<Carry>(carry_id()));
        return None;
    };
    carry.to = carry.to.min(tiles.len() - 1);
    if !carry.cancelled
        && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        carry.cancelled = true;
        ui.data_mut(|data| data.insert_temp(carry_id(), carry));
    }
    Some((carry, from))
}

/// The tiles, top to bottom, inside the list's scroll area. `list` is the part of
/// the strip they show in.
fn tiles_column(
    ui: &mut egui::Ui,
    list: egui::Rect,
    tiles: &[Tile],
    showing: Option<egui::ViewportId>,
    icons_only: bool,
    reveal: bool,
    action: &mut Option<Action>,
) {
    let carry = carried(ui, tiles);
    // While a tile is carried the others are drawn in the order they would have
    // if it were let go, around the place it would take.
    let moving = carry
        .filter(|(carry, _)| !carry.cancelled)
        .map(|(carry, from)| (from, carry.to));
    // The carried tile follows the pointer, inside the list.
    let lifted = carry.zip(moving).map(|((carry, _), _)| {
        let pointer = ui.ctx().pointer_interact_pos();
        let top = pointer.map_or(list.top(), |pointer| pointer.y - carry.grab);
        top.clamp(list.top(), (list.bottom() - carry.height).max(list.top()))
    });
    let middle = carry
        .zip(lifted)
        .map(|((carry, _), top)| top + carry.height * 0.5);
    // How many places its middle has gone past this frame, upward or downward.
    let (mut up, mut down) = (0, 0);
    // What the carried tile's own response said, and the place it holds.
    let (mut held, mut released, mut place) = (false, false, None);
    let mut started = None;
    let mut previous: Option<&Tile> = None;
    for slot in 0..tiles.len() {
        let position = match moving {
            Some((from, to)) if slot == to => from,
            Some((from, to)) => {
                let rank = slot - usize::from(slot > to);
                rank + usize::from(rank >= from)
            }
            None => slot,
        };
        let tile_data = &tiles[position];
        if previous.is_some_and(|previous| apart(previous, tile_data)) {
            ui.add_space(8.0);
        }
        previous = Some(tile_data);
        let mine = carry.is_some_and(|(carry, _)| carry.id == tile_data.id);
        let response = tile(
            ui,
            tile_data,
            showing == Some(tile_data.id),
            icons_only,
            mine && moving.is_some(),
        );
        if mine {
            held = response.dragged_by(egui::PointerButton::Primary);
            released = response.drag_stopped_by(egui::PointerButton::Primary);
            place = Some(response.rect);
        } else if let (Some((_, to)), Some(middle)) = (moving, middle) {
            if slot < to && middle < response.rect.center().y {
                up += 1;
            } else if slot > to && middle > response.rect.center().y {
                down += 1;
            }
        }
        if carry.is_none() && response.drag_started_by(egui::PointerButton::Primary) {
            started = Some((position, response.rect));
        }
        if reveal && showing == Some(tile_data.id) {
            response.scroll_to_me(None);
        }
        if response.clicked() {
            *action = Some(Action::Activate(tile_data.id));
        }
        response.context_menu(|ui| {
            menu(ui, tiles, position, icons_only, action);
        });
    }
    if let Some((position, rect)) = started {
        // Carried from the next frame on.
        let grab = ui
            .input(|input| input.pointer.press_origin())
            .map_or(rect.height() * 0.5, |origin| origin.y - rect.top());
        let carry = Carry {
            id: tiles[position].id,
            to: position,
            grab: grab.clamp(0.0, rect.height()),
            height: rect.height(),
            cancelled: false,
        };
        ui.data_mut(|data| data.insert_temp(carry_id(), carry));
        ui.ctx().request_repaint();
    }
    let Some((mut carry, from)) = carry else {
        return;
    };
    let to = moving.map(|(_, to)| to + down - up);
    if released || !held {
        // Let go, or the drag was taken from it.
        ui.data_mut(|data| data.remove::<Carry>(carry_id()));
        if released && let Some(to) = to.filter(|to| *to != from) {
            *action = Some(Action::Move(tiles[from].index, tiles[to].index));
        }
        ui.ctx().request_repaint();
        return;
    }
    let (Some(to), Some(top), Some(place)) = (to, lifted, place) else {
        return;
    };
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    if to != carry.to {
        // The others move aside on the next frame.
        carry.to = to;
        ui.data_mut(|data| data.insert_temp(carry_id(), carry));
        ui.ctx().request_repaint();
    }
    let rect = egui::Rect::from_min_size(egui::pos2(place.left(), top), place.size());
    paint_carried(ui, rect, &tiles[from], icons_only);
    // Near an edge of a list that has more tiles than fit, the list scrolls under
    // the carried tile for as long as there is more to show.
    let Some(pointer) = ui.ctx().pointer_interact_pos() else {
        return;
    };
    let above = list.top() - ui.max_rect().top();
    let below = ui.min_rect().bottom() + 4.0 - list.bottom();
    let step = |depth: f32| {
        (depth / SCROLL_EDGE).clamp(0.0, 1.0)
            * SCROLL_SPEED
            * ui.input(|input| input.stable_dt).min(0.05)
    };
    let delta = if above > 0.5 && pointer.y < list.top() + SCROLL_EDGE {
        step(list.top() + SCROLL_EDGE - pointer.y).min(above)
    } else if below > 0.5 && pointer.y > list.bottom() - SCROLL_EDGE {
        -step(pointer.y - (list.bottom() - SCROLL_EDGE)).min(below)
    } else {
        0.0
    };
    if delta != 0.0 {
        ui.scroll_with_delta_animation(
            egui::vec2(0.0, delta),
            egui::style::ScrollAnimation::none(),
        );
        ui.ctx().request_repaint();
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
                        tiles_column(ui, list, tiles, showing, icons_only, reveal, &mut action);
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
            .map(|position| position > 0 && apart(&tiles[position - 1], &tiles[position]))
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
        // These tests leave the tiles as they were whatever was asked for: a frame
        // at rest has them back in their places before the next press.
        tall_frame(ctx, tiles, vec![]);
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

    /// The tile that is carried, by its lifted frame.
    fn lifted(ctx: &egui::Context, output: &egui::FullOutput) -> Option<egui::Rect> {
        let visuals = &ctx.style().visuals;
        clipped_shapes(output)
            .into_iter()
            .find_map(|(_, shape)| match shape {
                egui::Shape::Rect(rect)
                    if rect.fill == visuals.widgets.inactive.weak_bg_fill
                        && rect.stroke == visuals.selection.stroke =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
    }

    /// Where a name is drawn: the top of its line, the same for every name in one
    /// place whatever its letters.
    fn lines(output: &egui::FullOutput, name: &str) -> Vec<f32> {
        clipped_shapes(output)
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::Text(text) if text.galley.text() == name => Some(text.pos.y),
                _ => None,
            })
            .collect()
    }

    /// The line of each place's name with the strip at rest, top to bottom.
    fn places(ctx: &egui::Context, tiles: &[Tile]) -> Vec<f32> {
        tall_frame(ctx, tiles, vec![]);
        let (_, output) = tall_frame(ctx, tiles, vec![]);
        tiles
            .iter()
            .map(|tile| lines(&output, &tile.name)[0])
            .collect()
    }

    /// What stands in each of `places`: the name drawn there now, or nothing where
    /// the gap is. The tile that is carried is drawn somewhere else and is left out.
    fn standing(
        output: &egui::FullOutput,
        tiles: &[Tile],
        carried: &str,
        places: &[f32],
    ) -> Vec<Option<String>> {
        places
            .iter()
            .map(|place| {
                tiles
                    .iter()
                    .filter(|tile| tile.name != carried)
                    .find(|tile| {
                        lines(output, &tile.name)
                            .iter()
                            .any(|line| (line - place).abs() < 0.5)
                    })
                    .map(|tile| tile.name.clone())
            })
            .collect()
    }

    fn held(ctx: &egui::Context) -> bool {
        ctx.data(|data| data.get_temp::<Carry>(carry_id()).is_some())
    }

    fn some(names: [&str; 4]) -> Vec<Option<String>> {
        names
            .iter()
            .map(|name| (!name.is_empty()).then(|| (*name).to_owned()))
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
        let places = places(&ctx, &tiles);
        let icon = egui::vec2(0.0, -24.0);
        // The first tile, let go where the third stood: it is drawn at the pointer,
        // the second and third have moved up, and the gap they left is its place.
        let (carried, released, output) = drag(&ctx, &tiles, names[0] + icon, names[2]);
        assert_eq!(carried, None);
        assert_eq!(released, Some(Action::Move(0, 2)));
        assert_eq!(
            standing(&output, &tiles, "Acme", &places),
            some(["Apex", "Atlas", "", "Cobalt"])
        );
        let tile = lifted(&ctx, &output).expect("the carried tile");
        assert!(tile.contains(names[2]), "{tile:?}");
        // The last tile, let go above the middle of the second.
        let (carried, released, output) = drag(&ctx, &tiles, names[3], names[1] + icon);
        assert_eq!((carried, released), (None, Some(Action::Move(3, 1))));
        assert_eq!(
            standing(&output, &tiles, "Cobalt", &places),
            some(["Acme", "", "Apex", "Atlas"])
        );
        // Past the last tile is the last place, and above the first the first. The
        // carried tile stays inside the list.
        let below = egui::pos2(names[3].x, 590.0);
        let (_, released, output) = drag(&ctx, &tiles, names[1], below);
        assert_eq!(released, Some(Action::Move(1, 3)));
        let tile = lifted(&ctx, &output).unwrap();
        assert_eq!(tile.bottom(), 600.0 - ADD_HEIGHT);
        let above = egui::pos2(names[0].x, 1.0);
        let (_, released, output) = drag(&ctx, &tiles, names[2], above);
        assert_eq!(released, Some(Action::Move(2, 0)));
        assert_eq!(lifted(&ctx, &output).unwrap().top(), 0.0);
        assert_eq!(
            standing(&output, &tiles, "Atlas", &places),
            some(["", "Acme", "Apex", "Cobalt"])
        );
        // Let go on either side of its own place, the tile stays: nothing moved
        // aside, and nothing is asked for.
        for to in [names[1] + icon * 2.0, names[1] + egui::vec2(0.0, 20.0)] {
            let (carried, released, output) = drag(&ctx, &tiles, names[1] + icon, to);
            assert_eq!((carried, released), (None, None));
            assert_eq!(
                standing(&output, &tiles, "Apex", &places),
                some(["Acme", "", "Atlas", "Cobalt"])
            );
        }
        assert!(!held(&ctx));
        // With nothing held the strip comes to rest, every tile in its place.
        let rests = (0..120).any(|_| {
            let (_, output) = tall_frame(&ctx, &tiles, vec![]);
            assert!(lifted(&ctx, &output).is_none());
            assert_eq!(
                standing(&output, &tiles, "", &places),
                some(["Acme", "Apex", "Atlas", "Cobalt"])
            );
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                == std::time::Duration::MAX
        });
        assert!(rests, "the strip keeps asking for frames");
    }

    #[test]
    fn a_carried_tile_follows_the_pointer_and_the_others_make_room_frame_by_frame() {
        let (saved, _) = saved();
        let windows = four();
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let names = names(&ctx, &tiles);
        let places = places(&ctx, &tiles);
        let pitch = places[1] - places[0];
        let fold = 600.0 - ADD_HEIGHT;
        // Down from the first place to past the last, then back up, a few points a
        // frame. The pointer holds the tile where it was pressed: on its name.
        for (carried, start, end) in [("Acme", 0, 3), ("Cobalt", 3, 0)] {
            let from = names[start];
            let to = egui::pos2(from.x, if end > start { 560.0 } else { 8.0 });
            tall_frame(&ctx, &tiles, vec![]);
            let press = click(from, egui::PointerButton::Primary, true);
            assert_eq!(tall_frame(&ctx, &tiles, press).0, None);
            let (_, output) = tall_frame(&ctx, &tiles, vec![]);
            // Until it has moved a little, nothing is carried.
            assert!(lifted(&ctx, &output).is_none() && !held(&ctx), "{carried}");
            let (mut gaps, mut frames) = (Vec::new(), 0);
            let steps = ((to.y - from.y).abs() / 5.0) as usize;
            for step in 0..=steps + 2 {
                let pos = from + (to - from) * (step.min(steps) as f32 / steps as f32);
                let (action, output) =
                    tall_frame(&ctx, &tiles, vec![egui::Event::PointerMoved(pos)]);
                assert_eq!(action, None, "{carried}, step {step}");
                let Some(tile) = lifted(&ctx, &output) else {
                    // The frames before the drag is taken for one.
                    assert!(gaps.is_empty() && step < 4, "{carried}, step {step}");
                    continue;
                };
                frames += 1;
                // The tile is drawn where the pointer has it: its name stays under
                // the pointer, until the list's edge stops the tile.
                let held_at = egui::pos2(pos.x, pos.y - (from.y - names[start].y));
                let free = tile.top() > 0.0 && tile.bottom() < fold;
                let name = clipped_shapes(&output)
                    .into_iter()
                    .filter_map(|(_, shape)| match shape {
                        egui::Shape::Text(text) if text.galley.text() == carried => {
                            Some(text.visual_bounding_rect().center())
                        }
                        _ => None,
                    })
                    .next_back()
                    .expect("the carried tile's name");
                assert!(tile.contains(name), "{carried}, step {step}");
                if free {
                    assert!((name.y - held_at.y).abs() < 1.0, "{carried}, step {step}");
                }
                assert!(tile.top() >= 0.0 && tile.bottom() <= fold, "{tile:?}");
                // The others stand in their order around one gap, and the gap is
                // never more than a place from the tile's middle.
                let standing = standing(&output, &tiles, carried, &places);
                let others: Vec<_> = standing.iter().flatten().cloned().collect();
                let expected: Vec<_> = tiles
                    .iter()
                    .filter(|tile| tile.name != carried)
                    .map(|tile| tile.name.clone())
                    .collect();
                assert_eq!(others, expected, "{carried}, step {step}");
                let gap = standing.iter().position(Option::is_none).unwrap();
                // A name's line is 37 points below its tile's top. Past the last
                // tile the gap has nowhere further to go.
                let top = tile.top().min(places[3] - 37.0);
                assert!(
                    (top - (places[gap] - 37.0)).abs() < pitch + 6.0,
                    "{carried}, step {step}: gap {gap}, tile {tile:?}"
                );
                gaps.push(gap);
            }
            assert!(frames > 20, "{carried}: {frames} frames");
            // The gap starts at the tile's own place and goes one place at a time
            // to the far end, never back.
            assert_eq!((gaps[0], *gaps.last().unwrap()), (start, end), "{gaps:?}");
            assert!(
                gaps.windows(2).all(|pair| {
                    let step = pair[1] as isize - pair[0] as isize;
                    step == 0 || step == if end > start { 1 } else { -1 }
                }),
                "{carried}: {gaps:?}"
            );
            let release = click(to, egui::PointerButton::Primary, false);
            assert_eq!(
                tall_frame(&ctx, &tiles, release).0,
                Some(Action::Move(start, end)),
                "{carried}"
            );
            assert!(!held(&ctx));
        }
    }

    #[test]
    fn escape_puts_a_carried_tile_back_and_a_click_carries_nothing() {
        let (saved, _) = saved();
        let windows = four();
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let names = names(&ctx, &tiles);
        let places = places(&ctx, &tiles);
        let rest = some(["Acme", "Apex", "Atlas", "Cobalt"]);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = |pos| vec![egui::Event::PointerMoved(pos)];
        // Carried from the first place to a little past the middle of the third.
        tall_frame(
            &ctx,
            &tiles,
            click(names[0], egui::PointerButton::Primary, true),
        );
        let third = names[2] + egui::vec2(0.0, 10.0);
        for step in 1..=6 {
            let pos = names[0] + (third - names[0]) * (step.min(4) as f32 / 4.0);
            tall_frame(&ctx, &tiles, moved(pos));
        }
        let (_, output) = tall_frame(&ctx, &tiles, vec![]);
        assert!(lifted(&ctx, &output).is_some());
        assert_eq!(
            standing(&output, &tiles, "Acme", &places),
            some(["Apex", "Atlas", "", "Cobalt"])
        );
        // Escape: every tile is back in its place on that frame, and stays there
        // however the pointer moves while the button is still down.
        let (action, output) = tall_frame(&ctx, &tiles, vec![escape.clone()]);
        assert_eq!(action, None);
        assert!(lifted(&ctx, &output).is_none());
        assert_eq!(standing(&output, &tiles, "", &places), rest);
        for pos in [names[3], names[1], names[3]] {
            let (action, output) = tall_frame(&ctx, &tiles, moved(pos));
            assert_eq!(action, None);
            assert!(lifted(&ctx, &output).is_none());
            assert_eq!(standing(&output, &tiles, "", &places), rest);
        }
        // Letting go there moves nothing, and the next drag is a drag again.
        let release = click(names[3], egui::PointerButton::Primary, false);
        assert_eq!(tall_frame(&ctx, &tiles, release).0, None);
        assert!(!held(&ctx));
        assert_eq!(
            drag(&ctx, &tiles, names[0], third).1,
            Some(Action::Move(0, 2))
        );
        // Escape with nothing carried is left for whoever wants it.
        let mut unused = false;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 600.0),
                )),
                events: vec![escape],
                ..Default::default()
            },
            |ctx| {
                show(ctx, &tiles, None, false, false);
                unused = ctx.input(|input| input.key_pressed(egui::Key::Escape));
            },
        );
        assert!(unused);
        // A press and release in one place is still a click: nothing is carried
        // and no tile leaves its place.
        let mut action = None;
        for pressed in [true, false] {
            let events = click(names[2], egui::PointerButton::Primary, pressed);
            let (clicked, output) = tall_frame(&ctx, &tiles, events);
            assert!(lifted(&ctx, &output).is_none() && !held(&ctx));
            assert_eq!(standing(&output, &tiles, "", &places), rest);
            action = clicked;
        }
        assert_eq!(action, Some(Action::Activate(tiles[2].id)));
        // The other mouse button opens the menu, and carries nothing even when it
        // is dragged.
        let mut carried = None;
        for events in [
            click(names[0], egui::PointerButton::Secondary, true),
            moved(names[1]),
            moved(names[2]),
            click(names[2], egui::PointerButton::Secondary, false),
        ] {
            let (action, output) = tall_frame(&ctx, &tiles, events);
            assert!(lifted(&ctx, &output).is_none() && !held(&ctx));
            assert_eq!(standing(&output, &tiles, "", &places), rest);
            carried = carried.or(action);
        }
        assert_eq!(carried, None);
        for pressed in [true, false] {
            tall_frame(
                &ctx,
                &tiles,
                click(names[1], egui::PointerButton::Secondary, pressed),
            );
        }
        let (_, output) = tall_frame(&ctx, &tiles, vec![]);
        assert!(painted(&output, "Move up").is_some() && !held(&ctx));
    }

    #[test]
    fn carrying_a_tile_to_an_edge_scrolls_a_strip_that_has_more_tiles_than_fit() {
        let (saved, _) = saved();
        // More tiles than a 300 point window can show.
        let windows: Vec<_> = (0..12)
            .map(|id| open(None, &format!("Tile {id:02}"), id))
            .collect();
        let tiles = tiles(&windows, &saved);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let fold = 300.0 - ADD_HEIGHT;
        strip_frame(&ctx, &tiles, false, vec![]);
        let (_, output) = strip_frame(&ctx, &tiles, false, vec![]);
        assert_eq!(hairlines(&output), [fold - 0.5]);
        let from = painted(&output, "Tile 01").unwrap().center();
        let moved = |pos| vec![egui::Event::PointerMoved(pos)];
        // Frames for as long as the strip asks for them at once, the button held.
        let scrolled = |events: Vec<egui::Event>| {
            let (mut action, mut output) = strip_frame(&ctx, &tiles, false, events);
            let mut frames = 0;
            while output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                == std::time::Duration::ZERO
            {
                frames += 1;
                assert!(frames < 600, "the strip keeps scrolling");
                let frame = strip_frame(&ctx, &tiles, false, vec![]);
                action = action.or(frame.0);
                output = frame.1;
            }
            assert_eq!(action, None);
            (frames, output)
        };
        strip_frame(
            &ctx,
            &tiles,
            false,
            click(from, egui::PointerButton::Primary, true),
        );
        // Carried in the middle of the list, nothing scrolls.
        let middle = egui::pos2(from.x, 130.0);
        strip_frame(&ctx, &tiles, false, moved(from.lerp(middle, 0.5)));
        let (frames, output) = scrolled(moved(middle));
        assert!(frames < 4 && held(&ctx), "{frames} frames");
        assert_eq!(hairlines(&output), [fold - 0.5]);
        // At the bottom edge the list scrolls under the tile to its end, and then
        // comes to rest: the tile has the last place.
        let (frames, output) = scrolled(moved(egui::pos2(from.x, fold - 4.0)));
        assert!(frames > 10, "{frames} frames");
        assert_eq!(hairlines(&output), [0.5]);
        let tile = lifted(&ctx, &output).expect("the carried tile");
        assert_eq!(tile.bottom(), fold);
        let last = painted(&output, "Tile 11").unwrap();
        assert!(last.bottom() < tile.top(), "{last:?} above {tile:?}");
        // Back at the top edge it scrolls all the way up again.
        let (frames, output) = scrolled(moved(egui::pos2(from.x, 4.0)));
        assert!(frames > 10, "{frames} frames");
        assert_eq!(hairlines(&output), [fold - 0.5]);
        assert_eq!(lifted(&ctx, &output).unwrap().top(), 0.0);
        let first = painted(&output, "Tile 00").unwrap();
        assert!(first.top() > lifted(&ctx, &output).unwrap().bottom());
        // Down again and let go: from the second place to the last.
        scrolled(moved(egui::pos2(from.x, fold - 4.0)));
        let release = click(
            egui::pos2(from.x, fold - 4.0),
            egui::PointerButton::Primary,
            false,
        );
        assert_eq!(
            strip_frame(&ctx, &tiles, false, release).0,
            Some(Action::Move(1, 11))
        );
        assert!(!held(&ctx));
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
    /// every frame, so every frame draws the tile at the pointer and the others
    /// around the place it would take.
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
