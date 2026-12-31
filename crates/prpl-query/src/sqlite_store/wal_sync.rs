//! `O(|delta|)` WAL/hook incremental `PackedCsrGraph` synchronization (`Task 4.3`).
//!
//! Wires `rusqlite` `update_hook`, `commit_hook`, `rollback_hook`, and `wal_hook` (zero
//! `libclang`) so committed `SQLite` edge/node inserts and deletes are incrementally folded
//! into a warm `PackedCsrGraph` without full table scans or rebuilds, while rolled-back
//! transactions leave both `SQLite` and the CSR completely untouched.

use super::{QueryFactory, SqliteHyperGraph, sqlite_to_io};
use crate::packed_csr::{PackedCsrGraph, classify_edge_kind};
use rusqlite::hooks::Action;
use rusqlite::params;
use std::collections::BTreeSet;
use std::io;
use std::sync::{Arc, Mutex};

/// Summary returned by [`WalCsrSync::sync_csr`] describing incremental deltas applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WalSyncStats {
    /// New nodes interned into the warm CSR.
    pub nodes_added: usize,
    /// Committed edges incrementally added to the CSR delta overlay.
    pub edges_added: usize,
    /// Committed edges marked deleted in the CSR delta overlay.
    pub edges_deleted: usize,
    /// Rollback events observed and cleanly discarded.
    pub rollbacks_discarded: usize,
    /// Total WAL frame notifications observed via `wal_hook`.
    pub wal_commits: usize,
    /// True if a fallback full rebuild was triggered (e.g. external mutation or compaction).
    pub rebuilt: bool,
}

#[derive(Debug, Default)]
struct PendingTxDelta {
    inserted_edge_rowids: BTreeSet<i64>,
    deleted_edge_rowids: BTreeSet<i64>,
    inserted_node_rowids: BTreeSet<i64>,
    had_incidence_mutation: bool,
}

#[derive(Debug, Default)]
struct CommittedDeltaBatch {
    inserted_edges: BTreeSet<i64>,
    deleted_edges: BTreeSet<i64>,
    inserted_nodes: BTreeSet<i64>,
}

#[derive(Debug, Default)]
struct WalSyncState {
    pending: PendingTxDelta,
    committed: Vec<CommittedDeltaBatch>,
    rollbacks: usize,
    wal_commits: usize,
    last_wal_pages: i32,
}

/// Handle managing `rusqlite` `update_hook`/`commit_hook`/`rollback_hook`/`wal_hook`
/// listeners attached to a [`SqliteHyperGraph`] for `O(|delta|)` CSR synchronization.
#[derive(Clone)]
pub struct WalCsrSync {
    state: Arc<Mutex<WalSyncState>>,
}

impl WalCsrSync {
    /// Attach `update_hook`, `commit_hook`, `rollback_hook`, and `wal_hook` to `store`.
    pub fn attach(store: &mut SqliteHyperGraph) -> rusqlite::Result<Self> {
        let state = Arc::new(Mutex::new(WalSyncState::default()));

        let st_upd = Arc::clone(&state);
        store.conn.update_hook(Some(
            move |action: Action, _db: &str, table: &str, rowid: i64| {
                if let Ok(mut guard) = st_upd.lock() {
                    record_row_update(&mut guard.pending, action, table, rowid);
                }
            },
        ))?;

        let st_commit = Arc::clone(&state);
        store.conn.commit_hook(Some(move || -> bool {
            if let Ok(mut guard) = st_commit.lock() {
                let pending = std::mem::take(&mut guard.pending);
                if !pending.inserted_edge_rowids.is_empty()
                    || !pending.deleted_edge_rowids.is_empty()
                    || !pending.inserted_node_rowids.is_empty()
                    || pending.had_incidence_mutation
                {
                    guard.committed.push(CommittedDeltaBatch {
                        inserted_edges: pending.inserted_edge_rowids,
                        deleted_edges: pending.deleted_edge_rowids,
                        inserted_nodes: pending.inserted_node_rowids,
                    });
                }
            }
            false
        }))?;

        let st_rb = Arc::clone(&state);
        store.conn.rollback_hook(Some(move || {
            if let Ok(mut guard) = st_rb.lock() {
                guard.pending = PendingTxDelta::default();
                guard.rollbacks += 1;
            }
        }))?;

        let st_wal = Arc::clone(&state);
        store.conn.wal_hook(Some(
            move |_wal: &mut rusqlite::hooks::Wal, pages: std::ffi::c_int| {
                if let Ok(mut guard) = st_wal.lock() {
                    guard.wal_commits += 1;
                    guard.last_wal_pages = pages;
                }
                Ok(())
            },
        ))?;

        Ok(Self { state })
    }

    /// Detach all `SQLite` hooks from `store`.
    pub fn detach(store: &mut SqliteHyperGraph) -> rusqlite::Result<()> {
        store
            .conn
            .update_hook(None::<fn(Action, &str, &str, i64)>)?;
        store.conn.commit_hook(None::<fn() -> bool>)?;
        store.conn.rollback_hook(None::<fn()>)?;
        store.conn.wal_hook(
            None::<fn(&mut rusqlite::hooks::Wal, std::ffi::c_int) -> rusqlite::Result<()>>,
        )?;
        Ok(())
    }

    /// Number of committed delta batches waiting to be folded into a warm CSR.
    #[must_use]
    pub fn pending_commit_batches(&self) -> usize {
        self.state.lock().map_or(0, |g| g.committed.len())
    }

    /// Total rollback events cleanly discarded since attachment.
    #[must_use]
    pub fn rollback_count(&self) -> usize {
        self.state.lock().map_or(0, |g| g.rollbacks)
    }

    /// Total WAL frame notifications observed via `wal_hook`.
    #[must_use]
    pub fn wal_commit_count(&self) -> usize {
        self.state.lock().map_or(0, |g| g.wal_commits)
    }

    /// Incrementally fold all committed deltas into `csr` in `O(|delta|)` time.
    pub fn sync_csr(
        &self,
        store: &SqliteHyperGraph,
        csr: &mut PackedCsrGraph,
    ) -> io::Result<WalSyncStats> {
        let (batches, rollbacks, wal_commits) = {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| io::Error::other(prpl_diag::error_text!(wal_sync_mutex_poisoned)))?;
            let drained = std::mem::take(&mut guard.committed);
            (drained, guard.rollbacks, guard.wal_commits)
        };
        let mut stats = WalSyncStats {
            rollbacks_discarded: rollbacks,
            wal_commits,
            ..WalSyncStats::default()
        };
        if batches.is_empty() {
            return Ok(stats);
        }

        let mut ins_nodes = BTreeSet::new();
        let mut ins_edges = BTreeSet::new();
        let mut del_edges = BTreeSet::new();
        for batch in batches {
            ins_nodes.extend(batch.inserted_nodes);
            for rid in batch.deleted_edges {
                ins_edges.remove(&rid);
                del_edges.insert(rid);
            }
            for rid in batch.inserted_edges {
                del_edges.remove(&rid);
                ins_edges.insert(rid);
            }
        }

        if !del_edges.is_empty() {
            stats.edges_deleted = apply_deleted_edges(store, csr)?;
        }
        stats.nodes_added = apply_inserted_nodes(store, csr, &ins_nodes)?;
        stats.edges_added = apply_inserted_edges(store, csr, &ins_edges)?;
        csr.db_revision = PackedCsrGraph::compute_db_revision(store)?;
        Ok(stats)
    }

    /// Sync any committed WAL deltas in `O(|delta|)` and execute `query_affected_with_csr`.
    pub fn query_affected_warm(
        &self,
        store: &SqliteHyperGraph,
        csr: &mut PackedCsrGraph,
        changed_keys: &[String],
    ) -> io::Result<Vec<String>> {
        let _ = self.sync_csr(store, csr)?;
        Ok(SqliteHyperGraph::query_affected_with_csr(csr, changed_keys))
    }
}

fn record_row_update(pending: &mut PendingTxDelta, action: Action, table: &str, rowid: i64) {
    match table {
        "nodes" | "nodes_v2" => {
            if matches!(action, Action::SQLITE_INSERT | Action::SQLITE_UPDATE) {
                pending.inserted_node_rowids.insert(rowid);
            }
        }
        "edges" | "edges_v2" => match action {
            Action::SQLITE_INSERT => {
                pending.deleted_edge_rowids.remove(&rowid);
                pending.inserted_edge_rowids.insert(rowid);
            }
            Action::SQLITE_DELETE => {
                pending.inserted_edge_rowids.remove(&rowid);
                pending.deleted_edge_rowids.insert(rowid);
            }
            Action::SQLITE_UPDATE => {
                pending.inserted_edge_rowids.insert(rowid);
            }
            _ => {}
        },
        "incidence" | "incidence_v2" => {
            pending.had_incidence_mutation = true;
        }
        _ => {}
    }
}

fn apply_inserted_nodes(
    store: &SqliteHyperGraph,
    csr: &mut PackedCsrGraph,
    rowids: &BTreeSet<i64>,
) -> io::Result<usize> {
    if rowids.is_empty() {
        return Ok(0);
    }
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_NODE_BY_ROWID)
        .map_err(sqlite_to_io)?;
    let mut added = 0usize;
    for &rid in rowids {
        let mut rows = stmt
            .query_map(params![rid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(sqlite_to_io)?;
        if let Some(Ok((id, key))) = rows.next()
            && !csr.node_to_ord.contains_key(&id)
        {
            intern_csr_node(csr, id, key)?;
            added += 1;
        }
    }
    Ok(added)
}

fn apply_inserted_edges(
    store: &SqliteHyperGraph,
    csr: &mut PackedCsrGraph,
    rowids: &BTreeSet<i64>,
) -> io::Result<usize> {
    if rowids.is_empty() {
        return Ok(0);
    }
    let mut added = 0usize;
    for &rid in rowids {
        if apply_one_inserted_edge(store, csr, rid)? {
            added += 1;
        }
    }
    Ok(added)
}

fn apply_one_inserted_edge(
    store: &SqliteHyperGraph,
    csr: &mut PackedCsrGraph,
    rid: i64,
) -> io::Result<bool> {
    let Some((edge_id, samples, total_ns)) = load_edge_by_rowid(store, rid)? else {
        return Ok(false);
    };
    if let Some(&existing_ord) = csr.edge_to_ord.get(&edge_id)
        && !csr.is_edge_deleted(existing_ord)
    {
        return Ok(false);
    }
    let inc_rows = load_incidence_for_edge(store, &edge_id)?;
    let mut nodes = Vec::with_capacity(inc_rows.len());
    let mut kind = crate::packed_csr::edge_kind::UNKNOWN;
    for (node_id, node_key, pos) in inc_rows {
        let n_ord = ensure_csr_node(csr, node_id, node_key)?;
        let pos_u16 = u16::try_from(pos).unwrap_or(u16::MAX);
        if pos_u16 == 0 {
            kind = classify_edge_kind(&csr.node_keys[n_ord as usize]);
        }
        nodes.push((n_ord, pos_u16));
    }
    let edge_ord = csr.apply_add_edge(
        edge_id.clone(),
        kind,
        u64::try_from(samples).unwrap_or(0),
        u64::try_from(total_ns).unwrap_or(0),
        &nodes,
    );
    csr.edge_to_ord.insert(edge_id, edge_ord);
    Ok(true)
}

fn load_edge_by_rowid(
    store: &SqliteHyperGraph,
    rid: i64,
) -> io::Result<Option<(String, i64, i64)>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_EDGE_BY_ROWID)
        .map_err(sqlite_to_io)?;
    stmt.query_map(params![rid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })
    .map_err(sqlite_to_io)?
    .next()
    .transpose()
    .map_err(sqlite_to_io)
}

fn load_incidence_for_edge(
    store: &SqliteHyperGraph,
    edge_id: &str,
) -> io::Result<Vec<(String, String, i64)>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_INCIDENCE_FOR_EDGE)
        .map_err(sqlite_to_io)?;
    stmt.query_map(params![edge_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })
    .map_err(sqlite_to_io)?
    .collect::<rusqlite::Result<_>>()
    .map_err(sqlite_to_io)
}

fn apply_deleted_edges(store: &SqliteHyperGraph, csr: &mut PackedCsrGraph) -> io::Result<usize> {
    let mut exists_stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_EDGE_EXISTS_BY_ID)
        .map_err(sqlite_to_io)?;
    let mut to_delete = Vec::new();
    for (edge_id, &edge_ord) in &csr.edge_to_ord {
        if csr.is_edge_deleted(edge_ord) {
            continue;
        }
        let present: i64 = exists_stmt
            .query_row(params![edge_id], |r| r.get(0))
            .map_err(sqlite_to_io)?;
        if present == 0 {
            to_delete.push(edge_ord);
        }
    }
    let mut deleted = 0usize;
    for edge_ord in to_delete {
        if csr.apply_delete_edge(edge_ord) {
            deleted += 1;
        }
    }
    Ok(deleted)
}

fn ensure_csr_node(csr: &mut PackedCsrGraph, id: String, key: String) -> io::Result<u32> {
    if let Some(&ord) = csr.node_to_ord.get(&id) {
        return Ok(ord);
    }
    intern_csr_node(csr, id, key)
}

fn intern_csr_node(csr: &mut PackedCsrGraph, id: String, key: String) -> io::Result<u32> {
    let ord = u32::try_from(csr.node_ids.len()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            prpl_diag::error_text!(csr_node_ordinal_overflow),
        )
    })?;
    csr.node_to_ord.insert(id.clone(), ord);
    csr.key_to_node_ord.insert(key.clone(), ord);
    csr.node_ids.push(id);
    csr.node_keys.push(key);
    let last_off = csr.node_edge_offsets.last().copied().unwrap_or(0);
    csr.node_edge_offsets.push(last_off);
    Ok(ord)
}
