//! Zero-copy `Blob::reopen` SQ8 vector I/O streaming directly into/out of [`Sq8Slab`] (`Task 4.4`).
//!
//! Opens a single `rusqlite::blob::Blob` handle on `node_vectors_v2.qvec` (or v1 `node_vectors.qvec`)
//! and calls `Blob::reopen(vec_rowid)` per vector, eliminating per-vector SQL VDBE overhead.

use super::schema_v2::{bump_rev_seq, ensure_schema_v2, uuid_str_to_blob16};
use super::{QueryFactory, sqlite_to_io};
use crate::vector_embed::{NodeVectorRecord, sq8_to_bytes};
use prpl_constants::graph::{COL_QVEC, HYPERVEC_DIM, META_KEY_REV_SEQ, TABLE_NODE_VECTORS_V2};
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, MAIN_DB, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeSet, HashMap};
use std::io;

const TABLE_VECTOR_SLABS_V2: &str = "vector_slabs_v2";
const COL_QVEC_SLAB: &str = "qvec_slab";
const COL_META_SLAB: &str = "meta_slab";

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
/// handle after reserving 64-byte `zeroblob` slots inside one `BEGIN IMMEDIATE` transaction,
/// then refresh the packed `vector_slabs_v2` BLOB cache for each touched `vec_kind`.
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

    let slots = reserve_v2_vector_slots(&tx, records).map_err(sqlite_to_io)?;
    let rowids: Vec<i64> = slots.iter().map(|&(r, _)| r).collect();
    write_blob_slots(&tx, TABLE_NODE_VECTORS_V2, &rowids, records).map_err(sqlite_to_io)?;
    let rev_seq = bump_rev_seq(&tx).map_err(sqlite_to_io)?;
    refresh_packed_slabs(&tx, rev_seq, &slots, records).map_err(sqlite_to_io)?;
    tx.commit().map_err(sqlite_to_io)?;
    Ok(rowids)
}

fn reserve_v2_vector_slots(
    tx: &rusqlite::Transaction<'_>,
    records: &[NodeVectorRecord],
) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut sel_node = QueryFactory::prepare(tx, QueryFactory::SQL_V2_NODE_OID_BY_KEY)?;
    let mut ins_node = QueryFactory::prepare(tx, QueryFactory::SQL_V2_INSERT_NODE)?;
    let mut upsert = QueryFactory::prepare(tx, QueryFactory::SQL_V2_RESERVE_VECTOR_SLOT)?;
    let mut sel_rowid = QueryFactory::prepare(tx, QueryFactory::SQL_V2_VECTOR_ROWID)?;

    let mut oid_cache: HashMap<&str, i64> = HashMap::with_capacity(records.len());
    let mut slots = Vec::with_capacity(records.len());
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
        slots.push((vec_rowid, node_oid));
    }
    Ok(slots)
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

fn refresh_packed_slabs(
    tx: &rusqlite::Transaction<'_>,
    rev_seq: i64,
    slots: &[(i64, i64)],
    records: &[NodeVectorRecord],
) -> rusqlite::Result<()> {
    let kinds: BTreeSet<&str> = records.iter().map(|r| r.vec_kind.as_str()).collect();
    let mut count_stmt = QueryFactory::prepare(tx, QueryFactory::SQL_V2_VECTOR_COUNT_BY_KIND)?;
    for kind in kinds {
        let total_rows: i64 = count_stmt.query_row(params![kind], |r| r.get(0))?;
        let mut order: Vec<usize> = records
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.vec_kind == kind).then_some(i))
            .collect();
        if i64::try_from(order.len()).ok() == Some(total_rows) {
            order.sort_unstable_by_key(|&i| slots[i].0);
            let (qvec_bytes, meta_bytes) = encode_batch_slab(&order, slots, records);
            write_packed_slab_row(tx, kind, rev_seq, total_rows, &qvec_bytes, &meta_bytes)?;
        } else {
            let full = load_v2_vector_slab_from_rows(tx, kind)?;
            let (qvec_bytes, meta_bytes) = encode_existing_slab(&full);
            write_packed_slab_row(tx, kind, rev_seq, total_rows, &qvec_bytes, &meta_bytes)?;
        }
    }
    Ok(())
}

fn encode_batch_slab(
    order: &[usize],
    slots: &[(i64, i64)],
    records: &[NodeVectorRecord],
) -> (Vec<u8>, Vec<u8>) {
    let n = order.len();
    let mut qvec = Vec::with_capacity(n * HYPERVEC_DIM);
    let key_bytes_total: usize = order.iter().map(|&i| records[i].node_key.len()).sum();
    let t2_bytes_total: usize = order.iter().map(|&i| records[i].body_t2_hash.len()).sum();
    let mut meta = Vec::with_capacity(n * 24 + key_bytes_total + t2_bytes_total + 16);
    for &idx in order {
        qvec.extend_from_slice(&sq8_to_bytes(&records[idx].qvec));
        meta.extend_from_slice(&slots[idx].0.to_le_bytes());
    }
    for &idx in order {
        meta.extend_from_slice(&slots[idx].1.to_le_bytes());
    }
    for &idx in order {
        let klen = u32::try_from(records[idx].node_key.len()).unwrap_or(0);
        meta.extend_from_slice(&klen.to_le_bytes());
    }
    for &idx in order {
        let t2len = u32::try_from(records[idx].body_t2_hash.len()).unwrap_or(0);
        meta.extend_from_slice(&t2len.to_le_bytes());
    }
    meta.extend_from_slice(&(u64::try_from(key_bytes_total).unwrap_or(0)).to_le_bytes());
    meta.extend_from_slice(&(u64::try_from(t2_bytes_total).unwrap_or(0)).to_le_bytes());
    for &idx in order {
        meta.extend_from_slice(records[idx].node_key.as_bytes());
    }
    for &idx in order {
        meta.extend_from_slice(records[idx].body_t2_hash.as_bytes());
    }
    (qvec, meta)
}

fn encode_existing_slab(slab: &Sq8Slab) -> (Vec<u8>, Vec<u8>) {
    let n = slab.len();
    let qvec: Vec<u8> = slab.data.iter().map(|&v| v.to_ne_bytes()[0]).collect();
    let key_bytes_total: usize = slab.node_keys.iter().map(String::len).sum();
    let t2_bytes_total: usize = slab.body_t2_hashes.iter().map(String::len).sum();
    let mut meta = Vec::with_capacity(n * 24 + key_bytes_total + t2_bytes_total + 16);
    for &r in &slab.vec_rowids {
        meta.extend_from_slice(&r.to_le_bytes());
    }
    for &o in &slab.node_oids {
        meta.extend_from_slice(&o.to_le_bytes());
    }
    for k in &slab.node_keys {
        meta.extend_from_slice(&(u32::try_from(k.len()).unwrap_or(0)).to_le_bytes());
    }
    for t in &slab.body_t2_hashes {
        meta.extend_from_slice(&(u32::try_from(t.len()).unwrap_or(0)).to_le_bytes());
    }
    meta.extend_from_slice(&(u64::try_from(key_bytes_total).unwrap_or(0)).to_le_bytes());
    meta.extend_from_slice(&(u64::try_from(t2_bytes_total).unwrap_or(0)).to_le_bytes());
    for k in &slab.node_keys {
        meta.extend_from_slice(k.as_bytes());
    }
    for t in &slab.body_t2_hashes {
        meta.extend_from_slice(t.as_bytes());
    }
    (qvec, meta)
}

fn write_packed_slab_row(
    tx: &rusqlite::Transaction<'_>,
    vec_kind: &str,
    rev_seq: i64,
    row_count: i64,
    qvec_bytes: &[u8],
    meta_bytes: &[u8],
) -> rusqlite::Result<()> {
    let qlen = i64::try_from(qvec_bytes.len()).unwrap_or(0);
    let mlen = i64::try_from(meta_bytes.len()).unwrap_or(0);
    let mut reserve = QueryFactory::prepare(tx, QueryFactory::SQL_V2_RESERVE_SLAB)?;
    reserve.execute(params![vec_kind, rev_seq, row_count, qlen, mlen])?;
    let slab_rowid = tx.last_insert_rowid();
    if !qvec_bytes.is_empty() {
        let mut qblob = tx.blob_open(
            MAIN_DB,
            TABLE_VECTOR_SLABS_V2,
            COL_QVEC_SLAB,
            slab_rowid,
            false,
        )?;
        qblob.write_at(qvec_bytes, 0)?;
    }
    if !meta_bytes.is_empty() {
        let mut mblob = tx.blob_open(
            MAIN_DB,
            TABLE_VECTOR_SLABS_V2,
            COL_META_SLAB,
            slab_rowid,
            false,
        )?;
        mblob.write_at(meta_bytes, 0)?;
    }
    Ok(())
}

/// Stream all 64-byte SQ8 vectors of `vec_kind` from Schema v2 into a pre-sized contiguous
/// [`Sq8Slab`], using the zero-copy packed `Blob` slab when synchronized with `rev_seq`.
pub fn load_fn_vector_slab(conn: &Connection, vec_kind: &str) -> io::Result<Sq8Slab> {
    if let Some(slab) = try_load_packed_v2_slab(conn, vec_kind).map_err(sqlite_to_io)? {
        return Ok(slab);
    }
    load_v2_vector_slab_from_rows(conn, vec_kind).map_err(sqlite_to_io)
}

/// Stream all 64-byte SQ8 vectors of `vec_kind` from v1 `node_vectors` directly into a
/// contiguous [`Sq8Slab`] using `Blob::reopen(rowid)`.
pub fn load_v1_vector_slab(conn: &Connection, vec_kind: &str) -> io::Result<Sq8Slab> {
    let meta = load_v1_vector_meta(conn, vec_kind).map_err(sqlite_to_io)?;
    stream_blob_slab(conn, "node_vectors", meta).map_err(sqlite_to_io)
}

type VectorMetaRow = (i64, i64, String, String);

fn try_load_packed_v2_slab(conn: &Connection, vec_kind: &str) -> rusqlite::Result<Option<Sq8Slab>> {
    let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_SLAB_FULL_BY_KIND)?;
    let mut rows = stmt.query(params![vec_kind, META_KEY_REV_SEQ])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let slab_rev: i64 = row.get(0)?;
    let slab_rows: i64 = row.get(1)?;
    let current_rev: i64 = row.get(4)?;
    if slab_rev != current_rev {
        return Ok(None);
    }
    if slab_rows <= 0 {
        return Ok(Some(Sq8Slab::default()));
    }
    let count = usize::try_from(slab_rows).unwrap_or(0);
    let qraw = row.get_ref(2)?.as_bytes()?;
    let mraw = row.get_ref(3)?.as_bytes()?;
    Ok(decode_packed_slab(count, qraw, mraw))
}

fn decode_packed_slab(count: usize, qraw: &[u8], mraw: &[u8]) -> Option<Sq8Slab> {
    if qraw.len() != count.checked_mul(HYPERVEC_DIM)? {
        return None;
    }
    let header_len = count.checked_mul(24)?.checked_add(16)?;
    if mraw.len() < header_len {
        return None;
    }
    let (rowids_b, rest) = mraw.split_at(count * 8);
    let (oids_b, rest) = rest.split_at(count * 8);
    let (klens_b, rest) = rest.split_at(count * 4);
    let (t2lens_b, rest) = rest.split_at(count * 4);
    let key_total = usize::try_from(u64::from_le_bytes(rest[0..8].try_into().ok()?)).ok()?;
    let t2_total = usize::try_from(u64::from_le_bytes(rest[8..16].try_into().ok()?)).ok()?;
    let payload = &rest[16..];
    if payload.len() != key_total.checked_add(t2_total)? {
        return None;
    }
    let (keys_raw, t2s_raw) = payload.split_at(key_total);
    let data: Vec<i8> = qraw.iter().map(|&b| i8::from_ne_bytes([b])).collect();
    let vec_rowids: Vec<i64> = rowids_b
        .chunks_exact(8)
        .map(|c| i64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect();
    let node_oids: Vec<i64> = oids_b
        .chunks_exact(8)
        .map(|c| i64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
        .collect();
    let node_keys = decode_packed_strings(count, klens_b, keys_raw)?;
    let body_t2_hashes = decode_packed_strings(count, t2lens_b, t2s_raw)?;
    Some(Sq8Slab {
        data,
        vec_rowids,
        node_oids,
        node_keys,
        body_t2_hashes,
    })
}

fn decode_packed_strings(count: usize, lens_b: &[u8], raw: &[u8]) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(count);
    let mut pos = 0usize;
    if let Ok(all_utf8) = std::str::from_utf8(raw) {
        for c in lens_b.chunks_exact(4) {
            let len = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
            let end = pos.checked_add(len)?;
            out.push(all_utf8.get(pos..end)?.to_owned());
            pos = end;
        }
    } else {
        for c in lens_b.chunks_exact(4) {
            let len = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize;
            let end = pos.checked_add(len)?;
            out.push(String::from_utf8_lossy(raw.get(pos..end)?).into_owned());
            pos = end;
        }
    }
    (pos == raw.len()).then_some(out)
}

fn push_v2_slab_row(slab: &mut Sq8Slab, r: &rusqlite::Row<'_>) -> rusqlite::Result<()> {
    let vec_rowid: i64 = r.get(0)?;
    let node_oid: i64 = r.get(1)?;
    let node_key = String::from_utf8_lossy(r.get_ref(2)?.as_bytes()?).into_owned();
    let t2_hash = r.get_ref(3)?.as_str()?.to_owned();
    let qvec = r.get_ref(4)?.as_bytes()?;
    slab.data
        .extend(qvec.iter().map(|&b| i8::from_ne_bytes([b])));
    slab.vec_rowids.push(vec_rowid);
    slab.node_oids.push(node_oid);
    slab.node_keys.push(node_key);
    slab.body_t2_hashes.push(t2_hash);
    Ok(())
}

fn load_v2_vector_slab_from_rows(conn: &Connection, vec_kind: &str) -> rusqlite::Result<Sq8Slab> {
    let mut count_stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_VECTOR_COUNT_BY_KIND)?;
    let count: i64 = count_stmt.query_row(params![vec_kind], |r| r.get(0))?;
    let cap = usize::try_from(count).unwrap_or(0);
    if cap == 0 {
        return Ok(Sq8Slab::default());
    }
    let mut slab = Sq8Slab::with_capacity(cap);
    let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_VECTOR_META_BY_KIND)?;
    let mut rows = stmt.query(params![vec_kind])?;
    while let Some(r) = rows.next()? {
        push_v2_slab_row(&mut slab, r)?;
    }
    Ok(slab)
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
        slab.data
            .extend_from_slice(&buf.map(|b| i8::from_ne_bytes([b])));
        slab.vec_rowids.push(vec_rowid);
        slab.node_oids.push(node_oid);
        slab.node_keys.push(node_key);
        slab.body_t2_hashes.push(t2_hash);
    }
    Ok(slab)
}
