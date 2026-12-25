//! Saved connection manager. Credentials and unfinished forms stay in memory only.
#[cfg(all(feature = "qa", not(target_arch = "wasm32")))]
#[path = "connection_tls_qa.rs"]
mod connection_tls_qa;
use super::*;
use crate::connection_probe::{Event as ProbeEvent, Probe, ProbeField};
use crate::connection_profiles::{
    ConnectionKind, GroupId, ListSort, PostgresProfile, Profile, ProfileId, SshOptions,
};
use crate::credential_store::{
    Operation as CredentialOperation, Purpose as CredentialPurpose, Worker as CredentialWorker,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListSelection {
    Profile(ProfileId),
    Group(Option<GroupId>),
}

/// Destination captured when a background connection file picker opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProfileFile {
    Sqlite,
    DuckDb,
    JavaExecutable,
    JdbcBridge,
    JdbcDriver,
    SshKey,
    Ca,
    ClientCertificate,
    ClientKey,
    SentinelCa,
    SentinelCertificate,
    SentinelKey,
}

/// What a connections file dialog is asked to do. Building the request is separate
/// from opening the dialog, so tests can check one without ever causing the other.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq, Eq)]
enum TransferRequest {
    Export {
        file_name: String,
        json: String,
        connections: usize,
    },
    Import,
}
/// What the dialog's worker thread did. A cancelled dialog sends nothing to act on.
/// An imported file arrives already parsed, so the UI thread only adds its entries.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(test, derive(Debug))]
enum Transfer {
    Exported(usize),
    Import(crate::connection_profiles::ImportFile),
}
/// The label of the list footer's New menu.
const NEW_MENU: &str = "New";
/// The widest the form is drawn: what it had beside the list in a wide window
/// before the list became a column of its own.
const FORM_MAX_WIDTH: f32 = 658.0;
/// The narrowest form that holds its five actions, or four and the saved note, on one row.
const FORM_ACTIONS_ONE_ROW: f32 = 400.0;

/// Width of the saved-connection column in a manager this wide: a third of it,
/// between 240 and 320 points. The form's fields need 290 points with their
/// margins, so a window too narrow for both takes the difference from the column,
/// down to 180.
fn connection_list_width(manager: f32) -> f32 {
    (manager * 0.33)
        .clamp(240.0, 320.0)
        .min(manager - 290.0)
        .max(180.0)
}

/// An icon-only button of the list column, named in its hover text and to
/// assistive technology. It is drawn as `icons::button` draws one; that names a
/// button after its icon, and announcing a second name on top would be heard twice.
fn list_icon_button(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 12.0, visuals.weak_bg_fill);
    }
    crate::icons::paint(
        ui.painter(),
        rect.center(),
        icon,
        18.0,
        visuals.fg_stroke.color,
    );
    response.on_hover_text(label)
}

/// An icon-only button in a row of text buttons, drawn as they are: their frame
/// and fill on a square of their height, the icon at its centre. Named in its
/// hover text and to assistive technology.
fn framed_icon_button(ui: &mut egui::Ui, icon: &str, label: &str, side: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let visuals = ui.style().interact(&response);
    ui.painter().rect(
        rect.expand(visuals.expansion),
        visuals.corner_radius,
        visuals.weak_bg_fill,
        visuals.bg_stroke,
        egui::StrokeKind::Inside,
    );
    crate::icons::paint(
        ui.painter(),
        rect.center(),
        icon,
        16.0,
        visuals.text_color(),
    );
    response.on_hover_text(label)
}

/// Why an import or export entry is switched off while another one is under way.
#[cfg(not(target_arch = "wasm32"))]
const TRANSFER_BUSY: &str = "Finish the open file dialog first.";

/// A notice above the form: how an import or export ended, or that one is waiting
/// on its file dialog. Returns whether it was dismissed.
fn connection_notice(ui: &mut egui::Ui, text: &str, dismissable: bool) -> bool {
    let frame = egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin {
            left: 10,
            right: if dismissable { 34 } else { 10 },
            top: 6,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(text).wrap());
        });
    if !dismissable {
        return false;
    }
    // Beside the first line, however many lines the notice wraps to.
    let rect = frame.response.rect;
    let close = egui::Rect::from_center_size(
        egui::pos2(
            rect.right() - 18.0,
            rect.top() + rect.height().min(30.0) * 0.5,
        ),
        egui::Vec2::splat(22.0),
    );
    let response = ui.interact(
        close,
        ui.id().with("dismiss-connection-notice"),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Dismiss notice")
    });
    let visuals = ui.style().interact(&response);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(close, 6.0, visuals.weak_bg_fill);
    }
    crate::icons::paint(
        ui.painter(),
        close.center(),
        "x",
        14.0,
        visuals.fg_stroke.color,
    );
    response.on_hover_text("Dismiss").clicked()
}

/// Button shape shared by the manager's list column and its form.
fn manager_style(ui: &mut egui::Ui) {
    ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);
    ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(8);
    ui.visuals_mut().widgets.hovered.corner_radius = egui::CornerRadius::same(8);
    ui.visuals_mut().widgets.active.corner_radius = egui::CornerRadius::same(8);
}

/// The engines the welcome screen offers as tiles, four to a row, under the names
/// their tiles show. The picker holds every connection type.
const WELCOME_ENGINES: [(crate::connector_catalog::Connector, &str); 8] = {
    use crate::connector_catalog::Connector as C;
    [
        (C::Postgres, "PostgreSQL"),
        (C::Mysql, "MySQL"),
        (C::MariaDb, "MariaDB"),
        (C::Sqlite, "SQLite"),
        (C::Redis, "Redis"),
        (C::MongoDb, "MongoDB"),
        (C::SqlServer, "SQL Server"),
        (C::DuckDb, "DuckDB"),
    ]
};
/// The side of the app's mark above the welcome heading.
const WELCOME_MARK: f32 = 72.0;
/// The welcome heading's size: the mock-up's, where the heading is 0.46 of the
/// tile rows wide under the mark. Nothing else in the app is set this large.
const WELCOME_HEADING: f32 = 28.0;
/// The size of the line under the welcome heading, also the mock-up's: that of
/// the section headings in Settings.
const WELCOME_LINE: f32 = 15.0;

/// The top of a block `height` tall at the optical centre of `area`: its middle a
/// little above the area's, with 45% of the spare room over it. A block taller
/// than the area starts at the area's top.
fn optical_top(area: egui::Rect, height: f32) -> f32 {
    area.top() + ((area.height() - height) * 0.45).max(0.0)
}

#[derive(Default)]
pub(super) struct Manager {
    selection: Option<ListSelection>,
    pending_delete: Option<ProfileId>,
    #[cfg(not(target_arch = "wasm32"))]
    tableplus_import: Option<crate::tableplus_import::Dialog>,
    #[cfg(not(target_arch = "wasm32"))]
    transfer: Option<std::sync::mpsc::Receiver<Result<Option<Transfer>, String>>>,
    import_notice: Option<String>,
    draft: Option<Profile>,
    /// A new connection's form as it was opened, to tell one nobody has typed in
    /// from one that holds the user's input.
    new_draft: Option<Profile>,
    new_connection: Option<crate::connector_picker::Picker>,
    password: String,
    sentinel_password: String,
    sentinel_password_revision: u64,
    sentinel_saved_password_revision: Option<u64>,
    sentinel_saved_feedback_revision: Option<u64>,
    generation: u64,
    focus_group_name: bool,
    search: String,
    scroll_to_profile: Option<ProfileId>,
    rename_group: Option<(GroupId, String)>,
    collapsed_groups: std::collections::HashSet<Option<GroupId>>,
    /// The list's order and search matches, kept until something they depend on changes.
    list_view: crate::connection_profiles::ListView,
    error: Option<String>,
    /// What the form's "Connection saved" note is for: the profile as a save in
    /// this visit to the manager left it, and the password revision it had then.
    saved_feedback: Option<(Profile, u64)>,
    /// The frame the manager was last drawn in, to tell a return from a stay.
    drawn_frame: Option<u64>,
    probe: Option<Probe>,
    probe_snapshot: Option<(Profile, String, String)>,
    probe_status: Vec<(ProbeField, FieldStatus)>,
    probe_message: Option<String>,
    credentials: Option<CredentialWorker>,
    credential_pending: Vec<CredentialPending>,
    credential_latest: std::collections::HashMap<(ProfileId, CredentialPurpose), u64>,
    credential_delete_retry: std::collections::HashSet<(ProfileId, CredentialPurpose)>,
    password_revision: u64,
    saved_password_revision: Option<u64>,
    /// A double-click or Enter that came while the connection's saved password was
    /// still being read: the form it was for, as its generation, and the frame that
    /// form was last drawn in. The connection opens once the password is in.
    connect_when_loaded: Option<(u64, u64)>,
}
#[derive(Clone, Copy)]
enum CredentialKind {
    Read(u64),
    Write,
    Delete,
}
struct CredentialPending {
    token: u64,
    id: ProfileId,
    purpose: CredentialPurpose,
    generation: u64,
    kind: CredentialKind,
    /// When the store was asked, and whether its silence has been reported.
    asked: Instant,
    late: bool,
}
/// How long the secure store may take to hand over a saved password before the
/// form says that it is waiting.
const STORE_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
/// The read stays wanted after this is said: a store that asks to be unlocked
/// answers once the user has done so.
const STORE_SILENT: &str = "The secure credential store has not answered yet. Unlock it if it asks, or enter the password for this session.";
#[derive(Clone, Debug, PartialEq)]
enum FieldStatus {
    Running,
    Success,
    Failed(String),
}
fn remembers(profile: &Profile, purpose: CredentialPurpose) -> bool {
    match purpose {
        CredentialPurpose::Database => profile.remember_password,
        CredentialPurpose::RedisSentinel => {
            matches!(&profile.connection, ConnectionKind::Redis(settings) if settings.sentinel.as_ref().is_some_and(|s| s.remember_password))
        }
    }
}
fn set_remember(profile: &mut Profile, purpose: CredentialPurpose, value: bool) {
    match purpose {
        CredentialPurpose::Database => profile.remember_password = value,
        CredentialPurpose::RedisSentinel => {
            if let ConnectionKind::Redis(settings) = &mut profile.connection
                && let Some(sentinel) = &mut settings.sentinel
            {
                sentinel.remember_password = value;
            }
        }
    }
}
impl Manager {
    pub(super) fn reveal_profile(
        &mut self,
        id: ProfileId,
        profiles: &crate::connection_profiles::ConnectionProfiles,
    ) {
        let Some(profile) = profiles.profile(id) else {
            self.error = Some(
                "This connection's saved profile was removed. The live session is still connected."
                    .into(),
            );
            return;
        };
        let already_selected = self.draft.as_ref().is_some_and(|draft| draft.id == id);
        if !already_selected
            && (self.unsaved_input(profiles)
                || !self.password.is_empty()
                || !self.sentinel_password.is_empty())
        {
            self.error = Some("Save or discard the current connection form before selecting the active connection.".into());
            return;
        }
        if !already_selected {
            self.select(profile.clone());
        }
        self.selection = Some(ListSelection::Profile(id));
        self.search.clear();
        self.collapsed_groups.remove(&profile.group);
        self.scroll_to_profile = Some(id);
    }
    /// Connections with no group have no heading, so they cannot be collapsed.
    fn collapsed(&self, group: Option<GroupId>) -> bool {
        group.is_some() && self.collapsed_groups.contains(&group)
    }
    fn queue_credential(&mut self, id: ProfileId, operation: CredentialOperation) {
        self.queue_credential_for(id, CredentialPurpose::Database, operation);
    }
    fn password_revision_for(&self, purpose: CredentialPurpose) -> u64 {
        match purpose {
            CredentialPurpose::Database => self.password_revision,
            CredentialPurpose::RedisSentinel => self.sentinel_password_revision,
        }
    }
    fn queue_credential_for(
        &mut self,
        id: ProfileId,
        purpose: CredentialPurpose,
        operation: CredentialOperation,
    ) {
        let kind = match &operation {
            CredentialOperation::Read => CredentialKind::Read(self.password_revision_for(purpose)),
            CredentialOperation::Write(_) => CredentialKind::Write,
            CredentialOperation::Delete => CredentialKind::Delete,
        };
        let worker = self.credentials.get_or_insert_with(CredentialWorker::new);
        let token = match purpose {
            CredentialPurpose::Database => worker.request(id, operation),
            CredentialPurpose::RedisSentinel => worker.request_for(id, purpose, operation),
        };
        if !matches!(kind, CredentialKind::Read(_)) {
            self.credential_latest.insert((id, purpose), token);
        }
        self.credential_pending.push(CredentialPending {
            token,
            id,
            purpose,
            generation: self.generation,
            kind,
            asked: Instant::now(),
            late: false,
        });
    }
    fn loading_password(&self) -> bool {
        self.credential_pending.iter().any(|pending| pending.generation == self.generation && matches!(pending.kind, CredentialKind::Read(revision) if revision == self.password_revision_for(pending.purpose)))
    }

    fn invalidate_probe(&mut self) {
        self.probe = None;
        self.probe_snapshot = None;
        self.probe_status.clear();
        self.probe_message = None;
    }
    fn poll_probe(&mut self) {
        if self
            .probe_snapshot
            .as_ref()
            .is_some_and(|(profile, password, sentinel_password)| {
                self.draft.as_ref() != Some(profile)
                    || &self.password != password
                    || &self.sentinel_password != sentinel_password
            })
        {
            self.invalidate_probe();
            return;
        }
        while let Some(event) = self.probe.as_ref().and_then(Probe::poll) {
            self.apply_probe_event(event);
        }
    }
    fn apply_probe_event(&mut self, event: ProbeEvent) {
        let (fields, status) = match event {
            ProbeEvent::Running(fields) => (fields, FieldStatus::Running),
            ProbeEvent::Success(fields) => (fields, FieldStatus::Success),
            ProbeEvent::Failed(fields, message) => {
                self.probe_message = Some(message.clone());
                (fields, FieldStatus::Failed(message))
            }
            ProbeEvent::Finished => {
                self.probe = None;
                self.probe_status
                    .retain(|(_, status)| !matches!(status, FieldStatus::Running));
                if self.probe_message.is_none() {
                    let transport = self.draft.as_ref().and_then(|draft| match &draft.connection {
                        ConnectionKind::Mysql(profile) | ConnectionKind::MariaDb(profile) | ConnectionKind::SingleStore(profile) => Some(profile.tls),
                        ConnectionKind::Postgres(profile) => {
                            self.probe_message = Some(format!("Connection test succeeded · TLS mode: {}", profile.tls.label()));
                            None
                        },
                        ConnectionKind::Redis(profile) => {
                            self.probe_message = Some(if let Some(sentinel) = &profile.sentinel {
                                format!("Connection test succeeded · Primary TLS: {} · Sentinel TLS: {}", profile.tls_mode().label(), crate::redis_settings::TlsMode::from_flags(sentinel.tls, sentinel.verify_tls).label())
                            } else { format!("Connection test succeeded · TLS mode: {}", profile.tls_mode().label()) });
                            None
                        },
                        ConnectionKind::SQLite { .. } | ConnectionKind::Service(_) | ConnectionKind::Document(_) | ConnectionKind::Athena(_) | ConnectionKind::DynamoDb(_) | ConnectionKind::Warehouse(_) | ConnectionKind::PgCompatible(_) | ConnectionKind::DuckDb(_) | ConnectionKind::InfluxDb(_) => None,
                        ConnectionKind::Cassandra(config) => Some(config.tls),
                        ConnectionKind::SqlServer(_) => Some(true),
                        ConnectionKind::Jdbc(config) => Some(config.tls),
                    });
                    self.probe_message.get_or_insert_with(|| {
                        match transport {
                            Some(true) => "Connection test succeeded · TLS verified",
                            Some(false) => "Connection test succeeded · Database TLS disabled",
                            None => "Connection test succeeded",
                        }
                        .into()
                    });
                }
                return;
            }
        };
        for field in fields {
            if let Some((_, previous)) = self.probe_status.iter_mut().find(|(key, _)| *key == field)
            {
                *previous = status.clone();
            } else {
                self.probe_status.push((field, status.clone()));
            }
        }
    }
    fn start_probe(&mut self, ctx: &egui::Context) {
        self.invalidate_probe();
        if let Some(profile) = &self.draft {
            self.probe_snapshot = Some((
                profile.clone(),
                self.password.clone(),
                self.sentinel_password.clone(),
            ));
            self.probe = Some(Probe::start_with_sentinel(
                profile.connection.clone(),
                self.password.clone(),
                self.sentinel_password.clone(),
                ctx.clone(),
            ));
        }
    }

    fn select(&mut self, profile: Profile) {
        self.selection = Some(ListSelection::Profile(profile.id));
        self.invalidate_probe();
        self.generation = self.generation.wrapping_add(1);
        self.password.clear();
        self.sentinel_password.clear();
        self.sentinel_password_revision = self.sentinel_password_revision.wrapping_add(1);
        self.sentinel_saved_password_revision = Some(self.sentinel_password_revision);
        self.password_revision = self.password_revision.wrapping_add(1);
        self.saved_password_revision = Some(self.password_revision);
        self.saved_feedback = None;
        let load = profile.remember_password && profile.id.0 != 0;
        let load_sentinel =
            remembers(&profile, CredentialPurpose::RedisSentinel) && profile.id.0 != 0;
        let id = profile.id;
        self.new_draft = (id.0 == 0).then(|| profile.clone());
        self.draft = Some(profile);
        self.error = None;
        if load {
            self.queue_credential(id, CredentialOperation::Read);
        }
        if load_sentinel {
            self.queue_credential_for(
                id,
                CredentialPurpose::RedisSentinel,
                CredentialOperation::Read,
            );
        }
    }
    pub(super) fn set_path(&mut self, generation: u64, field: ProfileFile, path: PathBuf) {
        if self.generation != generation {
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        match (&mut draft.connection, field) {
            (ConnectionKind::SQLite { path: target }, ProfileFile::Sqlite) => *target = path,
            (ConnectionKind::DuckDb(config), ProfileFile::DuckDb) => config.path = path,
            (ConnectionKind::PgCompatible(config), ProfileFile::SshKey) => {
                if let Some(ssh) = &mut config.connection.ssh {
                    ssh.identity_file = Some(path);
                }
            }
            (
                ConnectionKind::Mysql(config)
                | ConnectionKind::MariaDb(config)
                | ConnectionKind::SingleStore(config),
                ProfileFile::Ca,
            ) => config.root_certificate = Some(path),
            (
                ConnectionKind::Mysql(config)
                | ConnectionKind::MariaDb(config)
                | ConnectionKind::SingleStore(config),
                ProfileFile::SshKey,
            ) => {
                if let Some(ssh) = &mut config.ssh {
                    ssh.identity_file = Some(path);
                }
            }
            (ConnectionKind::Cassandra(config), ProfileFile::Ca) => {
                config.ca_file = path.to_string_lossy().into_owned()
            }
            (ConnectionKind::Jdbc(config), ProfileFile::JavaExecutable) => {
                config.java_path = path.to_string_lossy().into_owned()
            }
            (ConnectionKind::Jdbc(config), ProfileFile::JdbcBridge) => {
                config.bridge_jar = path.to_string_lossy().into_owned()
            }
            (ConnectionKind::Jdbc(config), ProfileFile::JdbcDriver) => {
                config.driver_jar = path.to_string_lossy().into_owned()
            }
            (ConnectionKind::SqlServer(config), ProfileFile::Ca) => {
                config.root_certificate = Some(path);
            }
            (ConnectionKind::Postgres(config), ProfileFile::SshKey) => {
                if let Some(ssh) = &mut config.ssh {
                    ssh.identity_file = Some(path);
                }
            }
            (ConnectionKind::Redis(config), field) => match field {
                ProfileFile::Ca => config.root_certificate = Some(path),
                ProfileFile::ClientCertificate => config.client_certificate = Some(path),
                ProfileFile::ClientKey => config.client_key = Some(path),
                ProfileFile::SshKey => {
                    if let Some(ssh) = &mut config.ssh {
                        ssh.identity_file = Some(path);
                    }
                }
                ProfileFile::SentinelCa
                | ProfileFile::SentinelCertificate
                | ProfileFile::SentinelKey => {
                    if let Some(sentinel) = &mut config.sentinel {
                        match field {
                            ProfileFile::SentinelCa => sentinel.root_certificate = Some(path),
                            ProfileFile::SentinelCertificate => {
                                sentinel.client_certificate = Some(path)
                            }
                            ProfileFile::SentinelKey => sentinel.client_key = Some(path),
                            _ => unreachable!(),
                        }
                    }
                }
                ProfileFile::Sqlite
                | ProfileFile::DuckDb
                | ProfileFile::JavaExecutable
                | ProfileFile::JdbcBridge
                | ProfileFile::JdbcDriver => {}
            },
            _ => {}
        }
        self.invalidate_probe();
    }
    fn dirty(&self, profiles: &crate::connection_profiles::ConnectionProfiles) -> bool {
        self.draft.as_ref().is_some_and(|draft| {
            profiles.profile(draft.id) != Some(draft)
                || self.saved_password_revision != Some(self.password_revision)
                || self.sentinel_saved_password_revision != Some(self.sentinel_password_revision)
        })
    }
    /// A new connection's form exactly as it was opened: no field changed and no
    /// password entered, even one typed and deleted again. Dropping it loses nothing.
    fn untouched_new_draft(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|draft| draft.id.0 == 0 && self.new_draft.as_ref() == Some(draft))
            && self.password.is_empty()
            && self.sentinel_password.is_empty()
            && self.saved_password_revision == Some(self.password_revision)
            && self.sentinel_saved_password_revision == Some(self.sentinel_password_revision)
    }
    /// Whether showing another connection in the form would lose what the user
    /// entered. Unlike `dirty`, a new form nobody has typed in does not count.
    fn unsaved_input(&self, profiles: &crate::connection_profiles::ConnectionProfiles) -> bool {
        self.dirty(profiles) && !self.untouched_new_draft()
    }
}

pub(super) fn migrate_recent(prefs: &mut Preferences) {
    if prefs.connections_migrated {
        return;
    }
    for path in &prefs.recent {
        if prefs.saved_connections.profiles.iter().any(|profile| matches!(&profile.connection, ConnectionKind::SQLite { path: existing } if existing == path)) { continue; }
        let mut profile = Profile::draft(
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            ConnectionKind::SQLite { path: path.clone() },
        );
        if let Some(style) = prefs.connection_styles.get(&path.display().to_string()) {
            profile.environment = style.environment.clone();
            profile.color = style.color;
        }
        let _ = prefs.saved_connections.add_profile(profile);
    }
    prefs.connections_migrated = true;
}

#[derive(Clone, Copy)]
enum Drag {
    Profile(ProfileId),
    Group(GroupId),
}
enum Action {
    NewMysql(bool),
    NewSingleStore,
    NewRedis,
    NewAthena,
    NewCassandra,
    NewInfluxDb,
    NewWarehouse(crate::cloud_warehouse_connection::Engine),
    NewPgCompatible(crate::pg_compatible::Engine),
    NewDuckDb,
    NewDynamoDb,
    NewSqlServer,
    NewJdbc(crate::jdbc_connection::Engine),
    NewService(crate::service_connection::Engine),
    NewDocument(crate::document_connection::Engine),
    Select(ProfileId),
    SelectAndOpen(ProfileId),
    New(bool),
    Save(bool),
    OpenWindow,
    Discard,
    RequestDelete(ProfileId),
    Delete(ProfileId),
    Duplicate(ProfileId),
    Move(ProfileId, Option<GroupId>, usize),
    MoveGroup(GroupId, usize),
    DeleteGroup(GroupId),
    RenameGroup(GroupId, String),
    AddGroup,
}

fn form_checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for visual in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            visual.corner_radius = egui::CornerRadius::same(3);
        }
        ui.checkbox(checked, text)
    })
    .inner
}

fn form_card(ui: &egui::Ui) -> egui::Frame {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(12.0)
        .inner_margin(12.0)
}

fn form_section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong());
    ui.add_space(3.0);
}

fn form_row(ui: &mut egui::Ui, label: &str, content: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.allocate_ui_with_layout(
            egui::vec2(104.0, 28.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(RichText::new(label).weak())
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
            },
        );
        ui.scope(|ui| {
            ui.set_min_width(ui.available_width());
            content(ui);
        })
        .response
    })
    .inner
}

fn status_row(
    ui: &mut egui::Ui,
    label: &str,
    field: Option<ProbeField>,
    content: impl FnOnce(&mut egui::Ui),
) {
    let status = field.and_then(|field| {
        ui.ctx()
            .data(|data| {
                data.get_temp::<Vec<(ProbeField, FieldStatus)>>(egui::Id::new(
                    "connection-probe-status",
                ))
            })
            .and_then(|states| {
                states
                    .into_iter()
                    .find(|(key, _)| *key == field)
                    .map(|(_, status)| status)
            })
    });
    let fill = match &status {
        Some(FieldStatus::Success) => Some(if ui.visuals().dark_mode {
            Color32::from_rgb(31, 55, 41)
        } else {
            Color32::from_rgb(231, 245, 235)
        }),
        Some(FieldStatus::Failed(_)) => Some(if ui.visuals().dark_mode {
            Color32::from_rgb(65, 35, 39)
        } else {
            Color32::from_rgb(253, 234, 234)
        }),
        _ => None,
    };
    let response = form_row(ui, label, |ui| {
        if let Some(fill) = fill {
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = fill;
            for widget in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
                &mut visuals.widgets.open,
            ] {
                widget.bg_fill = fill;
                widget.weak_bg_fill = fill;
            }
        }
        content(ui);
    });
    if let Some(status) = status {
        let tooltip = match status {
            FieldStatus::Running => "Testing…".to_owned(),
            FieldStatus::Success => "Verified".to_owned(),
            FieldStatus::Failed(message) => message,
        };
        response.on_hover_text(tooltip);
    }
}

fn form_text(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    password: bool,
    field: Option<ProbeField>,
) -> bool {
    form_text_hint(ui, label, text, password, field, "")
}

/// Database fields that may stay empty explain what happens instead.
const PICK_DATABASE_HINT: &str = "Optional · leave empty to choose after connecting";

fn form_text_hint(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    password: bool,
    field: Option<ProbeField>,
    hint: &str,
) -> bool {
    let mut changed = false;
    status_row(ui, label, field, |ui| {
        let field = egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.add_sized(
                    [ui.available_width(), 18.0],
                    TextEdit::singleline(text)
                        .desired_width(ui.available_width())
                        .password(password)
                        .hint_text(hint)
                        .frame(false)
                        .margin(egui::Margin::ZERO),
                )
            });
        changed = field.inner.changed();
        if field.inner.has_focus() {
            ui.painter().rect_stroke(
                field.response.rect,
                6.0,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
    });
    changed
}

/// A path field and its Browse action share one outline and one height.
fn form_path(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut Option<PathBuf>,
    field: ProfileFile,
    pick: &mut Option<ProfileFile>,
) {
    let mut text = path
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    status_row(ui, label, Some(ProbeField::Tls), |ui| {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
        let split = rect.right() - 84.0_f32.min(rect.width() * 0.45);
        let input_rect = egui::Rect::from_min_max(rect.min, egui::pos2(split, rect.bottom()));
        let button_rect = egui::Rect::from_min_max(egui::pos2(split, rect.top()), rect.max);
        ui.painter()
            .rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
        let input = ui.put(
            input_rect.shrink2(egui::vec2(8.0, 4.0)),
            TextEdit::singleline(&mut text)
                .desired_width(input_rect.width() - 16.0)
                .frame(false)
                .margin(egui::Margin::ZERO)
                .vertical_align(egui::Align::Center),
        );
        if input.changed() {
            *path = (!text.is_empty()).then(|| PathBuf::from(text));
        }
        let button = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
                let widgets = &mut ui.visuals_mut().widgets;
                for widget in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                ] {
                    widget.expansion = 0.0;
                }
                ui.put(
                    button_rect,
                    egui::Button::new("Browse…")
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .corner_radius(egui::CornerRadius {
                            nw: 0,
                            sw: 0,
                            ne: 6,
                            se: 6,
                        })
                        .stroke(egui::Stroke::NONE)
                        .min_size(button_rect.size()),
                )
            })
            .inner
            .on_hover_text(format!("Choose {label}"));
        if button.clicked() {
            *pick = Some(field);
        }
        let border = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().line_segment(
            [
                egui::pos2(split, rect.top() + 1.0),
                egui::pos2(split, rect.bottom() - 1.0),
            ],
            border,
        );
        ui.painter().rect_stroke(
            rect,
            6.0,
            if input.has_focus() || button.has_focus() {
                ui.visuals().selection.stroke
            } else {
                border
            },
            egui::StrokeKind::Inside,
        );
    });
}

fn cluster_seeds_form(
    ui: &mut egui::Ui,
    seeds: &mut Vec<crate::redis_settings::SentinelSeed>,
    generation: u64,
) -> bool {
    let mut valid = true;
    let mut remove = None;
    let row_id = ui.make_persistent_id(("cluster-seed-ids", generation));
    let (mut ids, mut next) = ui
        .ctx()
        .data_mut(|data| data.get_temp::<(Vec<u64>, u64)>(row_id))
        .unwrap_or_default();
    ids.truncate(seeds.len());
    while ids.len() < seeds.len() {
        ids.push(next);
        next += 1;
    }
    for (index, seed) in seeds.iter_mut().enumerate() {
        ui.push_id(("cluster-seed", ids[index]), |ui| {
            form_text(
                ui,
                &format!("Alternate {}", index + 1),
                &mut seed.host,
                false,
                None,
            );
            ui.horizontal(|ui| {
                valid &= form_port(ui, &mut seed.port, ProbeField::Port, generation);
                if ui.button("Remove").clicked() {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        seeds.remove(index);
        ids.remove(index);
    }
    form_row(ui, "", |ui| {
        if ui
            .add_enabled(seeds.len() < 7, egui::Button::new("Add alternate seed"))
            .clicked()
        {
            seeds.push(crate::redis_settings::SentinelSeed {
                host: String::new(),
                port: 6379,
            });
        }
    });
    if !seeds.is_empty() {
        ui.weak("Connect and Test use the first available seed. All seeds share the credentials and TLS settings below.");
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(row_id, (ids, next)));
    valid
}

fn sentinel_form(
    ui: &mut egui::Ui,
    config: &mut crate::redis_settings::Sentinel,
    password: &mut String,
    revision: &mut u64,
    generation: u64,
    pick: &mut Option<ProfileFile>,
) -> bool {
    form_section(ui, "Sentinel discovery");
    form_text(ui, "Service", &mut config.service, false, None);
    let mut valid = true;
    let mut remove = None;
    let can_remove = config.seeds.len() > 1;
    // Stable row IDs keep partially typed ports attached to their own seed after removal.
    let row_id = ui.make_persistent_id(("sentinel-seed-ids", generation));
    let (mut row_ids, mut next_id) = ui
        .ctx()
        .data_mut(|data| data.get_temp::<(Vec<u64>, u64)>(row_id))
        .unwrap_or_default();
    row_ids.truncate(config.seeds.len());
    while row_ids.len() < config.seeds.len() {
        row_ids.push(next_id);
        next_id += 1;
    }
    for (index, seed) in config.seeds.iter_mut().enumerate() {
        ui.push_id(("sentinel-seed", row_ids[index]), |ui| {
            form_text(
                ui,
                &format!("Sentinel {}", index + 1),
                &mut seed.host,
                false,
                None,
            );
            ui.horizontal(|ui| {
                valid &= form_port(ui, &mut seed.port, ProbeField::Port, generation);
                if ui
                    .add_enabled(can_remove, egui::Button::new("Remove"))
                    .on_hover_text("Remove this Sentinel address")
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        });
    }
    if let Some(index) = remove {
        config.seeds.remove(index);
        row_ids.remove(index);
    }
    form_row(ui, "", |ui| {
        if ui
            .add_enabled(config.seeds.len() < 8, egui::Button::new("Add Sentinel"))
            .clicked()
        {
            config.seeds.push(crate::redis_settings::SentinelSeed {
                host: String::new(),
                port: 26379,
            });
        }
    });
    ui.ctx()
        .data_mut(|data| data.insert_temp(row_id, (row_ids, next_id)));
    form_text(ui, "User", &mut config.username, false, None);
    if form_text(ui, "Password", password, true, None) {
        *revision = revision.wrapping_add(1);
    }
    form_row(ui, "TLS", |ui| {
        redis_tls_picker(ui, &mut config.tls, &mut config.verify_tls);
    });
    form_path(
        ui,
        "CA file",
        &mut config.root_certificate,
        ProfileFile::SentinelCa,
        pick,
    );
    redis_identity_form(
        ui,
        &mut config.client_certificate,
        &mut config.client_key,
        true,
        pick,
    );
    valid
}

fn redis_tls_picker(ui: &mut egui::Ui, tls: &mut bool, verify: &mut bool) {
    use crate::redis_settings::TlsMode;
    let mut mode = TlsMode::from_flags(*tls, *verify);
    ui.vertical(|ui| {
        #[cfg(feature = "qa")]
        if ui.ctx().data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::new("tls-preview-open"))
                .unwrap_or(false)
        }) {
            egui::Popup::open_id(
                ui.ctx(),
                ui.make_persistent_id(egui::Id::new("redis-tls-mode"))
                    .with("popup"),
            );
        }
        egui::ComboBox::from_id_salt("redis-tls-mode")
            .selected_text(mode.label())
            .show_ui(ui, |ui| {
                for value in [TlsMode::VerifyFull, TlsMode::Require, TlsMode::Disable] {
                    ui.selectable_value(&mut mode, value, value.label());
                }
            });
        *tls = mode != TlsMode::Disable;
        *verify = mode != TlsMode::Require;
        if mode == TlsMode::Require {
            ui.label(
                egui::RichText::new("Encrypted; server identity is not verified.")
                    .small()
                    .color(ui.visuals().warn_fg_color),
            );
        }
    });
}

fn redis_port_forwards_form(
    ui: &mut egui::Ui,
    forwards: &mut Vec<crate::redis_settings::PortForward>,
    generation: u64,
) -> bool {
    let mut valid = true;
    egui::CollapsingHeader::new("Local port forwards (optional)").default_open(!forwards.is_empty()).show(ui, |ui| {
        ui.weak("Use the database hostname in Host. Map it to an existing forward on 127.0.0.1 below; TLS still uses the database hostname. Add mappings for discovered Cluster or Sentinel nodes as needed.");
        let row_id = ui.make_persistent_id(("forward-ids", generation));
        let (mut ids, mut next) = ui.ctx().data_mut(|data| data.get_temp::<(Vec<u64>, u64)>(row_id)).unwrap_or_default();
        ids.truncate(forwards.len());
        while ids.len() < forwards.len() { ids.push(next); next += 1; }
        let mut remove = None;
        for (index, forward) in forwards.iter_mut().enumerate() {
            ui.push_id(ids[index], |ui| {
                form_section(ui, &format!("Forward {}", index + 1));
                form_text(ui, "Database host", &mut forward.host, false, None);
                valid &= form_port(ui, &mut forward.port, ProbeField::Port, generation);
                ui.push_id("local", |ui| {
                    valid &= form_port_label(ui, "Local port", &mut forward.local_port, ProbeField::Port, generation);
                });
                form_row(ui, "", |ui| { if ui.button("Remove forward").clicked() { remove = Some(index); } });
            });
        }
        if let Some(index) = remove { forwards.remove(index); ids.remove(index); }
        form_row(ui, "", |ui| {
            if ui.add_enabled(forwards.len() < 16, egui::Button::new("Add port forward")).clicked() {
                forwards.push(crate::redis_settings::PortForward { host: String::new(), port: 6379, local_port: 6379 });
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(row_id, (ids, next)));
    });
    valid
}

fn redis_identity_form(
    ui: &mut egui::Ui,
    certificate: &mut Option<PathBuf>,
    key: &mut Option<PathBuf>,
    sentinel: bool,
    pick: &mut Option<ProfileFile>,
) {
    egui::CollapsingHeader::new("Client certificate (optional)")
        .default_open(certificate.is_some() || key.is_some())
        .show(ui, |ui| {
        form_path(ui, "Certificate PEM", certificate, if sentinel { ProfileFile::SentinelCertificate } else { ProfileFile::ClientCertificate }, pick);
        form_path(ui, "Private key PEM", key, if sentinel { ProfileFile::SentinelKey } else { ProfileFile::ClientKey }, pick);
        ui.weak("Both files are required. Only paths are saved; private key contents are never stored in the profile.");
    });
}

#[derive(Clone)]
struct PortEdit {
    text: String,
    committed: u16,
}
fn form_port(ui: &mut egui::Ui, port: &mut u16, field: ProbeField, generation: u64) -> bool {
    form_port_label(ui, "Port", port, field, generation)
}
fn form_port_label(
    ui: &mut egui::Ui,
    label: &str,
    port: &mut u16,
    field: ProbeField,
    generation: u64,
) -> bool {
    let id = ui.make_persistent_id(("connection-port-text", format!("{field:?}"), generation));
    let mut edit = ui
        .ctx()
        .data_mut(|data| data.get_temp::<PortEdit>(id))
        .unwrap_or_else(|| PortEdit {
            text: port.to_string(),
            committed: *port,
        });
    if edit.committed != *port {
        edit.text = port.to_string();
        edit.committed = *port;
    }
    ui.scope(|ui| {
        ui.set_max_width(244.0);
        form_text(ui, label, &mut edit.text, false, Some(field));
    });
    let value = edit.text.parse::<u16>().ok().filter(|value| *value != 0);
    if let Some(value) = value {
        *port = value;
        edit.committed = value;
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, edit));
    value.is_some()
}

impl Rustable {
    fn poll_credentials(&mut self) {
        let mut profiles_changed = false;
        while let Some(response) = self
            .connection_manager
            .credentials
            .as_ref()
            .and_then(CredentialWorker::poll)
        {
            let Some(index) = self
                .connection_manager
                .credential_pending
                .iter()
                .position(|pending| pending.token == response.token)
            else {
                continue;
            };
            let pending = self.connection_manager.credential_pending.remove(index);
            let manager = &mut self.connection_manager;
            let credential_label = match pending.purpose {
                CredentialPurpose::Database => "password",
                CredentialPurpose::RedisSentinel => "Sentinel password",
            };
            match pending.kind {
                CredentialKind::Read(revision) => {
                    if pending.generation != manager.generation
                        || revision != manager.password_revision_for(pending.purpose)
                        || !manager.draft.as_ref().is_some_and(|profile| {
                            profile.id == pending.id && remembers(profile, pending.purpose)
                        })
                    {
                        continue;
                    }
                    if manager.error.as_deref() == Some(STORE_SILENT) {
                        manager.error = None;
                    }
                    match response.result {
                        Ok(Some(password)) => match pending.purpose {
                            CredentialPurpose::Database => {
                                manager.password = password;
                                manager.password_revision =
                                    manager.password_revision.wrapping_add(1);
                                manager.saved_password_revision = Some(manager.password_revision);
                            }
                            CredentialPurpose::RedisSentinel => {
                                manager.sentinel_password = password;
                                manager.sentinel_password_revision =
                                    manager.sentinel_password_revision.wrapping_add(1);
                                manager.sentinel_saved_password_revision =
                                    Some(manager.sentinel_password_revision);
                            }
                        },
                        Ok(None) => {
                            manager.error = Some(format!(
                                "Saved {credential_label} was not found. Enter it again to use this connection."
                            ))
                        }
                        Err(error) => {
                            manager.error = Some(format!(
                                "Cannot read the secure credential store: {error}. Enter the {credential_label} for this session."
                            ))
                        }
                    }
                }
                CredentialKind::Write | CredentialKind::Delete => {
                    if manager
                        .credential_latest
                        .get(&(pending.id, pending.purpose))
                        != Some(&pending.token)
                    {
                        continue;
                    }
                    if let Err(error) = response.result {
                        manager.saved_feedback = None;
                        if matches!(pending.kind, CredentialKind::Write) {
                            if let Some(profile) = self
                                .prefs
                                .saved_connections
                                .profiles
                                .iter_mut()
                                .find(|profile| profile.id == pending.id)
                            {
                                set_remember(profile, pending.purpose, false);
                                profiles_changed = true;
                            }
                            if let Some(draft) = &mut manager.draft
                                && draft.id == pending.id
                                && pending.generation == manager.generation
                            {
                                set_remember(draft, pending.purpose, false);
                                match pending.purpose {
                                    CredentialPurpose::Database => {
                                        manager.saved_password_revision = None
                                    }
                                    CredentialPurpose::RedisSentinel => {
                                        manager.sentinel_saved_password_revision = None
                                    }
                                }
                            }
                            manager.error = Some(format!(
                                "The {credential_label} remains session-only; the secure store could not save it: {error}"
                            ));
                        } else {
                            manager
                                .credential_delete_retry
                                .insert((pending.id, pending.purpose));
                            manager.error = Some(format!(
                                "The secure store could not remove the saved {credential_label}: {error}. The credential may still remain in the system credential store."
                            ));
                        }
                    } else if matches!(pending.kind, CredentialKind::Delete) {
                        manager
                            .credential_delete_retry
                            .remove(&(pending.id, pending.purpose));
                    }
                }
            }
        }
        // A store that never answers reports no error of its own, and the form
        // would wait on it without a word: say so once for the password it is
        // still reading.
        let manager = &mut self.connection_manager;
        let (generation, password, sentinel) = (
            manager.generation,
            manager.password_revision,
            manager.sentinel_password_revision,
        );
        if let Some(read) = manager.credential_pending.iter_mut().find(|pending| {
            !pending.late
                && pending.generation == generation
                && matches!(pending.kind, CredentialKind::Read(revision) if revision == match pending.purpose {
                    CredentialPurpose::Database => password,
                    CredentialPurpose::RedisSentinel => sentinel,
                })
                && pending.asked.elapsed() >= STORE_PATIENCE
        }) {
            read.late = true;
            manager.error = Some(STORE_SILENT.into());
        }
        if profiles_changed {
            self.profiles_changed();
        }
    }

    pub(super) fn connections_window(&mut self, ctx: &egui::Context) {
        if !self.connections {
            return;
        }
        egui_extras::install_image_loaders(ctx);
        if self.child_window {
            self.connections = false;
            self.manager_requested = true;
            return;
        }
        // The saved note is for the visit it was earned in. A manager that comes
        // back after frames away, as from a workspace, comes back without it.
        let frame = ctx.cumulative_frame_nr();
        if self
            .connection_manager
            .drawn_frame
            .is_some_and(|drawn| drawn.saturating_add(1) < frame)
        {
            self.connection_manager.saved_feedback = None;
        }
        self.connection_manager.drawn_frame = Some(frame);
        // Browser workspaces share their canvas with the manager. Returning must
        // preserve the live database, tabs, and any connection form draft.
        let can_return = cfg!(target_arch = "wasm32") && self.has_connection();
        if can_return
            && self.connection_manager.new_connection.is_none()
            && !egui::Popup::is_any_open(ctx)
            && !ctx.wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.connections = false;
            return;
        }
        self.poll_credentials();
        if !self.connection_manager.credential_pending.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut dialog) = self.connection_manager.tableplus_import.take() {
            match dialog.show(ctx, &self.prefs.saved_connections) {
                Some(crate::tableplus_import::Decision::Cancel) => {}
                Some(crate::tableplus_import::Decision::Import) => {
                    match dialog.apply(&mut self.prefs.saved_connections) {
                        Ok((credentials, count)) => {
                            self.profiles_changed();
                            self.connection_manager.import_notice = Some(format!(
                                "Imported {count} connections. Review their settings before connecting."
                            ));
                            for (id, password) in credentials {
                                self.connection_manager.queue_credential(
                                    id,
                                    CredentialOperation::Write(password.to_string()),
                                );
                            }
                        }
                        Err(error) => self.connection_manager.error = Some(error),
                    }
                }
                None => self.connection_manager.tableplus_import = Some(dialog),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(result) = self
            .connection_manager
            .transfer
            .as_ref()
            .and_then(|transfer| match transfer.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Ok(None)),
                // The worker requests a repaint when the dialog closes.
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            })
        {
            self.connection_manager.transfer = None;
            self.finish_connection_transfer(result);
        }
        self.connection_manager.poll_probe();
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("connection-probe-status"),
                self.connection_manager.probe_status.clone(),
            )
        });
        let mut action = None;
        let mut keyboard_selection = None;
        let mut keyboard_connect = false;
        let mut pick = None;
        let mut test = false;
        let mut cancel_test = false;
        let mut ports_valid = true;
        // `Some(None)` exports everything, `Some(Some(group))` one group.
        #[cfg(not(target_arch = "wasm32"))]
        let mut export: Option<Option<GroupId>> = None;
        #[cfg(not(target_arch = "wasm32"))]
        let mut import_file = false;
        // The list answers these keys, so they are read before a panel draws its search field.
        if let Some(id) = self.connection_search_navigation(ctx) {
            action = Some(Action::Select(id));
            keyboard_selection = Some(id);
        }
        if keyboard_selection.is_none()
            && self.connection_manager.pending_delete.is_none()
            && ctx.memory(|m| m.has_focus(egui::Id::new("connection-search")))
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| {
                input.modifiers.is_none()
                    && input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
            })
        {
            let manager = &self.connection_manager;
            keyboard_connect = manager.draft.as_ref().is_some_and(|draft| {
                self.prefs
                    .saved_connections
                    .matching_profiles(&manager.search)
                    .contains(&draft.id)
                    && (!manager.search.trim().is_empty() || !manager.collapsed(draft.group))
            });
        }
        // With nothing saved the welcome screen has the manager to itself.
        let empty = self.prefs.saved_connections.profiles.is_empty()
            && self.prefs.saved_connections.groups.is_empty()
            && self.connection_manager.draft.is_none();
        // No connection is on screen: the window's title bar names the app, and
        // Settings stands in it and not a second time under the list or the tiles.
        let own_title_bar = crate::title_bar::own(ctx);
        if own_title_bar {
            crate::title_bar::show(ctx, |ui, bar| {
                bar.caption(ui, "Rustable");
                let area = bar.rect();
                let item = crate::title_bar::ITEM;
                let place = egui::Rect::from_min_size(
                    egui::pos2(area.right() - item.x, area.center().y - item.y / 2.0),
                    item,
                );
                bar.items(ui, place, |ui| {
                    let settings = crate::icons::button(ui, "sliders-horizontal", item, false)
                        .on_hover_text("Settings");
                    // The shared icon button names this icon "Options"; here it is Settings.
                    settings.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            "Settings",
                        )
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(egui::Id::new("connection-settings-button"), settings.rect)
                    });
                    egui::Popup::menu(&settings).show(|ui| {
                        if empty {
                            // Nothing else on the welcome screen leads to it.
                            if ui.button("New group").clicked() {
                                action = Some(Action::AddGroup);
                                ui.close();
                            }
                            ui.separator();
                        }
                        #[cfg(unix)]
                        if self.matrix_connector_available() {
                            if self.matrix_connection_button(ui) {
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui.button("Settings…").clicked() {
                            self.settings_open = true;
                            ui.close();
                        }
                        if crate::title_bar::system_item(ui, &mut self.prefs.system_title_bar) {
                            self.shared_preferences_dirty = true;
                        }
                    });
                });
            });
        }
        if !empty {
            // The saved connections: a column the height of the manager at its left
            // edge, which is the strip's right edge when connections are open.
            let list = egui::SidePanel::left("saved-connections")
                .resizable(false)
                .exact_width(connection_list_width(ctx.available_rect().width()))
                .frame(egui::Frame::side_top_panel(&ctx.style()).inner_margin(12))
                .show(ctx, |ui| {
                    manager_style(ui);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let search_width = (ui.available_width() - 34.0).max(0.0);
                        ui.allocate_ui_with_layout(egui::vec2(search_width, 28.0), egui::Layout::top_down(egui::Align::Min), |ui| { crate::controls::search_field(ui, egui::Id::new("connection-search"), "Search connections…", &mut self.connection_manager.search); });
                        let options = list_icon_button(ui, "arrow-up-down", "List options");
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("connection-list-options-button"), options.rect));
                        egui::Popup::menu(&options).show(|ui| match connection_list_options(ui, &mut self.prefs.connection_list) {
                            Some(true) => self.connection_manager.collapsed_groups.clear(),
                            Some(false) => self.connection_manager.collapsed_groups = self.prefs.saved_connections.groups.iter().map(|group| Some(group.id)).collect(),
                            None => {}
                        });
                    });
                    ui.add_space(6.0);
                    let filtering = !self.connection_manager.search.trim().is_empty();
                    let matches = self.connection_manager.list_view.matches(&self.prefs.saved_connections, &self.connection_manager.search);
                    let visible = &matches.profiles;
                    if filtering { ui.small("Clear search to reorder connections or groups."); }
                    let footer_height = 44.0;
                    egui::ScrollArea::vertical().id_salt("saved-connection-list").auto_shrink([false, false]).max_height((ui.available_height() - footer_height).max(0.0)).show(ui, |ui| {
                        // A view of the saved order; only Custom order may be rearranged here.
                        let sections = self.connection_manager.list_view.sections(&self.prefs.saved_connections, &self.prefs.connection_list);
                        let sorted = self.prefs.connection_list.sort != ListSort::Custom;
                        let reorder = !filtering && !sorted;
                        let show_address = self.prefs.connection_list.show_address;
                        let mut previous_section = None;
                        if visible.is_empty() && filtering { ui.weak("No matching connections."); }
                        if self.prefs.saved_connections.profiles.is_empty() && !filtering {
                            ui.add_space(18.0);
                            ui.heading("Your connections");
                            ui.weak("Choose New below to add a database connection.");
                            ui.add_space(12.0);
                        }
                        for section in sections.iter() {
                            // `group_index` is the position in the saved order, which Move up and Move down edit.
                            let (group_id, group_index, members) = (section.group, section.group_index, &section.members);
                            let name = group_id.map_or("", |_| self.prefs.saved_connections.groups[group_index].name.as_str());
                            if group_id.is_none() && members.is_empty() { continue; }
                            if filtering && !group_id.is_some_and(|id| matches.groups.contains(&id))
                                && !members.iter().any(|index| visible.contains(&self.prefs.saved_connections.profiles[*index].id)) { continue; }
                            let collapsed = self.connection_manager.collapsed(group_id) && !filtering;
                            // Connections with no group have no heading: a divider sets them apart.
                            if previous_section.is_some_and(|ungrouped: bool| ungrouped != group_id.is_none()) {
                                ui.separator();
                                ui.add_space(6.0);
                            }
                            previous_section = Some(group_id.is_none());
                            if group_id.is_some() {
                            let editing = self.connection_manager.rename_group.as_ref().is_some_and(|(id, _)| Some(*id) == group_id);
                            let group_selected = self.connection_manager.selection == Some(ListSelection::Group(group_id));
                            let frame = egui::Frame::new()
                                .fill(if group_selected { ui.visuals().selection.bg_fill } else { Color32::TRANSPARENT })
                                .corner_radius(8.0)
                                .inner_margin(egui::Margin { left: 40, right: 36, top: 8, bottom: 8 });
                            let hover_fill = ui.painter().add(egui::Shape::Noop);
                            let header = frame.show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                let foreground = connection_title_color(ui, group_selected);
                                ui.visuals_mut().override_text_color = Some(foreground);
                                if editing {
                                    let (id, value) = self.connection_manager.rename_group.as_mut().unwrap();
                                    let response = ui.add(TextEdit::singleline(value).id(egui::Id::new(("rename-connection-group", id.0))).desired_width(ui.available_width()));
                                    if self.connection_manager.focus_group_name {
                                        self.connection_manager.focus_group_name = false;
                                        response.request_focus();
                                        response.scroll_to_me(Some(egui::Align::Center));
                                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                                            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(value.chars().count()))));
                                            state.store(ui.ctx(), response.id);
                                        }
                                    }
                                    let escape = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                                    let enter = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                                    if escape { self.connection_manager.rename_group = None; response.surrender_focus(); }
                                    else if enter || response.lost_focus() {
                                        action = Some(Action::RenameGroup(*id, value.clone()));
                                    }
                                    response
                                } else if let Some(id) = group_id.filter(|_| reorder) {
                                    ui.dnd_drag_source(egui::Id::new(("connection-group", id.0)), Drag::Group(id), |ui| ui.add(egui::Label::new(RichText::new(name).font(egui::FontId::new(14.0, egui::TextStyle::Heading.resolve(ui.style()).family))).truncate())).response
                                } else { ui.add(egui::Label::new(RichText::new(name).font(egui::FontId::new(14.0, egui::TextStyle::Heading.resolve(ui.style()).family))).truncate()) }

                            });
                            if header.response.contains_pointer() && egui::DragAndDrop::has_payload_of_type::<Drag>(ui.ctx()) {
                                ui.painter().rect_stroke(header.response.rect, 4.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
                            }
                            let dropped = header.response.dnd_release_payload::<Drag>();
                            if let Some(dropped) = dropped.filter(|_| reorder) {
                                match *dropped {
                                    Drag::Profile(id) => action = Some(Action::Move(id, group_id, usize::MAX)),
                                    Drag::Group(id) => action = Some(Action::MoveGroup(id, group_index)),
                                }
                            }
                            // One icon slot: the folder, or the disclosure chevron under the pointer.
                            let hovered = !editing && header.response.contains_pointer();
                            if hovered && !group_selected {
                                ui.painter().set(hover_fill, egui::Shape::rect_filled(header.response.rect, 8.0, ui.visuals().widgets.hovered.weak_bg_fill));
                            }
                            let icon = egui::pos2(header.response.rect.left() + 20.0, header.response.rect.center().y);
                            let icon_color = if group_selected { ui.visuals().selection.stroke.color } else { ui.visuals().weak_text_color() };
                            if hovered && !filtering {
                                ui.painter().rect_filled(egui::Rect::from_center_size(icon, egui::Vec2::splat(22.0)), 6.0, ui.visuals().widgets.hovered.bg_fill);
                                crate::icons::paint(ui.painter(), icon, if collapsed { "chevron-right" } else { "chevron-down" }, 14.0, icon_color);
                            } else {
                                crate::icons::paint(ui.painter(), icon, "folder", 20.0, icon_color);
                            }
                            if !editing {
                            ui.painter().text(egui::pos2(header.response.rect.right() - 12.0, header.response.rect.center().y), egui::Align2::RIGHT_CENTER, members.len().to_string(), egui::FontId::proportional(12.0), icon_color);
                            let heading_response = header.inner.interact(egui::Sense::click()) | header.response.interact(egui::Sense::click());
                            if heading_response.clicked() || heading_response.secondary_clicked() {
                                heading_response.request_focus();
                                self.connection_manager.selection = Some(ListSelection::Group(group_id));
                            }
                            let disclosure_clicked = heading_response.clicked() && heading_response.interact_pointer_pos()
                                .is_some_and(|pos| pos.x < header.response.rect.left() + 36.0);
                            // The chevron is an icon-only action: it says what a click does.
                            if hovered && !filtering && ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| pos.x < header.response.rect.left() + 36.0) {
                                heading_response.clone().on_hover_text(if collapsed { "Expand group" } else { "Collapse group" });
                            }
                            if !filtering && (disclosure_clicked || heading_response.double_clicked()) {
                                if collapsed { self.connection_manager.collapsed_groups.remove(&group_id); } else { self.connection_manager.collapsed_groups.insert(group_id); }
                            }
                            if let Some(id) = group_id {
                                connection_menu(&heading_response, heading_response.has_focus()).show(|ui| {
                                    ui.add_enabled_ui(!filtering, |ui| {
                                        let index = group_index;
                                        if connection_reorder_action(ui, index > 0, sorted, "Move up").clicked() { action = Some(Action::MoveGroup(id, index - 1)); ui.close(); }
                                        if connection_reorder_action(ui, index + 1 < self.prefs.saved_connections.groups.len(), sorted, "Move down").clicked() { action = Some(Action::MoveGroup(id, index + 1)); ui.close(); }
                                    });
                                    ui.separator();
                                    if connection_menu_action(ui, true, "Rename group").clicked() { self.connection_manager.rename_group = Some((id, name.to_owned())); self.connection_manager.focus_group_name = true; ui.close(); }
                                    #[cfg(not(target_arch = "wasm32"))]
                                    if ui.add_enabled(self.connection_manager.transfer.is_none(), egui::Button::new("Export group…")).on_disabled_hover_text(TRANSFER_BUSY).clicked() { export = Some(Some(id)); ui.close(); }
                                    if ui.button("Delete group · keep connections").clicked() { action = Some(Action::DeleteGroup(id)); ui.close(); }
                                });
                            }
                            }
                            }
                            if collapsed { continue; }
                            egui::Frame::new()
                                .inner_margin(egui::Margin { left: if group_id.is_some() { 24 } else { 0 }, right: 0, top: 0, bottom: 0 })
                                .show(ui, |ui| {
                            for (index, profile) in members.iter().map(|index| &self.prefs.saved_connections.profiles[*index]).enumerate() {
                                if !visible.contains(&profile.id) { continue; }
                                let selected = self.connection_manager.selection
                                    .or_else(|| self.connection_manager.draft.as_ref().map(|draft| ListSelection::Profile(draft.id)))
                                    == Some(ListSelection::Profile(profile.id));
                                let render_row = |ui: &mut egui::Ui| connection_row(ui, profile, selected, show_address, 0.0);
                                let response = if reorder { ui.dnd_drag_source(egui::Id::new(("saved-connection", profile.id.0)), Drag::Profile(profile.id), render_row) } else { ui.scope(render_row) };
                                let (inner, hover) = response.inner;
                                let row_response = response.response.interact(egui::Sense::click()) | inner.clone();
                                if let Some(hover) = hover { row_response.clone().on_hover_text(hover); }
                                if inner.clicked() || row_response.clicked() { row_response.request_focus(); action = Some(Action::Select(profile.id)); }
                                if row_response.double_clicked() {
                                    if selected && self.connection_manager.draft.as_ref().is_some_and(|draft| draft.id == profile.id) {
                                        keyboard_connect = true;
                                    } else if self.pending.is_none() {
                                        // Both native clicks can arrive before selection is rendered.
                                        action = Some(Action::SelectAndOpen(profile.id));
                                    }
                                }
                                if row_response.secondary_clicked() {
                                    row_response.request_focus();
                                    self.connection_manager.selection = Some(ListSelection::Profile(profile.id));
                                }
                                if reorder && let Some(dropped) = response.response.dnd_release_payload::<Drag>()
                                    && let Drag::Profile(id) = *dropped {
                                    let after = ui.input(|input| input.pointer.interact_pos()).is_some_and(|pos| pos.y > response.response.rect.center().y);
                                    let old = self.prefs.saved_connections.in_group(group_id).position(|profile| profile.id == id);
                                    let mut target = index + usize::from(after);
                                    if old.is_some_and(|old| old < target) { target = target.saturating_sub(1); }
                                    action = Some(Action::Move(id, group_id, target));
                                }
                                if self.connection_manager.scroll_to_profile == Some(profile.id) {
                                    row_response.scroll_to_me(Some(egui::Align::Center));
                                    self.connection_manager.scroll_to_profile = None;
                                }
                                let keyboard_menu = row_response.has_focus() || (selected && ctx.memory(|m| m.has_focus(egui::Id::new("connection-search"))));
                                connection_menu(&row_response, keyboard_menu).show(|ui| {
                                    ui.add_enabled_ui(!filtering, |ui| {
                                        if connection_reorder_action(ui, index > 0, sorted, "Move up").clicked() { action = Some(Action::Move(profile.id, group_id, index - 1)); ui.close(); }
                                        if connection_reorder_action(ui, index + 1 < members.len(), sorted, "Move down").clicked() { action = Some(Action::Move(profile.id, group_id, index + 1)); ui.close(); }
                                        let destinations = group_id.is_some() || !self.prefs.saved_connections.groups.is_empty();
                                        let move_button = connection_menu_action(ui, destinations, "Move to group ⏵");
                                        if move_button.clicked() && move_button.has_focus() {
                                            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("connection-destination-needs-focus"), true));
                                        }
                                        egui::containers::menu::SubMenu::default().show(ui, &move_button, |ui| {
                                            if connection_destination_action(ui, group_id.is_some(), "Ungrouped").clicked() { action = Some(Action::Move(profile.id, None, usize::MAX)); ui.close(); }
                                            for group in &self.prefs.saved_connections.groups {
                                                ui.push_id(group.id, |ui| {
                                                    if connection_destination_action(ui, group_id != Some(group.id), &group.name).clicked() { action = Some(Action::Move(profile.id, Some(group.id), usize::MAX)); ui.close(); }
                                                });
                                            }
                                        });
                                    });
                                    ui.separator();
                                    if connection_menu_action(ui, true, "Duplicate").clicked() { action = Some(Action::Duplicate(profile.id)); ui.close(); }
                                    if ui.button("Remove saved connection").clicked() { action = Some(Action::RequestDelete(profile.id)); ui.close(); }
                                });
                            }
                            });
                            ui.add_space(6.0);
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                    // As tall as the Settings button, so New sits on its centre line.
                    ui.set_min_height(28.0);
                    let new_menu = crate::controls::new_button(ui, NEW_MENU, true);
                    egui::Popup::menu(&new_menu).show(|ui| {
                    if ui.button("New connection").clicked() {
                        if self.connection_manager.dirty(&self.prefs.saved_connections) {
                            self.connection_manager.error = Some("Save or discard the connection form before adding another.".into());
                        } else {
                            self.connection_manager.new_connection = Some(crate::connector_picker::Picker::default());
                        }
                        ui.close();
                    }
                    if ui.button("New group").clicked() { action = Some(Action::AddGroup); ui.close(); }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                    ui.separator();
                    ui.menu_button("Import…", |ui| {
                        if ui.add_enabled(self.connection_manager.transfer.is_none(), egui::Button::new("Rustable file…")).on_disabled_hover_text(TRANSFER_BUSY).clicked() { import_file = true; ui.close(); }
                        if ui.button("From TablePro…").clicked() {
                            self.connection_manager.tableplus_import = Some(crate::tableplus_import::Dialog::pick_source(ctx.clone(), true));
                            ui.close();
                        }
                        if ui.button("From TablePlus…").clicked() {
                            self.connection_manager.tableplus_import = Some(crate::tableplus_import::Dialog::pick(ctx.clone()));
                            ui.close();
                        }
                    });
                    if ui.add_enabled(self.connection_manager.transfer.is_none(), egui::Button::new("Export…")).on_disabled_hover_text(TRANSFER_BUSY).clicked() { export = Some(None); ui.close(); }
                    }
                    });
                    if !own_title_bar {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let settings = list_icon_button(ui, "sliders-horizontal", "Settings");
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("connection-settings-button"), settings.rect));
                        egui::Popup::menu(&settings).show(|ui| {
                            #[cfg(unix)]
                            if self.matrix_connector_available() {
                                if self.matrix_connection_button(ui) { ui.close(); }
                                ui.separator();
                            }
                            if ui.button("Settings…").clicked() { self.settings_open = true; ui.close(); }
                            if crate::title_bar::system_item(ui, &mut self.prefs.system_title_bar) { self.shared_preferences_dirty = true; }
                        });
                    });
                    }
                    });
                });
            #[cfg(test)]
            ctx.data_mut(|data| {
                data.insert_temp(
                    egui::Id::new("connection-list-geometry"),
                    list.response.rect,
                )
            });
            #[cfg(not(test))]
            let _ = list;
        }
        // What the list leaves of the manager: an empty state is centred in it.
        let area = ctx.available_rect();
        let panel = egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(egui::Margin { left: 8, right: 8, top: if empty { 8 } else { 20 }, bottom: 8 }))
            .show(ctx, |ui| {
                // Centred in what the list leaves. The welcome screen keeps its width,
                // and the form the width it had beside the list in a wide window.
                let mut content = ui.available_rect_before_wrap();
                let width = content.width().min(if empty { 1000.0 } else { FORM_MAX_WIDTH });
                content.min.x += (content.width() - width) * 0.5;
                content.max.x = content.min.x + width;
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                manager_style(ui);
                let show_toolbar = can_return || cfg!(any(target_arch = "wasm32", feature = "qa"));
                #[cfg(not(target_arch = "wasm32"))]
                let waiting = self.connection_manager.transfer.is_some();
                #[cfg(target_arch = "wasm32")]
                let waiting = false;
                if waiting {
                    connection_notice(ui, "Waiting for the file dialog…", false);
                    ui.add_space(8.0);
                } else if let Some(notice) = &self.connection_manager.import_notice {
                    if connection_notice(ui, notice, true) { self.connection_manager.import_notice = None; }
                    ui.add_space(8.0);
                }
                if show_toolbar {
                ui.horizontal(|ui| {
                    if can_return && ui.button("Back to database").clicked() {
                        self.connections = false;
                    }
                    #[cfg(any(target_arch = "wasm32", feature = "qa"))]
                    if ui.add_enabled(self.pending.is_none(), egui::Button::new("Studio demo")).clicked() {
                        #[cfg(not(target_arch = "wasm32"))]
                        self.window_requests.push(crate::session_windows::WindowRequest { title: "Studio demo".into(), recover_sql: false, identity: None, connection: crate::session_windows::WindowConnection::Demo });
                        #[cfg(target_arch = "wasm32")]
                        { self.redis_demo_active = false; self.connections = false; }

                    }
                    #[cfg(target_arch = "wasm32")]
                    if ui.add_enabled(self.pending.is_none(), egui::Button::new("Redis demo")).clicked() {
                        if self.redis_workspace.is_none() {
                            self.redis_workspace = Some(crate::redis_workspace::Workspace::new(Default::default(), String::new(), ctx.clone()));
                        }
                        self.redis_demo_active = true;
                        self.connections = false;
                    }
                });
                }
                if show_toolbar { ui.separator(); }
                if empty {
                    // One block at the optical centre of the window: the mark, the heading,
                    // the engines in rows of four and a row of quiet buttons. A window too
                    // narrow for four tiles takes two to a row, and one too short scrolls.
                    use crate::connector_catalog::Connector;
                    let gap = 10.0;
                    let columns = match ((ui.available_width() + gap) / (Connector::TILE_SIZE.x + gap)) as usize { 0 | 1 => 1, 2 | 3 => 2, _ => 4 };
                    let rows = WELCOME_ENGINES.len().div_ceil(columns);
                    let tiles_height = rows as f32 * Connector::TILE_SIZE.y + (rows - 1) as f32 * gap;
                    let all_types = format!("All {} connection types…", Connector::ALL.len());
                    let button_width = |ui: &egui::Ui, label: &str| ui.painter().layout_no_wrap(label.to_owned(), egui::TextStyle::Button.resolve(ui.style()), Color32::PLACEHOLDER).size().x + 2.0 * ui.spacing().button_padding.x;
                    // The Settings button ends the row, a square as tall as the text buttons.
                    let button_height = (ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y);
                    let buttons = egui::vec2(button_width(ui, &all_types) + 8.0 + if cfg!(target_arch = "wasm32") { 0.0 } else { button_width(ui, "Import…") + 8.0 } + button_height - if own_title_bar { 8.0 + button_height } else { 0.0 }, button_height);
                    let heading = egui::FontId::new(WELCOME_HEADING, egui::TextStyle::Heading.resolve(ui.style()).family);
                    let line = egui::FontId::new(WELCOME_LINE, egui::TextStyle::Body.resolve(ui.style()).family);
                    let height = WELCOME_MARK + 20.0 + ui.fonts_mut(|fonts| fonts.row_height(&heading) + 14.0 + fonts.row_height(&line)) + 30.0 + tiles_height + 28.0 + buttons.y;
                    let above = (optical_top(area, height) - ui.cursor().top()).max(0.0);
                    egui::ScrollArea::vertical().id_salt("welcome").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(above);
                    let block = ui.vertical_centered(|ui| {
                        let (mark, _) = ui.allocate_exact_size(egui::Vec2::splat(WELCOME_MARK), egui::Sense::hover());
                        egui::Image::new(egui::include_image!("../assets/rustable-mark.svg")).paint_at(ui, mark);
                        ui.add_space(20.0);
                        ui.label(RichText::new("Welcome to Rustable").font(heading));
                        ui.add_space(14.0);
                        ui.label(RichText::new("Choose a database to create your first connection.").font(line).weak());
                        ui.add_space(30.0 - gap);
                        for row in WELCOME_ENGINES.chunks(columns) {
                            ui.add_space(gap);
                            let width = row.len() as f32 * Connector::TILE_SIZE.x + (row.len() - 1) as f32 * gap;
                            ui.allocate_ui_with_layout(egui::vec2(width, Connector::TILE_SIZE.y), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &(connector, label) in row {
                                    if connector.tile(ui, label, false).clicked() { action = connector_action(connector); }
                                }
                            });
                        }
                        ui.add_space(28.0);
                        ui.allocate_ui_with_layout(buttons, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if ui.button(all_types).clicked() { self.connection_manager.new_connection = Some(crate::connector_picker::Picker::default()); }
                            #[cfg(not(target_arch = "wasm32"))]
                            ui.menu_button("Import…", |ui| {
                                if ui.add_enabled(self.connection_manager.transfer.is_none(), egui::Button::new("Rustable file…")).on_disabled_hover_text(TRANSFER_BUSY).clicked() { import_file = true; ui.close(); }
                                if ui.button("From TablePro…").clicked() {
                                    self.connection_manager.tableplus_import = Some(crate::tableplus_import::Dialog::pick_source(ctx.clone(), true)); ui.close();
                                }
                                if ui.button("From TablePlus…").clicked() {
                                    self.connection_manager.tableplus_import = Some(crate::tableplus_import::Dialog::pick(ctx.clone())); ui.close();
                                }
                            });
                            // The list footer's Settings button and its menu, for want of a
                            // footer. New group joins the menu here: nothing else on this
                            // screen leads to it while no connection is saved.
                            if !own_title_bar {
                            let settings = framed_icon_button(ui, "sliders-horizontal", "Settings", button_height);
                            #[cfg(test)]
                            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("connection-settings-button"), settings.rect));
                            egui::Popup::menu(&settings).show(|ui| {
                                if ui.button("New group").clicked() { action = Some(Action::AddGroup); ui.close(); }
                                ui.separator();
                                #[cfg(unix)]
                                if self.matrix_connector_available() && self.matrix_connection_button(ui) { ui.close(); }
                                if ui.button("Settings…").clicked() { self.settings_open = true; ui.close(); }
                                if crate::title_bar::system_item(ui, &mut self.prefs.system_title_bar) { self.shared_preferences_dirty = true; }
                            });
                            }
                        });
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("welcome-geometry"), block.response.rect));
                    #[cfg(not(test))]
                    let _ = block;
                    });
                    return;
                }
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                    let Some(draft) = &mut self.connection_manager.draft else {
                        // One block at the optical centre of what the list leaves. Only
                        // this empty state is centred: a form starts at the top.
                        let spacing = ui.spacing().item_spacing.y;
                        let button = (ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y);
                        let height = ui.text_style_height(&egui::TextStyle::Heading) + spacing + 8.0 + ui.text_style_height(&egui::TextStyle::Body) + spacing + 16.0 + button;
                        ui.add_space((optical_top(area, height) - ui.cursor().top()).max(0.0));
                        let block = ui.vertical_centered(|ui| {
                            ui.heading("Select a connection");
                            ui.add_space(8.0);
                            ui.weak("Choose a connection on the left to view its settings.");
                            ui.add_space(16.0);
                            if ui.button("New connection").clicked() {
                                self.connection_manager.new_connection = Some(crate::connector_picker::Picker::default());
                            }
                        });
                        #[cfg(test)]
                        ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("connection-empty-geometry"), block.response.rect));
                        #[cfg(not(test))]
                        let _ = block;
                        return;
                    };
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                    ui.spacing_mut().scroll.floating = false;
                    ui.spacing_mut().scroll.bar_inner_margin = 8.0;
                    ui.spacing_mut().interact_size.y = 28.0;
                    ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(6);
                    ui.visuals_mut().widgets.hovered.corner_radius = egui::CornerRadius::same(6);
                    let form_height = (ui.available_height() - 86.0).max(120.0);
                    let form = egui::ScrollArea::vertical().id_salt("connection-form").max_height(form_height).auto_shrink([false, true]).show(ui, |ui| {
                        let single_store = matches!(draft.connection, ConnectionKind::SingleStore(_));
                        let native_postgres = matches!(draft.connection, ConnectionKind::Postgres(_));
                        let title = format!("{} Connection", draft.connection.engine_name());
                        ui.horizontal(|ui| {
                            let engine = crate::connector_catalog::Connector::for_connection(&draft.connection);
                            egui::Frame::new().fill(Color32::from_rgb(244, 241, 234)).corner_radius(7).inner_margin(4).show(ui, |ui| {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                                engine.paint_logo(ui, rect);
                            });
                            ui.heading(title);
                        });
                        ui.add_space(8.0);
                        form_card(ui).show(ui, |ui| {
                        form_text(ui, "Name", &mut draft.name, false, None);
                        form_row(ui, "Group", |ui| {
                            egui::ComboBox::from_id_salt("profile-group").width(ui.available_width()).selected_text(draft.group.and_then(|id| self.prefs.saved_connections.groups.iter().find(|group| group.id == id)).map_or("Ungrouped", |group| group.name.as_str())).show_ui(ui, |ui| {
                                ui.selectable_value(&mut draft.group, None, "Ungrouped");
                                for group in &self.prefs.saved_connections.groups { ui.selectable_value(&mut draft.group, Some(group.id), &group.name); }
                            });
                        });
                        form_row(ui, "Environment", |ui| {
                            egui::ComboBox::from_id_salt("connection-environment").width((ui.available_width() - ui.spacing().interact_size.x - ui.spacing().item_spacing.x).max(80.0)).selected_text(&draft.environment).show_ui(ui, |ui| {
                                for name in ["Local", "Development", "Testing", "Staging", "Production"] { ui.selectable_value(&mut draft.environment, name.to_owned(), name); }
                            });
                            ui.color_edit_button_srgb(&mut draft.color).on_hover_text("Connection color");
                        });
                        });
                        ui.add_space(8.0);
                        form_card(ui).show(ui, |ui| {
                        form_section(ui, "Database");
                        if let Some(note) = connection_preview_note(&draft.connection) { ui.weak(note); }
                        match &mut draft.connection {
                            ConnectionKind::Cassandra(config) => {
                                ui.weak("Partition-key explorer · bounded, read-only CQL");
                                form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                form_text(ui, "Keyspace", &mut config.keyspace, false, Some(ProbeField::Database));
                                form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                form_row(ui, "TLS", |ui| { ui.checkbox(&mut config.tls, "Verify certificate and node identity"); });
                                if config.tls {
                                    let mut ca = (!config.ca_file.is_empty()).then(|| PathBuf::from(&config.ca_file));
                                    form_path(ui, "CA file", &mut ca, ProfileFile::Ca, &mut pick);
                                    config.ca_file = ca.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
                                    ui.weak("Certificates must include each cluster node's IP address in its subject alternative names. Custom CA replaces public roots.");
                                }
                                ui.weak("Every partition-key component is required. Selecting a table never scans it.");
                            }

                            ConnectionKind::InfluxDb(config) => {
                                use crate::influx_connection::Version;
                                ui.weak("Measurement browser, time ranges and charts · generated read-only queries");
                                form_row(ui, "Protocol", |ui| { egui::ComboBox::from_id_salt("influx-version").selected_text(config.version.label()).show_ui(ui, |ui| { for version in Version::ALL { ui.selectable_value(&mut config.version, version, version.label()); } }); });
                                form_text(ui, "Endpoint", &mut config.endpoint, false, Some(ProbeField::Host));
                                form_text(ui, if config.version == Version::V2Flux { "Bucket" } else { "Database" }, &mut config.database, false, Some(ProbeField::Database));
                                if config.version == Version::V2Flux { form_text(ui, "Organization", &mut config.organization, false, None); }
                                if config.version == Version::V1InfluxQl { form_text(ui, "User", &mut config.username, false, Some(ProbeField::User)); }
                                if form_text(ui, if config.version == Version::V1InfluxQl { "Password" } else { "Token" }, &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.weak("Choose the protocol your deployment exposes. Arbitrary Flux scripts are not executed by the explorer.");
                            }

                            ConnectionKind::DuckDb(config) => {
                                ui.weak("Embedded analytical SQL · local database file");
                                let mut path = config.path.to_string_lossy().into_owned();
                                if form_text(ui, "File", &mut path, false, Some(ProbeField::File)) { config.path = path.into(); }
                                form_row(ui, "", |ui| { if ui.button("Choose file…").clicked() { pick = Some(ProfileFile::DuckDb); } });
                                ui.checkbox(&mut config.read_only, "Open database read-only");
                                ui.checkbox(&mut config.external_access, "Allow queries to read external files and URLs");
                                ui.weak("Extensions are not installed automatically. External access is disabled by default. Use :memory: for a temporary database.");
                            }
                            ConnectionKind::Warehouse(config) => {
                                use crate::cloud_warehouse_connection::{Engine, TokenKind};
                                form_text(ui, "Endpoint", &mut config.endpoint, false, Some(ProbeField::Host));
                                if config.engine == Engine::BigQuery {
                                    form_text(ui, "Project", &mut config.project, false, None);
                                    form_text(ui, "Dataset", &mut config.database, false, Some(ProbeField::Database));
                                    form_text(ui, "Location", &mut config.location, false, None);
                                    ui.weak("Queries and table browsing can incur charges. Browsing requires a billed-byte limit; LIMIT does not cap bytes scanned.");
                                    let mut bounded = config.maximum_bytes_billed.is_some();
                                    if ui.checkbox(&mut bounded, "Limit billed bytes per query").changed() { config.maximum_bytes_billed = bounded.then_some(1_073_741_824); }
                                    if let Some(bytes) = &mut config.maximum_bytes_billed { form_row(ui, "Maximum bytes", |ui| { ui.add(egui::DragValue::new(&mut *bytes).range(1..=u64::MAX).speed(1048576.0)); let mut value = *bytes as f64; let mut unit = "B"; for next in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] { if value < 1024.0 { break; } value /= 1024.0; unit = next; } ui.weak(format!("{value:.2} {unit}")); }); }
                                } else {
                                    form_text(ui, "Database", &mut config.database, false, Some(ProbeField::Database));
                                    form_text(ui, "Schema", &mut config.schema, false, None);
                                    form_text(ui, "Warehouse", &mut config.warehouse, false, None);
                                    form_text(ui, "Role", &mut config.role, false, None);
                                    form_row(ui, "Token type", |ui| { egui::ComboBox::from_id_salt("warehouse-token").selected_text(match config.token_kind { TokenKind::OAuth => "OAuth access token", TokenKind::PersonalAccessToken => "Personal access token" }).show_ui(ui, |ui| { ui.selectable_value(&mut config.token_kind, TokenKind::OAuth, "OAuth access token"); ui.selectable_value(&mut config.token_kind, TokenKind::PersonalAccessToken, "Personal access token"); }); });
                                }
                                if form_text(ui, "Access token", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.weak("Tokens are stored in your system keychain. Replace expired tokens here; automatic sign-in refresh is not yet available.");
                            }

                            ConnectionKind::DynamoDb(config) => {
                                ui.weak("Key queries and item browser · reviewed create, edit and delete · explicit Query and Scan modes");
                                form_text(ui, "Region", &mut config.region, false, Some(ProbeField::Host));
                                if aws_auth_form(ui, &mut config.authentication, &mut self.connection_manager.password) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.collapsing("Advanced", |ui| { form_text(ui, "Endpoint", &mut config.endpoint, false, None); ui.weak("Leave empty for the regional AWS endpoint. Local emulator endpoints can use HTTP."); });
                            }

                            ConnectionKind::Jdbc(config) => {
                                use crate::jdbc_connection::Engine;
                                ui.weak("SQL editor and table browser · JDBC connection");
                                form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                if config.engine == Engine::Dameng {
                                    form_text_hint(ui, "Schema", &mut config.schema, false, None, "Defaults to uppercase username");
                                } else {
                                    form_text(ui, if config.engine == Engine::Oracle { "Service name" } else { "Database" }, &mut config.database, false, Some(ProbeField::Database));
                                    form_text(ui, "Schema", &mut config.schema, false, None);
                                }
                                form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                if config.engine == Engine::Dameng {
                                    ui.weak("No JDBC TLS. Use 127.0.0.1 for a local database or a verified SSH tunnel.");
                                } else {
                                    ui.checkbox(&mut config.tls, "Verify server TLS identity");
                                    ui.weak("TLS is required for remote servers. Plaintext is limited to local test databases.");
                                }
                                ui.collapsing("JDBC runtime", |ui| {
                                    ui.weak("Bundled Java and drivers are used when available. Set absolute paths to use your own Java 21 runtime or JDBC drivers.");
                                    jdbc_runtime_path(ui, "Java executable", &mut config.java_path, ProfileFile::JavaExecutable, &mut pick);
                                    jdbc_runtime_path(ui, "Bridge JAR", &mut config.bridge_jar, ProfileFile::JdbcBridge, &mut pick);
                                    jdbc_runtime_path(ui, "Driver JAR", &mut config.driver_jar, ProfileFile::JdbcDriver, &mut pick);
                                });
                                ui.weak("Safe mode uses server read-only transactions. Grid editing and explicit transaction sessions are not available yet.");
                            }

                            ConnectionKind::SqlServer(config) => {
                                ui.weak("T-SQL editor and tables · SQL Server authentication");
                                form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                form_text(ui, "Database", &mut config.database, false, Some(ProbeField::Database));
                                form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                form_path(ui, "CA file", &mut config.root_certificate, ProfileFile::Ca, &mut pick);
                                ui.weak("TLS is required and verifies server identity. Windows integrated authentication is not available yet.");
                                ui.weak("Grid editing is not yet available. Use the T-SQL editor for changes.");
                            }

                            ConnectionKind::Athena(config) => {
                                ui.weak("SQL queries run as Athena jobs. Scanned data can incur AWS charges; LIMIT does not cap bytes scanned.");
                                form_text(ui, "Region", &mut config.aws.region, false, Some(ProbeField::Host));
                                form_text(ui, "Catalog", &mut config.catalog, false, None);
                                form_text(ui, "Database", &mut config.database, false, Some(ProbeField::Database));
                                form_text(ui, "Workgroup", &mut config.workgroup, false, None);
                                form_text(ui, "Results S3 URL", &mut config.output_location, false, None);
                                ui.weak("Leave results URL empty to use the workgroup's storage and encryption settings.");
                                if aws_auth_form(ui, &mut config.aws.authentication, &mut self.connection_manager.password) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.collapsing("Advanced", |ui| {
                                    form_text(ui, "Endpoint", &mut config.aws.endpoint, false, None);
                                    ui.weak("Leave empty for the regional AWS endpoint.");
                                    let mut reuse = config.reuse_minutes.is_some();
                                    if ui.checkbox(&mut reuse, "Reuse previous results").changed() { config.reuse_minutes = reuse.then_some(60); }
                                    if let Some(minutes) = &mut config.reuse_minutes { form_row(ui, "Maximum age", |ui| { ui.add(egui::DragValue::new(minutes).range(1..=10080).suffix(" min")); }); ui.weak("Reused results may not reflect recent data changes."); }
                                });
                            }

                            ConnectionKind::Service(config) => {
                                use crate::service_connection::Engine;
                                ui.weak("SQL editor and tables · desktop only");
                                ui.weak("One statement per request. Grid editing and explicit transactions are not available yet.");
                                form_text(ui, "Endpoint", &mut config.endpoint, false, Some(ProbeField::Host));
                                if config.engine == Engine::CloudflareD1 {
                                    form_text(ui, "Account ID", &mut config.account_id, false, None);
                                    form_text(ui, "Database ID", &mut config.database, false, Some(ProbeField::Database));
                                } else if config.engine == Engine::ClickHouse {
                                    form_text(ui, "Database", &mut config.database, false, Some(ProbeField::Database));
                                    form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                }
                                let label = if config.engine == Engine::ClickHouse { "Password" } else { "API token" };
                                if form_text(ui, label, &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.weak("HTTPS verifies the server identity. Credentials are stored in your system keychain.");
                            }
                            ConnectionKind::Document(config) => {
                                use crate::document_connection::{Engine, Authentication};
                                ui.weak("Document browser and JSON queries · desktop only");
                                form_text(ui, "Endpoint", &mut config.endpoint, false, Some(ProbeField::Host));
                                if config.engine == Engine::MongoDb {
                                    form_text(ui, "Database", &mut config.database, false, Some(ProbeField::Database));
                                }
                                form_row(ui, "Authentication", |ui| {
                                    egui::ComboBox::from_id_salt("document-auth").selected_text(match config.authentication { Authentication::None => "None", Authentication::Password => "Username and password", Authentication::ApiKey => "API key" }).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut config.authentication, Authentication::None, "None");
                                        ui.selectable_value(&mut config.authentication, Authentication::Password, "Username and password");
                                        if config.engine == Engine::Elasticsearch { ui.selectable_value(&mut config.authentication, Authentication::ApiKey, "API key"); }
                                    });
                                });
                                if config.authentication == Authentication::Password {
                                    form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                    if config.engine == Engine::MongoDb { form_text(ui, "Auth database", &mut config.auth_database, false, None); }
                                }
                                if config.authentication != Authentication::None && form_text(ui, if config.authentication == Authentication::ApiKey { "API key" } else { "Password" }, &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                ui.weak("Use the authentication fields for credentials; do not include them in the endpoint.");
                            }
                            ConnectionKind::Redis(config) => {
                                ui.weak("Redis · key browser and command editor · desktop only");
                                let mut deployment = if config.sentinel.is_some() { 2 } else { u8::from(config.cluster) };
                                form_row(ui, "Deployment", |ui| {
                                    egui::ComboBox::from_id_salt("redis-deployment").width(ui.available_width()).selected_text(["Standalone", "Cluster", "Sentinel"][deployment as usize]).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut deployment, 0, "Standalone");
                                        ui.selectable_value(&mut deployment, 1, "Cluster");
                                        ui.selectable_value(&mut deployment, 2, "Sentinel");
                                    });
                                });
                                config.cluster = deployment == 1;
                                if deployment == 2 {
                                    let sentinel = config.sentinel.get_or_insert_with(Default::default);
                                    ports_valid &= ui.push_id("sentinel-discovery", |ui| sentinel_form(ui, sentinel, &mut self.connection_manager.sentinel_password, &mut self.connection_manager.sentinel_password_revision, self.connection_manager.generation, &mut pick)).inner;
                                    form_section(ui, "Primary database");
                                    ui.weak("Connects to the primary discovered by Sentinel.");
                                } else {
                                    config.sentinel = None;
                                    if config.cluster { config.database = 0; ui.weak("Scans all primary nodes. Atomic multi-key operations require matching hash slots."); }
                                    form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                    ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                    if config.cluster { ports_valid &= cluster_seeds_form(ui, &mut config.cluster_seeds, self.connection_manager.generation); }
                                }
                                status_row(ui, "Database", Some(ProbeField::Database), |ui| { ui.add_enabled_ui(!config.cluster, |ui| {ui.add_sized([92.0, 28.0], egui::DragValue::new(&mut config.database).range(0..=u32::MAX));}); });
                                form_text(ui, "User", &mut config.username, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                status_row(ui, "TLS", Some(ProbeField::Tls), |ui| { redis_tls_picker(ui, &mut config.tls, &mut config.verify_tls); });
                                form_path(ui, "CA file", &mut config.root_certificate, ProfileFile::Ca, &mut pick);
                                redis_identity_form(ui, &mut config.client_certificate, &mut config.client_key, false, &mut pick);
                                ports_valid &= redis_port_forwards_form(ui, &mut config.port_forwards, self.connection_manager.generation);
                                ports_valid &= ssh_form(ui, &mut config.ssh, self.connection_manager.generation, &mut pick);
                                form_row(ui, "Connect timeout", |ui| { let mut seconds = config.connect_timeout.as_secs_f64(); if ui.add_sized([92.0, 28.0], egui::DragValue::new(&mut seconds).range(0.1..=300.0).speed(0.1).suffix(" s")).changed() { config.connect_timeout = std::time::Duration::from_secs_f64(seconds); } });
                                form_row(ui, "Read timeout", |ui| { let mut seconds = config.read_timeout.as_secs_f64(); if ui.add_sized([92.0, 28.0], egui::DragValue::new(&mut seconds).range(0.1..=300.0).speed(0.1).suffix(" s")).changed() { config.read_timeout = std::time::Duration::from_secs_f64(seconds); } });
                            }

                            ConnectionKind::SQLite { path } => {
                                status_row(ui, "SQLite file", Some(ProbeField::File), |ui| {
                                    ui.add(egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy()).truncate()).on_hover_text(path.display().to_string());
                                });
                                form_row(ui, "", |ui| { if ui.button("Choose file…").clicked() { pick = Some(ProfileFile::Sqlite); } });
                            }
                            ConnectionKind::Mysql(config) | ConnectionKind::MariaDb(config) | ConnectionKind::SingleStore(config) => {
                                ui.weak(if single_store { "Experimental · SQL and read-only table browsing. Safe mode permits known read-only functions; use a read-only database account for server enforcement." } else { "Experimental · SQL, browsing, exports, CSV import and reviewed table editing available." });
                                form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                form_text_hint(ui, "Database", &mut config.database, false, Some(ProbeField::Database), PICK_DATABASE_HINT);
                                form_text(ui, "User", &mut config.user, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                status_row(ui, "TLS", Some(ProbeField::Tls), |ui| {
                                    egui::ComboBox::from_id_salt("mysql-tls").selected_text(if config.tls { "Verify full" } else { "Disabled" }).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut config.tls, true, "Verify full");
                                        ui.selectable_value(&mut config.tls, false, "Disabled (unencrypted)");
                                    });
                                });
                                form_path(ui, "CA file", &mut config.root_certificate, ProfileFile::Ca, &mut pick);
                                for (label, timeout) in [("Connect timeout", &mut config.connect_timeout), ("Read timeout", &mut config.read_timeout)] {
                                    form_row(ui, label, |ui| {
                                        let mut seconds = timeout.as_secs_f64();
                                        if ui.add_sized([92.0, 28.0], egui::DragValue::new(&mut seconds).range(0.1..=3600.0).speed(0.1).suffix(" s")).changed() {
                                            *timeout = std::time::Duration::from_secs_f64(seconds);
                                        }
                                    });
                                }
                                ports_valid &= ssh_form(ui, &mut config.ssh, self.connection_manager.generation, &mut pick);
                            }
                            ConnectionKind::Postgres(config) | ConnectionKind::PgCompatible(crate::pg_compatible::Settings { connection: config, .. }) => {
                                if ui.available_width() >= 500.0 {
                                    ui.horizontal(|ui| {
                                        let host_width = ui.available_width() - 252.0;
                                        ui.allocate_ui_with_layout(egui::vec2(host_width, 28.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                            form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                        });
                                        ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                    });
                                } else {
                                    form_text(ui, "Host", &mut config.host, false, Some(ProbeField::Host));
                                    ports_valid &= form_port(ui, &mut config.port, ProbeField::Port, self.connection_manager.generation);
                                }
                                form_text_hint(ui, "Database", &mut config.database, false, Some(ProbeField::Database), if native_postgres { PICK_DATABASE_HINT } else { "" });
                                form_text(ui, "User", &mut config.user, false, Some(ProbeField::User));
                                if form_text(ui, "Password", &mut self.connection_manager.password, true, Some(ProbeField::Password)) { self.connection_manager.password_revision = self.connection_manager.password_revision.wrapping_add(1); }
                                form_section(ui, "Security");
                                status_row(ui, "TLS", Some(ProbeField::Tls), |ui| {
                                    #[cfg(feature = "qa")]
                                    if ui.ctx().data_mut(|data| data.remove_temp::<bool>(egui::Id::new("tls-preview-open")).unwrap_or(false)) {
                                        egui::Popup::open_id(ui.ctx(), ui.make_persistent_id(egui::Id::new("profile-tls")).with("popup"));
                                    }
                                    egui::ComboBox::from_id_salt("profile-tls").height(340.0).width(ui.available_width()).selected_text(config.tls.label()).show_ui(ui, |ui| {
                                        for mode in crate::connection::PostgresTlsMode::ALL {
                                            let selected = config.tls == mode;
                                            let mut text = egui::text::LayoutJob::default();
                                            let color = if selected { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() };
                                            text.append(mode.label(), 0.0, egui::TextFormat {
                                                font_id: egui::TextStyle::Body.resolve(ui.style()), color, ..Default::default()
                                            });
                                            text.append(&format!("\n{}", mode.description()), 0.0, egui::TextFormat {
                                                font_id: egui::TextStyle::Small.resolve(ui.style()),
                                                color: if selected { color.gamma_multiply(0.8) } else { ui.visuals().weak_text_color() },
                                                ..Default::default()
                                            });
                                            // Bound the mixed-size layout to the popup's content width.
                                            text.wrap.max_width = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(1.0);
                                            let text = ui.fonts_mut(|fonts| fonts.layout_job(text));
                                            if ui.add(egui::Button::selectable(selected, text).wrap().min_size(egui::vec2(ui.available_width(), 0.0))).clicked() {
                                                config.tls = mode;
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                                ui.label(egui::RichText::new(config.tls.description()).small());
                                ports_valid &= ssh_form(ui, &mut config.ssh, self.connection_manager.generation, &mut pick);
                            }
                        }
                        });
                    });
                    #[cfg(test)]
                    ctx.data_mut(|data| data.insert_temp(egui::Id::new("connection-form-geometry"), (form.content_size, form.inner_rect)));
                    #[cfg(not(test))]
                    let _ = form;
                    ui.separator();
                    if let Some(message) = &self.connection_manager.probe_message {
                        ui.add(egui::Label::new(RichText::new(message).small()).truncate()).on_hover_text(message);
                    }
                    let has_changes = self.prefs.saved_connections.profile(draft.id) != Some(draft)
                        || self.connection_manager.saved_password_revision != Some(self.connection_manager.password_revision)
                        || self.connection_manager.sentinel_saved_password_revision != Some(self.connection_manager.sentinel_password_revision);
                    let requires_manual_aws = match &draft.connection {
                        ConnectionKind::Athena(settings) => settings.aws.authentication == crate::aws_connection::Authentication::Manual,
                        ConnectionKind::DynamoDb(settings) => settings.authentication == crate::aws_connection::Authentication::Manual,
                        _ => false,
                    };
                    let credentials_valid = !requires_manual_aws || crate::aws_credentials::decode(&self.connection_manager.password).and_then(|credentials| credentials.validate()).is_ok();
                    let valid = draft.validate().is_ok() && ports_valid && credentials_valid;
                    if !ports_valid { ui.colored_label(ui.visuals().error_fg_color, "Port must be between 1 and 65535."); }
                    let password_loading = self.connection_manager.credential_pending.iter().any(|pending| pending.generation == self.connection_manager.generation && matches!(pending.kind, CredentialKind::Read(revision) if revision == match pending.purpose { CredentialPurpose::Database => self.connection_manager.password_revision, CredentialPurpose::RedisSentinel => self.connection_manager.sentinel_password_revision }));
                    if password_loading { ui.weak("Reading saved password…"); }
                    // A saved connection is deleted from here, behind the same confirmation as the
                    // list's menu. Its edits are discarded beside Save, while there are any. A new
                    // connection has nothing saved to delete: discarding it gives the form up.
                    let saved = self.prefs.saved_connections.profile(draft.id).is_some();
                    let discard_changes = saved && has_changes;
                    let saved_note = (self.connection_manager.saved_feedback.as_ref().is_some_and(|(saved, revision)| saved == draft && *revision == self.connection_manager.password_revision && self.connection_manager.sentinel_saved_feedback_revision == Some(self.connection_manager.sentinel_password_revision))).then(|| {
                        let credentials_pending = self.connection_manager.credential_pending.iter().any(|pending| pending.id == draft.id && !matches!(pending.kind, CredentialKind::Read(_)));
                        if credentials_pending { "Connection saved · updating password…" } else { "Connection saved" }
                    });
                    let (id, note_color) = (draft.id, ui.visuals().hyperlink_color);
                    let left = |ui: &mut egui::Ui, action: &mut Option<Action>| {
                        if saved {
                            if ui.button("Delete").on_hover_text("Delete this saved connection…").clicked() { *action = Some(Action::RequestDelete(id)); }
                        } else if ui.button("Discard").clicked() { *action = Some(Action::Discard); }
                        if let Some(note) = saved_note {
                            ui.add(egui::Label::new(RichText::new(note).color(note_color)).truncate()).on_hover_text(note);
                        }
                    };
                    // A form too narrow for all of it on one row gives Delete, with the note or
                    // Discard changes, a row of their own above Save, Test and Connect.
                    let two_rows = ui.available_width() < FORM_ACTIONS_ONE_ROW && (discard_changes || saved_note.is_some());
                    if two_rows {
                        ui.horizontal(|ui| {
                            left(ui, &mut action);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if discard_changes && ui.button("Discard changes").clicked() { action = Some(Action::Discard); }
                            });
                        });
                    }
                    ui.horizontal(|ui| {
                        if !two_rows { left(ui, &mut action); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_connect = valid && !password_loading && self.pending.is_none();
                        // A double-click or Enter can come before the saved password has been read.
                        // It is kept while this form stays up, and connects once the password is in.
                        // Not if the read failed: that would connect, and save, without the password.
                        // Nor once the form is edited: a password typed in its place ends the wait
                        // for the saved one, and must not connect at its first letter.
                        let (generation, frame) = (self.connection_manager.generation, ui.ctx().cumulative_frame_nr());
                        let waiting = self.connection_manager.connect_when_loaded.take()
                            .is_some_and(|(asked, drawn)| asked == generation && drawn.saturating_add(1) >= frame);
                        if password_loading && (waiting || keyboard_connect) { self.connection_manager.connect_when_loaded = Some((generation, frame)); }
                        let keyboard_connect = keyboard_connect || (waiting && !has_changes && self.connection_manager.error.is_none());
                        if ui.add_enabled(can_connect, crate::controls::primary_button(ui, "Connect"))
                            .on_hover_text("Save and open connection · Enter from connection search").clicked()
                            || (can_connect && keyboard_connect) { action = Some(Action::Save(true)); }
                        if self.connection_manager.probe.is_some() {
                            if ui.button("Cancel test").clicked() { cancel_test = true; }
                        } else if ui.add_enabled(valid && !password_loading, egui::Button::new("Test")).clicked() { test = true; }
                        if ui.add_enabled(valid && !password_loading && has_changes, egui::Button::new("Save")).clicked() { action = Some(Action::Save(false)); }
                        if discard_changes && !two_rows && ui.button("Discard changes").clicked() { action = Some(Action::Discard); }
                        });
                    });
                    });
                });
            });
        #[cfg(test)]
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("connection-manager-geometry"),
                panel.response.rect,
            )
        });
        #[cfg(not(test))]
        let _ = panel;
        if let Some(picker) = &mut self.connection_manager.new_connection {
            let result = picker.show(ctx, connector_unavailable);
            if let Some(result) = result {
                self.connection_manager.new_connection = None;
                if let crate::connector_picker::Action::Create(connector) = result {
                    action = connector_action(connector);
                }
            }
        }
        // Typing or changing transport invalidates highlights immediately and cancels the old worker.
        self.connection_manager.poll_probe();
        if !ports_valid {
            self.connection_manager.invalidate_probe();
        }
        if cancel_test {
            self.connection_manager.invalidate_probe();
        }
        if test {
            self.connection_manager.start_probe(ctx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(request) = if import_file {
            Some(Ok(TransferRequest::Import))
        } else {
            export.map(|group| self.connection_export_request(group))
        } {
            match request {
                Ok(request) => self.start_connection_transfer(ctx, request),
                Err(error) => self.connection_manager.error = Some(error),
            }
        }
        #[cfg(target_arch = "wasm32")]
        if pick.is_some() {
            self.error = Some("Connection file selection requires the desktop app.".into());
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(field) = pick {
            let generation = self.connection_manager.generation;
            let tx = self.files_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let dialog = rfd::FileDialog::new();
                let dialog = match field {
                    ProfileFile::Sqlite => {
                        dialog.add_filter("SQLite database", &["db", "sqlite", "sqlite3"])
                    }
                    ProfileFile::JavaExecutable => dialog.set_title("Choose Java 21 executable"),
                    ProfileFile::JdbcBridge | ProfileFile::JdbcDriver => dialog
                        .set_title("Choose JDBC JAR")
                        .add_filter("Java archive", &["jar"]),
                    ProfileFile::DuckDb => dialog.add_filter("DuckDB database", &["duckdb", "db"]),
                    ProfileFile::SshKey => dialog,
                    ProfileFile::ClientKey | ProfileFile::SentinelKey => dialog
                        .set_title("Choose private key")
                        .add_filter("Private key", &["pem", "key"]),
                    _ => dialog
                        .set_title("Choose certificate")
                        .add_filter("Certificate", &["pem", "crt", "cer", "der"]),
                }
                .add_filter("All files", &["*"]);
                if let Some(path) = dialog.pick_file() {
                    let _ = tx.send(FileAction::ProfilePath(generation, field, path));
                    ctx.request_repaint();
                }
            });
        }
        if let Some(action) = action {
            let result = self.connection_action(action);
            if result.is_ok()
                && keyboard_selection.is_some()
                && self.connection_manager.draft.as_ref().map(|draft| draft.id)
                    == keyboard_selection
            {
                self.connection_manager.scroll_to_profile = keyboard_selection;
            }
            if let Err(error) = result {
                self.connection_manager.error = Some(error);
            }
        }
        self.connection_delete_confirmation(ctx);
        if let Some(error) = self
            .connection_manager
            .error
            .as_ref()
            .or(self.error.as_ref())
            && super::error_toast(ctx, error, |_| {})
        {
            if self.connection_manager.error.is_some() {
                self.connection_manager.error = None;
            } else {
                self.error = None;
            }
        }
    }

    /// Everything an export needs, gathered before any dialog opens.
    #[cfg(not(target_arch = "wasm32"))]
    fn connection_export_request(&self, group: Option<GroupId>) -> Result<TransferRequest, String> {
        let store = &self.prefs.saved_connections;
        let json = store.export_json(group)?;
        let name = group
            .and_then(|id| store.groups.iter().find(|group| group.id == id))
            .map(|group| {
                group
                    .name
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect::<String>()
            })
            .filter(|name| name.chars().any(char::is_alphanumeric));
        Ok(TransferRequest::Export {
            file_name: match name {
                Some(name) => format!("{name}-connections.json"),
                None => "rustable-connections.json".into(),
            },
            json,
            connections: match group {
                Some(_) => store.in_group(group).count(),
                None => store.profiles.len(),
            },
        })
    }

    /// The dialog and file IO stay off the rendering thread. Test builds never open
    /// a dialog: they record the request for the test to inspect.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_connection_transfer(&mut self, ctx: &egui::Context, request: TransferRequest) {
        #[cfg(test)]
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::new("connection-transfer-request"), request)
        });
        // The last import or export's notice gives way to this one's.
        self.connection_manager.import_notice = None;
        #[cfg(not(test))]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            self.connection_manager.transfer = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let dialog = rfd::FileDialog::new().add_filter("Rustable connections", &["json"]);
                let path = match &request {
                    TransferRequest::Export { file_name, .. } => dialog
                        .set_title("Export connections")
                        .set_file_name(file_name)
                        .save_file(),
                    TransferRequest::Import => dialog
                        .set_title("Choose a Rustable connections file")
                        .pick_file(),
                };
                let _ = tx.send(complete_connection_transfer(request, path));
                ctx.request_repaint();
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_connection_transfer(&mut self, result: Result<Option<Transfer>, String>) {
        match result {
            Ok(None) => {}
            Ok(Some(Transfer::Exported(count))) => {
                self.connection_manager.import_notice = Some(format!(
                    "Exported {}. Passwords are not included.",
                    connection_count(count)
                ));
            }
            Ok(Some(Transfer::Import(file))) => {
                let imported = self.prefs.saved_connections.import(file);
                self.profiles_changed();
                let skipped = if imported.skipped == 0 {
                    String::new()
                } else {
                    format!(" Skipped {} already saved.", imported.skipped)
                };
                self.connection_manager.import_notice = Some(format!(
                    "Imported {}.{skipped} Passwords are not included; review the settings before connecting.{}",
                    connection_count(imported.added),
                    cleared_paths_notice(&imported.needs_paths)
                ));
            }
            Err(error) => self.connection_manager.error = Some(error),
        }
    }

    fn connection_delete_confirmation(&mut self, ctx: &egui::Context) {
        let Some(id) = self.connection_manager.pending_delete else {
            return;
        };
        let Some(profile) = self.prefs.saved_connections.profile(id) else {
            self.connection_manager.pending_delete = None;
            return;
        };
        let mut answer = None;
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(16)
            .corner_radius(16);
        let modal = egui::Modal::new(egui::Id::new("delete-saved-connection"))
            .frame(frame).show(ctx, |ui| {
                ui.push_id("delete-connection-content", |ui| {
                    ui.set_width(320.0);
                    ui.label(RichText::new("Delete saved connection?").strong());
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(&profile.name).truncate()).on_hover_text(&profile.name);
                    ui.label("This removes the saved connection and its saved passwords. Your database and its data are unaffected.");
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let size = egui::vec2(118.0, crate::controls::BUTTON_HEIGHT);
                        if ui.add_sized(size, egui::Button::new("Cancel").corner_radius(14)).clicked() {
                            answer = Some(false);
                        }
                        if ui.add_sized(size, egui::Button::new("Delete").corner_radius(14)).clicked() {
                            answer = Some(true);
                        }
                    });
                });
            });
        if modal.should_close() {
            answer = Some(false);
        }
        if let Some(delete) = answer {
            self.resolve_connection_delete(delete);
        }
    }

    fn resolve_connection_delete(&mut self, delete: bool) {
        let Some(id) = self.connection_manager.pending_delete.take() else {
            return;
        };
        if delete && let Err(error) = self.connection_action(Action::Delete(id)) {
            self.connection_manager.error = Some(error);
        }
    }

    fn connection_search_navigation(&self, ctx: &egui::Context) -> Option<ProfileId> {
        if self.connection_manager.pending_delete.is_some()
            || !ctx.memory(|m| m.has_focus(egui::Id::new("connection-search")))
            || egui::Popup::is_any_open(ctx)
        {
            return None;
        }
        let forward = ctx.input_mut(|input| {
            if !input.modifiers.is_none() {
                return None;
            }
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                Some(true)
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                Some(false)
            } else {
                None
            }
        })?;
        let manager = &self.connection_manager;
        let store = &self.prefs.saved_connections;
        let filtering = !manager.search.trim().is_empty();
        let matches: std::collections::HashSet<_> = store
            .matching_profiles(&manager.search)
            .into_iter()
            .collect();
        let ordered: Vec<_> = store
            .list_order(&self.prefs.connection_list)
            .into_iter()
            .filter(|(group, _)| filtering || !manager.collapsed(*group))
            .flat_map(|(_, members)| members)
            .map(|index| store.profiles[index].id)
            .filter(|id| matches.contains(id))
            .collect();
        let current = manager
            .draft
            .as_ref()
            .and_then(|draft| ordered.iter().position(|id| *id == draft.id));
        let index = match current {
            Some(index) if forward => index.saturating_add(1).min(ordered.len().saturating_sub(1)),
            Some(index) => index.saturating_sub(1),
            None if forward => 0,
            None => ordered.len().saturating_sub(1),
        };
        ordered.get(index).copied()
    }

    fn connection_action(&mut self, action: Action) -> Result<(), String> {
        self.connection_manager.error = None;
        match action {
            Action::Select(id) => {
                if self
                    .connection_manager
                    .draft
                    .as_ref()
                    .is_some_and(|draft| draft.id == id)
                {
                    self.connection_manager.selection = Some(ListSelection::Profile(id));
                    return Ok(());
                }
                if self
                    .connection_manager
                    .unsaved_input(&self.prefs.saved_connections)
                {
                    return Err("Save or discard the connection form before switching.".into());
                }
                let profile = self
                    .prefs
                    .saved_connections
                    .profile(id)
                    .ok_or("Connection no longer exists.")?
                    .clone();
                self.connection_manager.select(profile);
            }
            Action::SelectAndOpen(id) => {
                self.connection_action(Action::Select(id))?;
                if self.pending.is_none() {
                    // Selecting it started the read of its saved password: the form
                    // opens the connection once that is in.
                    if self.connection_manager.loading_password() {
                        self.connection_manager.connect_when_loaded =
                            Some((self.connection_manager.generation, u64::MAX));
                        return Ok(());
                    }
                    return self.connection_action(Action::OpenWindow);
                }
            }
            Action::NewJdbc(engine) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.new_connection = None;
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Jdbc(crate::jdbc_connection::Settings::new(engine)),
                ));
            }
            Action::NewSqlServer => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::SqlServer(Default::default()),
                ));
            }
            Action::NewDynamoDb => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::DynamoDb(Default::default()),
                ));
            }
            Action::NewDuckDb => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::DuckDb(Default::default()),
                ));
            }
            Action::NewWarehouse(engine) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Warehouse(crate::cloud_warehouse_connection::Settings::new(
                        engine,
                    )),
                ));
            }
            Action::NewPgCompatible(engine) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::PgCompatible(crate::pg_compatible::Settings::new(engine)),
                ));
            }
            Action::NewCassandra => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Cassandra(Default::default()),
                ));
            }
            Action::NewInfluxDb => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::InfluxDb(Default::default()),
                ));
            }
            Action::NewAthena => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Athena(Default::default()),
                ));
            }
            Action::NewService(engine) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Service(crate::service_connection::Settings::new(engine)),
                ));
            }
            Action::NewDocument(engine) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Document(crate::document_connection::Settings::for_engine(
                        engine,
                    )),
                ));
            }
            Action::NewRedis => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    ConnectionKind::Redis(Default::default()),
                ));
            }
            Action::NewSingleStore => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(String::new(), ConnectionKind::SingleStore(crate::connection_profiles::MysqlProfile::default())));
            }
            Action::NewMysql(maria) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                let config = crate::connection_profiles::MysqlProfile::default();
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    if maria {
                        ConnectionKind::MariaDb(config)
                    } else {
                        ConnectionKind::Mysql(config)
                    },
                ));
            }
            Action::New(postgres) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before adding another.".into());
                }
                self.connection_manager.select(Profile::draft(
                    String::new(),
                    if postgres {
                        ConnectionKind::Postgres(PostgresProfile::default())
                    } else {
                        ConnectionKind::SQLite {
                            path: PathBuf::new(),
                        }
                    },
                ));
            }
            Action::OpenWindow => {
                #[cfg(target_arch = "wasm32")]
                if self
                    .connection_manager
                    .draft
                    .as_ref()
                    .is_some_and(|draft| matches!(draft.connection, ConnectionKind::Redis(_)))
                {
                    return Err("Redis server connections require the desktop app. Use Back to database to return to the demo.".into());
                }
                self.connection_action(Action::Save(false))?;
                let profile = self
                    .connection_manager
                    .draft
                    .as_ref()
                    .ok_or("Choose a connection first.")?;
                let connection = match &profile.connection {
                    ConnectionKind::Cassandra(settings) => {
                        crate::session_windows::WindowConnection::Cassandra {
                            settings: settings.clone(),
                            credentials: crate::cassandra_connection::Credentials {
                                secret: self.connection_manager.password.clone(),
                            },
                        }
                    }
                    ConnectionKind::InfluxDb(settings) => {
                        crate::session_windows::WindowConnection::InfluxDb {
                            settings: settings.clone(),
                            credentials: crate::influx_connection::Credentials {
                                secret: self.connection_manager.password.clone(),
                            },
                        }
                    }
                    ConnectionKind::Warehouse(settings) => {
                        crate::session_windows::WindowConnection::Warehouse(Box::new(
                            settings.with_token(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::PgCompatible(settings) => {
                        crate::session_windows::WindowConnection::PgCompatible(Box::new(
                            settings.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::DuckDb(settings) => {
                        crate::session_windows::WindowConnection::DuckDb(settings.clone())
                    }
                    ConnectionKind::DynamoDb(settings) => {
                        crate::session_windows::WindowConnection::DynamoDb {
                            settings: settings.clone(),
                            credentials: crate::aws_credentials::for_settings(
                                settings,
                                &self.connection_manager.password,
                            )?,
                        }
                    }
                    ConnectionKind::Jdbc(settings) => {
                        crate::session_windows::WindowConnection::Jdbc(Box::new(
                            settings.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::SqlServer(settings) => {
                        crate::session_windows::WindowConnection::SqlServer(Box::new(
                            settings.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::Athena(settings) => {
                        crate::session_windows::WindowConnection::Athena(Box::new(
                            crate::aws_connection::AthenaConfig {
                                settings: settings.clone(),
                                credentials: crate::aws_credentials::for_settings(
                                    &settings.aws,
                                    &self.connection_manager.password,
                                )?,
                            },
                        ))
                    }
                    ConnectionKind::Service(settings) => {
                        crate::session_windows::WindowConnection::Service(Box::new(
                            settings.with_secret(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::Document(settings) => {
                        crate::session_windows::WindowConnection::Document {
                            settings: settings.clone(),
                            credentials: crate::document_connection::Credentials {
                                secret: self.connection_manager.password.clone(),
                            },
                        }
                    }
                    ConnectionKind::Redis(settings) => {
                        crate::session_windows::WindowConnection::Redis {
                            settings: settings.clone(),
                            password: self.connection_manager.password.clone(),
                            sentinel_password: self.connection_manager.sentinel_password.clone(),
                        }
                    }
                    ConnectionKind::SQLite { path } => {
                        crate::session_windows::WindowConnection::Sqlite(path.clone())
                    }
                    ConnectionKind::SingleStore(config) => {
                        crate::session_windows::WindowConnection::SingleStore(Box::new(
                            config.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::Mysql(config) | ConnectionKind::MariaDb(config) => {
                        crate::session_windows::WindowConnection::Mysql(Box::new(
                            config.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                    ConnectionKind::Postgres(config) => {
                        crate::session_windows::WindowConnection::Postgres(Box::new(
                            config.with_password(self.connection_manager.password.clone()),
                        ))
                    }
                };
                let id = profile.id;
                self.window_requests
                    .push(crate::session_windows::WindowRequest {
                        title: profile.name.clone(),
                        recover_sql: false,
                        identity: Some(ProfileIdentity::from(profile)),
                        connection,
                    });
                self.prefs
                    .connection_list
                    .mark_used(id, &self.prefs.saved_connections);
            }
            Action::Save(open) => {
                if open {
                    return self.connection_action(Action::OpenWindow);
                }
                if self.connection_manager.loading_password() {
                    return Err(
                        "Wait for the saved password, or enter a password for this session.".into(),
                    );
                }
                let mut profile = self
                    .connection_manager
                    .draft
                    .clone()
                    .ok_or("Choose a connection first.")?;
                // Connect and a double-click come through here too. On a form that is
                // as it is saved they save nothing of the user's, and get no saved note.
                let changed = self.connection_manager.dirty(&self.prefs.saved_connections);
                // This persisted flag tracks secure-store lookup, not a user preference.
                let had_sentinel = self
                    .prefs
                    .saved_connections
                    .profile(profile.id)
                    .is_some_and(|saved| remembers(saved, CredentialPurpose::RedisSentinel));
                profile.remember_password = !matches!(
                    profile.connection,
                    ConnectionKind::SQLite { .. } | ConnectionKind::DuckDb(_)
                );
                set_remember(&mut profile, CredentialPurpose::RedisSentinel, true);
                if profile.id.0 == 0 {
                    profile.id = self.prefs.saved_connections.add_profile(profile.clone())?;
                } else {
                    self.prefs
                        .saved_connections
                        .update_profile(profile.clone())?;
                }
                self.connection_manager.selection = Some(ListSelection::Profile(profile.id));
                self.connection_manager.draft =
                    self.prefs.saved_connections.profile(profile.id).cloned();
                self.profiles_changed();
                self.connection_manager.error = None;
                self.connection_manager.saved_password_revision =
                    Some(self.connection_manager.password_revision);
                self.connection_manager.sentinel_saved_password_revision =
                    Some(self.connection_manager.sentinel_password_revision);
                if changed {
                    self.connection_manager.sentinel_saved_feedback_revision =
                        Some(self.connection_manager.sentinel_password_revision);
                    self.connection_manager.saved_feedback = self
                        .connection_manager
                        .draft
                        .clone()
                        .map(|saved| (saved, self.connection_manager.password_revision));
                }
                if !matches!(
                    profile.connection,
                    ConnectionKind::SQLite { .. } | ConnectionKind::DuckDb(_)
                ) {
                    if self
                        .connection_manager
                        .credential_delete_retry
                        .contains(&(profile.id, CredentialPurpose::Database))
                    {
                        self.connection_manager
                            .queue_credential(profile.id, CredentialOperation::Delete);
                    }
                    self.connection_manager.queue_credential(
                        profile.id,
                        CredentialOperation::Write(self.connection_manager.password.clone()),
                    );
                }
                if remembers(&profile, CredentialPurpose::RedisSentinel) {
                    if self
                        .connection_manager
                        .credential_delete_retry
                        .contains(&(profile.id, CredentialPurpose::RedisSentinel))
                    {
                        self.connection_manager.queue_credential_for(
                            profile.id,
                            CredentialPurpose::RedisSentinel,
                            CredentialOperation::Delete,
                        );
                    }
                    self.connection_manager.queue_credential_for(
                        profile.id,
                        CredentialPurpose::RedisSentinel,
                        CredentialOperation::Write(
                            self.connection_manager.sentinel_password.clone(),
                        ),
                    );
                } else if had_sentinel {
                    self.connection_manager.queue_credential_for(
                        profile.id,
                        CredentialPurpose::RedisSentinel,
                        CredentialOperation::Delete,
                    );
                }
            }
            Action::Discard => {
                let saved = self
                    .connection_manager
                    .draft
                    .as_ref()
                    .and_then(|draft| self.prefs.saved_connections.profile(draft.id))
                    .cloned();
                if let Some(saved) = saved {
                    self.connection_manager.select(saved);
                } else {
                    self.connection_manager.draft = None;
                    self.connection_manager.password.clear();
                    self.connection_manager.sentinel_password.clear();
                    self.connection_manager.generation =
                        self.connection_manager.generation.wrapping_add(1);
                }
            }
            Action::Duplicate(id) => {
                if self.connection_manager.dirty(&self.prefs.saved_connections) {
                    return Err("Save or discard the connection form before duplicating.".into());
                }
                let new_id = self.prefs.saved_connections.duplicate_profile(id)?;
                let copy = self
                    .prefs
                    .saved_connections
                    .profile(new_id)
                    .expect("created duplicate")
                    .clone();
                self.connection_manager.select(copy);
                self.profiles_changed();
            }
            Action::RequestDelete(id) => {
                self.prefs
                    .saved_connections
                    .profile(id)
                    .ok_or("Connection no longer exists.")?;
                self.connection_manager.pending_delete = Some(id);
            }
            Action::Delete(id) => {
                let removed = self.prefs.saved_connections.remove_profile(id)?;
                if removed.remember_password
                    || self
                        .connection_manager
                        .credential_latest
                        .contains_key(&(id, CredentialPurpose::Database))
                {
                    self.connection_manager
                        .queue_credential(id, CredentialOperation::Delete);
                }
                if remembers(&removed, CredentialPurpose::RedisSentinel)
                    || self
                        .connection_manager
                        .credential_latest
                        .contains_key(&(id, CredentialPurpose::RedisSentinel))
                {
                    self.connection_manager.queue_credential_for(
                        id,
                        CredentialPurpose::RedisSentinel,
                        CredentialOperation::Delete,
                    );
                }
                self.profiles_changed();
                if self.connection_manager.selection == Some(ListSelection::Profile(id)) {
                    self.connection_manager.selection = None;
                }
                if self
                    .connection_manager
                    .draft
                    .as_ref()
                    .is_some_and(|draft| draft.id == id)
                {
                    self.connection_manager.draft = None;
                    self.connection_manager.password.clear();
                    self.connection_manager.sentinel_password.clear();
                }
            }
            Action::AddGroup => {
                let mut name = "New group".to_owned();
                let mut suffix = 2;
                while self
                    .prefs
                    .saved_connections
                    .groups
                    .iter()
                    .any(|group| group.name == name)
                {
                    name = format!("New group {suffix}");
                    suffix += 1;
                }
                let id = self.prefs.saved_connections.add_group(name.clone())?;
                self.connection_manager.search.clear();
                self.connection_manager.selection = Some(ListSelection::Group(Some(id)));
                self.connection_manager.rename_group = Some((id, name));
                self.connection_manager.focus_group_name = true;
            }
            Action::RenameGroup(id, name) => {
                self.prefs.saved_connections.rename_group(id, name)?;
                self.connection_manager.rename_group = None;
            }
            Action::DeleteGroup(id) => {
                self.prefs.saved_connections.remove_group(id)?;
                if self.connection_manager.selection == Some(ListSelection::Group(Some(id))) {
                    self.connection_manager.selection = None;
                }
                if let Some(draft) = &mut self.connection_manager.draft
                    && draft.group == Some(id)
                {
                    draft.group = None;
                }
            }
            Action::Move(id, group, index) => {
                if !self.connection_manager.search.trim().is_empty() {
                    return Err("Clear search before reordering connections.".into());
                }
                // Moving to a group's end changes membership, not a sorted view's order.
                if index != usize::MAX && self.prefs.connection_list.sort != ListSort::Custom {
                    return Err(REORDER_HINT.into());
                }
                self.prefs
                    .saved_connections
                    .move_profile(id, group, index)?;
                if let Some(draft) = &mut self.connection_manager.draft
                    && draft.id == id
                {
                    draft.group = group;
                }
            }
            Action::MoveGroup(id, index) => {
                if !self.connection_manager.search.trim().is_empty() {
                    return Err("Clear search before reordering groups.".into());
                }
                if self.prefs.connection_list.sort != ListSort::Custom {
                    return Err(REORDER_HINT.into());
                }
                self.prefs.saved_connections.move_group(id, index)?;
            }
        }
        Ok(())
    }
}

const REORDER_HINT: &str = "Choose Custom order in the list options to reorder.";

#[cfg(not(target_arch = "wasm32"))]
fn connection_count(count: usize) -> String {
    if count == 1 {
        "1 connection".into()
    } else {
        format!("{count} connections")
    }
}

/// The import notice's last sentence: which connections lost a file path on the way
/// in. A long list names the first three.
#[cfg(not(target_arch = "wasm32"))]
fn cleared_paths_notice(names: &[String]) -> String {
    let listed = match names {
        [] => return String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, third, rest @ ..] => {
            format!("{first}, {second}, {third} and {} more", rest.len())
        }
    };
    format!(
        " {} an SSH key, certificate or JDBC file chosen again, because file paths are not imported: {listed}.",
        if names.len() == 1 {
            "1 connection needs".to_owned()
        } else {
            format!("{} connections need", names.len())
        }
    )
}

/// The list options menu. Returns `Some(true)` for Expand all, `Some(false)` for Collapse all.
fn connection_list_options(
    ui: &mut egui::Ui,
    options: &mut crate::connection_profiles::ListOptions,
) -> Option<bool> {
    let mut expand = None;
    crate::controls::section_label(ui, "SORT BY");
    for (sort, label) in [
        (ListSort::Name, "Name A–Z"),
        (ListSort::Recent, "Recently used"),
        (ListSort::Custom, "Custom order"),
    ] {
        if crate::controls::menu_check(ui, options.sort == sort, label).clicked() {
            options.sort = sort;
            ui.close();
        }
    }
    ui.separator();
    if crate::controls::menu_check(ui, options.groups_first, "Groups first").clicked() {
        options.groups_first = !options.groups_first;
        ui.close();
    }
    if crate::controls::menu_check(ui, options.show_address, "Show address").clicked() {
        options.show_address = !options.show_address;
        ui.close();
    }
    ui.separator();
    if crate::controls::menu_check(ui, false, "Expand all").clicked() {
        expand = Some(true);
        ui.close();
    }
    if crate::controls::menu_check(ui, false, "Collapse all").clicked() {
        expand = Some(false);
        ui.close();
    }
    expand
}

/// Shift+F10 anchors to the focused row rather than the last pointer position.
fn connection_menu(response: &egui::Response, keyboard_eligible: bool) -> egui::Popup<'_> {
    let ctx = &response.ctx;
    let key = response.id.with("keyboard-context-menu");
    let requested = keyboard_eligible
        && !egui::Popup::is_any_open(ctx)
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
    if requested || response.secondary_clicked() {
        ctx.data_mut(|data| data.insert_temp(key, requested));
    }
    let mut popup = egui::Popup::context_menu(response);
    if ctx.data(|data| data.get_temp::<bool>(key).unwrap_or(false)) {
        popup = popup.anchor(response);
    }
    if requested {
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("connection-menu-needs-focus"), true));
        popup = popup.open_memory(egui::SetOpenCommand::Bool(true));
    }
    popup
}

fn connection_menu_action(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new(label));
    if response.enabled()
        && ui.ctx().data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::new("connection-menu-needs-focus"))
                .unwrap_or(false)
        })
    {
        response.request_focus();
    }
    response
}

/// Move up and Move down edit the saved order, so a sorted view switches them off.
fn connection_reorder_action(
    ui: &mut egui::Ui,
    enabled: bool,
    sorted: bool,
    label: &str,
) -> egui::Response {
    let response = connection_menu_action(ui, enabled && !sorted, label);
    if sorted {
        response.on_disabled_hover_text(REORDER_HINT)
    } else {
        response
    }
}

fn connection_destination_action(ui: &mut egui::Ui, enabled: bool, label: &str) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new(label));
    // A submenu's first sizing pass is disabled. Keep this request separate from
    // its parent's focus request so later parent actions cannot consume it.
    if response.enabled()
        && ui.ctx().data_mut(|data| {
            data.remove_temp::<bool>(egui::Id::new("connection-destination-needs-focus"))
                .unwrap_or(false)
        })
    {
        response.request_focus();
    }
    response
}

/// File IO for a closed connections dialog, run on its worker thread, which also
/// parses an imported file. `None` is a cancelled dialog. Reads are bounded before
/// anything is parsed.
#[cfg(not(target_arch = "wasm32"))]
fn complete_connection_transfer(
    request: TransferRequest,
    path: Option<PathBuf>,
) -> Result<Option<Transfer>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    match request {
        TransferRequest::Export {
            json, connections, ..
        } => std::fs::write(&path, json)
            .map(|()| Some(Transfer::Exported(connections)))
            .map_err(|error| format!("Cannot write {}: {error}", path.display())),
        TransferRequest::Import => {
            let unreadable = |error| format!("Cannot read {}: {error}", path.display());
            if std::fs::metadata(&path).map_err(unreadable)?.len()
                > crate::connection_profiles::EXPORT_MAX_BYTES
            {
                return Err("This file is too large to be a Rustable connections file.".into());
            }
            let text = std::fs::read_to_string(&path).map_err(unreadable)?;
            crate::connection_profiles::ImportFile::parse(&text)
                .map(|file| Some(Transfer::Import(file)))
        }
    }
}

/// One hit target per connection: the badge, title and endpoint select the same row.
fn network_endpoint(host: &str, database: &str, ssh: Option<&SshOptions>) -> String {
    let endpoint = match ssh {
        Some(ssh) => format!("SSH: {}", ssh.host),
        None => host.to_owned(),
    };
    if database.is_empty() {
        endpoint
    } else {
        format!("{endpoint} · {database}")
    }
}

fn connection_title_color(ui: &egui::Ui, selected: bool) -> Color32 {
    if selected {
        ui.visuals().selection.stroke.color
    } else if ui.visuals().dark_mode {
        Color32::from_gray(238)
    } else {
        ui.visuals().text_color()
    }
}

fn aws_auth_form(
    ui: &mut egui::Ui,
    authentication: &mut crate::aws_connection::Authentication,
    envelope: &mut String,
) -> bool {
    use crate::aws_connection::Authentication;
    form_section(ui, "AWS authentication");
    let mut source = match authentication {
        Authentication::Manual => 0,
        Authentication::Profile { .. } => 1,
        Authentication::DefaultChain => 2,
    };
    let old_source = source;
    form_row(ui, "Source", |ui| {
        egui::ComboBox::from_id_salt("aws-auth-source")
            .selected_text(
                [
                    "Manual credentials",
                    "Named profile",
                    "Default credential chain",
                ][source],
            )
            .show_ui(ui, |ui| {
                for (index, label) in [
                    "Manual credentials",
                    "Named profile",
                    "Default credential chain",
                ]
                .into_iter()
                .enumerate()
                {
                    ui.selectable_value(&mut source, index, label);
                }
            });
    });
    if source != old_source {
        *authentication = match source {
            1 => Authentication::Profile {
                name: "default".into(),
            },
            2 => Authentication::DefaultChain,
            _ => Authentication::Manual,
        };
    }
    if let Authentication::Profile { name } = authentication {
        form_text(ui, "Profile", name, false, None);
        ui.weak("Uses this profile from your AWS config and credentials files. Refreshable credentials renew automatically. Reconnect after changing profile files.");
        ui.weak("Complete SSO login outside Rustable when required. Configured credential helpers run with bounded output and a 20-second deadline.");
        return false;
    }
    if *authentication == Authentication::DefaultChain {
        ui.weak("Uses the AWS SDK chain: environment, shared profile, web identity, container and instance credentials. Refreshable credentials renew automatically.");
        ui.weak("Complete SSO login outside Rustable when required. Configured credential helpers run with bounded output and a 20-second deadline. Reconnect after changing AWS configuration.");
        return false;
    }
    let mut credentials = match crate::aws_credentials::decode(envelope) {
        Ok(credentials) => credentials,
        Err(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            Default::default()
        }
    };
    let mut changed = form_text(
        ui,
        "Access key ID",
        &mut credentials.access_key_id,
        false,
        Some(ProbeField::User),
    );
    changed |= form_text(
        ui,
        "Secret key",
        &mut credentials.secret_access_key,
        true,
        Some(ProbeField::Password),
    );
    changed |= form_text(
        ui,
        "Session token",
        &mut credentials.session_token,
        true,
        None,
    );
    ui.weak("Session token is optional. Credentials are kept in your system keychain. Replace expired temporary credentials here; automatic renewal is not available.");
    if changed {
        *envelope = crate::aws_credentials::encode(&credentials);
    }
    changed
}

fn connection_preview_note(connection: &ConnectionKind) -> Option<&'static str> {
    use crate::connector_catalog::Connector as C;
    let connector = match connection {
        ConnectionKind::Warehouse(settings) => match settings.engine {
            crate::cloud_warehouse_connection::Engine::BigQuery => C::BigQuery,
            crate::cloud_warehouse_connection::Engine::Snowflake => C::Snowflake,
        },
        ConnectionKind::Athena(_) => C::Athena,
        ConnectionKind::Service(settings)
            if settings.engine == crate::service_connection::Engine::CloudflareD1 =>
        {
            C::CloudflareD1
        }
        ConnectionKind::PgCompatible(settings) => match settings.engine {
            crate::pg_compatible::Engine::Redshift => C::Redshift,
            crate::pg_compatible::Engine::Greenplum => C::Greenplum,
            _ => return None,
        },
        ConnectionKind::Jdbc(settings)
            if settings.engine == crate::jdbc_connection::Engine::Dameng =>
        {
            C::Dameng
        }
        ConnectionKind::Jdbc(settings)
            if settings.engine == crate::jdbc_connection::Engine::Vertica =>
        {
            C::Vertica
        }
        _ => return None,
    };
    connector.preview_note()
}

pub(crate) fn connector_unavailable(
    connector: crate::connector_catalog::Connector,
) -> Option<&'static str> {
    use crate::connector_catalog::Connector as C;
    if cfg!(target_arch = "wasm32") && connector != C::Sqlite {
        return Some("Server connections require the desktop app.");
    }
    match connector {
        C::Postgres
        | C::Mysql
        | C::MariaDb
        | C::SingleStore
        | C::Sqlite
        | C::Redis
        | C::ClickHouse
        | C::LibSql
        | C::CloudflareD1
        | C::Elasticsearch
        | C::MongoDb
        | C::Athena
        | C::SqlServer
        | C::DynamoDb
        | C::BigQuery
        | C::Snowflake
        | C::Redshift
        | C::CockroachDb
        | C::Greenplum
        | C::DuckDb
        | C::InfluxDb
        | C::Cassandra
        | C::Dameng
        | C::Oracle
        | C::Vertica => None,
    }
}
fn connector_action(connector: crate::connector_catalog::Connector) -> Option<Action> {
    use crate::connector_catalog::Connector as C;
    use crate::document_connection::Engine as D;
    use crate::service_connection::Engine as S;
    Some(match connector {
        C::SingleStore => Action::NewSingleStore,
        C::SqlServer => Action::NewSqlServer,
        C::Dameng => Action::NewJdbc(crate::jdbc_connection::Engine::Dameng),
        C::Oracle => Action::NewJdbc(crate::jdbc_connection::Engine::Oracle),
        C::Vertica => Action::NewJdbc(crate::jdbc_connection::Engine::Vertica),
        C::DynamoDb => Action::NewDynamoDb,
        C::BigQuery => Action::NewWarehouse(crate::cloud_warehouse_connection::Engine::BigQuery),
        C::Snowflake => Action::NewWarehouse(crate::cloud_warehouse_connection::Engine::Snowflake),
        C::Redshift => Action::NewPgCompatible(crate::pg_compatible::Engine::Redshift),
        C::CockroachDb => Action::NewPgCompatible(crate::pg_compatible::Engine::Cockroach),
        C::Greenplum => Action::NewPgCompatible(crate::pg_compatible::Engine::Greenplum),
        C::DuckDb => Action::NewDuckDb,
        C::Cassandra => Action::NewCassandra,
        C::InfluxDb => Action::NewInfluxDb,
        C::Athena => Action::NewAthena,
        C::Postgres => Action::New(true),
        C::Sqlite => Action::New(false),
        C::Mysql => Action::NewMysql(false),
        C::MariaDb => Action::NewMysql(true),
        C::Redis => Action::NewRedis,
        C::ClickHouse => Action::NewService(S::ClickHouse),
        C::LibSql => Action::NewService(S::Libsql),
        C::CloudflareD1 => Action::NewService(S::CloudflareD1),
        C::Elasticsearch => Action::NewDocument(D::Elasticsearch),
        C::MongoDb => Action::NewDocument(D::MongoDb),
    })
}

/// Draws one saved connection and returns its hover text for the caller to attach:
/// in the manager a drag handle covers the row, so the row's own response is not
/// the one under the pointer. A row out of view has none. `trailing` is the room
/// kept clear at the row's end for a control the caller draws there.
fn connection_row(
    ui: &mut egui::Ui,
    profile: &Profile,
    selected: bool,
    show_address: bool,
    trailing: f32,
) -> (egui::Response, Option<String>) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), if show_address { 55.0 } else { 40.0 }),
        egui::Sense::click(),
    );
    // In Custom order a drag handle covers the row and takes its hover, so the
    // highlight follows the pointer itself.
    if selected || response.contains_pointer() {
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
    let center = egui::pos2(rect.left() + 23.0, rect.center().y);
    ui.painter()
        .circle_filled(center, 17.0, Color32::from_rgb(244, 241, 234));
    crate::connector_catalog::Connector::for_connection(&profile.connection).paint_logo(
        ui,
        egui::Rect::from_center_size(center, egui::vec2(24.0, 24.0)),
    );
    // A row scrolled out of view keeps its place and its logo's cached texture, and
    // skips the address and the text layout, which are most of what a row costs.
    if !ui.is_rect_visible(rect) {
        return (response, None);
    }
    let (_badge, _color, endpoint) = match &profile.connection {
        ConnectionKind::Cassandra(config) => (
            "Cs",
            Color32::from_rgb(60, 135, 170),
            format!("Cassandra · {}", config.keyspace),
        ),
        ConnectionKind::InfluxDb(config) => (
            "In",
            Color32::from_rgb(130, 80, 170),
            format!("InfluxDB · {}", config.database),
        ),
        ConnectionKind::Warehouse(config) => (
            "Wh",
            Color32::from_rgb(50, 130, 170),
            format!("{} · {}", config.engine.label(), config.database),
        ),
        ConnectionKind::PgCompatible(config) => {
            ("Pg", Color32::from_rgb(50, 130, 170), config.label())
        }
        ConnectionKind::DuckDb(config) => (
            "Du",
            Color32::from_rgb(140, 125, 50),
            config.path.display().to_string(),
        ),
        ConnectionKind::DynamoDb(config) => (
            "Dy",
            Color32::from_rgb(40, 120, 190),
            format!("DynamoDB · {}", config.region),
        ),
        ConnectionKind::Jdbc(config) => (
            match config.engine {
                crate::jdbc_connection::Engine::Dameng => "DM",
                crate::jdbc_connection::Engine::Oracle => "Or",
                crate::jdbc_connection::Engine::Vertica => "Ve",
            },
            Color32::from_rgb(130, 115, 145),
            format!(
                "{} · {}:{}/{}",
                config.engine.label(),
                config.host,
                config.port,
                config.scope()
            ),
        ),
        ConnectionKind::SqlServer(config) => {
            ("Ms", Color32::from_rgb(130, 140, 150), config.label())
        }
        ConnectionKind::Athena(config) => (
            "At",
            Color32::from_rgb(190, 120, 40),
            format!("Athena · {} · {}", config.aws.region, config.database),
        ),
        ConnectionKind::Service(config) => (
            "Db",
            Color32::from_rgb(40, 140, 170),
            format!("{} · {}", config.engine.label(), config.endpoint),
        ),
        ConnectionKind::Document(config) => (
            "Dc",
            Color32::from_rgb(40, 150, 100),
            format!("{} · {}", config.engine.label(), config.endpoint),
        ),
        ConnectionKind::Redis(config) => (
            "Re",
            Color32::from_rgb(210, 60, 50),
            format!("{}:{}/{}", config.host, config.port, config.database),
        ),
        ConnectionKind::SQLite { path } => (
            "Sl",
            Color32::from_rgb(137, 72, 224),
            path.display().to_string(),
        ),
        ConnectionKind::Mysql(config) => (
            "My",
            Color32::from_rgb(216, 140, 48),
            network_endpoint(&config.host, &config.database, config.ssh.as_ref()),
        ),
        ConnectionKind::SingleStore(config) => (
            "Ss",
            Color32::from_rgb(186, 96, 205),
            network_endpoint(&config.host, &config.database, config.ssh.as_ref()),
        ),
        ConnectionKind::MariaDb(config) => (
            "Ma",
            Color32::from_rgb(45, 156, 167),
            network_endpoint(&config.host, &config.database, config.ssh.as_ref()),
        ),
        ConnectionKind::Postgres(config) => (
            "Pg",
            Color32::from_rgb(0, 141, 204),
            network_endpoint(&config.host, &config.database, config.ssh.as_ref()),
        ),
    };
    let left = rect.left() + 47.0;
    let right = rect.right() - trailing;
    let width = (right - left - 8.0).max(1.0);
    let foreground = connection_title_color(ui, selected);
    // The tag is the list's only mark of a production connection, so it is always
    // drawn and the name is cut short, with an ellipsis, to leave it room. A
    // connection with no environment has no tag, and its name has the whole line.
    let tagged = !profile.environment.trim().is_empty();
    let tag = ui.painter().layout_no_wrap(
        profile.environment.to_lowercase(),
        egui::FontId::proportional(10.0),
        foreground,
    );
    // The gap before the tag and its own padding: it ends where the address line
    // may, with its text under the end of a group's count.
    let tag_room = if tagged { tag.size().x + 16.0 } else { 0.0 };
    let mut title = egui::text::LayoutJob::simple(
        profile.name.clone(),
        egui::FontId::new(14.0, egui::TextStyle::Button.resolve(ui.style()).family),
        foreground,
        (width - tag_room).max(1.0),
    );
    title.wrap.max_rows = 1;
    title.wrap.break_anywhere = true;
    let title = ui.fonts_mut(|fonts| fonts.layout_job(title));
    let painter = ui.painter().with_clip_rect(egui::Rect::from_min_max(
        egui::pos2(left, rect.top()),
        egui::pos2(right, rect.bottom()),
    ));
    // Without the address line the name is centred on the logo.
    let title_top = if show_address {
        rect.top() + 7.0
    } else {
        rect.center().y - title.size().y * 0.5
    };
    painter.galley(egui::pos2(left, title_top), title.clone(), foreground);
    let tag_x = left + title.size().x + 8.0;
    let tag_rect = egui::Rect::from_min_size(
        egui::pos2(tag_x, title_top + 1.0),
        tag.size() + egui::vec2(8.0, 4.0),
    );
    if tagged {
        let tint = Color32::from_rgb(profile.color[0], profile.color[1], profile.color[2]);
        painter.rect_filled(tag_rect, 4.0, tint.gamma_multiply(0.3));
        painter.galley(tag_rect.min + egui::vec2(4.0, 2.0), tag, foreground);
    }
    // A name too long for the row is given whole on hover, above the address.
    let hover = if title.elided {
        format!("{}\n{endpoint}", profile.name)
    } else {
        endpoint.clone()
    };
    if !show_address {
        return (response, Some(hover));
    }
    let mut job = egui::text::LayoutJob::simple(
        endpoint,
        egui::FontId::proportional(12.0),
        if selected {
            foreground.gamma_multiply(0.8)
        } else if ui.visuals().dark_mode {
            Color32::from_gray(166)
        } else {
            ui.visuals().weak_text_color()
        },
        width,
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    painter.galley(egui::pos2(left, rect.top() + 30.0), galley, foreground);
    (response, Some(hover))
}

fn ssh_form(
    ui: &mut egui::Ui,
    options: &mut Option<SshOptions>,
    generation: u64,
    pick: &mut Option<ProfileFile>,
) -> bool {
    let mut ports_valid = true;
    let mut ssh = options.is_some();
    form_row(ui, "SSH tunnel", |ui| {
        if form_checkbox(ui, &mut ssh, "Enabled").changed() {
            *options = ssh.then(SshOptions::default);
        }
    });
    if let Some(ssh) = options {
        form_section(ui, "SSH gateway");
        form_text(ui, "Host", &mut ssh.host, false, Some(ProbeField::SshHost));
        let mut use_config = !ssh.ignore_config;
        form_row(ui, "Settings", |ui| {
            if form_checkbox(ui, &mut use_config, "Use SSH config").changed() {
                ssh.ignore_config = !use_config;
            }
        });
        let port_id = egui::Id::new(("ssh-optional-port", generation));
        let mut port = ui
            .data(|data| data.get_temp::<String>(port_id))
            .unwrap_or_else(|| {
                if ssh.port == 0 {
                    String::new()
                } else {
                    ssh.port.to_string()
                }
            });
        status_row(ui, "Port", Some(ProbeField::SshPort), |ui| {
            ui.add_sized(
                [120.0, 28.0],
                TextEdit::singleline(&mut port)
                    .vertical_align(egui::Align::Center)
                    .hint_text(if use_config { "From config" } else { "22" }),
            );
        });
        if port.trim().is_empty() {
            ssh.port = 0;
        } else if let Ok(value) = port.parse::<u16>()
            && value != 0
        {
            ssh.port = value;
        } else {
            ports_valid = false;
        }
        ui.data_mut(|data| data.insert_temp(port_id, port));
        form_text(ui, "User", &mut ssh.user, false, Some(ProbeField::SshUser));
        status_row(ui, "Key", Some(ProbeField::SshIdentity), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Choose key…").clicked() {
                    *pick = Some(ProfileFile::SshKey);
                }
                if let Some(path) = &ssh.identity_file {
                    ui.add(
                        egui::Label::new(path.file_name().unwrap_or_default().to_string_lossy())
                            .truncate(),
                    )
                    .on_hover_text(path.display().to_string());
                    if ui.small_button("Clear").clicked() {
                        ssh.identity_file = None;
                    }
                } else {
                    ui.weak(if use_config {
                        "SSH agent / configured keys"
                    } else {
                        "SSH agent / default keys"
                    });
                }
            });
        });
        form_row(ui, "", |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(if use_config {
                        "Blank fields use SSH config defaults. Values entered here override them."
                    } else {
                        "Blank fields use the default port, local username and SSH agent."
                    })
                    .weak()
                    .small(),
                )
                .wrap(),
            );
        });
    }
    ports_valid
}

#[cfg(all(feature = "qa", not(target_arch = "wasm32")))]
impl Rustable {
    pub(crate) fn run_sentinel_preview() -> eframe::Result {
        struct Preview {
            app: Rustable,
            frames: u32,
            requested: bool,
        }
        impl eframe::App for Preview {
            fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
                self.app.connections_window(ctx);
                self.frames += 1;
                for event in ctx.input(|i| i.events.clone()) {
                    if let egui::Event::Screenshot { image, .. } = event {
                        let path = std::env::var_os("RUSTABLE_SENTINEL_CAPTURE").unwrap();
                        std::thread::spawn(move || {
                            let mut bytes =
                                format!("P6\n{} {}\n255\n", image.width(), image.height())
                                    .into_bytes();
                            for pixel in &image.pixels {
                                bytes.extend_from_slice(&pixel.to_array()[..3]);
                            }
                            std::fs::write(path, bytes).unwrap();
                        });
                    }
                }
                if self.frames == 12 && !self.requested {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                    self.requested = true;
                }
                if self.frames < 20 {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
            }
        }
        eframe::run_native(
            "Rustable Sentinel Preview",
            eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default().with_inner_size(
                    if std::env::var_os("RUSTABLE_SENTINEL_COMPACT").is_some() {
                        [1000.0, 760.0]
                    } else {
                        [1200.0, 1080.0]
                    },
                ),
                ..Default::default()
            },
            Box::new(|cc| {
                crate::fonts::install(&cc.egui_ctx);
                let mut app =
                    Rustable::with_launcher_preferences(&cc.egui_ctx, Preferences::default());
                crate::app::apply_preview_theme(&cc.egui_ctx);
                app.connection_action(Action::NewRedis).unwrap();
                app.connections = true;
                app.child_window = false;
                let draft = app.connection_manager.draft.as_mut().unwrap();
                draft.name = "Production cache".into();
                if let ConnectionKind::Redis(settings) = &mut draft.connection {
                    if std::env::var_os("RUSTABLE_REDIS_SECURITY_CAPTURE").is_some() {
                        settings.host = "cache.internal.example.test".into();
                        settings.client_certificate = Some("/certificates/redis-client.pem".into());
                        settings.client_key = Some("/certificates/redis-client-key.pem".into());
                        settings.ssh = Some(SshOptions {
                            host: "gateway.example.test".into(),
                            user: "database".into(),
                            ..Default::default()
                        });
                    } else if std::env::var_os("RUSTABLE_CLUSTER_SEEDS_CAPTURE").is_some() {
                        settings.cluster = true;
                        settings.host = "cache-1.example.test".into();
                        settings.cluster_seeds = vec![crate::redis_settings::SentinelSeed {
                            host: "cache-2.example.test".into(),
                            port: 6379,
                        }];
                    } else {
                        settings.sentinel = Some(crate::redis_settings::Sentinel {
                            service: "primary-cache".into(),
                            seeds: vec![crate::redis_settings::SentinelSeed {
                                host: "sentinel-1.example.test".into(),
                                port: 26379,
                            }],
                            ..Default::default()
                        });
                    }
                }
                if std::env::var_os("RUSTABLE_DELETE_CONNECTION_PREVIEW").is_some() {
                    app.connection_action(Action::Save(false)).unwrap();
                    let id = app.connection_manager.draft.as_ref().unwrap().id;
                    app.connection_action(Action::RequestDelete(id)).unwrap();
                }
                Ok(Box::new(Preview {
                    app,
                    frames: 0,
                    requested: false,
                }))
            }),
        )
    }
}

/// Entry points for the one-window strip and switcher in `session_windows.rs`.
impl Rustable {
    /// First step of opening a saved profile from outside the manager: select it,
    /// which reads its saved password afresh. A form holding unsaved input is
    /// neither saved nor discarded: this fails, and the manager the caller then
    /// shows has that form up and its connection marked in the list. A new
    /// connection's form nobody has typed in is not input, and gives way.
    pub(crate) fn select_saved_connection(&mut self, id: ProfileId) -> Result<(), String> {
        let result: Result<(), String> = if self
            .connection_manager
            .unsaved_input(&self.prefs.saved_connections)
        {
            let edited = self
                .connection_manager
                .draft
                .as_ref()
                .and_then(|draft| self.prefs.saved_connections.profile(draft.id));
            if let Some(edited) = edited {
                self.connection_manager.selection = Some(ListSelection::Profile(edited.id));
                self.connection_manager
                    .collapsed_groups
                    .remove(&edited.group);
                self.connection_manager.scroll_to_profile = Some(edited.id);
            }
            Err("Save or discard the connection form before opening another connection.".into())
        } else {
            match self.prefs.saved_connections.profile(id).cloned() {
                Some(profile) => {
                    self.connection_manager.select(profile);
                    Ok(())
                }
                None => Err("Connection no longer exists.".into()),
            }
        };
        if let Err(error) = &result {
            self.connection_manager.error = Some(error.clone());
        }
        result
    }
    /// Second step, repeated while it returns `Ok(false)`: once the saved password
    /// has loaded, open the selected profile as the manager's own Connect does.
    pub(crate) fn open_selected_connection(&mut self, id: ProfileId) -> Result<bool, String> {
        self.poll_credentials();
        let selected = self
            .connection_manager
            .draft
            .as_ref()
            .is_some_and(|draft| draft.id == id);
        // A password that could not be read has to reach the user: connecting now
        // would save an empty one in its place.
        let result: Result<bool, String> =
            if let Some(error) = self.connection_manager.error.clone() {
                Err(error)
            } else if !selected {
                Err("Another connection was selected before this one opened.".into())
            } else if self.connection_manager.loading_password() {
                Ok(false)
            } else {
                self.connection_action(Action::OpenWindow).map(|()| true)
            };
        if let Err(error) = &result {
            self.connection_manager.error = Some(error.clone());
        }
        result
    }
    /// The saved profile in the manager's form.
    #[cfg(test)]
    pub(crate) fn manager_draft_id(&self) -> Option<ProfileId> {
        self.connection_manager.draft.as_ref().map(|draft| draft.id)
    }
    /// Start a new connection draft, as the manager's own New button does.
    pub(crate) fn start_new_connection(&mut self) {
        if self.connection_manager.dirty(&self.prefs.saved_connections) {
            self.connection_manager.error =
                Some("Save or discard the connection form before adding another.".into());
        } else {
            self.connection_manager.new_connection =
                Some(crate::connector_picker::Picker::default());
        }
    }
    /// The saved-connection list's sections in display order, from the order the
    /// manager keeps: worked out again only when the list or its options change.
    pub(crate) fn connection_list_sections(
        &mut self,
    ) -> std::sync::Arc<[crate::connection_profiles::ListSection]> {
        self.connection_manager
            .list_view
            .sections(&self.prefs.saved_connections, &self.prefs.connection_list)
    }
    /// How many times the kept list order and its search matches were worked out.
    #[cfg(test)]
    pub(crate) fn connection_list_computed(&self) -> (usize, usize) {
        self.connection_manager.list_view.computed
    }
}

/// The manager list's row, for the switcher's lists. The switcher always shows the
/// address, whatever the manager list's own option says. `trailing` is the room it
/// keeps at the row's end for the mark it draws there: the text is cut short of it.
pub(crate) fn saved_connection_row(
    ui: &mut egui::Ui,
    profile: &Profile,
    selected: bool,
    trailing: f32,
) -> egui::Response {
    let (response, hover) = connection_row(ui, profile, selected, true, trailing);
    match hover {
        Some(hover) => response.on_hover_text(hover),
        None => response,
    }
}

fn jdbc_runtime_path(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut String,
    field: ProfileFile,
    pick: &mut Option<ProfileFile>,
) {
    let mut selected = (!path.is_empty()).then(|| PathBuf::from(&*path));
    form_path(ui, label, &mut selected, field, pick);
    *path = selected
        .map(|value| value.display().to_string())
        .unwrap_or_default();
}

#[cfg(test)]
mod tests {
    use super::*;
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
    #[test]
    fn every_catalog_factory_roundtrips_profile_without_session_credentials() {
        let ctx = egui::Context::default();
        let mut seen = std::collections::BTreeSet::new();
        for connector in crate::connector_catalog::Connector::ALL {
            let mut app = Rustable::with_launcher_preferences(&ctx, Preferences::default());
            app.connection_action(
                connector_action(connector).expect("Every listed connector needs a factory"),
            )
            .unwrap();
            app.connection_manager.password = "session-secret-must-not-enter-profiles".into();
            app.connection_manager.sentinel_password =
                "sentinel-secret-must-not-enter-profiles".into();
            let profile = app.connection_manager.draft.as_mut().unwrap();
            profile.name = connector.metadata().name.into();
            profile.environment = "Production audit".into();
            profile.color = [12, 34, 56];
            profile.remember_password = true;
            assert_eq!(
                connection_preview_note(&profile.connection),
                connector.preview_note()
            );
            assert_eq!(
                crate::connector_catalog::Connector::for_connection(&profile.connection),
                connector
            );
            let encoded = serde_json::to_string(profile).unwrap();
            assert!(!encoded.contains("secret-must-not-enter-profiles"));
            let restored: Profile = serde_json::from_str(&encoded).unwrap();
            assert_eq!(&restored, profile, "{connector:?}");
            assert!(
                seen.insert(profile.connection.engine_name()),
                "Distinct picker products must remain distinct profiles: {connector:?}"
            );
        }
        assert_eq!(seen.len(), 25);
    }
    #[test]
    fn successful_save_reports_exact_saved_draft_and_revision() {
        let ctx = egui::Context::default();
        let mut app = Rustable::with_launcher_preferences(&ctx, Preferences::default());
        app.connection_manager.select(Profile::draft(
            "Saved feedback".into(),
            ConnectionKind::SQLite {
                path: PathBuf::from("/tmp/feedback.sqlite"),
            },
        ));
        app.connection_action(Action::Save(false)).unwrap();
        assert!(!app.connection_manager.dirty(&app.prefs.saved_connections));
        let (saved, revision) = app.connection_manager.saved_feedback.as_ref().unwrap();
        assert_eq!(Some(saved), app.connection_manager.draft.as_ref());
        assert_eq!(*revision, app.connection_manager.password_revision);
        assert!(app.prefs.saved_connections.profile(saved.id).is_some());
        app.connection_manager.password_revision += 1;
        assert!(app.connection_manager.dirty(&app.prefs.saved_connections));
        app.connection_action(Action::Save(false)).unwrap();
        assert!(!app.connection_manager.dirty(&app.prefs.saved_connections));
        app.connection_manager.draft.as_mut().unwrap().name = "Unsaved change".into();
        assert!(app.connection_manager.dirty(&app.prefs.saved_connections));
        assert_ne!(
            app.connection_manager
                .saved_feedback
                .as_ref()
                .map(|(saved, _)| saved),
            app.connection_manager.draft.as_ref()
        );
    }

    #[test]
    fn redis_tls_picker_keeps_encryption_when_verification_is_disabled() {
        use crate::redis_settings::TlsMode;
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        app.connection_action(Action::NewRedis).unwrap();
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        manager_click(
            &ctx,
            &mut app,
            painted_text(&output, "Verify full").unwrap(),
            egui::PointerButton::Primary,
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        manager_click(
            &ctx,
            &mut app,
            painted_text(&output, TlsMode::Require.label()).unwrap(),
            egui::PointerButton::Primary,
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Encrypted; server identity is not verified.").is_some());
        let ConnectionKind::Redis(profile) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert!(profile.tls);
        assert!(!profile.verify_tls);
        for (tls, verify) in [(true, true), (true, false), (false, true)] {
            let ConnectionKind::Redis(profile) =
                &mut app.connection_manager.draft.as_mut().unwrap().connection
            else {
                panic!()
            };
            profile.tls = tls;
            profile.verify_tls = verify;
            app.connection_manager.probe_message = None;
            app.connection_manager
                .apply_probe_event(ProbeEvent::Finished);
            assert_eq!(
                app.connection_manager.probe_message.as_deref(),
                Some(
                    format!(
                        "Connection test succeeded · TLS mode: {}",
                        TlsMode::from_flags(tls, verify).label()
                    )
                    .as_str()
                )
            );
        }
    }

    #[test]
    fn sentinel_tls_picker_and_summary_keep_policies_independent() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        app.connection_action(Action::NewRedis).unwrap();
        let ConnectionKind::Redis(profile) =
            &mut app.connection_manager.draft.as_mut().unwrap().connection
        else {
            panic!()
        };
        profile.sentinel = Some(Default::default());
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        manager_click(
            &ctx,
            &mut app,
            painted_text(&output, "Verify full").unwrap(),
            egui::PointerButton::Primary,
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        manager_click(
            &ctx,
            &mut app,
            painted_text(&output, "Require TLS (unverified)").unwrap(),
            egui::PointerButton::Primary,
        );
        let ConnectionKind::Redis(profile) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert!(profile.verify_tls);
        assert!(profile.sentinel.as_ref().unwrap().tls);
        assert!(!profile.sentinel.as_ref().unwrap().verify_tls);
        app.connection_manager
            .apply_probe_event(ProbeEvent::Finished);
        assert_eq!(
            app.connection_manager.probe_message.as_deref(),
            Some(
                "Connection test succeeded · Primary TLS: Verify full · Sentinel TLS: Require TLS (unverified)"
            )
        );
    }

    #[test]
    fn postgres_tls_picker_changes_policy_and_probe_summary_does_not_claim_verification() {
        use crate::connection::PostgresTlsMode;
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        app.connection_manager.draft = Some(Profile::draft(
            "PostgreSQL".into(),
            ConnectionKind::Postgres(PostgresProfile::default()),
        ));
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        let position = painted_text(&output, "Verify full").unwrap();
        manager_click(&ctx, &mut app, position, egui::PointerButton::Primary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        for mode in PostgresTlsMode::ALL {
            assert!(
                painted_text(
                    &output,
                    &format!("{}\n{}", mode.label(), mode.description())
                )
                .is_some()
            );
        }
        let position = painted_text(
            &output,
            &format!("Require\n{}", PostgresTlsMode::Require.description()),
        )
        .unwrap();
        manager_click(&ctx, &mut app, position, egui::PointerButton::Primary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, PostgresTlsMode::Require.description()).is_some());
        let ConnectionKind::Postgres(profile) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert_eq!(profile.tls, PostgresTlsMode::Require);
        for mode in PostgresTlsMode::ALL {
            let ConnectionKind::Postgres(profile) =
                &mut app.connection_manager.draft.as_mut().unwrap().connection
            else {
                panic!()
            };
            profile.tls = mode;
            app.connection_manager.probe_message = None;
            app.connection_manager
                .apply_probe_event(ProbeEvent::Finished);
            assert_eq!(
                app.connection_manager.probe_message.as_deref(),
                Some(format!("Connection test succeeded · TLS mode: {}", mode.label()).as_str())
            );
        }
    }

    #[test]
    fn connection_test_summary_distinguishes_tls_and_preserves_failures() {
        for tls in [false, true] {
            for kind in [
                ConnectionKind::Mysql(crate::connection_profiles::MysqlProfile {
                    tls,
                    ..Default::default()
                }),
                ConnectionKind::MariaDb(crate::connection_profiles::MysqlProfile {
                    tls,
                    ..Default::default()
                }),
            ] {
                let mut manager = Manager {
                    draft: Some(Profile::draft("Test".into(), kind)),
                    ..Default::default()
                };
                manager.apply_probe_event(ProbeEvent::Success(vec![ProbeField::Host]));
                manager.apply_probe_event(ProbeEvent::Finished);
                assert_eq!(
                    manager.probe_message.as_deref(),
                    Some(if tls {
                        "Connection test succeeded · TLS verified"
                    } else {
                        "Connection test succeeded · Database TLS disabled"
                    })
                );
                manager.probe_message = None;
                manager.apply_probe_event(ProbeEvent::Failed(
                    vec![ProbeField::Tls],
                    "Certificate rejected".into(),
                ));
                manager.apply_probe_event(ProbeEvent::Finished);
                assert_eq!(
                    manager.probe_message.as_deref(),
                    Some("Certificate rejected")
                );
            }
        }
    }

    #[test]
    fn mysql_and_mariadb_profiles_open_windows_without_persisting_passwords() {
        for maria in [false, true] {
            let mut app = app();
            app.connection_action(Action::NewMysql(maria)).unwrap();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            draft.name = if maria {
                "MariaDB fixture"
            } else {
                "MySQL fixture"
            }
            .into();
            let config = match &mut draft.connection {
                ConnectionKind::Mysql(config)
                | ConnectionKind::MariaDb(config)
                | ConnectionKind::SingleStore(config) => config,
                _ => panic!("MySQL-compatible profile expected"),
            };
            config.host = "127.0.0.1".into();
            config.database = "rustable_test".into();
            config.port = if maria { 43317 } else { 43316 };
            app.connection_manager.password = "MYSQL_WINDOW_SECRET".into();
            app.connection_action(Action::Save(true)).unwrap();
            let requests = app.take_window_requests();
            assert_eq!(requests.len(), 1);
            assert!(
                matches!(&requests[0].connection, crate::session_windows::WindowConnection::Mysql(config)
                if config.password == "MYSQL_WINDOW_SECRET" && config.database == "rustable_test")
            );
            let json = serde_json::to_string(&app.prefs.saved_connections).unwrap();
            assert!(!json.contains("MYSQL_WINDOW_SECRET"));
            let restored: crate::connection_profiles::ConnectionProfiles =
                serde_json::from_str(&json).unwrap();
            assert_eq!(restored.profiles.len(), 1);
            assert_eq!(
                restored.profiles[0].connection,
                app.prefs.saved_connections.profiles[0].connection
            );
            assert!(app.pending.is_none());
        }
    }
    include!("redis_connection_benchmark.rs");
    include!("click_benchmark.rs");
    include!("connection_list_benchmark.rs");
    include!("postgres_connection_benchmark.rs");
    fn app() -> Rustable {
        let mut app = Rustable::with_preferences(&egui::Context::default(), Preferences::default());
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while app.pending.is_some() && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.pending.is_none());
        app
    }
    #[test]
    #[ignore = "manual delete confirmation CPU measurements"]
    fn connection_delete_dialog_frame_benchmark() {
        for width in [500.0, 1100.0] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::NewRedis).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = "Production cache".repeat(20);
            app.connection_action(Action::Save(false)).unwrap();
            let id = app.connection_manager.draft.as_ref().unwrap().id;
            app.connection_action(Action::RequestDelete(id)).unwrap();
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
                    |ctx| app.connection_delete_confirmation(ctx),
                );
                let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            assert!(app.prefs.saved_connections.profile(id).is_some());
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(&format!("connection/delete-dialog/{width}"), &samples);
        }
    }

    #[test]
    fn deleting_saved_connection_requires_confirmation_and_cancel_preserves_draft() {
        let mut app = app();
        app.connection_action(Action::NewRedis).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Production cache".into();
        app.connection_action(Action::Save(false)).unwrap();
        let id = app.connection_manager.draft.as_ref().unwrap().id;
        app.connection_manager.draft.as_mut().unwrap().name = "Unsaved name".into();
        app.connection_action(Action::RequestDelete(id)).unwrap();
        assert!(app.prefs.saved_connections.profile(id).is_some());
        assert!(
            !app.connection_manager
                .credential_pending
                .iter()
                .any(|pending| matches!(pending.kind, CredentialKind::Delete))
        );
        let ctx = egui::Context::default();
        for frame in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    events: if frame == 2 {
                        vec![egui::Event::Key {
                            key: egui::Key::Escape,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                |ctx| app.connection_delete_confirmation(ctx),
            );
        }
        assert!(app.connection_manager.pending_delete.is_none());
        assert!(app.prefs.saved_connections.profile(id).is_some());
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Unsaved name"
        );
        app.resolve_connection_delete(true);
        assert!(app.prefs.saved_connections.profile(id).is_some());
        app.connection_action(Action::RequestDelete(id)).unwrap();
        app.resolve_connection_delete(true);
        assert!(app.prefs.saved_connections.profile(id).is_none());
        assert!(app.connection_manager.draft.is_none());
    }

    #[test]
    fn probe_fill_stays_inside_input_without_changing_layout() {
        for width in [300.0, 700.0] {
            let ctx = egui::Context::default();
            let render = |status: Option<FieldStatus>| {
                ctx.data_mut(|data| {
                    data.insert_temp(
                        egui::Id::new("connection-probe-status"),
                        status
                            .map(|status| vec![(ProbeField::Host, status)])
                            .unwrap_or_default(),
                    )
                });
                ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_max_width(width);
                        form_text(
                            ui,
                            "Host",
                            &mut "localhost".to_owned(),
                            false,
                            Some(ProbeField::Host),
                        );
                    });
                })
            };
            let input_rect = |output: &egui::FullOutput, fill| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Rect(rect) if rect.fill == fill => Some(rect.rect),
                        _ => None,
                    })
                    .unwrap()
            };
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let plain = render(None);
                let rect = input_rect(&plain, ctx.style().visuals.extreme_bg_color);
                for (status, fill) in [
                    (
                        FieldStatus::Success,
                        if dark {
                            Color32::from_rgb(31, 55, 41)
                        } else {
                            Color32::from_rgb(231, 245, 235)
                        },
                    ),
                    (
                        FieldStatus::Failed("Connection refused".into()),
                        if dark {
                            Color32::from_rgb(65, 35, 39)
                        } else {
                            Color32::from_rgb(253, 234, 234)
                        },
                    ),
                ] {
                    assert_eq!(input_rect(&render(Some(status)), fill), rect);
                }
            }
        }
    }

    #[test]
    fn port_text_is_compact_left_aligned_and_invalid_input_is_retained() {
        let ctx = egui::Context::default();
        let mut host = "localhost".to_owned();
        let mut port = 5432;
        let mut host_rect = egui::Rect::NOTHING;
        let mut port_rect = egui::Rect::NOTHING;
        let mut port_id = egui::Id::NULL;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_max_width(400.0);
                ui.spacing_mut().interact_size.y = 28.0;
                host_rect = ui
                    .scope(|ui| form_text(ui, "Host", &mut host, false, Some(ProbeField::Host)))
                    .response
                    .rect;
                port_rect = ui
                    .scope(|ui| {
                        port_id = ui.make_persistent_id((
                            "connection-port-text",
                            format!("{:?}", ProbeField::Port),
                            1_u64,
                        ));
                        assert!(form_port(ui, &mut port, ProbeField::Port, 1));
                    })
                    .response
                    .rect;
            });
        });
        assert!(
            (host_rect.height() - port_rect.height()).abs() < 1.0,
            "host {host_rect:?}, port {port_rect:?}"
        );
        let number = painted_text(&output, "5432").unwrap();
        assert!(
            number.x < port_rect.left() + 195.0,
            "numeric value should sit at the left input edge"
        );
        assert!(port_rect.width() <= 245.0, "port input should be compact");
        ctx.data_mut(|data| {
            data.insert_temp(
                port_id,
                PortEdit {
                    text: "999999".into(),
                    committed: 5432,
                },
            )
        });
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.scope(|ui| {
                    form_text(ui, "Host", &mut host, false, Some(ProbeField::Host));
                });
                ui.scope(|ui| {
                    assert!(!form_port(ui, &mut port, ProbeField::Port, 1));
                });
            });
        });
        assert_eq!(
            port, 5432,
            "invalid transient text must not change the connection port"
        );
        assert_eq!(
            ctx.data(|data| data.get_temp::<PortEdit>(port_id))
                .unwrap()
                .text,
            "999999"
        );
    }

    fn settle_credentials(app: &mut Rustable) {
        let start = std::time::Instant::now();
        while !app.connection_manager.credential_pending.is_empty() {
            app.poll_credentials();
            assert!(start.elapsed() < std::time::Duration::from_secs(3));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    #[test]
    fn sentinel_keychain_failures_only_disable_the_failed_credential_scope() {
        use crate::credential_store::{Backend, MemoryBackend};
        struct SelectiveFailure {
            inner: MemoryBackend,
            fail_sentinel: bool,
        }
        impl Backend for SelectiveFailure {
            fn read(&self, account: &str) -> Result<Option<String>, String> {
                self.inner.read(account)
            }
            fn write(&self, account: &str, password: &str) -> Result<(), String> {
                if account.contains("-redis-sentinel-") == self.fail_sentinel {
                    Err("simulated secure-store failure".into())
                } else {
                    self.inner.write(account, password)
                }
            }
            fn delete(&self, account: &str) -> Result<(), String> {
                self.inner.delete(account)
            }
        }
        for fail_sentinel in [false, true] {
            let mut app = app();
            app.connection_manager.credentials = Some(CredentialWorker::with_backend(
                std::sync::Arc::new(SelectiveFailure {
                    inner: MemoryBackend::default(),
                    fail_sentinel,
                }),
            ));
            app.connection_action(Action::NewRedis).unwrap();
            let profile = app.connection_manager.draft.as_mut().unwrap();
            profile.name = "Scoped failure".into();
            let ConnectionKind::Redis(settings) = &mut profile.connection else {
                panic!()
            };
            settings.sentinel = Some(Default::default());
            app.connection_manager.password = "DATA_ONLY_IN_MEMORY_ON_FAILURE".into();
            app.connection_manager.sentinel_password = "SENTINEL_ONLY_IN_MEMORY_ON_FAILURE".into();
            app.connection_action(Action::Save(false)).unwrap();
            settle_credentials(&mut app);
            let profile = app.connection_manager.draft.as_ref().unwrap();
            assert_eq!(
                remembers(profile, CredentialPurpose::Database),
                fail_sentinel
            );
            assert_eq!(
                remembers(profile, CredentialPurpose::RedisSentinel),
                !fail_sentinel
            );
            assert_eq!(
                app.prefs.saved_connections.profile(profile.id),
                Some(profile)
            );
            assert_eq!(
                app.connection_manager.password,
                "DATA_ONLY_IN_MEMORY_ON_FAILURE"
            );
            assert_eq!(
                app.connection_manager.sentinel_password,
                "SENTINEL_ONLY_IN_MEMORY_ON_FAILURE"
            );
            assert!(
                app.connection_manager
                    .error
                    .as_ref()
                    .unwrap()
                    .contains("session-only")
            );
            assert!(app.connection_manager.saved_feedback.is_none());
        }
    }
    #[test]
    fn sentinel_credentials_survive_scoped_edits_and_private_window_handoff() {
        use crate::credential_store::{Backend, MemoryBackend};
        let backend = std::sync::Arc::new(MemoryBackend::default());
        let mut app = app();
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(backend.clone()));
        app.connection_action(Action::NewRedis).unwrap();
        let profile = app.connection_manager.draft.as_mut().unwrap();
        profile.name = "Sentinel profile".into();
        let ConnectionKind::Redis(settings) = &mut profile.connection else {
            panic!()
        };
        settings.sentinel = Some(Default::default());
        app.connection_manager.password = "REDIS_DATA_SECRET_A".into();
        app.connection_manager.sentinel_password = "SENTINEL_SECRET_A".into();
        app.connection_action(Action::Save(false)).unwrap();
        settle_credentials(&mut app);
        let profile = app.connection_manager.draft.clone().unwrap();
        let id = profile.id;
        assert!(remembers(&profile, CredentialPurpose::Database));
        assert!(remembers(&profile, CredentialPurpose::RedisSentinel));
        app.connection_manager.select(profile);
        // Only the discovery read becomes stale; the data password still loads.
        app.connection_manager.sentinel_password = "SENTINEL_TYPED_SECRET".into();
        app.connection_manager.sentinel_password_revision += 1;
        settle_credentials(&mut app);
        assert_eq!(app.connection_manager.password, "REDIS_DATA_SECRET_A");
        assert_eq!(
            app.connection_manager.sentinel_password,
            "SENTINEL_TYPED_SECRET"
        );
        app.connection_action(Action::OpenWindow).unwrap();
        settle_credentials(&mut app);
        let crate::session_windows::WindowConnection::Redis {
            password,
            sentinel_password,
            ..
        } = &app.window_requests.last().unwrap().connection
        else {
            panic!()
        };
        assert_eq!(password, "REDIS_DATA_SECRET_A");
        assert_eq!(sentinel_password, "SENTINEL_TYPED_SECRET");
        let mut storage = Storage::default();
        app.save_with_window_documents(&mut storage, vec![]);
        assert!(!storage.0["workspace"].contains("SECRET"));
        let copied = app.prefs.saved_connections.duplicate_profile(id).unwrap();
        let copied = app.prefs.saved_connections.profile(copied).unwrap();
        assert!(!remembers(copied, CredentialPurpose::Database));
        assert!(!remembers(copied, CredentialPurpose::RedisSentinel));
        app.connection_action(Action::Delete(id)).unwrap();
        settle_credentials(&mut app);
        assert!(
            backend
                .read(&format!("connection-{}-password", id.0))
                .unwrap()
                .is_none()
        );
        assert!(
            backend
                .read(&format!("connection-{}-redis-sentinel-password", id.0))
                .unwrap()
                .is_none()
        );
        assert!(app.connection_manager.password.is_empty());
        assert!(app.connection_manager.sentinel_password.is_empty());
    }
    #[test]
    fn saving_automatically_remembers_and_updates_password_without_serializing_it() {
        for action in [
            Action::New(true),
            Action::NewMysql(false),
            Action::NewMysql(true),
            Action::NewRedis,
        ] {
            let mut app = app();
            app.connection_action(action).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = "Secure profile".into();
            app.connection_manager
                .draft
                .as_mut()
                .unwrap()
                .remember_password = false;
            app.connection_manager.password = "CREDENTIAL_SECRET".into();
            app.connection_action(Action::Save(false)).unwrap();
            settle_credentials(&mut app);
            let profile = app.connection_manager.draft.clone().unwrap();
            let id = profile.id;
            app.connection_manager.select(profile);
            assert!(app.connection_manager.loading_password());
            assert!(app.connection_action(Action::Save(true)).is_err());
            settle_credentials(&mut app);
            assert_eq!(app.connection_manager.password, "CREDENTIAL_SECRET");
            let mut storage = Storage::default();
            app.save_with_window_documents(&mut storage, vec![]);
            assert!(!storage.0["workspace"].contains("CREDENTIAL_SECRET"));
            app.connection_manager
                .draft
                .as_mut()
                .unwrap()
                .remember_password = false;
            app.connection_manager.password = "UPDATED_SECRET".into();
            app.connection_action(Action::Save(false)).unwrap();
            settle_credentials(&mut app);
            let remembered = app.prefs.saved_connections.profile(id).unwrap().clone();
            assert!(remembered.remember_password);
            app.connection_manager.select(remembered);
            settle_credentials(&mut app);
            assert_eq!(app.connection_manager.password, "UPDATED_SECRET");
            app.connection_action(Action::Delete(id)).unwrap();
            settle_credentials(&mut app);
        }
    }
    struct LockedCredentials;
    impl crate::credential_store::Backend for LockedCredentials {
        fn read(&self, _: &str) -> Result<Option<String>, String> {
            Err("locked".into())
        }
        fn write(&self, _: &str, _: &str) -> Result<(), String> {
            Err("locked".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err("locked".into())
        }
    }
    #[test]
    fn unavailable_keychain_keeps_password_session_only_and_delete_failure_is_retryable() {
        let mut app = app();
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(
            std::sync::Arc::new(LockedCredentials),
        ));
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Locked store".into();
        app.connection_manager
            .draft
            .as_mut()
            .unwrap()
            .remember_password = true;
        app.connection_manager.password = "SESSION_ONLY".into();
        app.connection_action(Action::Save(false)).unwrap();
        settle_credentials(&mut app);
        let id = app.connection_manager.draft.as_ref().unwrap().id;
        assert!(
            !app.prefs
                .saved_connections
                .profile(id)
                .unwrap()
                .remember_password
        );
        assert!(
            !app.connection_manager
                .draft
                .as_ref()
                .unwrap()
                .remember_password
        );
        assert_eq!(app.connection_manager.password, "SESSION_ONLY");
        assert!(
            app.connection_manager
                .error
                .as_deref()
                .unwrap()
                .contains("session-only")
        );
        app.connection_manager
            .queue_credential(id, CredentialOperation::Delete);
        settle_credentials(&mut app);
        assert!(
            app.connection_manager
                .credential_delete_retry
                .contains(&(id, CredentialPurpose::Database))
        );
        app.connection_action(Action::Save(false)).unwrap();
        assert!(
            app.connection_manager
                .credential_pending
                .iter()
                .any(|pending| matches!(pending.kind, CredentialKind::Delete))
        );
        settle_credentials(&mut app);
    }
    struct DelayedCredentials {
        release: std::sync::Mutex<bool>,
        ready: std::sync::Condvar,
    }
    impl crate::credential_store::Backend for DelayedCredentials {
        fn read(&self, _: &str) -> Result<Option<String>, String> {
            let mut release = self.release.lock().unwrap();
            while !*release {
                release = self.ready.wait(release).unwrap();
            }
            Ok(Some("OLD_STORED_SECRET".into()))
        }
        fn write(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }
    #[test]
    fn delayed_secure_reads_cannot_overwrite_typed_password_or_another_profile() {
        for switch_profile in [false, true] {
            let mut app = app();
            let backend = std::sync::Arc::new(DelayedCredentials {
                release: std::sync::Mutex::new(false),
                ready: std::sync::Condvar::new(),
            });
            app.connection_manager.credentials =
                Some(CredentialWorker::with_backend(backend.clone()));
            let mut profile = Profile::draft(
                "Remembered".into(),
                ConnectionKind::Postgres(PostgresProfile::default()),
            );
            profile.id = ProfileId(123);
            profile.remember_password = true;
            app.connection_manager.select(profile);
            if switch_profile {
                app.connection_manager.select(Profile::draft(
                    "Other".into(),
                    ConnectionKind::Postgres(PostgresProfile::default()),
                ));
            }
            app.connection_manager.password = "TYPED_NOW".into();
            app.connection_manager.password_revision += 1;
            *backend.release.lock().unwrap() = true;
            backend.ready.notify_all();
            settle_credentials(&mut app);
            assert_eq!(app.connection_manager.password, "TYPED_NOW");
        }
    }

    #[test]
    fn probe_progress_is_field_specific_and_edits_invalidate_results() {
        let mut manager = Manager::default();
        manager.select(Profile::draft(
            "Test".into(),
            ConnectionKind::Postgres(PostgresProfile::default()),
        ));
        manager.probe_snapshot = Some((
            manager.draft.clone().unwrap(),
            manager.password.clone(),
            manager.sentinel_password.clone(),
        ));
        manager.apply_probe_event(ProbeEvent::Success(vec![
            ProbeField::SshHost,
            ProbeField::SshIdentity,
        ]));
        manager.apply_probe_event(ProbeEvent::Running(vec![
            ProbeField::Host,
            ProbeField::User,
            ProbeField::Password,
        ]));
        manager.apply_probe_event(ProbeEvent::Failed(
            vec![ProbeField::Password, ProbeField::User],
            "Authentication rejected (28P01)".into(),
        ));
        manager.apply_probe_event(ProbeEvent::Finished);
        assert!(
            manager
                .probe_status
                .contains(&(ProbeField::SshIdentity, FieldStatus::Success))
        );
        assert!(
            manager
                .probe_status
                .iter()
                .any(|(field, status)| *field == ProbeField::Password
                    && matches!(status, FieldStatus::Failed(_)))
        );
        assert_eq!(
            manager.probe_message.as_deref(),
            Some("Authentication rejected (28P01)")
        );
        manager.password = "changed".into();
        manager.poll_probe();
        assert!(manager.probe_status.is_empty());
        assert!(manager.probe_snapshot.is_none());
        assert!(manager.probe_message.is_none());
    }

    #[test]
    fn testing_sqlite_does_not_save_connect_or_queue_a_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("probe.sqlite");
        rusqlite::Connection::open(&path).unwrap();
        let mut app = app();
        app.connection_manager.select(Profile::draft(
            "Unsaved test".into(),
            ConnectionKind::SQLite { path },
        ));
        app.connection_manager
            .start_probe(&egui::Context::default());
        let start = std::time::Instant::now();
        while app.connection_manager.probe.is_some() {
            app.connection_manager.poll_probe();
            assert!(start.elapsed() < std::time::Duration::from_secs(3));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            app.connection_manager
                .probe_status
                .contains(&(ProbeField::File, FieldStatus::Success))
        );
        assert!(app.pending.is_none());
        assert!(app.take_window_requests().is_empty());
        assert!(app.prefs.saved_connections.profiles.is_empty());
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id.0, 0);
    }

    fn connect_saved_test_session(app: &mut Rustable) {
        app.connection_action(Action::Save(true)).unwrap();
        let request = app.take_window_requests().pop().unwrap();
        let identity = request.identity.unwrap();
        match request.connection {
            crate::session_windows::WindowConnection::Sqlite(path) => app.dispatch(
                Command::Open(Some(path.clone())),
                Pending::ConnectProfile {
                    recent: Some(path),
                    identity,
                },
            ),
            _ => panic!("SQLite identity fixture expected"),
        }
    }

    fn manager_frame(
        ctx: &egui::Context,
        app: &mut Rustable,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.connections_window(ctx),
        )
    }
    fn painted_text(output: &egui::FullOutput, value: &str) -> Option<egui::Pos2> {
        fn find(shape: &egui::Shape, value: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == value => {
                    Some(text.pos + text.galley.size() * 0.5)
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
    fn manager_click(
        ctx: &egui::Context,
        app: &mut Rustable,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) {
        for pressed in [true, false] {
            let _ = manager_frame(
                ctx,
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }
    #[test]
    fn double_click_opens_saved_connection_in_filtered_and_normal_list() {
        for filtering in [false, true] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::New(false)).unwrap();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            draft.name = "Double click fixture".into();
            draft.connection = ConnectionKind::SQLite {
                path: PathBuf::from(":memory:"),
            };
            app.connection_action(Action::Save(false)).unwrap();
            let id = app.connection_manager.draft.as_ref().unwrap().id;
            app.connections = true;
            if filtering {
                app.connection_manager.search = "Double click".into();
            }
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let pos = painted_text(&output, "Double click fixture").unwrap();
            manager_click(&ctx, &mut app, pos, egui::PointerButton::Primary);
            assert!(app.window_requests.is_empty(), "single click only selects");
            manager_click(&ctx, &mut app, pos, egui::PointerButton::Primary);
            assert_eq!(app.window_requests.len(), 1);
            assert_eq!(app.window_requests[0].identity.as_ref().unwrap().id, id);
        }
    }

    #[test]
    fn batched_native_double_click_opens_only_the_clicked_profile_and_preserves_dirty_guard() {
        for filtering in [false, true] {
            for dirty in [false, true] {
                let ctx = egui::Context::default();
                let mut app = app();
                let mut ids = Vec::new();
                for name in ["Native first", "Native second"] {
                    app.connection_action(Action::New(false)).unwrap();
                    let draft = app.connection_manager.draft.as_mut().unwrap();
                    draft.name = name.into();
                    draft.connection = ConnectionKind::SQLite {
                        path: PathBuf::from(":memory:"),
                    };
                    app.connection_action(Action::Save(false)).unwrap();
                    ids.push(app.connection_manager.draft.as_ref().unwrap().id);
                }
                app.connections = true;
                if filtering {
                    app.connection_manager.search = "Native".into();
                }
                if dirty {
                    app.connection_manager.draft.as_mut().unwrap().name = "Unsaved changes".into();
                }
                manager_frame(&ctx, &mut app, vec![]);
                let output = manager_frame(&ctx, &mut app, vec![]);
                let pos = painted_text(&output, "Native first").unwrap();
                let mut events = vec![egui::Event::PointerMoved(pos)];
                for count in [1, 2] {
                    for pressed in [true, false] {
                        events.push(egui::Event::PointerClickCount(count));
                        events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                manager_frame(&ctx, &mut app, events);
                if dirty {
                    assert!(app.window_requests.is_empty());
                    assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[1]);
                    assert_eq!(
                        app.connection_manager.draft.as_ref().unwrap().name,
                        "Unsaved changes"
                    );
                } else {
                    assert_eq!(app.window_requests.len(), 1);
                    assert_eq!(app.window_requests[0].identity.as_ref().unwrap().id, ids[0]);
                }
            }
        }
    }

    /// Save a connection from its own form, as a user does: `action` opens the form
    /// and `edit` fills it in.
    fn save_from_the_form(
        app: &mut Rustable,
        action: Action,
        name: &str,
        edit: impl FnOnce(&mut Profile),
    ) -> ProfileId {
        app.connection_action(action).unwrap();
        let draft = app.connection_manager.draft.as_mut().unwrap();
        draft.name = name.into();
        edit(draft);
        app.connection_action(Action::Save(false)).unwrap();
        settle_credentials(app);
        app.connection_manager.draft.as_ref().unwrap().id
    }
    /// The manager as it starts: the saved connections listed, none selected and no
    /// form open, reading passwords from `backend`.
    fn start_the_manager(
        app: &mut Rustable,
        backend: std::sync::Arc<dyn crate::credential_store::Backend>,
    ) {
        settle_credentials(app);
        app.connection_manager = Manager {
            credentials: Some(CredentialWorker::with_backend(backend)),
            ..Default::default()
        };
        app.connections = true;
    }
    /// A double-click as egui gets one from the pointer: press, release, press and
    /// release at one position, a frame apart, well inside its double-click time.
    fn manager_double_click(ctx: &egui::Context, app: &mut Rustable, pos: egui::Pos2) {
        for _ in 0..2 {
            manager_click(ctx, app, pos, egui::PointerButton::Primary);
        }
    }
    fn opened(app: &Rustable) -> Vec<ProfileId> {
        app.window_requests
            .iter()
            .map(|request| request.identity.as_ref().unwrap().id)
            .collect()
    }
    const DOUBLE_CLICK_TARGET: &str = "Quarry ledger, the reporting replica of the second region";
    fn memory_sqlite(draft: &mut Profile) {
        draft.connection = ConnectionKind::SQLite {
            path: PathBuf::from(":memory:"),
        };
    }

    #[test]
    fn double_click_opens_a_saved_connection_whatever_untouched_form_is_up() {
        use crate::connector_catalog::Connector;
        // No form at all, then every connector's form twice: showing a saved
        // connection that a click selected, and showing a new one nobody typed in.
        let mut states = vec![None];
        for connector in Connector::ALL {
            states.extend([Some((connector, true)), Some((connector, false))]);
        }
        let mut saved_kinds = 0;
        for state in states {
            let ctx = egui::Context::default();
            let mut app = app();
            let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
            app.connection_manager.credentials =
                Some(CredentialWorker::with_backend(backend.clone()));
            let target = save_from_the_form(
                &mut app,
                Action::New(false),
                DOUBLE_CLICK_TARGET,
                memory_sqlite,
            );
            let other = match state {
                Some((connector, true)) => {
                    app.connection_action(connector_action(connector).unwrap())
                        .unwrap();
                    let draft = app.connection_manager.draft.as_mut().unwrap();
                    draft.name = "Other".into();
                    // A form that cannot be saved as it opens has no saved
                    // connection to stand for.
                    if app.connection_action(Action::Save(false)).is_err() {
                        continue;
                    }
                    saved_kinds += 1;
                    settle_credentials(&mut app);
                    Some(app.prefs.saved_connections.profiles.last().unwrap().id)
                }
                _ => None,
            };
            start_the_manager(&mut app, backend);
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            match state {
                None => assert!(app.connection_manager.draft.is_none()),
                Some((_, true)) => {
                    let row = painted_text(&output, "Other").unwrap();
                    manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
                }
                Some((connector, false)) => app
                    .connection_action(connector_action(connector).unwrap())
                    .unwrap(),
            }
            // The form is drawn, and a saved password read, before the double-click.
            for _ in 0..3 {
                manager_frame(&ctx, &mut app, vec![]);
                settle_credentials(&mut app);
            }
            let shown = app.connection_manager.draft.as_ref().map(|draft| draft.id);
            assert_eq!(shown, state.map(|_| other.unwrap_or(ProfileId(0))));
            assert!(opened(&app).is_empty(), "{state:?}");
            let output = manager_frame(&ctx, &mut app, vec![]);
            let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
            manager_double_click(&ctx, &mut app, row);
            assert_eq!(
                opened(&app),
                [target],
                "{state:?}: {:?}",
                app.connection_manager.error
            );
        }
        // Some forms open too bare to save: the rest stood for saved connections.
        assert!(saved_kinds >= 10, "{saved_kinds}");
    }

    #[test]
    fn double_click_with_an_unsaved_edit_in_the_form_opens_nothing_and_loses_nothing() {
        let ctx = egui::Context::default();
        let mut app = app();
        let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(backend.clone()));
        let target = save_from_the_form(
            &mut app,
            Action::New(false),
            DOUBLE_CLICK_TARGET,
            memory_sqlite,
        );
        let edited = save_from_the_form(&mut app, Action::New(false), "Edited", memory_sqlite);
        start_the_manager(&mut app, backend);
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let row = painted_text(&output, "Edited").unwrap();
        manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
        manager_frame(&ctx, &mut app, vec![]);
        app.connection_manager.draft.as_mut().unwrap().name = "Edited, not saved".into();
        let output = manager_frame(&ctx, &mut app, vec![]);
        let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
        manager_double_click(&ctx, &mut app, row);
        // The notice names what to do, and the form still holds the edit.
        let notice = "Save or discard the connection form before switching.";
        assert!(opened(&app).is_empty());
        assert_eq!(app.connection_manager.error.as_deref(), Some(notice));
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, notice).is_some());
        let draft = app.connection_manager.draft.as_ref().unwrap();
        assert_eq!(
            (draft.id, draft.name.as_str()),
            (edited, "Edited, not saved")
        );
        assert_eq!(
            app.prefs.saved_connections.profile(edited).unwrap().name,
            "Edited"
        );
        // Discarding the changes gives the edit up, and the same double-click then opens.
        let discard = painted_text(&output, "Discard changes").unwrap();
        manager_click(&ctx, &mut app, discard, egui::PointerButton::Primary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
        manager_double_click(&ctx, &mut app, row);
        assert_eq!(opened(&app), [target]);
    }

    #[test]
    fn form_deletes_a_saved_connection_and_discards_only_what_differs_from_it() {
        let ctx = egui::Context::default();
        let mut app = app();
        let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(backend));
        app.connections = true;
        let shown = |output: &egui::FullOutput, label: &str| painted_text(output, label).is_some();

        // A new connection has nothing saved to delete: its left button gives the form up.
        app.connection_action(Action::New(false)).unwrap();
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(!shown(&output, "Delete") && !shown(&output, "Discard changes"));
        app.connection_manager.draft.as_mut().unwrap().name = "Cobalt ledger".into();
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(!shown(&output, "Delete") && !shown(&output, "Discard changes"));
        let discard = button_rect(&output, "Discard");
        assert!(discard.right() < button_rect(&output, "Save").left());
        manager_click(
            &ctx,
            &mut app,
            discard.center(),
            egui::PointerButton::Primary,
        );
        assert!(app.connection_manager.draft.is_none());

        // Saved and as saved: Delete in that place, and nothing to discard.
        let id = save_from_the_form(&mut app, Action::New(false), "Cobalt ledger", memory_sqlite);
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(!shown(&output, "Discard") && !shown(&output, "Discard changes"));
        let delete = button_rect(&output, "Delete");
        // The pointer still rests there, and a hovered button is drawn a point larger.
        assert!(
            (delete.left() - discard.left()).abs() < 1.5,
            "{delete:?} {discard:?}"
        );
        // The note that it was saved keeps its place between Delete and Save.
        let note = text_rect(&output, "Connection saved");
        assert!(note.left() > delete.right() && note.right() < button_rect(&output, "Save").left());

        // Edited: Discard changes comes up beside Save and puts the saved values back.
        app.connection_manager.draft.as_mut().unwrap().name = "Cobalt ledger, edited".into();
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(shown(&output, "Delete") && !shown(&output, "Discard"));
        let (discard, save) = (
            button_rect(&output, "Discard changes"),
            button_rect(&output, "Save"),
        );
        assert!(discard.right() <= save.left() && save.left() - discard.right() < 12.0);
        assert!(discard.left() > delete.right() && discard.top() == save.top());
        manager_click(
            &ctx,
            &mut app,
            discard.center(),
            egui::PointerButton::Primary,
        );
        let draft = app.connection_manager.draft.as_ref().unwrap();
        assert_eq!((draft.id, draft.name.as_str()), (id, "Cobalt ledger"));
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(!shown(&output, "Discard changes"));

        // Delete asks first, with the confirmation the list's menu opens.
        manager_click(
            &ctx,
            &mut app,
            delete.center(),
            egui::PointerButton::Primary,
        );
        assert_eq!(app.connection_manager.pending_delete, Some(id));
        assert!(app.prefs.saved_connections.profile(id).is_some());
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(shown(&output, "Delete saved connection?"));
        app.resolve_connection_delete(false);
        assert!(app.prefs.saved_connections.profile(id).is_some());
        assert!(app.connection_manager.draft.is_some());
        app.connection_action(Action::RequestDelete(id)).unwrap();
        app.resolve_connection_delete(true);
        assert!(app.prefs.saved_connections.profile(id).is_none());
        assert!(app.connection_manager.draft.is_none());
    }

    #[test]
    fn saved_note_follows_a_save_in_this_visit_and_not_a_connect_or_a_return() {
        let ctx = egui::Context::default();
        let mut app = app();
        let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(backend.clone()));
        let id = save_from_the_form(&mut app, Action::New(false), "Cobalt ledger", memory_sqlite);
        let other = save_from_the_form(
            &mut app,
            Action::New(false),
            "Borealis archive",
            memory_sqlite,
        );
        start_the_manager(&mut app, backend);
        let note = |ctx: &egui::Context, app: &mut Rustable| {
            let output = manager_frame(ctx, app, vec![]);
            assert!(painted_text(&output, "Delete").is_some(), "the form is up");
            painted_text(&output, "Connection saved").is_some()
        };

        // Opening a connection as it is saved, by Connect or a double-click, saves
        // nothing of the user's: the form says nothing was saved.
        manager_frame(&ctx, &mut app, vec![]);
        app.connection_action(Action::SelectAndOpen(id)).unwrap();
        assert_eq!(opened(&app), [id]);
        assert!(!note(&ctx, &mut app));
        app.connection_action(Action::Save(true)).unwrap();
        assert_eq!(opened(&app), [id, id]);
        assert!(!note(&ctx, &mut app));

        // Connect on an edited form saves the edit on the user's behalf, and says so.
        app.connection_manager.draft.as_mut().unwrap().name = "Cobalt ledger, edited".into();
        app.connection_action(Action::Save(true)).unwrap();
        assert_eq!(
            app.prefs.saved_connections.profile(id).unwrap().name,
            "Cobalt ledger, edited"
        );
        assert!(note(&ctx, &mut app));

        // Another connection in the form ends it, and coming back does not restore it.
        app.connection_action(Action::Select(other)).unwrap();
        assert!(!note(&ctx, &mut app));
        app.connection_action(Action::Select(id)).unwrap();
        assert!(!note(&ctx, &mut app));

        // The Save button earns it, for as long as the manager stays up.
        app.connection_manager.draft.as_mut().unwrap().name = "Cobalt ledger".into();
        let output = manager_frame(&ctx, &mut app, vec![]);
        let save = button_rect(&output, "Save").center();
        manager_click(&ctx, &mut app, save, egui::PointerButton::Primary);
        assert_eq!(
            app.prefs.saved_connections.profile(id).unwrap().name,
            "Cobalt ledger"
        );
        for _ in 0..3 {
            assert!(note(&ctx, &mut app));
        }
        // Frames without the manager, as while a workspace is shown, and it is gone
        // when the manager returns to the same connection.
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |_| {});
        }
        assert!(!note(&ctx, &mut app));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, id);
    }

    #[test]
    fn form_actions_of_an_edited_saved_connection_fit_the_narrowest_form() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Borealis archive".into();
        app.connection_action(Action::Save(false)).unwrap();
        app.connections = true;
        let labels = ["Delete", "Discard changes", "Save", "Test", "Connect"];
        // 500 points is the narrowest window whose form is kept whole beside the list.
        // At 660 the form is four points wider than one row of the actions needs.
        for width in [1400.0, 960.0, 760.0, 660.0, 560.0, 500.0] {
            let frame = |app: &mut Rustable| {
                for _ in 0..3 {
                    sized_frame(&ctx, app, [width, 650.0], 0.0, 0.0, vec![]);
                }
                sized_frame(&ctx, app, [width, 650.0], 0.0, 0.0, vec![])
            };
            // Edited: all five, in one row where they fit and in two where they do not.
            app.connection_manager.draft.as_mut().unwrap().name = format!("Borealis {width}");
            let output = frame(&mut app);
            let (_, inner) = form_geometry(&ctx);
            let inside = |rect: egui::Rect| {
                rect.left() >= inner.left() - 1.0 && rect.right() <= inner.right() + 1.0
            };
            let two_rows = inner.width() < FORM_ACTIONS_ONE_ROW;
            assert_eq!(two_rows, width <= 560.0, "{width}: {inner:?}");
            assert!(painted_text(&output, "Connection saved").is_none());
            let row = labels.map(|label| button_rect(&output, label));
            assert!(
                row.iter().all(|button| inside(*button)),
                "{width}: {row:?} {inner:?}"
            );
            let [delete, discard, save, test, connect] = row;
            assert!(delete.right() < discard.left(), "{width}: {row:?}");
            assert!(save.right() < test.left() && test.right() < connect.left());
            assert_eq!(delete.top(), discard.top(), "{width}");
            assert_eq!(save.top(), connect.top(), "{width}");
            if two_rows {
                assert!(discard.bottom() < save.top(), "{width}: {row:?}");
                assert!((discard.right() - connect.right()).abs() < 0.5, "{width}");
            } else {
                assert_eq!(discard.top(), save.top(), "{width}");
                assert!(discard.right() < save.left(), "{width}: {row:?}");
            }

            // Saved: the note in place of Discard changes, between Delete and Save or
            // beside Delete in the row above them.
            app.connection_action(Action::Save(false)).unwrap();
            let output = frame(&mut app);
            assert!(painted_text(&output, "Discard changes").is_none());
            let (delete, save) = (button_rect(&output, "Delete"), button_rect(&output, "Save"));
            let note = text_rect(&output, "Connection saved");
            assert!(
                inside(note) && note.left() > delete.right(),
                "{width}: {note:?}"
            );
            assert_eq!(delete.bottom() < save.top(), two_rows, "{width}");
            assert!(two_rows || note.right() < save.left(), "{width}: {note:?}");
            let connect = button_rect(&output, "Connect");
            assert!(
                connect.bottom() < 650.0,
                "{width}: the actions are in the window"
            );
        }
    }

    /// A store whose reads wait until the test lets them through.
    struct SlowStore {
        inner: crate::credential_store::MemoryBackend,
        answering: std::sync::Mutex<bool>,
        changed: std::sync::Condvar,
        failing: std::sync::atomic::AtomicBool,
    }
    impl SlowStore {
        fn answer(&self, answering: bool) {
            *self.answering.lock().unwrap() = answering;
            self.changed.notify_all();
        }
    }
    impl crate::credential_store::Backend for SlowStore {
        fn read(&self, account: &str) -> Result<Option<String>, String> {
            let mut answering = self.answering.lock().unwrap();
            while !*answering {
                answering = self.changed.wait(answering).unwrap();
            }
            drop(answering);
            if self.failing.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("the store is locked".into());
            }
            self.inner.read(account)
        }
        fn write(&self, account: &str, password: &str) -> Result<(), String> {
            self.inner.write(account, password)
        }
        fn delete(&self, account: &str) -> Result<(), String> {
            self.inner.delete(account)
        }
    }

    #[test]
    fn double_click_on_a_connection_with_a_saved_password_opens_it_with_the_password() {
        // Batched: both clicks in one frame, as a native double-click can arrive.
        for (slow, batched) in [(false, false), (true, false), (true, true)] {
            let ctx = egui::Context::default();
            let mut app = app();
            let store = std::sync::Arc::new(SlowStore {
                inner: Default::default(),
                answering: std::sync::Mutex::new(true),
                changed: std::sync::Condvar::new(),
                failing: Default::default(),
            });
            app.connection_manager.credentials =
                Some(CredentialWorker::with_backend(store.clone()));
            app.connection_action(Action::NewMysql(false)).unwrap();
            app.connection_manager.password = "quarry-secret".into();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            draft.name = DOUBLE_CLICK_TARGET.into();
            let ConnectionKind::Mysql(config) = &mut draft.connection else {
                panic!()
            };
            config.host = "127.0.0.1".into();
            config.user = "quarry".into();
            config.database = "ledger".into();
            app.connection_action(Action::Save(false)).unwrap();
            settle_credentials(&mut app);
            let target = app.connection_manager.draft.as_ref().unwrap().id;
            let other = save_from_the_form(&mut app, Action::New(false), "Other", memory_sqlite);
            start_the_manager(&mut app, store.clone());
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
            store.answer(!slow);
            if batched {
                let mut events = vec![egui::Event::PointerMoved(row)];
                for pressed in [true, false, true, false] {
                    events.push(egui::Event::PointerButton {
                        pos: row,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                manager_frame(&ctx, &mut app, events);
            } else {
                manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
                if !slow {
                    // The store answers between the two clicks.
                    let start = Instant::now();
                    while app.connection_manager.loading_password() {
                        assert!(start.elapsed() < std::time::Duration::from_secs(3));
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        app.poll_credentials();
                    }
                }
                manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
            }
            if slow {
                // Nothing opens without the password, and nothing is said to be wrong.
                for _ in 0..3 {
                    manager_frame(&ctx, &mut app, vec![]);
                }
                assert!(opened(&app).is_empty(), "{batched}");
                assert_eq!(app.connection_manager.error, None, "{batched}");
                assert!(app.connection_manager.loading_password());
                store.answer(true);
                let start = Instant::now();
                while opened(&app).is_empty() {
                    assert!(
                        start.elapsed() < std::time::Duration::from_secs(3),
                        "the double-click was dropped while the password was read: {batched}"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(2));
                    manager_frame(&ctx, &mut app, vec![]);
                }
            }
            assert_eq!(opened(&app), [target], "{slow} {batched}");
            let crate::session_windows::WindowConnection::Mysql(config) =
                &app.window_requests[0].connection
            else {
                panic!()
            };
            assert_eq!(config.password, "quarry-secret", "{slow} {batched}");
            // It opens once: later frames ask for nothing more.
            for _ in 0..3 {
                manager_frame(&ctx, &mut app, vec![]);
            }
            assert_eq!(opened(&app), [target]);

            // A double-click still waiting for a password gives way to the next selection.
            store.answer(false);
            app.window_requests.clear();
            start_the_manager(&mut app, store.clone());
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            manager_double_click(&ctx, &mut app, row);
            let elsewhere = painted_text(&output, "Other").unwrap();
            manager_click(&ctx, &mut app, elsewhere, egui::PointerButton::Primary);
            store.answer(true);
            for _ in 0..5 {
                settle_credentials(&mut app);
                manager_frame(&ctx, &mut app, vec![]);
            }
            assert!(opened(&app).is_empty());
            assert_eq!(
                app.connection_manager.draft.as_ref().map(|draft| draft.id),
                Some(other)
            );

            // A password that cannot be read is said so, and nothing opens without it.
            store.answer(false);
            start_the_manager(&mut app, store.clone());
            manager_frame(&ctx, &mut app, vec![]);
            manager_frame(&ctx, &mut app, vec![]);
            manager_double_click(&ctx, &mut app, row);
            store
                .failing
                .store(true, std::sync::atomic::Ordering::Relaxed);
            store.answer(true);
            for _ in 0..5 {
                settle_credentials(&mut app);
                manager_frame(&ctx, &mut app, vec![]);
            }
            assert!(opened(&app).is_empty());
            let error = app.connection_manager.error.as_deref().unwrap_or_default();
            assert!(error.contains("the store is locked"), "{error}");
        }
    }

    /// The manager started on a MySQL connection saved with a password, in a store
    /// that the test makes answer or not. Returns the connection and its row.
    fn slow_store_manager(
        ctx: &egui::Context,
    ) -> (Rustable, std::sync::Arc<SlowStore>, ProfileId, egui::Pos2) {
        let mut app = app();
        let store = std::sync::Arc::new(SlowStore {
            inner: Default::default(),
            answering: std::sync::Mutex::new(true),
            changed: std::sync::Condvar::new(),
            failing: Default::default(),
        });
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(store.clone()));
        app.connection_action(Action::NewMysql(false)).unwrap();
        app.connection_manager.password = "quarry-secret".into();
        let draft = app.connection_manager.draft.as_mut().unwrap();
        draft.name = DOUBLE_CLICK_TARGET.into();
        let ConnectionKind::Mysql(config) = &mut draft.connection else {
            panic!()
        };
        config.host = "127.0.0.1".into();
        config.user = "quarry".into();
        app.connection_action(Action::Save(false)).unwrap();
        settle_credentials(&mut app);
        let target = app.connection_manager.draft.as_ref().unwrap().id;
        start_the_manager(&mut app, store.clone());
        manager_frame(ctx, &mut app, vec![]);
        let output = manager_frame(ctx, &mut app, vec![]);
        let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
        (app, store, target, row)
    }

    #[test]
    fn a_password_typed_while_a_double_click_waits_for_the_saved_one_does_not_connect() {
        let ctx = egui::Context::default();
        let (mut app, store, _, row) = slow_store_manager(&ctx);
        store.answer(false);
        manager_double_click(&ctx, &mut app, row);
        manager_frame(&ctx, &mut app, vec![]);
        assert!(app.connection_manager.loading_password());
        assert!(app.connection_manager.connect_when_loaded.is_some());
        // The first letter typed in the password field ends the wait for the saved
        // password, as the form does it. It must not open the connection.
        app.connection_manager.password = "t".into();
        app.connection_manager.password_revision += 1;
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        assert!(!app.connection_manager.loading_password());
        assert!(opened(&app).is_empty());
        assert_eq!(app.connection_manager.connect_when_loaded, None);
        // Nor does the saved password, when it comes after all.
        store.answer(true);
        for _ in 0..5 {
            settle_credentials(&mut app);
            manager_frame(&ctx, &mut app, vec![]);
        }
        assert!(opened(&app).is_empty());
        assert_eq!(app.connection_manager.password, "t");
    }

    #[test]
    fn a_store_that_does_not_answer_is_said_so_and_its_late_answer_is_still_taken() {
        let ctx = egui::Context::default();
        let (mut app, store, target, row) = slow_store_manager(&ctx);
        store.answer(false);
        manager_double_click(&ctx, &mut app, row);
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        // Within the store's time nothing is wrong: the form is reading.
        assert_eq!(app.connection_manager.error, None);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Reading saved password…").is_some());
        // Past it, the form says what it is waiting for. The clock is the read's own.
        for pending in &mut app.connection_manager.credential_pending {
            pending.asked = pending.asked.checked_sub(STORE_PATIENCE).unwrap();
        }
        manager_frame(&ctx, &mut app, vec![]);
        assert_eq!(app.connection_manager.error.as_deref(), Some(STORE_SILENT));
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, STORE_SILENT).is_some());
        assert!(opened(&app).is_empty() && app.connection_manager.loading_password());
        // A store that was only slow, or waited to be unlocked, still gives its
        // answer: the notice goes with the wait, and the double-click is kept.
        store.answer(true);
        for _ in 0..5 {
            settle_credentials(&mut app);
            manager_frame(&ctx, &mut app, vec![]);
        }
        assert_eq!(app.connection_manager.error, None);
        assert_eq!(opened(&app), [target]);
        let crate::session_windows::WindowConnection::Mysql(config) =
            &app.window_requests[0].connection
        else {
            panic!()
        };
        assert_eq!(config.password, "quarry-secret");

        // The notice is given once: dismissed, it does not come back for that read.
        let (mut app, store, target, row) = slow_store_manager(&ctx);
        store.answer(false);
        manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
        for pending in &mut app.connection_manager.credential_pending {
            pending.asked = pending.asked.checked_sub(STORE_PATIENCE).unwrap();
        }
        manager_frame(&ctx, &mut app, vec![]);
        assert_eq!(app.connection_manager.error.as_deref(), Some(STORE_SILENT));
        app.connection_manager.error = None;
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        assert_eq!(app.connection_manager.error, None);
        store.answer(true);
        settle_credentials(&mut app);
        assert_eq!(app.connection_manager.password, "quarry-secret");
        assert!(opened(&app).is_empty(), "one click only selects");

        // From the strip or the switcher, which wait for the password themselves,
        // the same silence ends the wait with the notice.
        start_the_manager(&mut app, store.clone());
        store.answer(false);
        app.select_saved_connection(target).unwrap();
        assert_eq!(app.open_selected_connection(target), Ok(false));
        for pending in &mut app.connection_manager.credential_pending {
            pending.asked = pending.asked.checked_sub(STORE_PATIENCE).unwrap();
        }
        assert_eq!(
            app.open_selected_connection(target),
            Err(STORE_SILENT.to_owned())
        );
        store.answer(true);
    }

    #[test]
    fn enter_opens_the_selected_connection_from_the_search_field_and_not_from_its_row() {
        let ctx = egui::Context::default();
        let mut app = app();
        let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(backend.clone()));
        let target = save_from_the_form(
            &mut app,
            Action::New(false),
            DOUBLE_CLICK_TARGET,
            memory_sqlite,
        );
        start_the_manager(&mut app, backend);
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let row = painted_text(&output, DOUBLE_CLICK_TARGET).unwrap();
        let enter = || {
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        // A click selects the row and gives it the keyboard: Enter there selects
        // it again and opens nothing.
        manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
        manager_frame(&ctx, &mut app, vec![]);
        assert!(!ctx.memory(|memory| memory.has_focus(egui::Id::new("connection-search"))));
        for _ in 0..2 {
            manager_frame(&ctx, &mut app, enter());
            manager_frame(&ctx, &mut app, vec![]);
        }
        assert!(opened(&app).is_empty());
        assert_eq!(
            app.connection_manager.draft.as_ref().map(|draft| draft.id),
            Some(target)
        );
        // With the search field focused, Enter opens the selected connection.
        ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("connection-search")));
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(&ctx, &mut app, enter());
        assert_eq!(opened(&app), [target]);
    }

    #[test]
    fn double_click_opens_a_row_with_hover_text_up_once_the_pointer_has_arrived() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Pointer {
            /// Resting on the row, whose own hover text is up.
            OnTheRow,
            /// Come from the row above, whose hover text lies over this row, a
            /// frame before the first press: a pointer moved by hand.
            Arrived,
            /// The same, with the first press in the frame the pointer lands in:
            /// input injected without a pause.
            Landing,
        }
        let size = [1400.0, 900.0];
        for pointer in [Pointer::OnTheRow, Pointer::Arrived, Pointer::Landing] {
            let ctx = egui::Context::default();
            let mut app = app();
            let backend = std::sync::Arc::new(crate::credential_store::MemoryBackend::default());
            app.connection_manager.credentials =
                Some(CredentialWorker::with_backend(backend.clone()));
            save_from_the_form(&mut app, Action::New(false), "Above", memory_sqlite);
            let target = save_from_the_form(
                &mut app,
                Action::New(false),
                DOUBLE_CLICK_TARGET,
                memory_sqlite,
            );
            start_the_manager(&mut app, backend);
            sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
            let output = sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
            let (above, row) = (
                painted_text(&output, "Above").unwrap(),
                painted_text(&output, DOUBLE_CLICK_TARGET).unwrap(),
            );
            let own = pointer == Pointer::OnTheRow;
            let output =
                hover_until_tooltip(&ctx, &mut app, size, if own { row } else { above }, 1.0);
            // Where the hover text is: the last painting of its words, after the rows.
            fn find(shape: &egui::Shape, value: &str) -> Option<egui::Rect> {
                match shape {
                    egui::Shape::Text(text) if text.galley.text() == value => {
                        Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                    }
                    egui::Shape::Vec(shapes) => {
                        shapes.iter().rev().find_map(|shape| find(shape, value))
                    }
                    _ => None,
                }
            }
            let hover = if own {
                format!("{DOUBLE_CLICK_TARGET}\n:memory:")
            } else {
                ":memory:".to_owned()
            };
            let painted: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|clipped| find(&clipped.shape, &hover))
                .collect();
            assert_eq!(
                painted.len(),
                if own { 1 } else { 3 },
                "the hover text is up"
            );
            let pos = if own {
                row
            } else {
                // A point of the row that the neighbour's hover text lies over.
                let tooltip = *painted.last().unwrap();
                assert!(tooltip.y_range().contains(row.y), "{tooltip:?} {row:?}");
                egui::pos2(tooltip.center().x, row.y)
            };
            if pointer == Pointer::Arrived {
                manager_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(pos)]);
            }
            manager_double_click(&ctx, &mut app, pos);
            if pointer == Pointer::Landing {
                // egui gives that first press to the hover text still lying there, so
                // the row gets one click of the two, and one click selects. The
                // double-click rule counts clicks on one target: see Native pointer
                // conventions in docs/UI-STYLE-GUIDE.md.
                assert!(opened(&app).is_empty());
                assert_eq!(
                    app.connection_manager.draft.as_ref().map(|draft| draft.id),
                    Some(target)
                );
            } else {
                assert_eq!(opened(&app), [target], "{pointer:?}");
            }
        }
    }

    #[test]
    fn first_launch_offers_engines_without_an_empty_connection_list() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Welcome to Rustable").is_some());
        assert!(painted_text(&output, "Ungrouped").is_none());
        let sqlite = painted_text(&output, "SQLite").unwrap();
        manager_click(&ctx, &mut app, sqlite, egui::PointerButton::Primary);
        assert!(matches!(
            app.connection_manager.draft.as_ref().unwrap().connection,
            ConnectionKind::SQLite { .. }
        ));
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Welcome to Rustable").is_none());
    }

    #[test]
    fn new_group_is_created_and_named_inline() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(&ctx, &mut app, vec![]);
        // With nothing saved, the welcome screen's Settings menu holds New group.
        let settings = test_rect(&ctx, "connection-settings-button").center();
        manager_click(&ctx, &mut app, settings, egui::PointerButton::Primary);
        menu_click(&ctx, &mut app, "New group");
        assert_eq!(app.prefs.saved_connections.groups.len(), 1);
        let id = app.prefs.saved_connections.groups[0].id;
        manager_frame(&ctx, &mut app, vec![]);
        assert!(
            ctx.memory(|memory| memory.has_focus(egui::Id::new(("rename-connection-group", id.0))))
        );
        manager_frame(&ctx, &mut app, vec![egui::Event::Text("Production".into())]);
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.prefs.saved_connections.groups[0].name, "Production");
        assert!(app.connection_manager.rename_group.is_none());
        app.connection_action(Action::AddGroup).unwrap();
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Text("Discard this name".into())],
        );
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(app.prefs.saved_connections.groups[1].name, "New group");
        assert!(app.connection_manager.rename_group.is_none());
    }
    #[test]
    fn search_enter_connects_only_visible_valid_selection() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Keyboard group".into())
            .unwrap();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Keyboard connect".into();
        app.connection_manager.draft.as_mut().unwrap().group = Some(group);
        app.connection_action(Action::Save(false)).unwrap();
        let id = app.connection_manager.draft.as_ref().unwrap().id;
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let enter = |app: &mut Rustable| {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
            manager_frame(
                &ctx,
                app,
                vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        };
        app.connection_manager.search = "no matching profile".into();
        enter(&mut app);
        assert!(app.window_requests.is_empty());
        app.connection_manager.search.clear();
        app.connection_manager.collapsed_groups.insert(Some(group));
        enter(&mut app);
        assert!(app.window_requests.is_empty());
        app.connection_manager.collapsed_groups.clear();
        app.connection_manager.draft.as_mut().unwrap().name.clear();
        enter(&mut app);
        assert!(
            app.window_requests.is_empty(),
            "invalid forms cannot connect"
        );
        app.connection_manager.draft.as_mut().unwrap().name = "Keyboard connect".into();
        app.connection_manager.search = "Keyboard".into();
        app.connection_manager
            .credential_pending
            .push(CredentialPending {
                token: 0,
                id,
                purpose: CredentialPurpose::Database,
                generation: app.connection_manager.generation,
                kind: CredentialKind::Read(app.connection_manager.password_revision),
                asked: Instant::now(),
                late: false,
            });
        enter(&mut app);
        assert!(
            app.window_requests.is_empty(),
            "wait for pending saved password"
        );
        app.connection_manager.credential_pending.clear();
        enter(&mut app);
        assert_eq!(app.window_requests.len(), 1);
        assert_eq!(app.window_requests[0].identity.as_ref().unwrap().id, id);
        assert_eq!(app.window_requests[0].title, "Keyboard connect");
    }
    #[test]
    fn restored_connection_keyboard_order_respects_groups_collapse_and_search() {
        let ctx = egui::Context::default();
        let mut app = app();
        let a = app
            .prefs
            .saved_connections
            .add_group("First group".into())
            .unwrap();
        let b = app
            .prefs
            .saved_connections
            .add_group("Second group".into())
            .unwrap();
        let mut ids = Vec::new();
        // Storage insertion order deliberately differs from display group order.
        for group in [Some(b), None, Some(a)] {
            let mut profile = Profile::draft(
                "Same name".into(),
                ConnectionKind::Postgres(PostgresProfile::default()),
            );
            profile.group = group;
            ids.push(app.prefs.saved_connections.add_profile(profile).unwrap());
        }
        app.prefs.saved_connections =
            serde_json::from_str(&serde_json::to_string(&app.prefs.saved_connections).unwrap())
                .unwrap();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        manager_frame(&ctx, &mut app, vec![]);
        let down = || {
            vec![egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        for expected in [ids[1], ids[2], ids[0]] {
            manager_frame(&ctx, &mut app, down());
            assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, expected);
        }
        app.connection_manager.draft = None;
        app.connection_manager.collapsed_groups.insert(Some(a));
        for expected in [ids[1], ids[0]] {
            manager_frame(&ctx, &mut app, down());
            assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, expected);
        }
        // Searching a collapsed group's name reveals and selects its member.
        app.connection_manager.search = "First group".into();
        manager_frame(&ctx, &mut app, down());
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[2]);
        assert!(app.window_requests.is_empty());
    }
    #[test]
    fn long_connection_list_keyboard_selection_scrolls_and_uses_profile_ids() {
        let ctx = egui::Context::default();
        let mut app = app();
        let mut ids = Vec::new();
        for index in 0..60 {
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = match index {
                1 | 2 => "Same display name".into(),
                59 => "Last connection".into(),
                _ => format!("Connection {index:02}"),
            };
            app.connection_action(Action::Save(false)).unwrap();
            ids.push(app.connection_manager.draft.as_ref().unwrap().id);
        }
        app.connection_manager.draft = None;
        app.connections = true;
        let visible = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().any(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    let center = text.pos + text.galley.size() * 0.5;
                    text.galley.text() == label
                        && center.x < 400.0
                        && clipped.clip_rect.contains(center)
                        && (0.0..900.0).contains(&center.y)
                } else {
                    false
                }
            })
        };
        let initial = manager_frame(&ctx, &mut app, vec![]);
        assert!(!visible(&initial, "Last connection"));
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        manager_frame(&ctx, &mut app, vec![]);
        for id in &ids {
            manager_frame(
                &ctx,
                &mut app,
                vec![egui::Event::Key {
                    key: egui::Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, *id);
        }
        // Scroll animation is advanced by rendered frames, not wall-clock sleeps.
        let mut output = manager_frame(&ctx, &mut app, vec![]);
        for _ in 0..60 {
            output = manager_frame(&ctx, &mut app, vec![]);
        }
        assert!(
            visible(&output, "Last connection"),
            "selected list row must be inside its clipped viewport"
        );
        assert!(ctx.memory(|m| m.has_focus(egui::Id::new("connection-search"))));
        assert!(app.window_requests.is_empty());
    }
    #[test]
    fn search_arrows_select_visible_profiles_without_discarding_dirty_forms() {
        let ctx = egui::Context::default();
        let mut app = app();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta", "Gamma"] {
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = name.into();
            app.connection_action(Action::Save(false)).unwrap();
            ids.push(app.connection_manager.draft.as_ref().unwrap().id);
        }
        app.connection_manager.draft = None;
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        manager_frame(&ctx, &mut app, vec![]);
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        manager_frame(&ctx, &mut app, key(egui::Key::ArrowDown));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[0]);
        manager_frame(&ctx, &mut app, key(egui::Key::ArrowDown));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[1]);
        manager_frame(&ctx, &mut app, key(egui::Key::ArrowUp));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[0]);
        app.connection_manager.search = "Gamma".into();
        manager_frame(&ctx, &mut app, key(egui::Key::ArrowDown));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[2]);
        app.connection_manager.draft.as_mut().unwrap().name = "Unsaved".into();
        app.connection_manager.search.clear();
        manager_frame(&ctx, &mut app, key(egui::Key::ArrowUp));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, ids[2]);
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Unsaved"
        );
        assert!(
            app.connection_manager
                .error
                .as_ref()
                .unwrap()
                .contains("Save or discard")
        );
        assert!(app.window_requests.is_empty());
        assert!(ctx.memory(|m| m.has_focus(egui::Id::new("connection-search"))));
    }
    #[test]
    fn selected_connection_menu_opens_from_keyboard_search_focus() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Keyboard menu".into();
        app.connection_action(Action::Save(false)).unwrap();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::F10,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }],
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Move to group ⏵").is_some());
        assert!(painted_text(&output, "Duplicate").is_some());
        assert!(egui::Popup::is_any_open(&ctx));
        assert!(app.take_window_requests().is_empty());
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!egui::Popup::is_any_open(&ctx));
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::F10,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }],
        );
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            app.prefs.saved_connections.profiles.len(),
            2,
            "Enter must activate the focused Duplicate action"
        );
        assert!(app.take_window_requests().is_empty());
    }

    #[test]
    fn keyboard_menu_can_move_profile_to_another_group() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.prefs
            .saved_connections
            .add_group("First destination".into())
            .unwrap();
        let group = app
            .prefs
            .saved_connections
            .add_group("Destination".into())
            .unwrap();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Keyboard move".into();
        app.connection_action(Action::Save(false)).unwrap();
        let id = app.connection_manager.draft.as_ref().unwrap().id;
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("connection-search")));
        let key = |key, modifiers| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]
        };
        manager_frame(&ctx, &mut app, key(egui::Key::F10, egui::Modifiers::SHIFT));
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(&ctx, &mut app, key(egui::Key::Enter, egui::Modifiers::NONE));
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(
            &ctx,
            &mut app,
            key(egui::Key::ArrowDown, egui::Modifiers::NONE),
        );
        manager_frame(&ctx, &mut app, key(egui::Key::Enter, egui::Modifiers::NONE));
        assert_eq!(
            app.prefs.saved_connections.profile(id).unwrap().group,
            Some(group)
        );
        assert_eq!(app.prefs.saved_connections.profiles.len(), 1);
        assert!(app.take_window_requests().is_empty());
    }

    #[test]
    fn context_menu_moves_preserve_profiles_without_connecting() {
        let ctx = egui::Context::default();
        let mut app = app();
        let first = app
            .prefs
            .saved_connections
            .add_group("First group".into())
            .unwrap();
        let second = app
            .prefs
            .saved_connections
            .add_group("Second group".into())
            .unwrap();
        let mut ids = Vec::new();
        for name in ["First profile", "Second profile"] {
            app.connection_action(Action::New(true)).unwrap();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            draft.name = name.into();
            draft.group = Some(first);
            app.connection_action(Action::Save(false)).unwrap();
            ids.push(app.connection_manager.draft.as_ref().unwrap().id);
        }
        app.connection_manager.draft = None;
        app.connections = true;
        let _ = manager_frame(&ctx, &mut app, vec![]);
        for label in ["First group", "First profile"] {
            let output = manager_frame(&ctx, &mut app, vec![]);
            let target = painted_text(&output, label).unwrap();
            manager_click(&ctx, &mut app, target, egui::PointerButton::Secondary);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let down = painted_text(&output, "Move down").unwrap();
            manager_click(&ctx, &mut app, down, egui::PointerButton::Primary);
        }
        assert_eq!(app.prefs.saved_connections.groups[0].id, second);
        assert_eq!(
            app.prefs
                .saved_connections
                .in_group(Some(first))
                .map(|p| p.id)
                .collect::<Vec<_>>(),
            [ids[1], ids[0]]
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        let target = painted_text(&output, "First profile").unwrap();
        manager_click(&ctx, &mut app, target, egui::PointerButton::Secondary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let menu = painted_text(&output, "Move to group ⏵").unwrap();
        manager_click(&ctx, &mut app, menu, egui::PointerButton::Primary);
        let mut output = manager_frame(&ctx, &mut app, vec![]);
        // Inspect the popup layer before the same label in the background list.
        output.shapes.reverse();
        let destination = painted_text(&output, "Ungrouped").unwrap();
        manager_click(&ctx, &mut app, destination, egui::PointerButton::Primary);
        assert_eq!(
            app.prefs.saved_connections.profile(ids[0]).unwrap().group,
            None
        );
        assert_eq!(app.prefs.saved_connections.profiles.len(), 2);
        assert!(app.take_window_requests().is_empty());
        let restored: crate::connection_profiles::ConnectionProfiles =
            serde_json::from_str(&serde_json::to_string(&app.prefs.saved_connections).unwrap())
                .unwrap();
        assert_eq!(restored.groups[0].id, second);
        assert_eq!(restored.profile(ids[0]).unwrap().group, None);
    }

    #[test]
    fn secondary_click_menus_duplicate_rows_and_rename_groups_with_and_without_search() {
        for search in ["", "menu"] {
            let ctx = egui::Context::default();
            let mut app = app();
            let group = app
                .prefs
                .saved_connections
                .add_group("Menu group".into())
                .unwrap();
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = "Menu profile".into();
            app.connection_manager.draft.as_mut().unwrap().group = Some(group);
            app.connection_action(Action::Save(false)).unwrap();
            app.connection_manager.draft = None;
            app.connection_manager.search = search.into();
            app.connections = true;
            let _ = manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let row = painted_text(&output, "Menu profile").unwrap();
            manager_click(&ctx, &mut app, row, egui::PointerButton::Secondary);
            let original_id = app.prefs.saved_connections.profiles[0].id;
            assert_eq!(
                app.connection_manager.selection,
                Some(ListSelection::Profile(original_id))
            );
            let output = manager_frame(&ctx, &mut app, vec![]);
            let duplicate = painted_text(&output, "Duplicate")
                .expect("secondary row click must expose Duplicate");
            manager_click(&ctx, &mut app, duplicate, egui::PointerButton::Primary);
            assert_eq!(app.prefs.saved_connections.profiles.len(), 2);
            assert_eq!(
                app.connection_manager.draft.as_ref().unwrap().name,
                "Menu profile copy"
            );
            let output = manager_frame(&ctx, &mut app, vec![]);
            let header = painted_text(&output, "Menu group").unwrap();
            manager_click(&ctx, &mut app, header, egui::PointerButton::Primary);
            assert_eq!(
                app.connection_manager.selection,
                Some(ListSelection::Group(Some(group)))
            );
            assert!(
                !app.connection_manager
                    .collapsed_groups
                    .contains(&Some(group))
            );
            manager_click(&ctx, &mut app, header, egui::PointerButton::Secondary);
            assert_eq!(
                app.connection_manager.selection,
                Some(ListSelection::Group(Some(group)))
            );
            let output = manager_frame(&ctx, &mut app, vec![]);
            let rename = painted_text(&output, "Rename group")
                .expect("secondary header click must expose Rename group");
            manager_click(&ctx, &mut app, rename, egui::PointerButton::Primary);
            assert_eq!(
                app.connection_manager
                    .rename_group
                    .as_ref()
                    .map(|(id, _)| *id),
                Some(group)
            );
        }
    }
    #[test]
    fn cluster_seed_form_keeps_actions_visible_and_ports_independent() {
        for count in [0, 7] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::NewRedis).unwrap();
            app.connections = true;
            if let ConnectionKind::Redis(settings) =
                &mut app.connection_manager.draft.as_mut().unwrap().connection
            {
                settings.cluster = true;
                settings.cluster_seeds = (0..count)
                    .map(|index| crate::redis_settings::SentinelSeed {
                        host: format!("seed-{index}.example.test"),
                        port: 6379 + index as u16,
                    })
                    .collect();
            }
            for _ in 0..5 {
                let _ = manager_frame(&ctx, &mut app, vec![]);
            }
            let output = manager_frame(&ctx, &mut app, vec![]);
            for label in ["Cluster", "Test", "Connect"] {
                assert!(painted_text(&output, label).is_some(), "missing {label}");
            }
            let (content, rect) = ctx
                .data(|data| {
                    data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new(
                        "connection-form-geometry",
                    ))
                })
                .unwrap();
            assert!(content.x <= rect.width() + 1.0);
            let ConnectionKind::Redis(settings) =
                &app.connection_manager.draft.as_ref().unwrap().connection
            else {
                panic!()
            };
            for (index, seed) in settings.cluster_seeds.iter().enumerate() {
                assert_eq!(seed.port, 6379 + index as u16);
            }
        }
    }
    #[test]
    fn sentinel_form_keeps_actions_visible_and_seed_ports_independent() {
        for count in [1, 8] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::NewRedis).unwrap();
            app.connections = true;
            if let ConnectionKind::Redis(settings) =
                &mut app.connection_manager.draft.as_mut().unwrap().connection
            {
                settings.sentinel = Some(crate::redis_settings::Sentinel {
                    seeds: (0..count)
                        .map(|index| crate::redis_settings::SentinelSeed {
                            host: format!("sentinel-{index}.example.test"),
                            port: 26379 + index as u16,
                        })
                        .collect(),
                    ..Default::default()
                });
            }
            for _ in 0..5 {
                let _ = manager_frame(&ctx, &mut app, vec![]);
            }
            let output = manager_frame(&ctx, &mut app, vec![]);
            for label in ["Sentinel discovery", "Service", "Test", "Connect"] {
                assert!(painted_text(&output, label).is_some(), "missing {label}");
            }
            let (content, rect) = ctx
                .data(|data| {
                    data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new(
                        "connection-form-geometry",
                    ))
                })
                .unwrap();
            assert!(
                content.x <= rect.width() + 1.0,
                "horizontal overflow: {content:?} {rect:?}"
            );
            let ConnectionKind::Redis(settings) =
                &app.connection_manager.draft.as_ref().unwrap().connection
            else {
                panic!()
            };
            for (index, seed) in settings.sentinel.as_ref().unwrap().seeds.iter().enumerate() {
                assert_eq!(seed.port, 26379 + index as u16);
            }
        }
    }
    #[test]
    fn mysql_forms_render_transport_settings_and_fit_the_dialog() {
        for maria in [false, true] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::NewMysql(maria)).unwrap();
            app.connections = true;
            let mut output = None;
            for _ in 0..5 {
                output = Some(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1440.0, 952.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.connections_window(ctx),
                ));
            }
            let output = output.unwrap();
            assert!(painted_text(&output, "Remember password").is_none());
            for label in [
                "CA file",
                "Connect timeout",
                "Read timeout",
                "Test",
                "Connect",
            ] {
                assert!(painted_text(&output, label).is_some(), "missing {label}");
            }
            let (content, rect) = ctx
                .data(|data| {
                    data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new(
                        "connection-form-geometry",
                    ))
                })
                .unwrap();
            assert!(
                content.y <= rect.height() + 1.0,
                "form unexpectedly overflows: {content:?} {rect:?}"
            );
        }
    }
    #[test]
    fn certificate_picker_routes_database_and_sentinel_paths_independently() {
        let mut root_app = app();
        root_app.connection_action(Action::NewRedis).unwrap();
        let manager = &mut root_app.connection_manager;
        let ConnectionKind::Redis(settings) = &mut manager.draft.as_mut().unwrap().connection
        else {
            unreachable!()
        };
        settings.sentinel = Some(Default::default());
        let fields = [
            ProfileFile::Ca,
            ProfileFile::ClientCertificate,
            ProfileFile::ClientKey,
            ProfileFile::SentinelCa,
            ProfileFile::SentinelCertificate,
            ProfileFile::SentinelKey,
        ];
        for (index, field) in fields.into_iter().enumerate() {
            manager.set_path(
                manager.generation,
                field,
                format!("/certificates/東京 {index}.pem").into(),
            );
        }
        let before = manager.draft.clone();
        for field in fields {
            manager.set_path(
                manager.generation.wrapping_add(1),
                field,
                "/stale.pem".into(),
            );
        }
        assert_eq!(manager.draft, before);
        let ConnectionKind::Redis(settings) = &manager.draft.as_ref().unwrap().connection else {
            unreachable!()
        };
        let sentinel = settings.sentinel.as_ref().unwrap();
        for (index, path) in [
            &settings.root_certificate,
            &settings.client_certificate,
            &settings.client_key,
            &sentinel.root_certificate,
            &sentinel.client_certificate,
            &sentinel.client_key,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                path.as_ref().unwrap(),
                &PathBuf::from(format!("/certificates/東京 {index}.pem"))
            );
        }
        let ConnectionKind::Redis(settings) = &mut manager.draft.as_mut().unwrap().connection
        else {
            unreachable!()
        };
        settings.sentinel = None;
        manager.set_path(
            manager.generation,
            ProfileFile::SentinelCa,
            "/late-sentinel.pem".into(),
        );
        let ConnectionKind::Redis(settings) = &manager.draft.as_ref().unwrap().connection else {
            unreachable!()
        };
        assert!(settings.sentinel.is_none());
        assert_eq!(
            settings.root_certificate.as_ref().unwrap(),
            &PathBuf::from("/certificates/東京 0.pem")
        );
        for maria in [false, true] {
            let mut app = app();
            app.connection_action(Action::NewMysql(maria)).unwrap();
            let manager = &mut app.connection_manager;
            manager.set_path(manager.generation, ProfileFile::Ca, "/mysql/ca.pem".into());
            let (ConnectionKind::Mysql(config)
            | ConnectionKind::MariaDb(config)
            | ConnectionKind::SingleStore(config)) = &manager.draft.as_ref().unwrap().connection
            else {
                unreachable!()
            };
            assert_eq!(
                config.root_certificate.as_deref(),
                Some(std::path::Path::new("/mysql/ca.pem"))
            );
        }
    }

    #[test]
    #[ignore = "manual certificate path interaction CPU benchmark; excludes native dialog"]
    fn certificate_path_interaction_frame_benchmark() {
        for width in [360.0, 620.0] {
            let ctx = egui::Context::default();
            let mut path = Some(PathBuf::from("/certificates/client.pem"));
            let mut button = None;
            let mut requests = 0;
            let mut samples = Vec::new();
            for frame in 0..180 {
                let phase = frame % 4;
                let mut events = Vec::new();
                if let Some(pos) = button {
                    events.push(egui::Event::PointerMoved(pos));
                    if phase == 0 || phase == 1 {
                        events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: phase == 0,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
                let mut pick = None;
                let start = Instant::now();
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 120.0),
                        )),
                        time: Some(frame as f64 / 120.0 + if frame >= 100 { 30.0 } else { 0.0 }),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            form_path(
                                ui,
                                "Certificate PEM",
                                &mut path,
                                ProfileFile::ClientCertificate,
                                &mut pick,
                            );
                        });
                    },
                );
                let position = painted_text(&output, "Browse…");
                let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
                if frame >= 20 {
                    samples.push(start.elapsed().as_secs_f64() * 1000.0);
                }
                if position.is_some() {
                    button = position;
                }
                if pick.is_some() {
                    requests += 1;
                    // Alternate a cancelled picker (no mutation) and a selected file.
                    if requests % 2 == 0 {
                        path = Some(format!("/certificates/client {requests}.pem").into());
                    }
                }
            }
            assert!(requests >= 40);
            samples.sort_by(f64::total_cmp);
            crate::ui_benchmark::report(
                &format!("connection/certificate-picker/{width}"),
                &samples,
            );
        }
    }

    #[test]
    fn browse_keeps_path_until_a_file_is_selected_and_fits_compact_rows() {
        for width in [360.0, 620.0] {
            let ctx = egui::Context::default();
            let original = Some(PathBuf::from(format!(
                "/certificates/{}/client.pem",
                "long folder ".repeat(20)
            )));
            let mut path = original.clone();
            let mut pick = None;
            let mut output = None;
            for _ in 0..3 {
                output = Some(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 120.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            form_path(ui, "CA file", &mut path, ProfileFile::Ca, &mut pick);
                            assert!(ui.min_rect().right() <= width);
                        });
                    },
                ));
            }
            let position = painted_text(&output.unwrap(), "Browse…").unwrap();
            for pressed in [true, false] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 120.0),
                        )),
                        events: vec![
                            egui::Event::PointerMoved(position),
                            egui::Event::PointerButton {
                                pos: position,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            form_path(ui, "CA file", &mut path, ProfileFile::Ca, &mut pick);
                        });
                    },
                );
            }
            assert_eq!(pick, Some(ProfileFile::Ca));
            assert_eq!(
                path, original,
                "opening or cancelling the picker must retain the typed path"
            );
        }
    }

    #[test]
    fn mysql_ssh_forms_show_gateway_and_accept_key_picker() {
        for maria in [false, true] {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connection_action(Action::NewMysql(maria)).unwrap();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            let (ConnectionKind::Mysql(config)
            | ConnectionKind::MariaDb(config)
            | ConnectionKind::SingleStore(config)) = &mut draft.connection
            else {
                unreachable!()
            };
            config.ssh = Some(SshOptions {
                host: "gateway".into(),
                ..Default::default()
            });
            let generation = app.connection_manager.generation;
            app.connection_manager
                .set_path(generation, ProfileFile::SshKey, "/keys/client".into());
            let draft = app.connection_manager.draft.as_ref().unwrap();
            let (ConnectionKind::Mysql(config)
            | ConnectionKind::MariaDb(config)
            | ConnectionKind::SingleStore(config)) = &draft.connection
            else {
                unreachable!()
            };
            assert_eq!(
                config.ssh.as_ref().unwrap().identity_file.as_deref(),
                Some(std::path::Path::new("/keys/client"))
            );
            app.connections = true;
            let mut output = None;
            for _ in 0..5 {
                output = Some(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1440.0, 1200.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.connections_window(ctx),
                ));
            }
            let output = output.unwrap();
            for label in [
                "SSH gateway",
                "Use SSH config",
                "Choose key…",
                "Connect",
                "Test",
            ] {
                assert!(painted_text(&output, label).is_some(), "missing {label}");
            }
        }
    }

    #[test]
    fn redis_security_fields_preserve_paths_and_actions_in_compact_form() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_action(Action::NewRedis).unwrap();
        app.connections = true;
        app.child_window = false;
        let ConnectionKind::Redis(settings) =
            &mut app.connection_manager.draft.as_mut().unwrap().connection
        else {
            unreachable!()
        };
        settings.client_certificate = Some("/certificates/client.pem".into());
        settings.client_key = Some("/certificates/client-key.pem".into());
        settings.ssh = Some(SshOptions {
            host: "gateway.example.test".into(),
            ..Default::default()
        });
        let mut labels = std::collections::HashSet::new();
        for frame in 0..30 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 760.0),
                    )),
                    time: Some(frame as f64 / 60.0),
                    events: if frame >= 8 {
                        vec![
                            egui::Event::PointerMoved(egui::pos2(800.0, 500.0)),
                            egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0.0, -80.0),
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                |ctx| app.connections_window(ctx),
            );
            for label in [
                "Certificate PEM",
                "Private key PEM",
                "SSH gateway",
                "Use SSH config",
                "Choose key…",
                "Save",
                "Test",
                "Connect",
            ] {
                if painted_text(&output, label).is_some() {
                    labels.insert(label);
                }
            }
        }
        assert_eq!(labels.len(), 8, "missing controls: {labels:?}");
        let generation = app.connection_manager.generation;
        app.connection_manager
            .set_path(generation, ProfileFile::SshKey, "/keys/ssh-client".into());
        let ConnectionKind::Redis(settings) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            unreachable!()
        };
        assert_eq!(
            settings.ssh.as_ref().unwrap().identity_file.as_deref(),
            Some(std::path::Path::new("/keys/ssh-client"))
        );
        assert_eq!(
            settings.client_certificate.as_deref(),
            Some(std::path::Path::new("/certificates/client.pem"))
        );
        assert_eq!(
            settings.client_key.as_deref(),
            Some(std::path::Path::new("/certificates/client-key.pem"))
        );
    }

    #[test]
    fn expanded_ssh_fits_and_config_toggle_preserves_overrides() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        if let ConnectionKind::Postgres(config) =
            &mut app.connection_manager.draft.as_mut().unwrap().connection
        {
            config.ssh = Some(SshOptions::default());
        }
        app.connections = true;
        let mut output = None;
        for _ in 0..5 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440.0, 952.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.connections_window(ctx),
            ));
        }
        let (content, rect) = ctx
            .data(|data| {
                data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new("connection-form-geometry"))
            })
            .unwrap();
        assert!(
            content.y <= rect.height() + 1.0,
            "expanded form needs scroll: {content:?} {rect:?}"
        );
        assert!(painted_text(&output.unwrap(), "Use SSH config").is_some());
        let generation = app.connection_manager.generation;
        // Only a completed picker changes authentication. No callback on cancel leaves it intact.
        app.connection_manager
            .set_path(generation, ProfileFile::SshKey, "/tmp/test-key".into());
        let ConnectionKind::Postgres(config) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert_eq!(
            config.ssh.as_ref().unwrap().identity_file,
            Some(PathBuf::from("/tmp/test-key"))
        );
        let output = manager_frame(&ctx, &mut app, vec![]);
        let checkbox = painted_text(&output, "Use SSH config").unwrap();
        manager_click(&ctx, &mut app, checkbox, egui::PointerButton::Primary);
        let ConnectionKind::Postgres(config) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert_eq!(
            config.ssh.as_ref().unwrap().identity_file,
            Some(PathBuf::from("/tmp/test-key"))
        );
        assert!(config.ssh.as_ref().unwrap().ignore_config);
        assert_eq!(config.ssh.as_ref().unwrap().port, 0);
        assert!(config.ssh.as_ref().unwrap().user.is_empty());
        let output = manager_frame(&ctx, &mut app, vec![]);
        let checkbox = painted_text(&output, "Use SSH config").unwrap();
        manager_click(&ctx, &mut app, checkbox, egui::PointerButton::Primary);
        let ConnectionKind::Postgres(config) =
            &app.connection_manager.draft.as_ref().unwrap().connection
        else {
            panic!()
        };
        assert_eq!(
            config.ssh.as_ref().unwrap().identity_file,
            Some(PathBuf::from("/tmp/test-key"))
        );
    }

    #[test]
    fn compact_connection_form_keeps_actions_visible_with_ssh_and_search() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut app = app();
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = "Compact profile".into();
            if let ConnectionKind::Postgres(config) =
                &mut app.connection_manager.draft.as_mut().unwrap().connection
            {
                config.ssh = Some(SshOptions::default());
            }
            app.connection_manager.search = "compact".into();
            app.connections = true;
            let mut baseline = 0.0;
            for frame in 0..30 {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1000.0, 650.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| app.connections_window(ctx),
                );
                let rect = ctx
                    .data(|data| {
                        data.get_temp::<egui::Rect>(egui::Id::new("connection-manager-geometry"))
                    })
                    .unwrap();
                if frame == 3 {
                    baseline = rect.width();
                }
                if frame > 3 {
                    let (content, inner) = ctx
                        .data(|data| {
                            data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new(
                                "connection-form-geometry",
                            ))
                        })
                        .unwrap();
                    assert!(
                        content.y > inner.height(),
                        "small screen should scroll expanded SSH"
                    );
                    assert!(
                        content.x <= inner.width() + 1.0,
                        "form fields exceed reserved scrollbar gutter: {content:?} {inner:?}"
                    );
                    assert!(rect.width() <= baseline + 1.0);
                    for label in ["Discard", "Save", "Connect"] {
                        let pos = painted_text(&output, label)
                            .expect("fixed form action must be painted");
                        assert!(pos.y < 650.0 && pos.x < 1000.0, "{label} clipped: {pos:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn repeated_search_layout_does_not_expand_the_connection_window() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Search profile".into();
        app.connection_action(Action::Save(false)).unwrap();
        app.connections = true;
        for _ in 0..3 {
            let _ = manager_frame(&ctx, &mut app, vec![]);
        }
        let baseline = ctx
            .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("connection-manager-geometry")))
            .unwrap()
            .width();
        let form_left = ctx
            .data(|data| {
                data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new("connection-form-geometry"))
            })
            .unwrap()
            .1
            .left();
        for search in [
            "search".to_owned(),
            "very long query ".repeat(50),
            String::new(),
        ] {
            app.connection_manager.search = search;
            for _ in 0..20 {
                let output = manager_frame(&ctx, &mut app, vec![]);
                let footer = painted_text(&output, NEW_MENU).expect("connection controls visible");
                assert!(
                    footer.y > 840.0 && footer.y < 900.0,
                    "connection controls should stay at the bottom: {footer:?}"
                );
                let width = ctx
                    .data(|data| {
                        data.get_temp::<egui::Rect>(egui::Id::new("connection-manager-geometry"))
                    })
                    .unwrap()
                    .width();
                let left = ctx
                    .data(|data| {
                        data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new(
                            "connection-form-geometry",
                        ))
                    })
                    .unwrap()
                    .1
                    .left();
                assert!(
                    (left - form_left).abs() <= 1.0,
                    "search moved the form from {form_left} to {left}"
                );
                assert!(
                    width <= baseline + 1.0,
                    "search grew window from {baseline} to {width}"
                );
            }
        }
    }
    #[test]
    fn duplicate_is_saved_without_connecting_clears_password_and_preserves_dirty_forms() {
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Source".into();
        app.connection_action(Action::Save(false)).unwrap();
        let source = app.connection_manager.draft.as_ref().unwrap().id;
        let original_label = app.label.clone();
        app.connection_manager.password = "EPHEMERAL_DUPLICATE_PASSWORD".into();
        app.connection_manager.search = "source".into();
        app.connection_action(Action::Duplicate(source)).unwrap();
        let copy = app.connection_manager.draft.as_ref().unwrap();
        let copy_id = copy.id;
        assert_ne!(source, copy_id);
        assert_eq!(copy.name, "Source copy");
        assert_eq!(app.prefs.saved_connections.profile(copy_id), Some(copy));
        assert!(app.connection_manager.password.is_empty());
        assert_eq!(app.label, original_label);
        assert!(app.pending.is_none());
        assert_eq!(app.connection_manager.search, "source");
        app.connection_manager.draft.as_mut().unwrap().name = "Unfinished change".into();
        app.connection_manager.password = "KEEP_UNTIL_DISCARD".into();
        assert!(app.connection_action(Action::Duplicate(source)).is_err());
        assert_eq!(app.prefs.saved_connections.profiles.len(), 2);
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Unfinished change"
        );
        assert_eq!(app.connection_manager.password, "KEEP_UNTIL_DISCARD");
        let mut storage = Storage::default();
        app.save_with_window_documents(&mut storage, vec![]);
        assert!(!storage.0["workspace"].contains("EPHEMERAL_DUPLICATE_PASSWORD"));
        assert!(!storage.0["workspace"].contains("KEEP_UNTIL_DISCARD"));
        let restored: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        assert_eq!(
            restored.saved_connections.profile(copy_id).unwrap().name,
            "Source copy"
        );
    }
    #[test]
    fn filtering_preserves_draft_password_order_and_blocks_reorder() {
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Group".into())
            .unwrap();
        for name in ["One", "Two", "Three"] {
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = name.into();
            app.connection_manager.draft.as_mut().unwrap().group = Some(group);
            app.connection_action(Action::Save(false)).unwrap();
        }
        let original = app.prefs.saved_connections.profiles.clone();
        app.connection_manager.draft.as_mut().unwrap().name = "Still editing".into();
        app.connection_manager.password = "SEARCH_IS_NOT_CREDENTIAL_SEARCH".into();
        let draft = app.connection_manager.draft.clone();
        app.connection_manager.search = "tWo".into();
        assert_eq!(
            app.prefs
                .saved_connections
                .matching_profiles(&app.connection_manager.search),
            vec![original[1].id]
        );
        assert!(
            app.connection_action(Action::Move(original[2].id, Some(group), 0))
                .is_err()
        );
        assert!(app.connection_action(Action::MoveGroup(group, 0)).is_err());
        app.connection_manager.search.clear();
        assert_eq!(
            app.prefs.saved_connections.matching_profiles(""),
            original
                .iter()
                .map(|profile| profile.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(app.prefs.saved_connections.profiles, original);
        assert_eq!(app.connection_manager.draft, draft);
        assert_eq!(
            app.connection_manager.password,
            "SEARCH_IS_NOT_CREDENTIAL_SEARCH"
        );
        assert!(
            app.prefs
                .saved_connections
                .matching_profiles("SEARCH_IS_NOT_CREDENTIAL_SEARCH")
                .is_empty()
        );
    }
    #[test]
    fn active_profile_reveal_uses_identity_and_preserves_unfinished_forms() {
        let mut app = app();
        let connection = ConnectionKind::SQLite {
            path: PathBuf::from("same.sqlite"),
        };
        let first = app
            .prefs
            .saved_connections
            .add_profile(Profile::draft("First".into(), connection.clone()))
            .unwrap();
        let mut second = Profile::draft("Second".into(), connection);
        let group = app
            .prefs
            .saved_connections
            .add_group("Servers".into())
            .unwrap();
        second.group = Some(group);
        let second = app.prefs.saved_connections.add_profile(second).unwrap();
        app.connection_manager
            .select(app.prefs.saved_connections.profile(first).unwrap().clone());
        app.connection_manager.search = "hidden".into();
        app.connection_manager.collapsed_groups.insert(Some(group));
        app.select_manager_profile(Some(second));
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        assert!(app.connection_manager.search.is_empty());
        assert!(
            !app.connection_manager
                .collapsed_groups
                .contains(&Some(group))
        );
        assert_eq!(app.connection_manager.scroll_to_profile, Some(second));
        assert!(app.window_requests.is_empty());

        app.connection_manager.draft.as_mut().unwrap().name = "Unfinished".into();
        app.select_manager_profile(Some(first));
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Unfinished"
        );
        assert!(
            app.connection_manager
                .error
                .as_ref()
                .unwrap()
                .contains("Save or discard")
        );
        app.select_manager_profile(Some(second));
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Unfinished"
        );
        app.connection_manager
            .select(app.prefs.saved_connections.profile(second).unwrap().clone());
        app.connection_manager.password = "session-only".into();
        app.select_manager_profile(Some(first));
        assert_eq!(app.connection_manager.password, "session-only");
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        app.select_manager_profile(None);
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        app.select_manager_profile(Some(ProfileId(u64::MAX)));
        assert!(
            app.connection_manager
                .error
                .as_ref()
                .unwrap()
                .contains("removed")
        );
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        assert!(app.pending.is_none());
    }

    #[test]
    fn same_endpoint_profiles_keep_identity_styles_and_failed_connect_preserves_active_session() {
        fn settle(app: &mut Rustable) {
            let deadline = Instant::now() + std::time::Duration::from_secs(5);
            while app.pending.is_some() && Instant::now() < deadline {
                app.poll();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(app.pending.is_none());
        }
        let mut root = app();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("shared.sqlite");
        rusqlite::Connection::open(&path).unwrap();
        let mut a = Profile::draft(
            "Production alias".into(),
            ConnectionKind::SQLite { path: path.clone() },
        );
        a.environment = "Production".into();
        a.color = [190, 20, 30];
        a.id = root.prefs.saved_connections.add_profile(a.clone()).unwrap();
        let mut b = Profile::draft(
            "Development alias".into(),
            ConnectionKind::SQLite { path: path.clone() },
        );
        b.environment = "Development".into();
        b.color = [20, 40, 190];
        b.id = root.prefs.saved_connections.add_profile(b.clone()).unwrap();
        root.prefs.connection_styles.insert(
            path.display().to_string(),
            ConnectionStyle {
                environment: "Legacy fallback".into(),
                color: [1, 2, 3],
            },
        );
        root.connection_manager.select(a.clone());
        connect_saved_test_session(&mut root);
        settle(&mut root);
        assert_eq!(root.active_profile.as_ref().unwrap().id, a.id);
        assert_eq!(root.active_connection_name(), "Production alias");
        assert_eq!(root.active_connection_style().color, a.color);
        root.connection_manager.select(b.clone());
        root.connection_action(Action::OpenWindow).unwrap();
        assert_eq!(root.active_connection_style().environment, "Production");
        let request = root.take_window_requests().pop().unwrap();
        let mut child = root.new_window(&egui::Context::default(), request);
        settle(&mut child);
        assert_eq!(child.active_profile.as_ref().unwrap().id, b.id);
        assert_eq!(child.active_connection_name(), "Development alias");
        assert_eq!(child.active_connection_style().color, b.color);
        root.connection_manager.draft.as_mut().unwrap().name = "Renamed development".into();
        root.connection_manager.draft.as_mut().unwrap().color = [30, 200, 40];
        root.connection_action(Action::Save(false)).unwrap();
        root.sync_window_profile(&mut child);
        assert_eq!(child.active_connection_name(), "Renamed development");
        assert_eq!(child.active_connection_style().color, [30, 200, 40]);
        assert_eq!(root.active_connection_name(), "Production alias");
        assert_eq!(root.active_connection_style().color, a.color);
        assert_eq!(
            root.prefs.connection_styles[&path.display().to_string()].environment,
            "Legacy fallback"
        );
        let mut storage = Storage::default();
        root.save_with_window_documents(&mut storage, vec![]);
        let prefs: Preferences = eframe::get_value(&storage, "workspace").unwrap();
        let mut restored = Rustable::with_preferences(&egui::Context::default(), prefs);
        settle(&mut restored);
        for (id, name, color) in [
            (a.id, "Production alias", a.color),
            (b.id, "Renamed development", [30, 200, 40]),
        ] {
            restored.connection_action(Action::Select(id)).unwrap();
            connect_saved_test_session(&mut restored);
            settle(&mut restored);
            assert_eq!(restored.active_profile.as_ref().unwrap().id, id);
            assert_eq!(restored.active_connection_name(), name);
            assert_eq!(restored.active_connection_style().color, color);
        }
        let mut failed = Profile::draft(
            "Cannot connect".into(),
            ConnectionKind::SQLite {
                path: directory.path().into(),
            },
        );
        failed.environment = "Wrong environment".into();
        root.connection_manager.select(failed);
        connect_saved_test_session(&mut root);
        assert_eq!(root.active_profile.as_ref().unwrap().id, a.id);
        settle(&mut root);
        assert!(root.error.is_some());
        assert_eq!(root.active_profile.as_ref().unwrap().id, a.id);
        assert_eq!(root.active_connection_name(), "Production alias");
        assert_eq!(root.active_connection_style().environment, "Production");
        // A failed reconnect of the same profile keeps the working endpoint and identity.
        root.connection_manager.select(a.clone());
        root.connection_manager.draft.as_mut().unwrap().connection = ConnectionKind::SQLite {
            path: directory.path().into(),
        };
        connect_saved_test_session(&mut root);
        settle(&mut root);
        assert!(root.error.is_some());
        assert_eq!(root.active_profile.as_ref().unwrap().id, a.id);
        assert_eq!(root.active_connection_style().color, a.color);
        assert_eq!(root.label, path.display().to_string());
        root.dispatch(
            Command::Open(Some(path.clone())),
            Pending::Connect(Some(path)),
        );
        settle(&mut root);
        assert!(root.active_profile.is_none());
        assert_eq!(
            root.active_connection_style().environment,
            "Legacy fallback"
        );
        // Removing a definition leaves its already-connected child accurately labeled.
        root.connection_action(Action::Delete(b.id)).unwrap();
        root.sync_window_profile(&mut child);
        assert_eq!(child.active_connection_name(), "Renamed development");
        assert_eq!(child.active_profile.as_ref().unwrap().id, b.id);
    }
    #[test]
    fn restored_profile_can_be_selected_by_clicking_its_draggable_row() {
        let mut original = app();
        original.connection_action(Action::New(true)).unwrap();
        original.connection_manager.draft.as_mut().unwrap().name = "Click restored profile".into();
        original.connection_action(Action::Save(false)).unwrap();
        let mut storage = Storage::default();
        original.save_with_window_documents(&mut storage, Vec::new());
        let ctx = egui::Context::default();
        let prefs = eframe::get_value(&storage, "workspace").unwrap();
        let mut restored = Rustable::with_preferences(&ctx, prefs);
        restored.connections = true;
        let frame = |app: &mut Rustable, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400.0, 900.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.connections_window(ctx),
            )
        };
        let _ = frame(&mut restored, vec![]);
        let output = frame(&mut restored, vec![]);
        fn position(shape: &egui::Shape) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == "Click restored profile" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(position),
                _ => None,
            }
        }
        let point = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape))
            .expect("profile row painted");
        let _ = frame(
            &mut restored,
            vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(restored.connection_manager.draft.is_none());
        let _ = frame(
            &mut restored,
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(
            restored
                .connection_manager
                .draft
                .as_ref()
                .map(|profile| profile.name.as_str()),
            Some("Click restored profile")
        );
    }
    #[test]
    fn opening_new_window_queues_private_credentials_without_replacing_current_session() {
        let mut app = app();
        let original_label = app.label.clone();
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Separate session".into();
        app.connection_manager.password = "WINDOW_SECRET_ONLY".into();
        app.connection_action(Action::OpenWindow).unwrap();
        assert_eq!(app.label, original_label);
        assert!(app.pending.is_none());
        let requests = app.take_window_requests();
        assert_eq!(requests.len(), 1);
        assert!(
            matches!(&requests[0].connection, crate::session_windows::WindowConnection::Postgres(config) if config.password == "WINDOW_SECRET_ONLY")
        );
        assert!(app.take_window_requests().is_empty());
        app.connection_action(Action::Save(true)).unwrap();
        app.connection_action(Action::Save(true)).unwrap();
        let additional = app.take_window_requests();
        assert_eq!(
            additional.len(),
            2,
            "each Open creates a distinct native workspace request"
        );
        assert_eq!(
            additional[0].identity.as_ref().unwrap().id,
            additional[1].identity.as_ref().unwrap().id
        );
        assert!(app.pending.is_none(), "manager must never connect in place");
        let mut storage = Storage::default();
        app.save_with_window_documents(&mut storage, Vec::new());
        assert!(!storage.0["workspace"].contains("WINDOW_SECRET_ONLY"));
        assert_eq!(app.prefs.saved_connections.profiles.len(), 1);
    }
    #[test]
    fn saved_connection_survives_preferences_roundtrip_without_session_password() {
        let mut app = app();
        app.connection_action(Action::New(true)).unwrap();
        let draft = app.connection_manager.draft.as_mut().unwrap();
        draft.name = "Staging".into();
        draft.environment = "Staging".into();
        draft.color = [123, 45, 67];
        app.connection_manager.password = "NEVER_PERSIST_THIS".into();
        app.connection_action(Action::Save(false)).unwrap();
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "preferences", &app.prefs);
        assert!(!storage.0["preferences"].contains("NEVER_PERSIST_THIS"));
        let restored: Preferences = eframe::get_value(&storage, "preferences").unwrap();
        let profile = &restored.saved_connections.profiles[0];
        assert_eq!(profile.name, "Staging");
        assert_eq!(profile.environment, "Staging");
        assert_eq!(profile.color, [123, 45, 67]);
    }
    #[test]
    fn dirty_form_requires_explicit_discard_and_stale_file_dialog_cannot_modify_new_draft() {
        let mut app = app();
        app.connection_action(Action::New(false)).unwrap();
        let old_generation = app.connection_manager.generation;
        assert!(app.connection_action(Action::New(true)).is_err());
        app.connection_action(Action::Discard).unwrap();
        app.connection_action(Action::New(false)).unwrap();
        app.connection_manager.set_path(
            old_generation,
            ProfileFile::Sqlite,
            "/tmp/stale.sqlite".into(),
        );
        assert!(
            matches!(&app.connection_manager.draft.as_ref().unwrap().connection, ConnectionKind::SQLite { path } if path.as_os_str().is_empty())
        );
    }
    fn saved_sqlite(app: &mut Rustable, name: &str, group: Option<GroupId>) -> ProfileId {
        let mut profile = Profile::draft(
            name.into(),
            ConnectionKind::SQLite {
                path: PathBuf::from(format!("/fixtures/{name}.sqlite")),
            },
        );
        profile.group = group;
        app.prefs.saved_connections.add_profile(profile).unwrap()
    }
    fn test_rect(ctx: &egui::Context, name: &'static str) -> egui::Rect {
        ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(name)))
            .unwrap()
    }
    /// Click a menu entry painted in the last frame, then render the result.
    fn menu_click(ctx: &egui::Context, app: &mut Rustable, label: &str) -> egui::FullOutput {
        let mut output = manager_frame(ctx, app, vec![]);
        // Popups paint last; prefer them over the same text in the list behind.
        output.shapes.reverse();
        let target = painted_text(&output, label).unwrap_or_else(|| panic!("{label} is shown"));
        manager_click(ctx, app, target, egui::PointerButton::Primary);
        manager_frame(ctx, app, vec![])
    }
    /// Horizontal rules in the list column strictly between two heights.
    fn dividers(output: &egui::FullOutput, above: f32, below: f32) -> usize {
        output
            .shapes
            .iter()
            .filter(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, .. } => {
                    points[0].y == points[1].y
                        && points[0].y > above.min(below)
                        && points[0].y < above.max(below)
                        && points[0].x.max(points[1].x) < 540.0
                }
                _ => false,
            })
            .count()
    }
    fn painted_icon(
        ctx: &egui::Context,
        output: &egui::FullOutput,
        name: &str,
        size: u32,
    ) -> Option<egui::Pos2> {
        let Ok(egui::load::TexturePoll::Ready { texture }) = ctx.try_load_texture(
            &format!("bytes://lucide/{name}.svg"),
            egui::TextureOptions::LINEAR,
            egui::load::SizeHint::Width(size),
        ) else {
            return None;
        };
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == texture.id => Some(
                    egui::Rect::from_points(
                        &mesh.vertices.iter().map(|v| v.pos).collect::<Vec<_>>(),
                    )
                    .center(),
                ),
                _ => None,
            })
    }

    #[test]
    fn preferences_saved_before_list_options_keep_the_previous_list() {
        let mut storage = Storage::default();
        storage
            .0
            .insert("preferences".into(), "(connections_migrated:true)".into());
        let restored: Preferences = eframe::get_value(&storage, "preferences").unwrap();
        assert_eq!(
            restored.connection_list,
            crate::connection_profiles::ListOptions::default()
        );
        let mut app = app();
        app.prefs.connection_list.sort = ListSort::Name;
        app.prefs.connection_list.groups_first = true;
        app.prefs.connection_list.show_address = false;
        eframe::set_value(&mut storage, "preferences", &app.prefs);
        let restored: Preferences = eframe::get_value(&storage, "preferences").unwrap();
        assert_eq!(restored.connection_list, app.prefs.connection_list);
    }

    #[test]
    fn ungrouped_connections_sit_beside_a_divider_without_a_heading() {
        let ctx = egui::Context::default();
        let mut app = app();
        saved_sqlite(&mut app, "Loose row", None);
        saved_sqlite(&mut app, "Second loose row", None);
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Ungrouped").is_none());
        let first = painted_text(&output, "Loose row").unwrap();
        let second = painted_text(&output, "Second loose row").unwrap();
        assert_eq!(
            dividers(&output, first.y, second.y + 40.0),
            0,
            "nothing to separate without groups"
        );

        let group = app
            .prefs
            .saved_connections
            .add_group("Team".into())
            .unwrap();
        saved_sqlite(&mut app, "Grouped row", Some(group));
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Ungrouped").is_none());
        let loose = painted_text(&output, "Second loose row").unwrap();
        let heading = painted_text(&output, "Team").unwrap();
        let grouped = painted_text(&output, "Grouped row").unwrap();
        assert!(loose.y < heading.y, "no group comes first by default");
        assert_eq!(dividers(&output, loose.y, heading.y), 1);
        // Both names are equally long, so their centres differ by the indent alone.
        assert_eq!("Grouped row".len(), "Loose row".len() + 2);
        assert!(
            painted_text(&output, "Loose row").unwrap().x < grouped.x - 12.0,
            "only grouped rows are indented"
        );

        app.prefs.connection_list.groups_first = true;
        let output = manager_frame(&ctx, &mut app, vec![]);
        let loose = painted_text(&output, "Loose row").unwrap();
        let grouped = painted_text(&output, "Grouped row").unwrap();
        assert!(grouped.y < loose.y);
        assert_eq!(dividers(&output, grouped.y, loose.y), 1);

        // Collapsing every group leaves the connections without one in view.
        app.connection_manager.collapsed_groups.insert(Some(group));
        app.connection_manager.collapsed_groups.insert(None);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Grouped row").is_none());
        assert!(painted_text(&output, "Loose row").is_some());
    }

    #[test]
    fn list_options_menu_changes_the_view_and_never_the_saved_order() {
        let ctx = egui::Context::default();
        let mut app = app();
        let beta = app
            .prefs
            .saved_connections
            .add_group("Beta".into())
            .unwrap();
        let alpha = app
            .prefs
            .saved_connections
            .add_group("Alpha".into())
            .unwrap();
        let zed = saved_sqlite(&mut app, "Zed", Some(beta));
        saved_sqlite(&mut app, "Amy", Some(beta));
        let solo = saved_sqlite(&mut app, "Solo", None);
        let saved = serde_json::to_string(&app.prefs.saved_connections).unwrap();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let y = |output: &egui::FullOutput, label: &str| painted_text(output, label).unwrap().y;
        assert!(y(&output, "Solo") < y(&output, "Beta"));
        assert!(y(&output, "Beta") < y(&output, "Alpha"));
        assert!(y(&output, "Zed") < y(&output, "Amy"));
        assert!(painted_text(&output, "/fixtures/Solo.sqlite").is_some());
        let row_step = y(&output, "Amy") - y(&output, "Zed");

        let open = |app: &mut Rustable| {
            let button = test_rect(&ctx, "connection-list-options-button").center();
            manager_click(&ctx, app, button, egui::PointerButton::Primary);
        };
        open(&mut app);
        let output = manager_frame(&ctx, &mut app, vec![]);
        for label in [
            "SORT BY",
            "Name A–Z",
            "Recently used",
            "Custom order",
            "Groups first",
            "Show address",
            "Expand all",
            "Collapse all",
        ] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        // The menu's heading is a section label, at the size shared with the lists.
        let heading = painted_galleys(&output)
            .into_iter()
            .find(|galley| galley.text() == "SORT BY")
            .unwrap();
        assert_eq!(
            heading.job.sections[0].format.font_id.size,
            crate::controls::SECTION_LABEL_SIZE
        );
        let output = menu_click(&ctx, &mut app, "Name A–Z");
        assert_eq!(app.prefs.connection_list.sort, ListSort::Name);
        assert!(
            painted_text(&output, "Custom order").is_none(),
            "menu closed"
        );
        assert!(y(&output, "Alpha") < y(&output, "Beta"));
        assert!(y(&output, "Amy") < y(&output, "Zed"));
        assert_eq!(
            serde_json::to_string(&app.prefs.saved_connections).unwrap(),
            saved
        );

        // A sorted view cannot be reordered, by menu or by a stale request.
        let row = painted_text(&output, "Zed").unwrap();
        manager_click(&ctx, &mut app, row, egui::PointerButton::Secondary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let up = painted_text(&output, "Move up").unwrap();
        manager_click(&ctx, &mut app, up, egui::PointerButton::Primary);
        assert!(
            app.connection_action(Action::Move(zed, Some(beta), 1))
                .is_err()
        );
        assert!(app.connection_action(Action::MoveGroup(alpha, 0)).is_err());
        assert_eq!(
            serde_json::to_string(&app.prefs.saved_connections).unwrap(),
            saved
        );
        manager_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(!egui::Popup::is_any_open(&ctx));

        open(&mut app);
        menu_click(&ctx, &mut app, "Groups first");
        assert!(app.prefs.connection_list.groups_first);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(y(&output, "Beta") < y(&output, "Solo"));

        open(&mut app);
        let output = menu_click(&ctx, &mut app, "Show address");
        assert!(!app.prefs.connection_list.show_address);
        assert!(painted_text(&output, "/fixtures/Solo.sqlite").is_none());
        assert!(
            y(&output, "Zed") - y(&output, "Amy") < row_step,
            "rows without an address are shorter"
        );

        open(&mut app);
        let output = menu_click(&ctx, &mut app, "Collapse all");
        assert_eq!(
            app.connection_manager.collapsed_groups,
            [Some(alpha), Some(beta)].into_iter().collect()
        );
        assert!(painted_text(&output, "Zed").is_none());
        assert!(painted_text(&output, "Solo").is_some());
        open(&mut app);
        let output = menu_click(&ctx, &mut app, "Expand all");
        assert!(app.connection_manager.collapsed_groups.is_empty());
        assert!(painted_text(&output, "Zed").is_some());

        // Changing group is not a reorder, and Custom order brings reordering back.
        app.connection_action(Action::Move(solo, Some(alpha), usize::MAX))
            .unwrap();
        open(&mut app);
        menu_click(&ctx, &mut app, "Custom order");
        assert_eq!(app.prefs.connection_list.sort, ListSort::Custom);
        app.connection_action(Action::Move(zed, Some(beta), 1))
            .unwrap();
        app.connection_action(Action::MoveGroup(alpha, 0)).unwrap();
        assert_eq!(app.prefs.saved_connections.groups[0].id, alpha);
    }

    #[test]
    fn opening_a_connection_records_it_for_the_recently_used_order() {
        let mut app = app();
        let mut ids = Vec::new();
        for name in ["Opened first", "Never opened", "Opened last"] {
            app.connection_action(Action::New(false)).unwrap();
            let draft = app.connection_manager.draft.as_mut().unwrap();
            draft.name = name.into();
            draft.connection = ConnectionKind::SQLite {
                path: PathBuf::from(":memory:"),
            };
            app.connection_action(Action::Save(false)).unwrap();
            ids.push(app.connection_manager.draft.as_ref().unwrap().id);
        }
        assert!(app.prefs.connection_list.recent.is_empty());
        for id in [ids[0], ids[2]] {
            app.connection_action(Action::SelectAndOpen(id)).unwrap();
        }
        assert_eq!(app.take_window_requests().len(), 2);
        assert_eq!(app.prefs.connection_list.recent, [ids[2], ids[0]]);
        app.prefs.connection_list.sort = ListSort::Recent;
        let store = &app.prefs.saved_connections;
        let order: Vec<_> = store
            .list_order(&app.prefs.connection_list)
            .into_iter()
            .flat_map(|(_, members)| members)
            .map(|index| store.profiles[index].id)
            .collect();
        assert_eq!(order, [ids[2], ids[0], ids[1]]);
        assert_eq!(
            store
                .profiles
                .iter()
                .map(|profile| profile.id)
                .collect::<Vec<_>>(),
            ids
        );
    }

    #[test]
    fn group_row_shows_its_folder_until_the_pointer_brings_the_chevron() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Hover group".into())
            .unwrap();
        saved_sqlite(&mut app, "Member", Some(group));
        saved_sqlite(&mut app, "Other member", Some(group));
        app.connections = true;
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        let heading = painted_text(&output, "Hover group").unwrap();
        let folder = painted_icon(&ctx, &output, "folder", 20).expect("folder icon");
        assert!((folder.y - heading.y).abs() < 4.0 && folder.x < heading.x);
        assert!(painted_icon(&ctx, &output, "chevron-down", 14).is_none());
        assert!(painted_icon(&ctx, &output, "chevron-right", 14).is_none());
        let count = painted_text(&output, "2").expect("member count");
        assert!((count.y - heading.y).abs() < 4.0 && count.x > heading.x);

        let hover = |app: &mut Rustable, pos| {
            manager_frame(&ctx, app, vec![egui::Event::PointerMoved(pos)]);
            manager_frame(&ctx, app, vec![egui::Event::PointerMoved(pos)]);
            manager_frame(&ctx, app, vec![egui::Event::PointerMoved(pos)])
        };
        let output = hover(&mut app, heading);
        let chevron = painted_icon(&ctx, &output, "chevron-down", 14).expect("expanded chevron");
        assert!(
            (chevron - folder).length() < 1.0,
            "the chevron takes the folder's slot"
        );
        assert!(painted_icon(&ctx, &output, "folder", 20).is_none());

        // A click on the name selects; a click on the icon slot collapses.
        manager_click(&ctx, &mut app, heading, egui::PointerButton::Primary);
        assert!(app.connection_manager.collapsed_groups.is_empty());
        manager_click(&ctx, &mut app, chevron, egui::PointerButton::Primary);
        assert!(
            app.connection_manager
                .collapsed_groups
                .contains(&Some(group))
        );
        let output = hover(&mut app, chevron);
        assert!(painted_icon(&ctx, &output, "chevron-right", 14).is_some());
        assert!(painted_text(&output, "Member").is_none());
        manager_click(&ctx, &mut app, chevron, egui::PointerButton::Primary);
        assert!(app.connection_manager.collapsed_groups.is_empty());

        let output = hover(&mut app, egui::pos2(900.0, 700.0));
        assert!(painted_icon(&ctx, &output, "folder", 20).is_some());
        assert!(painted_icon(&ctx, &output, "chevron-down", 14).is_none());
    }

    #[test]
    fn footer_menus_keep_every_action_reachable() {
        let ctx = egui::Context::default();
        let mut app = app();
        saved_sqlite(&mut app, "Loose row", None);
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        for label in ["New group", "Import…", "Settings…"] {
            assert!(painted_text(&output, label).is_none(), "{label}");
        }

        let output = menu_click(&ctx, &mut app, NEW_MENU);
        for label in ["New connection", "New group", "Import…"] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        let output = menu_click(&ctx, &mut app, "Import…");
        for label in ["From TablePro…", "From TablePlus…"] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        while egui::Popup::is_any_open(&ctx) {
            manager_frame(
                &ctx,
                &mut app,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }

        menu_click(&ctx, &mut app, NEW_MENU);
        menu_click(&ctx, &mut app, "New connection");
        assert!(app.connection_manager.new_connection.is_some());
        app.connection_manager.new_connection = None;
        // The picker's modal layer blocks the list for one more frame.
        manager_frame(&ctx, &mut app, vec![]);
        menu_click(&ctx, &mut app, NEW_MENU);
        menu_click(&ctx, &mut app, "New group");
        assert_eq!(app.prefs.saved_connections.groups.len(), 1);
        assert!(app.connection_manager.rename_group.take().is_some());

        let settings = test_rect(&ctx, "connection-settings-button").center();
        manager_click(&ctx, &mut app, settings, egui::PointerButton::Primary);
        assert!(!app.settings_open);
        menu_click(&ctx, &mut app, "Settings…");
        assert!(app.settings_open);
    }

    fn transfer_request(ctx: &egui::Context) -> Option<TransferRequest> {
        let id = egui::Id::new("connection-transfer-request");
        ctx.data_mut(|data| {
            let request = data.get_temp::<TransferRequest>(id);
            data.remove::<TransferRequest>(id);
            request
        })
    }

    #[test]
    fn export_and_import_entries_ask_for_a_file_without_opening_a_dialog() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Team".into())
            .unwrap();
        saved_sqlite(&mut app, "Team row", Some(group));
        saved_sqlite(&mut app, "Loose row", None);
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);

        menu_click(&ctx, &mut app, NEW_MENU);
        menu_click(&ctx, &mut app, "Export…");
        let Some(TransferRequest::Export {
            file_name,
            json,
            connections,
        }) = transfer_request(&ctx)
        else {
            panic!("Export… asks for a file to write");
        };
        assert_eq!(file_name, "rustable-connections.json");
        assert_eq!(connections, 2);
        assert!(json.contains("Team row") && json.contains("Loose row"));
        assert!(!egui::Popup::is_any_open(&ctx));

        menu_click(&ctx, &mut app, NEW_MENU);
        menu_click(&ctx, &mut app, "Import…");
        menu_click(&ctx, &mut app, "Rustable file…");
        assert_eq!(transfer_request(&ctx), Some(TransferRequest::Import));

        let output = manager_frame(&ctx, &mut app, vec![]);
        let heading = painted_text(&output, "Team").unwrap();
        manager_click(&ctx, &mut app, heading, egui::PointerButton::Secondary);
        menu_click(&ctx, &mut app, "Export group…");
        let Some(TransferRequest::Export {
            file_name,
            json,
            connections,
        }) = transfer_request(&ctx)
        else {
            panic!("Export group… asks for a file to write");
        };
        assert_eq!(file_name, "Team-connections.json");
        assert_eq!(connections, 1);
        assert!(json.contains("Team row") && !json.contains("Loose row"));
        assert!(
            app.connection_manager.transfer.is_none(),
            "tests record the request instead of opening a dialog"
        );
    }

    #[test]
    fn exported_file_holds_no_password_fields_for_any_connector() {
        let ctx = egui::Context::default();
        let mut profiles = Vec::new();
        for (index, connector) in crate::connector_catalog::Connector::ALL
            .into_iter()
            .enumerate()
        {
            let mut app = Rustable::with_launcher_preferences(&ctx, Preferences::default());
            app.connection_action(connector_action(connector).unwrap())
                .unwrap();
            app.connection_manager.password = "session-secret-must-not-be-exported".into();
            app.connection_manager.sentinel_password =
                "sentinel-secret-must-not-be-exported".into();
            let mut profile = app.connection_manager.draft.take().unwrap();
            profile.id = ProfileId(index as u64 + 10);
            profile.name = connector.metadata().name.into();
            profile.remember_password = true;
            if let ConnectionKind::Redis(settings) = &mut profile.connection {
                settings.sentinel = Some(crate::redis_settings::Sentinel {
                    remember_password: true,
                    ..Default::default()
                });
            }
            profiles.push(profile);
        }
        let count = profiles.len();
        // Saved profiles as they are read from preferences, whatever each form requires.
        let store: crate::connection_profiles::ConnectionProfiles =
            serde_json::from_value(serde_json::json!({ "profiles": profiles })).unwrap();
        let json = store.export_json(None).unwrap();
        assert!(!json.contains("secret-must-not-be-exported"));
        fn keys(value: &serde_json::Value, found: &mut Vec<String>) {
            match value {
                serde_json::Value::Object(map) => {
                    for (key, value) in map {
                        found.push(key.to_lowercase());
                        keys(value, found);
                    }
                }
                serde_json::Value::Array(values) => {
                    values.iter().for_each(|value| keys(value, found))
                }
                _ => {}
            }
        }
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["profiles"].as_array().unwrap().len(), count);
        let mut found = Vec::new();
        keys(&value, &mut found);
        assert!(found.iter().any(|key| key == "host"));
        for key in found {
            assert!(
                !["password", "passphrase", "secret", "credential"]
                    .iter()
                    .any(|word| key.contains(word)),
                "{key} looks like a secret"
            );
            // `token_kind` names the kind of token a warehouse expects, not a token.
            assert!(!key.contains("token") || key == "token_kind", "{key}");
        }
    }

    #[test]
    fn exported_file_round_trips_through_disk_into_another_installation() {
        let mut source = app();
        let team = source
            .prefs
            .saved_connections
            .add_group("Team".into())
            .unwrap();
        saved_sqlite(&mut source, "Loose row", None);
        let mut staging = Profile::draft(
            "Staging".into(),
            ConnectionKind::Postgres(PostgresProfile {
                host: "db.internal".into(),
                ssh: Some(SshOptions {
                    host: "gateway.example".into(),
                    user: "jump".into(),
                    identity_file: Some("/home/source/.ssh/id_staging".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        );
        staging.group = Some(team);
        staging.environment = "Staging".into();
        staging.color = [9, 8, 7];
        staging.remember_password = true;
        source.prefs.saved_connections.add_profile(staging).unwrap();
        source.connection_manager.password = "NEVER_EXPORT_THIS".into();

        let directory = std::env::temp_dir().join(format!(
            "rustable-connection-export-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("connections.json");
        let request = source.connection_export_request(None).unwrap();
        assert!(matches!(
            complete_connection_transfer(request.clone(), None),
            Ok(None)
        ));
        assert!(!path.exists(), "a cancelled dialog writes nothing");
        let exported = complete_connection_transfer(request, Some(path.clone())).unwrap();
        assert!(matches!(exported, Some(Transfer::Exported(2))));
        source.finish_connection_transfer(Ok(exported));
        assert_eq!(
            source.connection_manager.import_notice.as_deref(),
            Some("Exported 2 connections. Passwords are not included.")
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("NEVER_EXPORT_THIS"));
        assert!(!text.to_lowercase().contains("password"));

        let mut target = app();
        saved_sqlite(&mut target, "Already here", None);
        let revision = target.profiles_revision;
        // The worker that reads the file hands it over parsed, with the other
        // machine's key file already gone.
        let loaded = complete_connection_transfer(TransferRequest::Import, Some(path.clone()));
        assert!(matches!(loaded, Ok(Some(Transfer::Import(_)))));
        assert!(!format!("{loaded:?}").contains("id_staging"));
        target.finish_connection_transfer(loaded);
        assert_eq!(target.connection_manager.error, None);
        assert_eq!(
            target.connection_manager.import_notice.as_deref(),
            Some(
                "Imported 2 connections. Passwords are not included; review the settings before connecting. 1 connection needs an SSH key, certificate or JDBC file chosen again, because file paths are not imported: Staging."
            )
        );
        assert_ne!(target.profiles_revision, revision);
        assert!(
            target.connection_manager.credential_pending.is_empty(),
            "an import never touches the credential store"
        );
        let store = &target.prefs.saved_connections;
        assert_eq!(store.groups.len(), 1);
        assert_eq!(store.groups[0].name, "Team");
        assert_eq!(store.profiles.len(), 3);
        for (original, restored) in source
            .prefs
            .saved_connections
            .profiles
            .iter()
            .zip(&store.profiles[1..])
        {
            let mut expected = original.clone();
            expected.id = restored.id;
            expected.group = original.group.map(|_| store.groups[0].id);
            expected.remember_password = false;
            if let ConnectionKind::Postgres(settings) = &mut expected.connection {
                assert!(
                    settings
                        .ssh
                        .as_mut()
                        .unwrap()
                        .identity_file
                        .take()
                        .is_some()
                );
            }
            assert_eq!(restored, &expected);
        }

        // Importing it again, or something that is not an export, changes nothing.
        let before = serde_json::to_string(store).unwrap();
        let loaded = complete_connection_transfer(TransferRequest::Import, Some(path.clone()));
        target.finish_connection_transfer(loaded);
        assert_eq!(
            target.connection_manager.import_notice.as_deref(),
            Some(
                "Imported 0 connections. Skipped 2 already saved. Passwords are not included; review the settings before connecting."
            )
        );
        std::fs::write(&path, "[{\"Driver\":\"PostgreSQL\"}]").unwrap();
        let loaded = complete_connection_transfer(TransferRequest::Import, Some(path.clone()));
        assert!(loaded.is_err(), "the worker rejects what it cannot parse");
        target.finish_connection_transfer(loaded);
        assert_eq!(
            target.connection_manager.error.as_deref(),
            Some("Unsupported file. Choose a connections file exported from Rustable.")
        );
        let missing = complete_connection_transfer(
            TransferRequest::Import,
            Some(directory.join("missing.json")),
        );
        assert!(missing.is_err());
        assert_eq!(
            serde_json::to_string(&target.prefs.saved_connections).unwrap(),
            before
        );
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// One manager frame in a window of `size` at `time` seconds, to the right of a
    /// strip `strip` points wide, as the shell draws one while connections are open.
    fn sized_frame(
        ctx: &egui::Context,
        app: &mut Rustable,
        size: [f32; 2],
        strip: f32,
        time: f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                if strip > 0.0 {
                    egui::SidePanel::left("test-connection-strip")
                        .resizable(false)
                        .exact_width(strip)
                        .show(ctx, |_| {});
                }
                app.connections_window(ctx)
            },
        )
    }
    fn form_geometry(ctx: &egui::Context) -> (egui::Vec2, egui::Rect) {
        ctx.data(|data| {
            data.get_temp::<(egui::Vec2, egui::Rect)>(egui::Id::new("connection-form-geometry"))
        })
        .unwrap()
    }
    /// Every text painted in the frame, tooltips and menus included.
    fn painted_galleys(output: &egui::FullOutput) -> Vec<std::sync::Arc<egui::Galley>> {
        fn collect(shape: &egui::Shape, found: &mut Vec<std::sync::Arc<egui::Galley>>) {
            match shape {
                egui::Shape::Text(text) => found.push(text.galley.clone()),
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
    /// Hold the pointer still at `pos` until hover text has had time to appear.
    fn hover_until_tooltip(
        ctx: &egui::Context,
        app: &mut Rustable,
        size: [f32; 2],
        pos: egui::Pos2,
        start: f64,
    ) -> egui::FullOutput {
        let mut output = sized_frame(
            ctx,
            app,
            size,
            0.0,
            start,
            vec![egui::Event::PointerMoved(pos)],
        );
        for step in 1..=6 {
            output = sized_frame(ctx, app, size, 0.0, start + f64::from(step) * 0.5, vec![]);
        }
        output
    }
    fn close_popups(ctx: &egui::Context, app: &mut Rustable) {
        while egui::Popup::is_any_open(ctx) {
            manager_frame(
                ctx,
                app,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
    }

    #[test]
    fn saved_connections_fill_a_column_at_the_left_edge_beside_a_centred_form() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Team".into())
            .unwrap();
        saved_sqlite(&mut app, "Grouped row", Some(group));
        app.connection_action(Action::New(true)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Layout profile".into();
        app.connection_action(Action::Save(false)).unwrap();
        app.connections = true;
        let frame = |app: &mut Rustable, size: [f32; 2], strip: f32| {
            for _ in 0..3 {
                sized_frame(&ctx, app, size, strip, 0.0, vec![]);
            }
            sized_frame(&ctx, app, size, strip, 0.0, vec![])
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;

        let output = frame(&mut app, [1400.0, 900.0], 0.0);
        let list = test_rect(&ctx, "connection-list-geometry");
        assert!(
            near(list.left(), 0.0) && near(list.top(), 0.0),
            "the column starts at the manager's corner: {list:?}"
        );
        assert!(
            near(list.width(), 320.0) && near(list.bottom(), 900.0),
            "and runs the manager's height: {list:?}"
        );
        // Search and list options at the top.
        let options = test_rect(&ctx, "connection-list-options-button");
        assert!(near(options.top(), 12.0) && near(options.right(), 308.0));
        // New and Settings pinned at the bottom.
        let settings = test_rect(&ctx, "connection-settings-button");
        assert!(settings.bottom() > 870.0 && settings.bottom() <= 888.0);
        assert!(near(settings.right(), 308.0));
        let new = painted_text(&output, NEW_MENU).expect("New button");
        assert!(near(new.y, settings.center().y) && new.x < 100.0);
        // The list between them.
        for label in ["Layout profile", "Team", "Grouped row"] {
            let row = painted_text(&output, label).unwrap();
            assert!(
                row.x < list.right() && row.y > options.bottom() && row.y < settings.top(),
                "{label}: {row:?}"
            );
        }
        // The form takes what is left: centred, and as wide as it was before.
        let panel = test_rect(&ctx, "connection-manager-geometry");
        assert!(near(panel.left(), list.right()) && near(panel.right(), 1400.0));
        let (content, inner) = form_geometry(&ctx);
        assert!(near(inner.width(), FORM_MAX_WIDTH), "{inner:?}");
        assert!(near(inner.center().x, (list.right() + 1400.0) * 0.5));
        assert!(content.x <= inner.width() + 1.0);

        // Beside the strip of open connections the column starts at the strip's edge.
        frame(&mut app, [1400.0, 900.0], 68.0);
        let list = test_rect(&ctx, "connection-list-geometry");
        assert!(near(list.left(), 68.0) && near(list.width(), 320.0) && near(list.bottom(), 900.0));
        let (_, inner) = form_geometry(&ctx);
        assert!(near(inner.width(), FORM_MAX_WIDTH));
        assert!(near(inner.center().x, (list.right() + 1400.0) * 0.5));

        // Narrower windows: the column keeps a third of the manager down to 240
        // points, then gives way so the form's fields still fit, down to 180.
        for (width, column) in [
            (960.0, 316.8),
            (760.0, 250.8),
            (500.0, 210.0),
            (440.0, 180.0),
        ] {
            let output = frame(&mut app, [width, 650.0], 0.0);
            let list = test_rect(&ctx, "connection-list-geometry");
            assert!(
                near(list.left(), 0.0) && near(list.width(), column),
                "{width}: {list:?}"
            );
            assert!(near(list.width(), connection_list_width(width)));
            for name in [
                "connection-list-options-button",
                "connection-settings-button",
            ] {
                let button = test_rect(&ctx, name);
                assert!(
                    button.left() > 0.0 && button.right() < list.right(),
                    "{width}: {name} leaves the column: {button:?}"
                );
            }
            let new = painted_text(&output, NEW_MENU).expect("New button");
            assert!(new.x < list.right() && new.y > 600.0 && new.y < 650.0);
            if width < 500.0 {
                continue;
            }
            let panel = test_rect(&ctx, "connection-manager-geometry");
            assert!(
                near(panel.left(), list.right()) && near(panel.right(), width),
                "{width}: the form is pushed past the window: {panel:?}"
            );
            let (content, inner) = form_geometry(&ctx);
            assert!(
                content.x <= inner.width() + 1.0,
                "{width}: the form's fields overflow sideways: {content:?} {inner:?}"
            );
            for label in ["Delete", "Save", "Connect"] {
                let action = painted_text(&output, label).expect("form action");
                assert!(
                    action.x > list.right() && action.x < width && action.y < 650.0,
                    "{width}: {label} is clipped: {action:?}"
                );
            }
        }
    }

    #[test]
    fn welcome_screen_keeps_the_whole_manager_until_there_is_something_to_list() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let list = egui::Id::new("connection-list-geometry");
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(list)).is_none());
        let panel = test_rect(&ctx, "connection-manager-geometry");
        assert_eq!((panel.left(), panel.right()), (0.0, 1400.0));
        assert!(painted_text(&output, "Welcome to Rustable").is_some());
        assert!(painted_text(&output, NEW_MENU).is_none());

        // Choosing an engine brings the column in beside its form, with a way on.
        let sqlite = painted_text(&output, "SQLite").unwrap();
        manager_click(&ctx, &mut app, sqlite, egui::PointerButton::Primary);
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let column = test_rect(&ctx, "connection-list-geometry");
        assert_eq!(column.left(), 0.0);
        for label in [
            "Your connections",
            "Choose New below to add a database connection.",
            NEW_MENU,
        ] {
            let text = painted_text(&output, label).unwrap_or_else(|| panic!("{label}"));
            assert!(text.x < column.right(), "{label}");
        }
    }

    /// Every rectangle painted in the frame, as (rectangle, textured).
    fn painted_rects(output: &egui::FullOutput) -> Vec<(egui::Rect, bool)> {
        fn collect(shape: &egui::Shape, found: &mut Vec<(egui::Rect, bool)>) {
            match shape {
                egui::Shape::Rect(rect) => found.push((rect.rect, rect.brush.is_some())),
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
    /// The rectangle a text is painted in, however its lines are aligned.
    fn text_rect(output: &egui::FullOutput, value: &str) -> egui::Rect {
        fn find(shape: &egui::Shape, value: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == value => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, value)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|clipped| find(&clipped.shape, value))
            .unwrap_or_else(|| panic!("{value} is shown"))
    }
    /// The frame painted behind a button's label.
    fn button_rect(output: &egui::FullOutput, label: &str) -> egui::Rect {
        let text = text_rect(output, label);
        painted_rects(output)
            .into_iter()
            .map(|(rect, _)| rect)
            .filter(|rect| rect.expand(0.5).contains_rect(text) && rect.height() < 40.0)
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{label} is a button"))
    }
    /// The welcome screen's tiles, row by row.
    fn welcome_tiles(output: &egui::FullOutput) -> Vec<egui::Rect> {
        let size = crate::connector_catalog::Connector::TILE_SIZE;
        let mut tiles: Vec<_> = painted_rects(output)
            .into_iter()
            .map(|(rect, _)| rect)
            .filter(|rect| (rect.size() - size).length() < 0.6)
            .collect();
        tiles.sort_by(|a, b| {
            (a.top(), a.left())
                .partial_cmp(&(b.top(), b.left()))
                .unwrap()
        });
        tiles
    }
    fn all_types_label() -> String {
        format!(
            "All {} connection types…",
            crate::connector_catalog::Connector::ALL.len()
        )
    }

    #[test]
    fn welcome_screen_is_one_centred_block_with_two_rows_of_engines_at_every_size() {
        // The smallest window, the default one, full HD and a maximised 1440p window,
        // alone and beside the strip of open connections.
        for size in [
            [960.0, 640.0],
            [1280.0, 820.0],
            [1920.0, 1080.0],
            [2560.0, 1440.0],
        ] {
            for strip in [0.0, 68.0] {
                let ctx = egui::Context::default();
                let mut app = app();
                app.connections = true;
                for _ in 0..3 {
                    sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                }
                let output = sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                let window = egui::Rect::from_min_max(egui::pos2(strip, 0.0), size.into());
                let middle = window.center().x;
                let near = |a: f32, b: f32| (a - b).abs() < 1.0;
                let at = format!("{size:?} beside {strip}");

                // The mark, drawn from the vector asset, over the heading and its line.
                let marks: Vec<_> = painted_rects(&output)
                    .into_iter()
                    .filter(|(rect, textured)| *textured && near(rect.width(), WELCOME_MARK))
                    .map(|(rect, _)| rect)
                    .collect();
                assert_eq!(marks.len(), 1, "{at}: the app's mark is drawn once");
                let mark = marks[0];
                assert!(near(mark.height(), WELCOME_MARK), "{at}: {mark:?}");
                let heading = text_rect(&output, "Welcome to Rustable");
                let line = text_rect(
                    &output,
                    "Choose a database to create your first connection.",
                );

                // The heading is set as the screen's heading, larger than its line.
                let font_size = |value: &str| {
                    let galley = painted_galleys(&output)
                        .into_iter()
                        .find(|galley| galley.text() == value)
                        .unwrap();
                    galley.job.sections[0].format.font_id.size
                };
                assert_eq!(font_size("Welcome to Rustable"), WELCOME_HEADING, "{at}");
                assert_eq!(
                    font_size("Choose a database to create your first connection."),
                    WELCOME_LINE,
                    "{at}"
                );
                assert!(heading.height() > line.height() * 1.6, "{at}: {heading:?}");

                // Eight engines, four to a row, in the agreed order.
                let tiles = welcome_tiles(&output);
                assert_eq!(tiles.len(), 8, "{at}");
                for (row, labels) in WELCOME_ENGINES.chunks(4).enumerate() {
                    let row_tiles = &tiles[row * 4..row * 4 + 4];
                    for (index, (tile, (_, label))) in row_tiles.iter().zip(labels).enumerate() {
                        assert!(near(tile.top(), row_tiles[0].top()), "{at}: {label}");
                        if index > 0 {
                            let gap = tile.left() - row_tiles[index - 1].right();
                            assert!(near(gap, 10.0), "{at}: {label} is {gap} from its neighbour");
                        }
                        let name = painted_text(&output, label).unwrap();
                        assert!(tile.contains(name), "{at}: {label} names its own tile");
                    }
                    assert!(
                        near((row_tiles[0].left() + row_tiles[3].right()) * 0.5, middle),
                        "{at}: row {row} is centred: {row_tiles:?}"
                    );
                }
                assert!(near(tiles[4].top() - tiles[0].bottom(), 10.0), "{at}");
                assert_eq!(
                    WELCOME_ENGINES.map(|(_, label)| label),
                    [
                        "PostgreSQL",
                        "MySQL",
                        "MariaDB",
                        "SQLite",
                        "Redis",
                        "MongoDB",
                        "SQL Server",
                        "DuckDB"
                    ]
                );

                // One row of buttons under them, centred as a row.
                let all_types = button_rect(&output, &all_types_label());
                let import = button_rect(&output, "Import…");
                let settings = test_rect(&ctx, "connection-settings-button");
                for button in [all_types, import] {
                    assert!(
                        near(button.top(), settings.top())
                            && near(button.bottom(), settings.bottom()),
                        "{at}: {button:?} is beside {settings:?} and as tall"
                    );
                }
                assert!(near(settings.width(), settings.height()), "{at}");
                assert!(near(import.left() - all_types.right(), 8.0), "{at}");
                assert!(near(settings.left() - import.right(), 8.0), "{at}");
                assert!(
                    near((all_types.left() + settings.right()) * 0.5, middle),
                    "{at}: the buttons are centred: {all_types:?} to {settings:?}"
                );
                // What the stacked buttons offered is in this row or its Settings menu.
                for label in [
                    "More databases…",
                    "Import existing connections…",
                    "New group",
                    "Connect an AI agent…",
                    NEW_MENU,
                ] {
                    assert!(painted_text(&output, label).is_none(), "{at}: {label}");
                }

                // Top to bottom with room between, each part on the centre line.
                let parts = [mark, heading, line, tiles[0], tiles[4], all_types];
                for (part, next) in parts.iter().zip(&parts[1..]) {
                    assert!(
                        part.bottom() + 8.0 <= next.top(),
                        "{at}: {part:?} runs into {next:?}"
                    );
                }
                for part in [mark, heading, line] {
                    assert!(near(part.center().x, middle), "{at}: {part:?}");
                }
                // Nothing leaves the window.
                for part in parts.iter().chain(&tiles).chain(&[import, settings]) {
                    assert!(
                        window.shrink(8.0).contains_rect(*part),
                        "{at}: {part:?} is clipped by {window:?}"
                    );
                }

                // The block from the mark to the buttons sits at the optical centre:
                // its middle at the window's or a little above, never below.
                let block = test_rect(&ctx, "welcome-geometry");
                assert!(near(block.top(), mark.top()), "{at}: {block:?}");
                assert!(near(block.bottom(), settings.bottom()), "{at}: {block:?}");
                assert!(
                    near(block.top(), optical_top(window, block.height())),
                    "{at}: the block starts at {} of {window:?}",
                    block.top()
                );
                let above = window.center().y - block.center().y;
                assert!(
                    (0.0..=size[1] * 0.05).contains(&above),
                    "{at}: the block's middle is {above} above the window's"
                );
            }
        }
    }

    #[test]
    fn welcome_heading_and_its_line_have_the_mock_up_s_proportions_in_the_app_s_fonts() {
        let ctx = egui::Context::default();
        // The app's own faces: the widths below are theirs.
        crate::fonts::install(&ctx);
        let mut app = app();
        app.connections = true;
        let size = [1280.0, 820.0];
        for _ in 0..3 {
            sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
        }
        let output = sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
        let font = |value: &str| {
            let galley = painted_galleys(&output)
                .into_iter()
                .find(|galley| galley.text() == value)
                .unwrap();
            galley.job.sections[0].format.font_id.clone()
        };
        let heading = "Welcome to Rustable";
        let line = "Choose a database to create your first connection.";
        // The heading keeps the heading face and the line the body face.
        assert_eq!(
            font(heading),
            egui::FontId::new(
                WELCOME_HEADING,
                egui::FontFamily::Name("Inter-SemiBold".into())
            )
        );
        assert_eq!(font(line), egui::FontId::proportional(WELCOME_LINE));
        // In Welcome.png the heading is 283 px and its line 359 px wide over tile
        // rows of 620 px, under a mark of 76 px.
        let tiles = welcome_tiles(&output);
        let row = tiles[3].right() - tiles[0].left();
        let heading = text_rect(&output, heading);
        let line = text_rect(&output, line);
        for (text, mock) in [(heading, 283.0 / 620.0), (line, 359.0 / 620.0)] {
            let share = text.width() / row;
            assert!(
                (share - mock).abs() < 0.03,
                "{text:?} is {share} of the tile rows, {mock} in the mock-up"
            );
        }
        let mark = heading.width() / WELCOME_MARK;
        assert!(
            (mark - 283.0 / 76.0).abs() < 0.3,
            "the heading is {mark} marks wide"
        );
    }

    /// How the rectangle painted at `rect` is drawn: its fill, stroke and corners.
    fn painted_frame(
        output: &egui::FullOutput,
        rect: egui::Rect,
    ) -> Option<(Color32, egui::Stroke, egui::CornerRadius)> {
        fn find(
            shape: &egui::Shape,
            rect: egui::Rect,
        ) -> Option<(Color32, egui::Stroke, egui::CornerRadius)> {
            match shape {
                egui::Shape::Rect(shape)
                    if (shape.rect.min - rect.min).length() < 1.5
                        && (shape.rect.max - rect.max).length() < 1.5 =>
                {
                    Some((shape.fill, shape.stroke, shape.corner_radius))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find(shape, rect)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|clipped| find(&clipped.shape, rect))
    }

    #[test]
    fn welcome_settings_button_is_framed_as_the_buttons_beside_it() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let ctx = egui::Context::default();
            ctx.set_theme(theme);
            let mut app = app();
            app.connections = true;
            for _ in 0..3 {
                manager_frame(&ctx, &mut app, vec![]);
            }
            let output = manager_frame(&ctx, &mut app, vec![]);
            let near = |a: f32, b: f32| (a - b).abs() < 1.0;
            let settings = test_rect(&ctx, "connection-settings-button");
            let all_types = button_rect(&output, &all_types_label());
            let import = button_rect(&output, "Import…");

            // One row of three: the same height, frame and fill, in this theme's colours.
            let frame = painted_frame(&output, settings)
                .unwrap_or_else(|| panic!("{theme:?}: the Settings button has a frame"));
            let widgets = &ctx.style().visuals.widgets;
            assert_eq!(frame.0, widgets.inactive.weak_bg_fill, "{theme:?}");
            for button in [all_types, import] {
                assert!(
                    near(button.top(), settings.top()) && near(button.bottom(), settings.bottom()),
                    "{theme:?}: {button:?} beside {settings:?}"
                );
                assert_eq!(painted_frame(&output, button), Some(frame), "{theme:?}");
            }
            assert!(near(settings.width(), settings.height()), "{theme:?}");
            // The icon at its centre.
            let icon = painted_icon(&ctx, &output, "sliders-horizontal", 16)
                .unwrap_or_else(|| panic!("{theme:?}: the Settings icon is drawn"));
            assert!(
                near(icon.x, settings.center().x) && near(icon.y, settings.center().y),
                "{theme:?}: {icon:?} in {settings:?}"
            );

            // Under the pointer it answers as its neighbours do, and says what it is.
            let output =
                hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], settings.center(), 100.0);
            assert!(painted_text(&output, "Settings").is_some(), "{theme:?}");
            let hovered = painted_frame(&output, settings).unwrap();
            assert_eq!(hovered.0, widgets.hovered.weak_bg_fill, "{theme:?}");
            assert_eq!(hovered.1, widgets.hovered.bg_stroke, "{theme:?}");

            // And it still opens the menu it had.
            manager_click(
                &ctx,
                &mut app,
                settings.center(),
                egui::PointerButton::Primary,
            );
            let output = manager_frame(&ctx, &mut app, vec![]);
            assert!(egui::Popup::is_any_open(&ctx), "{theme:?}");
            for label in ["New group", "Settings…"] {
                assert!(painted_text(&output, label).is_some(), "{theme:?}: {label}");
            }
        }
    }

    #[test]
    fn welcome_screen_too_small_for_two_rows_takes_two_tiles_a_row_and_scrolls() {
        // Smaller than the app's window can be made; a browser canvas can be.
        let size = [520.0, 420.0];
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        for _ in 0..3 {
            sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
        }
        let output = sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
        let near = |a: f32, b: f32| (a - b).abs() < 1.0;

        // Four rows of two, each centred and inside the window's width.
        let tiles = welcome_tiles(&output);
        assert_eq!(tiles.len(), 8);
        for pair in tiles.chunks(2) {
            assert!(near(pair[0].top(), pair[1].top()), "{pair:?}");
            assert!(near(pair[1].left() - pair[0].right(), 10.0), "{pair:?}");
            assert!(near((pair[0].left() + pair[1].right()) * 0.5, 260.0));
            assert!(pair[0].left() >= 8.0 && pair[1].right() <= 512.0);
        }
        for (pair, next) in tiles.chunks(2).zip(tiles.chunks(2).skip(1)) {
            assert!(near(next[0].top() - pair[0].bottom(), 10.0));
        }
        // The block is taller than the window: it starts at the top, and the row of
        // buttons is below the bottom edge until the screen is scrolled.
        let block = test_rect(&ctx, "welcome-geometry");
        assert!(
            near(block.top(), 8.0) && block.bottom() > 420.0,
            "{block:?}"
        );
        let settings = test_rect(&ctx, "connection-settings-button");
        assert!(settings.top() > 420.0, "{settings:?}");

        let mut time = 0.0;
        for frame in 0..60 {
            time += 1.0 / 60.0;
            let events = if frame < 10 {
                vec![
                    egui::Event::PointerMoved(window.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -200.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            } else {
                vec![]
            };
            sized_frame(&ctx, &mut app, size, 0.0, time, events);
        }
        let output = sized_frame(&ctx, &mut app, size, 0.0, time, vec![]);
        // Scrolled to its end, the same block shows its last row and the buttons.
        let scrolled = test_rect(&ctx, "welcome-geometry");
        assert!(near(scrolled.height(), block.height()), "{scrolled:?}");
        assert!(near(scrolled.bottom(), 412.0), "{scrolled:?}");
        let settings = test_rect(&ctx, "connection-settings-button");
        assert!(window.shrink(8.0).contains_rect(settings), "{settings:?}");
        let all_types = button_rect(&output, &all_types_label());
        assert!(window.shrink(8.0).contains_rect(all_types), "{all_types:?}");
        assert!(near(
            (all_types.left() + settings.right()) * 0.5,
            window.center().x
        ));
    }

    #[test]
    fn welcome_mark_is_the_vector_asset_drawn_by_the_app_s_own_loader() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        // Twice the points it is drawn at, as on a display of that scale.
        let side = (WELCOME_MARK * 2.0) as usize;
        let Ok(egui::load::ImagePoll::Ready { image }) = ctx.try_load_image(
            "bytes://../assets/rustable-mark.svg",
            egui::load::SizeHint::Size {
                width: side as u32,
                height: side as u32,
                maintain_aspect_ratio: true,
            },
        ) else {
            panic!("the welcome screen registers the mark and it loads at once");
        };
        assert_eq!(image.size, [side, side]);
        // A rounded tile: clear at the corner, solid under its top edge.
        assert_eq!(image[(0, 0)].a(), 0);
        assert_eq!(image[(side / 2, side / 10)].a(), 255);
        // The letter's top bar keeps its copper through the gradient and the mask.
        let letter = image[(side * 42 / 128, side * 40 / 128)];
        assert!(
            letter.a() == 255
                && letter.r() > 180
                && letter.r() > letter.g()
                && letter.g() > letter.b(),
            "{letter:?}"
        );
    }

    #[test]
    fn welcome_tiles_and_buttons_do_what_the_stacked_buttons_did() {
        use crate::connector_catalog::Connector;
        // Each tile starts a connection of its own engine.
        for (connector, label) in WELCOME_ENGINES {
            let ctx = egui::Context::default();
            let mut app = app();
            app.connections = true;
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let tile = painted_text(&output, label).unwrap();
            manager_click(&ctx, &mut app, tile, egui::PointerButton::Primary);
            let draft = app
                .connection_manager
                .draft
                .as_ref()
                .unwrap_or_else(|| panic!("{label} opens a form"));
            assert_eq!(Connector::for_connection(&draft.connection), connector);
        }

        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        // The picker, under the number of connection types it offers.
        assert_eq!(all_types_label(), "All 25 connection types…");
        menu_click(&ctx, &mut app, &all_types_label());
        assert!(app.connection_manager.new_connection.take().is_some());
        // The picker's modal layer blocks the screen for one more frame.
        manager_frame(&ctx, &mut app, vec![]);

        // Import, with the sources it had.
        let output = menu_click(&ctx, &mut app, "Import…");
        for label in ["Rustable file…", "From TablePro…", "From TablePlus…"] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        menu_click(&ctx, &mut app, "Rustable file…");
        assert_eq!(transfer_request(&ctx), Some(TransferRequest::Import));
        assert!(!egui::Popup::is_any_open(&ctx));

        // New group and Settings, in the menu of the list footer's Settings button.
        let settings = test_rect(&ctx, "connection-settings-button").center();
        manager_click(&ctx, &mut app, settings, egui::PointerButton::Primary);
        let output = manager_frame(&ctx, &mut app, vec![]);
        for label in ["New group", "Settings…"] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        assert!(!app.settings_open);
        menu_click(&ctx, &mut app, "Settings…");
        assert!(app.settings_open);
        manager_click(&ctx, &mut app, settings, egui::PointerButton::Primary);
        menu_click(&ctx, &mut app, "New group");
        assert_eq!(app.prefs.saved_connections.groups.len(), 1);
    }

    #[test]
    fn nothing_selected_is_one_centred_block_beside_the_list_at_every_size() {
        // The smallest window, the default one, full HD and a maximised 1440p window,
        // alone and beside the strip of open connections.
        for size in [
            [960.0, 640.0],
            [1280.0, 820.0],
            [1920.0, 1080.0],
            [2560.0, 1440.0],
        ] {
            for strip in [0.0, 68.0] {
                let ctx = egui::Context::default();
                let mut app = app();
                let group = app
                    .prefs
                    .saved_connections
                    .add_group("Team".into())
                    .unwrap();
                saved_sqlite(&mut app, "Grouped row", Some(group));
                let loose = saved_sqlite(&mut app, "Loose row", None);
                app.connections = true;
                for _ in 0..3 {
                    sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                }
                let output = sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                assert!(app.connection_manager.draft.is_none());
                let near = |a: f32, b: f32| (a - b).abs() < 1.0;
                let at = format!("{size:?} beside {strip}");

                // The area to the right of the list, the whole height of the window.
                let list = test_rect(&ctx, "connection-list-geometry");
                assert!(near(list.left(), strip), "{at}: {list:?}");
                let area = egui::Rect::from_min_max(egui::pos2(list.right(), 0.0), size.into());
                let panel = test_rect(&ctx, "connection-manager-geometry");
                assert!(
                    near(panel.left(), area.left()) && near(panel.right(), area.right()),
                    "{at}: {panel:?}"
                );
                assert!(near(panel.top(), 0.0) && near(panel.bottom(), area.bottom()));

                // The heading, its line and the button, one under another on the
                // area's centre line, with nothing outside it.
                let heading = text_rect(&output, "Select a connection");
                let line = text_rect(
                    &output,
                    "Choose a connection on the left to view its settings.",
                );
                let button = button_rect(&output, "New connection");
                let parts = [heading, line, button];
                for part in parts {
                    assert!(
                        near(part.center().x, area.center().x),
                        "{at}: {part:?} is off the centre of {area:?}"
                    );
                    assert!(
                        area.shrink(8.0).contains_rect(part),
                        "{at}: {part:?} is clipped by {area:?}"
                    );
                }
                for (part, next) in parts.iter().zip(&parts[1..]) {
                    assert!(
                        part.bottom() + 8.0 <= next.top(),
                        "{at}: {part:?} runs into {next:?}"
                    );
                }

                // The block sits at the optical centre: its middle at the area's or a
                // little above, never below.
                let block = test_rect(&ctx, "connection-empty-geometry");
                assert!(near(block.top(), heading.top()), "{at}: {block:?}");
                assert!(near(block.bottom(), button.bottom()), "{at}: {block:?}");
                assert!(
                    near(block.top(), optical_top(area, block.height())),
                    "{at}: the block starts at {} of {area:?}",
                    block.top()
                );
                let above = area.center().y - block.center().y;
                assert!(
                    (0.0..=size[1] * 0.05).contains(&above),
                    "{at}: the block's middle is {above} above the area's"
                );

                // The list keeps its rows and its footer beside it.
                for label in ["Grouped row", "Loose row", NEW_MENU] {
                    let text = painted_text(&output, label).unwrap_or_else(|| panic!("{label}"));
                    assert!(text.x < list.right(), "{at}: {label}");
                }

                // New connection still opens the picker.
                for pressed in [true, false] {
                    sized_frame(
                        &ctx,
                        &mut app,
                        size,
                        strip,
                        0.0,
                        vec![
                            egui::Event::PointerMoved(button.center()),
                            egui::Event::PointerButton {
                                pos: button.center(),
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
                assert!(
                    app.connection_manager.new_connection.take().is_some(),
                    "{at}: New connection opens the picker"
                );

                // A selected connection's form is not centred with it: it stays at the top.
                app.connection_action(Action::Select(loose)).unwrap();
                for _ in 0..3 {
                    sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                }
                let output = sized_frame(&ctx, &mut app, size, strip, 0.0, vec![]);
                assert!(painted_text(&output, "Select a connection").is_none());
                let (_, inner) = form_geometry(&ctx);
                assert!(near(inner.top(), 20.0), "{at}: {inner:?}");
                assert!(near(inner.center().x, area.center().x), "{at}: {inner:?}");
                let title = painted_text(&output, "SQLite Connection").unwrap();
                assert!(title.y < 60.0, "{at}: {title:?}");
            }
        }
    }

    #[test]
    fn long_names_stay_inside_the_list_column_and_are_given_whole_on_hover() {
        for dark in [false, true] {
            let ctx = egui::Context::default();
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut app = app();
            let long_group = "Group with a long name ".repeat(8).trim().to_owned();
            let long_name = "Connection with a long name ".repeat(8).trim().to_owned();
            let group = app
                .prefs
                .saved_connections
                .add_group(long_group.clone())
                .unwrap();
            saved_sqlite(&mut app, &long_name, Some(group));
            saved_sqlite(&mut app, "Short", None);
            app.connections = true;
            let mut time = 0.0;
            for size in [[1400.0, 900.0], [760.0, 600.0]] {
                for _ in 0..3 {
                    sized_frame(&ctx, &mut app, size, 0.0, time, vec![]);
                }
                let output = sized_frame(&ctx, &mut app, size, 0.0, time, vec![]);
                let list = test_rect(&ctx, "connection-list-geometry");
                assert!(
                    (list.width() - connection_list_width(size[0])).abs() < 0.6,
                    "long names widened the column: {list:?}"
                );
                // A group's name keeps to one line, so every heading is as tall.
                let heading = painted_galleys(&output)
                    .into_iter()
                    .find(|galley| galley.text() == long_group)
                    .expect("group heading");
                assert!(heading.elided && heading.rows.len() == 1);
                assert!(heading.size().x < list.width());
                let count = painted_text(&output, "1").expect("member count");
                assert!(count.x < list.right() && count.x > list.right() - 40.0);

                // The row cuts the name short; hovering gives all of it, then the address.
                let row = painted_text(&output, &long_name).expect("row");
                let whole = format!("{long_name}\n/fixtures/{long_name}.sqlite");
                assert!(painted_text(&output, &whole).is_none());
                let output = hover_until_tooltip(
                    &ctx,
                    &mut app,
                    size,
                    egui::pos2(list.left() + 80.0, row.y),
                    time + 1.0,
                );
                assert!(
                    painted_text(&output, &whole).is_some(),
                    "hover names the connection in full"
                );
                // A name that fits needs no repeating.
                let short = painted_text(&output, "Short").unwrap();
                let output = hover_until_tooltip(&ctx, &mut app, size, short, time + 10.0);
                assert!(
                    painted_galleys(&output)
                        .iter()
                        .filter(|galley| galley.text() == "/fixtures/Short.sqlite")
                        .count()
                        >= 2,
                    "the address is the hover text"
                );
                assert!(painted_text(&output, "Short\n/fixtures/Short.sqlite").is_none());
                time += 20.0;
            }
        }
    }

    #[test]
    fn a_connection_with_no_environment_has_no_tag_and_its_name_has_the_line() {
        let ctx = egui::Context::default();
        let mut app = app();
        let names = [
            "Bare",
            "A bare connection whose name is far too long for one line of the list",
        ];
        for name in names {
            let mut profile = Profile::draft(
                name.into(),
                ConnectionKind::SQLite {
                    path: PathBuf::from(format!("/fixtures/{name}.sqlite")),
                },
            );
            profile.environment = "  ".into();
            app.prefs.saved_connections.add_profile(profile).unwrap();
        }
        app.connections = true;
        // Painted text with its galley, and the small filled boxes a tag is drawn on.
        type Texts = Vec<(egui::Rect, std::sync::Arc<egui::Galley>)>;
        fn collect(shape: &egui::Shape, texts: &mut Texts, chips: &mut Vec<egui::Rect>) {
            match shape {
                egui::Shape::Text(text) => texts.push((
                    egui::Rect::from_min_size(text.pos, text.galley.size()),
                    text.galley.clone(),
                )),
                egui::Shape::Rect(rect) if rect.fill.a() > 0 && rect.rect.height() < 20.0 => {
                    chips.push(rect.rect)
                }
                egui::Shape::Vec(shapes) => {
                    shapes.iter().for_each(|shape| collect(shape, texts, chips))
                }
                _ => {}
            }
        }
        for _ in 0..3 {
            sized_frame(&ctx, &mut app, [1400.0, 900.0], 0.0, 0.0, vec![]);
        }
        let output = sized_frame(&ctx, &mut app, [1400.0, 900.0], 0.0, 0.0, vec![]);
        let (mut texts, mut chips) = (Vec::new(), Vec::new());
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts, &mut chips);
        }
        let find = |value: &str| {
            texts
                .iter()
                .find(|(_, galley)| galley.text() == value)
                .unwrap_or_else(|| panic!("{value} is painted"))
                .clone()
        };
        for name in names {
            let (title, galley) = find(name);
            let chip = chips.iter().find(|chip| {
                title.y_range().contains(chip.center().y) && chip.left() > title.left()
            });
            assert_eq!(chip, None, "{name} has an empty tag");
            // The name is cut where the address is, not short of a tag that is not there.
            let (_, address) = find(&format!("/fixtures/{name}.sqlite"));
            assert_eq!(galley.job.wrap.max_width, address.job.wrap.max_width);
        }
    }

    #[test]
    fn a_long_name_is_cut_short_to_keep_the_environment_tag_in_the_row() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Quarry".into())
            .unwrap();
        // Names of growing length: some fit the row with their tag, some only
        // without it, and the last not at all.
        let names = [
            "Quarry production ledger",
            "Quarry production ledger two",
            "Quarry production ledger three",
            "Quarry production ledger number four",
            "Quarry production ledger, the reporting replica of the second region",
        ];
        for name in names {
            let mut profile = Profile::draft(
                name.into(),
                ConnectionKind::SQLite {
                    path: PathBuf::from(format!("/fixtures/{name}.sqlite")),
                },
            );
            profile.group = Some(group);
            profile.environment = "Production".into();
            app.prefs.saved_connections.add_profile(profile).unwrap();
        }
        saved_sqlite(&mut app, "Short", None);
        app.connections = true;
        type Painted = Vec<(egui::Rect, std::sync::Arc<egui::Galley>)>;
        fn texts(output: &egui::FullOutput) -> Painted {
            fn collect(shape: &egui::Shape, found: &mut Painted) {
                match shape {
                    egui::Shape::Text(text) => found.push((
                        egui::Rect::from_min_size(text.pos, text.galley.size()),
                        text.galley.clone(),
                    )),
                    egui::Shape::Vec(shapes) => {
                        shapes.iter().for_each(|shape| collect(shape, found))
                    }
                    _ => {}
                }
            }
            let mut found = Vec::new();
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut found);
            }
            found
        }
        let find = |texts: &Painted, value: &str| {
            texts
                .iter()
                .find(|(_, galley)| galley.text() == value)
                .unwrap_or_else(|| panic!("{value} is painted"))
                .clone()
        };
        let mut time = 0.0;
        // Whether a name that had the row's width to itself was cut for its tag.
        let mut gave_way = false;
        for size in [[1400.0, 900.0], [760.0, 600.0]] {
            for _ in 0..3 {
                sized_frame(&ctx, &mut app, size, 0.0, time, vec![]);
            }
            let output = sized_frame(&ctx, &mut app, size, 0.0, time, vec![]);
            let list = test_rect(&ctx, "connection-list-geometry");
            let texts = texts(&output);
            let tags: Vec<_> = texts
                .iter()
                .filter(|(_, galley)| galley.text() == "production")
                .collect();
            assert_eq!(tags.len(), names.len(), "every row keeps its tag");
            let (count, _) = find(&texts, &names.len().to_string());
            for name in names {
                let (title, galley) = find(&texts, name);
                assert_eq!(galley.rows.len(), 1);
                // The tag follows the name on its line and ends inside the list.
                let (tag, _) = tags
                    .iter()
                    .find(|(tag, _)| title.y_range().contains(tag.center().y))
                    .expect("tag on the name's line");
                assert!(title.right() < tag.left(), "{title:?} runs into {tag:?}");
                assert!(tag.right() < list.right(), "{tag:?} leaves {list:?}");
                // What the row has for text is the width its address is cut to.
                let (_, address) = find(&texts, &format!("/fixtures/{name}.sqlite"));
                let whole = ctx.fonts_mut(|fonts| {
                    let format = &galley.job.sections[0].format;
                    fonts.layout_no_wrap(name.to_owned(), format.font_id.clone(), format.color)
                });
                assert_eq!(
                    galley.elided,
                    whole.size().x + tag.width() + 16.0 > address.job.wrap.max_width,
                    "{name} at {size:?}"
                );
                // The tag's box, 4 points around its text, ends no further right
                // than the address line may, and its text no further than the
                // count on the group's heading. A name cut short leaves the tag
                // there, less only what one more letter would have taken.
                let inset = title.left() + address.job.wrap.max_width;
                let spare = inset - (tag.right() + 4.0);
                assert!(spare > -0.01, "{name} at {size:?}: {spare} past the inset");
                assert!(tag.right() < count.right() + 0.01, "{tag:?} {count:?}");
                assert!(
                    !galley.elided || spare < 16.0,
                    "{name} at {size:?}: {spare}"
                );
                gave_way |= galley.elided && whole.size().x <= address.job.wrap.max_width;
                // A name cut short is given whole on hover, above the address.
                let hover = format!("{name}\n/fixtures/{name}.sqlite");
                let output = hover_until_tooltip(
                    &ctx,
                    &mut app,
                    size,
                    egui::pos2(list.left() + 80.0, title.center().y),
                    time + 1.0,
                );
                assert_eq!(painted_text(&output, &hover).is_some(), galley.elided);
                time += 10.0;
            }
            let (_, longest) = find(&texts, names[4]);
            assert!(longest.elided);
            // A name that fits is drawn whole, with its tag where it was.
            let (short, galley) = find(&texts, "Short");
            assert!(!galley.elided);
            let (tag, _) = find(&texts, "local");
            assert!((tag.left() - short.right() - 12.0).abs() < 0.01);
            time += 20.0;
        }
        assert!(
            gave_way,
            "no name was cut short only to make room for its tag"
        );
    }

    #[test]
    fn rows_scrolled_out_of_view_are_not_laid_out_and_keep_their_place() {
        let ctx = egui::Context::default();
        let mut app = app();
        for index in 0..300 {
            saved_sqlite(&mut app, &format!("Row fixture {index:03}"), None);
        }
        app.connections = true;
        let rows = |output: &egui::FullOutput| {
            painted_galleys(output)
                .iter()
                .filter(|galley| galley.text().starts_with("Row fixture"))
                .count()
        };
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        let painted = rows(&output);
        assert!(
            (8..=20).contains(&painted),
            "only the rows on screen are laid out, not all 300: {painted}"
        );
        assert!(painted_text(&output, "Row fixture 000").is_some());
        assert!(painted_text(&output, "Row fixture 299").is_none());

        // The rows not drawn still take their space: the list scrolls to its end.
        let pointer = egui::pos2(100.0, 400.0);
        let mut output = manager_frame(&ctx, &mut app, vec![]);
        for _ in 0..80 {
            output = manager_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(pointer),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -4000.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(painted_text(&output, "Row fixture 299").is_some());
        assert!(painted_text(&output, "Row fixture 000").is_none());
        assert!((8..=20).contains(&rows(&output)));
        // A row out of view can still be selected, and is scrolled to.
        let first = app.prefs.saved_connections.profiles[0].id;
        app.connection_action(Action::Select(first)).unwrap();
        app.connection_manager.scroll_to_profile = Some(first);
        for _ in 0..30 {
            output = manager_frame(&ctx, &mut app, vec![]);
        }
        assert!(painted_text(&output, "Row fixture 000").is_some());
    }

    #[test]
    fn manager_orders_its_list_when_something_changes_not_on_every_frame() {
        let ctx = egui::Context::default();
        let mut app = app();
        let beta = app
            .prefs
            .saved_connections
            .add_group("Beta".into())
            .unwrap();
        let alpha = app
            .prefs
            .saved_connections
            .add_group("Alpha".into())
            .unwrap();
        let memory = |app: &mut Rustable, name: &str, group| {
            let mut profile = Profile::draft(
                name.into(),
                ConnectionKind::SQLite {
                    path: PathBuf::from(":memory:"),
                },
            );
            profile.group = group;
            app.prefs.saved_connections.add_profile(profile).unwrap()
        };
        let zed = memory(&mut app, "Zed", Some(beta));
        let amy = memory(&mut app, "Amy", Some(beta));
        let solo = memory(&mut app, "Solo", None);
        app.connections = true;
        // How often the order and the search were worked out over four frames. Each
        // frame also checks the kept order against a fresh one, inside `ListView`.
        let frames = |app: &mut Rustable| {
            let before = app.connection_manager.list_view.computed;
            for _ in 0..3 {
                manager_frame(&ctx, app, vec![]);
            }
            let output = manager_frame(&ctx, app, vec![]);
            let after = app.connection_manager.list_view.computed;
            ((after.0 - before.0, after.1 - before.1), output)
        };
        let y = |output: &egui::FullOutput, label: &str| {
            painted_text(output, label)
                .unwrap_or_else(|| panic!("{label} is listed"))
                .y
        };
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(y(&output, "Solo") < y(&output, "Zed") && y(&output, "Zed") < y(&output, "Amy"));
        assert_eq!(frames(&mut app).0, (0, 0), "nothing changed");

        // Added, then renamed, through the form.
        app.connection_action(Action::New(false)).unwrap();
        let draft = app.connection_manager.draft.as_mut().unwrap();
        draft.name = "Bob".into();
        draft.connection = ConnectionKind::SQLite {
            path: PathBuf::from(":memory:"),
        };
        app.connection_action(Action::Save(false)).unwrap();
        let bob = app.connection_manager.draft.as_ref().unwrap().id;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(y(&output, "Solo") < y(&output, "Bob") && y(&output, "Bob") < y(&output, "Beta"));
        assert_eq!(frames(&mut app).0, (0, 0));
        app.connection_manager.draft.as_mut().unwrap().name = "Aaron".into();
        assert_eq!(
            frames(&mut app).0,
            (0, 0),
            "an unsaved name is not in the list"
        );
        app.connection_action(Action::Save(false)).unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(painted_text(&output, "Bob").is_none());

        // An option that orders the list, set as the menu sets it, and one that does not.
        app.prefs.connection_list.sort = ListSort::Name;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 0));
        assert!(y(&output, "Alpha") < y(&output, "Beta") && y(&output, "Amy") < y(&output, "Zed"));
        app.prefs.connection_list.groups_first = true;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 0));
        assert!(y(&output, "Beta") < y(&output, "Solo"));
        app.prefs.connection_list.show_address = false;
        assert_eq!(frames(&mut app).0, (0, 0));

        // Moved to a group, and moved within the saved order.
        app.connection_action(Action::Move(bob, Some(alpha), usize::MAX))
            .unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(
            y(&output, "Alpha") < y(&output, "Aaron") && y(&output, "Aaron") < y(&output, "Beta")
        );
        app.prefs.connection_list.sort = ListSort::Custom;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 0));
        assert!(y(&output, "Beta") < y(&output, "Alpha") && y(&output, "Zed") < y(&output, "Amy"));
        app.connection_action(Action::Move(amy, Some(beta), 0))
            .unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(y(&output, "Amy") < y(&output, "Zed"));
        app.connection_action(Action::MoveGroup(alpha, 0)).unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(y(&output, "Alpha") < y(&output, "Beta"));

        // Groups renamed, added and deleted.
        app.connection_action(Action::RenameGroup(alpha, "Omega".into()))
            .unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(
            painted_text(&output, "Alpha").is_none() && painted_text(&output, "Omega").is_some()
        );
        app.connection_action(Action::AddGroup).unwrap();
        app.connection_manager.rename_group = None;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(painted_text(&output, "New group").is_some());
        let added = app.prefs.saved_connections.groups.last().unwrap().id;
        app.connection_action(Action::DeleteGroup(added)).unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(painted_text(&output, "New group").is_none());

        // Duplicated and removed.
        app.connection_action(Action::Duplicate(solo)).unwrap();
        let copy = app.connection_manager.draft.as_ref().unwrap().id;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(y(&output, "Solo") < y(&output, "Solo copy"));
        app.connection_action(Action::Delete(copy)).unwrap();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(painted_text(&output, "Solo copy").is_none());

        // Opened: Recently used puts it first in its group.
        app.prefs.connection_list.sort = ListSort::Recent;
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 0));
        assert!(y(&output, "Amy") < y(&output, "Zed"));
        app.connection_action(Action::SelectAndOpen(zed)).unwrap();
        assert_eq!(app.take_window_requests().len(), 1);
        let (computed, output) = frames(&mut app);
        assert_eq!(computed.0, 1);
        assert!(y(&output, "Zed") < y(&output, "Amy"));
        assert_eq!(frames(&mut app).0, (0, 0));

        // Searching looks through the list once for each new text.
        app.connection_manager.search = "zed".into();
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (0, 1));
        assert!(painted_text(&output, "Amy").is_none() && painted_text(&output, "Zed").is_some());
        app.connection_manager.search.clear();
        assert_eq!(frames(&mut app).0, (0, 1));

        // Imported.
        let file = crate::connection_profiles::ImportFile::parse(
            &serde_json::json!({
                "format": crate::connection_profiles::EXPORT_FORMAT,
                "version": crate::connection_profiles::EXPORT_VERSION,
                "profiles": [Profile::draft(
                    "Imported row".into(),
                    ConnectionKind::SQLite { path: PathBuf::from(":memory:") },
                )],
            })
            .to_string(),
        )
        .unwrap();
        app.finish_connection_transfer(Ok(Some(Transfer::Import(file))));
        let (computed, output) = frames(&mut app);
        assert_eq!(computed, (1, 1));
        assert!(painted_text(&output, "Imported row").is_some());
        assert_eq!(frames(&mut app).0, (0, 0));
    }

    #[test]
    fn transfer_notices_show_a_pending_state_then_the_outcome_and_can_be_dismissed() {
        let ctx = egui::Context::default();
        let mut app = app();
        saved_sqlite(&mut app, "Loose row", None);
        app.connections = true;
        manager_frame(&ctx, &mut app, vec![]);
        manager_frame(&ctx, &mut app, vec![]);

        // A file dialog is open: say so, and say why the other entries are off.
        let (tx, rx) = std::sync::mpsc::channel();
        app.connection_manager.import_notice = Some("An earlier notice".into());
        app.connection_manager.transfer = Some(rx);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let list = test_rect(&ctx, "connection-list-geometry");
        let waiting = painted_text(&output, "Waiting for the file dialog…").expect("pending state");
        assert!(waiting.x > list.right(), "above the form, not in the list");
        assert!(painted_text(&output, "An earlier notice").is_none());
        let output = menu_click(&ctx, &mut app, NEW_MENU);
        let export = painted_text(&output, "Export…").expect("still listed");
        let output = hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], export, 5.0);
        assert!(
            painted_text(&output, TRANSFER_BUSY).is_some(),
            "the switched-off entry says why"
        );
        manager_click(&ctx, &mut app, export, egui::PointerButton::Primary);
        assert!(
            transfer_request(&ctx).is_none(),
            "one file dialog at a time"
        );
        close_popups(&ctx, &mut app);

        // The worker finishes: the outcome takes the pending line's place.
        tx.send(Ok(Some(Transfer::Exported(1)))).unwrap();
        let exported = "Exported 1 connection. Passwords are not included.";
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(app.connection_manager.transfer.is_none());
        assert!(painted_text(&output, "Waiting for the file dialog…").is_none());
        let notice = painted_text(&output, exported).expect("outcome");
        assert!(notice.x > list.right());
        // Nothing keeps the manager repainting once the notice is up.
        for _ in 0..4 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                > std::time::Duration::from_secs(60),
            "the notice settles at idle"
        );
        assert!(
            painted_text(&output, exported).is_some(),
            "it stays until dismissed"
        );

        let dismiss = painted_icon(&ctx, &output, "x", 14).expect("dismiss button");
        assert!((dismiss.y - notice.y).abs() < 6.0 && dismiss.x > notice.x);
        let mut clicked = Vec::new();
        for pressed in [true, false] {
            let output = manager_frame(
                &ctx,
                &mut app,
                vec![
                    egui::Event::PointerMoved(dismiss),
                    egui::Event::PointerButton {
                        pos: dismiss,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            clicked.extend(clicked_labels(&output));
        }
        assert_eq!(clicked, ["Dismiss notice"]);
        assert!(app.connection_manager.import_notice.is_none());
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, exported).is_none());

        // A failure is shown with what went wrong, and leaves no stale success behind.
        app.finish_connection_transfer(Err("Cannot read /nowhere/connections.json: gone".into()));
        // The toast sizes itself on its first frame and shows on the next.
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Unable to complete action").is_some());
        assert!(painted_text(&output, "Cannot read /nowhere/connections.json: gone").is_some());
        assert!(app.connection_manager.import_notice.is_none());
    }

    #[test]
    fn import_notice_names_the_connections_that_need_a_file_chosen_again() {
        let names = |count: usize| (1..=count).map(|n| format!("C{n}")).collect::<Vec<_>>();
        let tail = "an SSH key, certificate or JDBC file chosen again, because file paths are not imported:";
        assert_eq!(cleared_paths_notice(&[]), "");
        assert_eq!(
            cleared_paths_notice(&names(1)),
            format!(" 1 connection needs {tail} C1.")
        );
        assert_eq!(
            cleared_paths_notice(&names(2)),
            format!(" 2 connections need {tail} C1 and C2.")
        );
        assert_eq!(
            cleared_paths_notice(&names(3)),
            format!(" 3 connections need {tail} C1, C2 and C3.")
        );
        assert_eq!(
            cleared_paths_notice(&names(40)),
            format!(" 40 connections need {tail} C1, C2, C3 and 37 more.")
        );
    }

    /// What assistive technology is told was clicked in this frame.
    fn clicked_labels(output: &egui::FullOutput) -> Vec<String> {
        output
            .platform_output
            .events
            .iter()
            .filter_map(|event| match event {
                egui::output::OutputEvent::Clicked(info) => info.label.clone(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn list_buttons_are_named_and_rows_show_hover_while_they_can_be_dragged() {
        let ctx = egui::Context::default();
        let mut app = app();
        let group = app
            .prefs
            .saved_connections
            .add_group("Hover group".into())
            .unwrap();
        saved_sqlite(&mut app, "Member", Some(group));
        saved_sqlite(&mut app, "Loose row", None);
        app.connections = true;
        for _ in 0..3 {
            manager_frame(&ctx, &mut app, vec![]);
        }
        let output = manager_frame(&ctx, &mut app, vec![]);

        // Each icon-only button is announced once, by what it does.
        let new = painted_text(&output, NEW_MENU).unwrap();
        for (start, button, label) in [
            (
                100.0,
                test_rect(&ctx, "connection-list-options-button").center(),
                "List options",
            ),
            (
                110.0,
                test_rect(&ctx, "connection-settings-button").center(),
                "Settings",
            ),
            (120.0, new, NEW_MENU),
        ] {
            let mut clicked = Vec::new();
            for pressed in [true, false] {
                let output = manager_frame(
                    &ctx,
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(button),
                        egui::Event::PointerButton {
                            pos: button,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
                clicked.extend(clicked_labels(&output));
            }
            assert_eq!(clicked, [label]);
            assert!(egui::Popup::is_any_open(&ctx), "{label} opens its menu");
            close_popups(&ctx, &mut app);
            let output = hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], button, start);
            if label != NEW_MENU {
                assert!(painted_text(&output, label).is_some(), "{label} hover text");
            }
        }

        // Hover is painted behind a row in Custom order, where rows can be dragged,
        // and in a sorted view, where they cannot.
        for sort in [ListSort::Custom, ListSort::Name] {
            app.prefs.connection_list.sort = sort;
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            let row = painted_text(&output, "Loose row").unwrap();
            let fill = ctx.style().visuals.widgets.hovered.weak_bg_fill;
            let highlighted = |output: &egui::FullOutput| {
                output.shapes.iter().any(|clipped| {
                    matches!(&clipped.shape, egui::Shape::Rect(shape)
                        if shape.fill == fill && shape.rect.contains(row) && shape.rect.height() < 60.0)
                })
            };
            assert!(!highlighted(&output));
            for _ in 0..2 {
                manager_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(row)]);
            }
            let output = manager_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(row)]);
            assert!(highlighted(&output), "{sort:?}: the row under the pointer");
            manager_frame(
                &ctx,
                &mut app,
                vec![egui::Event::PointerMoved(egui::pos2(900.0, 700.0))],
            );
        }

        // The chevron that takes the folder's place says what a click on it does.
        app.prefs.connection_list.sort = ListSort::Custom;
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let folder = painted_icon(&ctx, &output, "folder", 20).expect("folder icon");
        let output = hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], folder, 200.0);
        assert!(painted_text(&output, "Collapse group").is_some());
        manager_click(&ctx, &mut app, folder, egui::PointerButton::Primary);
        assert!(
            app.connection_manager
                .collapsed_groups
                .contains(&Some(group))
        );
        let output = hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], folder, 300.0);
        assert!(painted_text(&output, "Expand group").is_some());
        // Over the name there is nothing to explain.
        let heading = painted_text(&output, "Hover group").unwrap();
        let output = hover_until_tooltip(&ctx, &mut app, [1400.0, 900.0], heading, 400.0);
        assert!(painted_text(&output, "Expand group").is_none());
    }

    #[test]
    fn large_windows_keep_the_list_at_the_edge_and_the_form_centred_beside_it() {
        // The owner's sizes: the mock-up's, full HD and a maximised 1440p window.
        for size in [[1360.0, 840.0], [1920.0, 1080.0], [2560.0, 1440.0]] {
            let [width, height] = size;
            let ctx = egui::Context::default();
            let mut app = app();
            let group = app
                .prefs
                .saved_connections
                .add_group("Team".into())
                .unwrap();
            saved_sqlite(&mut app, "Grouped row", Some(group));
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = "Layout profile".into();
            app.connection_action(Action::Save(false)).unwrap();
            app.connections = true;
            for _ in 0..3 {
                sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
            }
            let output = sized_frame(&ctx, &mut app, size, 0.0, 0.0, vec![]);
            let near = |a: f32, b: f32| (a - b).abs() < 0.6;

            // The list: anchored to the left edge, the whole height of the window.
            let list = test_rect(&ctx, "connection-list-geometry");
            assert!(
                near(list.left(), 0.0) && near(list.top(), 0.0),
                "{size:?}: {list:?}"
            );
            assert!(near(list.width(), 320.0), "{size:?}: {list:?}");
            assert!(near(list.bottom(), height), "{size:?}: {list:?}");
            // Its right border is one line from the top of the window to the bottom.
            assert!(
                output.shapes.iter().any(|clipped| matches!(&clipped.shape,
                    egui::Shape::LineSegment { points, .. }
                        if near(points[0].x, 320.0) && near(points[1].x, 320.0)
                            && points[0].y.min(points[1].y) < 1.0
                            && points[0].y.max(points[1].y) > height - 1.0)),
                "{size:?}: the column's border runs the full height"
            );
            // Search and options at its top, New and Settings at the window's bottom.
            let options = test_rect(&ctx, "connection-list-options-button");
            assert!(near(options.top(), 12.0) && near(options.right(), 308.0));
            let settings = test_rect(&ctx, "connection-settings-button");
            assert!(
                settings.bottom() <= height - 12.0 && settings.bottom() > height - 18.0,
                "{size:?}: the footer is pinned to the bottom: {settings:?}"
            );
            assert!(near(settings.right(), 308.0));
            let new = painted_text(&output, NEW_MENU).expect("New button");
            assert!(near(new.y, settings.center().y) && new.x > 12.0 && new.x < 100.0);
            // The rows start under the search field, not somewhere down the window.
            let first = painted_text(&output, "Layout profile").unwrap();
            assert!(
                first.x < 320.0 && first.y > 40.0 && first.y < 90.0,
                "{size:?}: {first:?}"
            );

            // The form: centred in what is left, no wider than before, top-aligned.
            let panel = test_rect(&ctx, "connection-manager-geometry");
            assert!(near(panel.left(), 320.0) && near(panel.right(), width));
            assert!(near(panel.top(), 0.0) && near(panel.bottom(), height));
            let (content, inner) = form_geometry(&ctx);
            assert!(near(inner.width(), FORM_MAX_WIDTH), "{size:?}: {inner:?}");
            assert!(
                near(inner.center().x, (320.0 + width) * 0.5),
                "{size:?}: the form is centred beside the list: {inner:?}"
            );
            assert!(near(inner.top(), 20.0), "{size:?}: {inner:?}");
            assert!(content.x <= inner.width() + 1.0);
            // Its actions follow its fields instead of dropping to the window's bottom.
            let heading = painted_text(&output, "PostgreSQL Connection").unwrap();
            assert!(heading.y < 60.0 && heading.x > inner.left() && heading.x < inner.right());
            for label in ["Delete", "Save", "Connect"] {
                let action = painted_text(&output, label).unwrap();
                assert!(
                    action.x > inner.left() && action.x < inner.right() && action.y < 640.0,
                    "{size:?}: {label} at {action:?}"
                );
            }
        }
    }

    #[test]
    fn untouched_new_draft_gives_way_to_a_saved_connection_and_typed_input_does_not() {
        use crate::credential_store::MemoryBackend;
        let ctx = egui::Context::default();
        let mut app = app();
        app.connection_manager.credentials = Some(CredentialWorker::with_backend(
            std::sync::Arc::new(MemoryBackend::default()),
        ));
        // Two saved connections, the first with a password in the credential store.
        let mut ids = Vec::new();
        for (name, password) in [("Saved first", "STORED_SECRET"), ("Saved second", "")] {
            app.connection_action(Action::New(true)).unwrap();
            app.connection_manager.draft.as_mut().unwrap().name = name.into();
            app.connection_manager.password = password.into();
            app.connection_action(Action::Save(false)).unwrap();
            settle_credentials(&mut app);
            ids.push(app.connection_manager.draft.as_ref().unwrap().id);
        }
        let [first, second] = [ids[0], ids[1]];
        app.connection_action(Action::Discard).unwrap();
        app.connections = true;
        let new_draft = |app: &mut Rustable, ctx: &egui::Context| {
            app.connection_action(Action::New(true)).unwrap();
            // Drawing the form must not count as typing in it.
            for _ in 0..3 {
                manager_frame(ctx, app, vec![]);
            }
            assert!(app.connection_manager.dirty(&app.prefs.saved_connections));
        };
        let saved = serde_json::to_string(&app.prefs.saved_connections).unwrap();

        // From the strip or the switcher: the untouched draft is dropped, and the
        // saved password is read as it always was.
        new_draft(&mut app, &ctx);
        assert!(app.connection_manager.untouched_new_draft());
        assert_eq!(app.select_saved_connection(first), Ok(()));
        assert_eq!(app.connection_manager.error, None);
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, first);
        assert!(app.connection_manager.loading_password());
        // The shell asks again until the password has come back from the store.
        let start = Instant::now();
        while app.open_selected_connection(first) == Ok(false) {
            assert!(start.elapsed() < std::time::Duration::from_secs(3));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(app.connection_manager.error, None);
        assert_eq!(app.connection_manager.password, "STORED_SECRET");
        let request = app.take_window_requests().pop().expect("opened");
        assert_eq!(request.identity.unwrap().id, first);
        settle_credentials(&mut app);
        assert_eq!(
            serde_json::to_string(&app.prefs.saved_connections).unwrap(),
            saved,
            "the dropped draft was never saved"
        );

        // In the manager itself: a click on a saved row, and Edit connection….
        new_draft(&mut app, &ctx);
        app.connection_action(Action::Select(second)).unwrap();
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        new_draft(&mut app, &ctx);
        let output = manager_frame(&ctx, &mut app, vec![]);
        let row = painted_text(&output, "Saved first").unwrap();
        manager_click(&ctx, &mut app, row, egui::PointerButton::Primary);
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, first);
        assert_eq!(app.connection_manager.error, None);
        settle_credentials(&mut app);
        assert_eq!(app.connection_manager.password, "STORED_SECRET");
        new_draft(&mut app, &ctx);
        app.connection_manager
            .reveal_profile(second, &app.prefs.saved_connections);
        assert_eq!(app.connection_manager.draft.as_ref().unwrap().id, second);
        assert_eq!(app.connection_manager.error, None);
        // Another new connection is still asked about, as before.
        new_draft(&mut app, &ctx);
        assert!(app.connection_action(Action::New(false)).is_err());
        app.connection_action(Action::Discard).unwrap();

        // A new draft with anything typed in it blocks, and is kept.
        type Edit = fn(&mut Rustable);
        let edits: [(&str, Edit); 4] = [
            ("a name", |app| {
                app.connection_manager.draft.as_mut().unwrap().name = "Half typed".into()
            }),
            ("a host", |app| {
                if let ConnectionKind::Postgres(config) =
                    &mut app.connection_manager.draft.as_mut().unwrap().connection
                {
                    config.host = "db.example".into();
                }
            }),
            ("a password", |app| {
                app.connection_manager.password = "typed".into();
                app.connection_manager.password_revision += 1;
            }),
            ("a password typed and deleted", |app| {
                app.connection_manager.password_revision += 1;
            }),
        ];
        for (what, edit) in edits {
            new_draft(&mut app, &ctx);
            edit(&mut app);
            assert!(!app.connection_manager.untouched_new_draft(), "{what}");
            let before = app.connection_manager.draft.clone();
            assert_eq!(
                app.select_saved_connection(first),
                Err(
                    "Save or discard the connection form before opening another connection.".into()
                ),
                "{what}"
            );
            assert!(app.open_selected_connection(first).is_err(), "{what}");
            assert_eq!(
                app.connection_action(Action::Select(second)),
                Err("Save or discard the connection form before switching.".into()),
                "{what}"
            );
            app.connection_manager
                .reveal_profile(second, &app.prefs.saved_connections);
            assert_eq!(
                app.connection_manager.draft, before,
                "{what}: the form is kept"
            );
            assert!(app.window_requests.is_empty());
            // The manager the shell brings up shows that form with the message.
            manager_frame(&ctx, &mut app, vec![]);
            let output = manager_frame(&ctx, &mut app, vec![]);
            assert!(painted_text(&output, "PostgreSQL Connection").is_some());
            assert!(painted_text(&output, "Unable to complete action").is_some());
            app.connection_manager.error = None;
            app.connection_action(Action::Discard).unwrap();
        }

        // A saved connection with unsaved edits blocks too, and the list marks it,
        // even when its group was folded away.
        let group = app
            .prefs
            .saved_connections
            .add_group("Team".into())
            .unwrap();
        app.connection_action(Action::Move(second, Some(group), usize::MAX))
            .unwrap();
        app.connection_action(Action::Select(second)).unwrap();
        app.connection_manager.draft.as_mut().unwrap().name = "Edited second".into();
        app.connection_manager.selection = Some(ListSelection::Group(Some(group)));
        app.connection_manager.collapsed_groups.insert(Some(group));
        assert!(app.select_saved_connection(first).is_err());
        assert_eq!(
            app.connection_manager.draft.as_ref().unwrap().name,
            "Edited second"
        );
        assert_eq!(
            app.connection_manager.selection,
            Some(ListSelection::Profile(second))
        );
        assert!(app.connection_manager.collapsed_groups.is_empty());
        assert_eq!(app.connection_manager.scroll_to_profile, Some(second));
        manager_frame(&ctx, &mut app, vec![]);
        let output = manager_frame(&ctx, &mut app, vec![]);
        assert!(
            painted_text(&output, "Saved second").is_some(),
            "its row is in view"
        );
        assert!(
            painted_text(
                &output,
                "Save or discard the connection form before opening another connection."
            )
            .is_some()
        );
        assert!(app.connection_action(Action::Select(first)).is_err());
        assert!(app.window_requests.is_empty());
    }

    #[test]
    fn legacy_migration_runs_once_and_respects_saved_removal() {
        let mut prefs = Preferences {
            recent: vec!["/tmp/example.sqlite".into()],
            ..Default::default()
        };
        migrate_recent(&mut prefs);
        assert_eq!(prefs.saved_connections.profiles.len(), 1);
        let id = prefs.saved_connections.profiles[0].id;
        prefs.saved_connections.remove_profile(id).unwrap();
        migrate_recent(&mut prefs);
        assert!(prefs.saved_connections.profiles.is_empty());
    }
    #[test]
    fn refreshing_query_metadata_does_not_replay_sql_or_replace_results() {
        let mut app = app();
        app.view = View::Query;
        app.safe = false;
        app.tabs[app.tab].sql = "DROP TABLE customers;".into();
        let original = app.tabs[app.tab].grid.clone();
        app.refresh_current_view();
        assert!(matches!(app.pending, Some(Pending::Schema)));
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while app.pending.is_some() && Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.pending.is_none());
        assert!(app.objects.iter().any(|object| object.name == "customers"));
        assert!(Arc::ptr_eq(&original, &app.tabs[app.tab].grid));
        assert_eq!(app.tabs[app.tab].sql, "DROP TABLE customers;");
    }

    /// The manager as the window's host draws it where the app draws the
    /// window's title bar.
    fn title_bar_frame(
        ctx: &egui::Context,
        app: &mut Rustable,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                crate::title_bar::set(ctx, true, true);
                app.connections_window(ctx)
            },
        )
    }

    #[test]
    fn settings_stands_in_the_title_bar_and_not_a_second_time_under_it() {
        let ctx = egui::Context::default();
        let mut app = app();
        app.connections = true;
        let click = |ctx: &egui::Context, app: &mut Rustable, pos: egui::Pos2| {
            for pressed in [true, false] {
                title_bar_frame(
                    ctx,
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            title_bar_frame(ctx, app, vec![])
        };
        let settings_icons = |ctx: &egui::Context, output: &egui::FullOutput| {
            let Ok(egui::load::TexturePoll::Ready { texture }) = ctx.try_load_texture(
                "bytes://lucide/sliders-horizontal.svg",
                egui::TextureOptions::LINEAR,
                egui::load::SizeHint::Width(18),
            ) else {
                panic!("the Settings icon is drawn")
            };
            output
                .shapes
                .iter()
                .filter(|clipped| {
                    matches!(&clipped.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == texture.id)
                })
                .count()
        };
        // The welcome screen: the bar spans the window and names the app.
        for _ in 0..3 {
            title_bar_frame(&ctx, &mut app, vec![]);
        }
        let output = title_bar_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Welcome to Rustable").is_some());
        let bar = crate::title_bar::bar_rect(&ctx).expect("the title bar");
        assert_eq!(
            bar,
            egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, crate::title_bar::HEIGHT)
            )
        );
        let caption = painted_text(&output, "Rustable").expect("the app's name");
        assert!((caption.x - 700.0).abs() < 1.0 && bar.contains(caption));
        // One Settings button, in the bar; Import still ends the row of buttons.
        let settings = test_rect(&ctx, "connection-settings-button");
        assert!(bar.contains_rect(settings), "{settings:?}");
        assert_eq!(settings_icons(&ctx, &output), 1);
        assert!(painted_text(&output, "Import…").is_some());
        // Its menu keeps what the welcome screen's own button offered.
        let output = click(&ctx, &mut app, settings.center());
        for label in ["New group", "Settings…", "Use the system title bar"] {
            assert!(painted_text(&output, label).is_some(), "{label}");
        }
        // One of the menu's items, from their left edge.
        let left = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos.x),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(left("Use the system title bar"), left("Settings…"));
        let item = painted_text(&output, "Settings…").unwrap();
        click(&ctx, &mut app, item);
        assert!(app.settings_open);
        app.settings_open = false;
        let output = click(&ctx, &mut app, settings.center());
        click(&ctx, &mut app, painted_text(&output, "New group").unwrap());
        assert_eq!(app.prefs.saved_connections.groups.len(), 1);

        // With something to list: the list's foot has New and no Settings.
        title_bar_frame(&ctx, &mut app, vec![]);
        let output = title_bar_frame(&ctx, &mut app, vec![]);
        assert!(painted_text(&output, "Welcome to Rustable").is_none());
        assert_eq!(settings_icons(&ctx, &output), 1);
        let settings = test_rect(&ctx, "connection-settings-button");
        assert!(bar.contains_rect(settings), "{settings:?}");
        assert!(painted_text(&output, "Rustable").is_some());
        // Its menu no longer needs New group, which the list's own New offers;
        // the group just made is the one place the words are drawn.
        let named = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|clipped| {
                    matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == "New group")
                })
                .count()
        };
        let groups = named(&output);
        let output = click(&ctx, &mut app, settings.center());
        assert!(painted_text(&output, "Settings…").is_some());
        assert_eq!(named(&output), groups);
        // The way back to the system's title bar is the user's choice to save.
        app.shared_preferences_dirty = false;
        let item = painted_text(&output, "Use the system title bar").unwrap();
        click(&ctx, &mut app, item);
        assert!(app.prefs.system_title_bar && app.shared_preferences_dirty);
    }
}
