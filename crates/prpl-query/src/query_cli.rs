//! Built-in read-only SQL/HQL query engine for `prpl graph query`.
//!
//! Executes validated read-only SQL (`SELECT`, `WITH`, `EXPLAIN`, `VALUES`) directly
//! against `SqliteHyperGraph` via embedded `rusqlite`, supporting built-in `v_*` views
//! and external `CREATE TEMP VIEW` `.sql` files with fail-closed `PRAGMA query_only = ON`.

#[path = "query_cli_validate.rs"]
mod validate;

pub use validate::{validate_readonly_query, validate_temp_view_ddl};

use crate::sqlite_store::{DEFAULT_HQL_MAX_STEPS, SqliteHyperGraph};
pub use prpl_constants::graph::DEFAULT_QUERY_LIMIT;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Instant;

const PROGRESS_HANDLER_INTERVAL: i32 = 1_000;

/// Configuration options for [`execute_query`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryOptions {
    /// Optional directory containing external `.sql` `CREATE TEMP VIEW` definitions.
    pub views_dir: Option<PathBuf>,
    /// Maximum number of rows to return (`None` uses [`DEFAULT_QUERY_LIMIT`]).
    pub limit: Option<usize>,
    /// Maximum `SQLite` progress-handler ticks (`1 tick = 1000 VM ops`).
    pub max_steps: i32,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            views_dir: None,
            limit: None,
            max_steps: DEFAULT_HQL_MAX_STEPS,
        }
    }
}

/// Structured result returned by [`execute_query`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueryOutput {
    /// Ordered column names from the `SQLite` result set.
    pub columns: Vec<String>,
    /// Ordered result rows as JSON values matching `columns`.
    pub rows: Vec<Vec<serde_json::Value>>,
    /// Number of returned rows.
    pub row_count: usize,
    /// Query wall time in milliseconds.
    pub elapsed_ms: u64,
}

fn query_err(context: &str, err: impl std::fmt::Display) -> String {
    format!("{context}: {err}")
}

/// Execute a validated read-only SQL/HQL query against `store` with optional external `.sql` temp views.
pub fn execute_query(
    store: &SqliteHyperGraph,
    sql: &str,
    opts: &QueryOptions,
) -> Result<QueryOutput, String> {
    let start = Instant::now();
    let clean_sql = validate_readonly_query(sql)?;
    let row_cap = opts.limit.unwrap_or(DEFAULT_QUERY_LIMIT).max(1);
    let (columns, rows) = if let Some(db_path) = store.db_path() {
        execute_on_file(db_path, &clean_sql, opts, row_cap)?
    } else {
        execute_on_conn(store.conn(), &clean_sql, opts, row_cap)?
    };
    let row_count = rows.len();
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(QueryOutput {
        columns,
        rows,
        row_count,
        elapsed_ms,
    })
}

fn execute_on_file(
    db_path: &Path,
    clean_sql: &str,
    opts: &QueryOptions,
    row_cap: usize,
) -> Result<(Vec<String>, Vec<Vec<serde_json::Value>>), String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut ro_conn = match Connection::open_with_flags(db_path, flags) {
        Ok(c) => c,
        Err(e) => return Err(query_err("failed to open read-only hypergraph", e)),
    };
    if let Some(views_dir) = &opts.views_dir {
        load_temp_views(&ro_conn, views_dir)?;
    }
    if let Err(e) = ro_conn.execute_batch("PRAGMA query_only = ON;") {
        return Err(query_err("failed to enable SQLite query_only mode", e));
    }
    let step_budget = opts.max_steps.max(1);
    let ticks = Arc::new(AtomicI32::new(0));
    let ticks_cb = Arc::clone(&ticks);
    if let Err(e) = ro_conn.progress_handler(
        PROGRESS_HANDLER_INTERVAL,
        Some(move || ticks_cb.fetch_add(1, Ordering::Relaxed) >= step_budget),
    ) {
        return Err(query_err("failed to install query progress handler", e));
    }
    run_prepared_query(&ro_conn, clean_sql, row_cap)
}

struct QueryOnlyGuard<'a> {
    conn: &'a Connection,
}

impl Drop for QueryOnlyGuard<'_> {
    fn drop(&mut self) {
        let _ = self.conn.execute_batch("PRAGMA query_only = OFF;");
    }
}

fn execute_on_conn(
    conn: &Connection,
    clean_sql: &str,
    opts: &QueryOptions,
    row_cap: usize,
) -> Result<(Vec<String>, Vec<Vec<serde_json::Value>>), String> {
    if let Some(views_dir) = &opts.views_dir {
        load_temp_views(conn, views_dir)?;
    }
    if let Err(e) = conn.execute_batch("PRAGMA query_only = ON;") {
        return Err(query_err("failed to enable SQLite query_only mode", e));
    }
    let _guard = QueryOnlyGuard { conn };
    run_prepared_query(conn, clean_sql, row_cap)
}

/// Load and execute validated `CREATE TEMP VIEW` `.sql` files from `views_dir` in sorted order.
pub fn load_temp_views(conn: &Connection, views_dir: &Path) -> Result<usize, String> {
    if !views_dir.is_dir() {
        let msg = format!("views directory '{}' does not exist", views_dir.display());
        return Err(msg);
    }
    let mut sql_files = BTreeSet::new();
    let entries = match std::fs::read_dir(views_dir) {
        Ok(e) => e,
        Err(e) => return Err(query_err("failed to read views directory", e)),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("sql") {
            sql_files.insert(path);
        }
    }
    let mut loaded = 0usize;
    for path in sql_files {
        let raw = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => return Err(query_err(&path.display().to_string(), e)),
        };
        for stmt in validate::split_sql_statements(&raw)? {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Err(err) = validate_temp_view_ddl(trimmed) {
                return Err(query_err(&path.display().to_string(), err));
            }
            if let Err(e) = conn.execute_batch(trimmed) {
                return Err(query_err(&path.display().to_string(), e));
            }
            loaded += 1;
        }
    }
    Ok(loaded)
}

fn run_prepared_query(
    conn: &Connection,
    clean_sql: &str,
    row_cap: usize,
) -> Result<(Vec<String>, Vec<Vec<serde_json::Value>>), String> {
    let mut stmt = match conn.prepare(clean_sql) {
        Ok(s) => s,
        Err(e) => return Err(query_err("SQL prepare failed", e)),
    };
    if !stmt.readonly() {
        let msg = "statement rejected by SQLite stmt.readonly() check".to_owned();
        return Err(msg);
    }
    let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let mut cursor = match stmt.query([]) {
        Ok(c) => c,
        Err(e) => return Err(query_err("SQL query failed", e)),
    };
    let mut rows = Vec::new();
    while rows.len() < row_cap {
        let next = match cursor.next() {
            Ok(r) => r,
            Err(e) => return Err(query_err("SQL row fetch failed", e)),
        };
        let Some(row) = next else {
            break;
        };
        let mut vals = Vec::with_capacity(columns.len());
        for idx in 0..columns.len() {
            let val = match row.get_ref(idx) {
                Ok(v) => sqlite_value_to_json(v),
                Err(e) => return Err(query_err("SQL column read failed", e)),
            };
            vals.push(val);
        }
        rows.push(vals);
    }
    Ok((columns, rows))
}

/// Format [`QueryOutput`] as a clean human-readable aligned text table.
#[must_use]
pub fn format_table(output: &QueryOutput) -> String {
    if output.columns.is_empty() {
        return format!("(0 rows, {} ms)\n", output.elapsed_ms);
    }
    let cells: Vec<Vec<String>> = output
        .rows
        .iter()
        .map(|row| row.iter().map(format_cell).collect())
        .collect();
    let mut widths: Vec<usize> = output.columns.iter().map(String::len).collect();
    for row in &cells {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(cell.len());
            }
        }
    }
    let mut out = String::new();
    write_table_row(&mut out, &output.columns, &widths);
    let sep: Vec<String> = widths.iter().map(|&w| "-".repeat(w.max(1))).collect();
    write_table_row(&mut out, &sep, &widths);
    for row in &cells {
        write_table_row(&mut out, row, &widths);
    }
    let _ = writeln!(out, "({} rows, {} ms)", output.row_count, output.elapsed_ms);
    out
}

fn write_table_row(out: &mut String, cols: &[String], widths: &[usize]) {
    for (i, col) in cols.iter().enumerate() {
        if i > 0 {
            out.push_str(" | ");
        }
        let width = widths.get(i).copied().unwrap_or(0);
        out.push_str(col);
        for _ in col.len()..width {
            out.push(' ');
        }
    }
    out.push('\n');
}

fn format_cell(val: &serde_json::Value) -> String {
    match val {
        serde_json::Value::Null => "NULL".to_owned(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn sqlite_value_to_json(val: ValueRef<'_>) -> serde_json::Value {
    match val {
        ValueRef::Null => serde_json::Value::Null,
        ValueRef::Integer(i) => serde_json::Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map_or(serde_json::Value::Null, serde_json::Value::Number),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            serde_json::Value::String(String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

#[cfg(test)]
#[path = "query_cli_tests.rs"]
mod tests;
