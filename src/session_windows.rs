//! Open connections share the one native window. Only the root owns saved
//! connection metadata/storage.
#[path = "connection_strip.rs"]
mod connection_strip;
#[path = "connection_switcher.rs"]
mod connection_switcher;
#[cfg(unix)]
#[path = "matrix_windows.rs"]
mod matrix_windows;
use crate::{app::Rustable, connection::PostgresConfig};
use eframe::egui;
use std::path::PathBuf;

const LAUNCHER_SIZE_MIGRATION: &str = "native-launcher-size-v1";
const STRIP_ICONS_ONLY: &str = "connection-strip-icons-only";
/// Between the switcher popup and the strip, and the window's bottom edge.
const SWITCHER_GAP: f32 = 6.0;
/// The window's size the first time it opens. It holds the workspaces now, not
/// only the launcher it is named after.
pub const LAUNCHER_SIZE: egui::Vec2 = egui::vec2(1280.0, 820.0);
pub const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(960.0, 640.0);
/// The key eframe saves the window's place and size under.
const SAVED_WINDOW: &str = "window";
/// How long a size must last before it counts as the window's own. A window
/// manager may resize the window an instant before it says it is maximized.
const NORMAL_SIZE_SETTLES: f64 = 0.2;

/// The window as eframe saves it (`egui_winit::WindowSettings`), field for
/// field. An entry that does not read as exactly this is left as it is.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedWindow {
    inner_position_pixels: Option<egui::Pos2>,
    outer_position_pixels: Option<egui::Pos2>,
    fullscreen: bool,
    maximized: bool,
    inner_size_points: Option<egui::Vec2>,
}

/// The size the window has while it is neither maximized nor fullscreen. eframe
/// saves the size the window has when it is saved, so a window closed maximized
/// would come back maximized with nothing smaller to be restored to.
#[derive(Default)]
struct NormalSize {
    settled: Option<egui::Vec2>,
    /// The size last seen on a window that fills nothing, and since when.
    seen: Option<(egui::Vec2, f64)>,
}

impl NormalSize {
    /// A window saved maximized or fullscreen was saved with its normal size.
    fn restored(storage: Option<&dyn eframe::Storage>) -> Self {
        let saved = storage
            .and_then(|storage| eframe::get_value::<SavedWindow>(storage, SAVED_WINDOW))
            .filter(|saved| saved.maximized || saved.fullscreen);
        Self {
            settled: saved.and_then(|saved| saved.inner_size_points),
            seen: None,
        }
    }

    /// `size` is the window's content in points, which is what eframe saves.
    /// `ViewportInfo::inner_rect` is not asked: it is only filled where the
    /// platform tells a window its position, and Wayland does not.
    fn observe(&mut self, viewport: &egui::ViewportInfo, size: egui::Vec2, time: f64) {
        if let Some((size, since)) = self.seen
            && time - since >= NORMAL_SIZE_SETTLES
        {
            self.settled = Some(size);
        }
        if viewport.minimized == Some(true) {
            return;
        }
        if viewport.maximized == Some(true) || viewport.fullscreen == Some(true) {
            self.seen = None;
            return;
        }
        if size.is_finite()
            && size.x >= 1.0
            && size.y >= 1.0
            && self.seen.is_none_or(|(seen, _)| seen != size)
        {
            self.seen = Some((size, time));
        }
    }

    /// Call from `save`: eframe has written the window by then. Where it wrote
    /// a maximized or fullscreen window, its size becomes the normal one.
    fn keep(&self, storage: &mut dyn eframe::Storage) {
        let Some(size) = self.settled else {
            return;
        };
        let Some(mut saved) = eframe::get_value::<SavedWindow>(storage, SAVED_WINDOW) else {
            return;
        };
        if (saved.maximized || saved.fullscreen)
            && saved.inner_size_points.is_some_and(|saved| saved != size)
        {
            saved.inner_size_points = Some(size);
            eframe::set_value(storage, SAVED_WINDOW, &saved);
        }
    }
}

pub enum WindowConnection {
    #[cfg(any(feature = "qa", test))]
    Demo,
    Sqlite(PathBuf),
    Service(Box<crate::service_connection::Config>),
    Warehouse(Box<crate::cloud_warehouse_connection::Config>),
    PgCompatible(Box<crate::pg_compatible::Config>),
    DuckDb(crate::duckdb_connection::Settings),
    SqlServer(Box<crate::sqlserver_connection::Config>),
    Jdbc(Box<crate::jdbc_connection::Config>),
    Athena(Box<crate::aws_connection::AthenaConfig>),
    DynamoDb {
        settings: crate::aws_connection::Settings,
        credentials: crate::aws_connection::Credentials,
    },
    Cassandra {
        settings: crate::cassandra_connection::Settings,
        credentials: crate::cassandra_connection::Credentials,
    },
    InfluxDb {
        settings: crate::influx_connection::Settings,
        credentials: crate::influx_connection::Credentials,
    },
    Document {
        settings: crate::document_connection::Settings,
        credentials: crate::document_connection::Credentials,
    },
    Postgres(Box<PostgresConfig>),
    Mysql(Box<crate::connection::MysqlConfig>),
    SingleStore(Box<crate::connection::MysqlConfig>),
    Redis {
        settings: Box<crate::redis_settings::Settings>,
        password: String,
        sentinel_password: String,
    },
}
pub struct WindowRequest {
    pub recover_sql: bool,
    pub identity: Option<crate::app::ProfileIdentity>,
    pub title: String,
    pub connection: WindowConnection,
}
impl WindowRequest {
    pub(crate) fn draft_scope(&self) -> Option<String> {
        let id = self.identity.as_ref()?.id.0;
        let database = match &self.connection {
            WindowConnection::Service(config) => config.settings.database.clone(),
            WindowConnection::Warehouse(config) => config.settings.database.clone(),
            WindowConnection::PgCompatible(config) => config.connection.database.clone(),
            WindowConnection::DuckDb(config) => config.path.to_string_lossy().into_owned(),
            WindowConnection::Jdbc(config) => config.settings.scope().into_owned(),
            WindowConnection::SqlServer(config) => config.settings.database.clone(),
            WindowConnection::Athena(config) => config.settings.database.clone(),
            WindowConnection::Document { settings, .. } => settings.database.clone(),
            WindowConnection::Cassandra { settings, .. } => settings.keyspace.clone(),
            WindowConnection::InfluxDb { settings, .. } => settings.database.clone(),
            WindowConnection::DynamoDb { settings, .. } => settings.region.clone(),
            WindowConnection::Postgres(config) => config.database.clone(),
            WindowConnection::Mysql(config) | WindowConnection::SingleStore(config) => {
                config.database.clone()
            }
            WindowConnection::Sqlite(path) => path.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        Some(format!("{id}:{database}"))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseAction {
    Quit,
    /// The window's close button with this many connections open, more than one,
    /// and nothing to discard: asked once before they all close.
    CloseAll(usize),
    Window(egui::ViewportId),
    Database(egui::ViewportId, usize),
    Reconnect(egui::ViewportId),
}

/// Who asked the window to close. The request itself arrives one frame later and
/// looks the same as the user closing the app.
#[derive(Clone, Copy)]
enum CloseSource {
    Connection(egui::ViewportId),
    Manager,
}

/// A saved connection on its way to opening; its saved password loads off-thread.
#[derive(Clone, Copy)]
struct Opening {
    profile: crate::connection_profiles::ProfileId,
    /// Reconnect: the open connection whose place the new session takes.
    replace: Option<egui::ViewportId>,
}

fn close_commands(ctx: &egui::Context) -> usize {
    ctx.viewport(|viewport| {
        viewport
            .commands
            .iter()
            .filter(|command| matches!(command, egui::ViewportCommand::Close))
            .count()
    })
}

fn surrender_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
}

pub(crate) fn close_confirmation_open(ctx: &egui::Context) -> bool {
    let key = egui::Id::new((ctx.viewport_id(), "close-confirmation-open"));
    let table_key = egui::Id::new((ctx.viewport_id(), "table-close-confirmation-open"));
    ctx.data(|data| {
        data.get_temp::<bool>(key).unwrap_or(false)
            || data.get_temp::<bool>(table_key).unwrap_or(false)
    })
}

/// The width a workspace has to lay itself out in: the window's, less the strip
/// of open connections. Where nothing hosts the workspace it is the window's own.
pub(crate) fn workspace_width(ctx: &egui::Context) -> f32 {
    let key = egui::Id::new((ctx.viewport_id(), "workspace-width"));
    ctx.data(|data| data.get_temp::<f32>(key))
        .unwrap_or_else(|| ctx.content_rect().width())
}

/// Call once the strip is drawn, before any workspace or the manager.
fn set_workspace_width(ctx: &egui::Context) {
    let key = egui::Id::new((ctx.viewport_id(), "workspace-width"));
    let width = ctx.available_rect().width();
    ctx.data_mut(|data| data.insert_temp(key, width));
}

fn set_close_confirmation_open(ctx: &egui::Context, open: bool) {
    let key = egui::Id::new((ctx.viewport_id(), "close-confirmation-open"));
    ctx.data_mut(|data| data.insert_temp(key, open));
}

fn close_confirmation(
    ctx: &egui::Context,
    action: CloseAction,
    work_blocked: bool,
) -> Option<bool> {
    discard_confirmation(
        ctx,
        match action {
            CloseAction::Quit => "Discard changes in all connections and quit?",
            // Nothing is discarded: a question of its own.
            CloseAction::CloseAll(open) => return close_all_confirmation(ctx, open),
            CloseAction::Window(_) => "Discard changes and close this connection?",
            CloseAction::Database(_, _) => "Discard changes and close this database?",
            CloseAction::Reconnect(_) => "Discard changes and reconnect?",
        },
        work_blocked,
    )
}

/// Asked before the window's close button closes several connections at once. It
/// is laid out as the discard confirmation is.
fn close_all_confirmation(ctx: &egui::Context, open: usize) -> Option<bool> {
    let mut answer = None;
    let frame = egui::Frame::popup(&ctx.style())
        .inner_margin(16)
        .corner_radius(16);
    let modal = egui::Modal::new(egui::Id::new("close-all-connections"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(244.0);
            ui.label(egui::RichText::new("Close Rustable?").strong());
            ui.add_space(8.0);
            ui.label(format!("{open} connections are open."));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let size = egui::vec2(118.0, crate::controls::BUTTON_HEIGHT);
                for (label, choice) in [("Cancel", false), ("Close all", true)] {
                    if ui
                        .add_sized(size, egui::Button::new(label).corner_radius(14))
                        .clicked()
                    {
                        answer = Some(choice);
                    }
                }
            });
        });
    if modal.should_close() {
        answer = Some(false);
    }
    answer
}

pub(crate) fn discard_confirmation(
    ctx: &egui::Context,
    message: &str,
    work_blocked: bool,
) -> Option<bool> {
    let mut answer = None;
    let frame = egui::Frame::popup(&ctx.style())
        .inner_margin(16)
        .corner_radius(16);
    let modal = egui::Modal::new(egui::Id::new("discard-before-close"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(244.0);
            ui.label(
                egui::RichText::new(if work_blocked {
                    "Work in progress"
                } else {
                    "Warning"
                })
                .strong(),
            );
            ui.add_space(8.0);
            if work_blocked {
                ui.label("Wait for running work and finish open transactions before continuing.");
            } else {
                ui.label(message);
                ui.label(format!(
                    "Save changes with {}.",
                    crate::icons::shortcut(ctx, false, "S")
                ));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let size = egui::vec2(118.0, crate::controls::BUTTON_HEIGHT);
                if ui
                    .add_sized(size, egui::Button::new("Cancel").corner_radius(14))
                    .clicked()
                {
                    answer = Some(false);
                }
                if ui
                    .add_enabled(
                        !work_blocked,
                        egui::Button::new("Discard")
                            .min_size(size)
                            .corner_radius(14),
                    )
                    .clicked()
                {
                    answer = Some(true);
                }
            });
        });
    if modal.should_close() {
        answer = Some(false);
    }
    answer
}

/// One open connection. It no longer has a native window of its own; `id` is only
/// its stable key.
struct SessionWindow {
    id: egui::ViewportId,
    title: String,
    /// The saved profile it was asked for, known before the connection is made.
    profile: Option<crate::connection_profiles::ProfileId>,
    request: Option<WindowRequest>,
    app: Option<Box<Rustable>>,
    parked: Vec<Box<Rustable>>,
    active_slot: usize,
    closed: bool,
    connected: bool,
}

impl SessionWindow {
    /// Known while connecting and after a failure too, so the tile shows its
    /// group from the start and can still be edited.
    fn profile_id(&self) -> Option<crate::connection_profiles::ProfileId> {
        self.app
            .as_ref()
            .and_then(|app| app.workspace_profile_id())
            .or(self.profile)
    }

    /// The workspace says when its connect failed. The specialized browsers connect
    /// on their own and have no such message.
    fn failed(&self) -> bool {
        self.request.is_none()
            && self.app.as_ref().is_some_and(|app| {
                app.connection_unreachable()
                    || (!app.has_query_tabs() && !app.has_connection() && !app.close_work_blocked())
            })
    }

    /// Failed with nothing running: a new request may take its place.
    fn replaceable(&self) -> bool {
        self.failed() && !self.close_blocked()
    }

    fn apps(&self) -> impl Iterator<Item = &Rustable> {
        self.app.iter().chain(self.parked.iter()).map(Box::as_ref)
    }

    fn close_blocked(&self) -> bool {
        self.request.is_some() || self.apps().any(Rustable::close_blocked)
    }

    fn switch_workspace(&mut self, index: usize) {
        let target = self.parked.remove(index);
        let next_slot = index + usize::from(index >= self.active_slot);
        #[allow(unused_mut)]
        if let Some(mut previous) = self.app.replace(target) {
            #[cfg(unix)]
            previous.pause_matrix(false);
            let previous_slot = self.active_slot - usize::from(next_slot < self.active_slot);
            self.parked.insert(previous_slot, previous);
        }
        self.active_slot = next_slot;
    }

    fn close_workspace(&mut self, slot: usize) -> Result<Box<Rustable>, &'static str> {
        let active = slot == self.active_slot;
        let index = slot.saturating_sub(usize::from(slot > self.active_slot));
        let target = if active {
            self.app.as_deref()
        } else {
            self.parked.get(index).map(Box::as_ref)
        }
        .ok_or("Database workspace is no longer open.")?;
        if target.close_blocked() {
            if !active {
                self.switch_workspace(index);
            }
            return Err(
                "Finish the transaction, save or discard pending edits, and wait for running work before closing this database. SQL drafts are retained.",
            );
        }
        if active {
            let closed = self.app.take().unwrap();
            if self.parked.is_empty() {
                self.closed = true;
            } else {
                self.active_slot = self.active_slot.min(self.parked.len() - 1);
                self.app = Some(self.parked.remove(self.active_slot));
            }
            Ok(closed)
        } else {
            let closed = self.parked.remove(index);
            if slot < self.active_slot {
                self.active_slot -= 1;
            }
            Ok(closed)
        }
    }

    fn connection_completed(&mut self, connected: bool) -> bool {
        let completed = connected && !self.connected;
        self.connected |= connected;
        completed
    }
}

pub struct SessionWindows {
    #[cfg(unix)]
    matrix: Option<crate::matrix::Bridge>,
    #[cfg(not(target_arch = "wasm32"))]
    crash_prompt: Option<crate::crash_log::CrashPrompt>,
    root: Rustable,
    windows: Vec<SessionWindow>,
    next_id: u64,
    /// The connection whose workspace fills the window, or returns to it when the
    /// manager steps aside. `None` only while no connection is open.
    active: Option<egui::ViewportId>,
    /// The manager has the main area although connections are open.
    manager_open: bool,
    strip_icons_only: bool,
    switcher: Option<connection_switcher::Switcher>,
    opening: Option<Opening>,
    close_source: Option<CloseSource>,
    quitting: bool,
    close_confirmation: Option<CloseAction>,
    native_menu_installed: bool,
    /// Once per launch, on the first frame.
    fit_window: bool,
    update_save_error: Option<String>,
    /// The window was made without system decorations, for the app to draw its
    /// title bar in the toolbar's row. The preference can still turn that off.
    own_title_bar: bool,
    /// What the window was last told about system decorations.
    decorated: bool,
    normal_size: NormalSize,
}
impl SessionWindows {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::scroll_response::install(&cc.egui_ctx);
        crate::updates::initialize(&cc.egui_ctx);
        Self {
            #[cfg(unix)]
            matrix: None,
            #[cfg(not(target_arch = "wasm32"))]
            crash_prompt: crate::crash_log::CrashPrompt::load(),
            strip_icons_only: cc
                .storage
                .and_then(|storage| eframe::get_value(storage, STRIP_ICONS_ONLY))
                .unwrap_or_default(),
            root: Rustable::new(cc),
            windows: Vec::new(),
            next_id: 1,
            active: None,
            manager_open: false,
            switcher: None,
            opening: None,
            close_source: None,
            quitting: false,
            close_confirmation: None,
            native_menu_installed: false,
            update_save_error: None,
            fit_window: true,
            own_title_bar: crate::title_bar::SUPPORTED,
            decorated: !crate::title_bar::SUPPORTED,
            normal_size: NormalSize::restored(cc.storage),
        }
    }

    /// The connection on screen, unless the manager has the main area.
    fn showing(&self) -> Option<egui::ViewportId> {
        if self.manager_open {
            return None;
        }
        self.active.filter(|id| {
            self.windows
                .iter()
                .any(|window| window.id == *id && !window.closed)
        })
    }

    /// Only the workspace on screen stays under AI control, as with parked databases.
    fn leave_showing(&mut self, ctx: &egui::Context) {
        let showing = self.showing();
        #[allow(unused_variables)]
        if let Some(app) = self
            .windows
            .iter_mut()
            .find(|window| Some(window.id) == showing)
            .and_then(|window| window.app.as_mut())
        {
            surrender_focus(ctx);
            #[cfg(unix)]
            app.pause_matrix(false);
        }
    }

    fn activate(&mut self, ctx: &egui::Context, id: egui::ViewportId) {
        if self.showing() != Some(id) {
            self.leave_showing(ctx);
        }
        self.active = Some(id);
        self.manager_open = false;
        ctx.request_repaint();
    }

    /// Show the manager in the main area; the strip stays, and a tile leads back.
    fn open_manager(&mut self, ctx: &egui::Context) {
        self.leave_showing(ctx);
        self.manager_open = true;
        self.root.open_connection_manager();
        ctx.request_repaint();
    }

    /// Open connections in the strip's order: the order they were opened in, until
    /// a tile is moved.
    fn tiles(&self) -> Vec<connection_strip::Tile> {
        connection_strip::tiles(&self.windows, self.root.saved_connections())
    }

    fn open_switcher(&mut self) {
        if self.switcher.is_some() || self.close_confirmation.is_some() {
            return;
        }
        let selected = self
            .tiles()
            .iter()
            .position(|tile| Some(tile.id) == self.active)
            .unwrap_or(0);
        self.switcher = Some(connection_switcher::Switcher::new(selected));
    }

    fn settle_active(&mut self) {
        if !self
            .windows
            .iter()
            .any(|window| Some(window.id) == self.active)
        {
            self.active = self.tiles().first().map(|tile| tile.id);
        }
        if self.windows.is_empty() {
            self.manager_open = false;
        }
    }

    /// What the strip draws of each connection's progress: how many are connected
    /// and how many are still working.
    fn strip_progress(&self) -> (usize, usize) {
        self.windows
            .iter()
            .filter_map(|window| window.app.as_ref())
            .fold((0, 0), |(connected, busy), app| {
                (
                    connected + usize::from(app.has_connection()),
                    busy + usize::from(app.close_work_blocked()),
                )
            })
    }

    /// Every connection starts as soon as it is asked for, on screen or not.
    fn start_requests(&mut self, ctx: &egui::Context) {
        for window in &mut self.windows {
            if let Some(request) = window.request.take() {
                window.app = Some(Box::new(self.root.new_window(ctx, request)));
            }
        }
    }

    fn collect_requests(
        &mut self,
        mut replace: Option<(crate::connection_profiles::ProfileId, egui::ViewportId)>,
    ) -> Option<egui::ViewportId> {
        let requests = self.root.take_window_requests();
        let mut opened = None;
        for request in requests {
            let profile = request.identity.as_ref().map(|identity| identity.id);
            let reconnect = replace
                .take_if(|(expected, _)| Some(*expected) == profile)
                .map(|(_, id)| id);
            // A saved connection has one tile. Asking for it again shows that tile,
            // also while it is still connecting. One that failed takes the new
            // request instead, so settings edited since then apply.
            let existing = profile
                .and_then(|profile| {
                    self.windows
                        .iter()
                        .find(|window| !window.closed && window.profile_id() == Some(profile))
                })
                .map(|window| (window.id, window.replaceable()));
            let take_over = reconnect.or(existing.and_then(|(id, failed)| failed.then_some(id)));
            if let Some(id) = take_over {
                // The tile and its place are kept. SQL drafts pass through the root,
                // as they do when a connection is closed and opened again.
                if let Some(window) = self
                    .windows
                    .iter_mut()
                    .find(|window| window.id == id && !window.closed && !window.close_blocked())
                {
                    for app in window.app.take().into_iter().chain(window.parked.drain(..)) {
                        self.root.archive_window(*app);
                    }
                    window.active_slot = 0;
                    window.connected = false;
                    window.title = request.title.clone();
                    window.profile = profile;
                    window.request = Some(request);
                    opened = Some(id);
                }
                continue;
            }
            if let Some((id, _)) = existing {
                opened = Some(id);
                continue;
            }
            let id = egui::ViewportId::from_hash_of(("database-session", self.next_id));
            self.next_id += 1;
            opened = Some(id);
            // The newest connection takes the last place on the strip.
            self.windows.push(SessionWindow {
                id,
                title: request.title.clone(),
                profile,
                request: Some(request),
                app: None,
                parked: Vec::new(),
                active_slot: 0,
                closed: false,
                connected: false,
            });
        }
        opened
    }

    /// Open a saved connection without going through the manager. When the root
    /// cannot (an unsaved form, a removed profile) the manager comes up to say why.
    fn begin_opening(
        &mut self,
        ctx: &egui::Context,
        profile: crate::connection_profiles::ProfileId,
        replace: Option<egui::ViewportId>,
    ) {
        match self.root.select_saved_connection(profile) {
            Ok(()) => self.opening = Some(Opening { profile, replace }),
            Err(_) => self.open_manager(ctx),
        }
    }

    /// Ask the root for the connection until its password has loaded and the
    /// request is queued. Returns the connection a reconnect replaces.
    fn drive_opening(
        &mut self,
        ctx: &egui::Context,
    ) -> Option<(crate::connection_profiles::ProfileId, egui::ViewportId)> {
        let opening = self.opening.take()?;
        match self.root.open_selected_connection(opening.profile) {
            Ok(true) => return opening.replace.map(|id| (opening.profile, id)),
            Ok(false) => {
                self.opening = Some(opening);
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            // The manager says why: a password that could not be read, invalid settings.
            Err(_) => self.open_manager(ctx),
        }
        None
    }

    /// Close each connection that can close. The first that cannot comes on screen
    /// with the usual confirmation; any others that cannot stay open.
    fn request_close(&mut self, ctx: &egui::Context, ids: &[egui::ViewportId]) {
        let mut blocked = None;
        for window in &mut self.windows {
            if !ids.contains(&window.id) {
                continue;
            }
            if window.close_blocked() {
                blocked.get_or_insert(window.id);
            } else {
                window.closed = true;
            }
        }
        if let Some(id) = blocked
            && self.close_confirmation.is_none()
        {
            self.activate(ctx, id);
            self.close_confirmation = Some(CloseAction::Window(id));
        }
    }

    /// Open the saved connection again in the same place, from its profile as it
    /// is saved now. There is no in-place reconnect yet, so this follows the rules
    /// for closing. A failed connection with no saved profile has nothing to open
    /// again: its workspace sends the same connect.
    fn request_reconnect(&mut self, ctx: &egui::Context, id: egui::ViewportId) {
        let Some(window) = self.windows.iter_mut().find(|window| window.id == id) else {
            return;
        };
        let blocked = window.close_blocked();
        let saved = self.root.saved_connections();
        let profile = window
            .profile_id()
            .filter(|profile| saved.profile(*profile).is_some());
        match profile {
            Some(profile) if !blocked => self.begin_opening(ctx, profile, Some(id)),
            Some(_) => {
                if self.close_confirmation.is_none() {
                    self.activate(ctx, id);
                    self.close_confirmation = Some(CloseAction::Reconnect(id));
                }
            }
            None => {
                if let Some(app) = window
                    .app
                    .as_mut()
                    .filter(|app| !blocked && app.connection_unreachable())
                {
                    app.retry_connect();
                }
                self.activate(ctx, id);
            }
        }
    }

    /// Show the manager on this connection's saved profile.
    fn edit_connection(&mut self, ctx: &egui::Context, id: egui::ViewportId) {
        let profile = self
            .windows
            .iter()
            .find(|window| window.id == id)
            .and_then(SessionWindow::profile_id);
        self.root.select_manager_profile(profile);
        self.open_manager(ctx);
    }

    /// Archive and drop closed connections. If the one on screen went, its neighbour
    /// on the strip takes over; with none left the manager does.
    fn remove_closed(&mut self, ctx: &egui::Context) -> bool {
        if !self.windows.iter().any(|window| window.closed) {
            return false;
        }
        let order = self.tiles();
        if let Some(position) = order.iter().position(|tile| Some(tile.id) == self.active)
            && self.windows[order[position].index].closed
        {
            self.active = order[position + 1..]
                .iter()
                .chain(order[..position].iter().rev())
                .find(|tile| !self.windows[tile.index].closed)
                .map(|tile| tile.id);
            surrender_focus(ctx);
        }
        for window in self.windows.iter_mut().filter(|window| window.closed) {
            if let Some(app) = window.app.take() {
                self.root.archive_window(*app);
            }
            for app in window.parked.drain(..) {
                self.root.archive_window(*app);
            }
        }
        self.windows.retain(|window| !window.closed);
        if self.windows.is_empty() {
            self.manager_open = false;
            self.root.open_connection_manager();
        }
        ctx.request_repaint();
        true
    }

    fn strip_frame(&mut self, ctx: &egui::Context) {
        if self.windows.is_empty() {
            return;
        }
        let tiles = self.tiles();
        let showing = self.showing();
        #[cfg(unix)]
        let locked = self
            .windows
            .iter()
            .find(|window| Some(window.id) == showing)
            .and_then(|window| window.app.as_ref())
            .is_some_and(|app| app.matrix_interaction_locked());
        #[cfg(not(unix))]
        let locked = false;
        let Some(action) =
            connection_strip::show(ctx, &tiles, showing, self.strip_icons_only, locked)
        else {
            return;
        };
        use connection_strip::Action;
        match action {
            Action::Activate(id) => self.activate(ctx, id),
            Action::Switcher => self.open_switcher(),
            Action::NewQuery(id) => {
                self.activate(ctx, id);
                if let Some(app) = self
                    .windows
                    .iter_mut()
                    .find(|window| window.id == id)
                    .and_then(|window| window.app.as_mut())
                {
                    app.open_new_query();
                }
            }
            Action::Reconnect(id) => self.request_reconnect(ctx, id),
            Action::Edit(id) => self.edit_connection(ctx, id),
            Action::Move(from, to) => {
                if from.max(to) < self.windows.len() {
                    let window = self.windows.remove(from);
                    self.windows.insert(to, window);
                    // The strip was drawn before the move.
                    ctx.request_repaint();
                }
            }
            Action::Close(id) => self.request_close(ctx, &[id]),
            Action::CloseOthers(id) => {
                let others: Vec<_> = tiles
                    .iter()
                    .map(|tile| tile.id)
                    .filter(|other| *other != id)
                    .collect();
                self.request_close(ctx, &others);
            }
            Action::IconsOnly(icons_only) => self.strip_icons_only = icons_only,
        }
    }

    fn switcher_frame(&mut self, ctx: &egui::Context) {
        let Some(mut switcher) = self.switcher.take() else {
            return;
        };
        if self.close_confirmation.is_some() {
            return;
        }
        let order = self.root.connection_list_sections();
        let open: Vec<_> = self
            .tiles()
            .into_iter()
            .map(|tile| connection_switcher::OpenConnection {
                id: tile.id,
                profile: self.windows[tile.index].profile_id(),
                active: Some(tile.id) == self.active,
                name: tile.name,
            })
            .collect();
        // Beside the strip's add button: the popup stands on the window's bottom
        // edge, where the strip ends, and reaches upward.
        let anchor = egui::pos2(
            ctx.available_rect().left() + SWITCHER_GAP,
            ctx.content_rect().bottom() - SWITCHER_GAP,
        );
        use connection_switcher::Action;
        match switcher.show(ctx, anchor, &open, self.root.saved_connections(), &order) {
            None => self.switcher = Some(switcher),
            Some(Action::Dismiss) => {}
            Some(Action::Activate(id)) => self.activate(ctx, id),
            Some(Action::Close(id)) => {
                self.request_close(ctx, &[id]);
                if self.close_confirmation.is_none() {
                    self.switcher = Some(switcher);
                }
            }
            Some(Action::Open(profile)) => {
                // One that failed is asked for again and takes the new request.
                let open = self
                    .windows
                    .iter()
                    .find(|window| !window.closed && window.profile_id() == Some(profile))
                    .filter(|window| !window.replaceable())
                    .map(|window| window.id);
                match open {
                    Some(id) => self.activate(ctx, id),
                    None => self.begin_opening(ctx, profile, None),
                }
            }
            Some(Action::New) => {
                self.open_manager(ctx);
                self.root.start_new_connection();
            }
            Some(Action::Manage) => {
                let profile = self
                    .windows
                    .iter()
                    .find(|window| Some(window.id) == self.active)
                    .and_then(SessionWindow::profile_id);
                self.root.select_manager_profile(profile);
                self.open_manager(ctx);
            }
        }
    }

    fn close_work_blocked(&self, action: CloseAction) -> bool {
        if action == CloseAction::Quit && self.root.close_work_blocked() {
            return true;
        }
        self.windows
            .iter()
            .filter(|window| match action {
                CloseAction::Quit | CloseAction::CloseAll(_) => true,
                CloseAction::Window(id)
                | CloseAction::Database(id, _)
                | CloseAction::Reconnect(id) => window.id == id,
            })
            .any(|window| {
                if window.request.is_some() {
                    return true;
                }
                match action {
                    CloseAction::Database(_, slot) => {
                        let index = slot.saturating_sub(usize::from(slot > window.active_slot));
                        let app = if slot == window.active_slot {
                            window.app.as_deref()
                        } else {
                            window.parked.get(index).map(Box::as_ref)
                        };
                        app.is_none_or(Rustable::close_work_blocked)
                    }
                    _ => window
                        .app
                        .iter()
                        .chain(window.parked.iter())
                        .any(|app| app.close_work_blocked()),
                }
            })
    }

    fn confirm_close(&mut self, action: CloseAction, ctx: &egui::Context) {
        // Recheck every affected workspace before discarding anything.
        if self.close_work_blocked(action) {
            return;
        }
        if action == CloseAction::Quit {
            self.root.discard_for_close();
        }
        let mut reconnect = None;
        for window in &mut self.windows {
            match action {
                CloseAction::Quit => {
                    for app in window.app.iter_mut().chain(window.parked.iter_mut()) {
                        app.discard_for_close();
                    }
                }
                CloseAction::Window(id) if id == window.id => {
                    for app in window.app.iter_mut().chain(window.parked.iter_mut()) {
                        app.discard_for_close();
                    }
                    window.closed = true;
                }
                CloseAction::Reconnect(id) if id == window.id => {
                    for app in window.app.iter_mut().chain(window.parked.iter_mut()) {
                        app.discard_for_close();
                    }
                    reconnect = window.profile_id().map(|profile| (profile, id));
                }
                CloseAction::Database(id, slot) if id == window.id => {
                    let index = slot.saturating_sub(usize::from(slot > window.active_slot));
                    let app = if slot == window.active_slot {
                        window.app.as_deref_mut()
                    } else {
                        window.parked.get_mut(index).map(Box::as_mut)
                    };
                    if let Some(app) = app {
                        app.discard_for_close();
                    }
                    if let Ok(app) = window.close_workspace(slot) {
                        self.root.archive_window(*app);
                    }
                }
                _ => {}
            }
        }
        if let Some((profile, id)) = reconnect {
            self.begin_opening(ctx, profile, Some(id));
        }
        if action == CloseAction::Quit {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
impl eframe::App for SessionWindows {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // AppKit termination is synchronous. Fail closed while UI state changes;
        // publish readiness only after every connection has updated.
        crate::native_menu::set_blocked(true);
        // The preference is the way back to the system's title bar, and takes
        // effect at once: the layouts ask `title_bar::own` every frame.
        let own_title_bar = self.own_title_bar && !self.root.system_title_bar();
        crate::title_bar::set(ctx, own_title_bar, self.own_title_bar);
        if self.decorated == own_title_bar {
            self.decorated = !own_title_bar;
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(self.decorated));
        }
        ctx.input(|input| {
            self.normal_size
                .observe(input.viewport(), input.viewport_rect().size(), input.time);
        });
        if std::mem::take(&mut self.fit_window) {
            // Eframe has restored the size the user left, or opened at the default.
            // That size is kept; it is only raised to the minimum where the
            // platform did not, and the minimum is lowered for a small display.
            // The size is the drawn area's, as in `NormalSize::observe`.
            let (inner, monitor) =
                ctx.input(|input| (input.viewport_rect().size(), input.viewport().monitor_size));
            let (minimum, size) = window_fit(Some(inner), monitor);
            if minimum != MIN_WINDOW_SIZE {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(minimum));
            }
            if let Some(size) = size {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        }
        if !self.native_menu_installed {
            self.native_menu_installed = crate::native_menu::install(ctx);
        }
        crate::updates::poll();
        let mut quit_requested = consume_quit(ctx) || crate::native_menu::take_requested();
        // The window's own close button, which asks before it closes several
        // connections. The quit shortcut and the menu's Quit do not.
        let mut window_close = false;
        egui_extras::install_image_loaders(ctx);
        self.start_requests(ctx);
        // A workspace with nothing left to close, and the manager, still ask their
        // window to close. That is the one window now, so answer for them: close the
        // connection, or step back from the manager. Anything else is the user
        // closing the app.
        let close_source = self.close_source.take();
        if ctx.input(|input| input.viewport().close_requested()) && !self.quitting {
            match close_source {
                Some(CloseSource::Connection(id)) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.request_close(ctx, &[id]);
                }
                Some(CloseSource::Manager) if !self.windows.is_empty() => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.manager_open = false;
                }
                _ => {
                    quit_requested = true;
                    window_close = true;
                }
            }
        }
        let mut closed_window = self.remove_closed(ctx);
        self.settle_active();
        #[cfg(all(unix, feature = "qa"))]
        if std::env::var_os("RUSTABLE_MATRIX_CONNECTOR_QA").is_some() {
            self.root.open_matrix_connector();
            self.crash_prompt = None;
        }
        // The strip comes before every other panel so it has the window's full height.
        self.strip_frame(ctx);
        set_workspace_width(ctx);
        closed_window |= self.remove_closed(ctx);
        self.switcher_frame(ctx);
        closed_window |= self.remove_closed(ctx);
        let replace = self.drive_opening(ctx);
        // The switcher owns the keyboard as the confirmation does: no workspace or
        // manager shortcut may act behind either.
        set_close_confirmation_open(
            ctx,
            self.close_confirmation.is_some() || self.switcher.is_some(),
        );
        let showing = self.showing();
        if showing.is_none() {
            let closes = close_commands(ctx);
            quit_requested |= self.root.render_launcher(ctx);
            if close_commands(ctx) > closes {
                self.close_source = Some(CloseSource::Manager);
            }
            #[cfg(all(unix, feature = "qa"))]
            if self.matrix.is_some() {
                crate::matrix::capture_launcher(ctx);
            }
        }
        // The prompts are the process's own queue. In a test binary the tests of
        // `ssh_prompt` fill it while these run, and their dialog would open over
        // whatever window a test here is drawing, taking its clicks.
        if !cfg!(test) {
            crate::ssh_prompt::show(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self
            .crash_prompt
            .as_mut()
            .is_some_and(|prompt| prompt.show(ctx))
        {
            self.crash_prompt = None;
        }
        let mut shared_changed = self.root.publish_shared_preferences();
        let opened_window = self.collect_requests(replace);
        self.start_requests(ctx);
        #[cfg(unix)]
        self.poll_matrix(ctx);
        let mut closed_database = false;
        let mut switcher_requested = false;
        let mut edit_requested = None;
        let mut close_requested = None;
        let strip_progress = self.strip_progress();
        for window in &mut self.windows {
            if Some(window.id) != showing {
                // Off screen a connection only keeps up with its worker and the
                // shared preferences, like a parked database. Nothing here asks for
                // a frame: a worker wakes the window when it has a reply.
                for app in window.app.iter_mut().chain(window.parked.iter_mut()) {
                    app.poll_with_notifications(ctx);
                    app.poll_specialized();
                    self.root.sync_window_preferences(app);
                    self.root.sync_window_profile(app);
                    shared_changed |= self.root.merge_window_preferences(app);
                }
                if let Some(app) = &window.app
                    && app.has_connection()
                    && window.title != app.active_connection_name()
                {
                    window.title = app.active_connection_name().to_owned();
                    ctx.request_repaint();
                }
                continue;
            }
            for app in &mut window.parked {
                app.poll_with_notifications(ctx);
                self.root.sync_window_preferences(app);
                self.root.sync_window_profile(app);
                shared_changed |= self.root.merge_window_preferences(app);
            }
            let requests = window
                .app
                .as_mut()
                .map(|app| app.take_window_requests())
                .unwrap_or_default();
            for request in requests {
                let database = match &request.connection {
                    WindowConnection::Mysql(config) | WindowConnection::SingleStore(config) => {
                        Some(config.database.as_str())
                    }
                    WindowConnection::Postgres(config) => Some(config.database.as_str()),
                    _ => None,
                };
                if let Some(index) = window
                    .parked
                    .iter()
                    .position(|app| app.workspace_database() == database)
                {
                    window.switch_workspace(index);
                } else {
                    let target = Box::new(self.root.new_window(ctx, request));
                    #[allow(unused_mut)]
                    match window.app.replace(target) {
                        // The first pick from a blank-database connection switches
                        // databases; the temporary connection is not kept open.
                        Some(previous) if previous.replaced_on_database_pick() => {
                            self.root.archive_window(*previous);
                        }
                        Some(mut previous) => {
                            #[cfg(unix)]
                            previous.pause_matrix(false);
                            window.parked.insert(window.active_slot, previous);
                            window.active_slot = window.parked.len();
                        }
                        None => window.active_slot = window.parked.len(),
                    }
                }
            }
            let closes = close_commands(ctx);
            {
                let Some(app) = window.app.as_mut() else {
                    // Nothing of the connection is drawn yet, and the bar holds
                    // the window's only buttons.
                    if own_title_bar {
                        crate::title_bar::plain(ctx, &window.title);
                    }
                    continue;
                };
                app.manager_shortcut(ctx);
                // The specialized browsers have no tabs for the close shortcut to
                // close first, and left it to their window. macOS sends theirs
                // through the menu's Close instead.
                if !app.has_query_tabs()
                    && self.close_confirmation.is_none()
                    && self.switcher.is_none()
                    && ctx.input_mut(|input| {
                        input.consume_key(egui::Modifiers::COMMAND, egui::Key::W)
                    })
                {
                    close_requested = Some(window.id);
                }
                self.root.sync_window_preferences(app);
                self.root.sync_window_profile(app);
                #[cfg(unix)]
                if let Some(bridge) = &self.matrix {
                    app.offer_matrix_connection(bridge.connector.as_ref());
                }
                app.begin_workspace_frame(ctx);
            }
            let mut switch = None;
            let mut close_database = None;
            if !window.parked.is_empty() {
                egui::SidePanel::left("database-workspaces")
                    .exact_width(92.0)
                    .resizable(false)
                    .frame(egui::Frame::new().fill(ctx.style().visuals.extreme_bg_color))
                    .show(ctx, |ui| {
                        #[cfg(unix)]
                        if window
                            .app
                            .as_ref()
                            .is_some_and(|app| app.matrix_interaction_locked())
                        {
                            ui.visuals_mut().disabled_alpha = 0.82;
                            ui.disable();
                        }
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for slot in 0..=window.parked.len() {
                            let active = slot == window.active_slot;
                            let parked_index =
                                slot.saturating_sub(usize::from(slot > window.active_slot));
                            let app = if active {
                                window.app.as_deref()
                            } else {
                                Some(window.parked[parked_index].as_ref())
                            };
                            if let Some(app) = app {
                                let name = app.workspace_database().unwrap_or("Connecting…");
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 90.0),
                                    egui::Sense::click(),
                                );
                                if active {
                                    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
                                } else {
                                    ui.painter().line_segment(
                                        [rect.right_top(), rect.right_bottom()],
                                        ui.visuals().widgets.noninteractive.bg_stroke,
                                    );
                                }
                                crate::app::navigator::paint_database_icon(
                                    ui.painter(),
                                    rect.center_top() + egui::vec2(0.0, 31.0),
                                    app.workspace_color(),
                                    24.0,
                                );
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    name.into(),
                                    egui::FontId::proportional(12.0),
                                    ui.visuals().text_color(),
                                );
                                job.wrap.max_width = rect.width() - 12.0;
                                job.wrap.max_rows = 1;
                                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.center().x - galley.size().x * 0.5,
                                        rect.top() + 57.0,
                                    ),
                                    galley,
                                    ui.visuals().text_color(),
                                );
                                response.context_menu(|ui| {
                                    if ui.button("Close database").clicked() {
                                        close_database = Some(slot);
                                        ui.close();
                                    }
                                });
                                if response.on_hover_text(name).clicked() && !active {
                                    switch = Some(parked_index);
                                }
                            }
                        }
                    });
            }
            if let Some(index) = switch {
                window.switch_workspace(index);
                surrender_focus(ctx);
            }
            if let Some(slot) = close_database {
                match window.close_workspace(slot) {
                    Ok(app) => {
                        self.root.archive_window(*app);
                        closed_database = true;
                        shared_changed = true;
                        surrender_focus(ctx);
                    }
                    Err(_) => {
                        self.close_confirmation = Some(CloseAction::Database(window.id, slot));
                    }
                }
                if window.closed {
                    continue;
                }
            }
            let Some(app) = window.app.as_mut() else {
                continue;
            };
            app.manager_shortcut(ctx);
            self.root.sync_window_preferences(app);
            if self.root.sync_window_profile(app) {
                ctx.request_repaint();
            }
            set_close_confirmation_open(
                ctx,
                self.close_confirmation.is_some() || self.switcher.is_some(),
            );
            app.render_workspace_frame(ctx);
            #[cfg(all(unix, feature = "qa"))]
            if self.matrix.is_some()
                && window.id == egui::ViewportId::from_hash_of("matrix-fixture")
            {
                app.grant_matrix_fixture(ctx);
            }
            if app.has_connection() && window.title != app.active_connection_name() {
                window.title = app.active_connection_name().to_owned();
                ctx.request_repaint();
            }
            shared_changed |= self.root.merge_window_preferences(app);
            // The connection bar and the manager shortcut ask for the manager; with
            // a workspace on screen that means the switcher. "Edit connection…" asks
            // for both, so it is read first and answered with the manager itself.
            if app.take_connection_edit_request() {
                app.take_manager_request();
                edit_requested = Some(window.id);
            } else {
                switcher_requested |= app.take_manager_request();
            }
            if close_commands(ctx) > closes {
                self.close_source = Some(CloseSource::Connection(window.id));
            }
            let connected = app.has_connection();
            window.connection_completed(connected);
        }
        if let Some(id) = edit_requested {
            self.edit_connection(ctx, id);
        } else if switcher_requested {
            self.open_switcher();
        }
        if let Some(id) = close_requested {
            self.request_close(ctx, &[id]);
        }
        if self.strip_progress() != strip_progress {
            // The strip was drawn before this frame's replies; show their outcome.
            ctx.request_repaint();
        }
        if shared_changed {
            ctx.request_repaint();
            for window in &mut self.windows {
                if let Some(app) = &mut window.app {
                    self.root.sync_window_preferences(app);
                }
            }
        }
        let close_answer = self
            .close_confirmation
            .and_then(|action| close_confirmation(ctx, action, self.close_work_blocked(action)));
        if let Some(answer) = close_answer
            && let Some(action) = self.close_confirmation.take()
        {
            if answer {
                if let CloseAction::CloseAll(_) = action {
                    // Checked again below, as any quit is: edits or work that began
                    // meanwhile are asked about and not lost.
                    quit_requested = true;
                    window_close = false;
                } else if self.close_work_blocked(action) {
                    self.close_confirmation = Some(action);
                } else {
                    self.confirm_close(action, ctx);
                }
            }
            ctx.request_repaint();
        }
        closed_window |= self.remove_closed(ctx);
        if (closed_window || closed_database)
            && let Some(storage) = frame.storage_mut()
        {
            self.save(storage);
            storage.flush();
        }
        if let Some(id) = opened_window.filter(|_| !self.quitting) {
            // The new connection owns its progress and errors from here.
            self.activate(ctx, id);
        }
        // Over everything else: the resize zones, and the bar's own buttons while
        // a dialog has the window.
        crate::title_bar::window_frame(ctx);
        if crate::title_bar::take_close_request(ctx) && !self.quitting {
            // The bar's close button is the window's, as the system's is: the same
            // questions are asked before anything closes.
            quit_requested = true;
            window_close = true;
        }
        let blocked_window = self.windows.iter().position(SessionWindow::close_blocked);
        if quit_requested {
            if self.root.close_blocked() || blocked_window.is_some() {
                self.quitting = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close_confirmation = Some(CloseAction::Quit);
                self.switcher = None;
                // Bring what is holding the app open on screen.
                match blocked_window {
                    Some(index) => {
                        let id = self.windows[index].id;
                        self.activate(ctx, id);
                    }
                    None => self.open_manager(ctx),
                }
            } else if window_close && self.windows.len() > 1 {
                // Nothing would be lost, but several connections would close at once.
                self.quitting = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close_confirmation = Some(CloseAction::CloseAll(self.windows.len()));
                self.switcher = None;
            } else {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        let blocked = self.root.close_blocked() || blocked_window.is_some();
        crate::native_menu::set_blocked(blocked);
        if crate::updates::restart_pending() && blocked {
            egui::Window::new("Update ready").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label("Finish running work, commit or roll back SQL transactions, and save or discard database edits in all connections.");
                ui.label("Rustable will save your SQL drafts and restart to install the update when ready.");
            });
        }
        if let Some(error) = self.update_save_error.clone() {
            egui::Window::new("Update restart postponed")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(
                        "Could not save your SQL drafts and settings. Rustable will stay open.",
                    );
                    ui.label(error);
                    if ui.button("Retry saving").clicked() {
                        self.update_save_error = None;
                    }
                });
        }
        if crate::updates::restart_pending() && !blocked && self.update_save_error.is_none() {
            // Persist every connection's drafts/preferences before releasing Sparkle's restart.
            if let Some(storage) = frame.storage_mut() {
                self.save(storage);
                match storage.flush_and_wait() {
                    Ok(()) => crate::updates::resume_restart(),
                    Err(error) => self.update_save_error = Some(error.to_string()),
                }
            } else {
                self.update_save_error = Some("Persistent storage is unavailable.".into());
            }
        }
    }
    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(5)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::title_bar::release_pointer(ctx, raw_input);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.normal_size.keep(storage);
        eframe::set_value(storage, STRIP_ICONS_ONLY, &self.strip_icons_only);
        // Builds from before the one window resize it to the launcher's size once
        // unless this is set. Nothing here reads it any more.
        storage.set_string(LAUNCHER_SIZE_MIGRATION, "done".into());
        // Child documents join the recovery pool, never overwrite root profiles or
        // execute automatically after restart. Password-bearing requests are excluded.
        for window in &mut self.windows {
            for app in window.app.iter_mut().chain(window.parked.iter_mut()) {
                self.root.merge_window_preferences(app);
            }
        }
        let documents = self
            .windows
            .iter()
            .flat_map(|window| window.app.iter().chain(window.parked.iter()))
            .flat_map(|app| app.recovery_documents())
            .collect();
        self.root.save_with_window_documents(storage, documents);
    }
}

fn consume_quit(ctx: &egui::Context) -> bool {
    ctx.input_mut(|input| {
        let mut requested = false;
        input.events.retain(|event| {
            let matched = matches!(event, egui::Event::Key { key: egui::Key::Q, pressed: true, modifiers, .. }
                if modifiers.matches_exact(egui::Modifiers::COMMAND));
            requested |= matched;
            !matched
        });
        requested
    })
}

/// The smallest size the window may have on this display, and the size to grow to
/// when it is below that. The window is never asked to be smaller than it is.
fn window_fit(
    inner: Option<egui::Vec2>,
    monitor: Option<egui::Vec2>,
) -> (egui::Vec2, Option<egui::Vec2>) {
    let minimum = monitor
        .filter(|size| size.is_finite() && size.x > 160.0 && size.y > 160.0)
        .map_or(MIN_WINDOW_SIZE, |size| {
            MIN_WINDOW_SIZE.min(size - egui::vec2(48.0, 100.0))
        });
    let size = inner
        .filter(|size| size.is_finite() && (size.x < minimum.x || size.y < minimum.y))
        .map(|size| size.max(minimum));
    (minimum, size)
}

#[cfg(test)]
mod launcher_tests {
    use super::*;

    pub(super) fn test_window() -> SessionWindow {
        SessionWindow {
            id: egui::ViewportId::from_hash_of("test-session"),
            title: "Test".into(),
            profile: None,
            request: None,
            app: None,
            parked: Vec::new(),
            active_slot: 0,
            closed: false,
            connected: false,
        }
    }

    pub(super) fn test_manager(ctx: &egui::Context) -> SessionWindows {
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        SessionWindows {
            #[cfg(unix)]
            matrix: None,
            #[cfg(not(target_arch = "wasm32"))]
            crash_prompt: None,
            root: Rustable::new(&cc),
            windows: vec![],
            next_id: 1,
            active: None,
            manager_open: false,
            strip_icons_only: false,
            switcher: None,
            opening: None,
            close_source: None,
            quitting: false,
            close_confirmation: None,
            native_menu_installed: false,
            fit_window: false,
            update_save_error: None,
            // Today's layout on every platform, unless a test asks for the bar.
            own_title_bar: false,
            decorated: true,
            normal_size: NormalSize::default(),
        }
    }

    #[test]
    #[ignore = "manual discard-confirmation CPU benchmark"]
    fn discard_confirmation_frame_benchmark() {
        for blocked in [false, true] {
            let ctx = egui::Context::default();
            let mut samples = Vec::new();
            for frame in 0..180 {
                let start = std::time::Instant::now();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(760.0, 600.0),
                        )),
                        time: Some(frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 }),
                        ..Default::default()
                    },
                    |ctx| {
                        close_confirmation(ctx, CloseAction::Quit, blocked);
                    },
                );
                let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(&format!("close/confirmation/{blocked}"), &samples);
        }
    }

    /// `groups` groups of ten saved SQLite profiles, and ten more with no group.
    fn save_many(manager: &mut SessionWindows, groups: usize) {
        use crate::connection_profiles::{ConnectionKind, Profile};
        let saved = manager.root.saved_connections_mut();
        for group in 0..=groups {
            let id = (group < groups).then(|| saved.add_group(format!("Project {group}")).unwrap());
            for index in 0..10 {
                let mut profile = Profile::draft(
                    format!("Project {group} database {index}"),
                    ConnectionKind::SQLite {
                        path: format!("/srv/project-{group}/database-{index}.sqlite").into(),
                    },
                );
                profile.group = id;
                saved.add_profile(profile).unwrap();
            }
        }
    }

    /// CPU cost of the one-window shell: the strip, the switcher, and whole frames
    /// with several connections open. In-memory fixtures only; nothing is connected
    /// to and no saved connection is read.
    #[test]
    #[ignore = "manual one-window shell CPU benchmark"]
    fn connection_shell_frame_benchmark() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        // Frame 100 follows a 30 second pause: the first interaction after idle.
        let time = |frame: usize| frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for (open, groups) in [(2, 2), (12, 20)] {
            let ctx = egui::Context::default();
            crate::fonts::install(&ctx);
            let mut manager = test_manager(&ctx);
            save_many(&mut manager, groups);
            let saved = manager.root.saved_connections().profiles.len();
            // Every other group has an open connection, so the tiles interleave.
            for index in 0..open {
                let profile = &manager.root.saved_connections().profiles[index * 17 % saved];
                let mut window = test_window();
                window.id = egui::ViewportId::from_hash_of(("benchmark-session", index));
                window.title = profile.name.clone();
                window.profile = Some(profile.id);
                manager.windows.push(window);
            }
            let showing = manager.windows.first().map(|window| window.id);
            manager.active = showing;
            let mut run = |name: &str, switcher: bool| {
                let mut samples = Vec::new();
                // Each run continues the context's clock: time never goes back.
                let started = if switcher { 100.0 } else { 0.0 };
                if switcher {
                    manager.open_switcher();
                }
                for frame in 0..180 {
                    let events = if switcher {
                        // Walk the list, which keeps the selected row in view.
                        vec![key(if frame % 40 < 20 {
                            egui::Key::ArrowDown
                        } else {
                            egui::Key::ArrowUp
                        })]
                    } else {
                        // Scroll the tiles, and point at a different one each frame.
                        let pos = egui::pos2(34.0, 30.0 + (frame % 12) as f32 * 60.0);
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0.0, if frame % 40 < 20 { -12.0 } else { 12.0 }),
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]
                    };
                    let start = std::time::Instant::now();
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(started + time(frame)),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui_extras::install_image_loaders(ctx);
                            manager.strip_frame(ctx);
                            manager.switcher_frame(ctx);
                        },
                    );
                    let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                    if frame >= 20 {
                        samples.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                assert_eq!(manager.switcher.is_some(), switcher);
                manager.switcher = None;
                samples.sort_by(f64::total_cmp);
                crate::ui_benchmark::report(
                    &format!("shell/{name}/{open}-open/{saved}-saved"),
                    &samples,
                );
            };
            run("strip", false);
            run("switcher", true);
        }
        // Whole frames of the window, with real in-memory connections: one on screen
        // and the rest polled off screen. Then a different one on screen each frame.
        for count in [1, 8] {
            let mut harness = Harness::new();
            let ids: Vec<_> = (0..count)
                .map(|index| harness.open_demo(&format!("Connection {index}")))
                .collect();
            harness.settle();
            for switch in [false, true] {
                if switch && count == 1 {
                    continue;
                }
                let ctx = harness.ctx.clone();
                let mut samples = Vec::new();
                // After the frames that connected them, and after the run before.
                let started = if switch { 2000.0 } else { 1000.0 };
                for frame in 0..180 {
                    if switch {
                        harness.manager.activate(&ctx, ids[frame % count]);
                    }
                    let start = std::time::Instant::now();
                    let output = harness.frame_at(vec![], Some(started + time(frame)));
                    let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                    if frame >= 20 {
                        samples.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                assert_eq!(harness.ids(), ids);
                samples.sort_by(f64::total_cmp);
                crate::ui_benchmark::report(
                    &format!(
                        "shell/window/{count}-connections/{}",
                        if switch { "switch" } else { "idle" }
                    ),
                    &samples,
                );
            }
        }
    }

    #[test]
    fn confirmation_rechecks_all_workspaces_before_closing() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut manager = test_manager(&ctx);
        let mut window = test_window();
        let id = window.id;
        window.app = Some(Box::new(Rustable::new(&cc)));
        window.parked.push(Box::new(Rustable::new_demo(&cc)));
        manager.windows.push(window);
        manager.confirm_close(CloseAction::Quit, &ctx);
        assert!(!manager.quitting);
        manager.confirm_close(CloseAction::Window(id), &ctx);
        assert!(!manager.windows[0].closed);
        // Closing a clean database need not close or discard its busy neighbor.
        manager.confirm_close(CloseAction::Database(id, 0), &ctx);
        assert!(!manager.windows[0].closed);
        assert!(
            manager.windows[0]
                .app
                .as_ref()
                .unwrap()
                .close_work_blocked()
        );
        assert!(manager.windows[0].parked.is_empty());
        manager.windows[0].app = Some(Box::new(Rustable::new(&cc)));
        manager.confirm_close(CloseAction::Window(id), &ctx);
        assert!(manager.windows[0].closed);
    }

    #[test]
    fn discard_confirmation_buttons_cancel_or_explicitly_discard() {
        fn center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| center(shape, label)),
                _ => None,
            }
        }
        for (blocked, label, expected) in [
            (false, "Cancel", Some(false)),
            (false, "Discard", Some(true)),
            (true, "Cancel", Some(false)),
            (true, "Discard", None),
        ] {
            let ctx = egui::Context::default();
            let mut answer = None;
            let mut render = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(760.0, 600.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        answer = close_confirmation(ctx, CloseAction::Quit, blocked);
                    },
                )
            };
            render(vec![]);
            let output = render(vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| center(&shape.shape, label))
                .unwrap();
            for pressed in [true, false] {
                render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(answer, expected);
        }
    }

    #[test]
    fn close_confirmation_escape_cancels_and_enter_does_not_discard() {
        // The question before several connections close answers to the same keys.
        for (action, blocked) in [
            (CloseAction::Quit, false),
            (CloseAction::Quit, true),
            (CloseAction::CloseAll(2), false),
        ] {
            let ctx = egui::Context::default();
            let _ = ctx.run(Default::default(), |ctx| {
                close_confirmation(ctx, action, blocked);
            });
            for (key, expected) in [(egui::Key::Enter, None), (egui::Key::Escape, Some(false))] {
                let _ = ctx.run(
                    egui::RawInput {
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                        ..Default::default()
                    },
                    |ctx| assert_eq!(close_confirmation(ctx, action, blocked), expected),
                );
            }
        }
    }

    #[test]
    fn closing_database_preserves_other_workspaces_and_selection() {
        for active_slot in 0..3 {
            for close_slot in 0..3 {
                let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
                let mut apps: Vec<_> = (0..3).map(|_| Box::new(Rustable::new(&cc))).collect();
                let identities: Vec<_> = apps.iter().map(|app| &**app as *const Rustable).collect();
                let mut window = test_window();
                window.app = Some(apps.remove(active_slot));
                window.parked = apps;
                window.active_slot = active_slot;
                let closed = window.close_workspace(close_slot).ok().unwrap();
                assert_eq!(&*closed as *const Rustable, identities[close_slot]);
                assert!(!window.closed);
                let mut remaining: Vec<_> = window
                    .parked
                    .iter()
                    .map(|app| &**app as *const Rustable)
                    .collect();
                remaining.insert(
                    window.active_slot,
                    &**window.app.as_ref().unwrap() as *const Rustable,
                );
                let expected: Vec<_> = identities
                    .iter()
                    .enumerate()
                    .filter_map(|(i, id)| (i != close_slot).then_some(*id))
                    .collect();
                assert_eq!(remaining, expected);
                if close_slot != active_slot {
                    assert_eq!(
                        &**window.app.as_ref().unwrap() as *const Rustable,
                        identities[active_slot]
                    );
                }
            }
        }
    }

    #[test]
    fn closing_busy_database_keeps_it_open_and_brings_it_forward() {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let mut window = test_window();
        window.app = Some(Box::new(Rustable::new(&cc)));
        // The demo's initial load remains pending until the UI polls its reply.
        window.parked.push(Box::new(Rustable::new_demo(&cc)));
        assert!(window.close_workspace(1).is_err());
        assert_eq!(window.active_slot, 1);
        assert_eq!(window.parked.len(), 1);
        assert!(!window.closed);
    }

    /// Drives whole frames the way the native backend does: a Close command comes
    /// back as a close request on the next frame, and the app exits unless that
    /// frame cancels it.
    struct Harness {
        ctx: egui::Context,
        manager: SessionWindows,
        size: egui::Vec2,
        close_requested: bool,
        exited: bool,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let manager = test_manager(&ctx);
            Self {
                ctx,
                manager,
                size: egui::vec2(1400.0, 900.0),
                close_requested: false,
                exited: false,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            self.frame_at(events, None)
        }

        fn frame_at(&mut self, events: Vec<egui::Event>, time: Option<f64>) -> egui::FullOutput {
            use eframe::App as _;
            let mut viewport = egui::ViewportInfo {
                focused: Some(true),
                ..Default::default()
            };
            let requested = std::mem::take(&mut self.close_requested);
            if requested {
                viewport.events.push(egui::ViewportEvent::Close);
            }
            let mut frame = eframe::Frame::_new_kittest();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
                events,
                time,
                focused: true,
                ..Default::default()
            };
            // As eframe does before every frame.
            self.manager.raw_input_hook(&self.ctx, &mut input);
            let output = self
                .ctx
                .run(input, |ctx| self.manager.update(ctx, &mut frame));
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            self.exited |= requested && !commands.contains(&egui::ViewportCommand::CancelClose);
            self.close_requested = commands.contains(&egui::ViewportCommand::Close);
            output
        }

        fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) -> egui::FullOutput {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }])
        }

        fn click(&mut self, pos: egui::Pos2) {
            for pressed in [true, false] {
                self.frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }

        /// Open a disposable in-memory connection, as the manager's request would.
        fn open_demo(&mut self, title: &str) -> egui::ViewportId {
            let id = egui::ViewportId::from_hash_of(("test-session", self.manager.next_id));
            self.manager.next_id += 1;
            let mut window = test_window();
            window.id = id;
            window.title = title.into();
            window.request = Some(WindowRequest {
                recover_sql: false,
                identity: None,
                title: title.into(),
                connection: WindowConnection::Demo,
            });
            self.manager.windows.push(window);
            id
        }

        /// Run frames until every connection has finished its first load.
        fn settle(&mut self) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                self.frame(vec![]);
                if !self.manager.windows.iter().any(|window| {
                    window.request.is_some() || window.apps().any(Rustable::close_work_blocked)
                }) {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "connections stayed busy"
                );
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }

        fn ids(&self) -> Vec<egui::ViewportId> {
            self.manager
                .windows
                .iter()
                .map(|window| window.id)
                .collect()
        }
    }

    /// Where `value` was painted, topmost layer first: a dialog before what it covers.
    fn painted(output: &egui::FullOutput, value: &str) -> Option<egui::Rect> {
        fn find(shape: &egui::Shape, value: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == value => {
                    Some(text.visual_bounding_rect())
                }
                egui::Shape::Vec(shapes) => {
                    shapes.iter().rev().find_map(|shape| find(shape, value))
                }
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .rev()
            .find_map(|shape| find(&shape.shape, value))
    }

    #[test]
    fn connections_share_the_window_and_the_strip_switches_between_them() {
        let mut harness = Harness::new();
        // With nothing open the manager has the window to itself: no strip.
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Welcome to Rustable").is_some());
        assert!(harness.manager.showing().is_none());
        let first = harness.open_demo("First");
        let second = harness.open_demo("Second");
        let output = harness.frame(vec![]);
        // Both connect at once, in the one window: no child viewports.
        assert_eq!(output.viewport_output.len(), 1);
        assert!(
            harness
                .manager
                .windows
                .iter()
                .all(|window| window.app.is_some())
        );
        assert_eq!(harness.manager.showing(), Some(first));
        assert!(painted(&output, "Welcome to Rustable").is_none());
        let tile = painted(&output, "Second").expect("a tile for the connection off screen");
        assert!(tile.right() < 68.0);
        harness.click(tile.center());
        assert_eq!(harness.manager.showing(), Some(second));
        // The manager shortcut opens the switcher over the workspace rather than
        // leaving it.
        harness.key(egui::Key::N, egui::Modifiers::COMMAND);
        assert!(harness.manager.switcher.is_some());
        assert_eq!(harness.manager.showing(), Some(second));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Manage connections…").is_some());
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(harness.manager.switcher.is_none());
        // Manage connections: the manager takes the main area, the strip stays, and
        // a tile leads back.
        harness.manager.open_switcher();
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        harness.click(painted(&output, "Manage connections…").unwrap().center());
        assert!(harness.manager.manager_open && harness.manager.switcher.is_none());
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Welcome to Rustable").is_some());
        assert_eq!(output.viewport_output.len(), 1);
        harness.click(tile.center());
        assert_eq!(harness.manager.showing(), Some(second));
        assert!(!harness.exited && !harness.manager.quitting);
    }

    #[test]
    fn close_shortcut_closes_the_connection_and_the_last_one_returns_to_the_manager() {
        let mut harness = Harness::new();
        let first = harness.open_demo("First");
        let second = harness.open_demo("Second");
        harness.settle();
        assert_eq!(harness.manager.showing(), Some(first));
        // The shortcut closes tabs first, as before; with none left it closes the
        // connection where it used to close that connection's window.
        for expected in [vec![second], vec![]] {
            for _ in 0..8 {
                if harness.ids() == expected {
                    break;
                }
                harness.key(egui::Key::W, egui::Modifiers::COMMAND);
                harness.frame(vec![]);
            }
            assert_eq!(harness.ids(), expected);
            assert!(!harness.exited && !harness.manager.quitting);
            assert_eq!(harness.manager.showing(), expected.first().copied());
        }
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Welcome to Rustable").is_some());
        // With no connection open the manager's own shortcut still closes the app.
        harness.key(egui::Key::W, egui::Modifiers::COMMAND);
        harness.frame(vec![]);
        assert!(harness.exited);
    }

    #[test]
    fn close_shortcut_closes_a_connection_that_has_no_tabs() {
        let mut harness = Harness::new();
        let mut window = test_window();
        window.app = Some(Box::new(Rustable::specialized_preview(
            &harness.ctx,
            "cassandra",
            crate::document_connection::Engine::Elasticsearch,
        )));
        harness.manager.windows.push(window);
        harness.frame(vec![]);
        assert!(harness.manager.showing().is_some());
        harness.key(egui::Key::W, egui::Modifiers::COMMAND);
        harness.frame(vec![]);
        assert!(harness.manager.windows.is_empty() && !harness.exited);
    }

    #[test]
    fn manager_close_shortcut_returns_to_the_open_connection() {
        let mut harness = Harness::new();
        let first = harness.open_demo("First");
        harness.settle();
        harness.manager.open_manager(&harness.ctx.clone());
        harness.frame(vec![]);
        assert!(harness.manager.showing().is_none());
        harness.key(egui::Key::W, egui::Modifiers::COMMAND);
        harness.frame(vec![]);
        assert_eq!(harness.manager.showing(), Some(first));
        assert!(!harness.exited && harness.ids() == [first]);
    }

    #[test]
    fn closing_several_keeps_the_one_with_unsaved_edits_and_asks_about_it() {
        let mut harness = Harness::new();
        let first = harness.open_demo("First");
        let second = harness.open_demo("Second");
        let third = harness.open_demo("Third");
        harness.settle();
        harness.manager.windows[1]
            .app
            .as_mut()
            .unwrap()
            .stage_change_for_test();
        let ctx = harness.ctx.clone();
        // "Close the others" from the third tile.
        harness.manager.request_close(&ctx, &[first, second]);
        harness.frame(vec![]);
        assert_eq!(harness.ids(), [second, third]);
        assert_eq!(harness.manager.showing(), Some(second));
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::Window(second))
        );
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Discard changes and close this connection?").is_some());
        harness.click(painted(&output, "Cancel").unwrap().center());
        assert_eq!(harness.manager.close_confirmation, None);
        assert_eq!(harness.ids(), [second, third]);
        harness.manager.request_close(&ctx, &[second]);
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        harness.click(painted(&output, "Discard").unwrap().center());
        harness.frame(vec![]);
        assert_eq!(harness.ids(), [third]);
        assert_eq!(harness.manager.showing(), Some(third));
        assert!(!harness.exited);
    }

    #[test]
    fn quitting_checks_every_open_connection() {
        let mut harness = Harness::new();
        let first = harness.open_demo("First");
        let second = harness.open_demo("Second");
        harness.settle();
        harness.manager.windows[1]
            .app
            .as_mut()
            .unwrap()
            .stage_change_for_test();
        assert_eq!(harness.manager.showing(), Some(first));
        // The window's own close button: nothing in the app asked for it.
        harness.close_requested = true;
        harness.frame(vec![]);
        assert!(!harness.exited && !harness.manager.quitting);
        assert_eq!(harness.manager.close_confirmation, Some(CloseAction::Quit));
        // The connection holding the app open comes on screen.
        assert_eq!(harness.manager.showing(), Some(second));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Discard changes in all connections and quit?").is_some());
        // The one question: discarding is not followed by another about closing.
        assert!(painted(&output, "Close Rustable?").is_none());
        harness.click(painted(&output, "Discard").unwrap().center());
        assert!(harness.manager.quitting);
        harness.frame(vec![]);
        assert!(harness.exited);
        // With one connection and nothing unsaved the same button closes the app
        // at once, as it does with none.
        for open in [1, 0] {
            let mut harness = Harness::new();
            if open == 1 {
                harness.open_demo("First");
            }
            harness.settle();
            harness.close_requested = true;
            harness.frame(vec![]);
            assert!(harness.exited, "{open} open");
            assert_eq!(harness.manager.close_confirmation, None);
        }
    }

    #[test]
    fn the_close_button_asks_before_it_closes_several_connections() {
        let mut harness = Harness::new();
        let ids = ["First", "Second", "Third"].map(|title| harness.open_demo(title));
        harness.settle();
        harness.manager.open_switcher();
        // The window's own close button: nothing in the app asked for it.
        harness.close_requested = true;
        harness.frame(vec![]);
        assert!(!harness.exited && !harness.manager.quitting);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(3))
        );
        // The question has the window to itself, and nothing is discarded by it.
        assert!(harness.manager.switcher.is_none());
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Close Rustable?").is_some());
        assert!(painted(&output, "3 connections are open.").is_some());
        assert!(painted(&output, "Discard").is_none());
        // It holds the keyboard as the discard confirmation and the switcher do:
        // no shortcut acts behind it, and Enter does not answer it.
        assert!(close_confirmation_open(&harness.ctx));
        harness.key(egui::Key::W, egui::Modifiers::COMMAND);
        harness.key(egui::Key::N, egui::Modifiers::COMMAND);
        harness.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(harness.ids(), ids);
        assert!(harness.manager.switcher.is_none() && !harness.exited);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(3))
        );
        // Cancel, and Escape, leave everything open and give the keyboard back.
        harness.click(painted(&output, "Cancel").unwrap().center());
        assert_eq!(harness.manager.close_confirmation, None);
        harness.frame(vec![]);
        assert!(!close_confirmation_open(&harness.ctx));
        harness.close_requested = true;
        harness.frame(vec![]);
        harness.frame(vec![]);
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert_eq!(harness.manager.close_confirmation, None);
        harness.frame(vec![]);
        assert_eq!(harness.ids(), ids);
        assert!(!harness.exited && !harness.manager.quitting);
        // Close all closes the app, without asking again.
        harness.close_requested = true;
        harness.frame(vec![]);
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        harness.click(painted(&output, "Close all").unwrap().center());
        assert!(harness.manager.quitting);
        harness.frame(vec![]);
        assert!(harness.exited);
    }

    #[test]
    fn edits_made_known_after_the_question_are_asked_about_and_not_lost() {
        let mut harness = Harness::new();
        harness.open_demo("First");
        harness.open_demo("Second");
        harness.settle();
        harness.close_requested = true;
        harness.frame(vec![]);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(2))
        );
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        harness.manager.windows[1]
            .app
            .as_mut()
            .unwrap()
            .stage_change_for_test();
        harness.click(painted(&output, "Close all").unwrap().center());
        assert!(!harness.manager.quitting);
        assert_eq!(harness.manager.close_confirmation, Some(CloseAction::Quit));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Discard changes in all connections and quit?").is_some());
        assert!(painted(&output, "Close Rustable?").is_none());
        harness.frame(vec![]);
        assert!(!harness.exited);
    }

    #[test]
    fn the_quit_shortcut_closes_several_connections_without_asking() {
        let mut harness = Harness::new();
        harness.open_demo("First");
        harness.open_demo("Second");
        harness.settle();
        harness.key(egui::Key::Q, egui::Modifiers::COMMAND);
        assert!(harness.manager.quitting);
        assert_eq!(harness.manager.close_confirmation, None);
        harness.frame(vec![]);
        assert!(harness.exited);
    }

    #[test]
    fn switcher_opens_saved_connections_and_reconnect_keeps_the_tile() {
        use crate::connection_profiles::{ConnectionKind, Profile};
        let mut harness = Harness::new();
        harness.manager.root.connection_list_mut().groups_first = true;
        let (scratch, grouped) = {
            let saved = harness.manager.root.saved_connections_mut();
            let group = saved.add_group("Meteor".into()).unwrap();
            let mut ids = Vec::new();
            for (name, group) in [("Scratch", None), ("Meteor local", Some(group))] {
                let mut profile = Profile::draft(
                    name.into(),
                    ConnectionKind::SQLite {
                        path: ":memory:".into(),
                    },
                );
                profile.group = group;
                ids.push(saved.add_profile(profile).unwrap());
            }
            (ids[0], ids[1])
        };
        let names = |harness: &mut Harness| -> Vec<String> {
            harness
                .manager
                .tiles()
                .into_iter()
                .map(|tile| tile.name)
                .collect()
        };
        // From the manager with nothing open, the switcher's search opens a saved
        // connection on Enter.
        harness.manager.open_switcher();
        harness.frame(vec![]);
        harness.frame(vec![egui::Event::Text("scratch".into())]);
        harness.key(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(harness.manager.switcher.is_none());
        harness.settle();
        assert_eq!(names(&mut harness), ["Scratch"]);
        let first = harness.manager.windows[0].id;
        assert_eq!(harness.manager.showing(), Some(first));
        assert_eq!(harness.manager.windows[0].profile_id(), Some(scratch));
        // A grouped connection opened later takes the last place, as any does.
        let ctx = harness.ctx.clone();
        harness.manager.begin_opening(&ctx, grouped, None);
        harness.settle();
        assert_eq!(names(&mut harness), ["Scratch", "Meteor local"]);
        let second = harness
            .manager
            .windows
            .iter()
            .find(|window| window.profile_id() == Some(grouped))
            .unwrap()
            .id;
        assert_eq!(harness.manager.showing(), Some(second));
        // Choosing one that is already open switches to it instead of opening it twice.
        harness.manager.open_switcher();
        harness.frame(vec![]);
        harness.frame(vec![egui::Event::Text("scratch".into())]);
        harness.key(egui::Key::Enter, egui::Modifiers::NONE);
        harness.settle();
        assert_eq!(harness.manager.windows.len(), 2);
        assert_eq!(harness.manager.showing(), Some(first));
        // Reconnect starts a fresh session in the same tile: the old one is archived
        // and the saved connection is asked for again, in place.
        let position = |harness: &Harness| {
            harness
                .manager
                .windows
                .iter()
                .position(|window| window.id == first)
                .unwrap()
        };
        let place = position(&harness);
        harness.manager.request_reconnect(&ctx, first);
        let replace = harness.manager.drive_opening(&ctx);
        assert_eq!(replace, Some((scratch, first)));
        assert_eq!(harness.manager.collect_requests(replace), Some(first));
        assert_eq!(harness.manager.windows.len(), 2);
        let window = &harness.manager.windows[place];
        assert!(window.id == first && window.app.is_none() && window.request.is_some());
        harness.settle();
        assert_eq!(names(&mut harness), ["Scratch", "Meteor local"]);
        assert_eq!(position(&harness), place);
        assert_eq!(harness.manager.windows[place].profile_id(), Some(scratch));
        assert_eq!(harness.manager.showing(), Some(first));
        assert!(!harness.exited);
    }

    /// Save a SQLite profile in the root's list, as the manager's form would.
    fn save_sqlite(
        harness: &mut Harness,
        name: &str,
        path: &std::path::Path,
    ) -> crate::connection_profiles::ProfileId {
        use crate::connection_profiles::{ConnectionKind, Profile};
        harness
            .manager
            .root
            .saved_connections_mut()
            .add_profile(Profile::draft(
                name.into(),
                ConnectionKind::SQLite { path: path.into() },
            ))
            .unwrap()
    }

    #[test]
    fn a_single_click_on_a_switcher_row_opens_or_switches_to_its_connection() {
        use crate::connection_profiles::{ConnectionKind, Profile};
        let mut harness = Harness::new();
        // The first is too long for its row: cut short, tagged, and whole on hover.
        let names = [
            "Quarry ledger, the reporting replica of the second region",
            "Scratch",
        ];
        let ids = names.map(|name| {
            let mut profile = Profile::draft(
                name.into(),
                ConnectionKind::SQLite {
                    path: ":memory:".into(),
                },
            );
            profile.environment = "Production".into();
            harness
                .manager
                .root
                .saved_connections_mut()
                .add_profile(profile)
                .unwrap()
        });
        // Every row with this name, from the top: an open connection is listed
        // above the saved ones.
        fn rows(output: &egui::FullOutput, value: &str) -> Vec<egui::Pos2> {
            fn collect(shape: &egui::Shape, value: &str, found: &mut Vec<egui::Pos2>) {
                match shape {
                    egui::Shape::Text(text) if text.galley.text() == value => {
                        found.push(text.visual_bounding_rect().center());
                    }
                    egui::Shape::Vec(shapes) => {
                        shapes.iter().for_each(|shape| collect(shape, value, found));
                    }
                    _ => {}
                }
            }
            let mut found = Vec::new();
            for clipped in &output.shapes {
                collect(&clipped.shape, value, &mut found);
            }
            found.sort_by(|a, b| a.y.total_cmp(&b.y));
            found
        }
        let showing = |harness: &Harness| {
            let showing = harness.manager.showing();
            harness
                .manager
                .windows
                .iter()
                .find(|window| Some(window.id) == showing)
                .and_then(|window| window.profile_id())
        };
        // With nothing open, one click on a saved row opens it.
        for (opened, name) in names.into_iter().enumerate() {
            harness.manager.open_switcher();
            harness.frame(vec![]);
            let output = harness.frame(vec![]);
            let saved = *rows(&output, name).last().expect("the saved row");
            harness.click(saved);
            assert!(harness.manager.switcher.is_none(), "{name}");
            harness.settle();
            assert_eq!(harness.manager.windows.len(), opened + 1, "{name}");
            assert_eq!(showing(&harness), Some(ids[opened]), "{name}");
        }
        // One click on an open connection's row switches to it and opens nothing.
        harness.manager.open_switcher();
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        // Past the strip, whose tile carries the name too.
        let listed: Vec<_> = rows(&output, names[0])
            .into_iter()
            .filter(|row| row.x > 100.0)
            .collect();
        assert_eq!(listed.len(), 2, "open, then saved");
        harness.click(listed[0]);
        assert!(harness.manager.switcher.is_none());
        harness.settle();
        assert_eq!(harness.manager.windows.len(), 2);
        assert_eq!(showing(&harness), Some(ids[0]));
    }

    #[test]
    fn edit_request_opens_the_manager_and_a_plain_request_the_switcher() {
        let directory = tempfile::tempdir().unwrap();
        let mut harness = Harness::new();
        // Its folder does not exist, so the file cannot be opened.
        let missing = directory.path().join("missing").join("shop.db");
        let unreachable = save_sqlite(&mut harness, "Shop", &missing);
        let scratch = save_sqlite(&mut harness, "Scratch", std::path::Path::new(":memory:"));
        let ctx = harness.ctx.clone();
        harness.manager.begin_opening(&ctx, unreachable, None);
        harness.settle();
        let id = harness.manager.windows[0].id;
        assert_eq!(harness.manager.showing(), Some(id));
        // It never connected, and is still known by its saved profile.
        let window = &harness.manager.windows[0];
        assert!(window.app.as_ref().unwrap().active_profile_id().is_none());
        assert_eq!(window.profile_id(), Some(unreachable));
        // Opening another leaves that one in the manager's form.
        harness.manager.begin_opening(&ctx, scratch, None);
        harness.settle();
        assert_eq!(harness.manager.root.manager_draft_id(), Some(scratch));
        harness.manager.activate(&ctx, id);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Can't open Shop").is_some());
        // The message's own button asks for the manager and for this connection.
        harness.click(painted(&output, "Edit connection…").unwrap().center());
        assert!(harness.manager.manager_open && harness.manager.switcher.is_none());
        assert_eq!(harness.manager.root.manager_draft_id(), Some(unreachable));
        let output = harness.frame(vec![]);
        assert!(harness.manager.showing().is_none());
        assert!(painted(&output, "Can't open Shop").is_none());
        // The manager shortcut alone still means the switcher.
        harness.manager.activate(&ctx, id);
        harness.frame(vec![]);
        harness.key(egui::Key::N, egui::Modifiers::COMMAND);
        assert!(harness.manager.switcher.is_some() && !harness.manager.manager_open);
        assert!(!harness.exited);
    }

    /// Where the switcher's popup is, frame and all.
    fn switcher_popup(ctx: &egui::Context) -> egui::Rect {
        ctx.memory(|memory| memory.area_rect(egui::Id::new("connection-switcher")))
            .expect("the switcher's popup")
    }

    #[test]
    fn the_switcher_opens_beside_the_add_button_and_reaches_upward_inside_the_window() {
        for (size, icons_only, groups) in [
            (MIN_WINDOW_SIZE, false, 0),
            (MIN_WINDOW_SIZE, true, 20),
            (LAUNCHER_SIZE, false, 20),
            (egui::vec2(1920.0, 1200.0), false, 2),
        ] {
            let case = format!("{size}, icons only: {icons_only}, {groups} groups");
            let mut harness = Harness::new();
            harness.size = size;
            harness.manager.strip_icons_only = icons_only;
            if groups > 0 {
                save_many(&mut harness.manager, groups);
            }
            let first = harness.open_demo("First");
            harness.open_demo("Second");
            harness.settle();
            let strip = if icons_only { 48.0 } else { 68.0 };
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            // The add button, in the middle of the strip's last 44 points.
            let add = egui::pos2(strip * 0.5, size.y - 22.0);
            let check = |harness: &mut Harness, way: &str| {
                assert!(harness.manager.switcher.is_some(), "{case}, {way}");
                for _ in 0..4 {
                    harness.frame(vec![]);
                }
                let output = harness.frame(vec![]);
                let popup = switcher_popup(&harness.ctx);
                // It stands on the window's bottom edge beside the strip, level
                // with the button, and reaches up from there.
                assert_eq!(
                    popup.left_bottom(),
                    egui::pos2(strip + SWITCHER_GAP, size.y - SWITCHER_GAP),
                    "{case}, {way}"
                );
                assert!(window.contains_rect(popup), "{case}, {way}: {popup:?}");
                assert!(popup.y_range().contains(add.y), "{case}, {way}: {popup:?}");
                // What it holds is drawn inside it: the search field first, the
                // buttons last.
                let search = painted(&output, "Search connections…").expect("the search field");
                let manage = painted(&output, "Manage connections…").expect("the buttons");
                assert!(
                    popup.contains_rect(search) && popup.contains_rect(manage),
                    "{case}, {way}: {search:?} and {manage:?} in {popup:?}"
                );
                assert!(search.top() < manage.top(), "{case}, {way}");
                // A long list of saved connections fills the window's height.
                assert_eq!(popup.top() < 40.0, groups >= 20, "{case}, {way}: {popup:?}");
                harness.key(egui::Key::Escape, egui::Modifiers::NONE);
                assert!(harness.manager.switcher.is_none(), "{case}, {way}");
                popup
            };
            harness.click(add);
            let clicked = check(&mut harness, "the add button");
            // The shortcut opens the same popup in the same place.
            assert_eq!(harness.manager.showing(), Some(first));
            harness.key(egui::Key::N, egui::Modifiers::COMMAND);
            assert_eq!(check(&mut harness, "the shortcut"), clicked);
            assert!(!harness.exited, "{case}");
        }
    }

    /// Every place `value` is painted, from the top of the window down.
    fn all_painted(output: &egui::FullOutput, value: &str) -> Vec<egui::Rect> {
        fn collect(shape: &egui::Shape, value: &str, found: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == value => {
                    found.push(text.visual_bounding_rect());
                }
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| collect(shape, value, found));
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, value, &mut found);
        }
        found.sort_by(|a, b| a.top().total_cmp(&b.top()));
        found
    }

    #[test]
    fn the_strip_keeps_the_order_connections_opened_in_and_the_switcher_follows_it() {
        use crate::connection_profiles::ListSort;
        let mut harness = Harness::new();
        let memory = std::path::Path::new(":memory:");
        let scratch = save_sqlite(&mut harness, "Scratch", memory);
        let grouped = save_sqlite(&mut harness, "Meteor local", memory);
        let other = save_sqlite(&mut harness, "Amber local", memory);
        {
            let saved = harness.manager.root.saved_connections_mut();
            let meteor = saved.add_group("Meteor".into()).unwrap();
            let amber = saved.add_group("Amber".into()).unwrap();
            for profile in &mut saved.profiles {
                if profile.id == grouped {
                    profile.group = Some(meteor);
                } else if profile.id == other {
                    profile.group = Some(amber);
                }
            }
        }
        let ctx = harness.ctx.clone();
        for profile in [grouped, scratch, other] {
            harness.manager.begin_opening(&ctx, profile, None);
            harness.settle();
        }
        let strip = |harness: &Harness| -> Vec<String> {
            harness
                .manager
                .tiles()
                .into_iter()
                .map(|tile| tile.name)
                .collect()
        };
        // The rows under the switcher's "Open" heading, from the top.
        let open_rows = |harness: &mut Harness| -> Vec<String> {
            harness.manager.open_switcher();
            harness.frame(vec![]);
            let output = harness.frame(vec![]);
            assert!(painted(&output, "Open (3)").is_some());
            let popup = switcher_popup(&harness.ctx);
            let mut rows: Vec<_> = ["Meteor local", "Scratch", "Amber local"]
                .into_iter()
                .map(|name| {
                    // Its first row in the popup: the saved one is further down.
                    let row = all_painted(&output, name)
                        .into_iter()
                        .find(|row| popup.contains_rect(*row))
                        .expect("an open row");
                    (row.top(), name.to_owned())
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Each row is above every saved section.
            let saved = painted(&output, "Meteor").unwrap().top();
            assert!(rows.iter().all(|(top, _)| *top < saved));
            harness.key(egui::Key::Escape, egui::Modifiers::NONE);
            assert!(harness.manager.switcher.is_none());
            rows.into_iter().map(|(_, name)| name).collect()
        };
        // The order they opened in, the newest last, however the manager lists them.
        let opened = ["Meteor local", "Scratch", "Amber local"];
        assert_eq!(strip(&harness), opened);
        harness.manager.root.connection_list_mut().groups_first = true;
        assert_eq!(strip(&harness), opened);
        harness.manager.root.connection_list_mut().sort = ListSort::Name;
        assert_eq!(strip(&harness), opened);
        assert_eq!(open_rows(&mut harness), opened);
        // The switcher's saved sections still come in the manager list's order.
        harness.manager.open_switcher();
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        let top = |name: &str| painted(&output, name).unwrap().top();
        assert!(top("Amber") < top("Meteor") && top("Meteor") < top("Scratch"));
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        // The first tile is dragged down past the last one.
        let output = harness.frame(vec![]);
        let tile = |output: &egui::FullOutput, name: &str| {
            all_painted(output, name)
                .into_iter()
                .find(|label| label.right() < 68.0)
                .expect("a tile's label")
                .center()
        };
        let from = tile(&output, "Meteor");
        let to = tile(&output, "Amber") + egui::vec2(0.0, 30.0);
        let button = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let primary = egui::PointerButton::Primary;
        harness.frame(vec![
            egui::Event::PointerMoved(from),
            button(from, primary, true),
        ]);
        for step in [0.3, 0.6, 1.0] {
            harness.frame(vec![egui::Event::PointerMoved(from + (to - from) * step)]);
        }
        // Carried, it has moved nothing and switched to nothing.
        assert_eq!(strip(&harness), opened);
        let showing = harness.manager.showing();
        harness.frame(vec![button(to, primary, false)]);
        let moved = ["Scratch", "Amber local", "Meteor local"];
        assert_eq!(strip(&harness), moved);
        assert_eq!(harness.manager.showing(), showing);
        assert_eq!(open_rows(&mut harness), moved);
        // Carried again and put back with Escape: letting go then moves nothing.
        let output = harness.frame(vec![]);
        let from = tile(&output, "Scratch");
        let to = tile(&output, "Meteor") + egui::vec2(0.0, 30.0);
        harness.frame(vec![
            egui::Event::PointerMoved(from),
            button(from, primary, true),
        ]);
        for step in [0.3, 0.6, 1.0] {
            harness.frame(vec![egui::Event::PointerMoved(from + (to - from) * step)]);
        }
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        harness.frame(vec![button(to, primary, false)]);
        harness.frame(vec![]);
        assert_eq!(strip(&harness), moved);
        assert_eq!(harness.manager.showing(), showing);
        // One more opens last, and the moved tile keeps the place it was given.
        let later = harness.open_demo("Later");
        harness.settle();
        assert_eq!(strip(&harness)[..3], moved);
        assert_eq!(harness.ids()[3], later);
        // The tile's menu moves it too, one place at a time.
        let output = harness.frame(vec![]);
        let label = tile(&output, "Meteor");
        for pressed in [true, false] {
            harness.frame(vec![
                egui::Event::PointerMoved(label),
                button(label, egui::PointerButton::Secondary, pressed),
            ]);
        }
        let output = harness.frame(vec![]);
        harness.click(painted(&output, "Move up").unwrap().center());
        assert_eq!(
            strip(&harness)[..3],
            ["Scratch", "Meteor local", "Amber local"]
        );
        assert_eq!(harness.ids()[3], later);
        // Closing one leaves the others as they stand.
        harness.manager.request_close(&ctx, &[later]);
        let first = harness.manager.windows[0].id;
        harness.manager.request_close(&ctx, &[first]);
        harness.frame(vec![]);
        assert_eq!(strip(&harness), ["Meteor local", "Amber local"]);
        // Opened again, a connection is new: it does not go back to an old place.
        harness.manager.begin_opening(&ctx, scratch, None);
        harness.settle();
        assert_eq!(strip(&harness), ["Meteor local", "Amber local", "Scratch"]);
        assert!(!harness.exited);
    }

    #[test]
    fn opening_from_the_switcher_records_recent_use_as_the_manager_does() {
        let mut harness = Harness::new();
        let memory = std::path::Path::new(":memory:");
        let first = save_sqlite(&mut harness, "First", memory);
        let second = save_sqlite(&mut harness, "Second", memory);
        assert!(harness.manager.root.connection_list().recent.is_empty());
        let choose = |harness: &mut Harness, search: &str| {
            harness.manager.open_switcher();
            harness.frame(vec![]);
            harness.frame(vec![egui::Event::Text(search.into())]);
            harness.key(egui::Key::Enter, egui::Modifiers::NONE);
            harness.settle();
        };
        choose(&mut harness, "second");
        assert_eq!(harness.manager.root.connection_list().recent, [second]);
        choose(&mut harness, "first");
        assert_eq!(
            harness.manager.root.connection_list().recent,
            [first, second]
        );
        // Switching to one that is already open is not opening it again.
        choose(&mut harness, "second");
        assert_eq!(harness.manager.windows.len(), 2);
        assert_eq!(
            harness.manager.root.connection_list().recent,
            [first, second]
        );
        assert!(!harness.exited);
    }

    /// A SQLite file the worker can open.
    fn create_database(path: &std::path::Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch("CREATE TABLE listings(id INTEGER PRIMARY KEY)")
            .unwrap();
    }

    #[test]
    fn the_switcher_draws_from_the_order_the_manager_keeps() {
        let mut harness = Harness::new();
        let memory = std::path::Path::new(":memory:");
        let first = save_sqlite(&mut harness, "First", memory);
        let second = save_sqlite(&mut harness, "Second", memory);
        let ctx = harness.ctx.clone();
        for profile in [first, second] {
            harness.manager.begin_opening(&ctx, profile, None);
            harness.settle();
        }
        // How often the order was worked out over four frames.
        let worked_out = |harness: &mut Harness| {
            let before = harness.manager.root.connection_list_computed().0;
            for _ in 0..4 {
                harness.frame(vec![]);
            }
            harness.manager.root.connection_list_computed().0 - before
        };
        // The strip has its own order and asks for none of this.
        assert_eq!(worked_out(&mut harness), 0);
        // Opening marked the connections as used, which the switcher takes in once.
        // From then on it draws from the order that is kept.
        harness.manager.open_switcher();
        assert_eq!(worked_out(&mut harness), 1);
        assert_eq!(worked_out(&mut harness), 0);
        assert!(harness.manager.switcher.is_some());
        // A changed option is worked out once, for the switcher's saved sections.
        harness.manager.root.connection_list_mut().groups_first = true;
        assert_eq!(worked_out(&mut harness), 1);
        assert!(!harness.exited);
    }

    fn strip_tile(harness: &mut Harness, id: egui::ViewportId) -> connection_strip::Tile {
        harness
            .manager
            .tiles()
            .into_iter()
            .find(|tile| tile.id == id)
            .unwrap()
    }

    #[test]
    fn reconnect_reopens_a_failed_saved_connection_from_its_profile_as_saved_now() {
        use crate::connection_profiles::ConnectionKind;
        let directory = tempfile::tempdir().unwrap();
        let mut harness = Harness::new();
        let missing = directory.path().join("missing").join("shop.db");
        let profile = save_sqlite(&mut harness, "Shop", &missing);
        let other = save_sqlite(&mut harness, "Other", std::path::Path::new(":memory:"));
        let ctx = harness.ctx.clone();
        harness.manager.begin_opening(&ctx, profile, None);
        harness.settle();
        // Opening another leaves that one in the manager's form.
        harness.manager.begin_opening(&ctx, other, None);
        harness.settle();
        let failed = harness.manager.windows[0].id;
        let first = harness.manager.windows[1].id;
        assert_eq!(harness.manager.windows[0].profile_id(), Some(profile));
        assert!(strip_tile(&mut harness, failed).failed);
        // Still unreachable: the tile stays where it is and fails the same way.
        harness.manager.activate(&ctx, first);
        harness.manager.request_reconnect(&ctx, failed);
        assert!(harness.manager.opening.is_some());
        harness.settle();
        assert_eq!(harness.ids(), [failed, first]);
        assert_eq!(harness.manager.showing(), Some(failed));
        assert!(strip_tile(&mut harness, failed).failed);
        // The profile is saved with a path to a database that exists, and the
        // manager's form is left on another connection. Reconnect reads the profile
        // as saved now; sending the old connect again would fail.
        harness.manager.begin_opening(&ctx, other, None);
        harness.settle();
        let moved = directory.path().join("moved").join("shop.db");
        create_database(&moved);
        for saved in &mut harness.manager.root.saved_connections_mut().profiles {
            if saved.id == profile {
                saved.connection = ConnectionKind::SQLite {
                    path: moved.clone(),
                };
            }
        }
        harness.manager.request_reconnect(&ctx, failed);
        harness.settle();
        assert_eq!(harness.ids(), [failed, first]);
        let app = harness.manager.windows[0].app.as_ref().unwrap();
        assert!(app.has_connection() && !app.connection_unreachable());
        assert_eq!(app.active_profile_id(), Some(profile));
        assert!(!strip_tile(&mut harness, failed).failed);
        assert!(!harness.exited);
    }

    #[test]
    fn reconnect_retries_a_failed_connection_that_has_no_saved_profile() {
        let directory = tempfile::tempdir().unwrap();
        let mut harness = Harness::new();
        let path = directory.path().join("missing").join("notes.db");
        let first = harness.open_demo("First");
        let failed = harness.open_demo("notes.db");
        harness.manager.windows[1].request = Some(WindowRequest {
            recover_sql: false,
            identity: None,
            title: "notes.db".into(),
            connection: WindowConnection::Sqlite(path.clone()),
        });
        harness.settle();
        assert_eq!(harness.manager.showing(), Some(first));
        let tile = strip_tile(&mut harness, failed);
        assert!(tile.failed && harness.manager.windows[1].profile_id().is_none());
        let workspace = |harness: &Harness| {
            &**harness.manager.windows[1].app.as_ref().unwrap() as *const Rustable
        };
        let before = workspace(&harness);
        let ctx = harness.ctx.clone();
        // Nothing saved to open again: the same connect is sent from the same workspace.
        harness.manager.request_reconnect(&ctx, failed);
        assert!(harness.manager.opening.is_none());
        assert_eq!(harness.manager.showing(), Some(failed));
        harness.settle();
        assert!(strip_tile(&mut harness, failed).failed && workspace(&harness) == before);
        // Once the database is there, the same connect opens it.
        create_database(&path);
        harness.manager.request_reconnect(&ctx, failed);
        harness.settle();
        let window = &harness.manager.windows[1];
        assert!(window.id == failed && workspace(&harness) == before);
        let app = window.app.as_ref().unwrap();
        assert!(app.has_connection() && !app.connection_unreachable());
        assert!(!strip_tile(&mut harness, failed).failed);
        assert_eq!(harness.manager.windows.len(), 2);
        assert!(!harness.exited);
    }

    #[test]
    fn opening_a_connection_that_is_still_connecting_shows_its_tile() {
        let mut harness = Harness::new();
        let memory = std::path::Path::new(":memory:");
        let scratch = save_sqlite(&mut harness, "Scratch", memory);
        let grouped = save_sqlite(&mut harness, "Meteor local", memory);
        {
            let saved = harness.manager.root.saved_connections_mut();
            let meteor = saved.add_group("Meteor".into()).unwrap();
            for profile in &mut saved.profiles {
                if profile.id == grouped {
                    profile.group = Some(meteor);
                }
            }
        }
        let ctx = harness.ctx.clone();
        // What a frame does with a request from the manager, stopped before the
        // worker's reply is read: the workspace exists and is still connecting.
        let ask = |harness: &mut Harness, profile| {
            harness.manager.begin_opening(&ctx, profile, None);
            let replace = harness.manager.drive_opening(&ctx);
            assert!(harness.manager.opening.is_none() && replace.is_none());
            let opened = harness.manager.collect_requests(replace);
            harness.manager.start_requests(&ctx);
            opened.unwrap()
        };
        let other = ask(&mut harness, scratch);
        let id = ask(&mut harness, grouped);
        let window = |harness: &Harness| {
            let windows = &harness.manager.windows;
            windows.iter().position(|window| window.id == id).unwrap()
        };
        let app = harness.manager.windows[window(&harness)]
            .app
            .as_ref()
            .unwrap();
        assert!(app.active_profile_id().is_none() && app.close_work_blocked());
        // It already answers to its profile, and so shows its group.
        assert_eq!(
            harness.manager.windows[window(&harness)].profile_id(),
            Some(grouped)
        );
        let tile = strip_tile(&mut harness, id);
        assert!(tile.group.is_some() && !tile.failed);
        // The newest has the last place, wherever the manager lists its group.
        harness.manager.root.connection_list_mut().groups_first = true;
        let order: Vec<_> = harness.manager.tiles().iter().map(|tile| tile.id).collect();
        assert_eq!(order, [other, id]);
        // Asked for again, from the manager or the switcher: the same tile, no copy.
        assert_eq!(ask(&mut harness, grouped), id);
        assert_eq!(harness.manager.windows.len(), 2);
        harness.manager.activate(&ctx, other);
        harness.manager.open_switcher();
        harness.frame(vec![]);
        harness.frame(vec![egui::Event::Text("meteor".into())]);
        // Past its row under Open and its group, to its row among the saved ones.
        harness.key(egui::Key::ArrowDown, egui::Modifiers::NONE);
        harness.key(egui::Key::ArrowDown, egui::Modifiers::NONE);
        harness.key(egui::Key::Enter, egui::Modifiers::NONE);
        harness.settle();
        assert_eq!(harness.manager.windows.len(), 2);
        assert_eq!(harness.manager.showing(), Some(id));
        let app = harness.manager.windows[window(&harness)]
            .app
            .as_ref()
            .unwrap();
        assert_eq!(app.active_profile_id(), Some(grouped));
        assert!(!harness.exited);
    }

    #[test]
    fn opening_a_failed_connection_again_replaces_it_in_the_same_place() {
        use crate::connection_profiles::ConnectionKind;
        let directory = tempfile::tempdir().unwrap();
        let mut harness = Harness::new();
        let memory = std::path::Path::new(":memory:");
        let missing = directory.path().join("missing").join("shop.db");
        let before = save_sqlite(&mut harness, "Before", memory);
        let shop = save_sqlite(&mut harness, "Shop", &missing);
        let after = save_sqlite(&mut harness, "After", memory);
        let ctx = harness.ctx.clone();
        for profile in [before, shop, after] {
            harness.manager.begin_opening(&ctx, profile, None);
            harness.settle();
        }
        let ids = harness.ids();
        let failed = ids[1];
        assert_eq!(harness.manager.windows[1].profile_id(), Some(shop));
        assert!(strip_tile(&mut harness, failed).failed);
        // Its settings are corrected in the manager, and it is opened from there.
        let fixed = directory.path().join("fixed").join("shop.db");
        create_database(&fixed);
        for saved in &mut harness.manager.root.saved_connections_mut().profiles {
            if saved.id == shop {
                saved.connection = ConnectionKind::SQLite {
                    path: fixed.clone(),
                };
            }
        }
        harness.manager.open_manager(&ctx);
        harness.manager.begin_opening(&ctx, shop, None);
        harness.settle();
        // The same tile in the same place. The old session could only fail again,
        // so a connection means the new request, with the new settings, took over.
        assert_eq!(harness.ids(), ids);
        assert_eq!(harness.manager.showing(), Some(failed));
        let app = harness.manager.windows[1].app.as_ref().unwrap();
        assert!(app.has_connection() && !app.connection_unreachable());
        assert!(!strip_tile(&mut harness, failed).failed);
        // Open and working, it is only shown. A staged edit marks the session: it
        // would be gone had the session been replaced.
        harness.manager.windows[1]
            .app
            .as_mut()
            .unwrap()
            .stage_change_for_test();
        harness.manager.activate(&ctx, ids[0]);
        harness.manager.begin_opening(&ctx, shop, None);
        for _ in 0..4 {
            harness.frame(vec![]);
        }
        assert_eq!(harness.ids(), ids);
        assert_eq!(harness.manager.showing(), Some(failed));
        let app = harness.manager.windows[1].app.as_ref().unwrap();
        assert!(app.has_pending_edits() && app.has_connection());
        assert!(!harness.exited);
    }

    /// One request per specialized browser, each with settings its worker rejects
    /// before it reaches the network: a real worker and a real reply, no server.
    fn rejected_requests() -> Vec<(&'static str, WindowConnection)> {
        vec![
            (
                "Redis",
                WindowConnection::Redis {
                    settings: Box::new(crate::redis_settings::Settings {
                        host: String::new(),
                        ..Default::default()
                    }),
                    password: String::new(),
                    sentinel_password: String::new(),
                },
            ),
            (
                "Documents",
                WindowConnection::Document {
                    settings: crate::document_connection::Settings {
                        endpoint: String::new(),
                        ..Default::default()
                    },
                    credentials: Default::default(),
                },
            ),
            (
                "Cassandra",
                WindowConnection::Cassandra {
                    settings: crate::cassandra_connection::Settings {
                        host: String::new(),
                        ..Default::default()
                    },
                    credentials: Default::default(),
                },
            ),
            (
                "InfluxDB",
                WindowConnection::InfluxDb {
                    settings: crate::influx_connection::Settings {
                        endpoint: String::new(),
                        ..Default::default()
                    },
                    credentials: Default::default(),
                },
            ),
            (
                "DynamoDB",
                WindowConnection::DynamoDb {
                    settings: crate::aws_connection::Settings {
                        service: crate::aws_connection::Service::Athena,
                        ..Default::default()
                    },
                    credentials: Default::default(),
                },
            ),
        ]
    }

    #[test]
    fn specialized_connections_off_screen_read_their_replies_and_then_stay_idle() {
        let mut harness = Harness::new();
        let first = harness.open_demo("First");
        // The connection on screen has finished loading before the others start.
        // While it loads it asks for frame after frame to turn its spinner, and
        // those would read the others' replies whether or not a worker woke the
        // window, as many of them as the load on the machine left time for.
        harness.settle();
        // It shows a table, as it did when a connection opened one by itself:
        // the SQL editor it starts on has a caret, which blinks.
        let shown = harness.manager.windows[0].app.as_mut().unwrap();
        shown.open_first_table_for_test();
        harness.settle();
        for (title, connection) in rejected_requests() {
            harness.open_demo(title);
            harness.manager.windows.last_mut().unwrap().request = Some(WindowRequest {
                recover_sql: false,
                identity: None,
                title: title.into(),
                connection,
            });
        }
        harness.frame(vec![]);
        assert_eq!(harness.manager.showing(), Some(first));
        // Each has a worker and a request with it; none is ever drawn.
        let browsers = |harness: &Harness| -> Vec<(bool, bool)> {
            harness.manager.windows[1..]
                .iter()
                .map(|window| {
                    let app = window.app.as_ref().unwrap();
                    assert!(!app.has_query_tabs());
                    (app.close_work_blocked(), window.failed())
                })
                .collect()
        };
        // As the native loop does: draw only when a frame was asked for. A reply
        // must wake the window by itself, and be read although its workspace is
        // not on screen.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut frames = 0;
        while harness
            .manager
            .windows
            .iter()
            .any(|window| window.apps().any(Rustable::close_work_blocked))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "off screen and still busy: {:?}",
                browsers(&harness)
            );
            if harness.ctx.has_requested_repaint() {
                harness.frame(vec![]);
                frames += 1;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert_eq!(harness.manager.showing(), Some(first));
        assert_eq!(browsers(&harness), [(false, true); 5]);
        // The strip shows the outcome, and then nothing asks for another frame. A
        // worker sends its reply and then wakes the window, so a reply read on
        // another's wake has its own still to come: one each at the most, drawn
        // like any other. Only a window that goes on asking has idle connections
        // that keep it repainting.
        let mut late = 0;
        loop {
            for _ in 0..20 {
                if !harness.ctx.has_requested_repaint() {
                    break;
                }
                harness.frame(vec![]);
                frames += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
            if !harness.ctx.has_requested_repaint() {
                break;
            }
            late += 1;
            assert!(
                late < harness.manager.windows.len(),
                "idle connections keep the window repainting: {:?}",
                harness.ctx.repaint_causes()
            );
        }
        assert!(frames < 200, "{frames} frames for five replies");
        let failed = harness.manager.tiles();
        assert!(failed[1..].iter().all(|tile| tile.failed) && !failed[0].failed);
        assert!(!harness.exited);
    }

    #[test]
    fn compact_layout_follows_the_width_left_of_the_strip() {
        let mut harness = Harness::new();
        // Wide enough for the full layout on its own, but not beside the strip.
        harness.size = egui::vec2(760.0, 700.0);
        harness.frame(vec![]);
        let ctx = harness.ctx.clone();
        // With nothing open there is no strip, and the manager has the whole width.
        assert_eq!(workspace_width(&ctx), 760.0);
        harness.open_demo("First");
        harness.settle();
        let wide = |harness: &mut Harness| {
            harness.frame(vec![]);
            // The sidebar's own heading: drawn beside the grid only in the full layout.
            painted(&harness.frame(vec![]), "Queries").is_some()
        };
        assert_eq!(workspace_width(&ctx), 692.0);
        assert!(!wide(&mut harness));
        // The narrower strip leaves more, though still not enough.
        harness.manager.strip_icons_only = true;
        assert!(!wide(&mut harness));
        assert_eq!(workspace_width(&ctx), 712.0);
        harness.size.x = 768.0;
        assert!(wide(&mut harness));
        assert_eq!(workspace_width(&ctx), 720.0);
        // With the names back the strip takes the difference again.
        harness.manager.strip_icons_only = false;
        assert!(!wide(&mut harness));
        harness.size.x = 788.0;
        assert!(wide(&mut harness));
        assert!(!harness.exited);
        // A workspace that nothing hosts still goes by its window.
        let alone = egui::Context::default();
        let _ = alone.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 480.0),
                )),
                ..Default::default()
            },
            |ctx| assert_eq!(workspace_width(ctx), 640.0),
        );
    }

    #[test]
    fn strip_choice_is_saved_and_restored() {
        #[derive(Default)]
        struct Storage(std::collections::HashMap<String, String>);
        impl eframe::Storage for Storage {
            fn get_string(&self, key: &str) -> Option<String> {
                self.0.get(key).cloned()
            }
            fn set_string(&mut self, key: &str, value: String) {
                self.0.insert(key.into(), value);
            }
            fn flush(&mut self) {}
        }
        use eframe::App as _;
        let ctx = egui::Context::default();
        let mut manager = test_manager(&ctx);
        let mut storage = Storage::default();
        manager.save(&mut storage);
        // "Icons and text" is the default, and what settings from before the strip load as.
        assert_eq!(
            eframe::get_value::<bool>(&storage, STRIP_ICONS_ONLY),
            Some(false)
        );
        assert_eq!(
            eframe::get_value::<bool>(&Storage::default(), STRIP_ICONS_ONLY),
            None
        );
        manager.strip_icons_only = true;
        manager.save(&mut storage);
        assert_eq!(
            eframe::get_value::<bool>(&storage, STRIP_ICONS_ONLY),
            Some(true)
        );
    }

    #[test]
    fn launcher_dismissal_waits_for_success_and_does_not_repeat() {
        let mut window = test_window();
        // Pending and failed attempts must leave Connections available.
        assert!(!window.connection_completed(false));
        assert!(!window.connection_completed(false));
        assert!(window.connection_completed(true));
        // Reopening Connections while this session remains open must stick.
        assert!(!window.connection_completed(true));
        assert!(!window.connection_completed(false));
        assert!(!window.connection_completed(true));
    }

    #[test]
    fn quit_shortcut_does_not_consume_other_modifier_combinations() {
        let ctx = egui::Context::default();
        for (modifiers, expected) in [
            (egui::Modifiers::COMMAND, true),
            (egui::Modifiers::COMMAND | egui::Modifiers::ALT, false),
            (egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, false),
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Q,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(consume_quit(ctx), expected);
                    assert_eq!(
                        ctx.input(|input| input.events.len()),
                        usize::from(!expected)
                    );
                },
            );
        }
    }
    #[test]
    fn window_fit_keeps_the_size_it_finds_and_only_makes_room() {
        assert_eq!(LAUNCHER_SIZE, egui::vec2(1280.0, 820.0));
        assert_eq!(MIN_WINDOW_SIZE, egui::vec2(960.0, 640.0));
        let display = Some(egui::vec2(1920.0, 1080.0));
        assert_eq!(window_fit(None, None), (MIN_WINDOW_SIZE, None));
        assert_eq!(window_fit(None, display), (MIN_WINDOW_SIZE, None));
        // Sizes a user may already have, the launcher's old 960 by 860 among them.
        for size in [
            egui::vec2(960.0, 860.0),
            egui::vec2(960.0, 640.0),
            egui::vec2(1280.0, 820.0),
            egui::vec2(1600.0, 1000.0),
            egui::vec2(3000.0, 1700.0),
        ] {
            assert_eq!(window_fit(Some(size), display), (MIN_WINDOW_SIZE, None));
            assert_eq!(window_fit(Some(size), None), (MIN_WINDOW_SIZE, None));
        }
        // Below the minimum it grows, on the short side only.
        assert_eq!(
            window_fit(Some(egui::vec2(760.0, 560.0)), display).1,
            Some(MIN_WINDOW_SIZE)
        );
        assert_eq!(
            window_fit(Some(egui::vec2(800.0, 900.0)), display).1,
            Some(egui::vec2(960.0, 900.0))
        );
        // A small display lowers the minimum instead of pushing the window off it.
        assert_eq!(
            window_fit(
                Some(egui::vec2(900.0, 480.0)),
                Some(egui::vec2(1024.0, 600.0))
            ),
            (egui::vec2(960.0, 500.0), Some(egui::vec2(960.0, 500.0)))
        );
        assert_eq!(
            window_fit(Some(egui::vec2(900.0, 480.0)), Some(egui::Vec2::ZERO)).0,
            MIN_WINDOW_SIZE
        );
        // Whatever it finds, it never asks for less on either side.
        for width in [300.0, 760.0, 959.0, 960.0, 1400.0, 4000.0] {
            for height in [200.0, 560.0, 639.0, 640.0, 900.0, 2400.0] {
                for monitor in [None, display, Some(egui::vec2(800.0, 600.0))] {
                    let inner = egui::vec2(width, height);
                    if let Some(size) = window_fit(Some(inner), monitor).1 {
                        assert!(size.x >= width && size.y >= height, "{inner} to {size}");
                    }
                }
            }
        }
    }

    #[test]
    fn first_frame_grows_a_window_below_the_minimum_and_leaves_any_other_alone() {
        use eframe::App as _;
        let first_frames = |inner: egui::Vec2, positioned: bool| {
            let ctx = egui::Context::default();
            let mut manager = test_manager(&ctx);
            manager.fit_window = true;
            let mut commands = Vec::new();
            for _ in 0..2 {
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, inner);
                let viewport = egui::ViewportInfo {
                    focused: Some(true),
                    inner_rect: positioned.then_some(rect),
                    monitor_size: Some(egui::vec2(1920.0, 1080.0)),
                    ..Default::default()
                };
                let mut frame = eframe::Frame::_new_kittest();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(rect),
                        viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| manager.update(ctx, &mut frame),
                );
                commands.push(
                    output.viewport_output[&egui::ViewportId::ROOT]
                        .commands
                        .iter()
                        .filter(|command| {
                            matches!(
                                command,
                                egui::ViewportCommand::InnerSize(_)
                                    | egui::ViewportCommand::MinInnerSize(_)
                            )
                        })
                        .cloned()
                        .collect::<Vec<_>>(),
                );
            }
            commands
        };
        // A window from before the minimum grew, restored by eframe at its old size.
        // Wayland gives the window no position, and the size is read all the same.
        for positioned in [true, false] {
            assert_eq!(
                first_frames(egui::vec2(760.0, 560.0), positioned),
                [
                    vec![egui::ViewportCommand::InnerSize(MIN_WINDOW_SIZE)],
                    vec![]
                ]
            );
            // The launcher's old size and a large workspace window are both left alone.
            for size in [egui::vec2(960.0, 860.0), egui::vec2(1800.0, 1100.0)] {
                assert_eq!(first_frames(size, positioned), [vec![], vec![]]);
            }
        }
    }

    /// The window as it is where the app draws its title bar: made without
    /// system decorations.
    fn own_title_bar() -> Harness {
        let mut harness = Harness::new();
        harness.manager.own_title_bar = true;
        harness.manager.decorated = false;
        harness
    }

    /// Whether an icon is drawn with its centre here.
    fn icon_at(output: &egui::FullOutput, center: egui::Pos2) -> bool {
        fn find(shape: &egui::Shape, center: egui::Pos2) -> bool {
            match shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                    mesh.calc_bounds().center().distance(center) < 0.6
                }
                egui::Shape::Vec(shapes) => shapes.iter().any(|shape| find(shape, center)),
                _ => false,
            }
        }
        output.shapes.iter().any(|shape| find(&shape.shape, center))
    }

    /// The screen that is up has the title bar, across the top of the window to
    /// its right edge, ending in the three window buttons. Returns the bar and
    /// the frame that drew it.
    fn title_bar(harness: &mut Harness, screen: &str) -> (egui::Rect, egui::FullOutput) {
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        let bar = crate::title_bar::bar_rect(&harness.ctx)
            .unwrap_or_else(|| panic!("{screen}: no title bar"));
        assert_eq!(
            (bar.top(), bar.right(), bar.height()),
            (0.0, harness.size.x, crate::title_bar::HEIGHT),
            "{screen}"
        );
        for button in crate::title_bar::window_buttons_at(bar) {
            assert!(icon_at(&output, button.center()), "{screen}: {button:?}");
        }
        (bar, output)
    }

    /// The Settings button stands last before the window buttons in every bar.
    fn settings_in(bar: egui::Rect) -> egui::Pos2 {
        let minimize = crate::title_bar::window_buttons_at(bar)[0];
        egui::pos2(minimize.left() - 16.0 - 15.0, bar.center().y)
    }

    fn commands(output: &egui::FullOutput) -> &[egui::ViewportCommand] {
        &output.viewport_output[&egui::ViewportId::ROOT].commands
    }

    #[test]
    fn every_screen_that_fills_the_window_has_the_title_bar_and_its_window_buttons() {
        let mut harness = own_title_bar();
        let ctx = harness.ctx.clone();
        // Welcome: nothing saved, nothing open. No strip, so the bar spans the
        // window; it names the app, and Settings stands in it.
        let (bar, output) = title_bar(&mut harness, "welcome");
        assert!(painted(&output, "Welcome to Rustable").is_some());
        assert_eq!(bar.left(), 0.0);
        let caption = painted(&output, "Rustable").expect("the app's name");
        assert!((caption.center().x - bar.center().x).abs() < 1.0 && bar.contains_rect(caption));
        assert!(icon_at(&output, settings_in(bar)));

        // The manager with its list.
        save_sqlite(&mut harness, "Scratch", std::path::Path::new(":memory:"));
        let (bar, output) = title_bar(&mut harness, "manager");
        assert!(painted(&output, "Scratch").is_some());
        assert_eq!(bar.left(), 0.0);
        assert!(painted(&output, "Rustable").is_some() && icon_at(&output, settings_in(bar)));

        // A workspace: the bar starts beside the strip and holds the toolbar.
        let first = harness.open_demo("First");
        harness.settle();
        let (bar, output) = title_bar(&mut harness, "workspace");
        assert_eq!(harness.manager.showing(), Some(first));
        assert!(bar.left() > 40.0, "{bar:?}");
        assert!(painted(&output, "Rustable").is_none());
        assert!(painted(&output, "Studio demo").is_some_and(|name| bar.contains_rect(name)));
        assert!(icon_at(&output, settings_in(bar)));

        // The manager while a connection is open: beside the strip too.
        harness.manager.open_manager(&ctx);
        let (manager_bar, output) = title_bar(&mut harness, "manager beside the strip");
        assert_eq!(manager_bar, bar);
        assert!(painted(&output, "Rustable").is_some());

        // A connection that could not be opened: one message under the bar.
        let directory = tempfile::tempdir().unwrap();
        let failed = harness.open_demo("notes.db");
        harness.manager.windows[1].request = Some(WindowRequest {
            recover_sql: false,
            identity: None,
            title: "notes.db".into(),
            connection: WindowConnection::Sqlite(directory.path().join("missing").join("notes.db")),
        });
        harness.settle();
        harness.manager.activate(&ctx, failed);
        let (_, output) = title_bar(&mut harness, "failure");
        assert!(painted(&output, "Can't open notes.db").is_some());
        assert!(painted(&output, "Not connected").is_some_and(|note| bar.contains_rect(note)));

        // A connection whose workspace does not exist yet: the bar names it.
        let mut waiting = test_window();
        waiting.id = egui::ViewportId::from_hash_of("waiting");
        waiting.title = "Atlas staging".into();
        harness.manager.windows.push(waiting);
        harness
            .manager
            .activate(&ctx, egui::ViewportId::from_hash_of("waiting"));
        let (_, output) = title_bar(&mut harness, "opening");
        assert!(painted(&output, "Atlas staging").is_some_and(|name| bar.contains_rect(name)));
        harness.manager.windows.pop();

        // The specialized browsers, from their first frame, while they are still
        // connecting, and after: their own toolbar is under the bar.
        for (title, connection) in rejected_requests() {
            let id = harness.open_demo(title);
            harness.manager.windows.last_mut().unwrap().request = Some(WindowRequest {
                recover_sql: false,
                identity: None,
                title: title.into(),
                connection,
            });
            harness.manager.activate(&ctx, id);
            let (_, output) = title_bar(&mut harness, title);
            assert!(
                !harness
                    .manager
                    .windows
                    .last()
                    .unwrap()
                    .apps()
                    .any(Rustable::has_query_tabs),
                "{title}"
            );
            // In the bar, whatever the browser itself says under it.
            assert!(
                all_painted(&output, title)
                    .iter()
                    .any(|name| bar.contains_rect(*name)),
                "{title}"
            );
            assert!(icon_at(&output, settings_in(bar)), "{title}");
            harness.settle();
            title_bar(&mut harness, title);
        }
    }

    #[test]
    fn the_bar_s_close_button_is_the_window_s_and_asks_what_the_system_s_asks() {
        let mut harness = own_title_bar();
        let ctx = harness.ctx.clone();
        let ids = ["First", "Second"].map(|title| harness.open_demo(title));
        harness.settle();
        let (bar, _) = title_bar(&mut harness, "workspace");
        let close = crate::title_bar::window_buttons_at(bar)[2].center();
        // Two connections and nothing to lose: asked once, and nothing closes.
        harness.click(close);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(2))
        );
        assert!(!harness.manager.quitting && !harness.exited);
        // It is the window that was asked to close, not the connection whose
        // workspace drew the button.
        assert_eq!(harness.ids(), ids);
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Close Rustable?").is_some());
        assert!(painted(&output, "2 connections are open.").is_some());
        // The question does not take the window buttons away: asked again, it
        // is the same question.
        harness.click(close);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(2))
        );
        harness.click(painted(&output, "Cancel").unwrap().center());
        assert_eq!(harness.manager.close_confirmation, None);
        assert_eq!(harness.ids(), ids);

        // From the manager's bar it is still the window, not a step back to the
        // connection behind the manager.
        harness.manager.open_manager(&ctx);
        harness.frame(vec![]);
        harness.click(close);
        assert_eq!(
            harness.manager.close_confirmation,
            Some(CloseAction::CloseAll(2))
        );
        assert!(harness.manager.manager_open);
        harness.frame(vec![]);
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        assert_eq!(harness.manager.close_confirmation, None);
        harness.manager.activate(&ctx, ids[0]);
        harness.frame(vec![]);

        // Unsaved changes: the discard question, as from the system's button.
        harness.manager.windows[1]
            .app
            .as_mut()
            .unwrap()
            .stage_change_for_test();
        harness.click(close);
        assert_eq!(harness.manager.close_confirmation, Some(CloseAction::Quit));
        assert_eq!(harness.manager.showing(), Some(ids[1]));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        assert!(painted(&output, "Discard changes in all connections and quit?").is_some());
        assert!(painted(&output, "Close Rustable?").is_none());
        harness.click(painted(&output, "Cancel").unwrap().center());
        assert_eq!(harness.ids(), ids);
        assert!(!harness.manager.quitting && !harness.exited);

        // One connection and nothing unsaved: the window closes at once.
        let mut harness = own_title_bar();
        harness.open_demo("First");
        harness.settle();
        let (bar, _) = title_bar(&mut harness, "workspace");
        harness.click(crate::title_bar::window_buttons_at(bar)[2].center());
        assert_eq!(harness.manager.close_confirmation, None);
        assert!(harness.manager.quitting);
        harness.frame(vec![]);
        assert!(harness.exited);
    }

    #[test]
    fn the_bar_moves_minimizes_maximizes_and_resizes_the_window() {
        let mut harness = own_title_bar();
        harness.open_demo("First");
        harness.settle();
        let (bar, _) = title_bar(&mut harness, "workspace");
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Every command the window was sent while the events were played, a
        // frame for each.
        let play = |harness: &mut Harness, events: Vec<egui::Event>| {
            let mut sent = Vec::new();
            for event in events {
                sent.extend(commands(&harness.frame(vec![event])).iter().cloned());
            }
            sent.extend(commands(&harness.frame(vec![])).iter().cloned());
            sent
        };
        let click = |pos| {
            vec![
                egui::Event::PointerMoved(pos),
                press(pos, true),
                press(pos, false),
            ]
        };
        let [minimize, maximize, _] = crate::title_bar::window_buttons_at(bar);
        assert_eq!(
            play(&mut harness, click(minimize.center())),
            [egui::ViewportCommand::Minimized(true)]
        );
        assert_eq!(
            play(&mut harness, click(maximize.center())),
            [egui::ViewportCommand::Maximized(true)]
        );
        // The empty stretch between Refresh and the pill: a drag moves the window.
        let lead = bar.left() + 8.0 + 2.0 * crate::title_bar::ITEM.x;
        let empty = egui::pos2(lead + 40.0, bar.center().y);
        let drag = vec![
            egui::Event::PointerMoved(empty),
            press(empty, true),
            egui::Event::PointerMoved(empty + egui::vec2(20.0, 6.0)),
            egui::Event::PointerMoved(empty + egui::vec2(40.0, 12.0)),
        ];
        assert_eq!(play(&mut harness, drag), [egui::ViewportCommand::StartDrag]);
        // The window system keeps the button's release; the app is given one,
        // and the pointer is free again.
        harness.frame(vec![]);
        assert!(!harness.ctx.input(|input| input.pointer.any_down()));
        // A double-click there maximizes.
        let mut twice = click(empty);
        twice.extend([press(empty, true), press(empty, false)]);
        assert_eq!(
            play(&mut harness, twice),
            [egui::ViewportCommand::Maximized(true)]
        );
        // A drag that starts on the pill, or on a button, moves nothing.
        let refresh = egui::pos2(lead - crate::title_bar::ITEM.x / 2.0, bar.center().y);
        for start in [bar.center(), settings_in(bar), refresh] {
            let drag = vec![
                egui::Event::PointerMoved(start),
                press(start, true),
                egui::Event::PointerMoved(start + egui::vec2(0.0, 30.0)),
                egui::Event::PointerMoved(start + egui::vec2(0.0, 60.0)),
                press(start + egui::vec2(0.0, 60.0), false),
            ];
            assert_eq!(play(&mut harness, drag), [], "{start:?}");
        }
        harness.key(egui::Key::Escape, egui::Modifiers::NONE);
        // The window's edges and corners resize it, over the strip and the grid.
        use egui::viewport::ResizeDirection as To;
        let size = harness.size;
        for (pos, direction) in [
            (egui::pos2(2.0, size.y / 2.0), To::West),
            (egui::pos2(size.x - 2.0, size.y / 2.0), To::East),
            (egui::pos2(size.x / 2.0, size.y - 2.0), To::South),
            (egui::pos2(size.x / 2.0, 2.0), To::North),
            (egui::pos2(size.x - 2.0, size.y - 2.0), To::SouthEast),
            (egui::pos2(2.0, 2.0), To::NorthWest),
        ] {
            let inward = (size.to_pos2() / 2.0 - pos).normalized() * 12.0;
            let sent = play(
                &mut harness,
                vec![
                    egui::Event::PointerMoved(pos),
                    press(pos, true),
                    egui::Event::PointerMoved(pos + inward),
                    egui::Event::PointerMoved(pos + inward * 2.0),
                ],
            );
            assert_eq!(
                sent,
                [egui::ViewportCommand::BeginResize(direction)],
                "{pos:?}"
            );
            harness.frame(vec![]);
            assert!(!harness.ctx.input(|input| input.pointer.any_down()));
        }
        assert_eq!(harness.manager.windows.len(), 1);
        assert!(!harness.manager.quitting && harness.manager.close_confirmation.is_none());
    }

    #[test]
    fn the_system_title_bar_preference_switches_the_layout_at_once() {
        let mut harness = own_title_bar();
        harness.open_demo("First");
        harness.settle();
        // The window was made without decorations: nothing to tell it.
        let (bar, output) = title_bar(&mut harness, "workspace");
        assert!(
            !commands(&output)
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Decorations(_)))
        );
        // The way back is in the Settings menu, checked while it is on.
        harness.click(settings_in(bar));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        let item = painted(&output, "Use the system title bar").expect("the menu item");
        harness.click(item.center());
        assert!(harness.manager.root.system_title_bar());
        // The next frame gives the window its decorations back, once, and draws
        // the toolbar row under them.
        let output = harness.frame(vec![]);
        assert_eq!(
            commands(&output),
            [egui::ViewportCommand::Decorations(true)]
        );
        let output = harness.frame(vec![]);
        assert_eq!(commands(&output), []);
        assert_eq!(crate::title_bar::bar_rect(&harness.ctx), None);
        for button in crate::title_bar::window_buttons_at(bar) {
            assert!(!icon_at(&output, button.center()));
        }

        // Exactly the layout of a window that never had the bar.
        let texts = |output: &egui::FullOutput| {
            fn collect(shape: &egui::Shape, texts: &mut Vec<(String, egui::Pos2)>) {
                match shape {
                    egui::Shape::Text(text) => {
                        texts.push((text.galley.text().to_owned(), text.pos));
                    }
                    egui::Shape::Vec(shapes) => {
                        shapes.iter().for_each(|shape| collect(shape, texts));
                    }
                    _ => {}
                }
            }
            let mut texts = Vec::new();
            for shape in &output.shapes {
                collect(&shape.shape, &mut texts);
            }
            // The strip, the toolbar row and what starts under it. The grid fits
            // its columns to the rows it first showed, and the timing is each
            // run's own.
            texts.retain(|(text, pos)| pos.y < 80.0 && !text.ends_with(" ms"));
            texts
        };
        let mut system = Harness::new();
        system.open_demo("First");
        system.settle();
        system.frame(vec![]);
        system.frame(vec![]);
        harness.frame(vec![egui::Event::PointerGone]);
        let (own, system_texts) = (texts(&harness.frame(vec![])), texts(&system.frame(vec![])));
        assert!(
            own.len() > 8 && own == system_texts,
            "{own:?}\n{system_texts:?}"
        );
        assert!(
            !commands(&system.frame(vec![]))
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Decorations(_)))
        );
        assert_eq!(crate::title_bar::bar_rect(&system.ctx), None);

        // And back, from the toolbar row's own Settings: the bar at once.
        let size = harness.size;
        harness.click(egui::pos2(size.x - 8.0 - 20.0, 4.0 + 16.0));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        let item = painted(&output, "Use the system title bar").expect("the menu item");
        harness.click(item.center());
        assert!(!harness.manager.root.system_title_bar());
        let output = harness.frame(vec![]);
        assert_eq!(
            commands(&output),
            [egui::ViewportCommand::Decorations(false)]
        );
        title_bar(&mut harness, "workspace again");
    }

    #[test]
    fn a_saved_choice_of_the_system_title_bar_is_applied_on_the_first_frame() {
        #[derive(Default)]
        struct Storage(std::collections::HashMap<String, String>);
        impl eframe::Storage for Storage {
            fn get_string(&self, key: &str) -> Option<String> {
                self.0.get(key).cloned()
            }
            fn set_string(&mut self, key: &str, value: String) {
                self.0.insert(key.into(), value);
            }
            fn flush(&mut self) {}
        }
        use eframe::App as _;
        // Chosen from the manager's bar, with nothing open.
        let mut harness = own_title_bar();
        let (bar, _) = title_bar(&mut harness, "welcome");
        harness.click(settings_in(bar));
        harness.frame(vec![]);
        let output = harness.frame(vec![]);
        harness.click(
            painted(&output, "Use the system title bar")
                .unwrap()
                .center(),
        );
        assert!(harness.manager.root.system_title_bar());
        harness.frame(vec![]);
        // With the system's title bar the welcome screen has its own Settings
        // button again, and the bar is gone.
        let output = harness.frame(vec![]);
        assert_eq!(crate::title_bar::bar_rect(&harness.ctx), None);
        assert!(painted(&output, "Rustable").is_none());
        // Saved, and read back by the next start.
        let mut storage = Storage::default();
        harness.manager.save(&mut storage);
        let ctx = egui::Context::default();
        let mut cc = eframe::CreationContext::_new_kittest(ctx.clone());
        cc.storage = Some(&storage);
        let mut restarted = own_title_bar();
        restarted.ctx = ctx;
        restarted.manager.root = Rustable::new(&cc);
        assert!(restarted.manager.root.system_title_bar());
        // The window is made without decorations before the preference can be
        // read: the first frame asks for them, once.
        let output = restarted.frame(vec![]);
        assert!(commands(&output).contains(&egui::ViewportCommand::Decorations(true)));
        let output = restarted.frame(vec![]);
        assert!(!commands(&output).contains(&egui::ViewportCommand::Decorations(true)));
        assert_eq!(crate::title_bar::bar_rect(&restarted.ctx), None);

        // Where the app never draws the bar, the window is told nothing and the
        // choice is not offered.
        let mut elsewhere = Harness::new();
        for _ in 0..3 {
            let output = elsewhere.frame(vec![]);
            assert_eq!(commands(&output), []);
        }
        assert_eq!(crate::title_bar::bar_rect(&elsewhere.ctx), None);
        let settings = elsewhere
            .ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("connection-settings-button")))
            .expect("the welcome screen's Settings button");
        elsewhere.click(settings.center());
        elsewhere.frame(vec![]);
        let output = elsewhere.frame(vec![]);
        assert!(painted(&output, "Settings…").is_some());
        assert!(painted(&output, "Use the system title bar").is_none());
    }

    /// The window entry as eframe writes it, just before it calls the app's `save`.
    fn saved_window(maximized: bool, fullscreen: bool, size: egui::Vec2) -> String {
        format!(
            "(inner_position_pixels:Some((x:0.0,y:27.0)),outer_position_pixels:Some((x:0.0,y:27.0)),\
             fullscreen:{fullscreen},maximized:{maximized},\
             inner_size_points:Some((x:{:?},y:{:?})))",
            size.x, size.y
        )
    }

    #[derive(Default)]
    struct WindowStorage(std::collections::HashMap<String, String>);
    impl eframe::Storage for WindowStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn a_window_saved_maximized_is_saved_with_the_size_it_had_before() {
        maximized_window_keeps_its_normal_size(true);
    }

    /// Wayland tells a window nothing of where it is, so egui-winit leaves
    /// `inner_rect` empty there. The size is known all the same.
    #[test]
    fn a_window_that_is_not_told_its_position_still_saves_its_normal_size() {
        maximized_window_keeps_its_normal_size(false);
    }

    fn maximized_window_keeps_its_normal_size(positioned: bool) {
        use eframe::App as _;
        let normal = egui::vec2(1081.0, 675.0);
        let filled = egui::vec2(1600.0, 968.0);
        let ctx = egui::Context::default();
        let mut manager = test_manager(&ctx);
        let mut time = 0.0;
        let mut frame = |manager: &mut SessionWindows, size, maximized, fullscreen, after: f64| {
            time += after;
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let viewport = egui::ViewportInfo {
                focused: Some(true),
                inner_rect: positioned.then_some(rect),
                maximized: Some(maximized),
                fullscreen: Some(fullscreen),
                ..Default::default()
            };
            let mut frame = eframe::Frame::_new_kittest();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
                    time: Some(time),
                    focused: true,
                    ..Default::default()
                },
                |ctx| manager.update(ctx, &mut frame),
            );
        };
        // What eframe wrote, as the host's `save` leaves it.
        let saved = |manager: &mut SessionWindows, entry: String| {
            let mut storage = WindowStorage::default();
            storage.0.insert(SAVED_WINDOW.into(), entry);
            manager.save(&mut storage);
            storage
        };
        let size = |storage: &WindowStorage| {
            let window: SavedWindow = eframe::get_value(storage, SAVED_WINDOW).unwrap();
            (
                window.maximized,
                window.fullscreen,
                window.inner_size_points,
            )
        };

        // A normal window is saved as eframe saved it.
        frame(&mut manager, normal, false, false, 0.0);
        frame(&mut manager, normal, false, false, 1.0);
        let entry = saved_window(false, false, normal);
        assert_eq!(saved(&mut manager, entry.clone()).0[SAVED_WINDOW], entry);
        // Maximized, the window manager resizes it an instant before it says so.
        // That size is not the window's own; the one before it is, and is saved.
        frame(&mut manager, filled, false, false, 3.0);
        frame(&mut manager, filled, true, false, 0.01);
        frame(&mut manager, filled, true, false, 5.0);
        let storage = saved(&mut manager, saved_window(true, false, filled));
        assert_eq!(size(&storage), (true, false, Some(normal)));
        // The rest of the entry is as eframe wrote it.
        assert_eq!(storage.0[SAVED_WINDOW], saved_window(true, false, normal));
        // Fullscreen from there, and minimized: still the normal size.
        frame(&mut manager, egui::vec2(1600.0, 1000.0), true, true, 1.0);
        let storage = saved(
            &mut manager,
            saved_window(true, true, egui::vec2(1600.0, 1000.0)),
        );
        assert_eq!(size(&storage), (true, true, Some(normal)));

        // The next start reads the entry back: a session that never leaves the
        // maximized window still saves the normal size.
        let mut next = test_manager(&ctx);
        next.normal_size = NormalSize::restored(Some(&storage));
        frame(&mut next, normal, false, false, 0.0);
        frame(&mut next, filled, true, false, 0.01);
        frame(&mut next, filled, true, false, 9.0);
        let storage = saved(&mut next, saved_window(true, false, filled));
        assert_eq!(size(&storage), (true, false, Some(normal)));
        // Restored, the window is slow to shrink; resized by hand after that,
        // the new size is the normal one once it has lasted.
        let resized = egui::vec2(1200.0, 700.0);
        frame(&mut next, filled, false, false, 1.0);
        frame(&mut next, normal, false, false, 0.05);
        frame(&mut next, resized, false, false, 2.0);
        frame(&mut next, filled, true, false, 2.0);
        let storage = saved(&mut next, saved_window(true, false, filled));
        assert_eq!(size(&storage), (true, false, Some(resized)));

        // A window entry in another shape is not this code's to rewrite.
        let unknown = "(maximized:true,inner_size_points:Some((x:1600.0,y:968.0)),tiled:true)";
        assert_eq!(saved(&mut next, unknown.into()).0[SAVED_WINDOW], unknown);
        // Nor is there anything to put in a first session's entry before a
        // normal size was ever seen.
        let mut first = test_manager(&ctx);
        frame(&mut first, filled, true, false, 0.0);
        let entry = saved_window(true, false, filled);
        assert_eq!(saved(&mut first, entry.clone()).0[SAVED_WINDOW], entry);
        assert!(NormalSize::restored(None).settled.is_none());
        let normal_entry =
            WindowStorage([(SAVED_WINDOW.to_owned(), saved_window(false, false, normal))].into());
        assert!(NormalSize::restored(Some(&normal_entry)).settled.is_none());
    }

    #[test]
    fn a_minimized_window_does_not_change_the_normal_size() {
        let mut size = NormalSize::default();
        let mut see = |inner: egui::Vec2, minimized: bool, time: f64| {
            let viewport = egui::ViewportInfo {
                minimized: Some(minimized),
                maximized: Some(false),
                fullscreen: Some(false),
                ..Default::default()
            };
            size.observe(&viewport, inner, time);
        };
        see(egui::vec2(1081.0, 675.0), false, 0.0);
        see(egui::vec2(1081.0, 675.0), false, 1.0);
        // Minimized windows report whatever the platform likes, nothing included.
        see(egui::vec2(160.0, 28.0), true, 2.0);
        see(egui::Vec2::ZERO, false, 3.0);
        see(egui::vec2(160.0, 28.0), true, 9.0);
        assert_eq!(size.settled, Some(egui::vec2(1081.0, 675.0)));
    }
}

#[cfg(feature = "qa")]
#[path = "native_performance.rs"]
pub(crate) mod native_performance;
