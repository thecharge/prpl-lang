//! Thin `SQLite` adapter implementing `MigrationBackend` and `MigrationExecutor`.

use super::{
    GraphMigration, MigrationBackend, MigrationExecutor, MigrationPolicy, MigrationRegistry,
    MigrationReport, SQL_LEDGER_TABLE_DDL, run_migrations_on_backend,
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const COL_PRAGMA_VALUE: usize = 0;
const COL_TABLE_INFO_NAME: usize = 1;
const COL_MASTER_TYPE: usize = 0;
const COL_MASTER_NAME: usize = 1;
const COL_MASTER_SQL: usize = 2;

const SQL_READ_USER_VERSION: &str = "PRAGMA user_version";
const SQL_TABLE_INFO_SNAPSHOTS: &str = "PRAGMA table_info(graph_snapshots)";
const SQL_SCHEMA_OBJECTS: &str = "SELECT type, name, COALESCE(sql, '') FROM sqlite_master \
     WHERE name NOT LIKE 'sqlite_%' ORDER BY type ASC, name ASC";
const SQL_UPSERT_LEDGER: &str = "INSERT OR REPLACE INTO graph_migrations\
     (version, lang_version, kind, name, applied_at_ns, schema_sha256) \
     VALUES(?1, ?2, ?3, ?4, ?5, ?6)";

const SNAPSHOT_COLUMN_PATCHES: &[(&str, &str)] = &[
    (
        "git_commit",
        "ALTER TABLE graph_snapshots ADD COLUMN git_commit TEXT NOT NULL DEFAULT ''",
    ),
    (
        "compiler_digest",
        "ALTER TABLE graph_snapshots ADD COLUMN compiler_digest TEXT NOT NULL DEFAULT ''",
    ),
    (
        "schema_version",
        "ALTER TABLE graph_snapshots ADD COLUMN schema_version INTEGER NOT NULL DEFAULT 1",
    ),
    (
        "index_digest",
        "ALTER TABLE graph_snapshots ADD COLUMN index_digest TEXT NOT NULL DEFAULT ''",
    ),
    (
        "merkle_root",
        "ALTER TABLE graph_snapshots ADD COLUMN merkle_root TEXT NOT NULL DEFAULT ''",
    ),
];

/// Thin `SQLite` adapter implementing `MigrationBackend`.
pub struct SqliteMigrationBackend<'a> {
    conn: &'a mut Connection,
}

impl<'a> SqliteMigrationBackend<'a> {
    /// Wrap a mutable `rusqlite::Connection` as a `MigrationBackend`.
    #[must_use]
    pub fn new(conn: &'a mut Connection) -> Self {
        Self { conn }
    }
}

impl MigrationBackend for SqliteMigrationBackend<'_> {
    fn schema_version(&self) -> io::Result<u32> {
        read_user_version(self.conn)
    }

    fn apply_atomic(
        &mut self,
        migration: &dyn GraphMigration,
        record_ledger: bool,
    ) -> io::Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite_err)?;
        let mut exec = SqliteMigrationExecutor { tx: &tx };
        migration.apply(&mut exec)?;
        if record_ledger {
            tx.execute_batch(SQL_LEDGER_TABLE_DDL).map_err(sqlite_err)?;
            let sha = compute_schema_sha256(&tx)?;
            tx.execute(
                SQL_UPSERT_LEDGER,
                params![
                    i64::from(migration.version()),
                    migration.lang_version(),
                    migration.kind().as_str(),
                    migration.name(),
                    current_unix_ns(),
                    sha
                ],
            )
            .map_err(sqlite_err)?;
        }
        tx.execute_batch(&set_user_version_sql(migration.version()))
            .map_err(sqlite_err)?;
        tx.commit().map_err(sqlite_err)
    }
}

struct SqliteMigrationExecutor<'a, 'b> {
    tx: &'a Transaction<'b>,
}

impl MigrationExecutor for SqliteMigrationExecutor<'_, '_> {
    fn execute_batch(&mut self, script: &str) -> io::Result<()> {
        self.tx.execute_batch(script).map_err(sqlite_err)
    }

    fn ensure_snapshot_columns(&mut self) -> io::Result<()> {
        let mut stmt = self
            .tx
            .prepare(SQL_TABLE_INFO_SNAPSHOTS)
            .map_err(sqlite_err)?;
        let existing: BTreeSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(COL_TABLE_INFO_NAME))
            .map_err(sqlite_err)?
            .collect::<Result<_, _>>()
            .map_err(sqlite_err)?;
        if existing.is_empty() {
            return Ok(());
        }
        for &(col, sql) in SNAPSHOT_COLUMN_PATCHES {
            if !existing.contains(col) {
                self.tx.execute(sql, []).map_err(sqlite_err)?;
            }
        }
        Ok(())
    }
}

/// Build the `PRAGMA user_version` setter statement for a target schema version.
#[must_use]
pub(in crate::sqlite_store) fn set_user_version_sql(version: u32) -> String {
    format!("PRAGMA user_version = {version};")
}

/// Read the current `PRAGMA user_version` from a `SQLite` connection.
pub fn read_user_version(conn: &Connection) -> io::Result<u32> {
    let raw: i64 = conn
        .query_row(SQL_READ_USER_VERSION, [], |row| row.get(COL_PRAGMA_VALUE))
        .map_err(sqlite_err)?;
    u32::try_from(raw).map_err(|_| {
        super::migration_err(
            io::ErrorKind::InvalidData,
            format!("negative or out-of-range PRAGMA user_version: {raw}"),
        )
    })
}

/// Run all pending migrations on a `SQLite` connection using default policy.
pub fn run_migrations(
    conn: &mut Connection,
    registry: &MigrationRegistry,
) -> io::Result<MigrationReport> {
    run_migrations_with_policy(conn, registry, &MigrationPolicy::default())
}

/// Run all pending migrations on a `SQLite` connection under an explicit `policy`.
pub fn run_migrations_with_policy(
    conn: &mut Connection,
    registry: &MigrationRegistry,
    policy: &MigrationPolicy,
) -> io::Result<MigrationReport> {
    let mut backend = SqliteMigrationBackend::new(conn);
    run_migrations_on_backend(&mut backend, registry, policy)
}

/// Open a `SQLite` hypergraph file directly and run default rolling migrations.
pub fn migrate_db_at(db_path: &Path) -> io::Result<MigrationReport> {
    let policy = MigrationPolicy::default();
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut conn = Connection::open(db_path).map_err(sqlite_err)?;
    conn.busy_timeout(Duration::from_millis(policy.busy_timeout_ms))
        .map_err(sqlite_err)?;
    run_migrations_with_policy(&mut conn, &MigrationRegistry::default_registry(), &policy)
}

fn compute_schema_sha256(tx: &Transaction<'_>) -> io::Result<String> {
    let mut stmt = tx.prepare(SQL_SCHEMA_OBJECTS).map_err(sqlite_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(COL_MASTER_TYPE)?,
                r.get::<_, String>(COL_MASTER_NAME)?,
                r.get::<_, String>(COL_MASTER_SQL)?,
            ))
        })
        .map_err(sqlite_err)?;
    let mut hasher = Sha256::new();
    for row in rows {
        let (kind, name, sql) = row.map_err(sqlite_err)?;
        hasher.update(format!("{kind}:{name}:{sql}\n").as_bytes());
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn current_unix_ns() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(dur.as_nanos()).unwrap_or(i64::MAX)
}

#[allow(clippy::needless_pass_by_value)]
fn sqlite_err(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}
