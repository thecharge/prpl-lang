//! Zero-copy `Blob::reopen` SQ8 vector I/O streaming directly into/out of [`Sq8Slab`] (`Task 4.4`).
//!
//! Opens a single `rusqlite::blob::Blob` handle on `node_vectors_v2.qvec` (or v1 `node_vectors.qvec`)
//! and calls `Blob::reopen(vec_rowid)` per vector, eliminating per-vector SQL VDBE overhead.

use super::schema_v2::{ensure_schema_v2, uuid_str_to_blob16};
use super::{QueryFactory, sqlite_to_io};
use crate::vector_embed::{NodeVectorRecord, sq8_to_bytes};
use prpl_constants::graph::{COL_QVEC, HYPERVEC_DIM, TABLE_NODE_VECTORS_V2};
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, MAIN_DB, OptionalExtension, TransactionBehavior, params};
use std::collections::HashMap;
use std::io;

/// Contiguous packed slab of 64-dim SQ8 vectors loaded via `Blob::reopen` with zero per-vector
/// heap allocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sq8Slab {
    /// Flat row-major SQ8 data (`len == count * HYPERVEC_DIM`).
    pub data: Vec<i8>,
    /// `vec_rowid` primary keys corresponding to each vector slot.
    pub vec_rowids: Vec<i64>,
    /// Node `oid` (v2) or `rowid` (v1) for each vector slot.
    pub node_oids: Vec<i64>,
    /// Canonical node key string for each vector slot.
    pub node_keys: Vec<String>,
    /// Alpha-normalized Type-2 body hash for each vector slot.
    pub body_t2_hashes: Vec<String>,
}

impl Sq8Slab {
    /// Create a pre-sized empty slab for `capacity` vectors.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            data: Vec::with_capacity(capacity * HYPERVEC_DIM),
            vec_rowids: Vec::with_capacity(capacity),
            node_oids: Vec::with_capacity(capacity),
            node_keys: Vec::with_capacity(capacity),
            body_t2_hashes: Vec::with_capacity(capacity),
        }
    }

    /// Number of 64-dim SQ8 vectors stored in this slab.
    #[must_use]
    pub fn len(&self) -> usize {
        self.vec_rowids.len()
    }

    /// Returns `true` when the slab holds zero vectors.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vec_rowids.is_empty()
    }

    /// Borrow the `idx`-th 64-dim SQ8 vector slice without copying.
    #[must_use]
    pub fn vector_at(&self, idx: usize) -> Option<&[i8; HYPERVEC_DIM]> {
        let start = idx.checked_mul(HYPERVEC_DIM)?;
        let end = start.checked_add(HYPERVEC_DIM)?;
        let slice = self.data.get(start..end)?;
        slice.try_into().ok()
    }
}

/// Write a batch of SQ8 vectors into Schema v2 `node_vectors_v2` using a single `Blob::reopen`
/// handle after reserving 64-byte `zeroblob` slots inside one `BEGIN IMMEDIATE` transaction.
///
/// Returns the assigned `vec_rowid` for each written vector in input order.
pub fn write_vectors_blob(
    conn: &mut Connection,
    records: &[NodeVectorRecord],
) -> io::Result<Vec<i64>> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    ensure_schema_v2(conn).map_err(sqlite_to_io)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sqlite_to_io)?;

    let rowids = reserve_v2_vector_slots(&tx, records).map_err(sqlite_to_io)?;
    write_blob_slots(&tx, TABLE_NODE_VECTORS_V2, &rowids, records).map_err(sqlite_to_io)?;
    tx.commit().map_err(sqlite_to_io)?;
    Ok(rowids)
}

fn reserve_v2_vector_slots(
    tx: &rusqlite::Transaction<'_>,
    records: &[NodeVectorRecord],
) -> rusqlite::Result<Vec<i64>> {
    let mut sel_node = QueryFactory::prepare(tx, QueryFactory::SQL_V2_NODE_OID_BY_KEY)?;
    let mut ins_node = QueryFactory::prepare(tx, QueryFactory::SQL_V2_INSERT_NODE)?;
    let mut upsert = QueryFactory::prepare(tx, QueryFactory::SQL_V2_RESERVE_VECTOR_SLOT)?;
    let mut sel_rowid = QueryFactory::prepare(tx, QueryFactory::SQL_V2_VECTOR_ROWID)?;

    let mut oid_cache: HashMap<&str, i64> = HashMap::with_capacity(records.len());
    let mut rowids = Vec::with_capacity(records.len());
    let dim = i64::try_from(HYPERVEC_DIM).unwrap_or(64);

    for rec in records {
        let node_oid = if let Some(&cached) = oid_cache.get(rec.node_key.as_str()) {
            cached
        } else {
            let key_bytes = rec.node_key.as_bytes();
            let oid = if let Some(existing) = sel_node
                .query_row(params![key_bytes], |r| r.get::<_, i64>(0))
                .optional()?
            {
                existing
            } else {
                let uuid = uuid_str_to_blob16(&uuid_v7());
                ins_node.execute(params![uuid.as_slice(), key_bytes])?;
                sel_node.query_row(params![key_bytes], |r| r.get::<_, i64>(0))?
            };
            oid_cache.insert(rec.node_key.as_str(), oid);
            oid
        };
        upsert.execute(params![node_oid, rec.vec_kind, dim, rec.body_t2_hash])?;
        let vec_rowid: i64 = sel_rowid.query_row(params![node_oid, rec.vec_kind], |r| r.get(0))?;
        rowids.push(vec_rowid);
    }
    Ok(rowids)
}

fn write_blob_slots(
    conn: &Connection,
    table: &str,
    rowids: &[i64],
    records: &[NodeVectorRecord],
) -> rusqlite::Result<()> {
    let Some(&first_rowid) = rowids.first() else {
        return Ok(());
    };
    let mut blob = conn.blob_open(MAIN_DB, table, COL_QVEC, first_rowid, false)?;
    for (idx, (&rowid, rec)) in rowids.iter().zip(records.iter()).enumerate() {
        if idx > 0 {
            blob.reopen(rowid)?;
        }
        let raw = sq8_to_bytes(&rec.qvec);
        blob.write_at(&raw, 0)?;
    }
    Ok(())
}

/// Stream all 64-byte SQ8 vectors of `vec_kind` from Schema v2 `node_vectors_v2` directly
/// into a contiguous [`Sq8Slab`] using `Blob::reopen(vec_rowid)`.
pub fn load_fn_vector_slab(conn: &Connection, vec_kind: &str) -> io::Result<Sq8Slab> {
    let meta = load_v2_vector_meta(conn, vec_kind).map_err(sqlite_to_io)?;
    stream_blob_slab(conn, TABLE_NODE_VECTORS_V2, meta).map_err(sqlite_to_io)
}

/// Stream all 64-byte SQ8 vectors of `vec_kind` from v1 `node_vectors` directly into a
/// contiguous [`Sq8Slab`] using `Blob::reopen(rowid)`.
pub fn load_v1_vector_slab(conn: &Connection, vec_kind: &str) -> io::Result<Sq8Slab> {
    let meta = load_v1_vector_meta(conn, vec_kind).map_err(sqlite_to_io)?;
    stream_blob_slab(conn, "node_vectors", meta).map_err(sqlite_to_io)
}

type VectorMetaRow = (i64, i64, String, String);

fn load_v2_vector_meta(conn: &Connection, vec_kind: &str) -> rusqlite::Result<Vec<VectorMetaRow>> {
    let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_VECTOR_META_BY_KIND)?;
    let rows = stmt.query_map(params![vec_kind], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    rows.collect()
}

fn load_v1_vector_meta(conn: &Connection, vec_kind: &str) -> rusqlite::Result<Vec<VectorMetaRow>> {
    let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V1_VECTOR_META_BY_KIND)?;
    let rows = stmt.query_map(params![vec_kind], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    rows.collect()
}

fn stream_blob_slab(
    conn: &Connection,
    table: &str,
    meta: Vec<VectorMetaRow>,
) -> rusqlite::Result<Sq8Slab> {
    if meta.is_empty() {
        return Ok(Sq8Slab::default());
    }
    let mut slab = Sq8Slab::with_capacity(meta.len());
    let mut blob = conn.blob_open(MAIN_DB, table, COL_QVEC, meta[0].0, true)?;
    let mut buf = [0u8; HYPERVEC_DIM];

    for (idx, (vec_rowid, node_oid, node_key, t2_hash)) in meta.into_iter().enumerate() {
        if idx > 0 {
            blob.reopen(vec_rowid)?;
        }
        blob.read_at_exact(&mut buf, 0)?;
        for b in buf {
            slab.data.push(i8::from_ne_bytes([b]));
        }
        slab.vec_rowids.push(vec_rowid);
        slab.node_oids.push(node_oid);
        slab.node_keys.push(node_key);
        slab.body_t2_hashes.push(t2_hash);
    }
    Ok(slab)
}
