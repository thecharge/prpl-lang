//! Centralized `SQLite` query factory with named SQL constants, BLOB prefix range helpers,
//! and cached prepared-statement constructors (`prepare_cached`).
//!
//! Keeps raw SQL out of caller modules (`gates`, `cache`, `vectors`, `queries`, `pagination`,
//! `hypervec_analysis`) while guaranteeing uniform index-friendly BLOB prefix range seeks.

use super::blob_prefix_bounds;
use rusqlite::{CachedStatement, Connection};

/// Centralized factory for prepared `SQLite` hypergraph statements and BLOB prefix bounds.
pub struct QueryFactory;

impl QueryFactory {
    /// Select static `idx:*` edge IDs incident to a file node using BLOB prefix range seek.
    pub const SQL_STATIC_FILE_EDGES: &str = "
        SELECT i_file.edge_id
        FROM nodes n_file
        CROSS JOIN incidence i_file ON i_file.node_id = n_file.id
        CROSS JOIN incidence i_kind ON i_kind.edge_id = i_file.edge_id AND i_kind.position = 0
        CROSS JOIN nodes n_kind ON n_kind.id = i_kind.node_id
        WHERE n_file.key = ?1 AND n_kind.key >= ?2 AND n_kind.key < ?3";

    /// Delete `node_vectors` rows matching either of two BLOB key prefix ranges (`fn:` / `mut:`).
    pub const SQL_DELETE_FILE_VECTORS_DUAL_RANGE: &str = "
        DELETE FROM node_vectors WHERE node_id IN (
            SELECT id FROM nodes
            WHERE (key >= ?1 AND key < ?2) OR (key >= ?3 AND key < ?4)
        )";

    /// Delete `node_vectors` rows matching one BLOB key prefix range (`fn:<rel>::`).
    pub const SQL_DELETE_FILE_VECTORS_RANGE: &str = "
        DELETE FROM node_vectors WHERE node_id IN (
            SELECT id FROM nodes WHERE key >= ?1 AND key < ?2
        )";

    /// Select stale compiler-scoped edge IDs via BLOB prefix seek on `compiler:`.
    pub const SQL_GC_STALE_EDGES: &str = "
        SELECT i.edge_id
        FROM nodes n
        CROSS JOIN incidence i ON i.node_id = n.id
        WHERE n.key >= ?1 AND n.key < ?2
          AND n.key != ?3";

    /// Hydrate red-green query memos for a compiler digest using BLOB prefix bounds without `edges` join.
    pub const SQL_HYDRATE_QUERY_MEMOS: &str = "
        SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n3.key AS TEXT),
               COALESCE(CAST(n5.key AS TEXT), '')
        FROM nodes n2
        CROSS JOIN incidence i2 ON i2.node_id = n2.id AND i2.position = 2
        CROSS JOIN incidence i0 ON i0.edge_id = i2.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id
        CROSS JOIN incidence i1 ON i1.edge_id = i2.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = i2.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        LEFT JOIN incidence i5 ON i5.edge_id = i2.edge_id AND i5.position = 5
        LEFT JOIN nodes n5 ON n5.id = i5.node_id
        WHERE n2.key = ?1
          AND n0.key >= ?2 AND n0.key < ?3
          AND n1.key >= ?4 AND n1.key < ?5
          AND n3.key >= ?6 AND n3.key < ?7
        ORDER BY i2.edge_id ASC";

    /// Look up `file_sha:<sha>` at slot 4 for an indexed file key via BLOB prefix range.
    pub const SQL_STORED_FILE_SHA: &str = "
        SELECT CAST(n_sha.key AS TEXT)
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a66696c65'
        CROSS JOIN incidence i_sha ON i_sha.edge_id = i1.edge_id AND i_sha.position = 4
        CROSS JOIN nodes n_sha ON n_sha.id = i_sha.node_id
        WHERE n1.key = ?1 AND n_sha.key >= ?2 AND n_sha.key < ?3
        LIMIT 1";

    /// Collect owning `crate:*` seed units for a file key using BLOB prefix range seek.
    pub const SQL_COLLECT_SEED_UNITS: &str = "
        SELECT CAST(n_u.key AS TEXT)
        FROM nodes n_f
        CROSS JOIN incidence i_f ON i_f.node_id = n_f.id
        CROSS JOIN incidence i_u ON i_u.edge_id = i_f.edge_id
        CROSS JOIN nodes n_u ON n_u.id = i_u.node_id
        WHERE n_f.key = ?1 AND n_u.key >= ?2 AND n_u.key < ?3";

    /// Transitive workspace crate closure digest using `MATERIALIZED` CTE + slot-4 BLOB range.
    pub const SQL_CRATE_CLOSURE_DIGEST: &str = "
        WITH RECURSIVE deps(k) AS MATERIALIZED (
            SELECT ?1
            UNION
            SELECT CAST(n_dst.key AS TEXT)
            FROM deps
            CROSS JOIN nodes n_src ON n_src.key = CAST(deps.k AS BLOB)
            CROSS JOIN incidence i_src ON i_src.node_id = n_src.id AND i_src.position = 1
            CROSS JOIN incidence i_kind ON i_kind.edge_id = i_src.edge_id AND i_kind.position = 0
            CROSS JOIN nodes n_kind ON n_kind.id = i_kind.node_id AND n_kind.key = X'6964783a646570'
            CROSS JOIN incidence i_dst ON i_dst.edge_id = i_src.edge_id AND i_dst.position = 2
            CROSS JOIN nodes n_dst ON n_dst.id = i_dst.node_id
        )
        SELECT CAST(n_f.key AS TEXT), CAST(n_sha.key AS TEXT)
        FROM deps
        CROSS JOIN nodes n_u ON n_u.key = CAST(deps.k AS BLOB)
        CROSS JOIN incidence i_u ON i_u.node_id = n_u.id
        CROSS JOIN incidence i_k ON i_k.edge_id = i_u.edge_id AND i_k.position = 0
        CROSS JOIN nodes n_k ON n_k.id = i_k.node_id AND n_k.key = X'6964783a66696c65'
        CROSS JOIN incidence i_f ON i_f.edge_id = i_u.edge_id AND i_f.position = 1
        CROSS JOIN nodes n_f ON n_f.id = i_f.node_id
        CROSS JOIN incidence i_sha ON i_sha.edge_id = i_u.edge_id AND i_sha.position = 4
        CROSS JOIN nodes n_sha ON n_sha.id = i_sha.node_id
        WHERE n_sha.key >= ?2 AND n_sha.key < ?3";

    /// Query cross-module callee purity/readonly summaries (`idx:fn_summary`) without `edges` join.
    pub const SQL_CALLEE_SUMMARIES: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
               CAST(n3.key AS TEXT), CAST(n4.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        WHERE n0.key = CAST('idx:fn_summary' AS BLOB)";

    /// Keyset-paginated `idx:mut_site` scan ordered by `edge_id ASC` via `incidence_by_node_pos`.
    pub const SQL_MUT_SITES_PAGE: &str = "
        SELECT i0.edge_id, CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
               CAST(n5.key AS TEXT), CAST(n6.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
        CROSS JOIN nodes n5 ON n5.id = i5.node_id
        CROSS JOIN incidence i6 ON i6.edge_id = i0.edge_id AND i6.position = 6
        CROSS JOIN nodes n6 ON n6.id = i6.node_id
        WHERE n0.key = ?1 AND i0.edge_id > ?2
        ORDER BY i0.edge_id ASC
        LIMIT ?3";

    /// Keyset-paginated `node_vectors` scan via covering `idx_node_vectors_kind_node`.
    pub const SQL_VECTORS_PAGE: &str = "
        SELECT v.node_id, CAST(n.key AS TEXT), v.vec_kind, v.qvec, v.body_t2_hash
        FROM node_vectors v
        CROSS JOIN nodes n ON n.id = v.node_id
        WHERE v.vec_kind = ?1 AND v.node_id > ?2
        ORDER BY v.node_id ASC
        LIMIT ?3";

    /// Keyset-paginated Type-2 clone scan via covering `idx_nv_kind_t2(vec_kind, body_t2_hash, node_id)`.
    pub const SQL_TYPE2_VECTORS_PAGE: &str = "
        SELECT v.body_t2_hash, v.node_id, CAST(n.key AS TEXT)
        FROM node_vectors v
        CROSS JOIN nodes n ON n.id = v.node_id
        WHERE v.vec_kind = ?1 AND (v.body_t2_hash, v.node_id) > (?2, ?3)
        ORDER BY v.body_t2_hash ASC, v.node_id ASC
        LIMIT ?4";

    /// Keyset-paginated `run:gate` readout ordered by `edge_id ASC` via `incidence_by_node_pos`.
    pub const SQL_GATE_RUNS_PAGE: &str = "
        SELECT i0.edge_id, CAST(n1.key AS TEXT), CAST(n4.key AS TEXT), e.samples, e.total_ns
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN edges e ON e.id = i0.edge_id
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        WHERE n0.key = ?1 AND i0.edge_id > ?2
        ORDER BY i0.edge_id ASC
        LIMIT ?3";

    /// 3-way `UNION` bucket-node seek for violating `idx:fn` complexity/length/nesting edges.
    pub const SQL_BRACE_FN_VIOLATING_BUCKETS: &str = "
        WITH violating_edges(edge_id) AS MATERIALIZED (
            SELECT i.edge_id FROM nodes n
            CROSS JOIN incidence i ON i.node_id = n.id AND i.position = 3
            WHERE n.key = ?2
            UNION
            SELECT i.edge_id FROM nodes n
            CROSS JOIN incidence i ON i.node_id = n.id AND i.position = 4
            WHERE n.key = ?3
            UNION
            SELECT i.edge_id FROM nodes n
            CROSS JOIN incidence i ON i.node_id = n.id AND i.position = 5
            WHERE n.key = ?4
        )
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
               CAST(n3.key AS TEXT), CAST(n4.key AS TEXT), CAST(n5.key AS TEXT), e.samples
        FROM violating_edges ve
        CROSS JOIN edges e ON e.id = ve.edge_id
        CROSS JOIN incidence i0 ON i0.edge_id = ve.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
        CROSS JOIN incidence i1 ON i1.edge_id = ve.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = ve.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = ve.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = ve.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        CROSS JOIN incidence i5 ON i5.edge_id = ve.edge_id AND i5.position = 5
        CROSS JOIN nodes n5 ON n5.id = i5.node_id";

    /// Query 2-slot `(file, target)` edges by slot-0 kind without joining `edges`.
    pub const SQL_TWO_SLOT_EDGES_BY_KIND: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key = ?1";

    /// Query 3-slot `(slot1, slot2, slot3)` edges by slot-0 kind without joining `edges`.
    pub const SQL_THREE_SLOT_EDGES_BY_KIND: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), CAST(n3.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        WHERE n0.key = ?1";

    /// Query 2-slot `(slot1, slot2, samples)` observation edges by slot-0 kind.
    pub const SQL_TWO_SLOT_EDGE_SAMPLES_BY_KIND: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), e.samples
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN edges e ON e.id = i0.edge_id
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key = ?1";

    /// Stream C11 boundary sink file keys without `edges` join or `TEMP B-TREE`.
    pub const SQL_SUPPLY_CHAIN_C11_SINKS: &str = "
        SELECT CAST(n1.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        WHERE n0.key = ?1";

    /// Indexed `file:<rel> -> file_sha:<sha>` pairs driven from `idx:file` node.
    pub const SQL_INDEXED_FILE_SHAS: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n4.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        WHERE n0.key = X'6964783a66696c65'";

    /// Reference reverse-dependency recursive CTE with `AS MATERIALIZED`.
    pub const SQL_QUERY_AFFECTED_REF: &str = "
        WITH RECURSIVE rdeps(k) AS MATERIALIZED (
            SELECT ?1
            UNION
            SELECT CAST(n_src.key AS TEXT)
            FROM rdeps
            CROSS JOIN nodes n_dst ON n_dst.key = CAST(rdeps.k AS BLOB)
            CROSS JOIN incidence i_dst ON i_dst.node_id = n_dst.id AND i_dst.position = 2
            CROSS JOIN incidence i_kind ON i_kind.edge_id = i_dst.edge_id AND i_kind.position = 0
            CROSS JOIN nodes n_kind ON n_kind.id = i_kind.node_id AND n_kind.key = X'6964783a646570'
            CROSS JOIN incidence i_src ON i_src.edge_id = i_dst.edge_id AND i_src.position = 1
            CROSS JOIN nodes n_src ON n_src.id = i_src.node_id
        )
        SELECT k FROM rdeps";

    /// Count edges of a given slot-0 kind via covering `incidence_by_node_pos`.
    pub const SQL_COUNT_EDGES_BY_KIND: &str = "
        SELECT COUNT(*)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        WHERE n0.key = ?1";

    /// Select edge IDs of a given slot-0 kind via covering `incidence_by_node_pos`.
    pub const SQL_EDGES_BY_KIND: &str = "
        SELECT i0.edge_id
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        WHERE n0.key = ?1";

    /// Count `run:mutant` edges matching a specific slot-4 status node.
    pub const SQL_COUNT_MUTANT_STATUS: &str = "
        SELECT COUNT(*)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        WHERE n0.key = X'72756e3a6d7574616e74' AND n4.key = ?1";

    /// Check cached passing `run:gate` edge driven by `input:<digest>` without `TEMP B-TREE`.
    pub const SQL_CHECK_GATE_CACHED: &str = "
        SELECT e.total_ns
        FROM nodes n2
        CROSS JOIN incidence i2 ON i2.node_id = n2.id AND i2.position = 2
        CROSS JOIN edges e ON e.id = i2.edge_id
        CROSS JOIN incidence i0 ON i0.edge_id = i2.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a67617465'
        CROSS JOIN incidence i1 ON i1.edge_id = i2.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?1
        CROSS JOIN incidence i3 ON i3.edge_id = i2.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
        CROSS JOIN incidence i4 ON i4.edge_id = i2.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = X'7374617475733a6f6b'
        WHERE n2.key = ?2
        ORDER BY i2.edge_id DESC
        LIMIT 1";

    /// Find existing `run:gate` edge ID for aggregation without `edges` join or `TEMP B-TREE`.
    pub const SQL_FIND_GATE_RUN: &str = "
        SELECT i2.edge_id
        FROM nodes n2
        CROSS JOIN incidence i2 ON i2.node_id = n2.id AND i2.position = 2
        CROSS JOIN incidence i0 ON i0.edge_id = i2.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a67617465'
        CROSS JOIN incidence i1 ON i1.edge_id = i2.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?1
        CROSS JOIN incidence i3 ON i3.edge_id = i2.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
        CROSS JOIN incidence i4 ON i4.edge_id = i2.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = ?4
        WHERE n2.key = ?2
        ORDER BY i2.edge_id DESC
        LIMIT 1";

    /// Find existing `obs:*` edge ID for aggregation without `edges` join or `TEMP B-TREE`.
    pub const SQL_FIND_OBSERVATION: &str = "
        SELECT i1.edge_id
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
        CROSS JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?3
        WHERE n1.key = ?2
        ORDER BY i1.edge_id DESC
        LIMIT 1";

    /// Check cached killed `run:mutant` edge driven by `mut_id:<id>` without `edges` join or `TEMP B-TREE`.
    pub const SQL_CHECK_MUTANT_KILLED: &str = "
        SELECT CAST(n5.key AS TEXT)
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a6d7574616e74'
        CROSS JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?2
        CROSS JOIN incidence i3 ON i3.edge_id = i1.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
        CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = X'7374617475733a6b696c6c6564'
        CROSS JOIN incidence i5 ON i5.edge_id = i1.edge_id AND i5.position = 5
        CROSS JOIN nodes n5 ON n5.id = i5.node_id
        WHERE n1.key = ?1
        ORDER BY i1.edge_id DESC
        LIMIT 1";

    /// Find existing `run:mutant` edge ID for aggregation without `edges` join or `TEMP B-TREE`.
    pub const SQL_FIND_MUTANT_RUN: &str = "
        SELECT i1.edge_id
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a6d7574616e74'
        CROSS JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?2
        CROSS JOIN incidence i3 ON i3.edge_id = i1.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
        CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = ?4
        WHERE n1.key = ?1
        ORDER BY i1.edge_id DESC
        LIMIT 1";

    /// Confirmed `run:fuzz_trace` crash `(target, branch)` pairs without `edges` join or `TEMP B-TREE`.
    pub const SQL_FUZZ_CRASHES: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n3.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = X'7374617475733a6372617368'
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        WHERE n0.key = ?1
        ORDER BY i0.edge_id DESC";

    /// Load `(kind, fn_key, cc, lines)` stats for triage clone filtering driven from `nodes`.
    pub const SQL_FN_TRIAGE_STATS: &str = "
        SELECT CAST(n0.key AS TEXT), CAST(n2.key AS TEXT), e.samples, e.total_ns
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN edges e ON e.id = i0.edge_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key IN (?1, ?2) AND e.total_ns > 0";

    /// Parser coverage: indexed files by language node key (driven from `idx:file`).
    pub const SQL_PARSER_COV_FILES: &str = "
        SELECT CAST(n2.key AS TEXT), COUNT(*)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key = X'6964783a66696c65'
        GROUP BY n2.key";

    /// Parser coverage: indexed functions per language via materialized CTEs.
    pub const SQL_PARSER_COV_FNS: &str = "
        WITH file_langs(file_nid, lang_nid) AS MATERIALIZED (
            SELECT i1.node_id, i2.node_id
            FROM nodes n0
            CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
            CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
            CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
            WHERE n0.key = X'6964783a66696c65'
        ),
        fn_counts(file_nid, cnt) AS MATERIALIZED (
            SELECT i1.node_id, COUNT(*)
            FROM nodes n0
            CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
            CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
            WHERE n0.key = X'6964783a666e'
            GROUP BY i1.node_id
        )
        SELECT CAST(n_lang.key AS TEXT), SUM(fc.cnt)
        FROM fn_counts fc
        JOIN file_langs fl ON fl.file_nid = fc.file_nid
        JOIN nodes n_lang ON n_lang.id = fl.lang_nid
        GROUP BY n_lang.key";

    /// Parser coverage: native PRPL declarations (`idx:decl_raw`).
    pub const SQL_PARSER_COV_PRPL: &str = "
        SELECT 'lang:prpl', COUNT(*)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        WHERE n0.key = X'6964783a6465636c5f726177'";

    /// Parser coverage: parse failures per language (`idx:parse_fail`).
    pub const SQL_PARSER_COV_FAILS: &str = "
        SELECT CAST(n2.key AS TEXT), COUNT(*)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key = X'6964783a70617273655f6661696c'
        GROUP BY n2.key";

    /// Load property hypergraph edges for HGNN diffusion without joining `edges`.
    pub const SQL_PROPERTY_HYPERGRAPH: &str = "
        SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n2.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        LEFT JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        LEFT JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key IN (?1, ?2, ?3, ?4, ?5)";

    /// Load ordered static `idx:*` edge signatures using BLOB prefix bounds and `GROUP_CONCAT`.
    pub const SQL_STATIC_EDGE_SIGNATURES: &str = "
        SELECT GROUP_CONCAT(CAST(n.key AS TEXT), '|' ORDER BY i.position)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i ON i.edge_id = i0.edge_id
        CROSS JOIN nodes n ON n.id = i.node_id
        WHERE n0.key >= ?1 AND n0.key < ?2
        GROUP BY i0.edge_id";

    /// Check whether a named table exists in `sqlite_master`.
    pub const SQL_TABLE_EXISTS: &str =
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1";

    /// Initialize a `graph_meta` integer key if absent (`Schema v2`).
    pub const SQL_V2_META_INIT: &str = "INSERT OR IGNORE INTO graph_meta(k, v) VALUES(?1, ?2)";

    /// Read a `graph_meta` integer key (`Schema v2`).
    pub const SQL_V2_META_GET: &str = "SELECT v FROM graph_meta WHERE k = ?1";

    /// Atomically increment a `graph_meta` integer key (`Schema v2`).
    pub const SQL_V2_META_BUMP: &str =
        "INSERT INTO graph_meta(k, v) VALUES(?1, 1) ON CONFLICT(k) DO UPDATE SET v = v + 1";

    /// Read all v1 `nodes(id, key)` ordered by `id` for v1->v2 migration.
    pub const SQL_V1_ALL_NODES: &str = "SELECT id, key FROM nodes ORDER BY id ASC";

    /// Read all v1 `edges(id, samples, total_ns)` ordered by `id` for v1->v2 migration.
    pub const SQL_V1_ALL_EDGES: &str = "SELECT id, samples, total_ns FROM edges ORDER BY id ASC";

    /// Read slot-0 node IDs for v1 edges to hoist `kind_id` onto `edges_v2`.
    pub const SQL_V1_EDGE_SLOT0_NODES: &str =
        "SELECT edge_id, node_id FROM incidence WHERE position = 0";

    /// Read all v1 `incidence(edge_id, node_id, position)` for v1->v2 migration.
    pub const SQL_V1_ALL_INCIDENCES: &str =
        "SELECT edge_id, node_id, position FROM incidence ORDER BY edge_id ASC, position ASC";

    /// Read all v1 `node_vectors` rows for v1->v2 migration.
    pub const SQL_V1_ALL_VECTORS: &str = "SELECT node_id, vec_kind, dim, qvec, body_t2_hash FROM node_vectors ORDER BY node_id ASC, vec_kind ASC";

    /// Insert a node into Schema v2 `nodes_v2(uuid, key)`.
    pub const SQL_V2_INSERT_NODE: &str = "INSERT OR IGNORE INTO nodes_v2(uuid, key) VALUES(?1, ?2)";

    /// Resolve a Schema v2 node `oid` by its exact BLOB `key`.
    pub const SQL_V2_NODE_OID_BY_KEY: &str = "SELECT oid FROM nodes_v2 WHERE key = ?1";

    /// Preload all Schema v2 `(key, oid)` pairs for `V2BatchWriter` interning.
    pub const SQL_V2_PRELOAD_NODES: &str = "SELECT key, oid FROM nodes_v2";

    /// Read current maximum `oid` from `nodes_v2` or `edges_v2`.
    pub const SQL_V2_MAX_NODE_OID: &str = "SELECT COALESCE(MAX(oid), 0) FROM nodes_v2";

    /// Read current maximum `oid` from `edges_v2`.
    pub const SQL_V2_MAX_EDGE_OID: &str = "SELECT COALESCE(MAX(oid), 0) FROM edges_v2";

    /// Insert an edge into Schema v2 `edges_v2(uuid, kind_id, samples, total_ns)`.
    pub const SQL_V2_INSERT_EDGE: &str =
        "INSERT OR IGNORE INTO edges_v2(uuid, kind_id, samples, total_ns) VALUES(?1, ?2, ?3, ?4)";

    /// Resolve a Schema v2 edge `oid` by its 16-byte binary `uuid`.
    pub const SQL_V2_EDGE_OID_BY_UUID: &str = "SELECT oid FROM edges_v2 WHERE uuid = ?1";

    /// Insert an incidence row into Schema v2 `incidence_v2(edge_oid, position, node_oid)`.
    pub const SQL_V2_INSERT_INCIDENCE: &str =
        "INSERT OR IGNORE INTO incidence_v2(edge_oid, position, node_oid) VALUES(?1, ?2, ?3)";

    /// Upsert a vector row into Schema v2 `node_vectors_v2`.
    pub const SQL_V2_UPSERT_VECTOR: &str = "INSERT OR REPLACE INTO node_vectors_v2(node_oid, vec_kind, dim, qvec, body_t2_hash) \
         VALUES(?1, ?2, ?3, ?4, ?5)";

    /// Reserve a 64-byte `zeroblob` vector slot in `node_vectors_v2` for `Blob::reopen` writes.
    pub const SQL_V2_RESERVE_VECTOR_SLOT: &str = "INSERT OR REPLACE INTO node_vectors_v2(node_oid, vec_kind, dim, qvec, body_t2_hash) \
         VALUES(?1, ?2, ?3, zeroblob(64), ?4)";

    /// Look up `vec_rowid` for `(node_oid, vec_kind)` in `node_vectors_v2`.
    pub const SQL_V2_VECTOR_ROWID: &str =
        "SELECT vec_rowid FROM node_vectors_v2 WHERE node_oid = ?1 AND vec_kind = ?2";

    /// Load Schema v2 vector metadata and SQ8 payload `(vec_rowid, node_oid, key, body_t2_hash, qvec)` in a single pass.
    pub const SQL_V2_VECTOR_META_BY_KIND: &str = "
        SELECT v.vec_rowid, v.node_oid, n.key, v.body_t2_hash, v.qvec
        FROM node_vectors_v2 v
        CROSS JOIN nodes_v2 n ON n.oid = v.node_oid
        WHERE v.vec_kind = ?1
        ORDER BY v.vec_rowid ASC";

    /// Count Schema v2 vectors of a given `vec_kind` via covering index for exact slab pre-sizing.
    pub const SQL_V2_VECTOR_COUNT_BY_KIND: &str =
        "SELECT COUNT(*) FROM node_vectors_v2 WHERE vec_kind = ?1";

    /// Look up packed slab header `(slab_rowid, rev_seq, row_count)` for `vec_kind`.
    pub const SQL_V2_SLAB_HEADER_BY_KIND: &str =
        "SELECT slab_rowid, rev_seq, row_count FROM vector_slabs_v2 WHERE vec_kind = ?1";

    /// Load packed slab header, contiguous BLOB payloads, and current `rev_seq` in one indexed query.
    pub const SQL_V2_SLAB_FULL_BY_KIND: &str = "SELECT s.rev_seq, s.row_count, s.qvec_slab, s.meta_slab, m.v \
         FROM vector_slabs_v2 s \
         CROSS JOIN graph_meta m ON m.k = ?2 \
         WHERE s.vec_kind = ?1";

    /// Reserve a packed slab row with `zeroblob` payloads for `Blob` streaming writes.
    pub const SQL_V2_RESERVE_SLAB: &str = "INSERT OR REPLACE INTO vector_slabs_v2(vec_kind, rev_seq, row_count, qvec_slab, meta_slab) \
         VALUES(?1, ?2, ?3, zeroblob(?4), zeroblob(?5))";

    /// Load v1 vector metadata `(rowid, node_rowid, key, body_t2_hash)` for `Blob::reopen`.
    pub const SQL_V1_VECTOR_META_BY_KIND: &str = "
        SELECT v.rowid, n.rowid, CAST(n.key AS TEXT), v.body_t2_hash
        FROM node_vectors v
        CROSS JOIN nodes n ON n.id = v.node_id
        WHERE v.vec_kind = ?1
        ORDER BY v.rowid ASC";

    /// Canonical edge signatures for v1 tables (used in v1->v2 parity verification).
    pub const SQL_V1_EDGE_SIGNATURES: &str = "
        SELECT GROUP_CONCAT(CAST(n.key AS TEXT), '|' ORDER BY i.position)
        FROM incidence i
        CROSS JOIN nodes n ON n.id = i.node_id
        GROUP BY i.edge_id";

    /// Canonical edge signatures for v2 tables (used in v1->v2 parity verification).
    pub const SQL_V2_EDGE_SIGNATURES: &str = "
        SELECT GROUP_CONCAT(CAST(n.key AS TEXT), '|' ORDER BY i.position)
        FROM incidence_v2 i
        CROSS JOIN nodes_v2 n ON n.oid = i.node_oid
        GROUP BY i.edge_oid";

    /// Look up a single v1 node `(id, key)` by `SQLite` `rowid` for `O(|delta|)` WAL sync.
    pub const SQL_NODE_BY_ROWID: &str = "SELECT id, CAST(key AS TEXT) FROM nodes WHERE rowid = ?1";

    /// Look up a single v1 edge `(id, samples, total_ns)` by `SQLite` `rowid` for `O(|delta|)` WAL sync.
    pub const SQL_EDGE_BY_ROWID: &str = "SELECT id, samples, total_ns FROM edges WHERE rowid = ?1";

    /// Load `(node_id, node_key, position)` incidences for one `edge_id` during WAL sync.
    pub const SQL_INCIDENCE_FOR_EDGE: &str = "
        SELECT i.node_id, CAST(n.key AS TEXT), i.position
        FROM incidence i
        CROSS JOIN nodes n ON n.id = i.node_id
        WHERE i.edge_id = ?1
        ORDER BY i.position ASC";

    /// Check whether a v1 `edge_id` still exists in `edges` during WAL delete sync.
    pub const SQL_EDGE_EXISTS_BY_ID: &str = "SELECT COUNT(*) FROM edges WHERE id = ?1";

    /// Query 4-slot `(slot1, slot2, slot3, slot4)` edges by slot-0 kind without joining `edges`.
    pub const SQL_FOUR_SLOT_EDGES_BY_KIND: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT),
               CAST(n3.key AS TEXT), CAST(n4.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
        CROSS JOIN nodes n3 ON n3.id = i3.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
        WHERE n0.key = ?1";

    /// Prepare a cached statement from any named `QueryFactory` SQL constant.
    pub fn prepare<'conn>(
        conn: &'conn Connection,
        sql: &str,
    ) -> rusqlite::Result<CachedStatement<'conn>> {
        conn.prepare_cached(sql)
    }

    /// Initialize `catalog.sqlite` tables for 64-shard federation (`Task 4.11`).
    pub const SQL_SHARD_CATALOG_INIT: &str = "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        CREATE TABLE IF NOT EXISTS shard_catalog (
            shard_id INTEGER PRIMARY KEY,
            rel_path TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS cross_shard_edges (
            src_shard INTEGER NOT NULL,
            dst_shard INTEGER NOT NULL,
            weight INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (src_shard, dst_shard)
        ) WITHOUT ROWID;";

    /// Upsert a shard registration row into `catalog.sqlite` (`Task 4.11`).
    pub const SQL_SHARD_UPSERT_META: &str =
        "INSERT OR REPLACE INTO shard_catalog(shard_id, rel_path) VALUES(?1, ?2)";

    /// Upsert/increment a cross-shard summary edge weight in `catalog.sqlite` (`Task 4.11`).
    pub const SQL_SHARD_UPSERT_CROSS_EDGE: &str = "
        INSERT INTO cross_shard_edges(src_shard, dst_shard, weight) VALUES(?1, ?2, ?3)
        ON CONFLICT(src_shard, dst_shard) DO UPDATE SET weight = weight + excluded.weight";

    /// Load all cross-shard summary edges from `catalog.sqlite` (`Task 4.11`).
    pub const SQL_SHARD_LOAD_CROSS_EDGES: &str =
        "SELECT src_shard, dst_shard, weight FROM cross_shard_edges ORDER BY src_shard, dst_shard";

    /// Non-blocking `WAL` passive checkpoint statement (`Task 4.11`).
    pub const SQL_PRAGMA_WAL_CHECKPOINT_PASSIVE: &str = "PRAGMA wal_checkpoint(PASSIVE)";

    /// Static `ATTACH DATABASE` templates for bounded `K <= 4` federation slots (`Task 4.11`).
    pub const SQL_ATTACH_SHARD_SLOTS: [&str; 4] = [
        "ATTACH DATABASE ?1 AS shard0",
        "ATTACH DATABASE ?1 AS shard1",
        "ATTACH DATABASE ?1 AS shard2",
        "ATTACH DATABASE ?1 AS shard3",
    ];

    /// Static `DETACH DATABASE` templates for bounded `K <= 4` federation slots (`Task 4.11`).
    pub const SQL_DETACH_SHARD_SLOTS: [&str; 4] = [
        "DETACH DATABASE shard0",
        "DETACH DATABASE shard1",
        "DETACH DATABASE shard2",
        "DETACH DATABASE shard3",
    ];

    /// Static keyset node queries for bounded `K <= 4` attached shards (`Task 4.11`).
    pub const SQL_KEYSET_NODES_SHARD_SLOTS: [&str; 4] = [
        "SELECT id, CAST(key AS TEXT) FROM shard0.nodes WHERE key > ?1 ORDER BY key ASC LIMIT ?2",
        "SELECT id, CAST(key AS TEXT) FROM shard1.nodes WHERE key > ?1 ORDER BY key ASC LIMIT ?2",
        "SELECT id, CAST(key AS TEXT) FROM shard2.nodes WHERE key > ?1 ORDER BY key ASC LIMIT ?2",
        "SELECT id, CAST(key AS TEXT) FROM shard3.nodes WHERE key > ?1 ORDER BY key ASC LIMIT ?2",
    ];

    /// Select the static `ATTACH DATABASE` SQL template for slot `0..4`.
    #[must_use]
    pub const fn shard_attach_sql(slot: usize) -> &'static str {
        Self::SQL_ATTACH_SHARD_SLOTS[slot & 3]
    }

    /// Select the static `DETACH DATABASE` SQL template for slot `0..4`.
    #[must_use]
    pub const fn shard_detach_sql(slot: usize) -> &'static str {
        Self::SQL_DETACH_SHARD_SLOTS[slot & 3]
    }

    /// Select the static keyset node query SQL template for attached slot `0..4`.
    #[must_use]
    pub const fn shard_keyset_nodes_sql(slot: usize) -> &'static str {
        Self::SQL_KEYSET_NODES_SHARD_SLOTS[slot & 3]
    }

    /// Insert a new graph snapshot (fails with constraint violation if `snap_id` already exists).
    pub const SQL_INSERT_SNAPSHOT: &str = "
        INSERT INTO graph_snapshots(
            snap_id, created_at, edges_json, vectors_json,
            git_commit, compiler_digest, schema_version, index_digest, merkle_root
        ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

    /// Upsert a graph snapshot (`--force` overwrite path).
    pub const SQL_UPSERT_SNAPSHOT: &str = "
        INSERT OR REPLACE INTO graph_snapshots(
            snap_id, created_at, edges_json, vectors_json,
            git_commit, compiler_digest, schema_version, index_digest, merkle_root
        ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

    /// Load a persisted graph snapshot by `snap_id`.
    pub const SQL_LOAD_SNAPSHOT: &str = "
        SELECT edges_json, vectors_json, git_commit, compiler_digest,
               schema_version, index_digest, merkle_root
        FROM graph_snapshots WHERE snap_id = ?1";

    /// Compute incident degree per node key for hypervec analysis.
    pub const SQL_NODE_DEGREES: &str = "
        SELECT CAST(n.key AS TEXT), COUNT(*)
        FROM incidence i JOIN nodes n ON n.id = i.node_id
        GROUP BY n.key";

    /// Load quantized function vectors ordered by node key for a given `vec_kind`.
    pub const SQL_FN_VECTORS_BY_KIND: &str = "
        SELECT CAST(n.key AS TEXT), v.qvec
        FROM node_vectors v JOIN nodes n ON n.id = v.node_id
        WHERE v.vec_kind = ?1 ORDER BY n.key";

    /// Load directed dependency edges (`idx:dep`, `idx:c11_sink`, `idx:call`) without joining `edges`.
    pub const SQL_DEPENDENCY_GRAPH: &str = "
        SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT)
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN nodes n1 ON n1.id = i1.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        WHERE n0.key IN (?1, ?2, ?3)";

    /// Check whether a node with the given exact BLOB key exists.
    pub const SQL_NODE_EXISTS_BY_KEY: &str = "SELECT 1 FROM nodes WHERE key = ?1 LIMIT 1";

    /// Count total rows in `nodes` for CSR revision tokens.
    pub const SQL_COUNT_NODES: &str = "SELECT COUNT(*) FROM nodes";

    /// Count total rows and max edge ID in `edges` for CSR revision tokens.
    pub const SQL_EDGE_REVISION_SUMMARY: &str = "SELECT COUNT(*), COALESCE(MAX(id), '') FROM edges";

    /// Count total rows in `incidence` for CSR parity verification.
    pub const SQL_COUNT_INCIDENCE: &str = "SELECT COUNT(*) FROM incidence";

    /// Load ordered `(id, key)` node table for full `PackedCsrGraph` projection.
    pub const SQL_CSR_NODE_TABLE: &str = "SELECT id, CAST(key AS TEXT) FROM nodes ORDER BY id";

    /// Load ordered `(id, samples, total_ns)` edge table for full `PackedCsrGraph` projection.
    pub const SQL_CSR_EDGE_TABLE: &str = "SELECT id, samples, total_ns FROM edges ORDER BY id";

    /// Load ordered `(edge_id, node_id, position)` incidence table for `PackedCsrGraph` projection.
    pub const SQL_CSR_INCIDENCE_TABLE: &str =
        "SELECT edge_id, node_id, position FROM incidence ORDER BY edge_id, position";

    /// Compute half-open `[lo, hi)` BLOB prefix range bounds for known ASCII prefixes.
    #[must_use]
    pub fn prefix_bounds(prefix: &[u8]) -> (Vec<u8>, Vec<u8>) {
        blob_prefix_bounds(prefix).unwrap_or_default()
    }
}
