//! `SQLite` Schema v2 DDL, 16-byte binary `UUIDv7` codec, v1->v2 lossless migration,
//! and `graph_meta.rev_seq` revision tracking (`Task 4.2`).

use super::{QueryFactory, sqlite_to_io};
use prpl_constants::graph::{
    META_KEY_REV_SEQ, META_KEY_SCHEMA_V2, TABLE_GRAPH_META, UUIDV7_BLOB_LEN,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io;

/// Schema v2 DDL: 64-bit `INTEGER oid`, 16-byte binary `UUIDv7` BLOBs, hoisted `kind_id`,
/// `WITHOUT ROWID, STRICT` `incidence_v2`, `graph_meta.rev_seq`, and `node_vectors_v2.vec_rowid`.
pub const SQL_SCHEMA_V2_DDL: &str = "\
CREATE TABLE IF NOT EXISTS graph_meta (
    k TEXT PRIMARY KEY,
    v INTEGER NOT NULL
) WITHOUT ROWID, STRICT;
CREATE TABLE IF NOT EXISTS nodes_v2 (
    oid INTEGER PRIMARY KEY,
    uuid BLOB UNIQUE NOT NULL,
    key BLOB UNIQUE NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS edges_v2 (
    oid INTEGER PRIMARY KEY,
    uuid BLOB UNIQUE NOT NULL,
    kind_id INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    total_ns INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS idx_edges_v2_kind ON edges_v2(kind_id, oid);
CREATE TABLE IF NOT EXISTS incidence_v2 (
    edge_oid INTEGER NOT NULL,
    position INTEGER NOT NULL,
    node_oid INTEGER NOT NULL,
    PRIMARY KEY (edge_oid, position)
) WITHOUT ROWID, STRICT;
CREATE INDEX IF NOT EXISTS idx_incidence_v2_node_pos ON incidence_v2(node_oid, position, edge_oid);
CREATE TABLE IF NOT EXISTS node_vectors_v2 (
    vec_rowid INTEGER PRIMARY KEY,
    node_oid INTEGER NOT NULL,
    vec_kind TEXT NOT NULL,
    dim INTEGER NOT NULL,
    qvec BLOB NOT NULL,
    body_t2_hash TEXT NOT NULL DEFAULT '',
    UNIQUE (node_oid, vec_kind)
) STRICT;
CREATE INDEX IF NOT EXISTS idx_nv2_kind_t2 ON node_vectors_v2(vec_kind, body_t2_hash, node_oid);
CREATE INDEX IF NOT EXISTS idx_nv2_kind_rowid ON node_vectors_v2(vec_kind, vec_rowid, node_oid, body_t2_hash);
CREATE TABLE IF NOT EXISTS vector_slabs_v2 (
    slab_rowid INTEGER PRIMARY KEY,
    vec_kind TEXT UNIQUE NOT NULL,
    rev_seq INTEGER NOT NULL,
    row_count INTEGER NOT NULL,
    qvec_slab BLOB NOT NULL,
    meta_slab BLOB NOT NULL
) STRICT;";

/// Summary counts produced by [`migrate_v1_to_v2`].
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct V2MigrationStats {
    /// Nodes migrated into `nodes_v2`.
    pub nodes_migrated: usize,
    /// Edges migrated into `edges_v2` with hoisted `kind_id`.
    pub edges_migrated: usize,
    /// Incidence rows migrated into `incidence_v2`.
    pub incidences_migrated: usize,
    /// Vector rows migrated into `node_vectors_v2` with explicit `vec_rowid`.
    pub vectors_migrated: usize,
    /// Monotonic `graph_meta.rev_seq` value after migration.
    pub rev_seq: i64,
}

/// Parity report comparing v1 and v2 hypergraph tables after migration.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct V2ParityReport {
    /// True when node, edge, incidence, vector counts and edge signatures match bit-for-bit.
    pub exact_match: bool,
    /// Node count in v1 `nodes`.
    pub v1_nodes: usize,
    /// Node count in v2 `nodes_v2`.
    pub v2_nodes: usize,
    /// Edge count in v1 `edges`.
    pub v1_edges: usize,
    /// Edge count in v2 `edges_v2`.
    pub v2_edges: usize,
    /// Incidence count in v1 `incidence`.
    pub v1_incidences: usize,
    /// Incidence count in v2 `incidence_v2`.
    pub v2_incidences: usize,
    /// Vector count in v1 `node_vectors`.
    pub v1_vectors: usize,
    /// Vector count in v2 `node_vectors_v2`.
    pub v2_vectors: usize,
}

/// Encode a canonical 36-char hyphenated `UUIDv7` string into a 16-byte binary BLOB.
///
/// Falls back to a deterministic 16-byte FNV/fold hash if a legacy test key is non-UUID.
#[must_use]
pub fn uuid_str_to_blob16(uuid: &str) -> [u8; UUIDV7_BLOB_LEN] {
    if let Some(decoded) = try_parse_uuid_hex(uuid) {
        return decoded;
    }
    let mut out = [0u8; UUIDV7_BLOB_LEN];
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for &b in uuid.as_bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = h2.wrapping_mul(0x0100_0000_01b3) ^ u64::from(b);
    }
    out[..8].copy_from_slice(&h1.to_be_bytes());
    out[8..].copy_from_slice(&h2.to_be_bytes());
    out
}

/// Decode a 16-byte binary `UUIDv7` BLOB back to canonical lowercase hyphenated UUID text.
#[must_use]
pub fn blob16_to_uuid_str(blob: &[u8; UUIDV7_BLOB_LEN]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(36);
    for (idx, &byte) in blob.iter().enumerate() {
        if matches!(idx, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn try_parse_uuid_hex(uuid: &str) -> Option<[u8; UUIDV7_BLOB_LEN]> {
    let mut out = [0u8; UUIDV7_BLOB_LEN];
    let mut nibble_count = 0usize;
    let mut hi = 0u8;
    for b in uuid.bytes() {
        if b == b'-' {
            continue;
        }
        let val = hex_nibble(b)?;
        if nibble_count >= UUIDV7_BLOB_LEN * 2 {
            return None;
        }
        if nibble_count.is_multiple_of(2) {
            hi = val << 4;
        } else {
            out[nibble_count / 2] = hi | val;
        }
        nibble_count += 1;
    }
    (nibble_count == UUIDV7_BLOB_LEN * 2).then_some(out)
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Ensure Schema v2 tables, indexes, and `graph_meta` rows exist on `conn`.
pub fn ensure_schema_v2(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SQL_SCHEMA_V2_DDL)?;
    conn.execute(
        QueryFactory::SQL_V2_META_INIT,
        params![META_KEY_REV_SEQ, 0i64],
    )?;
    conn.execute(
        QueryFactory::SQL_V2_META_INIT,
        params![META_KEY_SCHEMA_V2, 1i64],
    )?;
    Ok(())
}

/// Read the current monotonic `graph_meta.rev_seq` counter (returns `0` if absent).
pub fn read_rev_seq(conn: &Connection) -> rusqlite::Result<i64> {
    let has_meta: i64 = conn.query_row(
        QueryFactory::SQL_TABLE_EXISTS,
        params![TABLE_GRAPH_META],
        |r| r.get(0),
    )?;
    if has_meta == 0 {
        return Ok(0);
    }
    let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_META_GET)?;
    Ok(stmt
        .query_row(params![META_KEY_REV_SEQ], |r| r.get::<_, i64>(0))
        .optional()?
        .unwrap_or(0))
}

/// Increment and return the monotonic `graph_meta.rev_seq` inside an active transaction.
pub fn bump_rev_seq(tx: &Transaction<'_>) -> rusqlite::Result<i64> {
    tx.execute(QueryFactory::SQL_V2_META_BUMP, params![META_KEY_REV_SEQ])?;
    let mut stmt = QueryFactory::prepare(tx, QueryFactory::SQL_V2_META_GET)?;
    stmt.query_row(params![META_KEY_REV_SEQ], |r| r.get::<_, i64>(0))
}

/// Atomically migrate all v1 hypergraph rows (`nodes`, `edges`, `incidence`, `node_vectors`)
/// into Schema v2 (`nodes_v2`, `edges_v2`, `incidence_v2`, `node_vectors_v2`).
pub fn migrate_v1_to_v2(conn: &mut Connection) -> io::Result<V2MigrationStats> {
    ensure_schema_v2(conn).map_err(sqlite_to_io)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sqlite_to_io)?;

    let node_oid_map = migrate_nodes_v1_to_v2(&tx).map_err(sqlite_to_io)?;
    let edge_kind_map = collect_v1_edge_kinds(&tx, &node_oid_map).map_err(sqlite_to_io)?;
    let edge_oid_map = migrate_edges_v1_to_v2(&tx, &edge_kind_map).map_err(sqlite_to_io)?;
    let incidences_migrated =
        migrate_incidences_v1_to_v2(&tx, &edge_oid_map, &node_oid_map).map_err(sqlite_to_io)?;
    let vectors_migrated = migrate_vectors_v1_to_v2(&tx, &node_oid_map).map_err(sqlite_to_io)?;
    let rev_seq = bump_rev_seq(&tx).map_err(sqlite_to_io)?;
    tx.commit().map_err(sqlite_to_io)?;

    Ok(V2MigrationStats {
        nodes_migrated: node_oid_map.len(),
        edges_migrated: edge_oid_map.len(),
        incidences_migrated,
        vectors_migrated,
        rev_seq,
    })
}

fn migrate_nodes_v1_to_v2(tx: &Transaction<'_>) -> rusqlite::Result<HashMap<String, i64>> {
    let mut sel = QueryFactory::prepare(tx, QueryFactory::SQL_V1_ALL_NODES)?;
    let rows: Vec<(String, Vec<u8>)> = sel
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut ins = QueryFactory::prepare(tx, QueryFactory::SQL_V2_INSERT_NODE)?;
    let mut lookup = QueryFactory::prepare(tx, QueryFactory::SQL_V2_NODE_OID_BY_KEY)?;
    let mut map = HashMap::with_capacity(rows.len());
    for (id, key) in rows {
        let uuid_blob = uuid_str_to_blob16(&id);
        ins.execute(params![uuid_blob.as_slice(), key.as_slice()])?;
        let oid: i64 = lookup.query_row(params![key.as_slice()], |r| r.get(0))?;
        map.insert(id, oid);
    }
    Ok(map)
}

fn collect_v1_edge_kinds(
    tx: &Transaction<'_>,
    node_oid_map: &HashMap<String, i64>,
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut sel = QueryFactory::prepare(tx, QueryFactory::SQL_V1_EDGE_SLOT0_NODES)?;
    let mut kinds = HashMap::new();
    let rows = sel.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (edge_id, node_id) = row?;
        if let Some(&kind_oid) = node_oid_map.get(&node_id) {
            kinds.insert(edge_id, kind_oid);
        }
    }
    Ok(kinds)
}

fn migrate_edges_v1_to_v2(
    tx: &Transaction<'_>,
    edge_kind_map: &HashMap<String, i64>,
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut sel = QueryFactory::prepare(tx, QueryFactory::SQL_V1_ALL_EDGES)?;
    let rows: Vec<(String, i64, i64)> = sel
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut ins = QueryFactory::prepare(tx, QueryFactory::SQL_V2_INSERT_EDGE)?;
    let mut lookup = QueryFactory::prepare(tx, QueryFactory::SQL_V2_EDGE_OID_BY_UUID)?;
    let mut map = HashMap::with_capacity(rows.len());
    for (id, samples, total_ns) in rows {
        let uuid_blob = uuid_str_to_blob16(&id);
        let kind_id = edge_kind_map.get(&id).copied().unwrap_or(0);
        ins.execute(params![uuid_blob.as_slice(), kind_id, samples, total_ns])?;
        let oid: i64 = lookup.query_row(params![uuid_blob.as_slice()], |r| r.get(0))?;
        map.insert(id, oid);
    }
    Ok(map)
}

fn migrate_incidences_v1_to_v2(
    tx: &Transaction<'_>,
    edge_oid_map: &HashMap<String, i64>,
    node_oid_map: &HashMap<String, i64>,
) -> rusqlite::Result<usize> {
    let mut sel = QueryFactory::prepare(tx, QueryFactory::SQL_V1_ALL_INCIDENCES)?;
    let rows: Vec<(String, String, i64)> = sel
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut ins = QueryFactory::prepare(tx, QueryFactory::SQL_V2_INSERT_INCIDENCE)?;
    let mut count = 0usize;
    for (edge_id, node_id, pos) in rows {
        if let (Some(&e_oid), Some(&n_oid)) =
            (edge_oid_map.get(&edge_id), node_oid_map.get(&node_id))
        {
            ins.execute(params![e_oid, pos, n_oid])?;
            count += 1;
        }
    }
    Ok(count)
}

fn migrate_vectors_v1_to_v2(
    tx: &Transaction<'_>,
    node_oid_map: &HashMap<String, i64>,
) -> rusqlite::Result<usize> {
    let mut sel = QueryFactory::prepare(tx, QueryFactory::SQL_V1_ALL_VECTORS)?;
    let rows: Vec<(String, String, i64, Vec<u8>, String)> = sel
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Vec<u8>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut ins = QueryFactory::prepare(tx, QueryFactory::SQL_V2_UPSERT_VECTOR)?;
    let mut count = 0usize;
    for (node_id, vec_kind, dim, qvec, t2_hash) in rows {
        if let Some(&n_oid) = node_oid_map.get(&node_id) {
            ins.execute(params![n_oid, vec_kind, dim, qvec.as_slice(), t2_hash])?;
            count += 1;
        }
    }
    Ok(count)
}

/// Verify lossless row-count and ordered edge-signature parity between v1 and v2 tables.
pub fn verify_v1_v2_parity(conn: &Connection) -> io::Result<V2ParityReport> {
    let counts = [
        count_rows(conn, "SELECT COUNT(*) FROM nodes")?,
        count_rows(conn, "SELECT COUNT(*) FROM nodes_v2")?,
        count_rows(conn, "SELECT COUNT(*) FROM edges")?,
        count_rows(conn, "SELECT COUNT(*) FROM edges_v2")?,
        count_rows(conn, "SELECT COUNT(*) FROM incidence")?,
        count_rows(conn, "SELECT COUNT(*) FROM incidence_v2")?,
        count_rows(conn, "SELECT COUNT(*) FROM node_vectors")?,
        count_rows(conn, "SELECT COUNT(*) FROM node_vectors_v2")?,
    ];
    let counts_match = counts[0] == counts[1]
        && counts[2] == counts[3]
        && counts[4] == counts[5]
        && counts[6] == counts[7];
    let sigs_match = collect_edge_signatures(conn, QueryFactory::SQL_V1_EDGE_SIGNATURES)?
        == collect_edge_signatures(conn, QueryFactory::SQL_V2_EDGE_SIGNATURES)?;

    Ok(V2ParityReport {
        exact_match: counts_match && sigs_match,
        v1_nodes: counts[0],
        v2_nodes: counts[1],
        v1_edges: counts[2],
        v2_edges: counts[3],
        v1_incidences: counts[4],
        v2_incidences: counts[5],
        v1_vectors: counts[6],
        v2_vectors: counts[7],
    })
}

fn count_rows(conn: &Connection, sql: &str) -> io::Result<usize> {
    let n: i64 = conn
        .query_row(sql, [], |r| r.get(0))
        .map_err(sqlite_to_io)?;
    Ok(usize::try_from(n).unwrap_or(0))
}

fn collect_edge_signatures(conn: &Connection, sql: &str) -> io::Result<BTreeSet<String>> {
    let mut stmt = QueryFactory::prepare(conn, sql).map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sqlite_to_io)?;
    let mut out = BTreeSet::new();
    for row in rows {
        out.insert(row.map_err(sqlite_to_io)?);
    }
    Ok(out)
}
