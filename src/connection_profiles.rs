//! Saved connection definitions contain addresses and key paths, never credentials.
//! Vector order is display order. A profile belongs to one group or to the root.
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProfileId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupId(pub u64);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshOptions {
    #[serde(default)]
    pub ignore_config: bool,
    pub host: String,
    /// Zero inherits OpenSSH configuration; existing nonzero ports remain overrides.
    pub port: u16,
    pub user: String,
    /// Optional filename only. Key bytes and passphrases belong to session state.
    pub identity_file: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostgresProfile {
    /// When SSH is enabled this is the database host as seen by the SSH server.
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    #[serde(default)]
    pub tls: crate::connection::PostgresTlsMode,
    pub ssh: Option<SshOptions>,
}
impl Default for PostgresProfile {
    fn default() -> Self {
        Self {
            host: "localhost".into(),
            port: 5432,
            database: "postgres".into(),
            user: "postgres".into(),
            tls: crate::connection::PostgresTlsMode::VerifyFull,
            ssh: None,
        }
    }
}
impl PostgresProfile {
    /// Credentials are supplied at connect time and never copied back into the profile.
    pub fn with_password(&self, password: String) -> crate::connection::PostgresConfig {
        crate::connection::PostgresConfig {
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            user: self.user.clone(),
            password,
            tls: self.tls,
            ssh: self.ssh.as_ref().map(|ssh| crate::ssh_tunnel::Config {
                host: ssh.host.clone(),
                port: ssh.port,
                user: ssh.user.clone(),
                identity_file: ssh.identity_file.clone(),
                known_hosts_file: None,
                config_file: ssh.ignore_config.then(|| PathBuf::from("/dev/null")),
                remote_host: self.host.clone(),
                remote_port: self.port,
            }),
        }
    }
}
impl From<&crate::connection::PostgresConfig> for PostgresProfile {
    fn from(config: &crate::connection::PostgresConfig) -> Self {
        Self {
            host: config.host.clone(),
            port: config.port,
            database: config.database.clone(),
            user: config.user.clone(),
            tls: config.tls,
            ssh: config.ssh.as_ref().map(|ssh| SshOptions {
                ignore_config: ssh.config_file.as_deref()
                    == Some(std::path::Path::new("/dev/null")),
                host: ssh.host.clone(),
                port: ssh.port,
                user: ssh.user.clone(),
                identity_file: ssh.identity_file.clone(),
            }),
        }
    }
}

/// Persistable MySQL/MariaDB address and TLS settings. Passwords are session-only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MysqlProfile {
    pub host: String,
    pub port: u16,
    /// Empty selects no default database, allowing the database browser to choose.
    pub database: String,
    pub user: String,
    pub tls: bool,
    pub root_certificate: Option<PathBuf>,
    pub ssh: Option<SshOptions>,
    pub connect_timeout: std::time::Duration,
    pub read_timeout: std::time::Duration,
}
impl Default for MysqlProfile {
    fn default() -> Self {
        Self::from(&crate::connection::MysqlConfig::default())
    }
}
impl From<&crate::connection::MysqlConfig> for MysqlProfile {
    fn from(config: &crate::connection::MysqlConfig) -> Self {
        Self {
            host: config.host.clone(),
            port: config.port,
            database: config.database.clone(),
            user: config.user.clone(),
            tls: config.tls,
            root_certificate: config.root_certificate.clone(),
            ssh: config.ssh.as_ref().map(|ssh| SshOptions {
                ignore_config: ssh.config_file.as_deref()
                    == Some(std::path::Path::new("/dev/null")),
                host: ssh.host.clone(),
                port: ssh.port,
                user: ssh.user.clone(),
                identity_file: ssh.identity_file.clone(),
            }),
            connect_timeout: config.connect_timeout,
            read_timeout: config.read_timeout,
        }
    }
}
impl MysqlProfile {
    pub fn with_password(&self, password: String) -> crate::connection::MysqlConfig {
        crate::connection::MysqlConfig {
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            user: self.user.clone(),
            password,
            tls: self.tls,
            root_certificate: self.root_certificate.clone(),
            ssh: self.ssh.as_ref().map(|ssh| crate::ssh_tunnel::Config {
                host: ssh.host.clone(),
                port: ssh.port,
                user: ssh.user.clone(),
                identity_file: ssh.identity_file.clone(),
                known_hosts_file: None,
                config_file: ssh.ignore_config.then(|| PathBuf::from("/dev/null")),
                remote_host: self.host.clone(),
                remote_port: self.port,
            }),
            connect_timeout: self.connect_timeout,
            read_timeout: self.read_timeout,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        required(&self.host, "Database host")?;
        required(&self.user, "Database user")?;
        if self.port == 0 {
            return Err("Database port must be between 1 and 65535.".into());
        }
        if self.connect_timeout.is_zero() || self.read_timeout.is_zero() {
            return Err("Connection and read timeouts must be greater than zero.".into());
        }
        if let Some(ssh) = &self.ssh {
            required(&ssh.host, "SSH host")?;
            if ssh
                .identity_file
                .as_ref()
                .is_some_and(|path| path.as_os_str().is_empty())
            {
                return Err("Choose an SSH key file or leave it unset to use the agent.".into());
            }
        }
        if self
            .root_certificate
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            return Err(
                "Choose a CA certificate file or leave it unset to use system roots.".into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionKind {
    Jdbc(crate::jdbc_connection::Settings),
    Cassandra(crate::cassandra_connection::Settings),
    InfluxDb(crate::influx_connection::Settings),
    Warehouse(crate::cloud_warehouse_connection::Settings),
    PgCompatible(crate::pg_compatible::Settings),
    DuckDb(crate::duckdb_connection::Settings),
    DynamoDb(crate::aws_connection::Settings),
    SqlServer(crate::sqlserver_connection::Settings),
    Athena(crate::aws_connection::AthenaSettings),
    Service(crate::service_connection::Settings),
    Document(crate::document_connection::Settings),
    SQLite { path: PathBuf },
    Postgres(PostgresProfile),
    Mysql(MysqlProfile),
    MariaDb(MysqlProfile),
    SingleStore(MysqlProfile),
    Redis(Box<crate::redis_settings::Settings>),
}
impl ConnectionKind {
    pub fn engine_name(&self) -> &'static str {
        match self {
            Self::Jdbc(settings) => settings.engine.label(),
            Self::Cassandra(_) => "Cassandra",
            Self::InfluxDb(_) => "InfluxDB",
            Self::SQLite { .. } => "SQLite",
            Self::Postgres(_) => "PostgreSQL",
            Self::Mysql(_) => "MySQL",
            Self::MariaDb(_) => "MariaDB",
            Self::SingleStore(_) => "SingleStore",
            Self::Redis(_) => "Redis",
            Self::Service(settings) => settings.engine.label(),
            Self::Document(settings) => settings.engine.label(),
            Self::Athena(_) => "Amazon Athena",
            Self::DynamoDb(_) => "DynamoDB",
            Self::SqlServer(_) => "SQL Server",
            Self::Warehouse(settings) => settings.engine.label(),
            Self::PgCompatible(settings) => settings.engine.label(),
            Self::DuckDb(_) => "DuckDB",
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::DynamoDb(settings) => {
                settings.validate()?;
                if settings.service != crate::aws_connection::Service::DynamoDb {
                    return Err("Choose the DynamoDB service.".into());
                }
                Ok(())
            }
            Self::Warehouse(settings) => settings.validate(),
            Self::PgCompatible(settings) => settings.validate(),
            Self::DuckDb(settings) => settings.validate(),
            Self::Jdbc(settings) => settings.validate(),
            Self::Cassandra(settings) => settings.validate(),
            Self::InfluxDb(settings) => settings.validate(),
            Self::SqlServer(settings) => settings.validate(),
            Self::Athena(settings) => settings.validate(),
            Self::Service(settings) => settings.validate(),
            Self::Document(settings) => settings.validate(),
            Self::Redis(settings) => settings.validate(),
            Self::SQLite { path } if path.as_os_str().is_empty() => {
                Err("Choose a SQLite file.".into())
            }
            Self::SQLite { .. } => Ok(()),
            Self::Mysql(config) | Self::MariaDb(config) | Self::SingleStore(config) => {
                config.validate()
            }
            Self::Postgres(config) => {
                required(&config.host, "Database host")?;
                required(&config.user, "Database user")?;
                if config.port == 0 {
                    return Err("Database port must be between 1 and 65535.".into());
                }
                if let Some(ssh) = &config.ssh {
                    required(&ssh.host, "SSH host")?;
                    if ssh
                        .identity_file
                        .as_ref()
                        .is_some_and(|path| path.as_os_str().is_empty())
                    {
                        return Err(
                            "Choose an SSH key file or leave it unset to use the agent.".into()
                        );
                    }
                }
                Ok(())
            }
        }
    }

    /// Clears every setting that names a file on this machine to run or to use as a
    /// credential: SSH identity files, TLS certificates and keys, the Java runtime
    /// and the JDBC jars. A connections file written by someone else must not be able
    /// to choose those. A database file is what the connection opens, and is kept.
    /// Returns whether anything was cleared.
    ///
    /// Every settings type is taken apart field by field, without `..`, so a field
    /// added later does not compile until it is placed on one side of that line.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn clear_machine_paths(&mut self) -> bool {
        fn path(path: &mut Option<PathBuf>) -> bool {
            path.take().is_some()
        }
        fn text(path: &mut String) -> bool {
            !std::mem::take(path).is_empty()
        }
        fn ssh(ssh: &mut Option<SshOptions>) -> bool {
            let Some(SshOptions {
                ignore_config: _,
                host: _,
                port: _,
                user: _,
                identity_file,
            }) = ssh
            else {
                return false;
            };
            path(identity_file)
        }
        fn postgres(profile: &mut PostgresProfile) -> bool {
            let PostgresProfile {
                host: _,
                port: _,
                database: _,
                user: _,
                tls: _,
                ssh: tunnel,
            } = profile;
            ssh(tunnel)
        }
        // `|`, not `||`: every field is cleared, whatever the ones before it held.
        match self {
            Self::Jdbc(crate::jdbc_connection::Settings {
                engine: _,
                host: _,
                port: _,
                database: _,
                schema: _,
                username: _,
                tls: _,
                java_path,
                driver_jar,
                bridge_jar,
            }) => text(java_path) | text(driver_jar) | text(bridge_jar),
            Self::Cassandra(crate::cassandra_connection::Settings {
                host: _,
                port: _,
                keyspace: _,
                username: _,
                tls: _,
                ca_file,
            }) => text(ca_file),
            Self::InfluxDb(crate::influx_connection::Settings {
                version: _,
                endpoint: _,
                database: _,
                organization: _,
                username: _,
            }) => false,
            Self::Warehouse(crate::cloud_warehouse_connection::Settings {
                engine: _,
                endpoint: _,
                project: _,
                database: _,
                schema: _,
                location: _,
                warehouse: _,
                role: _,
                token_kind: _,
                maximum_bytes_billed: _,
            }) => false,
            Self::PgCompatible(crate::pg_compatible::Settings {
                engine: _,
                connection,
            }) => postgres(connection),
            // The database file is the target, not a credential.
            Self::DuckDb(crate::duckdb_connection::Settings {
                path: _,
                read_only: _,
                external_access: _,
            }) => false,
            Self::DynamoDb(crate::aws_connection::Settings {
                service: _,
                authentication: _,
                region: _,
                endpoint: _,
            }) => false,
            Self::SqlServer(crate::sqlserver_connection::Settings {
                host: _,
                port: _,
                database: _,
                username: _,
                root_certificate,
            }) => path(root_certificate),
            Self::Athena(crate::aws_connection::AthenaSettings {
                aws:
                    crate::aws_connection::Settings {
                        service: _,
                        authentication: _,
                        region: _,
                        endpoint: _,
                    },
                catalog: _,
                database: _,
                workgroup: _,
                output_location: _,
                reuse_minutes: _,
            }) => false,
            Self::Service(crate::service_connection::Settings {
                engine: _,
                endpoint: _,
                database: _,
                username: _,
                account_id: _,
            }) => false,
            // A MongoDB URI can name certificate and key files among its options.
            Self::Document(crate::document_connection::Settings {
                engine: _,
                endpoint,
                database: _,
                username: _,
                auth_database: _,
                authentication: _,
            }) => strip_uri_options(endpoint, |option| option.contains("file")),
            Self::SQLite { path: _ } => false,
            Self::Postgres(profile) => postgres(profile),
            Self::Mysql(profile) | Self::MariaDb(profile) | Self::SingleStore(profile) => {
                let MysqlProfile {
                    host: _,
                    port: _,
                    database: _,
                    user: _,
                    tls: _,
                    root_certificate,
                    ssh: tunnel,
                    connect_timeout: _,
                    read_timeout: _,
                } = profile;
                path(root_certificate) | ssh(tunnel)
            }
            Self::Redis(settings) => {
                let crate::redis_settings::Settings {
                    host: _,
                    port: _,
                    database: _,
                    cluster: _,
                    ssh: tunnel,
                    cluster_seeds: _,
                    port_forwards: _,
                    sentinel,
                    username: _,
                    tls: _,
                    verify_tls: _,
                    root_certificate,
                    client_certificate,
                    client_key,
                    connect_timeout: _,
                    read_timeout: _,
                } = settings.as_mut();
                let sentinel = sentinel.as_mut().is_some_and(|sentinel| {
                    let crate::redis_settings::Sentinel {
                        service: _,
                        seeds: _,
                        username: _,
                        tls: _,
                        verify_tls: _,
                        root_certificate,
                        client_certificate,
                        client_key,
                        remember_password: _,
                    } = sentinel;
                    path(root_certificate) | path(client_certificate) | path(client_key)
                });
                ssh(tunnel)
                    | path(root_certificate)
                    | path(client_certificate)
                    | path(client_key)
                    | sentinel
            }
        }
    }

    /// Removes passwords a MongoDB URI can carry among its options, which no other
    /// setting holds. Exported files and imported connections never keep them.
    #[cfg(not(target_arch = "wasm32"))]
    fn strip_uri_passwords(&mut self) {
        if let Self::Document(settings) = self {
            strip_uri_options(&mut settings.endpoint, |option| {
                option.ends_with("password")
            });
        }
    }
}

/// Removes the options `remove` picks from a URI's query, by name in lower case as
/// the MongoDB driver reads them. Returns whether any were removed.
#[cfg(not(target_arch = "wasm32"))]
fn strip_uri_options(endpoint: &mut String, remove: impl Fn(&str) -> bool) -> bool {
    let Some((base, query)) = endpoint.split_once('?') else {
        return false;
    };
    let name = |option: &str| option.split('=').next().unwrap_or("").to_lowercase();
    if !query.split('&').any(|option| remove(&name(option))) {
        return false;
    }
    let kept: Vec<&str> = query
        .split('&')
        .filter(|option| !remove(&name(option)))
        .collect();
    *endpoint = if kept.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", kept.join("&"))
    };
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub group: Option<GroupId>,
    pub environment: String,
    pub color: [u8; 3],
    pub connection: ConnectionKind,
    /// Secure-store lookup marker, set automatically on Save/Connect.
    /// Lookup is keyed by this profile ID; no secret is serialized.
    #[serde(default)]
    pub remember_password: bool,
}
impl Profile {
    /// New drafts receive their durable ID only when inserted into the collection.
    pub fn draft(name: String, connection: ConnectionKind) -> Self {
        Self {
            id: ProfileId(0),
            name,
            group: None,
            environment: "Local".into(),
            color: [44, 111, 80],
            connection,
            remember_password: false,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        required(&self.name, "Connection name")?;
        self.connection.validate()
    }
}

/// Order of the saved-connection list. A view only: saved order is never rewritten.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListSort {
    Name,
    Recent,
    /// The saved order, which drag-and-drop and Move up/down edit.
    #[default]
    Custom,
}

/// Saved-connection list preferences. Defaults match the list before these options existed.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ListOptions {
    pub sort: ListSort,
    pub groups_first: bool,
    pub show_address: bool,
    /// Most recently opened first; the only per-connection usage record. Change it
    /// through `mark_used`, which tells a cached list order to refresh.
    pub recent: Vec<ProfileId>,
    /// Stamp of the current `recent`. Not saved and not part of equality.
    #[serde(skip)]
    pub(crate) recent_revision: u64,
}
impl Default for ListOptions {
    fn default() -> Self {
        Self {
            sort: ListSort::Custom,
            groups_first: false,
            show_address: true,
            recent: Vec::new(),
            recent_revision: 0,
        }
    }
}
impl PartialEq for ListOptions {
    fn eq(&self, other: &Self) -> bool {
        self.sort == other.sort
            && self.groups_first == other.groups_first
            && self.show_address == other.show_address
            && self.recent == other.recent
    }
}
impl Eq for ListOptions {}
impl ListOptions {
    /// Bounded by the saved connections: removed IDs are dropped here.
    pub fn mark_used(&mut self, id: ProfileId, profiles: &ConnectionProfiles) {
        self.recent
            .retain(|recent| *recent != id && profiles.profile(*recent).is_some());
        self.recent.insert(0, id);
        self.recent_revision = next_stamp();
    }
}

/// A number no other state of the saved connections or of the recently used list
/// has. A cached view of the list compares stamps instead of rescanning every frame.
fn next_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// One section of the saved-connection list: a group with its connections, or the
/// connections with no group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListSection {
    pub group: Option<GroupId>,
    /// The group's position in `groups`, which Move up and Move down edit. Zero for
    /// the connections with no group.
    pub group_index: usize,
    /// Indexes into `profiles`, in display order.
    pub members: Vec<usize>,
}

/// What a search of the saved-connection list matches.
#[derive(Debug, Default)]
pub struct ListMatches {
    pub profiles: HashSet<ProfileId>,
    /// Groups whose own name matches, so a matching group with no connections shows.
    pub groups: HashSet<GroupId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct OrderKey {
    revision: u64,
    profiles: usize,
    groups: usize,
    sort: ListSort,
    groups_first: bool,
    recent_revision: u64,
    recent: usize,
    most_recent: Option<ProfileId>,
}

/// The saved-connection list as it is shown, kept between frames. The order and the
/// search matches are worked out again only after the saved connections, the list
/// options or the search text change, never once per frame.
#[derive(Default)]
pub struct ListView {
    order_key: Option<OrderKey>,
    sections: Arc<[ListSection]>,
    /// Revision and sizes of the saved connections the matches were made from.
    match_key: Option<(u64, usize, usize)>,
    search: String,
    matches: Arc<ListMatches>,
    /// How many times the order and the matches were worked out.
    #[cfg(test)]
    pub(crate) computed: (usize, usize),
}
impl ListView {
    /// Sections in display order, as `ConnectionProfiles::list_order` gives them.
    pub fn sections(
        &mut self,
        profiles: &ConnectionProfiles,
        options: &ListOptions,
    ) -> Arc<[ListSection]> {
        let key = OrderKey {
            revision: profiles.revision,
            profiles: profiles.profiles.len(),
            groups: profiles.groups.len(),
            sort: options.sort,
            groups_first: options.groups_first,
            recent_revision: options.recent_revision,
            recent: options.recent.len(),
            most_recent: options.recent.first().copied(),
        };
        if self.order_key != Some(key) {
            self.sections = profiles.list_sections(options).into();
            self.order_key = Some(key);
            #[cfg(test)]
            {
                self.computed.0 += 1;
            }
        }
        // Every debug test frame checks the kept order against a fresh one. Release
        // test builds are the UI benchmarks, which must time what production runs.
        #[cfg(all(test, debug_assertions))]
        assert_eq!(
            *self.sections,
            *profiles.list_sections(options),
            "the saved-connection list kept a stale order"
        );
        self.sections.clone()
    }

    /// The connections and groups `search` matches; everything when it is empty.
    pub fn matches(&mut self, profiles: &ConnectionProfiles, search: &str) -> Arc<ListMatches> {
        let key = (
            profiles.revision,
            profiles.profiles.len(),
            profiles.groups.len(),
        );
        if self.match_key != Some(key) || self.search != search {
            self.matches = Arc::new(profiles.list_matches(search));
            self.match_key = Some(key);
            search.clone_into(&mut self.search);
            #[cfg(test)]
            {
                self.computed.1 += 1;
            }
        }
        #[cfg(all(test, debug_assertions))]
        {
            let fresh = profiles.list_matches(search);
            assert!(
                self.matches.profiles == fresh.profiles && self.matches.groups == fresh.groups,
                "the saved-connection list kept stale search matches"
            );
        }
        self.matches.clone()
    }
}

/// Name and version written to exported connection files. Like the other
/// connection importers, files are a desktop feature.
#[cfg(not(target_arch = "wasm32"))]
pub const EXPORT_FORMAT: &str = "rustable-connections";
#[cfg(not(target_arch = "wasm32"))]
pub const EXPORT_VERSION: u32 = 1;
/// Refuse oversized imports before parsing, like the other connection importers.
#[cfg(not(target_arch = "wasm32"))]
pub const EXPORT_MAX_BYTES: u64 = 8 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const NOT_AN_EXPORT: &str = "Unsupported file. Choose a connections file exported from Rustable.";

/// Reuses the saved types so a new profile field is exported without further work.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Serialize, Deserialize)]
struct ExportFile {
    format: String,
    version: u32,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    profiles: Vec<Profile>,
}

/// Outcome of reading an exported file into the saved connections.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    /// Entries identical to a saved connection in the same group.
    pub skipped: usize,
    /// Names of the added connections that lost a file path to
    /// `ConnectionKind::clear_machine_paths`, in the file's order.
    pub needs_paths: Vec<String>,
}

/// An exported file, read and made safe for this machine: ready to be added to the
/// saved connections. Building one touches no saved state, so the worker that reads
/// the file parses it too.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct ImportFile {
    groups: Vec<Group>,
    /// Each connection, and whether a file path was cleared from it.
    profiles: Vec<(Profile, bool)>,
}
#[cfg(not(target_arch = "wasm32"))]
impl ImportFile {
    /// Nothing is accepted unless the whole file is valid.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: ExportFile = serde_json::from_str(text).map_err(|_| NOT_AN_EXPORT)?;
        if file.format != EXPORT_FORMAT {
            return Err(NOT_AN_EXPORT.into());
        }
        if file.version > EXPORT_VERSION {
            return Err("This connections file was written by a newer version of Rustable.".into());
        }
        let mut groups = file.groups;
        for group in &mut groups {
            required(&group.name, "Group name")?;
            group.name = group.name.trim().into();
        }
        let mut profiles = Vec::with_capacity(file.profiles.len());
        for profile in file.profiles {
            let (profile, cleared) = imported_form(profile);
            profile.validate()?;
            profiles.push((profile, cleared));
        }
        Ok(Self { groups, profiles })
    }
}

/// A connection as an import adds it, and whether a file path was cleared from it.
/// Saved connections are compared in this form too, so a file imported twice adds
/// nothing the second time, even after its paths were chosen again here.
#[cfg(not(target_arch = "wasm32"))]
fn imported_form(mut profile: Profile) -> (Profile, bool) {
    profile.id = ProfileId(0);
    profile.name = profile.name.trim().into();
    // The file carries no password, so nothing is in this machine's keyring.
    profile.remember_password = false;
    if let ConnectionKind::Redis(settings) = &mut profile.connection
        && let Some(sentinel) = &mut settings.sentinel
    {
        sentinel.remember_password = false;
    }
    profile.connection.strip_uri_passwords();
    let cleared = profile.connection.clear_machine_paths();
    (profile, cleared)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ConnectionProfiles {
    pub groups: Vec<Group>,
    pub profiles: Vec<Profile>,
    next_id: u64,
    /// Stamp of the current groups and connections, new after every edit this type
    /// makes. Code that adds, removes, renames, regroups or reorders entries in
    /// place must call `touch`, or a cached list keeps showing the old state.
    #[serde(skip)]
    revision: u64,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredProfiles {
    groups: Vec<Group>,
    profiles: Vec<Profile>,
    next_id: u64,
}
impl<'de> Deserialize<'de> for ConnectionProfiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredProfiles::deserialize(deserializer)?;
        let mut result = Self {
            groups: stored.groups,
            profiles: stored.profiles,
            next_id: stored.next_id,
            revision: next_stamp(),
        };
        result.repair_ids();
        Ok(result)
    }
}

impl ConnectionProfiles {
    /// Ordered nonsecret matches. Group names match every member; querying never
    /// mutates the collection or changes the order used by drag-and-drop.
    pub fn matching_profiles(&self, query: &str) -> Vec<ProfileId> {
        let query = query.trim().to_lowercase();
        self.profiles
            .iter()
            .filter(|profile| {
                if query.is_empty() {
                    return true;
                }
                let contains = |text: &str| text.to_lowercase().contains(&query);
                let group = profile
                    .group
                    .and_then(|id| self.groups.iter().find(|group| group.id == id));
                if contains(&profile.name)
                    || contains(&profile.environment)
                    || contains(group.map_or("Ungrouped", |group| group.name.as_str()))
                {
                    return true;
                }
                match &profile.connection {
                    ConnectionKind::Cassandra(config) => {
                        contains("Cassandra")
                            || contains(&config.keyspace)
                            || contains(&config.host)
                    }
                    ConnectionKind::InfluxDb(config) => {
                        contains("InfluxDB")
                            || contains(&config.database)
                            || contains(&config.endpoint)
                    }
                    ConnectionKind::Warehouse(config) => {
                        contains(config.engine.label())
                            || contains(&config.endpoint)
                            || contains(&config.database)
                    }
                    ConnectionKind::PgCompatible(config) => contains(&config.label()),
                    ConnectionKind::DuckDb(config) => {
                        contains("DuckDB") || contains(&config.path.to_string_lossy())
                    }
                    ConnectionKind::DynamoDb(config) => {
                        contains("DynamoDB")
                            || contains(&config.region)
                            || contains(&config.endpoint)
                    }
                    ConnectionKind::Jdbc(config) => {
                        contains(config.engine.label())
                            || contains(&config.host)
                            || contains(&config.scope())
                    }
                    ConnectionKind::SqlServer(config) => {
                        contains("SQL Server")
                            || contains(&config.host)
                            || contains(&config.database)
                    }
                    ConnectionKind::Athena(config) => {
                        contains("Amazon Athena")
                            || contains(&config.aws.region)
                            || contains(&config.database)
                            || contains(&config.workgroup)
                    }
                    ConnectionKind::Service(config) => {
                        contains(config.engine.label())
                            || contains(&config.endpoint)
                            || contains(&config.database)
                    }
                    ConnectionKind::Document(config) => {
                        contains(config.engine.label())
                            || contains(&config.endpoint)
                            || contains(&config.database)
                    }
                    ConnectionKind::Redis(config) => {
                        contains("Redis")
                            || contains(&format!(
                                "{}@{}:{}/{}",
                                config.username, config.host, config.port, config.database
                            ))
                    }
                    ConnectionKind::SQLite { path } => {
                        contains("SQLite") || contains(&path.to_string_lossy())
                    }
                    ConnectionKind::Mysql(config)
                    | ConnectionKind::MariaDb(config)
                    | ConnectionKind::SingleStore(config) => {
                        contains(profile.connection.engine_name())
                            || contains(&format!(
                                "{}@{}:{}/{}",
                                config.user, config.host, config.port, config.database
                            ))
                            || config.ssh.as_ref().is_some_and(|ssh| {
                                contains(&format!("{}@{}:{}", ssh.user, ssh.host, ssh.port))
                            })
                    }
                    ConnectionKind::Postgres(config) => {
                        contains("PostgreSQL")
                            || contains(&format!(
                                "{}@{}:{}/{}",
                                config.user, config.host, config.port, config.database
                            ))
                            || config.ssh.as_ref().is_some_and(|ssh| {
                                contains(&format!("{}@{}:{}", ssh.user, ssh.host, ssh.port))
                            })
                    }
                }
            })
            .map(|profile| profile.id)
            .collect()
    }
    /// Marks the groups and connections as changed for anything that caches a view.
    pub fn touch(&mut self) {
        self.revision = next_stamp();
    }
    /// Sections in display order: every group, plus the connections with no group
    /// (`None`) before the groups or after them. Each lists indexes into `profiles`.
    /// Sorting is stable, so equal names and never-opened connections keep saved order.
    /// This works the order out afresh; a list drawn every frame keeps a `ListView`.
    pub fn list_order(&self, options: &ListOptions) -> Vec<(Option<GroupId>, Vec<usize>)> {
        self.list_sections(options)
            .into_iter()
            .map(|section| (section.group, section.members))
            .collect()
    }
    fn list_sections(&self, options: &ListOptions) -> Vec<ListSection> {
        let mut sections: Vec<ListSection> = self
            .groups
            .iter()
            .enumerate()
            .map(|(group_index, group)| ListSection {
                group: Some(group.id),
                group_index,
                members: Vec::new(),
            })
            .collect();
        let mut root = Vec::new();
        for (index, profile) in self.profiles.iter().enumerate() {
            let section = profile
                .group
                .and_then(|id| self.groups.iter().position(|group| group.id == id));
            match section {
                Some(section) => sections[section].members.push(index),
                None => root.push(index),
            }
        }
        match options.sort {
            ListSort::Custom => {}
            ListSort::Name => {
                sections.sort_by_cached_key(|section| {
                    self.groups[section.group_index].name.to_lowercase()
                });
                for profiles in sections
                    .iter_mut()
                    .map(|section| &mut section.members)
                    .chain(std::iter::once(&mut root))
                {
                    profiles.sort_by_cached_key(|index| self.profiles[*index].name.to_lowercase());
                }
            }
            ListSort::Recent => {
                let rank = |index: &usize| {
                    let id = self.profiles[*index].id;
                    options
                        .recent
                        .iter()
                        .position(|recent| *recent == id)
                        .unwrap_or(usize::MAX)
                };
                for profiles in sections
                    .iter_mut()
                    .map(|section| &mut section.members)
                    .chain(std::iter::once(&mut root))
                {
                    profiles.sort_by_cached_key(rank);
                }
                // A group is as recent as its most recently opened connection.
                sections
                    .sort_by_cached_key(|section| section.members.first().map_or(usize::MAX, rank));
            }
        }
        let position = if options.groups_first {
            sections.len()
        } else {
            0
        };
        sections.insert(
            position,
            ListSection {
                group: None,
                group_index: 0,
                members: root,
            },
        );
        sections
    }
    fn list_matches(&self, search: &str) -> ListMatches {
        let query = search.trim().to_lowercase();
        ListMatches {
            profiles: self.matching_profiles(search).into_iter().collect(),
            groups: self
                .groups
                .iter()
                .filter(|group| group.name.to_lowercase().contains(&query))
                .map(|group| group.id)
                .collect(),
        }
    }
    /// Groups and connections in saved order as JSON, or one group and its members.
    /// The model holds no credentials; the keyring markers are left out as well, so
    /// the file names no password at all.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn export_json(&self, group: Option<GroupId>) -> Result<String, String> {
        if group.is_some_and(|id| !self.groups.iter().any(|group| group.id == id)) {
            return Err("Group no longer exists.".into());
        }
        let file = ExportFile {
            format: EXPORT_FORMAT.into(),
            version: EXPORT_VERSION,
            groups: self
                .groups
                .iter()
                .filter(|candidate| group.is_none_or(|id| candidate.id == id))
                .cloned()
                .collect(),
            profiles: self
                .profiles
                .iter()
                .filter(|profile| group.is_none_or(|id| profile.group == Some(id)))
                .cloned()
                .map(|mut profile| {
                    profile.connection.strip_uri_passwords();
                    profile
                })
                .collect(),
        };
        fn strip_keyring_markers(value: &mut serde_json::Value) {
            match value {
                serde_json::Value::Object(map) => {
                    map.remove("remember_password");
                    map.values_mut().for_each(strip_keyring_markers);
                }
                serde_json::Value::Array(values) => {
                    values.iter_mut().for_each(strip_keyring_markers)
                }
                _ => {}
            }
        }
        let mut value = serde_json::to_value(&file)
            .map_err(|error| format!("Cannot export connections: {error}"))?;
        strip_keyring_markers(&mut value);
        serde_json::to_string_pretty(&value)
            .map_err(|error| format!("Cannot export connections: {error}"))
    }
    /// Parses and adds in one step. The app parses on the worker that reads the file.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub fn import_json(&mut self, text: &str) -> Result<Imported, String> {
        Ok(self.import(ImportFile::parse(text)?))
    }
    /// Adds a parsed file's entries under fresh IDs. A group whose name is already
    /// saved is merged into it. This runs where the saved connections live, on the
    /// UI thread, so its work grows with the two lists and not with their product.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import(&mut self, file: ImportFile) -> Imported {
        use std::collections::HashMap;
        let mut occupied = self.occupied();
        let mut names: HashMap<String, GroupId> = self
            .groups
            .iter()
            .rev()
            .map(|group| (group.name.clone(), group.id))
            .collect();
        let mut groups = HashMap::new();
        for group in file.groups {
            let id = match names.get(&group.name) {
                Some(saved) => *saved,
                None => {
                    let id = GroupId(self.allocate_in(&mut occupied));
                    names.insert(group.name.clone(), id);
                    self.groups.push(Group {
                        id,
                        name: group.name,
                    });
                    id
                }
            };
            groups.insert(group.id, id);
        }
        let mut saved: HashMap<(Option<GroupId>, String), Vec<Profile>> = HashMap::new();
        for profile in &self.profiles {
            let (profile, _) = imported_form(profile.clone());
            saved
                .entry((profile.group, profile.name.clone()))
                .or_default()
                .push(profile);
        }
        let mut result = Imported::default();
        for (mut profile, cleared) in file.profiles {
            // Every mapped group exists: it was found or added above.
            profile.group = profile.group.and_then(|id| groups.get(&id).copied());
            let same = saved
                .entry((profile.group, profile.name.clone()))
                .or_default();
            if same.contains(&profile) {
                result.skipped += 1;
                continue;
            }
            same.push(profile.clone());
            profile.id = ProfileId(self.allocate_in(&mut occupied));
            if cleared {
                result.needs_paths.push(profile.name.clone());
            }
            self.profiles.push(profile);
            result.added += 1;
        }
        self.touch();
        result
    }
    /// Duplicate only persisted metadata: credentials are not part of this model.
    pub fn duplicate_profile(&mut self, id: ProfileId) -> Result<ProfileId, String> {
        let mut copy = self
            .profile(id)
            .ok_or("Connection no longer exists.")?
            .clone();
        let base = format!("{} copy", copy.name);
        let mut name = base.clone();
        let mut suffix = 2_u64;
        while self
            .profiles
            .iter()
            .any(|profile| profile.name.to_lowercase() == name.to_lowercase())
        {
            name = format!("{base} {suffix}");
            suffix += 1;
        }
        copy.id = ProfileId(0);
        copy.remember_password = false;
        if let ConnectionKind::Redis(settings) = &mut copy.connection
            && let Some(sentinel) = &mut settings.sentinel
        {
            sentinel.remember_password = false;
        }
        copy.name = name;
        self.add_profile(copy)
    }
    pub fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }
    pub fn in_group(&self, group: Option<GroupId>) -> impl Iterator<Item = &Profile> {
        self.profiles
            .iter()
            .filter(move |profile| profile.group == group)
    }
    pub fn add_group(&mut self, name: String) -> Result<GroupId, String> {
        required(&name, "Group name")?;
        let id = GroupId(self.allocate());
        self.groups.push(Group {
            id,
            name: name.trim().into(),
        });
        self.touch();
        Ok(id)
    }
    pub fn rename_group(&mut self, id: GroupId, name: String) -> Result<(), String> {
        required(&name, "Group name")?;
        let group = self
            .groups
            .iter_mut()
            .find(|group| group.id == id)
            .ok_or("Group no longer exists.")?;
        group.name = name.trim().into();
        self.touch();
        Ok(())
    }
    /// Removing a group preserves its connections, moving them to the root in order.
    pub fn remove_group(&mut self, id: GroupId) -> Result<(), String> {
        let index = self
            .groups
            .iter()
            .position(|group| group.id == id)
            .ok_or("Group no longer exists.")?;
        self.groups.remove(index);
        for profile in &mut self.profiles {
            if profile.group == Some(id) {
                profile.group = None;
            }
        }
        self.touch();
        Ok(())
    }
    /// `index` is the final zero-based display position, clamped to the list's end.
    pub fn move_group(&mut self, id: GroupId, index: usize) -> Result<(), String> {
        let old = self
            .groups
            .iter()
            .position(|group| group.id == id)
            .ok_or("Group no longer exists.")?;
        let group = self.groups.remove(old);
        self.groups.insert(index.min(self.groups.len()), group);
        self.touch();
        Ok(())
    }
    pub fn add_profile(&mut self, mut profile: Profile) -> Result<ProfileId, String> {
        profile.validate()?;
        self.validate_group(profile.group)?;
        profile.id = ProfileId(self.allocate());
        profile.name = profile.name.trim().into();
        let id = profile.id;
        self.profiles.push(profile);
        self.touch();
        Ok(id)
    }
    pub fn update_profile(&mut self, mut profile: Profile) -> Result<(), String> {
        profile.validate()?;
        self.validate_group(profile.group)?;
        let old = self
            .profiles
            .iter_mut()
            .find(|old| old.id == profile.id)
            .ok_or("Connection no longer exists.")?;
        profile.name = profile.name.trim().into();
        *old = profile;
        self.touch();
        Ok(())
    }
    pub fn remove_profile(&mut self, id: ProfileId) -> Result<Profile, String> {
        let index = self
            .profiles
            .iter()
            .position(|profile| profile.id == id)
            .ok_or("Connection no longer exists.")?;
        let removed = self.profiles.remove(index);
        self.touch();
        Ok(removed)
    }
    /// `index` is the final position within the destination group, excluding the moved item.
    /// Invalid IDs never mutate the collection; dropping past the last item appends.
    pub fn move_profile(
        &mut self,
        id: ProfileId,
        group: Option<GroupId>,
        index: usize,
    ) -> Result<(), String> {
        self.validate_group(group)?;
        let old = self
            .profiles
            .iter()
            .position(|profile| profile.id == id)
            .ok_or("Connection no longer exists.")?;
        let mut profile = self.profiles.remove(old);
        profile.group = group;
        let insert = self
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, profile)| profile.group == group)
            .nth(index)
            .map_or(self.profiles.len(), |(index, _)| index);
        self.profiles.insert(insert, profile);
        self.touch();
        Ok(())
    }
    fn validate_group(&self, id: Option<GroupId>) -> Result<(), String> {
        if id.is_some_and(|id| id.0 == 0 || !self.groups.iter().any(|group| group.id == id)) {
            Err("Destination group no longer exists.".into())
        } else {
            Ok(())
        }
    }
    fn allocate(&mut self) -> u64 {
        let mut occupied = self.occupied();
        self.allocate_in(&mut occupied)
    }
    fn occupied(&self) -> HashSet<u64> {
        self.groups
            .iter()
            .map(|group| group.id.0)
            .chain(self.profiles.iter().map(|profile| profile.id.0))
            .collect()
    }
    /// Allocates against a set the caller keeps, for adding many entries at once.
    fn allocate_in(&mut self, occupied: &mut HashSet<u64>) -> u64 {
        let id = free_id(occupied, self.next_id);
        occupied.insert(id);
        self.next_id = id.wrapping_add(1).max(1);
        id
    }
    fn repair_ids(&mut self) {
        // Reserve every existing ID first so repairing an early corrupt entry cannot
        // steal a valid later entry's identity. Duplicate group references target the first.
        let mut reserved: HashSet<u64> = self
            .groups
            .iter()
            .map(|group| group.id.0)
            .chain(self.profiles.iter().map(|profile| profile.id.0))
            .filter(|id| *id != 0)
            .collect();
        let original_profile_ids: Vec<_> = self.profiles.iter().map(|profile| profile.id).collect();
        let mut seen = HashSet::new();
        for id in self
            .groups
            .iter_mut()
            .map(|group| &mut group.id.0)
            .chain(self.profiles.iter_mut().map(|profile| &mut profile.id.0))
        {
            if *id == 0 || !seen.insert(*id) {
                *id = free_id(&reserved, self.next_id);
                reserved.insert(*id);
                seen.insert(*id);
                self.next_id = id.wrapping_add(1).max(1);
            }
        }
        for (profile, original) in self.profiles.iter_mut().zip(original_profile_ids) {
            if profile.id != original {
                profile.remember_password = false;
                if let ConnectionKind::Redis(settings) = &mut profile.connection
                    && let Some(sentinel) = &mut settings.sentinel
                {
                    sentinel.remember_password = false;
                }
            }
        }
        let groups: HashSet<GroupId> = self.groups.iter().map(|group| group.id).collect();
        for profile in &mut self.profiles {
            if profile
                .group
                .is_some_and(|id| id.0 == 0 || !groups.contains(&id))
            {
                profile.group = None;
            }
        }
        self.next_id = free_id(&reserved, self.next_id);
    }
}

fn free_id(occupied: &HashSet<u64>, start: u64) -> u64 {
    let mut id = start.max(1);
    while occupied.contains(&id) {
        id = id.wrapping_add(1).max(1);
    }
    id
}
fn required(value: &str, field: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.contains('\0') {
        Err(format!(
            "{field} must not be empty or contain NUL characters."
        ))
    } else {
        Ok(())
    }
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
    fn draft(name: &str) -> Profile {
        Profile::draft(
            name.into(),
            ConnectionKind::Postgres(PostgresProfile::default()),
        )
    }

    #[test]
    fn legacy_ron_tls_booleans_keep_their_security_policy() {
        for (legacy, expected) in [
            ("true", crate::connection::PostgresTlsMode::VerifyFull),
            ("false", crate::connection::PostgresTlsMode::Disable),
        ] {
            let mut storage = Storage::default();
            eframe::set_value(&mut storage, "profile", &PostgresProfile::default());
            let encoded = storage.0.get_mut("profile").unwrap();
            assert!(encoded.contains("\"verify_full\""));
            *encoded = encoded.replace("\"verify_full\"", legacy);
            let restored: PostgresProfile = eframe::get_value(&storage, "profile").unwrap();
            assert_eq!(restored.tls, expected);
        }
    }

    #[test]
    fn ssh_config_defaults_allow_explicit_overrides_and_can_be_disabled() {
        let mut profile = PostgresProfile {
            ssh: Some(SshOptions {
                host: "gateway-alias".into(),
                user: "override-user".into(),
                port: 2222,
                identity_file: Some("/tmp/override-key".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let config = profile.with_password(String::new()).ssh.unwrap();
        assert!(config.config_file.is_none());
        assert_eq!(config.port, 2222);
        assert_eq!(config.user, "override-user");
        profile.ssh.as_mut().unwrap().ignore_config = true;
        let config = profile.with_password(String::new()).ssh.unwrap();
        assert_eq!(config.config_file, Some(PathBuf::from("/dev/null")));
        assert_eq!(
            config.identity_file,
            Some(PathBuf::from("/tmp/override-key"))
        );
        let old: SshOptions =
            serde_json::from_str(r#"{"host":"alias","port":0,"user":"","identity_file":null}"#)
                .unwrap();
        assert!(!old.ignore_config);
    }

    #[test]
    fn redis_profile_roundtrips_with_settings_and_no_embedded_password() {
        let profile = Profile::draft(
            "Redis".into(),
            ConnectionKind::Redis(Box::new(crate::redis_settings::Settings {
                host: "cache.example.test".into(),
                database: 3,
                username: "app".into(),
                root_certificate: Some("/tmp/ca.crt".into()),
                ..Default::default()
            })),
        );
        assert!(profile.validate().is_ok());
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "redis", &profile);
        let restored: Profile = eframe::get_value(&storage, "redis").unwrap();
        assert_eq!(restored, profile);
        let ConnectionKind::Redis(config) = restored.connection else {
            panic!()
        };
        let serialized = serde_json::to_string(&config).unwrap();
        assert!(!serialized.contains("password"));
        assert_eq!(config.database, 3);
        // Boxing must preserve the pre-existing persisted enum representation.
        let legacy = serde_json::json!({ "Redis": serde_json::to_value(config.as_ref()).unwrap() });
        let loaded: ConnectionKind = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(serde_json::to_value(loaded).unwrap(), legacy);
    }
    #[test]
    fn ssh_inheritance_roundtrips_without_changing_legacy_explicit_ports() {
        let inherited = SshOptions::default();
        assert_eq!(inherited.port, 0);
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "ssh", &inherited);
        let restored: SshOptions = eframe::get_value(&storage, "ssh").unwrap();
        assert_eq!(restored, inherited);
        storage.0.insert(
            "ssh".into(),
            "(host: \"alias\", port: 22, user: \"old-user\", identity_file: None)".into(),
        );
        let legacy: SshOptions = eframe::get_value(&storage, "ssh").unwrap();
        assert_eq!(legacy.port, 22);
        assert_eq!(legacy.user, "old-user");
        let mut profile = draft("Inherited SSH");
        if let ConnectionKind::Postgres(config) = &mut profile.connection {
            config.ssh = Some(SshOptions {
                ignore_config: false,
                host: "alias".into(),
                ..Default::default()
            });
        }
        assert!(profile.validate().is_ok());
    }

    fn order(model: &ConnectionProfiles, group: Option<GroupId>) -> Vec<String> {
        model
            .in_group(group)
            .map(|profile| profile.name.clone())
            .collect()
    }
    #[test]
    fn searches_nonsecret_metadata_and_group_members_without_reordering() {
        let mut model = ConnectionProfiles::default();
        let group = model.add_group("Analytics équipe".into()).unwrap();
        let mut a = draft("Orders");
        a.group = Some(group);
        a.environment = "Staging".into();
        if let ConnectionKind::Postgres(config) = &mut a.connection {
            config.host = "db.example.test".into();
            config.database = "warehouse".into();
            config.user = "analyst".into();
            config.port = 6432;
            config.ssh = Some(SshOptions {
                ignore_config: false,
                host: "gateway.example.test".into(),
                user: "ssh-user".into(),
                ..Default::default()
            });
        }
        let a = model.add_profile(a).unwrap();
        let mut b = Profile::draft(
            "Local".into(),
            ConnectionKind::SQLite {
                path: "/tmp/fixtures/report.sqlite".into(),
            },
        );
        b.group = Some(group);
        let b = model.add_profile(b).unwrap();
        let c = model.add_profile(draft("Elsewhere")).unwrap();
        for query in [
            " ORDERS ",
            "STAGING",
            "db.example",
            "WAREHOUSE",
            "ANALYST",
            "6432",
            "GATEWAY",
            "SSH-USER",
        ] {
            assert_eq!(model.matching_profiles(query), vec![a], "{query}");
        }
        assert_eq!(model.matching_profiles("ANALYTICS ÉQUIPE"), vec![a, b]);
        assert_eq!(model.matching_profiles("report.sqlite"), vec![b]);
        assert_eq!(model.matching_profiles("ungrouped"), vec![c]);
        assert!(model.matching_profiles("no matches").is_empty());
        assert_eq!(model.matching_profiles("   "), vec![a, b, c]);
        assert_eq!(
            model
                .profiles
                .iter()
                .map(|profile| profile.id)
                .collect::<Vec<_>>(),
            vec![a, b, c]
        );
    }
    #[test]
    fn duplicate_preserves_transport_group_style_and_allocates_unique_names_and_ids() {
        let mut model = ConnectionProfiles::default();
        let group = model.add_group("Servers".into()).unwrap();
        let mut original = draft("Warehouse");
        original.group = Some(group);
        original.environment = "Production".into();
        original.color = [120, 30, 40];
        if let ConnectionKind::Postgres(config) = &mut original.connection {
            config.ssh = Some(SshOptions {
                ignore_config: false,
                host: "gateway.test".into(),
                user: "operator".into(),
                identity_file: Some("/keys/qa".into()),
                ..Default::default()
            });
        }
        let source = model.add_profile(original).unwrap();
        model.add_profile(draft("WAREHOUSE COPY")).unwrap();
        let first = model.duplicate_profile(source).unwrap();
        let second = model.duplicate_profile(source).unwrap();
        assert_ne!(source, first);
        assert_ne!(first, second);
        assert_eq!(model.profile(first).unwrap().name, "Warehouse copy 2");
        assert_eq!(model.profile(second).unwrap().name, "Warehouse copy 3");
        let source_profile = model.profile(source).unwrap();
        let copy = model.profile(first).unwrap();
        assert_eq!(source_profile.connection, copy.connection);
        assert_eq!(source_profile.group, copy.group);
        assert_eq!(source_profile.environment, copy.environment);
        assert_eq!(source_profile.color, copy.color);
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "profiles", &model);
        let restored: ConnectionProfiles = eframe::get_value(&storage, "profiles").unwrap();
        assert_eq!(restored.profiles, model.profiles);
        let before = model.profiles.clone();
        assert!(model.duplicate_profile(ProfileId(u64::MAX)).is_err());
        assert_eq!(model.profiles, before);
    }
    #[test]
    fn moving_connections_and_deleting_groups_preserves_identity_and_order() {
        let mut model = ConnectionProfiles::default();
        let group = model.add_group("Production".into()).unwrap();
        let a = model.add_profile(draft("a")).unwrap();
        let b = model.add_profile(draft("b")).unwrap();
        let c = model.add_profile(draft("c")).unwrap();
        model.move_profile(c, None, 0).unwrap();
        assert_eq!(order(&model, None), ["c", "a", "b"]);
        model.move_profile(a, Some(group), 0).unwrap();
        model.move_profile(b, Some(group), 0).unwrap();
        assert_eq!(order(&model, Some(group)), ["b", "a"]);
        assert_eq!(order(&model, None), ["c"]);
        model.remove_group(group).unwrap();
        assert_eq!(order(&model, None), ["c", "b", "a"]);
        assert_eq!(model.profile(a).unwrap().name, "a");
        assert!(model.move_profile(a, Some(group), 0).is_err());
        assert_eq!(order(&model, None), ["c", "b", "a"]);
    }
    #[test]
    fn persistence_repairs_corrupt_ids_and_orphans_without_dropping_profiles() {
        let mut model = ConnectionProfiles::default();
        let group = model.add_group("One".into()).unwrap();
        model.groups.push(Group {
            id: group,
            name: "Duplicate".into(),
        });
        for name in ["a", "b", "c"] {
            model.add_profile(draft(name)).unwrap();
        }
        model.profiles[0].id = ProfileId(0);
        model.profiles[1].id = model.profiles[2].id;
        model.profiles[0].group = Some(GroupId(999));
        model.profiles[1].group = Some(group);
        let stable = model.profiles[2].id;
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "profiles", &model);
        let mut loaded: ConnectionProfiles = eframe::get_value(&storage, "profiles").unwrap();
        assert_eq!(loaded.profiles.len(), 3);
        let ids: Vec<_> = loaded
            .groups
            .iter()
            .map(|group| group.id.0)
            .chain(loaded.profiles.iter().map(|profile| profile.id.0))
            .collect();
        assert!(!ids.contains(&0));
        assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len());
        assert_eq!(loaded.profiles[1].id, stable);
        assert_eq!(loaded.profiles[0].group, None);
        assert_eq!(loaded.profiles[1].group, Some(group));
        let next = loaded.add_profile(draft("new")).unwrap();
        assert!(!ids.contains(&next.0));
    }
    #[test]
    fn remembered_password_is_opt_in_and_duplicate_does_not_share_credentials() {
        let mut model = ConnectionProfiles::default();
        let mut profile = draft("Remembered");
        profile.remember_password = true;
        let id = model.add_profile(profile).unwrap();
        let copied = model.duplicate_profile(id).unwrap();
        assert!(!model.profile(copied).unwrap().remember_password);
        let mut storage = Storage::default();
        eframe::set_value(
            &mut storage,
            "old-profile",
            &Profile::draft(
                "Legacy".into(),
                ConnectionKind::Postgres(PostgresProfile::default()),
            ),
        );
        let legacy = storage.0["old-profile"]
            .replace("remember_password:false", "")
            .replace(",)", ")");
        storage.0.insert("old-profile".into(), legacy);
        let restored: Profile = eframe::get_value(&storage, "old-profile").unwrap();
        assert!(!restored.remember_password);
        model.profiles[0].connection =
            ConnectionKind::Redis(Box::new(crate::redis_settings::Settings {
                sentinel: Some(crate::redis_settings::Sentinel {
                    remember_password: true,
                    ..Default::default()
                }),
                ..Default::default()
            }));
        model.profiles[0].id = ProfileId(0);
        eframe::set_value(&mut storage, "repaired", &model);
        let repaired: ConnectionProfiles = eframe::get_value(&storage, "repaired").unwrap();
        assert!(
            !repaired.profiles[0].remember_password,
            "reassigned identities must not inherit secure-store references"
        );
        let ConnectionKind::Redis(settings) = &repaired.profiles[0].connection else {
            panic!()
        };
        assert!(!settings.sentinel.as_ref().unwrap().remember_password);
    }

    #[test]
    fn saved_profiles_cannot_capture_session_passwords_or_private_key_bytes() {
        let config = PostgresProfile {
            ssh: Some(SshOptions {
                ignore_config: false,
                host: "bastion.test".into(),
                user: "alice".into(),
                identity_file: Some("/keys/example".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let session = config.with_password("TOP_SECRET_PASSWORD".into());
        assert_eq!(session.password, "TOP_SECRET_PASSWORD");
        let mut model = ConnectionProfiles::default();
        model
            .add_profile(Profile::draft(
                "Server".into(),
                ConnectionKind::Postgres(config),
            ))
            .unwrap();
        let mut storage = Storage::default();
        eframe::set_value(&mut storage, "profiles", &model);
        let text = &storage.0["profiles"];
        assert!(!text.replace("remember_password", "").contains("password"));
        assert!(!text.contains("TOP_SECRET"));
        assert!(!text.contains("PRIVATE KEY"));
        let restored: ConnectionProfiles = eframe::get_value(&storage, "profiles").unwrap();
        assert_eq!(restored.profiles, model.profiles);
    }
    #[test]
    fn crud_validates_before_mutating_and_group_moves_use_final_positions() {
        let mut model = ConnectionProfiles::default();
        assert!(model.add_group(" ".into()).is_err());
        assert!(model.add_profile(draft("")).is_err());
        let a = model.add_group("a".into()).unwrap();
        let b = model.add_group("b".into()).unwrap();
        model.move_group(a, 1).unwrap();
        assert_eq!(
            model
                .groups
                .iter()
                .map(|group| group.id)
                .collect::<Vec<_>>(),
            [b, a]
        );
        model.rename_group(a, "renamed".into()).unwrap();
        let id = model.add_profile(draft("db")).unwrap();
        let mut changed = model.profile(id).unwrap().clone();
        changed.name = "new".into();
        changed.group = Some(a);
        model.update_profile(changed).unwrap();
        assert_eq!(model.profile(id).unwrap().name, "new");
        assert_eq!(model.remove_profile(id).unwrap().group, Some(a));
        assert!(model.remove_profile(id).is_err());
        assert!(model.profile(id).is_none());
    }

    /// Two groups saved as Beta then Alpha, with members out of name order, and a
    /// connection outside any group.
    fn listed() -> (ConnectionProfiles, [GroupId; 2], [ProfileId; 4]) {
        let mut model = ConnectionProfiles::default();
        let beta = model.add_group("Beta".into()).unwrap();
        let alpha = model.add_group("alpha".into()).unwrap();
        let mut add = |name: &str, group| {
            let mut profile = draft(name);
            profile.group = group;
            model.add_profile(profile).unwrap()
        };
        let ids = [
            add("Zed", Some(beta)),
            add("solo", None),
            add("amy", Some(beta)),
            add("Mid", Some(alpha)),
        ];
        (model, [beta, alpha], ids)
    }
    fn ordered(
        model: &ConnectionProfiles,
        options: &ListOptions,
    ) -> Vec<(Option<GroupId>, Vec<ProfileId>)> {
        model
            .list_order(options)
            .into_iter()
            .map(|(group, members)| {
                (
                    group,
                    members
                        .into_iter()
                        .map(|index| model.profiles[index].id)
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn list_options_default_to_the_list_before_options_and_load_from_old_settings() {
        let options = ListOptions::default();
        assert_eq!(options.sort, ListSort::Custom);
        assert!(!options.groups_first);
        assert!(options.show_address);
        assert!(options.recent.is_empty());
        // Settings written before a field existed, or before the options existed at all.
        let mut storage = Storage::default();
        storage
            .0
            .insert("options".into(), "(groups_first:true)".into());
        let partial: ListOptions = eframe::get_value(&storage, "options").unwrap();
        assert_eq!(
            partial,
            ListOptions {
                groups_first: true,
                ..Default::default()
            }
        );
        let mut changed = ListOptions {
            sort: ListSort::Recent,
            show_address: false,
            ..Default::default()
        };
        changed.recent.push(ProfileId(7));
        eframe::set_value(&mut storage, "options", &changed);
        assert_eq!(
            eframe::get_value::<ListOptions>(&storage, "options").unwrap(),
            changed
        );
    }

    #[test]
    fn list_order_is_a_view_that_never_rewrites_the_saved_order() {
        let (model, [beta, alpha], [zed, solo, amy, mid]) = listed();
        let saved = serde_json::to_string(&model).unwrap();
        let mut options = ListOptions::default();
        // Custom order is the saved order, with ungrouped connections first as before.
        assert_eq!(
            ordered(&model, &options),
            [
                (None, vec![solo]),
                (Some(beta), vec![zed, amy]),
                (Some(alpha), vec![mid]),
            ]
        );
        options.groups_first = true;
        assert_eq!(
            ordered(&model, &options),
            [
                (Some(beta), vec![zed, amy]),
                (Some(alpha), vec![mid]),
                (None, vec![solo]),
            ]
        );
        options.sort = ListSort::Name;
        assert_eq!(
            ordered(&model, &options),
            [
                (Some(alpha), vec![mid]),
                (Some(beta), vec![amy, zed]),
                (None, vec![solo]),
            ],
            "names sort without regard to case"
        );
        options.sort = ListSort::Recent;
        assert_eq!(
            ordered(&model, &options),
            [
                (Some(beta), vec![zed, amy]),
                (Some(alpha), vec![mid]),
                (None, vec![solo]),
            ],
            "nothing opened yet keeps the saved order"
        );
        options.mark_used(amy, &model);
        options.mark_used(mid, &model);
        options.mark_used(ProfileId(9_999), &model);
        options.mark_used(amy, &model);
        assert_eq!(options.recent, [amy, mid], "one entry per saved connection");
        options.mark_used(mid, &model);
        assert_eq!(
            ordered(&model, &options),
            [
                (Some(alpha), vec![mid]),
                (Some(beta), vec![amy, zed]),
                (None, vec![solo]),
            ]
        );
        assert_eq!(serde_json::to_string(&model).unwrap(), saved);
    }

    #[test]
    fn list_view_works_the_order_out_only_when_the_list_or_its_options_change() {
        let (mut model, [beta, alpha], [zed, solo, amy, mid]) = listed();
        let mut options = ListOptions::default();
        let mut view = ListView::default();
        // `sections` itself checks the kept order against a fresh one on every call.
        let names = |view: &mut ListView, model: &ConnectionProfiles, options: &ListOptions| {
            let before = view.computed.0;
            let first = view.sections(model, options);
            for _ in 0..5 {
                assert!(Arc::ptr_eq(&first, &view.sections(model, options)));
            }
            let order: Vec<(Option<String>, Vec<String>)> = first
                .iter()
                .map(|section| {
                    assert_eq!(
                        section.group.map(|_| model.groups[section.group_index].id),
                        section.group
                    );
                    (
                        section
                            .group
                            .map(|_| model.groups[section.group_index].name.clone()),
                        section
                            .members
                            .iter()
                            .map(|index| model.profiles[*index].name.clone())
                            .collect(),
                    )
                })
                .collect();
            (view.computed.0 - before, order)
        };
        let section = |group: Option<&str>, members: &[&str]| {
            (
                group.map(str::to_owned),
                members
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            names(&mut view, &model, &options),
            (
                1,
                vec![
                    section(None, &["solo"]),
                    section(Some("Beta"), &["Zed", "amy"]),
                    section(Some("alpha"), &["Mid"]),
                ]
            )
        );
        assert_eq!(names(&mut view, &model, &options).0, 0, "nothing changed");

        // An option that orders the list.
        options.groups_first = true;
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[2], section(None, &["solo"]));
        options.sort = ListSort::Name;
        assert_eq!(
            names(&mut view, &model, &options),
            (
                1,
                vec![
                    section(Some("alpha"), &["Mid"]),
                    section(Some("Beta"), &["amy", "Zed"]),
                    section(None, &["solo"]),
                ]
            )
        );
        // One that does not.
        options.show_address = false;
        assert_eq!(names(&mut view, &model, &options).0, 0);

        // Added.
        let mut bob = draft("bob");
        bob.group = Some(beta);
        let bob = model.add_profile(bob).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(Some("Beta"), &["amy", "bob", "Zed"]));
        // Renamed.
        let mut renamed = model.profile(bob).unwrap().clone();
        renamed.name = "zoe".into();
        model.update_profile(renamed).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(Some("Beta"), &["amy", "Zed", "zoe"]));
        model.rename_group(beta, "Aardvark".into()).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[0], section(Some("Aardvark"), &["amy", "Zed", "zoe"]));
        // Moved to another group, and within the saved order.
        model.move_profile(bob, Some(alpha), usize::MAX).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(Some("alpha"), &["Mid", "zoe"]));
        options.sort = ListSort::Custom;
        assert_eq!(names(&mut view, &model, &options).0, 1);
        model.move_profile(bob, Some(alpha), 0).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(Some("alpha"), &["zoe", "Mid"]));
        model.move_group(alpha, 0).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[0], section(Some("alpha"), &["zoe", "Mid"]));
        // Removed.
        model.remove_profile(bob).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[0], section(Some("alpha"), &["Mid"]));
        let extra = model.add_group("Extra".into()).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[2], section(Some("Extra"), &[]));
        model.remove_group(extra).unwrap();
        assert_eq!(names(&mut view, &model, &options).0, 1);
        model.remove_group(alpha).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(
            order,
            vec![
                section(Some("Aardvark"), &["Zed", "amy"]),
                section(None, &["solo", "Mid"]),
            ]
        );
        model.duplicate_profile(solo).unwrap();
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(None, &["solo", "Mid", "solo copy"]));

        // Opened: Recently used follows each use, and only a use that reorders.
        options.sort = ListSort::Recent;
        assert_eq!(names(&mut view, &model, &options).0, 1);
        options.mark_used(mid, &model);
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[1], section(None, &["Mid", "solo", "solo copy"]));
        options.mark_used(amy, &model);
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[0], section(Some("Aardvark"), &["amy", "Zed"]));
        options.mark_used(zed, &model);
        let (computed, order) = names(&mut view, &model, &options);
        assert_eq!(computed, 1);
        assert_eq!(order[0], section(Some("Aardvark"), &["Zed", "amy"]));

        // Another set of saved connections of the same size, such as settings read
        // again, is not mistaken for the one the order was made from.
        let mut reloaded: ConnectionProfiles =
            serde_json::from_str(&serde_json::to_string(&model).unwrap()).unwrap();
        assert_eq!(names(&mut view, &reloaded, &options).0, 1);
        // An edit made in place is seen once it is marked.
        reloaded.profiles.swap(0, 1);
        reloaded.touch();
        assert_eq!(names(&mut view, &reloaded, &options).0, 1);
        // A copy holds the same connections until either changes.
        let copy = reloaded.clone();
        assert_eq!(names(&mut view, &copy, &options).0, 0);
        reloaded.remove_profile(zed).unwrap();
        assert_eq!(names(&mut view, &reloaded, &options).0, 1);
        assert_eq!(names(&mut view, &copy, &options).0, 1);
        assert_eq!(names(&mut view, &reloaded, &options).0, 1);
        // Failed edits change nothing.
        assert!(reloaded.remove_profile(ProfileId(9_999)).is_err());
        assert!(reloaded.rename_group(GroupId(9_999), "x".into()).is_err());
        assert!(reloaded.move_profile(mid, Some(GroupId(9_999)), 0).is_err());
        assert_eq!(names(&mut view, &reloaded, &options).0, 0);
    }

    #[test]
    fn list_view_searches_only_when_the_text_or_the_list_changes() {
        let (mut model, [beta, alpha], [zed, solo, amy, mid]) = listed();
        let empty = model.add_group("Empty beta".into()).unwrap();
        let mut view = ListView::default();
        let all = view.matches(&model, "");
        assert_eq!(all.profiles, [zed, solo, amy, mid].into_iter().collect());
        assert_eq!(all.groups, [beta, alpha, empty].into_iter().collect());
        for _ in 0..5 {
            assert!(Arc::ptr_eq(&all, &view.matches(&model, "")));
        }
        assert_eq!(view.computed.1, 1);
        let found = view.matches(&model, " BETA ");
        assert_eq!(found.profiles, [zed, amy].into_iter().collect());
        assert_eq!(found.groups, [beta, empty].into_iter().collect());
        assert!(Arc::ptr_eq(&found, &view.matches(&model, " BETA ")));
        assert_eq!(view.computed.1, 2);
        // A change to the saved connections is searched again.
        let mut renamed = model.profile(solo).unwrap().clone();
        renamed.name = "alphabeta".into();
        model.update_profile(renamed).unwrap();
        assert_eq!(
            view.matches(&model, " BETA ").profiles,
            [zed, solo, amy].into_iter().collect()
        );
        assert_eq!(view.computed.1, 3);
        model.rename_group(empty, "Empty".into()).unwrap();
        assert_eq!(
            view.matches(&model, " BETA ").groups,
            [beta].into_iter().collect()
        );
        assert_eq!(view.matches(&model, "nothing").profiles.len(), 0);
        assert_eq!(view.computed.1, 5);
        // The order is kept apart from the search.
        let options = ListOptions::default();
        view.sections(&model, &options);
        view.matches(&model, "z");
        view.sections(&model, &options);
        assert_eq!(view.computed.0, 1);
    }

    #[test]
    fn export_then_import_restores_groups_and_profiles_under_fresh_ids() {
        let (mut model, [beta, alpha], [zed, ..]) = listed();
        let mut redis = crate::redis_settings::Settings {
            sentinel: Some(Default::default()),
            ..Default::default()
        };
        redis.sentinel.as_mut().unwrap().remember_password = true;
        let mut cache = Profile::draft("Cache".into(), ConnectionKind::Redis(Box::new(redis)));
        cache.group = Some(alpha);
        cache.environment = "Production".into();
        cache.color = [1, 2, 3];
        cache.remember_password = true;
        model.add_profile(cache).unwrap();
        model
            .profiles
            .iter_mut()
            .find(|profile| profile.id == zed)
            .unwrap()
            .connection = ConnectionKind::Postgres(PostgresProfile {
            ssh: Some(SshOptions {
                host: "gateway.example".into(),
                user: "jump".into(),
                port: 2222,
                identity_file: Some("/keys/id_ed25519".into()),
                ..Default::default()
            }),
            ..Default::default()
        });
        let before = model.clone();
        let json = model.export_json(None).unwrap();
        assert_eq!(
            serde_json::to_string(&model).unwrap(),
            serde_json::to_string(&before).unwrap()
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["format"], EXPORT_FORMAT);
        assert_eq!(value["version"], EXPORT_VERSION);
        assert_eq!(value["groups"].as_array().unwrap().len(), 2);
        assert_eq!(value["profiles"].as_array().unwrap().len(), 5);
        assert!(
            !json.to_lowercase().contains("password"),
            "not even the keyring marker names a password"
        );

        // Another machine: its own IDs are taken, and it already has a group called Beta.
        let mut other = ConnectionProfiles::default();
        other.add_group("Unrelated".into()).unwrap();
        let existing_beta = other.add_group("Beta".into()).unwrap();
        other.add_profile(draft("Already here")).unwrap();
        let imported = other.import_json(&json).unwrap();
        assert_eq!(
            imported,
            Imported {
                added: 5,
                skipped: 0,
                needs_paths: vec!["Zed".into()],
            }
        );
        assert_eq!(
            other
                .groups
                .iter()
                .map(|group| group.name.as_str())
                .collect::<Vec<_>>(),
            ["Unrelated", "Beta", "alpha"],
            "the Beta group is merged, alpha is added"
        );
        let new_alpha = other.groups[2].id;
        let mut ids = HashSet::new();
        assert!(other.groups.iter().all(|group| ids.insert(group.id.0)));
        assert!(
            other
                .profiles
                .iter()
                .all(|profile| ids.insert(profile.id.0))
        );
        for (original, restored) in model.profiles.iter().zip(&other.profiles[1..]) {
            let mut expected = original.clone();
            expected.id = restored.id;
            expected.group = match original.group {
                Some(id) if id == beta => Some(existing_beta),
                Some(_) => Some(new_alpha),
                None => None,
            };
            // The differences besides IDs: no password is in this keyring yet, and
            // the other machine's key file is not this machine's.
            expected.remember_password = false;
            match &mut expected.connection {
                ConnectionKind::Redis(settings) => {
                    settings.sentinel.as_mut().unwrap().remember_password = false;
                }
                ConnectionKind::Postgres(settings) => {
                    if let Some(ssh) = &mut settings.ssh {
                        assert!(ssh.identity_file.take().is_some());
                        assert_eq!(ssh.host, "gateway.example");
                    }
                }
                _ => {}
            }
            assert_eq!(restored, &expected);
        }
        // A second import of the same file adds nothing, even after the key file
        // was chosen again on this machine.
        for profile in &mut other.profiles {
            if let ConnectionKind::Postgres(settings) = &mut profile.connection
                && let Some(ssh) = &mut settings.ssh
            {
                ssh.identity_file = Some("/home/me/.ssh/id_ed25519".into());
            }
        }
        let again = other.clone();
        assert_eq!(
            other.import_json(&json).unwrap(),
            Imported {
                added: 0,
                skipped: 5,
                needs_paths: Vec::new(),
            }
        );
        assert_eq!(
            serde_json::to_string(&other).unwrap(),
            serde_json::to_string(&again).unwrap()
        );
    }

    /// One saved profile for every connector whose settings can name a file that is
    /// run or used as a credential, with every such setting filled in. The second
    /// value says how many paths that is.
    fn machine_path_fixtures() -> Vec<(Profile, usize)> {
        let ssh = || {
            Some(SshOptions {
                host: "gateway.example".into(),
                user: "jump".into(),
                port: 2222,
                identity_file: Some("/machine/ssh/id_ed25519".into()),
                ..Default::default()
            })
        };
        let postgres = || PostgresProfile {
            ssh: ssh(),
            ..Default::default()
        };
        let mysql = || MysqlProfile {
            root_certificate: Some("/machine/tls/mysql-ca.pem".into()),
            ssh: ssh(),
            ..Default::default()
        };
        // Dameng names a schema where the other two name a database.
        let jdbc = |engine| crate::jdbc_connection::Settings {
            database: if engine == crate::jdbc_connection::Engine::Dameng {
                String::new()
            } else {
                "app".into()
            },
            username: "app".into(),
            java_path: "/machine/run/java".into(),
            driver_jar: "/machine/run/driver.jar".into(),
            bridge_jar: "/machine/run/bridge.jar".into(),
            ..crate::jdbc_connection::Settings::new(engine)
        };
        let pg = |engine| crate::pg_compatible::Settings {
            engine,
            connection: postgres(),
        };
        let mut fixtures = vec![
            ("PostgreSQL", ConnectionKind::Postgres(postgres()), 1),
            (
                "Redshift",
                ConnectionKind::PgCompatible(pg(crate::pg_compatible::Engine::Redshift)),
                1,
            ),
            (
                "CockroachDB",
                ConnectionKind::PgCompatible(pg(crate::pg_compatible::Engine::Cockroach)),
                1,
            ),
            (
                "Greenplum",
                ConnectionKind::PgCompatible(pg(crate::pg_compatible::Engine::Greenplum)),
                1,
            ),
            ("MySQL", ConnectionKind::Mysql(mysql()), 2),
            ("MariaDB", ConnectionKind::MariaDb(mysql()), 2),
            ("SingleStore", ConnectionKind::SingleStore(mysql()), 2),
            (
                "Redis",
                ConnectionKind::Redis(Box::new(crate::redis_settings::Settings {
                    ssh: ssh(),
                    root_certificate: Some("/machine/tls/redis-ca.pem".into()),
                    client_certificate: Some("/machine/tls/redis-client.pem".into()),
                    client_key: Some("/machine/tls/redis-client.key".into()),
                    sentinel: Some(crate::redis_settings::Sentinel {
                        root_certificate: Some("/machine/tls/sentinel-ca.pem".into()),
                        client_certificate: Some("/machine/tls/sentinel-client.pem".into()),
                        client_key: Some("/machine/tls/sentinel-client.key".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                })),
                7,
            ),
            (
                "SQL Server",
                ConnectionKind::SqlServer(crate::sqlserver_connection::Settings {
                    username: "sa".into(),
                    root_certificate: Some("/machine/tls/mssql-ca.pem".into()),
                    ..Default::default()
                }),
                1,
            ),
            (
                "Cassandra",
                ConnectionKind::Cassandra(crate::cassandra_connection::Settings {
                    keyspace: "app".into(),
                    ca_file: "/machine/tls/cassandra-ca.pem".into(),
                    ..Default::default()
                }),
                1,
            ),
            (
                "Oracle",
                ConnectionKind::Jdbc(jdbc(crate::jdbc_connection::Engine::Oracle)),
                3,
            ),
            (
                "Vertica",
                ConnectionKind::Jdbc(jdbc(crate::jdbc_connection::Engine::Vertica)),
                3,
            ),
            (
                "Dameng",
                ConnectionKind::Jdbc(jdbc(crate::jdbc_connection::Engine::Dameng)),
                3,
            ),
            (
                "MongoDB",
                ConnectionKind::Document(crate::document_connection::Settings {
                    endpoint: "mongodb://db.example:27017/?tls=true&tlsCAFile=/machine/tls/mongo-ca.pem&replicaSet=rs0&TLSCertificateKeyFile=/machine/tls/mongo-client.pem".into(),
                    ..crate::document_connection::Settings::for_engine(
                        crate::document_connection::Engine::MongoDb,
                    )
                }),
                2,
            ),
        ]
        .into_iter()
        .map(|(name, connection, paths)| (Profile::draft(name.into(), connection), paths))
        .collect::<Vec<_>>();
        for (profile, _) in &mut fixtures {
            profile.validate().unwrap_or_else(|error| {
                panic!("{} fixture must be a valid profile: {error}", profile.name)
            });
        }
        fixtures
    }

    #[test]
    fn import_clears_every_path_that_names_a_program_or_credential_on_this_machine() {
        let fixtures = machine_path_fixtures();
        for (profile, paths) in &fixtures {
            let json = serde_json::to_string(profile).unwrap();
            assert_eq!(
                json.matches("/machine/").count(),
                *paths,
                "{}: the fixture fills in every such path",
                profile.name
            );
            let mut cleared = profile.connection.clone();
            assert!(cleared.clear_machine_paths(), "{}", profile.name);
            assert!(
                !serde_json::to_string(&cleared)
                    .unwrap()
                    .contains("/machine/"),
                "{}: a path survived",
                profile.name
            );
            assert!(
                !cleared.clear_machine_paths(),
                "{}: nothing is left to clear",
                profile.name
            );
            assert!(
                cleared.validate().is_ok(),
                "{}: still a valid connection",
                profile.name
            );
        }
        // Everything but the paths is kept, field for field.
        let ConnectionKind::Redis(before) = &fixtures[7].0.connection else {
            panic!("Redis fixture")
        };
        let mut after = fixtures[7].0.connection.clone();
        after.clear_machine_paths();
        let ConnectionKind::Redis(after) = after else {
            panic!("Redis fixture")
        };
        let mut expected = before.as_ref().clone();
        expected.ssh.as_mut().unwrap().identity_file = None;
        expected.root_certificate = None;
        expected.client_certificate = None;
        expected.client_key = None;
        let sentinel = expected.sentinel.as_mut().unwrap();
        sentinel.root_certificate = None;
        sentinel.client_certificate = None;
        sentinel.client_key = None;
        assert_eq!(*after, expected);
        let mut mongo = fixtures[13].0.connection.clone();
        mongo.clear_machine_paths();
        let ConnectionKind::Document(mongo) = mongo else {
            panic!("MongoDB fixture")
        };
        assert_eq!(
            mongo.endpoint,
            "mongodb://db.example:27017/?tls=true&replicaSet=rs0"
        );

        // Through a whole export and import, into another installation.
        let mut source: ConnectionProfiles = serde_json::from_value(serde_json::json!({
            "profiles": fixtures.iter().map(|(profile, _)| profile).collect::<Vec<_>>(),
        }))
        .unwrap();
        let sqlite = source
            .add_profile(Profile::draft(
                "SQLite".into(),
                ConnectionKind::SQLite {
                    path: "/machine/data/app.sqlite".into(),
                },
            ))
            .unwrap();
        let duck = source
            .add_profile(Profile::draft(
                "DuckDB".into(),
                ConnectionKind::DuckDb(crate::duckdb_connection::Settings {
                    path: "/machine/data/app.duckdb".into(),
                    ..Default::default()
                }),
            ))
            .unwrap();
        source.add_profile(draft("No paths")).unwrap();
        let json = source.export_json(None).unwrap();
        let mut target = ConnectionProfiles::default();
        let imported = target.import_json(&json).unwrap();
        assert_eq!(imported.added, fixtures.len() + 3);
        assert_eq!(imported.skipped, 0);
        assert_eq!(
            imported.needs_paths,
            fixtures
                .iter()
                .map(|(profile, _)| profile.name.clone())
                .collect::<Vec<_>>(),
            "database files and connections without paths do not count"
        );
        let kept = serde_json::to_string(&target).unwrap();
        assert_eq!(
            kept.matches("/machine/").count(),
            2,
            "only the two database files remain"
        );
        for id in [sqlite, duck] {
            let name = &source.profile(id).unwrap().name;
            let restored = target
                .profiles
                .iter()
                .find(|profile| &profile.name == name)
                .unwrap();
            assert_eq!(restored.connection, source.profile(id).unwrap().connection);
        }
        assert!(
            target
                .profiles
                .iter()
                .all(|profile| profile.validate().is_ok())
        );
    }

    #[test]
    fn mongodb_uri_passwords_are_left_out_of_exports_and_imports() {
        let mut model = ConnectionProfiles::default();
        let mongo = |endpoint: &str| {
            Profile::draft(
                "Mongo".into(),
                ConnectionKind::Document(crate::document_connection::Settings {
                    endpoint: endpoint.into(),
                    ..crate::document_connection::Settings::for_engine(
                        crate::document_connection::Engine::MongoDb,
                    )
                }),
            )
        };
        let secret = "mongodb://db.example/?tls=true&proxyHost=proxy.example&proxyPassword=PROXY_SECRET&tlsCertificateKeyFilePassword=KEY_SECRET";
        model.add_profile(mongo(secret)).unwrap();
        let json = model.export_json(None).unwrap();
        assert!(!json.contains("PROXY_SECRET") && !json.contains("KEY_SECRET"));
        assert!(!json.to_lowercase().contains("password"));
        assert!(json.contains("mongodb://db.example/?tls=true&proxyHost=proxy.example"));
        // Exporting leaves the saved connection as it was.
        let ConnectionKind::Document(saved) = &model.profiles[0].connection else {
            panic!()
        };
        assert_eq!(saved.endpoint, secret);

        // A file written by hand cannot bring one in either.
        let file = serde_json::json!({
            "format": EXPORT_FORMAT,
            "version": EXPORT_VERSION,
            "profiles": [mongo(secret)],
        })
        .to_string();
        let mut target = ConnectionProfiles::default();
        let imported = target.import_json(&file).unwrap();
        assert_eq!(imported.added, 1);
        assert!(imported.needs_paths.is_empty(), "a password is not a path");
        assert!(!serde_json::to_string(&target).unwrap().contains("SECRET"));

        let mut plain = "mongodb://db.example/app".to_owned();
        assert!(!strip_uri_options(&mut plain, |_| true));
        assert_eq!(plain, "mongodb://db.example/app");
        let mut only = "mongodb://db.example/?tlsCAFile=/x".to_owned();
        assert!(strip_uri_options(&mut only, |option| option == "tlscafile"));
        assert_eq!(only, "mongodb://db.example/");
    }

    #[test]
    fn import_parses_without_the_saved_connections_and_merges_duplicates_once() {
        let (model, ..) = listed();
        let json = model.export_json(None).unwrap();
        // Parsing needs no saved state, so it can run on the thread that read the file.
        fn sendable<T: Send + 'static>(_: &T) {}
        let file = ImportFile::parse(&json).unwrap();
        sendable(&file);
        assert_eq!(file.groups.len(), 2);
        assert_eq!(file.profiles.len(), 4);
        for bad in ["", "[]", "{\"format\":\"other\",\"version\":1}"] {
            assert!(ImportFile::parse(bad).is_err(), "{bad}");
        }
        // An entry that is not a valid connection rejects the whole file.
        let mut invalid: serde_json::Value = serde_json::from_str(&json).unwrap();
        invalid["profiles"][1]["name"] = "  ".into();
        assert!(ImportFile::parse(&invalid.to_string()).is_err());
        let mut invalid: serde_json::Value = serde_json::from_str(&json).unwrap();
        invalid["groups"][0]["name"] = "".into();
        assert!(ImportFile::parse(&invalid.to_string()).is_err());

        // The same entry twice in one file is added once.
        let mut doubled: serde_json::Value = serde_json::from_str(&json).unwrap();
        let first = doubled["profiles"][0].clone();
        doubled["profiles"].as_array_mut().unwrap().push(first);
        let mut target = ConnectionProfiles::default();
        let before = target.revision;
        let imported = target.import(ImportFile::parse(&doubled.to_string()).unwrap());
        assert_eq!((imported.added, imported.skipped), (4, 1));
        assert_ne!(target.revision, before, "a cached list refreshes");
        let mut ids = HashSet::new();
        assert!(
            target
                .groups
                .iter()
                .map(|group| group.id.0)
                .chain(target.profiles.iter().map(|profile| profile.id.0))
                .all(|id| id != 0 && ids.insert(id))
        );
        // IDs keep being allocated past the imported ones.
        let next = target.add_profile(draft("After import")).unwrap();
        assert!(ids.insert(next.0));
    }

    #[test]
    fn group_export_holds_only_that_group_and_bad_files_change_nothing() {
        let (mut model, [beta, _], _) = listed();
        let json = model.export_json(Some(beta)).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["groups"].as_array().unwrap().len(), 1);
        assert_eq!(value["groups"][0]["name"], "Beta");
        let names: Vec<_> = value["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|profile| profile["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Zed", "amy"], "saved order");
        assert!(model.export_json(Some(GroupId(9_999))).is_err());

        let before = serde_json::to_string(&model).unwrap();
        let newer = json.replace("\"version\": 1", "\"version\": 2");
        assert_ne!(newer, json);
        let mut invalid: serde_json::Value = serde_json::from_str(&json).unwrap();
        invalid["profiles"][1]["name"] = "".into();
        for bad in [
            "",
            "not json",
            "{}",
            r#"{"format":"something-else","version":1,"groups":[],"profiles":[]}"#,
            r#"{"Driver":"PostgreSQL","ConnectionName":"TablePlus export"}"#,
            newer.as_str(),
            // The first profile is valid, the second is not: neither is added.
            invalid.to_string().as_str(),
        ] {
            assert!(model.import_json(bad).is_err(), "{bad}");
            assert_eq!(serde_json::to_string(&model).unwrap(), before, "{bad}");
        }
        // A profile whose group is missing from the file lands outside any group.
        let mut orphan: serde_json::Value = serde_json::from_str(&json).unwrap();
        orphan["groups"] = serde_json::json!([]);
        orphan["profiles"].as_array_mut().unwrap().truncate(1);
        assert_eq!(
            model.import_json(&orphan.to_string()).unwrap(),
            Imported {
                added: 1,
                skipped: 0,
                needs_paths: Vec::new(),
            }
        );
        assert_eq!(model.profiles.last().unwrap().group, None);
        assert_eq!(model.groups.len(), 2);
    }
}

#[cfg(test)]
mod mysql_profile_tests {
    use super::*;
    #[test]
    fn mysql_profile_roundtrip_never_retains_credentials() {
        let config = crate::connection::MysqlConfig {
            host: "db.example.test".into(),
            port: 3307,
            database: "metrics".into(),
            user: "reader".into(),
            password: "PRIVATE_PASSWORD_SENTINEL".into(),
            root_certificate: Some("/certs/company.pem".into()),
            ..Default::default()
        };
        let profile = MysqlProfile::from(&config);
        let json = serde_json::to_string(&profile).unwrap();
        assert!(!json.contains("password") && !json.contains(&config.password));
        assert!(!format!("{profile:?}").contains(&config.password));
        let restored: MysqlProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, profile);
        assert!(restored.validate().is_ok());
    }
    #[test]
    fn mysql_ssh_profile_restores_destination_without_credentials() {
        let profile = MysqlProfile {
            host: "db.internal".into(),
            port: 3307,
            ssh: Some(SshOptions {
                ignore_config: false,
                host: "gateway".into(),
                user: "ssh-user".into(),
                identity_file: Some("/keys/client".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let config = profile.with_password("SESSION_SECRET".into());
        let ssh = config.ssh.as_ref().unwrap();
        assert_eq!((&ssh.remote_host, ssh.remote_port), (&profile.host, 3307));
        assert_eq!(ssh.host, "gateway");
        assert_eq!(ssh.port, 0);
        assert!(ssh.known_hosts_file.is_none() && ssh.config_file.is_none());
        assert_eq!(MysqlProfile::from(&config), profile);
        let json = serde_json::to_string(&profile).unwrap();
        assert!(!json.contains("SESSION_SECRET"));
        assert_eq!(
            serde_json::from_str::<MysqlProfile>(&json).unwrap(),
            profile
        );
        assert!(profile.validate().is_ok());
        let mut invalid = profile;
        invalid.ssh.as_mut().unwrap().host.clear();
        assert!(invalid.validate().unwrap_err().contains("SSH host"));
    }
    #[test]
    fn mysql_gateway_search_finds_profiles_without_matching_private_key_paths() {
        let mut model = ConnectionProfiles::default();
        let config = MysqlProfile {
            host: "db.internal".into(),
            database: "warehouse".into(),
            ssh: Some(SshOptions {
                ignore_config: false,
                host: "gateway.example.test".into(),
                user: "jump-user".into(),
                port: 2222,
                identity_file: Some("/private/key-sentinel".into()),
            }),
            ..Default::default()
        };
        let mysql = model
            .add_profile(Profile::draft(
                "Orders".into(),
                ConnectionKind::Mysql(config.clone()),
            ))
            .unwrap();
        let maria = model
            .add_profile(Profile::draft(
                "Reporting".into(),
                ConnectionKind::MariaDb(config),
            ))
            .unwrap();
        let direct = model
            .add_profile(Profile::draft(
                "Direct".into(),
                ConnectionKind::Mysql(MysqlProfile::default()),
            ))
            .unwrap();
        for query in [
            " GATEWAY.EXAMPLE ",
            "JUMP-USER",
            "2222",
            "DB.INTERNAL",
            "WAREHOUSE",
        ] {
            assert_eq!(
                model.matching_profiles(query),
                vec![mysql, maria],
                "{query}"
            );
        }
        assert!(model.matching_profiles("key-sentinel").is_empty());
        assert_eq!(model.matching_profiles(""), vec![mysql, maria, direct]);
        assert_eq!(model.matching_profiles("MariaDB"), vec![maria]);
    }

    #[test]
    fn mysql_profile_defaults_and_validation_allow_database_selection_later() {
        let mut profile: MysqlProfile = serde_json::from_str("{}").unwrap();
        assert!(profile.tls);
        assert_eq!(profile.port, 3306);
        assert!(profile.database.is_empty());
        assert!(profile.validate().is_ok());
        profile.port = 0;
        assert!(profile.validate().is_err());
        profile.port = 3306;
        profile.connect_timeout = std::time::Duration::ZERO;
        assert!(profile.validate().is_err());
        profile.connect_timeout = std::time::Duration::from_secs(5);
        profile.read_timeout = std::time::Duration::ZERO;
        assert!(profile.validate().is_err());
        profile.read_timeout = std::time::Duration::from_secs(120);
        profile.root_certificate = Some(PathBuf::new());
        assert!(profile.validate().is_err());
        profile.root_certificate = None;
        profile.host = "  ".into();
        assert!(profile.validate().is_err());
    }
}
