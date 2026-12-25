//! Workspace toolbar pieces: the connection bar's parts, the Settings menu,
//! the unsaved-changes row, the sidebar's show/hide controls, the message
//! shown in place of a workspace whose connection could not be established,
//! and the SQL editor a connection opens on.
use super::*;

const SIDEBAR_STRIP_WIDTH: f32 = 28.0;

/// A connect that never produced a session. Drawn in place of the workspace
/// until it is retried or another connection replaces it.
pub(super) struct ConnectFailure {
    /// The driver's own text; also what `Rustable::error` holds for this failure.
    error: String,
    name: String,
    target: ConnectTarget,
    /// Present when the same connect can be sent again.
    command: Option<Command>,
    pending: Pending,
}

enum ConnectTarget {
    Address(String),
    File(String),
    Unknown,
}

impl ConnectFailure {
    fn identity(&self) -> Option<&ProfileIdentity> {
        match &self.pending {
            Pending::ConnectProfile { identity, .. } => Some(identity),
            _ => None,
        }
    }
}

/// A failed connect holds a copy of its profile's identity. Follow the saved
/// profile, so a rename or a new colour or environment shows in the message
/// and the bar without another attempt. Called when the profiles change, not
/// every frame.
pub(super) fn refresh_failed_profile(
    failure: &mut Option<ConnectFailure>,
    profiles: &crate::connection_profiles::ConnectionProfiles,
) {
    if let Some(failure) = failure
        && let Pending::ConnectProfile { identity, .. } = &mut failure.pending
    {
        Rustable::refresh_profile_identity_from(profiles, identity);
        failure.name.clone_from(&identity.name);
    }
}

/// Connection commands own their credentials and are not `Clone`; copy only
/// the variants that open a connection so a failed one can be retried.
fn connect_command_copy(command: &Command) -> Option<Command> {
    Some(match command {
        Command::Open(path) => Command::Open(path.clone()),
        Command::OpenPostgres(config) => Command::OpenPostgres(config.clone()),
        Command::OpenAthena(config) => Command::OpenAthena(config.clone()),
        Command::OpenSqlServer(config) => Command::OpenSqlServer(config.clone()),
        Command::OpenJdbc(config) => Command::OpenJdbc(config.clone()),
        Command::OpenWarehouse(config) => Command::OpenWarehouse(config.clone()),
        Command::OpenPgCompatible(config) => Command::OpenPgCompatible(config.clone()),
        Command::OpenDuckDb(config) => Command::OpenDuckDb(config.clone()),
        Command::OpenService(config) => Command::OpenService(config.clone()),
        Command::OpenMysql(config) => Command::OpenMysql(config.clone()),
        Command::OpenSingleStore(config) => Command::OpenSingleStore(config.clone()),
        _ => return None,
    })
}

fn connect_pending_copy(pending: &Pending) -> Option<Pending> {
    match pending {
        Pending::Connect(recent) => Some(Pending::Connect(recent.clone())),
        Pending::ConnectProfile { recent, identity } => Some(Pending::ConnectProfile {
            recent: recent.clone(),
            identity: identity.clone(),
        }),
        _ => None,
    }
}

fn connect_target(command: &Command) -> ConnectTarget {
    let address = |host: &str, port: u16| ConnectTarget::Address(format!("{host}:{port}"));
    match command {
        Command::Open(Some(path)) => ConnectTarget::File(path.display().to_string()),
        Command::OpenDuckDb(config) => ConnectTarget::File(config.path.display().to_string()),
        Command::OpenPostgres(config) => address(&config.host, config.port),
        Command::OpenMysql(config) | Command::OpenSingleStore(config) => {
            address(&config.host, config.port)
        }
        Command::OpenPgCompatible(config) => {
            address(&config.connection.host, config.connection.port)
        }
        Command::OpenSqlServer(config) => address(&config.settings.host, config.settings.port),
        Command::OpenJdbc(config) => address(&config.settings.host, config.settings.port),
        Command::OpenService(config) if !config.settings.endpoint.trim().is_empty() => {
            ConnectTarget::Address(config.settings.endpoint.trim().to_owned())
        }
        _ => ConnectTarget::Unknown,
    }
}

/// The part of the connection bar that takes its own clicks.
pub(super) struct ConnectionBarParts {
    pub database: Option<egui::Response>,
}

pub(super) struct ConnectionBarText<'a> {
    pub environment: &'a str,
    pub name: &'a str,
    /// The database button's label; `None` leaves the button out.
    pub database: Option<&'a str>,
    /// Quiet text after the name and the database button.
    pub note: Option<(&'a str, Color32)>,
    pub timing: &'a str,
    /// The title bar's order when room runs out: the name is cut before the
    /// database button is left out.
    pub keep_database: bool,
}

/// Where the title bar lets the connection bar stand: centred as a pill, and
/// slid off centre before anything in it is cut.
pub(super) struct PillSlot {
    /// From the icons before the pill to the icons after it.
    pub span: egui::Rangef,
    /// The title bar's own centre.
    pub center: egui::Pos2,
    /// The width it has when what it says needs no more.
    pub target: f32,
}

impl PillSlot {
    /// The pill's place for what it says, `content` being the width of that
    /// without and with its timing, and whether the timing is shown. When
    /// room runs out the timing goes first, and then the name is cut.
    pub(super) fn place(&self, content: Option<(f32, f32)>) -> (egui::Rect, bool) {
        let room = self.span.span().max(1.0);
        let (width, timing) = match content {
            Some((_, full)) if full <= room => (self.target.max(full), true),
            Some((tight, _)) => (self.target.max(tight), false),
            None => (self.target, true),
        };
        // On whole points, so its rounded ends are drawn crisp.
        let size = egui::vec2(width.ceil().min(room), crate::title_bar::PILL_HEIGHT);
        let left = (self.center.x - size.x / 2.0)
            .round()
            .min(self.span.max - size.x)
            .max(self.span.min);
        let top = self.center.y - size.y / 2.0;
        (
            egui::Rect::from_min_size(egui::pos2(left, top), size),
            timing,
        )
    }
}

/// How wide the connection bar must be to say all of this uncut, without and
/// with its timing: the sums `connection_bar_parts` lays its parts out by.
pub(super) fn connection_bar_width(
    ui: &egui::Ui,
    environment: &str,
    name: &str,
    database: Option<&str>,
    note: Option<&str>,
    timing: &str,
) -> (f32, f32) {
    let width = |text: &str, font: egui::FontId| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    let mono = egui::FontId::monospace(11.0);
    let mut labels = width(name, egui::FontId::proportional(13.0)) + 10.0;
    if let Some(database) = database {
        labels += width(database, egui::FontId::proportional(12.0)) + 54.0;
    }
    if let Some(note) = note {
        labels += if database.is_some() { 10.0 } else { 0.0 }
            + width(note, egui::FontId::proportional(13.0));
    }
    let mut room = labels;
    if !environment.is_empty() {
        // The marker is cut when it would leave the labels less than this.
        let marker = width(environment, mono.clone());
        room = (marker + 17.0 + labels).max((marker + 220.0).min(marker / 0.45));
    }
    // A point to spare: a width that only just fits may still be cut.
    let tight = 12.0 + room + 20.0 + 1.0;
    let timing = if timing.is_empty() {
        0.0
    } else {
        width(timing, mono)
    };
    (tight, tight + timing)
}

/// Paint environment, connection name, database button and timing inside the
/// bar, and return the database button's own click area. The name is a label.
pub(super) fn connection_bar_parts(
    ui: &egui::Ui,
    rect: egui::Rect,
    ink: Color32,
    text: &ConnectionBarText<'_>,
) -> ConnectionBarParts {
    let painter = ui.painter().with_clip_rect(rect);
    let mono = egui::FontId::monospace(11.0);
    let single_line = |text: &str, font: egui::FontId, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
        job.wrap.max_width = width.max(1.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let centered =
        |galley: &Arc<egui::Galley>, x: f32| egui::pos2(x, rect.center().y - galley.size().y / 2.0);
    let timing = painter.layout_no_wrap(text.timing.to_owned(), mono.clone(), ink);
    let end = rect.right() - 12.0 - timing.size().x - 8.0;
    painter.galley(
        centered(&timing, rect.right() - 12.0 - timing.size().x),
        timing,
        ink,
    );
    let labels = painter.with_clip_rect(egui::Rect::from_min_max(
        rect.min,
        egui::pos2(end.max(rect.left()), rect.bottom()),
    ));
    let mut x = rect.left() + 12.0;
    if !text.environment.is_empty() {
        // Leave the name and database button their room, but let a long
        // marker such as a lost connection use a wide bar.
        let room = end - x;
        let galley = single_line(
            text.environment,
            mono.clone(),
            (room - 220.0).max(room * 0.45),
        );
        let width = galley.size().x;
        labels.galley(centered(&galley, x), galley, ink);
        x += width + 8.0;
        labels.vline(
            x,
            rect.y_range().shrink(9.0),
            Stroke::new(1.0_f32, ink.gamma_multiply(0.45)),
        );
        x += 9.0;
    }
    let overlay = |hovered: bool| Color32::from_black_alpha(if hovered { 72 } else { 44 });
    let clickable = |area: egui::Rect, salt: &str, label: &str| {
        // Never take clicks over the timing or outside the bar.
        let area = area.intersect(egui::Rect::from_min_max(
            rect.min,
            egui::pos2(end, rect.bottom()),
        ));
        area.is_positive().then(|| {
            let response = ui.interact(area, ui.id().with(salt), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
            });
            response
        })
    };
    // The name keeps room for the database button before it starts to clip.
    let reserved = match text.database {
        Some(label) if text.keep_database => {
            let label = label.to_owned();
            painter
                .layout_no_wrap(label, egui::FontId::proportional(12.0), ink)
                .size()
                .x
                + 54.0
        }
        Some(_) => 96.0,
        None => 0.0,
    };
    let galley = single_line(
        text.name,
        egui::FontId::proportional(13.0),
        (end - x - 10.0 - reserved).max(24.0),
    );
    let width = galley.size().x;
    labels.galley(centered(&galley, x), galley, ink);
    x += width + 10.0;
    let mut database = None;
    if let Some(label) = text.database {
        let galley = single_line(
            label,
            egui::FontId::proportional(12.0),
            (end - x - 54.0).max(1.0),
        );
        let area = egui::Rect::from_min_size(
            egui::pos2(x, rect.center().y - 12.0),
            egui::vec2(galley.size().x + 54.0, 24.0),
        );
        // A button that would be cut off is left out; its shortcut still works.
        if area.right() <= end {
            database = clickable(area, "connection-database", "Open database");
        }
        if database.is_some() {
            let hovered = database.as_ref().is_some_and(|button| button.hovered());
            labels.rect_filled(area, 12.0, overlay(hovered));
            crate::icons::paint(
                &labels,
                egui::pos2(area.left() + 16.0, area.center().y),
                "database",
                13.0,
                ink,
            );
            let chevron = area.left() + 28.0 + galley.size().x + 12.0;
            labels.galley(centered(&galley, area.left() + 28.0), galley, ink);
            crate::icons::paint(
                &labels,
                egui::pos2(chevron, area.center().y),
                "chevron-down",
                11.0,
                ink,
            );
            x = area.right() + 10.0;
        }
    }
    if let Some((note, color)) = text.note {
        let mut job = egui::text::LayoutJob::simple_singleline(
            note.to_owned(),
            egui::FontId::proportional(13.0),
            color,
        );
        job.wrap.max_width = (end - x).max(1.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        labels.galley(centered(&galley, x), galley, color);
    }
    ConnectionBarParts { database }
}

/// Two chevrons pointing where the sidebar goes: left to hide, right to show.
fn sidebar_chevrons(ui: &mut egui::Ui, hide: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 23.0), egui::Sense::click());
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 5.0, visuals.weak_bg_fill);
    }
    for offset in [-3.0, 3.0] {
        crate::icons::paint(
            ui.painter(),
            rect.center() + egui::vec2(offset, 0.0),
            if hide {
                "chevron-left"
            } else {
                "chevron-right"
            },
            14.0,
            visuals.fg_stroke.color,
        );
    }
    let label = if hide { "Hide sidebar" } else { "Show sidebar" };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

/// The SQL grid footer's action buttons: rounded and 28 points high. Views
/// that sit with the grid use them instead of a size of their own.
fn footer_action_buttons(ui: &mut egui::Ui) {
    rounded_action_buttons(ui);
    ui.spacing_mut().interact_size.y = 28.0;
    ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
    ui.spacing_mut().item_spacing.x = 6.0;
}

/// A Copy button that confirms the click in place: the clipboard and "Copy"
/// become a check and "Copied" for a moment, in a button that keeps its size.
/// It says the copy was handed to the platform, not that the clipboard was
/// read back. Repaints are asked for only until the confirmation ends.
fn copy_button(ui: &mut egui::Ui, hint: &str, value: impl FnOnce() -> String) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(82.0, crate::controls::BUTTON_HEIGHT),
        egui::Sense::click(),
    );
    let feedback = response.id.with("copied-until");
    let now = ui.input(|input| input.time);
    if response.clicked() {
        ui.ctx().copy_text(value());
        ui.data_mut(|data| data.insert_temp(feedback, now + 1.5));
    }
    let until = ui
        .data(|data| data.get_temp::<f64>(feedback))
        .unwrap_or(0.0);
    let copied = now < until;
    if copied {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }
    let visuals = ui.style().interact(&response);
    ui.painter().rect(
        rect,
        5.0,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    crate::icons::paint(
        ui.painter(),
        egui::pos2(rect.left() + 15.0, rect.center().y),
        if copied { "check" } else { "clipboard" },
        13.0,
        visuals.text_color(),
    );
    ui.painter().text(
        egui::pos2(rect.left() + 27.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if copied { "Copied" } else { "Copy" },
        egui::TextStyle::Button.resolve(ui.style()),
        visuals.text_color(),
    );
    let label = if copied { "Copied" } else { hint };
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label)
}

/// How much of a driver's message the failure message lays out. Copy takes all of it.
const DRIVER_TEXT_SHOWN: usize = 4_000;

fn unsaved_changes_label(count: usize) -> String {
    format!(
        "{count} {} not saved",
        if count == 1 { "change" } else { "changes" }
    )
}

/// Extra space between the staged-changes count and the Discard button.
const UNSAVED_LABEL_GAP: f32 = 6.0;

/// The colour of the staged-changes count. The light theme's own warning
/// orange is too pale on its panel for text this small, so a darker amber
/// stands in there. The other themes use their warning colour as it is.
fn unsaved_changes_color(visuals: &egui::Visuals) -> Color32 {
    if visuals.dark_mode || crate::solarized::is_active(visuals) {
        visuals.warn_fg_color
    } else {
        Color32::from_rgb(180, 83, 9)
    }
}

/// How wide `unsaved_changes_actions` draws for `count` staged changes: the
/// count, the gap after it and the three buttons, with `padding` on each side
/// of a button's text and `gap` between neighbours.
pub(super) fn unsaved_changes_width(ui: &egui::Ui, count: usize, padding: f32, gap: f32) -> f32 {
    let measure = |text: String, style: egui::TextStyle| {
        ui.painter()
            .layout_no_wrap(text, style.resolve(ui.style()), Color32::PLACEHOLDER)
            .size()
            .x
    };
    let button = |text: &str| measure(text.to_owned(), egui::TextStyle::Button) + padding * 2.0;
    // Each widget is placed on a whole point, so allow one for each.
    measure(unsaved_changes_label(count), egui::TextStyle::Body)
        + UNSAVED_LABEL_GAP
        + button("Discard")
        + button("Preview")
        + button("Save changes")
        + gap * 3.0
        + 4.0
}

impl Rustable {
    /// What the plug button did: ask for the connection manager, from the
    /// launcher when this workspace is hosted by one.
    pub(super) fn request_connection_manager(&mut self) {
        if self.child_window {
            self.manager_requested = true;
        } else {
            self.connections = true;
        }
    }

    /// Open the manager on this workspace's own connection, where its name,
    /// colour and environment are edited.
    pub(super) fn request_connection_edit(&mut self) {
        self.connection_edit_requested = true;
        if !self.child_window {
            self.select_manager_profile(self.workspace_profile_id());
        }
        self.request_connection_manager();
    }

    /// True once after "edit this connection" was asked for, so a host can
    /// tell it from a plain manager request raised in the same frame.
    pub(crate) fn take_connection_edit_request(&mut self) -> bool {
        std::mem::take(&mut self.connection_edit_requested)
    }

    /// The connection was never established and its message is showing.
    pub(crate) fn connection_unreachable(&self) -> bool {
        self.connect_failure.is_some()
    }

    /// The saved profile this workspace is for, whether or not it connected.
    pub(crate) fn workspace_profile_id(&self) -> Option<crate::connection_profiles::ProfileId> {
        self.active_profile_id().or_else(|| {
            self.connect_failure
                .as_ref()
                .and_then(|failure| failure.identity())
                .map(|identity| identity.id)
        })
    }

    /// Keep what a retry needs while a connect is on its way to the worker.
    pub(super) fn connect_retry_copy(command: &Command) -> Option<Command> {
        command
            .replaces_connection()
            .then(|| connect_command_copy(command))
            .flatten()
    }

    /// A failed connect with no session behind it becomes the in-place
    /// message. Returns false when a live session remains and the failure is
    /// an ordinary error.
    pub(super) fn record_connect_failure(&mut self, pending: Option<Pending>, error: &str) -> bool {
        let attempt = self.connect_attempt.take();
        let Some(pending) = pending
            .as_ref()
            .and_then(connect_pending_copy)
            .filter(|_| self.engine.is_empty())
        else {
            return false;
        };
        let target = attempt
            .as_ref()
            .map_or(ConnectTarget::Unknown, connect_target);
        let name = match (&pending, &target) {
            (Pending::ConnectProfile { identity, .. }, _) => identity.name.clone(),
            (_, ConnectTarget::File(path)) => std::path::Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(path)
                .to_owned(),
            (_, ConnectTarget::Address(address)) => address.clone(),
            (_, ConnectTarget::Unknown) => "the database".into(),
        };
        self.connect_failure = Some(ConnectFailure {
            error: error.to_owned(),
            name,
            target,
            command: attempt,
            pending,
        });
        true
    }

    /// Send the failed connect again, exactly as it was first sent.
    pub(crate) fn retry_connect(&mut self) {
        let Some(failure) = self.connect_failure.take() else {
            return;
        };
        if let (Some(command), Some(pending)) = (
            failure.command.as_ref().and_then(connect_command_copy),
            connect_pending_copy(&failure.pending),
        ) {
            self.dispatch(command, pending);
        }
        // The message stays up while the retry runs, and if the worker could
        // not take the command; connecting clears it and a failure replaces it.
        self.connect_failure = Some(failure);
    }

    /// The profile a connect is for, before it becomes the active profile.
    fn unconnected_identity(&self) -> Option<&ProfileIdentity> {
        if self.active_profile.is_some() {
            return None;
        }
        match &self.pending {
            Some(Pending::ConnectProfile { identity, .. }) => Some(identity),
            _ => self
                .connect_failure
                .as_ref()
                .and_then(|failure| failure.identity()),
        }
    }

    pub(super) fn connection_bar_style(&self) -> ConnectionStyle {
        self.unconnected_identity().map_or_else(
            || self.active_connection_style(),
            |identity| ConnectionStyle {
                environment: identity.environment.clone(),
                color: identity.color,
            },
        )
    }

    pub(super) fn connection_bar_name(&self) -> &str {
        if let Some(identity) = self.unconnected_identity() {
            return &identity.name;
        }
        match &self.connect_failure {
            Some(failure) => &failure.name,
            None => self.active_connection_name(),
        }
    }

    /// The toast must not repeat what the in-place message already says.
    pub(super) fn connect_failure_owns_error(&self) -> bool {
        self.connect_failure
            .as_ref()
            .is_some_and(|failure| self.error.as_deref() == Some(failure.error.as_str()))
    }

    pub(super) fn connect_failure_panel(&mut self, ctx: &egui::Context) {
        let Some(failure) = &self.connect_failure else {
            return;
        };
        let title = match failure.target {
            ConnectTarget::File(_) => format!("Can't open {}", failure.name),
            _ => format!("Can't reach {}", failure.name),
        };
        let hint = " For a local database this usually means its stack isn't running. Start it, then try again.";
        let (before, target, after) = match &failure.target {
            ConnectTarget::Address(address) => (
                "The connection to ",
                address.as_str(),
                format!(" could not be established.{hint}"),
            ),
            ConnectTarget::File(path) => (
                "The file ",
                path.as_str(),
                " could not be opened.".to_owned(),
            ),
            ConnectTarget::Unknown => (
                "",
                "",
                format!("The connection could not be established.{hint}"),
            ),
        };
        // A driver can say a great deal; the box shows a bounded part of it.
        let error = failure.error.as_str();
        let shown = error
            .char_indices()
            .nth(DRIVER_TEXT_SHOWN)
            .map_or(error, |(end, _)| &error[..end]);
        let retrying = self.pending.is_some();
        let retryable = failure.command.is_some();
        let blocked = self.dialog_owns_workspace_shortcuts();
        let (mut retry, mut edit) = (false, false);
        egui::CentralPanel::default().show(ctx, |ui| {
            if blocked {
                ui.disable();
            }
            let width = (ui.available_width() - 32.0).clamp(1.0, 520.0);
            let top = (ui.available_height() * 0.3 - 40.0).max(16.0);
            let left = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.add_space(top);
            ui.horizontal(|ui| {
                ui.add_space(left);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 12.0;
                    let (tile, _) =
                        ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                    let alert = ui.visuals().error_fg_color;
                    ui.painter()
                        .rect_filled(tile, 10.0, alert.gamma_multiply(0.16));
                    crate::icons::paint(ui.painter(), tile.center(), "circle-alert", 22.0, alert);
                    ui.label(RichText::new(title).size(20.0).strong());
                    let color = ui.visuals().text_color();
                    let mut job = egui::text::LayoutJob::default();
                    let body = egui::TextFormat::simple(egui::FontId::proportional(14.0), color);
                    job.append(before, 0.0, body.clone());
                    job.append(
                        target,
                        0.0,
                        egui::TextFormat::simple(egui::FontId::monospace(13.0), color),
                    );
                    job.append(&after, 0.0, body);
                    ui.add(egui::Label::new(job).wrap());
                    ui.horizontal_wrapped(|ui| {
                        footer_action_buttons(ui);
                        retry = ui
                            .add_enabled(
                                retryable && !retrying,
                                crate::controls::primary_button(
                                    ui,
                                    if retrying {
                                        "Connecting…"
                                    } else {
                                        "Try again"
                                    },
                                ),
                            )
                            .on_disabled_hover_text(if retrying {
                                "Connecting now"
                            } else {
                                "This connection cannot be sent again from here. Open it from Edit connection…"
                            })
                            .clicked();
                        edit = ui.button("Edit connection…").clicked();
                    });
                    egui::Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(8.0)
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.0;
                            let quiet = ui.visuals().weak_text_color();
                            ui.horizontal(|ui| {
                                crate::controls::section_label(ui, "What the driver said");
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        copy_button(ui, "Copy the driver's message", || {
                                            error.to_owned()
                                        })
                                    },
                                );
                            });
                            egui::ScrollArea::vertical()
                                .max_height(160.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(RichText::new(shown).monospace())
                                            .wrap()
                                            .selectable(true),
                                    );
                                });
                            if shown.len() < error.len() {
                                ui.label(
                                    RichText::new(
                                        "This is the start of a long message. Copy takes all of it.",
                                    )
                                    .small()
                                    .color(quiet),
                                );
                            }
                        });
                });
            });
        });
        if retry {
            self.retry_connect();
        }
        if edit {
            self.request_connection_edit();
        }
    }

    /// A connection opens on a SQL editor with the keyboard in it, and on no
    /// table. A database just chosen on it ends the same way while no table
    /// is open. The editor is one already open, the one shown last or else
    /// the first; with none open, the draft kept for this connection if
    /// there is one, and an empty editor otherwise. A workspace without SQL
    /// editors is left alone.
    pub(super) fn start_on_editor(&mut self) {
        if !self.has_query_tabs()
            || !self.table_tabs.is_empty()
            || self.showing_strip_tab().is_some()
        {
            return;
        }
        let open = if self.tabs.get(self.tab).is_some_and(|tab| tab.open) {
            Some(self.tab)
        } else {
            self.tabs.iter().position(|tab| tab.open)
        };
        match open {
            Some(index) => self.activate_query(index),
            None => self.show_query(),
        }
    }

    /// The empty workspace's way to an editor, under its two lines. Left out
    /// where there is no SQL editor to open.
    pub(super) fn empty_state_new_query(&mut self, ui: &mut egui::Ui) {
        if self.view == View::Query || !self.browse.table.is_empty() || !self.has_query_tabs() {
            return;
        }
        ui.add_space(12.0);
        if crate::controls::new_button(ui, "New query", false)
            .on_hover_text(format!(
                "New query tab · {}",
                crate::icons::shortcut(ui.ctx(), false, "T")
            ))
            .clicked()
        {
            self.new_tab();
        }
    }

    /// Discard, Preview and Save for staged changes, in their own row under
    /// the grid's footer controls. The grid footer draws them itself when it
    /// has the room, and this row is for when it has not and for views without
    /// that footer. Nothing is drawn without staged changes.
    pub(super) fn unsaved_changes_bar(&mut self, ui: &mut egui::Ui) {
        if self.changes.is_empty() {
            return;
        }
        egui::TopBottomPanel::bottom(egui::Id::new((ui.ctx().viewport_id(), "unsaved-changes")))
            .exact_height(44.0)
            .show_inside(ui, |ui| {
                footer_action_buttons(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.unsaved_changes_actions(ui)
                });
            });
    }

    /// The staged-changes count with Discard, Preview and Save, for a
    /// right-to-left row: Save ends up at the right edge.
    pub(super) fn unsaved_changes_actions(&mut self, ui: &mut egui::Ui) {
        let idle = self.pending.is_none();
        let count = self.changes.len();
        // Idle is the only other thing these wait for.
        let busy = "Wait for the running operation to finish";
        let save = ui
            .add_enabled(
                idle && !self.safe,
                crate::controls::primary_button(ui, "Save changes"),
            )
            .on_hover_text(format!(
                "Save changes · {}",
                crate::icons::shortcut(ui.ctx(), false, "S")
            ));
        let save = save.on_disabled_hover_text(if self.safe {
            "Turn off Safe mode to save changes"
        } else {
            busy
        });
        if save.clicked() {
            self.save_changes(false);
        }
        let preview = ui
            .add_enabled(idle, egui::Button::new("Preview"))
            .on_disabled_hover_text(busy);
        if preview.clicked() {
            self.preview_changes();
        }
        preview.context_menu(|ui| self.staged_changes_list(ui));
        preview.on_hover_text(format!(
            "Preview changes as SQL ({count}) · {}
Right-click to inspect or remove individual changes",
            crate::icons::shortcut(ui.ctx(), true, "P")
        ));
        if ui
            .add_enabled(idle, egui::Button::new("Discard"))
            .on_hover_text(format!(
                "Discard all changes · {}",
                crate::icons::shortcut(ui.ctx(), true, "Backspace")
            ))
            .on_disabled_hover_text(busy)
            .clicked()
        {
            self.discard_changes();
        }
        ui.add_space(UNSAVED_LABEL_GAP);
        ui.label(
            RichText::new(unsaved_changes_label(count)).color(unsaved_changes_color(ui.visuals())),
        );
    }

    /// Save, Preview and Discard as menu items, for the narrow layout while
    /// the Items or Inspector panel is drawn in place of the grid and the
    /// unsaved-changes row under it. They are enabled as the toolbar buttons
    /// they stand in for were: also during a cell edit that has staged
    /// nothing yet, which a save commits first.
    pub(super) fn unsaved_changes_menu_section(&mut self, ui: &mut egui::Ui) {
        let count = self.changes.len();
        let idle = self.pending.is_none();
        let editable = idle && (count > 0 || self.edit.is_some());
        let unavailable = if idle {
            "Nothing is staged to save"
        } else {
            "Wait for the running operation to finish"
        };
        if count > 0 {
            ui.label(
                RichText::new(unsaved_changes_label(count))
                    .color(unsaved_changes_color(ui.visuals())),
            );
        } else {
            ui.weak("No unsaved changes");
        }
        if ui
            .add_enabled(
                editable && !self.safe,
                crate::icons::shortcut_menu_item("Save changes", false, "S"),
            )
            .on_disabled_hover_text(if editable {
                "Turn off Safe mode to save changes"
            } else {
                unavailable
            })
            .clicked()
        {
            self.save_changes(false);
            ui.close();
        }
        if ui
            .add_enabled(
                editable,
                crate::icons::shortcut_menu_item("Preview changes as SQL", true, "P"),
            )
            .on_disabled_hover_text(unavailable)
            .clicked()
        {
            self.preview_changes();
            ui.close();
        }
        // The Preview button's right-click list. One popup is open at a time,
        // so inside a menu it is a submenu.
        ui.add_enabled_ui(count > 0, |ui| {
            ui.menu_button("Staged changes", |ui| self.staged_changes_list(ui))
                .response
                .on_disabled_hover_text("Nothing is staged");
        });
        if ui
            .add_enabled(
                editable,
                crate::icons::shortcut_menu_item("Discard all changes", true, "Backspace"),
            )
            .on_disabled_hover_text(unavailable)
            .clicked()
        {
            self.discard_changes();
            ui.close();
        }
    }

    #[cfg(unix)]
    fn ai_control_on(&self) -> bool {
        self.matrix.as_ref().is_some_and(|bridge| bridge.enabled)
    }

    /// AI control exists on Unix only.
    #[cfg(not(unix))]
    fn ai_control_on(&self) -> bool {
        false
    }

    /// The narrow toolbar has no Settings button to draw selected, so AI
    /// control being on gets a marker of its own there. Nothing is drawn while
    /// it is off. The marker opens the AI section, where it is turned off.
    #[cfg(unix)]
    pub(super) fn ai_control_marker(&mut self, ui: &mut egui::Ui) {
        if !self.ai_control_on() {
            return;
        }
        let response = ui
            .add(egui::Button::new(RichText::new("AI").strong()).selected(true))
            .on_hover_text("AI control is on");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                "AI control is on",
            )
        });
        egui::Popup::menu(&response).show(|ui| {
            ui.set_min_width(220.0);
            self.matrix_menu_section(ui);
        });
    }

    /// The one Settings button at the right end of the toolbar.
    pub(super) fn settings_menu(&mut self, ui: &mut egui::Ui) {
        self.settings_button(ui, false);
    }

    /// The Settings button and its menu. `quiet`: an icon button with no group
    /// around it, as the title bar draws its items.
    fn settings_button(&mut self, ui: &mut egui::Ui, quiet: bool) {
        let ai_on = self.ai_control_on();
        // With the AI button gone, the selected state is what shows AI control is on.
        let response = if quiet {
            crate::icons::button(ui, "sliders-horizontal", crate::title_bar::ITEM, ai_on)
        } else {
            crate::icons::toolbar_group(ui, 1, |ui| {
                crate::icons::button(
                    ui,
                    "sliders-horizontal",
                    crate::icons::TOOLBAR_BUTTON,
                    ai_on,
                )
            })
            .inner
        }
        .on_hover_text(if ai_on {
            "Settings · AI control is on"
        } else {
            "Settings"
        });
        // The shared icon button names this icon "Options"; here it is Settings.
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Settings")
        });
        egui::Popup::menu(&response).show(|ui| {
            // A fixed width: Find anything's shortcut is pushed to the right edge of
            // whatever width is on offer, and a menu offers most of the window.
            ui.set_width(220.0);
            // A specialized browser has neither SQL tabs for AI control nor the
            // navigator: its title bar offers the rest of the menu.
            let sql = self.has_query_tabs();
            #[cfg(unix)]
            if sql && self.matrix_menu_section(ui) {
                ui.separator();
            }
            if sql
                && ui
                    .add(crate::icons::shortcut_menu_item(
                        "Find anything",
                        false,
                        "P",
                    ))
                    .clicked()
            {
                self.open_navigator(false);
                ui.close();
            }
            if ui.button("Settings…").clicked() {
                self.settings_open = true;
                ui.close();
            }
            if crate::title_bar::system_item(ui, &mut self.prefs.system_title_bar) {
                self.shared_preferences_dirty = true;
            }
        });
    }

    /// The toolbar as the window's title bar: Safe mode and Refresh at the
    /// bar's far left, the connection bar as a pill at its centre, then the
    /// pane toggles and Settings before the window buttons. Returns false
    /// when the window is too narrow for that: the bar then only names the
    /// connection, and the toolbar row follows under it as it is without a
    /// title bar of the app's.
    pub(super) fn title_bar_toolbar(
        &mut self,
        ctx: &egui::Context,
        transaction: db::TransactionState,
    ) -> bool {
        #[cfg(unix)]
        let working = self.matrix_interaction_locked() && ctx.content_rect().width() < 1000.0;
        #[cfg(not(unix))]
        let working = false;
        if working || crate::session_windows::workspace_width(ctx) < 720.0 {
            crate::title_bar::plain(ctx, self.connection_bar_name());
            return false;
        }
        crate::title_bar::show(ctx, |ui, bar| {
            if self.dialog_owns_workspace_shortcuts() {
                #[cfg(unix)]
                if self.matrix_interaction_locked() {
                    ui.visuals_mut().disabled_alpha = 0.82;
                }
                ui.disable();
            }
            let (area, full) = (bar.rect(), bar.full());
            let item = crate::title_bar::ITEM;
            let row = |left: f32, count: f32| {
                egui::Rect::from_min_size(
                    egui::pos2(left, area.center().y - item.y / 2.0),
                    egui::vec2(count * item.x, item.y),
                )
            };
            let trail = row(area.right() - 3.0 * item.x, 3.0);
            // The cancel button stands beside the pill while one is shown.
            let cancel = if self.pending.is_some() && !self.query_action_visible(ctx) {
                28.0
            } else {
                0.0
            };
            // Safe mode and Refresh start the bar. The pill never reaches them,
            // and what lies between them and the pill is empty bar.
            let lead = row(area.left() + 8.0, 2.0);
            let slot = PillSlot {
                span: egui::Rangef::new(lead.right() + 8.0, trail.left() - 8.0 - cancel),
                center: full.center(),
                target: (full.width() * 0.38).min(600.0),
            };
            let pill = self.connection_status_in(ui, transaction, Some(slot));
            bar.take(pill.with_max_x(pill.right() + cancel));
            // Without a connection only Settings and the bar can act.
            let unreachable = self.connection_unreachable();
            bar.items(ui, lead, |ui| {
                if unreachable {
                    ui.disable();
                }
                self.safe_mode_toggle(ui, Some(item.x));
                self.refresh_button(ui, item);
            });
            bar.items(ui, trail, |ui| {
                ui.add_enabled_ui(!unreachable, |ui| {
                    let activity = self.prefs.activity_visible;
                    pane_toggles::buttons(
                        ui,
                        item,
                        &mut self.prefs.activity_visible,
                        &mut self.inspector,
                    );
                    self.shared_preferences_dirty |= activity != self.prefs.activity_visible;
                });
                self.settings_button(ui, true);
            });
        });
        true
    }

    /// The title bar over a specialized browser, which draws its own toolbar
    /// under it: the connection as a pill at the centre, Settings, and the
    /// window buttons.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn connection_title_bar(&mut self, ctx: &egui::Context) {
        crate::title_bar::show(ctx, |ui, bar| {
            let (area, full) = (bar.rect(), bar.full());
            let item = crate::title_bar::ITEM;
            let trail = egui::Rect::from_min_size(
                egui::pos2(area.right() - item.x, area.center().y - item.y / 2.0),
                item,
            );
            let style = self.connection_bar_style();
            let environment = style.environment.to_uppercase();
            let name = self.connection_bar_name();
            let slot = PillSlot {
                span: egui::Rangef::new(area.left() + 8.0, trail.left() - 8.0),
                center: full.center(),
                target: (full.width() * 0.38).min(600.0),
            };
            let content = connection_bar_width(ui, &environment, name, None, None, "");
            let (pill, _) = slot.place(Some(content));
            let fill = Color32::from_rgb(style.color[0], style.color[1], style.color[2]);
            ui.painter().rect_filled(pill, pill.height() / 2.0, fill);
            // It names the connection and takes no clicks, so it moves the
            // window as the empty bar around it does.
            connection_bar_parts(
                ui,
                pill,
                if fill.intensity() > 0.6 {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
                &ConnectionBarText {
                    environment: &environment,
                    name,
                    database: None,
                    note: None,
                    timing: "",
                    keep_database: true,
                },
            );
            bar.items(ui, trail, |ui| self.settings_button(ui, true));
        });
    }

    /// The hide control at the right of the sidebar's section header.
    pub(super) fn sidebar_hide_button(&mut self, ui: &mut egui::Ui) {
        if sidebar_chevrons(ui, true).clicked() {
            self.prefs.sidebar_hidden = true;
            self.shared_preferences_dirty = true;
        }
    }

    /// What is left of a hidden sidebar: a slim strip with the way back.
    pub(super) fn sidebar_strip(&mut self, ctx: &egui::Context) {
        let mut frame = egui::Frame::side_top_panel(&ctx.style());
        frame.inner_margin = egui::Margin::symmetric(4, 0);
        // Line the button up with the sidebar's own section header.
        frame.inner_margin.top = (ctx.style().spacing.item_spacing.y + 4.0).round() as i8;
        egui::SidePanel::left(egui::Id::new((ctx.viewport_id(), "sidebar-hidden")))
            .frame(frame)
            .resizable(false)
            // A panel's width is its outer width, frame margins included. Given
            // less than the button and the margins need, the panel still takes
            // their width but paints only the width it was given, and the rest
            // is a band of window background beside it.
            .exact_width(SIDEBAR_STRIP_WIDTH)
            .show(ctx, |ui| {
                if self.dialog_owns_workspace_shortcuts() {
                    ui.disable();
                }
                if sidebar_chevrons(ui, false).clicked() {
                    self.prefs.sidebar_hidden = false;
                    self.shared_preferences_dirty = true;
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: egui::Vec2 = egui::vec2(1280.0, 760.0);

    fn collect(
        shape: &egui::Shape,
        texts: &mut Vec<(String, egui::Rect)>,
        rects: &mut Vec<(egui::Rect, Color32)>,
    ) {
        match shape {
            egui::Shape::Text(text) => texts.push((
                text.galley.text().to_owned(),
                egui::Rect::from_min_size(text.pos, text.galley.size()),
            )),
            egui::Shape::Rect(rect) => rects.push((rect.rect, rect.fill)),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, texts, rects);
                }
            }
            _ => {}
        }
    }

    /// What one frame painted: every text with its bounds, and every
    /// rectangle with its fill.
    struct Painted {
        texts: Vec<(String, egui::Rect)>,
        rects: Vec<(egui::Rect, Color32)>,
        /// Filled rectangles as they show: cut to their clip rectangle, in paint order.
        fills: Vec<(egui::Rect, Color32)>,
        /// Where full-height vertical lines were drawn.
        vlines: Vec<f32>,
        /// Where images, the icons among them, were drawn.
        images: Vec<egui::Rect>,
        /// Text the frame handed to the platform clipboard.
        copied: Vec<String>,
        /// How long the frame said it can wait before the next one.
        repaint: std::time::Duration,
    }

    /// What of a shape reaches the screen through its clip rectangle.
    fn collect_visible(
        shape: &egui::Shape,
        clip: egui::Rect,
        fills: &mut Vec<(egui::Rect, Color32)>,
        vlines: &mut Vec<f32>,
        images: &mut Vec<egui::Rect>,
    ) {
        match shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                images.push(mesh.calc_bounds());
            }
            egui::Shape::Rect(rect) if rect.fill.a() > 0 => {
                let visible = rect.rect.intersect(clip);
                if visible.is_positive() {
                    fills.push((visible, rect.fill));
                }
            }
            egui::Shape::LineSegment { points, stroke }
                if stroke.width > 0.0
                    && (points[0].x - points[1].x).abs() < 0.01
                    && (points[0].y - points[1].y).abs() > 100.0
                    && clip.x_range().contains(points[0].x) =>
            {
                vlines.push(points[0].x);
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_visible(shape, clip, fills, vlines, images);
                }
            }
            _ => {}
        }
    }

    impl Painted {
        /// The fill that shows at a point: the last one painted there, if any.
        fn fill_at(&self, pos: egui::Pos2) -> Option<Color32> {
            self.fills
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(pos))
                .map(|(_, fill)| *fill)
        }
        fn has(&self, text: &str) -> bool {
            self.texts.iter().any(|(painted, _)| painted == text)
        }
        fn count(&self, text: &str) -> usize {
            self.texts
                .iter()
                .filter(|(painted, _)| painted == text)
                .count()
        }
        fn containing(&self, part: &str) -> bool {
            self.texts.iter().any(|(painted, _)| painted.contains(part))
        }
        fn center(&self, text: &str) -> egui::Pos2 {
            self.texts
                .iter()
                .find(|(painted, _)| painted == text)
                .unwrap_or_else(|| panic!("{text:?} is not painted: {:?}", self.texts))
                .1
                .center()
        }
        /// Toolbar groups and the connection bar share one height.
        fn toolbar_groups(&self) -> Vec<(egui::Rect, Color32)> {
            let mut groups: Vec<_> = self
                .rects
                .iter()
                .filter(|(rect, _)| {
                    (rect.height() - crate::icons::TOOLBAR_GROUP_HEIGHT).abs() < 0.1
                })
                .copied()
                .collect();
            groups.sort_by(|a, b| a.0.left().total_cmp(&b.0.left()));
            groups
        }
        fn connection_bar(&self) -> (egui::Rect, Color32) {
            self.toolbar_groups()
                .into_iter()
                .max_by(|a, b| a.0.width().total_cmp(&b.0.width()))
                .expect("the connection bar is painted")
        }
    }

    struct Harness {
        ctx: egui::Context,
        app: Rustable,
        render: fn(&mut Rustable, &egui::Context),
        time: f64,
        size: egui::Vec2,
    }

    impl Harness {
        fn new(
            app: Rustable,
            ctx: egui::Context,
            render: fn(&mut Rustable, &egui::Context),
        ) -> Self {
            let mut harness = Self {
                ctx,
                app,
                render,
                time: 0.0,
                size: SIZE,
            };
            // Panels and popups settle their sizes over the first frames.
            harness.frame(vec![]);
            harness.frame(vec![]);
            harness
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Painted {
            self.time += 0.1;
            let (app, render) = (&mut self.app, self.render);
            let output = self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ctx| render(app, ctx),
            );
            let mut painted = Painted {
                texts: Vec::new(),
                rects: Vec::new(),
                fills: Vec::new(),
                vlines: Vec::new(),
                images: Vec::new(),
                copied: output
                    .platform_output
                    .commands
                    .iter()
                    .filter_map(|command| match command {
                        egui::OutputCommand::CopyText(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                repaint: output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            };
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut painted.texts, &mut painted.rects);
                collect_visible(
                    &clipped.shape,
                    clipped.clip_rect,
                    &mut painted.fills,
                    &mut painted.vlines,
                    &mut painted.images,
                );
            }
            painted
        }

        /// Press and release at a point, then draw the frame that follows.
        fn click(&mut self, pos: egui::Pos2, button: egui::PointerButton) -> Painted {
            let press = |pressed| egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            self.frame(vec![])
        }
    }

    fn workspace_app(ctx: &egui::Context) -> Rustable {
        let mut app = Rustable::with_optional_connection(ctx, Preferences::default(), None, None);
        app.connections = false;
        app
    }

    fn identity(name: &str) -> ProfileIdentity {
        ProfileIdentity {
            id: crate::connection_profiles::ProfileId(7),
            name: name.into(),
            environment: "local".into(),
            color: [40, 110, 80],
        }
    }

    fn settle(app: &mut Rustable) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.pending.is_some() {
            assert!(std::time::Instant::now() < deadline, "worker timed out");
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    fn staged_change() -> Change {
        Change::DropColumn {
            table: "listings".into(),
            column: "price".into(),
        }
    }

    fn narrow(app: Rustable, ctx: egui::Context) -> Harness {
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        harness.size = egui::vec2(640.0, 760.0);
        harness.frame(vec![]);
        harness
    }

    const UNSAVED_MENU_ITEMS: [&str; 4] = [
        "Save changes",
        "Preview changes as SQL",
        "Staged changes",
        "Discard all changes",
    ];

    #[test]
    fn narrow_window_offers_unsaved_change_actions_under_the_grid_and_not_in_more() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.changes.push(staged_change());
        let mut harness = narrow(app, ctx);
        let painted = harness.frame(vec![]);
        for label in ["Discard", "Preview", "Save changes", "1 change not saved"] {
            assert!(
                painted.has(label),
                "{label} is missing: {:?}",
                painted.texts
            );
        }
        let menu = harness.click(painted.center("More"), egui::PointerButton::Primary);
        for label in ["Find anything", "SQL activity", "Settings…"] {
            assert!(menu.has(label), "{label} is missing: {:?}", menu.texts);
        }
        // The row is on screen, so the menu does not repeat its actions.
        assert_eq!(menu.count("Save changes"), 1, "{:?}", menu.texts);
        for label in &UNSAVED_MENU_ITEMS[1..] {
            assert!(!menu.has(label), "{label} is repeated: {:?}", menu.texts);
        }
    }

    #[test]
    fn narrow_window_keeps_unsaved_change_actions_in_more_while_a_panel_covers_the_grid() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.changes.push(staged_change());
        let mut harness = narrow(app, ctx);
        // Items, then Inspector: either is drawn in place of the grid and its row.
        for panel in [1, 2] {
            harness.app.compact_panel = panel;
            harness.frame(vec![]);
            let painted = harness.frame(vec![]);
            assert!(
                !painted.has("Save changes") && !painted.containing("not saved"),
                "{:?}",
                painted.texts
            );
            let menu = harness.click(painted.center("More"), egui::PointerButton::Primary);
            assert!(menu.has("1 change not saved"), "{:?}", menu.texts);
            for label in UNSAVED_MENU_ITEMS {
                assert_eq!(menu.count(label), 1, "{label}: {:?}", menu.texts);
            }
            // The menu closes on the click that follows.
            harness.click(menu.center("More"), egui::PointerButton::Primary);
        }
        let more = harness.frame(vec![]).center("More");
        let menu = harness.click(more, egui::PointerButton::Primary);
        harness.click(
            menu.center("Discard all changes"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.changes.is_empty());
        assert_eq!(harness.app.status, "Changes discarded");

        harness.app.changes.push(staged_change());
        let menu = harness.click(more, egui::PointerButton::Primary);
        harness.click(menu.center("Save changes"), egui::PointerButton::Primary);
        assert!(
            matches!(harness.app.pending, Some(Pending::Plan(true))),
            "Save changes plans the staged changes"
        );
    }

    #[test]
    fn more_is_as_wide_as_its_items_not_the_window() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.changes.push(staged_change());
        let mut harness = narrow(app, ctx);
        harness.app.compact_panel = 1;
        let more = harness.frame(vec![]).center("More");
        harness.click(more, egui::PointerButton::Primary);
        let menu = harness.frame(vec![]);
        // Every shortcut ends its row at the menu's right edge.
        let left = menu.center("Find anything").x;
        let right = |key: &str| {
            menu.texts
                .iter()
                .find(|(text, _)| text == key || text.ends_with(&format!("+{key}")))
                .unwrap_or_else(|| panic!("no {key} shortcut: {:?}", menu.texts))
                .1
                .right()
        };
        assert!(right("P") - left <= 320.0, "{}", right("P") - left);
        assert!((right("P") - right("Backspace")).abs() < 0.5);
        assert!((right("P") - right("S")).abs() < 0.5);
    }

    #[test]
    fn unsaved_change_actions_in_more_are_enabled_as_the_toolbar_buttons_were() {
        let ctx = egui::Context::default();
        let mut harness = narrow(workspace_app(&ctx), ctx);
        harness.app.compact_panel = 1;
        let more = harness.frame(vec![]).center("More");
        let choose = |harness: &mut Harness, item: &str| {
            let menu = harness.click(more, egui::PointerButton::Primary);
            harness.click(menu.center(item), egui::PointerButton::Primary);
        };
        // Nothing staged and no cell being edited: nothing to act on.
        harness.app.status = "Ready".into();
        let menu = harness.click(more, egui::PointerButton::Primary);
        assert!(menu.has("No unsaved changes"), "{:?}", menu.texts);
        harness.click(more, egui::PointerButton::Primary);
        choose(&mut harness, "Discard all changes");
        assert_eq!(harness.app.status, "Ready");

        // A cell edit that has staged nothing yet is enough, as it was.
        harness.app.edit = Some(CellEdit {
            bulk_rows: Vec::new(),
            bulk_changed: false,
            undo_initialized: false,
            insert_id: None,
            advance: 0,
            table: "listings".into(),
            row: Vec::new(),
            original_value: Value::Null,
            column: "price".into(),
            text: "19".into(),
            kind: 3,
            focus: false,
            inspector: true,
        });
        choose(&mut harness, "Discard all changes");
        assert!(harness.app.edit.is_none());
        assert_eq!(harness.app.status, "Changes discarded");

        // Safe mode holds Save back and nothing else.
        harness.app.changes.push(staged_change());
        harness.app.safe = true;
        choose(&mut harness, "Save changes");
        assert!(harness.app.pending.is_none() && harness.app.error.is_none());
        choose(&mut harness, "Preview changes as SQL");
        assert!(matches!(harness.app.pending, Some(Pending::Plan(false))));

        // A running operation owns the staged plan.
        harness.app.safe = false;
        harness.app.pending = Some(Pending::Apply);
        choose(&mut harness, "Discard all changes");
        assert_eq!(harness.app.changes.len(), 1);
    }

    #[test]
    fn unsaved_change_actions_appear_only_with_staged_changes() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.workspace(ctx));
        let painted = harness.frame(vec![]);
        for label in ["Discard", "Preview", "Save changes"] {
            assert!(!painted.has(label), "{label} must wait for a staged change");
        }
        assert!(!painted.containing("not saved"));

        harness.app.changes.push(staged_change());
        let painted = harness.frame(vec![]);
        for label in ["Discard", "Preview", "Save changes", "1 change not saved"] {
            assert!(
                painted.has(label),
                "{label} is missing: {:?}",
                painted.texts
            );
        }
        harness.app.changes.push(staged_change());
        assert!(harness.frame(vec![]).has("2 changes not saved"));

        // The eye button's right-click list moved with it to Preview.
        let preview = harness.frame(vec![]).center("Preview");
        let painted = harness.click(preview, egui::PointerButton::Secondary);
        assert!(painted.has("2 pending changes"), "{:?}", painted.texts);
        harness.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);

        let discard = harness.frame(vec![]).center("Discard");
        let painted = harness.click(discard, egui::PointerButton::Primary);
        assert!(harness.app.changes.is_empty());
        assert_eq!(harness.app.status, "Changes discarded");
        assert!(!painted.has("Save changes") && !painted.containing("not saved"));
    }

    #[test]
    fn unsaved_change_actions_follow_safe_mode_and_running_work() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.workspace(ctx));
        harness.app.changes.push(staged_change());
        harness.app.safe = true;
        let save = harness.frame(vec![]).center("Save changes");
        harness.click(save, egui::PointerButton::Primary);
        assert!(
            harness.app.error.is_none() && harness.app.pending.is_none(),
            "Safe mode leaves Save changes disabled"
        );
        // A running operation owns the staged plan: nothing may discard it.
        harness.app.safe = false;
        harness.app.pending = Some(Pending::Apply);
        let discard = harness.frame(vec![]).center("Discard");
        harness.click(discard, egui::PointerButton::Primary);
        assert_eq!(harness.app.changes.len(), 1);
    }

    fn table_view(view: View) -> Harness {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.view = view;
        app.prefs.activity_visible = false;
        Harness::new(app, ctx, |app, ctx| app.workspace(ctx))
    }

    #[test]
    fn staged_changes_take_the_footers_right_side_and_the_grid_keeps_its_height() {
        let mut harness = table_view(View::Data);
        let before = harness.frame(vec![]);
        assert!(before.has("Import / Export"), "{:?}", before.texts);
        let row = before.center("Data").y;

        harness.app.changes.push(staged_change());
        let painted = harness.frame(vec![]);
        // Nothing is added under the footer, and paging gives its place up.
        assert_eq!(painted.center("Data").y, row);
        assert!(!painted.has("Import / Export"), "{:?}", painted.texts);
        let actions = ["1 change not saved", "Discard", "Preview", "Save changes"];
        for label in actions {
            assert_eq!(painted.count(label), 1, "{label}: {:?}", painted.texts);
            assert!(
                (painted.center(label).y - row).abs() < 2.0,
                "{label} is on the footer's row: {:?}",
                painted.texts
            );
        }
        // Left to right as in the row they come from, ending at the right edge.
        let left = |label: &str| painted.center(label).x;
        assert!(left("Discard") < left("Preview") && left("Preview") < left("Save changes"));
        assert!(SIZE.x - left("Save changes") < 70.0);
        // The count is laid out from its right edge: its position is where it ends.
        let (_, count) = painted
            .texts
            .iter()
            .find(|(text, _)| text == actions[0])
            .unwrap();
        assert!(count.left() < left("Discard") - 20.0);

        // Search keeps its button, left of the count.
        assert!(!harness.app.filters_visible);
        let search = egui::pos2(count.left() - count.width() - 20.0, row);
        harness.click(search, egui::PointerButton::Primary);
        assert!(harness.app.filters_visible);

        // The same buttons do what the row's did.
        let discard = harness.frame(vec![]).center("Discard");
        let painted = harness.click(discard, egui::PointerButton::Primary);
        assert!(harness.app.changes.is_empty());
        assert!(painted.has("Import / Export") && !painted.has("Save changes"));
    }

    #[test]
    fn staged_changes_fall_back_to_their_own_row_when_the_footer_is_too_narrow() {
        let mut harness = table_view(View::Data);
        harness.size = egui::vec2(640.0, 760.0);
        harness.frame(vec![]);
        let row = harness.frame(vec![]).center("Data").y;
        harness.app.changes.push(staged_change());
        harness.frame(vec![]);
        let painted = harness.frame(vec![]);
        // The footer is as it was, one row higher, and the actions are under it.
        assert!(painted.has("Import / Export"), "{:?}", painted.texts);
        assert_eq!(painted.center("Data").y, row - 44.0);
        for label in ["Discard", "Preview", "Save changes"] {
            assert_eq!(painted.count(label), 1, "{label}: {:?}", painted.texts);
            assert!((painted.center(label).y - row).abs() < 2.0, "{label}");
        }
    }

    #[test]
    fn staged_changes_use_the_footer_of_every_table_view_and_their_own_row_in_a_query() {
        for view in [View::Structure, View::Indexes, View::Triggers] {
            let mut harness = table_view(view);
            let row = harness.frame(vec![]).center("Data").y;
            harness.app.changes.push(staged_change());
            let painted = harness.frame(vec![]);
            assert_eq!(painted.center("Data").y, row);
            assert!(!painted.has("Import / Export"), "{:?}", painted.texts);
            assert!((painted.center("Save changes").y - row).abs() < 2.0);
        }
        // A query's results have no such footer: the row stays under them.
        let mut harness = table_view(View::Query);
        harness.app.changes.push(staged_change());
        let painted = harness.frame(vec![]);
        for label in ["1 change not saved", "Discard", "Preview", "Save changes"] {
            assert_eq!(painted.count(label), 1, "{label}: {:?}", painted.texts);
        }
    }

    #[test]
    fn unsaved_changes_count_is_readable_on_the_footer_in_light_and_dark() {
        let luminance = |color: Color32| {
            let channel = |value: u8| {
                let value = f32::from(value) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            channel(color.r()) * 0.2126 + channel(color.g()) * 0.7152 + channel(color.b()) * 0.0722
        };
        let contrast = |a: Color32, b: Color32| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let ctx = egui::Context::default();
        for (appearance, theme) in [
            (Appearance::Light, egui::Theme::Light),
            (Appearance::Dark, egui::Theme::Dark),
        ] {
            apply_theme(&ctx, appearance);
            let visuals = &ctx.style_of(theme).visuals;
            // The footer and the row under it are painted with the panel's fill.
            let ratio = contrast(unsaved_changes_color(visuals), visuals.panel_fill);
            assert!(ratio >= 4.5, "{theme:?}: {ratio}");
        }
        // Solarized keeps its own yellow, as its palette is the canonical one.
        for (appearance, theme) in [
            (Appearance::SolarizedLight, egui::Theme::Light),
            (Appearance::SolarizedDark, egui::Theme::Dark),
        ] {
            apply_theme(&ctx, appearance);
            let visuals = &ctx.style_of(theme).visuals;
            assert_eq!(unsaved_changes_color(visuals), crate::solarized::YELLOW);
        }
    }

    #[test]
    #[ignore = "manual table footer CPU measurements with and without staged changes"]
    fn table_footer_staged_changes_frame_benchmark() {
        // No changes, changes in the footer, and changes in the row a narrow footer leaves them.
        for (case, staged, width) in [
            ("none", 0, 1280.0),
            ("footer", 12, 1280.0),
            ("row", 12, 640.0),
        ] {
            let ctx = egui::Context::default();
            let mut app = workspace_app(&ctx);
            app.view = View::Data;
            app.prefs.activity_visible = false;
            app.changes
                .extend(std::iter::repeat_with(staged_change).take(staged));
            let mut samples = Vec::new();
            for frame in 0..180 {
                let start = std::time::Instant::now();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 760.0),
                        )),
                        time: Some(frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 }),
                        ..Default::default()
                    },
                    |ctx| app.workspace(ctx),
                );
                let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(&format!("footer/staged/{case}"), &samples);
        }
    }

    fn settings_button(painted: &Painted) -> egui::Pos2 {
        let (rect, _) = *painted.toolbar_groups().last().expect("toolbar groups");
        assert!((rect.width() - crate::icons::toolbar_group_width(1)).abs() < 0.1);
        rect.center()
    }

    #[test]
    fn settings_menu_offers_find_anything_and_settings() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.toolbar(ctx));
        let closed = harness.frame(vec![]);
        // Their own toolbar buttons are gone; the menu is the way in.
        assert!(!closed.has("Find anything") && !closed.has("Settings…"));
        assert!(!closed.has("AI"));
        let button = settings_button(&closed);
        assert!(button.x > SIZE.x - 40.0, "Settings ends the toolbar");

        let open = harness.click(button, egui::PointerButton::Primary);
        assert!(
            open.has("Find anything") && open.has("Settings…"),
            "{:?}",
            open.texts
        );
        assert!(open.center("Find anything").y < open.center("Settings…").y);
        // No AI bridge in this workspace: the AI section is left out.
        assert!(!open.has("Enable AI control") && !open.has("Connect an AI agent…"));

        harness.click(open.center("Settings…"), egui::PointerButton::Primary);
        assert!(harness.app.settings_open);
        harness.app.settings_open = false;

        let open = harness.click(button, egui::PointerButton::Primary);
        harness.click(open.center("Find anything"), egui::PointerButton::Primary);
        assert!(harness.app.navigator.open);
    }

    #[test]
    fn settings_menu_is_as_wide_as_its_items_not_the_window() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.toolbar(ctx));
        let button = settings_button(&harness.frame(vec![]));
        harness.click(button, egui::PointerButton::Primary);
        let open = harness.frame(vec![]);
        // The shortcut ends the Find anything row at the menu's right edge.
        let label = open.center("Find anything");
        let shortcut = open
            .texts
            .iter()
            .find(|(text, _)| text == "P" || text.ends_with("+P"))
            .unwrap_or_else(|| panic!("no shortcut: {:?}", open.texts))
            .1;
        assert!(
            shortcut.right() - label.x <= 220.0,
            "Find anything row spans {}",
            shortcut.right() - label.x
        );
    }

    #[cfg(unix)]
    #[test]
    fn settings_menu_leads_with_the_ai_section() {
        let ctx = egui::Context::default();
        let mut app = Rustable::with_preferences(&ctx, Preferences::default());
        settle(&mut app);
        app.connections = false;
        let connector = Arc::new(
            crate::matrix_connector::Connector::new(
                std::path::Path::new("/opt/rustable/rustable"),
                std::path::Path::new("/tmp/rustable.sock"),
            )
            .unwrap(),
        );
        app.offer_matrix_connection(Some(&connector));
        let mut harness = Harness::new(app, ctx, |app, ctx| app.toolbar(ctx));
        let button = settings_button(&harness.frame(vec![]));
        // The button's own fill at rest, with the pointer away so it is not a hover.
        let selected = |harness: &mut Harness| {
            harness.frame(vec![egui::Event::PointerMoved(egui::pos2(300.0, 400.0))]);
            harness.frame(vec![]).rects.iter().any(|(rect, _)| {
                rect.center().distance(button) < 1.0
                    && (rect.size() - crate::icons::TOOLBAR_BUTTON).length() < 0.1
            })
        };
        assert!(!selected(&mut harness));
        let open = harness.click(button, egui::PointerButton::Primary);
        let order = [
            "AI",
            "Enable AI control",
            "Connect an AI agent…",
            "Find anything",
            "Settings…",
        ];
        for pair in order.windows(2) {
            assert!(
                open.center(pair[0]).y < open.center(pair[1]).y,
                "{} must come before {}",
                pair[0],
                pair[1]
            );
        }
        assert!(!harness.app.matrix.as_ref().unwrap().enabled);
        harness.click(
            open.center("Enable AI control"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.matrix.as_ref().unwrap().enabled);
        // Settings is drawn selected while AI control is on.
        assert!(selected(&mut harness));

        // The same item turns it off again.
        let open = harness.click(button, egui::PointerButton::Primary);
        harness.click(
            open.center("Enable AI control"),
            egui::PointerButton::Primary,
        );
        assert!(!harness.app.matrix.as_ref().unwrap().enabled);
        assert!(!selected(&mut harness));

        let open = harness.click(button, egui::PointerButton::Primary);
        harness.click(
            open.center("Connect an AI agent…"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.matrix_connector_open());
    }

    #[cfg(unix)]
    #[test]
    fn narrow_toolbar_marks_ai_control_while_it_is_on() {
        let ctx = egui::Context::default();
        let mut app = Rustable::with_preferences(&ctx, Preferences::default());
        settle(&mut app);
        app.connections = false;
        let connector = Arc::new(
            crate::matrix_connector::Connector::new(
                std::path::Path::new("/opt/rustable/rustable"),
                std::path::Path::new("/tmp/rustable.sock"),
            )
            .unwrap(),
        );
        app.offer_matrix_connection(Some(&connector));
        let mut harness = Harness::new(app, ctx, |app, ctx| app.toolbar(ctx));
        harness.size = egui::vec2(640.0, 760.0);
        harness.frame(vec![]);
        // Off: the narrow toolbar says nothing about AI.
        let off = harness.frame(vec![]);
        assert!(!off.has("AI"), "{:?}", off.texts);
        let menu = harness.click(off.center("More"), egui::PointerButton::Primary);
        harness.click(
            menu.center("Enable AI control"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.matrix.as_ref().unwrap().enabled);

        // On: the marker sits with the panel buttons, left of More.
        let on = harness.frame(vec![]);
        assert_eq!(on.count("AI"), 1, "{:?}", on.texts);
        assert!(on.center("Inspector").x < on.center("AI").x);
        assert!(on.center("AI").x < on.center("More").x);
        // It opens the AI section, where the same item turns AI control off.
        let menu = harness.click(on.center("AI"), egui::PointerButton::Primary);
        assert!(menu.has("Connect an AI agent…"), "{:?}", menu.texts);
        harness.click(
            menu.center("Enable AI control"),
            egui::PointerButton::Primary,
        );
        assert!(!harness.app.matrix.as_ref().unwrap().enabled);
        let off = harness.frame(vec![]);
        assert!(!off.has("AI"), "{:?}", off.texts);
    }

    fn panel(ctx: &egui::Context, name: &str) -> egui::Rect {
        egui::containers::panel::PanelState::load(ctx, egui::Id::new((ctx.viewport_id(), name)))
            .unwrap_or_else(|| panic!("the {name} panel is not showing"))
            .rect
    }

    #[test]
    fn sidebar_hides_from_its_header_and_returns_from_the_left_strip() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let shown = harness.frame(vec![]);
        let sidebar = panel(&harness.ctx, "sidebar");
        let history = shown
            .texts
            .iter()
            .find(|(text, _)| text == "History")
            .expect("section header")
            .1;
        // The control ends the header row without covering the last section.
        let hide = egui::pos2(sidebar.right() - 18.0, history.center().y);
        assert!(
            hide.x - 10.0 >= history.right(),
            "{hide:?} overlaps {history:?}"
        );
        harness.click(hide, egui::PointerButton::Primary);
        assert!(harness.app.prefs.sidebar_hidden);
        assert!(harness.app.shared_preferences_dirty);

        harness.app.shared_preferences_dirty = false;
        let hidden = harness.frame(vec![]);
        assert!(!hidden.has("Items") && !hidden.has("History"));
        let strip = panel(&harness.ctx, "sidebar-hidden");
        assert!(strip.left() <= 0.5 && strip.width() <= 28.5, "{strip:?}");
        // The strip starts under the toolbar, holds only its button, and
        // nothing of the workspace (its tab strip included) is drawn over it.
        assert!(strip.top() >= 43.0, "{strip:?}");
        assert!(
            !hidden.texts.iter().any(|(_, rect)| strip.intersects(*rect)),
            "{:?}",
            hidden.texts
        );
        let show = egui::pos2(strip.center().x, strip.top() + 18.0);
        let shown = harness.click(show, egui::PointerButton::Primary);
        assert!(!harness.app.prefs.sidebar_hidden);
        assert!(harness.app.shared_preferences_dirty);
        assert!(shown.has("Items") && shown.has("History"));
    }

    #[test]
    fn hidden_sidebar_strip_is_one_filled_column_with_one_hairline() {
        // Alone at the window's left edge, and beside a host's connection strip.
        for hosted in [false, true] {
            let ctx = egui::Context::default();
            let mut app = workspace_app(&ctx);
            app.prefs.sidebar_hidden = true;
            let render: fn(&mut Rustable, &egui::Context) = if hosted {
                |app, ctx| {
                    egui::SidePanel::left("host-connection-strip")
                        .resizable(false)
                        .exact_width(68.0)
                        .frame(egui::Frame::new().fill(ctx.style().visuals.extreme_bg_color))
                        .show(ctx, |_| {});
                    app.toolbar(ctx);
                    app.render_workspace_frame(ctx);
                }
            } else {
                |app, ctx| {
                    app.toolbar(ctx);
                    app.render_workspace_frame(ctx);
                }
            };
            let mut harness = Harness::new(app, ctx, render);
            let painted = harness.frame(vec![]);
            let strip = panel(&harness.ctx, "sidebar-hidden");
            assert_eq!(strip.left(), if hosted { 68.0 } else { 0.0 });
            assert_eq!(strip.width(), SIDEBAR_STRIP_WIDTH, "{strip:?}");

            // Every point across the strip, and on into the workspace beside it,
            // is painted, and in the workspace's own fill: no band of another
            // colour and no gap that shows the window behind.
            let fill = harness.ctx.style().visuals.panel_fill;
            assert_ne!(fill, harness.ctx.style().visuals.extreme_bg_color);
            for y in [
                strip.top() + 80.0,
                strip.center().y,
                strip.center().y + 120.0,
            ] {
                let mut x = strip.left() + 0.5;
                while x < strip.right() + 12.0 {
                    assert_eq!(
                        painted.fill_at(egui::pos2(x, y)),
                        Some(fill),
                        "hosted={hosted} x={x} y={y}"
                    );
                    x += 1.0;
                }
            }
            // One hairline, where the strip meets the workspace. The strip
            // cannot be resized, so nothing else is drawn on that edge.
            let lines: Vec<f32> = painted
                .vlines
                .iter()
                .copied()
                .filter(|x| *x > strip.left() + 1.0 && *x < strip.right() + 12.0)
                .collect();
            assert_eq!(lines.len(), 1, "hosted={hosted} {lines:?}");
            assert!(
                (lines[0] - strip.right()).abs() <= 1.0,
                "{lines:?} {strip:?}"
            );
        }
    }

    #[test]
    fn toolbar_has_no_sidebar_plug_or_staged_change_buttons() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.toolbar(ctx));
        harness.app.changes.push(staged_change());
        let painted = harness.frame(vec![]);
        // Left to right: the bar, Safe mode and Refresh, the pane toggles,
        // Settings. Nothing sits to the left of the bar any more.
        let groups = painted.toolbar_groups();
        let (bar, _) = painted.connection_bar();
        assert_eq!(groups[0].0, bar, "the bar starts the toolbar");
        assert!(bar.left() < 12.0, "{bar:?}");
        let expected = [
            crate::icons::toolbar_group_width(2),
            crate::icons::toolbar_group_width(2),
            crate::icons::toolbar_group_width(1),
        ];
        assert_eq!(groups.len(), expected.len() + 1, "{groups:?}");
        for ((rect, _), width) in groups[1..].iter().zip(expected) {
            assert!((rect.width() - width).abs() < 0.1, "{groups:?}");
            assert!(rect.left() >= bar.right() + 5.0, "{groups:?}");
        }
        // The query button is gone, and so is the room that was kept for it.
        assert!(!painted.has("New query") && !painted.has("SQL"));
        toolbar_is_packed(&painted, SIZE.x);
    }

    /// The bar ends one gap before the buttons, the buttons sit one gap apart
    /// and the last one ends at the window's edge: no room is kept for a
    /// button that is not drawn.
    fn toolbar_is_packed(painted: &Painted, window: f32) {
        let groups = painted.toolbar_groups();
        let gap = groups[1].0.left() - groups[0].0.right();
        assert!((10.0..=16.0).contains(&gap), "{groups:?}");
        for pair in groups[1..].windows(2) {
            let gap = pair[1].0.left() - pair[0].0.right();
            assert!((4.0..=6.0).contains(&gap), "{groups:?}");
        }
        let end = groups.last().unwrap().0.right();
        assert!((0.0..=12.0).contains(&(window - end)), "{groups:?}");
    }

    #[test]
    fn the_toolbar_keeps_no_room_for_a_query_button_at_any_width() {
        // From the narrowest window the wide toolbar is drawn in, upward.
        for width in [720.0, 892.0, 1000.0, 1280.0, 1920.0] {
            let ctx = egui::Context::default();
            let mut app = workspace_app(&ctx);
            app.engine = "MySQL".into();
            app.active_profile = Some(identity("Acme local MySQL"));
            app.connected_database = Some("acme".into());
            let mut harness = Harness::new(app, ctx, |app, ctx| app.toolbar(ctx));
            harness.size = egui::vec2(width, 760.0);
            harness.frame(vec![]);
            let painted = harness.frame(vec![]);
            assert_eq!(painted.toolbar_groups().len(), 4, "width {width}");
            assert!(!painted.has("New query"), "width {width}");
            toolbar_is_packed(&painted, width);
            let (bar, _) = painted.connection_bar();
            assert!(bar.width() > 400.0, "width {width}: {bar:?}");
        }
    }

    #[test]
    fn the_narrow_toolbar_still_opens_the_sql_editor() {
        let ctx = egui::Context::default();
        let mut harness = narrow(workspace_app(&ctx), ctx);
        let painted = harness.frame(vec![]);
        // The only "New query" is the empty workspace's, under the toolbar.
        assert!(
            !painted
                .texts
                .iter()
                .any(|(text, rect)| text == "New query" && rect.top() < 44.0),
            "{:?}",
            painted.texts
        );
        for text in ["Items", "SQL", "Inspector", "More"] {
            assert!(painted.has(text), "{text:?}: {:?}", painted.texts);
        }
        // Items covers the workspace and its tab strip; SQL leads back to an editor.
        harness.click(painted.center("Items"), egui::PointerButton::Primary);
        assert_eq!(harness.app.compact_panel, 1);
        harness.click(painted.center("SQL"), egui::PointerButton::Primary);
        assert_eq!(harness.app.compact_panel, 0);
        assert!(harness.app.view == View::Query && harness.app.tabs[harness.app.tab].open);
    }

    #[test]
    fn connection_name_is_a_label_and_the_bar_keeps_appearance_on_right_click() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.child_window = true;
        app.engine = "MySQL".into();
        app.active_profile = Some(identity("Meteor local MySQL"));
        app.connected_database = Some("meteor".into());
        let mut harness = Harness::new(app, ctx, |app, ctx| app.toolbar(ctx));
        let painted = harness.frame(vec![]);
        assert!(
            painted.has("LOCAL") && painted.has("meteor"),
            "{:?}",
            painted.texts
        );
        // The name is text and nothing more: the database button follows it
        // one gap on, with no arrow and no room for one in between.
        let name = painted
            .texts
            .iter()
            .find(|(text, _)| text == "Meteor local MySQL")
            .expect("the name")
            .1;
        let database = painted.center("meteor");
        let button = painted
            .rects
            .iter()
            .map(|(rect, _)| *rect)
            .find(|rect| (rect.height() - 24.0).abs() < 0.1 && rect.contains(database))
            .expect("the database button");
        assert!(
            (button.left() - name.right() - 10.0).abs() < 0.6,
            "{name:?} {button:?}"
        );
        // The only arrow in the bar is the database button's own.
        let (bar, _) = painted.connection_bar();
        let icons: Vec<_> = painted
            .images
            .iter()
            .filter(|icon| bar.contains_rect(**icon))
            .collect();
        assert_eq!(icons.len(), 2, "{icons:?}");
        assert!(
            icons.iter().all(|icon| button.contains_rect(**icon)),
            "{icons:?} {button:?}"
        );

        // A click on it opens nothing, here or in the host.
        let name = name.center();
        let clicked = harness.click(name, egui::PointerButton::Primary);
        assert!(!harness.app.take_manager_request() && !harness.app.connections);
        assert!(!harness.app.take_connection_edit_request());
        assert!(!harness.app.navigator.open);
        assert_eq!(clicked.texts.len(), painted.texts.len(), "no menu opened");

        // Resting on it says what the rest of the bar says, not "Connections".
        harness.frame(vec![egui::Event::PointerMoved(name)]);
        harness.time += 2.0;
        harness.frame(vec![]);
        let hovered = harness.frame(vec![]);
        assert!(
            hovered.containing("Right-click to edit connection appearance"),
            "{:?}",
            hovered.texts
        );
        assert!(!hovered.containing("Connections"), "{:?}", hovered.texts);
        harness.frame(vec![egui::Event::PointerGone]);

        // The database button lives in the bar and still browses databases.
        harness.click(painted.center("meteor"), egui::PointerButton::Primary);
        assert!(harness.app.navigator.open);
        assert!(!harness.app.take_manager_request());
        harness.app.navigator.open = false;

        // A plain click on the rest of the bar no longer opens anything.
        let empty = egui::pos2(painted.center("meteor").x + 260.0, name.y);
        harness.click(empty, egui::PointerButton::Primary);
        assert!(!harness.app.take_manager_request() && !harness.app.connections);

        let menu = harness.click(empty, egui::PointerButton::Secondary);
        let edit = menu.center("Edit connection appearance…");
        harness.click(edit, egui::PointerButton::Primary);
        assert!(harness.app.take_connection_edit_request());
        assert!(harness.app.take_manager_request());

        // The name is as inert outside a host.
        harness.app.child_window = false;
        harness.click(name, egui::PointerButton::Primary);
        assert!(!harness.app.connections);
        assert!(!harness.app.take_manager_request());
    }

    #[test]
    fn the_switcher_shortcut_still_raises_the_manager_request() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.child_window = true;
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.manager_shortcut(ctx);
            app.toolbar(ctx);
        });
        harness.frame(vec![egui::Event::Key {
            key: egui::Key::N,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        assert!(!harness.app.connections, "a hosted workspace asks its host");
        assert!(harness.app.take_manager_request());
        assert!(!harness.app.take_manager_request());
    }

    const REFUSED: &str =
        "Could not connect to address `127.0.0.1:3406`: Connection refused (os error 111)";

    /// A hosted workspace whose first connect was refused, as the worker reports it.
    fn refused(ctx: &egui::Context) -> Rustable {
        let mut app = workspace_app(ctx);
        app.child_window = true;
        refuse(&mut app, identity("Amber local MySQL"));
        app
    }

    fn refuse(app: &mut Rustable, identity: ProfileIdentity) {
        let (sender, receiver) = mpsc::channel();
        app.worker.rx = receiver;
        app.connect_attempt = Some(Command::OpenMysql(crate::connection::MysqlConfig {
            host: "127.0.0.1".into(),
            port: 3406,
            ..Default::default()
        }));
        app.pending = Some(Pending::ConnectProfile {
            recent: None,
            identity,
        });
        sender.send(Err(REFUSED.into())).unwrap();
        app.poll();
    }

    fn save_profile(app: &mut Rustable, name: &str) -> crate::connection_profiles::ProfileId {
        let id = app
            .prefs
            .saved_connections
            .add_profile(crate::connection_profiles::Profile::draft(
                name.into(),
                crate::connection_profiles::ConnectionKind::SQLite {
                    path: "amber.db".into(),
                },
            ))
            .unwrap();
        app.profiles_changed();
        id
    }

    fn rename_profile(
        app: &mut Rustable,
        id: crate::connection_profiles::ProfileId,
        name: &str,
        environment: &str,
    ) {
        let mut profile = app.prefs.saved_connections.profile(id).unwrap().clone();
        profile.name = name.into();
        profile.environment = environment.into();
        app.prefs.saved_connections.update_profile(profile).unwrap();
        app.profiles_changed();
    }

    fn saved_identity(
        app: &Rustable,
        id: crate::connection_profiles::ProfileId,
    ) -> ProfileIdentity {
        ProfileIdentity::from(app.prefs.saved_connections.profile(id).unwrap())
    }

    #[test]
    fn a_renamed_connection_shows_its_new_name_in_the_failure_message_without_another_attempt() {
        let ctx = egui::Context::default();
        let mut root = workspace_app(&ctx);
        let id = save_profile(&mut root, "Amber local MySQL");
        let mut child = workspace_app(&ctx);
        child.child_window = true;
        refuse(&mut child, saved_identity(&root, id));
        root.sync_window_profile(&mut child);
        assert!(child.connection_unreachable());

        rename_profile(&mut root, id, "Amber staging", "staging");
        assert!(root.sync_window_profile(&mut child));
        // Nothing was sent again: the message itself follows the profile.
        assert!(child.pending.is_none() && child.connection_unreachable());
        assert_eq!(child.workspace_profile_id(), Some(id));
        let mut harness = Harness::new(child, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        for text in ["Can't reach Amber staging", "Amber staging", "STAGING"] {
            assert!(
                painted.has(text),
                "{text:?} is missing: {:?}",
                painted.texts
            );
        }
        assert!(
            !painted.containing("Amber local MySQL"),
            "{:?}",
            painted.texts
        );
        // A deleted profile leaves the message as it last was.
        root.prefs.saved_connections.remove_profile(id).unwrap();
        root.profiles_changed();
        assert!(root.sync_window_profile(&mut harness.app));
        assert!(harness.frame(vec![]).has("Can't reach Amber staging"));
    }

    #[test]
    fn a_workspace_with_its_own_manager_follows_a_rename_of_its_failed_connection() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        let id = save_profile(&mut app, "Amber local MySQL");
        let failed = saved_identity(&app, id);
        refuse(&mut app, failed);
        assert!(app.connection_unreachable());
        rename_profile(&mut app, id, "Amber staging", "staging");
        assert!(app.pending.is_none());
        assert_eq!(app.connection_bar_name(), "Amber staging");
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        assert!(
            painted.has("Can't reach Amber staging") && painted.has("STAGING"),
            "{:?}",
            painted.texts
        );
    }

    #[test]
    fn refused_connection_shows_one_message_in_place_of_the_toast() {
        let ctx = egui::Context::default();
        let app = refused(&ctx);
        assert!(app.connection_unreachable() && app.pending.is_none());
        // The failed profile stays known, so the manager can be opened on it.
        assert!(app.active_profile_id().is_none());
        assert_eq!(
            app.workspace_profile_id(),
            Some(crate::connection_profiles::ProfileId(7))
        );
        assert_eq!(app.status, "Not connected");
        assert_eq!(app.error.as_deref(), Some(REFUSED));
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        for text in [
            "Can't reach Amber local MySQL",
            "Try again",
            "Edit connection…",
            "What the driver said",
            REFUSED,
            // The bar goes neutral and names the state.
            "Amber local MySQL",
            "Not connected",
        ] {
            assert!(
                painted.has(text),
                "{text:?} is missing: {:?}",
                painted.texts
            );
        }
        assert!(painted.containing("127.0.0.1:3406 could not be established"));
        assert!(painted.containing("its stack isn't running"));
        for text in ["Unable to complete action", "Close", "Items", "Databases"] {
            assert!(!painted.has(text), "{text:?} must not be painted");
        }
        let neutral = harness.ctx.style().visuals.widgets.inactive.weak_bg_fill;
        assert_eq!(painted.connection_bar().1, neutral);
        assert_ne!(neutral, Color32::from_rgb(40, 110, 80));
        // The card's heading is a section label, at the size shared with the lists.
        let heading = painted
            .texts
            .iter()
            .find(|(text, _)| text == "What the driver said")
            .unwrap()
            .1;
        let line = harness.ctx.fonts_mut(|fonts| {
            fonts.row_height(&egui::FontId::proportional(
                crate::controls::SECTION_LABEL_SIZE,
            ))
        });
        assert!((heading.height() - line).abs() < 0.5, "{heading:?}");

        // The toolbar offers no query button, and the workspace none either.
        assert!(!painted.has("New query"));

        harness.click(
            painted.center("Edit connection…"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.take_connection_edit_request());
        assert!(harness.app.take_manager_request());
        // The name is a label here too.
        harness.click(
            painted.center("Amber local MySQL"),
            egui::PointerButton::Primary,
        );
        assert!(!harness.app.take_manager_request());
        assert!(!harness.app.take_connection_edit_request());
    }

    #[test]
    fn the_driver_message_copies_with_a_confirmation_that_resets_and_settles() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(refused(&ctx), ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let idle = std::time::Duration::from_secs(60);
        let before = harness.frame(vec![]);
        assert!(before.has("Copy") && !before.has("Copied"));
        assert!(before.repaint > idle, "{:?}", before.repaint);
        let copy = before.center("Copy");

        // The click is confirmed in the button itself, which keeps its place.
        harness.frame(vec![egui::Event::PointerMoved(copy)]);
        let press = |pressed| egui::Event::PointerButton {
            pos: copy,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        harness.frame(vec![press(true)]);
        let clicked = harness.frame(vec![press(false)]);
        assert_eq!(clicked.copied, [REFUSED]);
        assert!(clicked.has("Copied") && !clicked.has("Copy"));
        assert!((clicked.center("Copied").x - copy.x).abs() < 6.0);
        // With the pointer away and nothing else going on, the only wake-up
        // asked for is the one that ends the confirmation.
        harness.frame(vec![egui::Event::PointerMoved(egui::pos2(300.0, 700.0))]);
        // egui redraws once more by itself after the pointer leaves a widget.
        harness.frame(vec![]);
        let waiting = harness.frame(vec![]);
        assert!(waiting.has("Copied") && waiting.copied.is_empty());
        assert!(
            waiting.repaint > std::time::Duration::from_millis(900)
                && waiting.repaint <= std::time::Duration::from_millis(1500),
            "{:?}",
            waiting.repaint
        );

        for _ in 0..20 {
            harness.frame(vec![]);
        }
        let after = harness.frame(vec![]);
        assert!(after.has("Copy") && !after.has("Copied"));
        assert!(after.repaint > idle, "{:?}", after.repaint);
    }

    #[test]
    fn a_long_driver_message_is_shown_in_part_and_copied_whole() {
        let ctx = egui::Context::default();
        let mut app = refused(&ctx);
        let long = "é".repeat(DRIVER_TEXT_SHOWN + 500);
        app.error = Some(long.clone());
        app.connect_failure.as_mut().unwrap().error = long.clone();
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        let shown = painted
            .texts
            .iter()
            .map(|(text, _)| text)
            .find(|text| text.starts_with('é'))
            .expect("the driver's message");
        assert_eq!(shown.chars().count(), DRIVER_TEXT_SHOWN);
        assert!(painted.containing("Copy takes all of it"));
        assert!(!painted.has("Unable to complete action"));
        let copy = painted.center("Copy");
        harness.frame(vec![egui::Event::PointerMoved(copy)]);
        let press = |pressed| egui::Event::PointerButton {
            pos: copy,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        harness.frame(vec![press(true)]);
        assert_eq!(harness.frame(vec![press(false)]).copied, [long]);
    }

    #[test]
    fn failure_actions_use_the_grid_footer_button_size() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(refused(&ctx), ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        for label in ["Try again", "Edit connection…"] {
            let center = painted.center(label);
            assert!(
                painted.rects.iter().any(|(rect, _)| rect.contains(center)
                    && (rect.height() - 28.0).abs() < 0.1
                    && rect.width() < 200.0),
                "{label}: {:?}",
                painted.rects
            );
        }
    }

    #[test]
    fn the_staged_changes_list_lays_out_only_the_rows_in_view() {
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| app.workspace(ctx));
        harness.app.changes.push(staged_change());
        let preview = harness.frame(vec![]).center("Preview");
        let painted = harness.click(preview, egui::PointerButton::Secondary);
        assert!(painted.has("1 pending change"), "{:?}", painted.texts);
        harness.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);

        for index in 0..499 {
            harness.app.changes.push(Change::DropColumn {
                table: "listings".into(),
                column: format!("column_{index:03}"),
            });
        }
        harness.click(preview, egui::PointerButton::Secondary);
        // The list opens at the bottom of the window and still takes its height.
        let painted = harness.frame(vec![]);
        assert!(painted.has("500 pending changes"), "{:?}", painted.texts);
        let rows = painted
            .texts
            .iter()
            .filter(|(text, _)| text.starts_with("Drop listings."))
            .count();
        assert!((8..=16).contains(&rows), "{rows} rows laid out");
    }

    #[test]
    fn errors_on_a_live_connection_keep_the_toast_and_status() {
        let ctx = egui::Context::default();
        let mut app = Rustable::with_preferences(&ctx, Preferences::default());
        settle(&mut app);
        assert!(app.error.is_none() && !app.connection_unreachable());
        app.connections = false;

        // Replacing a live connection fails: the old session is still there.
        let absent = std::env::temp_dir()
            .join(format!("rustable-absent-{}", std::process::id()))
            .join("missing.db");
        app.dispatch(
            Command::Open(Some(absent.clone())),
            Pending::Connect(Some(absent)),
        );
        settle(&mut app);
        assert!(app.error.is_some());
        assert_eq!(app.status, "Operation failed");
        assert!(!app.connection_unreachable());

        // So does any other failed operation.
        let (sender, receiver) = mpsc::channel();
        app.worker.rx = receiver;
        app.pending = Some(Pending::Table);
        sender.send(Err("no such table: listings".into())).unwrap();
        app.poll();
        assert_eq!(app.status, "Operation failed");
        assert!(!app.connection_unreachable());

        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        assert!(painted.has("Unable to complete action"));
        assert!(painted.has("no such table: listings"));
        assert!(!painted.containing("Can't reach") && !painted.has("Not connected"));
    }

    #[test]
    fn try_again_sends_the_same_connect_and_recovers_once_it_succeeds() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing").join("shop.db");
        let ctx = egui::Context::default();
        let mut app = Rustable::with_initial_connection(
            &ctx,
            Preferences::default(),
            Command::Open(Some(path.clone())),
            None,
        );
        app.child_window = true;
        settle(&mut app);
        assert!(app.connection_unreachable());
        assert_eq!(app.status, "Not connected");

        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        assert!(painted.has("Can't open shop.db"), "{:?}", painted.texts);
        assert!(painted.containing("could not be opened"));
        assert!(!painted.has("Unable to complete action"));

        // Still unreachable: the retry fails the same way and says so again.
        harness.click(painted.center("Try again"), egui::PointerButton::Primary);
        settle(&mut harness.app);
        assert!(harness.app.connection_unreachable());
        let painted = harness.frame(vec![]);
        assert!(painted.has("Can't open shop.db"));

        // Once the database is there, the same connect opens the workspace.
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE listings(id INTEGER PRIMARY KEY)")
            .unwrap();
        let connecting = harness.click(painted.center("Try again"), egui::PointerButton::Primary);
        // The message stays while the retry runs, with nothing to press twice.
        assert!(harness.app.pending.is_some() && harness.app.connection_unreachable());
        assert!(connecting.has("Connecting…") && !connecting.has("Try again"));
        assert!(connecting.has("Can't open shop.db"));
        settle(&mut harness.app);
        assert!(harness.app.error.is_none(), "{:?}", harness.app.error);
        assert_eq!(harness.app.engine, "SQLite");
        assert!(harness.app.connect_attempt.is_none());
        let painted = harness.frame(vec![]);
        assert!(!painted.containing("Can't open") && painted.has("Items"));
        // It opens as any connection does: on a SQL editor, its table listed.
        let app = &harness.app;
        assert!(app.view == View::Query && app.tabs[app.tab].open);
        assert!(app.table_tabs.is_empty() && app.status == "Connected");
        assert!(painted.has("listings") && painted.has("SQL Query 1"));
    }

    /// A workspace on a SQLite file made by `schema`, connected and at rest.
    fn opened(schema: &str, prepare: impl FnOnce(&mut Rustable)) -> (tempfile::TempDir, Harness) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("acme.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(schema)
            .unwrap();
        let ctx = egui::Context::default();
        let mut app = Rustable::with_optional_connection(&ctx, Preferences::default(), None, None);
        app.child_window = true;
        prepare(&mut app);
        app.dispatch(Command::Open(Some(path)), Pending::Connect(None));
        settle(&mut app);
        assert!(app.error.is_none(), "{:?}", app.error);
        // Connecting was all that was asked of the database: no reply came
        // after it, so no table's rows were sent for.
        assert!(app.status == "Connected" && !app.table_loaded);
        let harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        (directory, harness)
    }

    fn open_editors(app: &Rustable) -> usize {
        app.tabs.iter().filter(|tab| tab.open).count()
    }

    fn typed(text: &str) -> Vec<egui::Event> {
        vec![egui::Event::Text(text.into())]
    }

    #[test]
    fn a_connection_with_nothing_to_show_starts_on_an_empty_editor_with_the_keyboard_in_it() {
        let (_directory, mut harness) = opened("", |_| {});
        let app = &harness.app;
        assert!(app.view == View::Query && app.table_tabs.is_empty());
        assert_eq!(open_editors(app), 1);
        assert!(app.tabs[app.tab].open && app.tabs[app.tab].sql.is_empty());
        let painted = harness.frame(vec![]);
        assert!(painted.has("SQL Query 1"), "{:?}", painted.texts);
        assert!(!painted.has("Your results will appear here"));
        // No click first: what is typed goes into the editor.
        assert!(harness.ctx.memory(|memory| memory.focused().is_some()));
        harness.frame(typed("select 1"));
        assert_eq!(harness.app.tabs[harness.app.tab].sql, "select 1");
    }

    #[test]
    fn the_editor_a_connection_starts_on_leaves_the_keyboard_to_the_hosts_switcher() {
        let (_directory, mut harness) = opened("", |_| {});
        // Connected while the host's switcher is open, with its search being typed in.
        let host_popup = egui::Id::new((harness.ctx.viewport_id(), "close-confirmation-open"));
        let ctx = harness.ctx.clone();
        let tab = harness.app.tab;
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        harness.app.tabs[tab].focus_editor = true;
        ctx.data_mut(|data| data.insert_temp(host_popup, true));
        assert!(crate::session_windows::close_confirmation_open(&ctx));
        harness.frame(vec![]);
        harness.frame(typed("acme"));
        assert!(ctx.memory(|memory| memory.focused().is_none()));
        assert!(harness.app.tabs[tab].sql.is_empty());
        // The switcher gone, the editor takes the keyboard as it would have.
        ctx.data_mut(|data| data.insert_temp(host_popup, false));
        harness.frame(vec![]);
        harness.frame(typed("select 1"));
        assert_eq!(harness.app.tabs[tab].sql, "select 1");
    }

    const TABLES: &str = "CREATE TABLE listings(id INTEGER PRIMARY KEY, title TEXT);
        INSERT INTO listings VALUES(1, 'Acme'), (2, 'Borealis');
        CREATE TABLE owners(id INTEGER PRIMARY KEY);";

    /// The sidebar's row for a table is filled: that table is the one open.
    fn highlighted(painted: &Painted, table: &str) -> bool {
        // The sidebar is at the window's left: its label is the leftmost.
        let label = painted
            .texts
            .iter()
            .filter(|(text, _)| text == table)
            .map(|(_, rect)| *rect)
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .unwrap_or_else(|| panic!("{table:?} is not listed: {:?}", painted.texts));
        painted.rects.iter().any(|(rect, _)| {
            (rect.height() - 22.0).abs() < 0.1
                && rect.contains(label.center())
                && rect.left() < label.left()
        })
    }

    #[test]
    fn a_connection_with_tables_opens_on_an_empty_editor_and_on_none_of_them() {
        let (_directory, mut harness) = opened(TABLES, |_| {});
        let app = &harness.app;
        assert!(app.view == View::Query && app.pending.is_none());
        assert!(app.table_tabs.is_empty() && app.browse.table.is_empty());
        assert!(app.table.rows.is_empty() && app.columns.is_empty());
        assert_eq!((app.tabs.len(), open_editors(app)), (1, 1));
        assert!(app.tabs[app.tab].sql.is_empty());
        let painted = harness.frame(vec![]);
        // Its tables are listed, none as the one open; the editor is what shows.
        for table in ["listings", "owners"] {
            assert_eq!(painted.count(table), 1, "{table}: {:?}", painted.texts);
            assert!(!highlighted(&painted, table), "{table}");
        }
        assert!(painted.has("SQL Query 1"), "{:?}", painted.texts);
        assert!(!painted.has("Your results will appear here") && !painted.has("Acme"));
        // No click first: what is typed goes into the editor.
        assert!(harness.ctx.memory(|memory| memory.focused().is_some()));
        harness.frame(typed("select 1"));
        assert_eq!(harness.app.tabs[harness.app.tab].sql, "select 1");
        assert!(harness.app.pending.is_none() && !harness.app.table_loaded);

        // A table is loaded when the user opens it, and then it is the one marked.
        harness.app.open_table("listings".into());
        assert!(matches!(harness.app.pending, Some(Pending::Table)));
        settle(&mut harness.app);
        harness.frame(vec![]);
        let painted = harness.frame(vec![]);
        assert!(harness.app.view == View::Data && harness.app.table.rows.len() == 2);
        assert!(highlighted(&painted, "listings") && !highlighted(&painted, "owners"));
        assert!(painted.has("Borealis"), "{:?}", painted.texts);
        // The editor it started on is still open, with what was typed.
        assert_eq!((harness.app.tabs.len(), open_editors(&harness.app)), (1, 1));
        assert_eq!(harness.app.tabs[0].sql, "select 1");
    }

    #[test]
    fn the_draft_kept_for_a_connection_is_shown_in_place_of_its_first_table() {
        let (_directory, mut harness) = opened(TABLES, |app| {
            let mut draft = QueryTab::new("select 7".into());
            draft.open = false;
            app.window_recovery.push(draft);
        });
        let app = &harness.app;
        assert!(app.view == View::Query && app.window_recovery.is_empty());
        assert!(app.table_tabs.is_empty() && app.browse.table.is_empty());
        assert_eq!((app.tabs.len(), open_editors(app)), (1, 1));
        assert_eq!(app.tabs[0].sql, "select 7");
        // Shown, with the keyboard in it, and not run.
        assert!(app.tabs[0].results.is_empty() && app.tabs[0].executed_sql.is_none());
        let painted = harness.frame(vec![]);
        assert!(!highlighted(&painted, "listings") && !highlighted(&painted, "owners"));
        assert!(harness.ctx.memory(|memory| memory.focused().is_some()));
    }

    /// A reply that a connection has opened, handed to the app where it reads
    /// the worker's replies. No server is used.
    fn connected(app: &mut Rustable, engine: &str, tables: &[&str]) {
        let (sender, receiver) = mpsc::channel();
        app.worker.rx = receiver;
        app.pending = Some(Pending::Connect(None));
        sender
            .send(Ok(Payload::Connected {
                context: None,
                capabilities: Default::default(),
                dialect: crate::sql::Dialect::for_engine(engine),
                engine: engine.into(),
                label: format!("Acme local {engine}"),
                database: Some("acme".into()),
                objects: tables.iter().map(|name| table(name)).collect(),
                schemas: Default::default(),
            }))
            .unwrap();
        app.poll();
    }

    #[test]
    fn no_engine_opens_a_table_or_asks_for_its_rows_when_it_connects() {
        let engines = [
            "PostgreSQL",
            "MySQL",
            "MariaDB",
            "SingleStore",
            "SQL Server",
            "DuckDB",
            "SQLite",
            "ClickHouse",
            "Snowflake",
        ];
        for engine in engines {
            let ctx = egui::Context::default();
            let mut app = workspace_app(&ctx);
            app.child_window = true;
            connected(&mut app, engine, &["listings", "owners", "parcels"]);
            assert_eq!(app.engine, engine);
            // Nothing was sent after the connect: a table's rows would be pending.
            assert!(app.pending.is_none(), "{engine}");
            assert!(app.status == "Connected" && !app.table_loaded, "{engine}");
            assert!(app.view == View::Query, "{engine}");
            assert!(
                app.table_tabs.is_empty() && app.browse.table.is_empty(),
                "{engine}"
            );
            assert_eq!((app.tabs.len(), open_editors(&app)), (1, 1), "{engine}");
            assert!(
                app.tabs[app.tab].sql.is_empty() && app.tabs[app.tab].focus_editor,
                "{engine}"
            );
            assert_eq!(app.objects.len(), 3, "{engine}");
        }
    }

    #[test]
    fn a_session_under_a_workspace_without_sql_editors_opens_its_first_table_as_before() {
        // The browser's Redis demo is the one workspace that has a SQL session
        // and no SQL editor to start on. Another without editors stands in.
        let ctx = egui::Context::default();
        let mut app = Rustable::specialized_preview(
            &ctx,
            "influx",
            crate::document_connection::Engine::MongoDb,
        );
        connected(&mut app, "SQLite", &["listings", "owners"]);
        assert!(app.view == View::Data && app.browse.table == "listings");
        assert!(matches!(app.pending, Some(Pending::Table)));
        assert_eq!(open_editors(&app), 0);
    }

    #[test]
    fn a_connection_that_asks_for_its_database_shows_no_table_under_the_picker() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.child_window = true;
        let blank = crate::connection::PostgresConfig {
            database: String::new(),
            ..Default::default()
        };
        app.navigator = navigator::Navigator::new(Some(&Command::OpenPostgres(blank)));
        // Connected to the server's own database, which has tables.
        connected(&mut app, "PostgreSQL", &["listings", "owners"]);
        assert!(app.navigator.open && app.navigator.temporary);
        assert!(app.pending.is_none() && app.view == View::Query);
        assert!(app.table_tabs.is_empty() && app.browse.table.is_empty());
        assert_eq!(open_editors(&app), 1);
        // The pick asks for a workspace in this one's place. That one opens
        // as every connection does, which the test above covers.
        app.open_database_workspace("atlas".into());
        assert_eq!(app.take_window_requests().len(), 1);
        assert!(app.replaced_on_database_pick() && app.pending.is_none());
    }

    #[test]
    fn a_connection_opened_again_in_a_workspace_keeps_the_editors_that_were_open() {
        // The workspace had a table and two editors open, the second on screen.
        let (directory, mut harness) = opened(TABLES, |_| {});
        harness.frame(typed("select 1"));
        harness.app.open_table("listings".into());
        settle(&mut harness.app);
        harness.app.new_tab();
        harness.frame(vec![]);
        harness.frame(typed("select 2"));
        let app = &harness.app;
        assert!(app.view == View::Query && app.tab == 1 && app.table_tabs.len() == 1);
        let ids: Vec<_> = app.tabs.iter().map(|tab| tab.id).collect();

        // The same file opened again in it, as File > Open does: a new session.
        let reopen = |app: &mut Rustable| {
            let path = directory.path().join("acme.db");
            app.dispatch(Command::Open(Some(path)), Pending::Connect(None));
            assert!(matches!(app.pending, Some(Pending::Connect(_))));
            settle(app);
            assert!(app.error.is_none(), "{:?}", app.error);
            assert!(app.status == "Connected" && !app.table_loaded);
        };
        reopen(&mut harness.app);
        // The editors are as they were, the one on screen still on screen with
        // the keyboard, and none was added. A table tab belongs to the session
        // it was loaded in, as before: it is not carried over, and no table is
        // opened in its place.
        let app = &harness.app;
        assert_eq!(app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), ids);
        assert_eq!(
            app.tabs
                .iter()
                .map(|tab| (tab.sql.as_str(), tab.open))
                .collect::<Vec<_>>(),
            [("select 1", true), ("select 2", true)]
        );
        assert!(app.view == View::Query && app.tab == 1);
        assert!(app.table_tabs.is_empty() && app.browse.table.is_empty());
        harness.frame(typed(" -- acme"));
        assert!(harness.app.tabs[1].sql.contains("-- acme"));

        // With a table on screen when it happens, the editor shown last comes
        // back in the table's place, with the keyboard.
        harness.app.open_table("owners".into());
        settle(&mut harness.app);
        harness.frame(vec![]);
        assert!(harness.app.view == View::Data && harness.app.active_table_tab.is_some());
        reopen(&mut harness.app);
        let app = &harness.app;
        assert!(app.view == View::Query && app.tab == 1 && app.table_tabs.is_empty());
        assert_eq!((app.tabs.len(), open_editors(app)), (2, 2));
        harness.frame(vec![]);
        let painted = harness.frame(typed(" local"));
        assert!(harness.app.tabs[1].sql.contains(" local"));
        assert_eq!(harness.app.tabs[0].sql, "select 1");
        assert!(!painted.has("Your results will appear here"));
    }

    #[test]
    fn editors_open_before_the_connection_opened_are_shown_and_none_is_added() {
        // The editor shown last, or the first one when none is recorded: the
        // slot a restored workspace starts on is not an open editor.
        for (showed_last, shows) in [(1, 1), (2, 2), (0, 1)] {
            let (_directory, mut harness) = opened("", |app| {
                app.tabs = vec![
                    QueryTab::dormant(),
                    QueryTab::new("select 42".into()),
                    QueryTab::new(String::new()),
                ];
                app.tabs[2].tab_pinned = true;
                app.tab = showed_last;
            });
            let app = &harness.app;
            assert!(app.view == View::Query && app.table_tabs.is_empty());
            assert_eq!(app.tab, shows, "shown last: {showed_last}");
            // As they were: the closed one closed, none added, nothing rewritten.
            assert_eq!((app.tabs.len(), open_editors(app)), (3, 2));
            assert!(!app.tabs[0].open && app.closed_tabs.is_empty());
            assert_eq!(app.tabs[1].sql, "select 42");
            assert!(app.tabs[2].sql.is_empty() && app.tabs[2].tab_pinned);
            let painted = harness.frame(vec![]);
            assert!(!painted.has("Your results will appear here"));
            harness.frame(typed(" -- acme"));
            assert!(harness.app.tabs[shows].sql.contains("-- acme"));
        }
    }

    fn table(name: &str) -> Object {
        Object {
            schema: None,
            display_name: None,
            foreign_keys: vec![],
            metadata_error: None,
            columns: vec![],
            name: name.into(),
            kind: "table".into(),
            ddl: String::new(),
        }
    }

    /// A MySQL workspace whose profile names no database, as the worker's
    /// replies leave it: connected with no tables, the database picker open.
    /// The replies are handed to the app where it reads them; no server is used.
    fn mysql_without_a_database(
        ctx: &egui::Context,
    ) -> (Rustable, mpsc::Sender<Result<Payload, String>>) {
        let mut app = workspace_app(ctx);
        app.child_window = true;
        let config = crate::connection::MysqlConfig {
            database: String::new(),
            ..Default::default()
        };
        app.navigator = navigator::Navigator::new(Some(&Command::OpenMysql(config)));
        let (sender, receiver) = mpsc::channel();
        app.worker.rx = receiver;
        app.pending = Some(Pending::Connect(None));
        sender
            .send(Ok(Payload::Connected {
                context: None,
                capabilities: Default::default(),
                dialect: crate::sql::Dialect::for_engine("MySQL"),
                engine: "MySQL".into(),
                label: "Acme local MySQL".into(),
                database: None,
                objects: vec![],
                schemas: db::SchemaCatalog {
                    names: vec!["acme".into(), "atlas".into()],
                    selected: None,
                },
            }))
            .unwrap();
        app.poll();
        assert!(app.navigator.open && app.navigator.temporary);
        (app, sender)
    }

    /// The reply to choosing a database on that connection: its tables.
    fn choose_database(app: &mut Rustable, sender: &mpsc::Sender<Result<Payload, String>>) {
        app.navigator.open = false;
        app.navigator.temporary = false;
        app.pending = Some(Pending::Export);
        sender
            .send(Ok(Payload::Schema {
                objects: (0..54)
                    .map(|index| table(&format!("table_{index:02}")))
                    .collect(),
                schemas: db::SchemaCatalog {
                    names: vec!["acme".into(), "atlas".into()],
                    selected: Some("acme".into()),
                },
            }))
            .unwrap();
        app.poll();
        assert!(app.pending.is_none() && app.objects.len() == 54);
        assert_eq!(app.connected_database.as_deref(), Some("acme"));
    }

    #[test]
    fn a_mysql_database_chosen_after_connecting_ends_on_the_editor_and_not_the_empty_state() {
        let ctx = egui::Context::default();
        let (mut app, sender) = mysql_without_a_database(&ctx);
        // The editor is there under the picker, which keeps the keyboard.
        assert!(app.view == View::Query && open_editors(&app) == 1);
        choose_database(&mut app, &sender);
        assert!(app.view == View::Query && app.table_tabs.is_empty());
        assert_eq!((app.tabs.len(), open_editors(&app)), (1, 1));

        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(vec![]);
        // Its tables are listed, none is open, and the editor is what shows.
        for text in ["table_00", "SQL Query 1", "acme"] {
            assert!(painted.has(text), "{text:?}: {:?}", painted.texts);
        }
        assert!(!painted.has("Your results will appear here"));
        harness.frame(typed("select 1"));
        assert_eq!(harness.app.tabs[harness.app.tab].sql, "select 1");
    }

    #[test]
    fn a_table_list_that_arrives_with_nothing_open_ends_on_the_editor() {
        let ctx = egui::Context::default();
        let (mut app, sender) = mysql_without_a_database(&ctx);
        // No editor open when the tables arrive: none was started, or it was closed.
        let tab = app.tab;
        app.close_tab(tab);
        assert!(app.view == View::Data && open_editors(&app) == 0);
        choose_database(&mut app, &sender);
        assert!(app.view == View::Query && app.table_tabs.is_empty());
        assert_eq!((app.tabs.len(), open_editors(&app)), (1, 1));
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let painted = harness.frame(typed("select 1"));
        assert!(painted.has("table_00") && !painted.has("Your results will appear here"));
        assert_eq!(harness.app.tabs[harness.app.tab].sql, "select 1");

        // The same list read again is not a database being opened: with the last
        // tab closed by hand, the empty state stays.
        let tab = harness.app.tab;
        harness.app.close_tab(tab);
        harness.app.pending = Some(Pending::Schema);
        sender
            .send(Ok(Payload::Schema {
                objects: vec![table("table_00")],
                schemas: db::SchemaCatalog {
                    names: vec!["acme".into(), "atlas".into()],
                    selected: Some("acme".into()),
                },
            }))
            .unwrap();
        harness.app.poll();
        assert!(harness.app.view == View::Data && open_editors(&harness.app) == 0);
        assert!(harness.frame(vec![]).has("Your results will appear here"));
    }

    #[test]
    fn the_draft_kept_for_a_connection_is_what_its_editor_starts_on() {
        let (_directory, mut harness) = opened("", |app| {
            let mut draft = QueryTab::new("select 7".into());
            draft.open = false;
            app.window_recovery.push(draft);
        });
        let app = &harness.app;
        assert!(app.view == View::Query && app.window_recovery.is_empty());
        assert_eq!((app.tabs.len(), open_editors(app)), (1, 1));
        assert_eq!(app.tabs[0].sql, "select 7");
        // Typing adds to the draft; it does not start a second editor over it.
        harness.frame(vec![]);
        assert!(harness.ctx.memory(|memory| memory.focused().is_some()));
    }

    #[test]
    fn closing_the_last_tab_shows_the_empty_state_with_a_new_query_button() {
        let (_directory, mut harness) = opened("", |_| {});
        harness.frame(typed("select 1"));
        let tab = harness.app.tab;
        harness.app.close_tab(tab);
        assert!(harness.app.view == View::Data && open_editors(&harness.app) == 0);

        // The editor does not come back by itself.
        harness.frame(vec![]);
        let painted = harness.frame(vec![]);
        assert!(harness.app.view == View::Data && open_editors(&harness.app) == 0);
        let lines = [
            "Your results will appear here",
            "Choose a table or run a SQL query.",
            "New query",
        ];
        for line in lines {
            assert_eq!(painted.count(line), 1, "{line:?}: {:?}", painted.texts);
        }
        // One centred column: the two lines, then the button, at the shared height.
        let [heading, hint, label] = lines.map(|line| painted.center(line));
        assert!(
            heading.y < hint.y && hint.y + 12.0 < label.y,
            "{:?}",
            painted.texts
        );
        let button = painted
            .rects
            .iter()
            .map(|(rect, _)| *rect)
            .find(|rect| rect.contains(label) && rect.height() < 40.0)
            .expect("the button's frame");
        assert!((button.height() - crate::controls::BUTTON_HEIGHT).abs() < 0.1);
        // A centred line is painted from its middle: that is where its text starts.
        let middle = painted
            .texts
            .iter()
            .find(|(text, _)| text == lines[1])
            .unwrap()
            .1
            .left();
        assert!(
            (button.center().x - middle).abs() < 1.0,
            "{button:?} {middle}"
        );
        assert!(button.top() > hint.y + 12.0, "{button:?} {hint:?}");

        // It opens a new, empty editor with the keyboard in it. The closed
        // draft is kept for the reopen shortcut.
        harness.click(label, egui::PointerButton::Primary);
        let app = &harness.app;
        assert!(app.view == View::Query && open_editors(app) == 1);
        assert!(app.tabs[app.tab].sql.is_empty());
        assert_eq!(app.closed_tabs.len(), 1);
        assert_eq!(app.closed_tabs[0].sql, "select 1");
        let painted = harness.frame(typed("select 2"));
        assert_eq!(harness.app.tabs[harness.app.tab].sql, "select 2");
        assert!(!painted.has("Your results will appear here") && !painted.has("New query"));
    }

    #[test]
    fn a_workspace_without_sql_editors_gets_no_editor_and_no_button() {
        let ctx = egui::Context::default();
        let app = Rustable::specialized_preview(
            &ctx,
            "influx",
            crate::document_connection::Engine::MongoDb,
        );
        assert!(!app.has_query_tabs());
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.empty_state_new_query(ui));
        });
        harness.app.start_on_editor();
        assert!(harness.app.view == View::Data && open_editors(&harness.app) == 0);
        let painted = harness.frame(vec![]);
        assert!(!painted.has("New query"), "{:?}", painted.texts);

        // The same call in a SQL workspace draws it, and not once a table shows.
        let ctx = egui::Context::default();
        let mut harness = Harness::new(workspace_app(&ctx), ctx, |app, ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.empty_state_new_query(ui));
        });
        assert!(harness.frame(vec![]).has("New query"));
        harness.app.browse.table = "listings".into();
        assert!(!harness.frame(vec![]).has("New query"));
    }

    /// A stand-in for the strip of open connections, which the bar starts beside.
    const STRIP: f32 = 68.0;

    /// A workspace as the window's host draws it where the app draws the
    /// window's title bar.
    fn title_bar(app: Rustable, ctx: egui::Context, width: f32) -> Harness {
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            crate::title_bar::set(ctx, true, true);
            egui::SidePanel::left("test-strip")
                .exact_width(STRIP)
                .resizable(false)
                .frame(egui::Frame::NONE)
                .show(ctx, |_| {});
            app.begin_workspace_frame(ctx);
            app.render_workspace_frame(ctx);
        });
        harness.size = egui::vec2(width, 640.0);
        harness.frame(vec![]);
        harness
    }

    fn acme(ctx: &egui::Context, name: &str) -> Rustable {
        let mut app = workspace_app(ctx);
        app.child_window = true;
        app.engine = "MySQL".into();
        app.active_profile = Some(identity(name));
        app.connected_database = Some("acme".into());
        app.last_operation_ms = Some(1.2);
        app
    }

    fn bar(harness: &Harness) -> egui::Rect {
        crate::title_bar::bar_rect(&harness.ctx).expect("the title bar is drawn")
    }

    /// The icons drawn in the bar, left to right.
    fn bar_icons(painted: &Painted, bar: egui::Rect) -> Vec<egui::Rect> {
        let mut icons: Vec<_> = painted
            .images
            .iter()
            .copied()
            .filter(|icon| bar.contains(icon.center()))
            .collect();
        icons.sort_by(|a, b| a.left().total_cmp(&b.left()));
        icons
    }

    /// The connection bar as the title bar draws it: a pill in the connection's colour.
    fn pill(painted: &Painted) -> egui::Rect {
        painted
            .rects
            .iter()
            .find(|(rect, fill)| {
                (rect.height() - crate::title_bar::PILL_HEIGHT).abs() < 0.1
                    && *fill == Color32::from_rgb(40, 110, 80)
            })
            .unwrap_or_else(|| panic!("no pill: {:?}", painted.rects))
            .0
    }

    /// The bar between Safe mode and Refresh, which start it, and the pill.
    fn lead_stretch(bar: egui::Rect, pill: egui::Rect) -> egui::Rangef {
        egui::Rangef::new(
            bar.left() + 8.0 + 2.0 * crate::title_bar::ITEM.x,
            pill.left(),
        )
    }

    /// The window buttons end the bar, each drawn where it answers.
    fn assert_window_buttons(painted: &Painted, bar: egui::Rect, context: &str) {
        let icons = bar_icons(painted, bar);
        assert!(icons.len() >= 3, "{context}: {icons:?}");
        let areas = crate::title_bar::window_buttons_at(bar);
        for (icon, area) in icons[icons.len() - 3..].iter().zip(areas) {
            assert!(
                icon.center().distance(area.center()) < 0.6,
                "{context}: {icon:?} {area:?}"
            );
        }
        assert!(
            (bar.right() - areas[2].right() - 5.0).abs() < 0.1,
            "{context}"
        );
    }

    #[test]
    fn the_title_bar_holds_the_toolbar_around_a_centred_pill_at_every_width() {
        for width in [960.0, 1280.0, 1920.0, 2560.0] {
            let ctx = egui::Context::default();
            let mut harness = title_bar(acme(&ctx, "Acme local MySQL"), ctx, width);
            let painted = harness.frame(vec![]);
            let bar = bar(&harness);
            // One bar, as high as a title bar, from the strip to the window's edge.
            assert_eq!(
                bar,
                egui::Rect::from_min_max(
                    egui::pos2(STRIP, 0.0),
                    egui::pos2(width, crate::title_bar::HEIGHT)
                ),
                "width {width}"
            );
            assert!(
                painted.toolbar_groups().is_empty(),
                "no toolbar row under it"
            );
            // The pill: about 38% of the bar and at most 600, at the bar's centre,
            // and everything it says is said in full.
            let pill = pill(&painted);
            let target = (bar.width() * 0.38).min(600.0);
            assert!(
                (pill.width() - target).abs() < 0.6,
                "width {width}: {pill:?}"
            );
            assert!(
                (pill.center().x - bar.center().x).abs() < 1.0,
                "width {width}: {pill:?} in {bar:?}"
            );
            assert!(
                (pill.center().y - bar.center().y).abs() < 0.6,
                "width {width}"
            );
            for text in ["LOCAL", "Acme local MySQL", "acme", "1.2 ms"] {
                assert!(
                    painted.has(text),
                    "width {width}: {text} in {:?}",
                    painted.texts
                );
                assert!(pill.contains(painted.center(text)), "width {width}: {text}");
            }
            // Safe mode and Refresh at the bar's far left, after its padding;
            // the database button's two icons in the pill; the pane toggles
            // and Settings after it; then the window buttons.
            let icons = bar_icons(&painted, bar);
            assert_eq!(icons.len(), 10, "width {width}: {icons:?}");
            let item = crate::title_bar::ITEM;
            for (index, icon) in icons[..2].iter().enumerate() {
                let center = bar.left() + 8.0 + item.x * (0.5 + index as f32);
                assert!(
                    (icon.center().x - center).abs() < 0.6,
                    "width {width}: {icon:?}"
                );
            }
            // Nothing is drawn between Refresh and the pill.
            let stretch = lead_stretch(bar, pill);
            assert!(stretch.span() >= 8.0, "width {width}: {stretch:?}");
            let between = |rect: &egui::Rect| {
                bar.contains(rect.center()) && stretch.contains(rect.center().x)
            };
            assert!(
                !painted.images.iter().any(between)
                    && !painted.texts.iter().any(|(_, rect)| between(rect)),
                "width {width}: {:?} {:?}",
                painted.images,
                painted.texts
            );
            assert!(icons[2..4].iter().all(|icon| pill.contains_rect(*icon)));
            let buttons = crate::title_bar::window_buttons_at(bar);
            for (index, icon) in icons[4..7].iter().enumerate() {
                let center = buttons[0].left() - 16.0 - item.x * (2.5 - index as f32);
                assert!(
                    (icon.center().x - center).abs() < 0.6,
                    "width {width}: {icon:?}"
                );
                assert!(icon.left() > pill.right(), "width {width}");
            }
            assert_window_buttons(&painted, bar, &format!("width {width}"));
        }
    }

    #[test]
    fn the_title_bar_gives_up_the_timing_first_and_then_cuts_the_name() {
        let name =
            "Borealis analytics warehouse read replica for reporting and audits, local MySQL";
        let ctx = egui::Context::default();
        let mut harness = title_bar(acme(&ctx, name), ctx, 1600.0);
        // Centred with everything; slid left with everything; without the
        // timing; and with the name cut. Each is met, in that order, as the
        // window narrows, and none comes back.
        let mut stages = Vec::new();
        // A cut name is drawn narrower, an ellipsis in place of its end.
        let name_width = |painted: &Painted| {
            let (_, rect) = painted.texts.iter().find(|(text, _)| text == name).unwrap();
            rect.width()
        };
        let uncut = name_width(&harness.frame(vec![]));
        let mut width = 1600.0;
        while width >= 800.0 {
            harness.size.x = width;
            harness.frame(vec![]);
            let painted = harness.frame(vec![]);
            let bar = bar(&harness);
            let pill = pill(&painted);
            let whole = (name_width(&painted) - uncut).abs() < 0.5;
            let timing = painted.has("1.2 ms");
            let centred = (pill.center().x - bar.center().x).abs() < 1.0;
            let stage = match (centred, timing, whole) {
                (true, true, true) => 0,
                (false, true, true) => 1,
                (false, false, true) => 2,
                (false, false, false) => 3,
                other => panic!("width {width}: {other:?}"),
            };
            if stages.last() != Some(&stage) {
                stages.push(stage);
            }
            // Whatever gives way, the database button and every icon stay whole,
            // and the pill stays between the icons on its two sides.
            assert!(painted.has("acme") && painted.has("LOCAL"), "width {width}");
            let icons = bar_icons(&painted, bar);
            assert_eq!(icons.len(), 10, "width {width}: {icons:?}");
            assert!(
                icons[1].right() < pill.left() && pill.right() < icons[4].left(),
                "width {width}"
            );
            // Safe mode and Refresh keep their place at the bar's far left, and
            // the pill stops short of them however far it slides.
            let item = crate::title_bar::ITEM;
            for (index, icon) in icons[..2].iter().enumerate() {
                let center = bar.left() + 8.0 + item.x * (0.5 + index as f32);
                assert!(
                    (icon.center().x - center).abs() < 0.6,
                    "width {width}: {icon:?}"
                );
            }
            assert!(
                lead_stretch(bar, pill).span() >= 8.0 - 0.1,
                "width {width}: {pill:?}"
            );
            assert_window_buttons(&painted, bar, &format!("width {width}"));
            width -= 20.0;
        }
        assert_eq!(stages, [0, 1, 2, 3]);
        // At the smallest window the app allows, the name is what is cut.
        harness.size.x = 960.0;
        harness.frame(vec![]);
        let painted = harness.frame(vec![]);
        assert!(!painted.has("1.2 ms"));
        assert!(
            name_width(&painted) < uncut - 1.0,
            "{} of {uncut}",
            name_width(&painted)
        );
    }

    #[test]
    fn the_bar_between_refresh_and_the_pill_moves_the_window() {
        let ctx = egui::Context::default();
        let mut harness = title_bar(acme(&ctx, "Acme local MySQL"), ctx, 1280.0);
        let painted = harness.frame(vec![]);
        let bar = bar(&harness);
        let stretch = lead_stretch(bar, pill(&painted));
        assert!(stretch.span() > 100.0, "{stretch:?}");
        // The frames of a press at a point and a move away with the button
        // held, as the window's host runs them, and the commands they sent.
        let mut drag = |from: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let moved = |step: f32| egui::Event::PointerMoved(from + egui::vec2(12.0 * step, 4.0));
            let mut commands = Vec::new();
            let steps = [moved(0.0), button(true), moved(1.0), moved(2.0), moved(3.0)];
            for event in steps.into_iter().chain([button(false)]) {
                harness.time += 0.05;
                let mut raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, harness.size)),
                    time: Some(harness.time),
                    events: vec![event],
                    ..Default::default()
                };
                crate::title_bar::release_pointer(&harness.ctx, &mut raw);
                let (app, render) = (&mut harness.app, harness.render);
                let output = harness.ctx.run(raw, |ctx| render(app, ctx));
                commands.extend(
                    output.viewport_output[&egui::ViewportId::ROOT]
                        .commands
                        .iter()
                        .cloned(),
                );
            }
            commands
        };
        for x in [stretch.min + 4.0, stretch.center(), stretch.max - 4.0] {
            assert_eq!(
                drag(egui::pos2(x, bar.center().y)),
                [egui::ViewportCommand::StartDrag],
                "at {x} of {stretch:?}"
            );
        }
        // A press on Refresh or on the pill is its own.
        let refresh = bar.left() + 8.0 + 1.5 * crate::title_bar::ITEM.x;
        for x in [refresh, stretch.max + 4.0] {
            assert_eq!(drag(egui::pos2(x, bar.center().y)), [], "at {x}");
        }
    }

    #[test]
    fn the_title_bar_s_items_do_what_the_toolbar_s_did() {
        let ctx = egui::Context::default();
        let mut harness = title_bar(acme(&ctx, "Acme local MySQL"), ctx, 1280.0);
        let painted = harness.frame(vec![]);
        let bar = bar(&harness);
        let icons = bar_icons(&painted, bar);
        // The pane toggles.
        let (activity, inspector) = (harness.app.prefs.activity_visible, harness.app.inspector);
        harness.click(icons[4].center(), egui::PointerButton::Primary);
        assert_eq!(harness.app.prefs.activity_visible, !activity);
        assert!(harness.app.shared_preferences_dirty);
        harness.click(icons[5].center(), egui::PointerButton::Primary);
        assert_eq!(harness.app.inspector, !inspector);
        // The database button in the pill.
        harness.click(painted.center("acme"), egui::PointerButton::Primary);
        assert!(harness.app.navigator.open);
        harness.app.navigator.open = false;
        harness.frame(vec![]);
        // Settings, with the way back to the system's title bar under it.
        let open = harness.click(icons[6].center(), egui::PointerButton::Primary);
        for item in ["Find anything", "Settings…", "Use the system title bar"] {
            assert!(open.has(item), "{item}: {:?}", open.texts);
        }
        // One of the menu's items, from their left edge.
        let left = |text: &str| {
            let (_, rect) = open
                .texts
                .iter()
                .find(|(painted, _)| painted == text)
                .unwrap();
            rect.left()
        };
        assert_eq!(left("Use the system title bar"), left("Settings…"));
        harness.app.shared_preferences_dirty = false;
        harness.click(
            open.center("Use the system title bar"),
            egui::PointerButton::Primary,
        );
        assert!(harness.app.prefs.system_title_bar && harness.app.shared_preferences_dirty);
        // The pill keeps its menu.
        harness.frame(vec![]);
        let name = painted.center("Acme local MySQL");
        let menu = harness.click(name, egui::PointerButton::Secondary);
        assert!(menu.has("Edit connection appearance…"), "{:?}", menu.texts);
    }

    #[test]
    fn a_connection_that_failed_or_is_still_opening_has_the_bar_and_its_window_buttons() {
        // "Can't reach": the bar says so, Settings still opens, the rest is off.
        let ctx = egui::Context::default();
        let mut harness = title_bar(refused(&ctx), ctx, 1280.0);
        let painted = harness.frame(vec![]);
        assert!(painted.has("Can't reach Amber local MySQL"));
        let bar = bar(&harness);
        assert!(painted.has("Not connected") && painted.has("Amber local MySQL"));
        let icons = bar_icons(&painted, bar);
        assert_eq!(icons.len(), 8, "{icons:?}");
        // Safe mode and Refresh are where they are with a connection, switched off.
        for (index, icon) in icons[..2].iter().enumerate() {
            let center = bar.left() + 8.0 + crate::title_bar::ITEM.x * (0.5 + index as f32);
            assert!((icon.center().x - center).abs() < 0.6, "{icon:?}");
        }
        assert_window_buttons(&painted, bar, "failed");
        let inspector = harness.app.inspector;
        harness.click(icons[3].center(), egui::PointerButton::Primary);
        assert_eq!(harness.app.inspector, inspector);
        let open = harness.click(icons[4].center(), egui::PointerButton::Primary);
        assert!(open.has("Settings…"), "{:?}", open.texts);

        // Still opening: the pill carries the connection's name while it waits.
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.child_window = true;
        app.pending = Some(Pending::ConnectProfile {
            recent: None,
            identity: identity("Atlas local MySQL"),
        });
        let mut harness = title_bar(app, ctx, 1280.0);
        let painted = harness.frame(vec![]);
        assert!(painted.has("Atlas local MySQL"), "{:?}", painted.texts);
        assert_window_buttons(&painted, bar, "opening");
    }

    #[test]
    fn a_specialized_browser_keeps_its_toolbar_under_a_bar_that_names_its_connection() {
        for scene in ["cassandra", "influx", "dynamo", "document"] {
            let ctx = egui::Context::default();
            let mut app = Rustable::specialized_preview(
                &ctx,
                scene,
                crate::document_connection::Engine::MongoDb,
            );
            app.active_profile = Some(identity("Cobalt local store"));
            let mut harness = title_bar(app, ctx, 1280.0);
            let painted = harness.frame(vec![]);
            let bar = bar(&harness);
            let pill = pill(&painted);
            assert!(
                (pill.center().x - bar.center().x).abs() < 1.0,
                "{scene}: {pill:?}"
            );
            let name = painted
                .texts
                .iter()
                .find(|(text, rect)| text == "Cobalt local store" && pill.contains(rect.center()));
            assert!(name.is_some(), "{scene}: {:?}", painted.texts);
            // Settings, then the window buttons: nothing else is in the bar.
            let icons = bar_icons(&painted, bar);
            assert_eq!(icons.len(), 4, "{scene}: {icons:?}");
            assert_window_buttons(&painted, bar, scene);
            // Its own toolbar starts under the bar, as it started under the
            // system's title bar.
            assert!(
                painted
                    .texts
                    .iter()
                    .any(|(_, rect)| rect.top() >= bar.bottom()),
                "{scene}"
            );
            let open = harness.click(icons[0].center(), egui::PointerButton::Primary);
            assert!(open.has("Settings…") && open.has("Use the system title bar"));
            assert!(!open.has("Find anything"), "{scene}: {:?}", open.texts);
        }
    }

    #[test]
    fn a_window_too_narrow_for_the_pill_names_the_connection_over_the_toolbar_row() {
        let ctx = egui::Context::default();
        let mut harness = title_bar(acme(&ctx, "Acme local MySQL"), ctx, 640.0);
        let painted = harness.frame(vec![]);
        let bar = bar(&harness);
        let name = painted
            .texts
            .iter()
            .find(|(text, _)| text == "Acme local MySQL")
            .expect("the bar names the connection")
            .1;
        assert!(bar.contains_rect(name), "{name:?}");
        assert_window_buttons(&painted, bar, "narrow");
        // The narrow toolbar row is under it, whole.
        for text in ["Items", "SQL", "Inspector", "More"] {
            assert!(painted.center(text).y > bar.bottom(), "{text}");
        }
        let open = harness.click(painted.center("More"), egui::PointerButton::Primary);
        assert!(open.has("Use the system title bar"), "{:?}", open.texts);
    }

    #[test]
    fn without_a_title_bar_of_the_app_s_the_toolbar_is_the_row_it_was() {
        // The same workspace, asked both ways by the one function that decides.
        let frame = |own: Option<bool>| {
            let ctx = egui::Context::default();
            let app = acme(&ctx, "Acme local MySQL");
            let mut harness = match own {
                Some(true) => title_bar(app, ctx, 1280.0),
                Some(false) => {
                    let mut harness = Harness::new(app, ctx, |app, ctx| {
                        crate::title_bar::set(ctx, false, true);
                        app.begin_workspace_frame(ctx);
                        app.render_workspace_frame(ctx);
                    });
                    harness.frame(vec![]);
                    harness
                }
                // A workspace no host has spoken for.
                None => {
                    let mut harness = Harness::new(app, ctx, |app, ctx| {
                        app.begin_workspace_frame(ctx);
                        app.render_workspace_frame(ctx);
                    });
                    harness.frame(vec![]);
                    harness
                }
            };
            let painted = harness.frame(vec![]);
            (painted, crate::title_bar::bar_rect(&harness.ctx))
        };
        let (unhosted, no_bar) = frame(None);
        assert_eq!(no_bar, None);
        let (system, no_bar) = frame(Some(false));
        assert_eq!(no_bar, None);
        // The toolbar row: the connection bar and three groups, 44 points high,
        // and no window button anywhere.
        for painted in [&unhosted, &system] {
            assert_eq!(painted.toolbar_groups().len(), 4);
            toolbar_is_packed(painted, SIZE.x);
            let (bar, fill) = painted.connection_bar();
            assert_eq!(fill, Color32::from_rgb(40, 110, 80));
            assert!((bar.height() - crate::icons::TOOLBAR_GROUP_HEIGHT).abs() < 0.1);
            assert!(bar.left() < 20.0 && bar.width() > 900.0, "{bar:?}");
            let icons = painted
                .images
                .iter()
                .filter(|icon| icon.center().y < 44.0)
                .count();
            assert_eq!(icons, 7, "{:?}", painted.images);
        }
        // Drawn alike down to the last shape.
        assert_eq!(unhosted.texts, system.texts);
        assert_eq!(unhosted.rects, system.rects);
        assert_eq!(unhosted.images, system.images);
        // And the app's own bar is another layout altogether.
        let (own, bar) = frame(Some(true));
        assert!(bar.is_some() && own.toolbar_groups().is_empty());
    }

    #[test]
    fn the_choice_of_title_bar_is_saved_and_settings_from_before_it_still_load() {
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
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        // The app's own bar is what a new installation gets.
        assert!(!app.system_title_bar());
        let mut storage = Storage::default();
        eframe::App::save(&mut app, &mut storage);
        let saved: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert!(!saved.system_title_bar);

        app.prefs.system_title_bar = true;
        eframe::App::save(&mut app, &mut storage);
        let saved: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert!(saved.system_title_bar);
        let mut root = Rustable::with_optional_connection(&ctx, saved, None, None);
        assert!(root.system_title_bar());
        // Every connection the window opens follows the root, and a choice
        // made in one of them reaches the root and the others.
        let request = || crate::session_windows::WindowRequest {
            recover_sql: false,
            identity: None,
            title: "Demo".into(),
            connection: crate::session_windows::WindowConnection::Demo,
        };
        let mut first = root.new_window(&ctx, request());
        let mut second = root.new_window(&ctx, request());
        assert!(first.prefs.system_title_bar && second.prefs.system_title_bar);
        first.prefs.system_title_bar = false;
        first.shared_preferences_dirty = true;
        assert!(root.merge_window_preferences(&mut first));
        assert!(!root.system_title_bar());
        root.sync_window_preferences(&mut second);
        assert!(!second.prefs.system_title_bar);

        // Settings written before the preference existed: they load, and with
        // the app's own bar.
        let written = storage.0["workspace"].clone();
        let before = written.replace("system_title_bar:true,", "");
        let before = before.replace(",system_title_bar:true", "");
        assert!(written.contains("system_title_bar") && !before.contains("system_title_bar"));
        storage.0.insert("workspace".into(), before);
        let loaded: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert!(!loaded.system_title_bar);
    }

    /// The toolbar drawn as the window's title bar. Not part of the scripted
    /// suite, whose base revision has no title bar to compare with.
    #[test]
    #[ignore = "manual title bar CPU benchmark"]
    fn title_bar_toolbar_frame_benchmark() {
        for width in [960.0, 1280.0, 2560.0] {
            for busy in [false, true] {
                let ctx = egui::Context::default();
                let mut app = acme(&ctx, "Acme local MySQL");
                app.view = View::Query;
                if busy {
                    app.pending = Some(Pending::Query(0));
                }
                let mut samples = Vec::new();
                for frame in 0..180 {
                    // Frame 100 follows a 30 second pause: the first frame after idle.
                    let time = frame as f64 / 60.0 + if frame >= 100 { 30.0 } else { 0.0 };
                    app.started = Instant::now() - std::time::Duration::from_secs_f64(time);
                    let pos =
                        egui::pos2(100.0 + (frame % 60) as f32 * (width - 200.0) / 60.0, 20.0);
                    let start = Instant::now();
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width, 760.0),
                            )),
                            time: Some(time),
                            events: vec![egui::Event::PointerMoved(pos)],
                            ..Default::default()
                        },
                        |ctx| {
                            crate::title_bar::set(ctx, true, true);
                            app.toolbar(ctx);
                            crate::title_bar::window_frame(ctx);
                        },
                    );
                    let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                    if frame >= 20 {
                        samples.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                }
                samples.sort_by(f64::total_cmp);
                crate::ui_benchmark::report(&format!("titlebar/toolbar/{width}/{busy}"), &samples);
            }
        }
    }

    /// The caret beside the Run button: its chevron is the 12-point image on
    /// the Run button's row.
    fn run_options_caret(painted: &Painted) -> egui::Pos2 {
        let row = painted.center("Run current").y;
        painted
            .rects
            .iter()
            .map(|(rect, _)| *rect)
            .filter(|rect| (rect.size() - egui::vec2(12.0, 12.0)).length() < 0.1)
            .filter(|rect| (rect.center().y - row).abs() < 8.0)
            .max_by(|a, b| a.right().total_cmp(&b.right()))
            .unwrap_or_else(|| panic!("no Run options caret: {:?}", painted.rects))
            .center()
    }

    #[test]
    fn the_run_options_menu_keeps_every_label_on_one_line() {
        use egui::os::OperatingSystem as Os;
        // Where a shortcut is spelled out, and where it is drawn as keys.
        for os in [Os::Nix, Os::Windows, Os::Mac] {
            let ctx = egui::Context::default();
            ctx.set_os(os);
            let mut app = workspace_app(&ctx);
            app.show_query();
            let mut harness = Harness::new(app, ctx, |app, ctx| {
                app.toolbar(ctx);
                app.render_workspace_frame(ctx);
            });
            let closed = harness.frame(vec![]);
            assert_eq!(closed.count("Run current"), 1, "{os:?}");
            assert!(!closed.has("Run all"), "{os:?}");
            let button = closed.center("Run current");
            harness.click(run_options_caret(&closed), egui::PointerButton::Primary);
            let open = harness.frame(vec![]);

            let font = egui::TextStyle::Button.resolve(&harness.ctx.style());
            let line = harness.ctx.fonts_mut(|fonts| fonts.row_height(&font));
            let in_menu = |text: &str| {
                let found: Vec<_> = open
                    .texts
                    .iter()
                    .filter(|(painted, rect)| painted == text && rect.center().y < button.y - 12.0)
                    .map(|(_, rect)| *rect)
                    .collect();
                assert_eq!(found.len(), 1, "{os:?} {text:?}: {:?}", open.texts);
                found[0]
            };
            let rows = [
                ("Run current", "Ctrl+Enter"),
                ("Run all", "Ctrl+Shift+Enter"),
            ];
            let labels = rows.map(|(label, _)| in_menu(label));
            for (label, (name, _)) in labels.iter().zip(rows) {
                // One line of text: a wrapped label is two or three lines high.
                assert!(label.height() < line * 1.5, "{os:?} {name:?}: {label:?}");
            }
            // One above the other, from one left edge.
            assert!(
                labels[0].bottom() <= labels[1].top() + 0.5,
                "{os:?} {labels:?}"
            );
            assert!(
                (labels[0].left() - labels[1].left()).abs() < 0.5,
                "{os:?} {labels:?}"
            );
            if os == Os::Mac {
                // The keys are artwork there, and the menu is no wider for them.
                assert!(!open.containing("Ctrl+"), "{:?}", open.texts);
                continue;
            }
            let shortcuts = rows.map(|(_, shortcut)| in_menu(shortcut));
            for ((label, shortcut), (name, _)) in labels.iter().zip(shortcuts).zip(rows) {
                assert!(
                    shortcut.height() < line * 1.5,
                    "{os:?} {name:?}: {shortcut:?}"
                );
                // On the label's own line, clear of it by the gap between them.
                assert!(
                    (shortcut.center().y - label.center().y).abs() < 2.0,
                    "{os:?} {name:?}"
                );
                assert!(
                    shortcut.left() >= label.right() + 8.0,
                    "{os:?} {name:?}: {label:?} {shortcut:?}"
                );
            }
            // Both shortcuts end at the menu's right edge, and the menu is as wide
            // as its longest row, not as the window.
            assert!(
                (shortcuts[0].right() - shortcuts[1].right()).abs() < 0.5,
                "{os:?}"
            );
            let longest = shortcuts[1].right() - labels[1].left();
            assert!(longest < 240.0, "{os:?}: {longest}");
            assert!(
                shortcuts[1].left() - labels[1].right() < 16.0,
                "{os:?}: a row wider than its label, gap and shortcut"
            );
        }
    }

    #[test]
    fn the_sql_editors_file_menu_keeps_every_label_on_one_line() {
        let ctx = egui::Context::default();
        let mut app = workspace_app(&ctx);
        app.show_query();
        let mut harness = Harness::new(app, ctx, |app, ctx| {
            app.toolbar(ctx);
            app.render_workspace_frame(ctx);
        });
        let closed = harness.frame(vec![]);
        harness.click(closed.center("File"), egui::PointerButton::Primary);
        let open = harness.frame(vec![]);
        let font = egui::TextStyle::Button.resolve(&harness.ctx.style());
        let line = harness.ctx.fonts_mut(|fonts| fonts.row_height(&font));
        for label in ["Save SQL", "Open SQL…", "Save SQL As…"] {
            assert_eq!(open.count(label), 1, "{label:?}: {:?}", open.texts);
            let rect = open.texts.iter().find(|(text, _)| text == label).unwrap().1;
            assert!(rect.height() < line * 1.5, "{label:?}: {rect:?}");
        }
    }
}
