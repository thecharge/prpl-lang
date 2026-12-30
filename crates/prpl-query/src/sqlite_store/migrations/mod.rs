//! Backend-agnostic rolling graph-to-graph schema migration engine.
//!
//! Decouples migration orchestration (`MigrationRegistry`, `MigrationPolicy`,
//! `run_migrations_on_backend`) from storage via `MigrationBackend` and
//! `MigrationExecutor`, with a thin `SqliteMigrationBackend` adapter.

mod sqlite_backend;

pub(super) use sqlite_backend::set_user_version_sql;
pub use sqlite_backend::{
    SqliteMigrationBackend, migrate_db_at, read_user_version, run_migrations,
    run_migrations_with_policy,
};

use prpl_constants::graph::SQLITE_BUSY_TIMEOUT_MS;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;

/// Schema version of an uninitialized graph store (`0`).
pub const INITIAL_SCHEMA_VERSION: u32 = 0;
/// Base 3-table `UUIDv7` hypergraph schema version.
pub const BASE_GRAPH_SCHEMA_VERSION: u32 = 1;
/// Current canonical hypergraph schema version (covering vector index + audit ledger).
pub const CURRENT_GRAPH_SCHEMA_VERSION: u32 = 2;
/// Global PRPL language release version tied to migrations and snapshots.
pub const CURRENT_PRPL_LANG_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Default fail-closed behavior when opening a store with a future schema version.
pub const DEFAULT_FAIL_ON_FUTURE_VERSION: bool = true;
/// Default behavior for recording applied migrations in the audit ledger.
pub const DEFAULT_RECORD_AUDIT_LEDGER: bool = true;
/// Name of the v1 base hypergraph schema migration.
pub const MIGRATION_V1_NAME: &str = "v1_base_hypergraph_schema";
/// Name of the v2 covering vector index and audit ledger migration.
pub const MIGRATION_V2_NAME: &str = "v2_covering_vector_index_and_ledger";

const NEXT_VERSION_STEP: u32 = 1;

pub(super) const SQL_V1_SCHEMA_DDL: &str = "\
CREATE TABLE IF NOT EXISTS nodes (id TEXT PRIMARY KEY, key BLOB UNIQUE NOT NULL);
CREATE TABLE IF NOT EXISTS edges (id TEXT PRIMARY KEY, samples INTEGER NOT NULL, total_ns INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS incidence (edge_id TEXT NOT NULL, node_id TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY (edge_id, position));
CREATE INDEX IF NOT EXISTS incidence_by_node_pos ON incidence(node_id, position, edge_id);
CREATE TABLE IF NOT EXISTS node_vectors (node_id TEXT NOT NULL, vec_kind TEXT NOT NULL, dim INTEGER NOT NULL, qvec BLOB NOT NULL, body_t2_hash TEXT NOT NULL DEFAULT '', PRIMARY KEY (node_id, vec_kind));
CREATE INDEX IF NOT EXISTS idx_node_vectors_t2 ON node_vectors(body_t2_hash);
CREATE TABLE IF NOT EXISTS graph_snapshots (snap_id TEXT PRIMARY KEY, created_at TEXT NOT NULL, edges_json TEXT NOT NULL, vectors_json TEXT NOT NULL, git_commit TEXT NOT NULL DEFAULT '', compiler_digest TEXT NOT NULL DEFAULT '', schema_version INTEGER NOT NULL DEFAULT 1, index_digest TEXT NOT NULL DEFAULT '', merkle_root TEXT NOT NULL DEFAULT '');";

pub(super) const SQL_V2_MIGRATION_DDL: &str = "\
DROP INDEX IF EXISTS incidence_by_node;
CREATE INDEX IF NOT EXISTS incidence_by_node_pos ON incidence(node_id, position, edge_id);
CREATE INDEX IF NOT EXISTS idx_node_vectors_kind_node ON node_vectors(vec_kind, node_id);";

pub(super) const SQL_LEDGER_TABLE_DDL: &str = "\
CREATE TABLE IF NOT EXISTS graph_migrations (version INTEGER PRIMARY KEY, lang_version TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, applied_at_ns INTEGER NOT NULL, schema_sha256 TEXT NOT NULL);";

/// Classification of a migration step for rolling vs one-off upgrades.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum MigrationKind {
    /// Step-by-step online-compatible rolling schema evolution.
    Rolling,
    /// One-off structural bootstrap or breaking cutover.
    OneOff,
}

impl MigrationKind {
    /// Canonical lowercase label stored in the migration ledger.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rolling => "rolling",
            Self::OneOff => "one_off",
        }
    }
}

/// TOML-deserializable policy governing schema migration execution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct MigrationPolicy {
    /// Reject stores whose schema version exceeds the registry target.
    pub fail_on_future_version: bool,
    /// Record each applied migration in the audit ledger.
    pub record_audit_ledger: bool,
    /// Busy timeout in milliseconds when opening a store by path.
    pub busy_timeout_ms: u64,
}

impl Default for MigrationPolicy {
    fn default() -> Self {
        Self {
            fail_on_future_version: DEFAULT_FAIL_ON_FUTURE_VERSION,
            record_audit_ledger: DEFAULT_RECORD_AUDIT_LEDGER,
            busy_timeout_ms: SQLITE_BUSY_TIMEOUT_MS,
        }
    }
}

impl MigrationPolicy {
    /// Parse a `MigrationPolicy` from a TOML string, filling omitted fields with defaults.
    pub fn from_toml_str(raw: &str) -> io::Result<Self> {
        toml::from_str(raw).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }

    /// Builder override for fail-closed future-version rejection.
    #[must_use]
    pub const fn with_fail_on_future_version(mut self, enabled: bool) -> Self {
        self.fail_on_future_version = enabled;
        self
    }

    /// Builder override for audit ledger recording.
    #[must_use]
    pub const fn with_record_audit_ledger(mut self, enabled: bool) -> Self {
        self.record_audit_ledger = enabled;
        self
    }
}

/// Backend-agnostic command executor passed to each `GraphMigration` step.
pub trait MigrationExecutor {
    /// Execute a DDL/DML statement batch on the active backend transaction.
    fn execute_batch(&mut self, script: &str) -> io::Result<()>;
    /// Ensure optional `graph_snapshots` metadata columns exist on legacy stores.
    fn ensure_snapshot_columns(&mut self) -> io::Result<()>;
}

/// Extensible, backend-agnostic rolling schema migration step.
pub trait GraphMigration: Send + Sync {
    /// Target schema version produced by this migration (must be `>= 1`).
    fn version(&self) -> u32;
    /// Global PRPL language version introducing this migration.
    fn lang_version(&self) -> &'static str;
    /// Whether this migration is a rolling upgrade or one-off cutover.
    fn kind(&self) -> MigrationKind;
    /// Stable human-readable identifier recorded in the migration ledger.
    fn name(&self) -> &'static str;
    /// Apply DDL/DML transformations via the backend-agnostic executor.
    fn apply(&self, exec: &mut dyn MigrationExecutor) -> io::Result<()>;
}

/// Backend-agnostic storage contract for reading/advancing graph schema versions.
pub trait MigrationBackend {
    /// Read the current persisted schema version (`0` when uninitialized).
    fn schema_version(&self) -> io::Result<u32>;
    /// Atomically apply one migration, optionally record ledger, and bump version.
    fn apply_atomic(
        &mut self,
        migration: &dyn GraphMigration,
        record_ledger: bool,
    ) -> io::Result<()>;
}

/// Ordered registry of versioned rolling graph schema migrations.
pub struct MigrationRegistry {
    migrations: BTreeMap<u32, Box<dyn GraphMigration>>,
}

impl MigrationRegistry {
    /// Create an empty migration registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            migrations: BTreeMap::new(),
        }
    }

    /// Create the standard PRPL hypergraph migration registry (`v1` -> `v2`).
    #[must_use]
    pub fn default_registry() -> Self {
        let mut reg = Self::new();
        let _ = reg.register(Box::new(V1BaseSchemaMigration));
        let _ = reg.register(Box::new(V2CoveringIndexAndLedgerMigration));
        reg
    }

    /// Register a migration step, rejecting version `0` or duplicate version numbers.
    pub fn register(&mut self, migration: Box<dyn GraphMigration>) -> io::Result<()> {
        let ver = migration.version();
        if ver == INITIAL_SCHEMA_VERSION {
            return Err(migration_err(
                io::ErrorKind::InvalidInput,
                "migration version must be >= 1",
            ));
        }
        if self.migrations.contains_key(&ver) {
            return Err(migration_err(
                io::ErrorKind::AlreadyExists,
                format!("duplicate migration registered for schema version {ver}"),
            ));
        }
        self.migrations.insert(ver, migration);
        Ok(())
    }

    /// Highest schema version registered in this registry.
    #[must_use]
    pub fn target_version(&self) -> u32 {
        self.migrations
            .keys()
            .next_back()
            .copied()
            .unwrap_or(INITIAL_SCHEMA_VERSION)
    }
}

impl Default for MigrationRegistry {
    fn default() -> Self {
        Self::default_registry()
    }
}

/// Audit summary returned by `run_migrations_on_backend` and `run_migrations`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationReport {
    /// Schema version observed before migration started.
    pub from_version: u32,
    /// Schema version after migration completed.
    pub to_version: u32,
    /// Global PRPL language version active when migration ran.
    pub lang_version: String,
    /// Ordered names of migrations applied during this invocation.
    pub applied: Vec<String>,
    /// `true` when migrating from an uninitialized store (`version == 0`).
    pub clean_sheet: bool,
}

/// Run rolling step-by-step migrations on any `MigrationBackend` under `policy`.
pub fn run_migrations_on_backend<B: MigrationBackend>(
    backend: &mut B,
    registry: &MigrationRegistry,
    policy: &MigrationPolicy,
) -> io::Result<MigrationReport> {
    let current = backend.schema_version()?;
    let target = registry.target_version();
    if current > target {
        if policy.fail_on_future_version {
            return Err(migration_err(
                io::ErrorKind::InvalidData,
                format!(
                    "database schema version {current} is newer than supported version {target}; upgrade PRPL before opening this graph"
                ),
            ));
        }
        return Ok(noop_report(current));
    }
    if current == target {
        return Ok(noop_report(current));
    }
    let clean_sheet = current == INITIAL_SCHEMA_VERSION;
    let mut applied = Vec::new();
    let mut latest = current;
    let start_ver = current.saturating_add(NEXT_VERSION_STEP);
    for (&ver, migration) in registry.migrations.range(start_ver..=target) {
        backend.apply_atomic(migration.as_ref(), policy.record_audit_ledger)?;
        applied.push(migration.name().to_string());
        latest = ver;
    }
    Ok(MigrationReport {
        from_version: current,
        to_version: latest,
        lang_version: CURRENT_PRPL_LANG_VERSION.to_string(),
        applied,
        clean_sheet,
    })
}

fn migration_err(kind: io::ErrorKind, msg: impl Into<String>) -> io::Error {
    io::Error::new(kind, msg.into())
}

fn noop_report(version: u32) -> MigrationReport {
    MigrationReport {
        from_version: version,
        to_version: version,
        lang_version: CURRENT_PRPL_LANG_VERSION.to_string(),
        applied: Vec::new(),
        clean_sheet: false,
    }
}

struct V1BaseSchemaMigration;
impl GraphMigration for V1BaseSchemaMigration {
    fn version(&self) -> u32 {
        BASE_GRAPH_SCHEMA_VERSION
    }
    fn lang_version(&self) -> &'static str {
        CURRENT_PRPL_LANG_VERSION
    }
    fn kind(&self) -> MigrationKind {
        MigrationKind::OneOff
    }
    fn name(&self) -> &'static str {
        MIGRATION_V1_NAME
    }
    fn apply(&self, exec: &mut dyn MigrationExecutor) -> io::Result<()> {
        exec.execute_batch(SQL_V1_SCHEMA_DDL)
    }
}

struct V2CoveringIndexAndLedgerMigration;
impl GraphMigration for V2CoveringIndexAndLedgerMigration {
    fn version(&self) -> u32 {
        CURRENT_GRAPH_SCHEMA_VERSION
    }
    fn lang_version(&self) -> &'static str {
        CURRENT_PRPL_LANG_VERSION
    }
    fn kind(&self) -> MigrationKind {
        MigrationKind::Rolling
    }
    fn name(&self) -> &'static str {
        MIGRATION_V2_NAME
    }
    fn apply(&self, exec: &mut dyn MigrationExecutor) -> io::Result<()> {
        exec.execute_batch(SQL_V1_SCHEMA_DDL)?;
        exec.execute_batch(SQL_V2_MIGRATION_DDL)?;
        exec.ensure_snapshot_columns()?;
        exec.execute_batch(SQL_LEDGER_TABLE_DDL)
    }
}
