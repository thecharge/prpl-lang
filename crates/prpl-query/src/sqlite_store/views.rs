//! Read-only `SQLite` hypergraph policy views (`v_*`) and safe HQL query execution.
//!
//! Exposes every area of the 3-table `UUIDv7` hypergraph (`nodes`, `edges`, `incidence`,
//! `node_vectors`) as clean, documented read-only SQL views for off-codebase `hql` and
//! `prpl` policy rules without mutating the store or allowing runaway queries.

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

/// Default maximum rows returned by a single read-only HQL policy query.
pub const DEFAULT_HQL_MAX_ROWS: usize = 500;

/// Default maximum `SQLite` progress-handler ticks (`1 tick = 1000 VM ops`).
pub const DEFAULT_HQL_MAX_STEPS: i32 = 50_000;

const PROGRESS_HANDLER_INTERVAL: i32 = 1_000;

const FORBIDDEN_SQL_KEYWORDS: &[&str] = &[
    "INSERT",
    "UPDATE",
    "DELETE",
    "DROP",
    "ALTER",
    "ATTACH",
    "DETACH",
    "PRAGMA",
    "VACUUM",
    "REPLACE",
    "CREATE",
    "REINDEX",
    "SAVEPOINT",
    "RELEASE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "LOAD_EXTENSION",
];

/// DDL creating all 20 read-only hypergraph policy views (`CREATE VIEW IF NOT EXISTS`).
pub const SQL_CREATE_POLICY_VIEWS: &str = r#"
CREATE VIEW IF NOT EXISTS v_files AS
WITH parse_fails AS MATERIALIZED (
    SELECT ip1.node_id AS file_node_id
    FROM nodes np0
    CROSS JOIN incidence ip0 ON ip0.node_id = np0.id AND ip0.position = 0
    CROSS JOIN incidence ip1 ON ip1.edge_id = ip0.edge_id AND ip1.position = 1
    WHERE np0.key = X'6964783a70617273655f6661696c'
)
SELECT
    i1.node_id AS node_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS path,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 5) = 'lang:' THEN substr(CAST(n2.key AS TEXT), 6) ELSE CAST(n2.key AS TEXT) END AS language,
    e.samples AS lines,
    CASE WHEN EXISTS (SELECT 1 FROM parse_fails pf WHERE pf.file_node_id = i1.node_id) THEN 1 ELSE 0 END AS parse_failed
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN edges e ON e.id = i0.edge_id
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a66696c65';

CREATE VIEW IF NOT EXISTS v_functions AS
WITH file_langs AS MATERIALIZED (
    SELECT
        if1.node_id AS file_node_id,
        CASE WHEN substr(CAST(nl.key AS TEXT), 1, 5) = 'lang:' THEN substr(CAST(nl.key AS TEXT), 6) ELSE CAST(nl.key AS TEXT) END AS language
    FROM nodes nf0
    CROSS JOIN incidence if0 ON if0.node_id = nf0.id AND if0.position = 0
    CROSS JOIN incidence if1 ON if1.edge_id = if0.edge_id AND if1.position = 1
    CROSS JOIN incidence if2 ON if2.edge_id = if0.edge_id AND if2.position = 2
    CROSS JOIN nodes nl ON nl.id = if2.node_id
    WHERE nf0.key = X'6964783a66696c65'
)
SELECT
    i2.node_id AS node_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS name,
    COALESCE((SELECT fl.language FROM file_langs fl WHERE fl.file_node_id = i1.node_id LIMIT 1), 'unknown') AS language,
    0 AS line_start,
    e.total_ns AS line_end,
    e.total_ns AS lines,
    e.samples AS cyclomatic,
    e.samples AS cognitive
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN edges e ON e.id = i0.edge_id
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a666e'
UNION ALL
SELECT
    i2.node_id AS node_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 9) = 'file_ast:' THEN substr(CAST(n1.key AS TEXT), 10) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 9) = 'decl_raw:' THEN substr(CAST(n2.key AS TEXT), 10) ELSE CAST(n2.key AS TEXT) END AS name,
    'prpl' AS language,
    0 AS line_start,
    e.total_ns AS line_end,
    e.total_ns AS lines,
    e.samples AS cyclomatic,
    e.samples AS cognitive
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN edges e ON e.id = i0.edge_id
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a6465636c5f726177';

CREATE VIEW IF NOT EXISTS v_edges AS
SELECT
    e.id AS edge_id,
    CAST(n0.key AS TEXT) AS kind,
    COALESCE(CAST(n1.key AS TEXT), '') AS label,
    '{"samples":' || e.samples || ',"total_ns":' || e.total_ns || '}' AS meta_json
FROM edges e
CROSS JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
CROSS JOIN nodes n0 ON n0.id = i0.node_id
LEFT JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
LEFT JOIN nodes n1 ON n1.id = i1.node_id;

CREATE VIEW IF NOT EXISTS v_calls AS
SELECT
    i2.node_id AS caller_id,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS caller_name,
    i3.node_id AS callee_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 7) = 'fn_sym:' THEN substr(CAST(n3.key AS TEXT), 8) ELSE CAST(n3.key AS TEXT) END AS callee_name,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
CROSS JOIN nodes n3 ON n3.id = i3.node_id
WHERE n0.key = X'6964783a666e5f63616c6c'
UNION ALL
SELECT
    i1.node_id AS caller_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 9) = 'decl_raw:' THEN substr(CAST(n1.key AS TEXT), 10) ELSE CAST(n1.key AS TEXT) END AS caller_name,
    i2.node_id AS callee_id,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 7) = 'callee:' THEN substr(CAST(n2.key AS TEXT), 8) ELSE CAST(n2.key AS TEXT) END AS callee_name,
    '' AS file
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a63616c6c';

CREATE VIEW IF NOT EXISTS v_imports AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 9) = 'file_ast:' THEN substr(CAST(n1.key AS TEXT), 10) ELSE CAST(n1.key AS TEXT) END AS source_file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 4) = 'use:' THEN substr(CAST(n2.key AS TEXT), 5) ELSE CAST(n2.key AS TEXT) END AS target_module
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a757365'
UNION ALL
SELECT
    CAST(n1.key AS TEXT) AS source_file,
    CAST(n2.key AS TEXT) AS target_module
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key IN (X'6964783a646570', X'6964783a6578745f646570');

CREATE VIEW IF NOT EXISTS v_receipts AS
SELECT
    e.id AS receipt_id,
    'gate' AS kind,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'gate:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS subject,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 7) = 'status:' THEN substr(CAST(n4.key AS TEXT), 8) ELSE CAST(n4.key AS TEXT) END AS status,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 6) = 'input:' THEN substr(CAST(n2.key AS TEXT), 7) ELSE CAST(n2.key AS TEXT) END AS digest,
    e.samples AS score_pct,
    e.total_ns / 1000000 AS elapsed_ms,
    e.id AS recorded_at
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN edges e ON e.id = i0.edge_id
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
CROSS JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
CROSS JOIN nodes n4 ON n4.id = i4.node_id
WHERE n0.key = X'72756e3a67617465';

CREATE VIEW IF NOT EXISTS v_mutants AS
WITH
    gate_kind AS MATERIALIZED (
        SELECT id FROM nodes WHERE key = X'72756e3a67617465'
    ),
    mut_kind AS MATERIALIZED (
        SELECT id FROM nodes WHERE key = X'72756e3a6d7574616e74'
    ),
    latest_gate_edge AS MATERIALIZED (
        SELECT
            substr(CAST(n1.key AS TEXT), 17) AS crate_name,
            MAX(e.rowid) AS max_rowid
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN edges e ON e.id = i1.edge_id
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN gate_kind gk ON gk.id = i0.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
        CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
        WHERE n1.key >= X'676174653a6d75745f62756e646c653a'
          AND n1.key < X'676174653a6d75745f62756e646c653b'
        GROUP BY n1.key
    ),
    latest_gate AS MATERIALIZED (
        SELECT
            lge.crate_name,
            CASE WHEN substr(CAST(n2.key AS TEXT), 1, 6) = 'input:' THEN substr(CAST(n2.key AS TEXT), 7) ELSE CAST(n2.key AS TEXT) END AS closure_digest,
            CASE WHEN substr(CAST(n4.key AS TEXT), 1, 7) = 'status:' THEN substr(CAST(n4.key AS TEXT), 8) ELSE CAST(n4.key AS TEXT) END AS status
        FROM latest_gate_edge lge
        CROSS JOIN edges e ON e.rowid = lge.max_rowid
        CROSS JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
    ),
    mutant_counts AS MATERIALIZED (
        SELECT
            substr(CAST(n6.key AS TEXT), 6) AS crate_name,
            SUM(CASE WHEN i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a6b696c6c6564') THEN 1 ELSE 0 END) AS killed,
            SUM(CASE WHEN i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a7375727669766564') THEN 1 ELSE 0 END) AS survived
        FROM nodes n6
        CROSS JOIN incidence i6 ON i6.node_id = n6.id AND i6.position = 6
        CROSS JOIN incidence i0 ON i0.edge_id = i6.edge_id AND i0.position = 0
        CROSS JOIN mut_kind mk ON mk.id = i0.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = i6.edge_id AND i4.position = 4
        WHERE n6.key >= X'756e69743a' AND n6.key < X'756e69743b'
        GROUP BY n6.key
    ),
    joined AS (
        SELECT
            substr(CAST(c.key AS TEXT), 7) AS crate_name,
            COALESCE(lg.closure_digest, '') AS closure_digest,
            COALESCE(lg.status, 'stale') AS status,
            COALESCE(mc.killed, 0) AS killed,
            COALESCE(mc.survived, 0) AS survived
        FROM nodes c
        LEFT JOIN latest_gate lg ON lg.crate_name = substr(CAST(c.key AS TEXT), 7)
        LEFT JOIN mutant_counts mc ON mc.crate_name = substr(CAST(c.key AS TEXT), 7)
        WHERE c.key >= X'63726174653a' AND c.key < X'63726174653b'
    )
SELECT
    crate_name,
    closure_digest,
    status,
    killed,
    survived,
    CASE
        WHEN (killed + survived) > 0 THEN (killed * 100) / (killed + survived)
        WHEN status = 'ok' THEN 100
        ELSE 0
    END AS kill_pct,
    CASE WHEN status = 'ok' THEN 1 ELSE 0 END AS is_fresh
FROM joined;

CREATE VIEW IF NOT EXISTS v_unit_tests AS
WITH
    gate_kind AS MATERIALIZED (
        SELECT id FROM nodes WHERE key = X'72756e3a67617465'
    ),
    latest_gate_edge AS MATERIALIZED (
        SELECT
            substr(CAST(n1.key AS TEXT), 16) AS crate_name,
            MAX(e.rowid) AS max_rowid
        FROM nodes n1
        CROSS JOIN incidence i1 ON i1.node_id = n1.id AND i1.position = 1
        CROSS JOIN edges e ON e.id = i1.edge_id
        CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
        CROSS JOIN gate_kind gk ON gk.id = i0.node_id
        CROSS JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
        CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
        WHERE n1.key >= X'676174653a756e69745f746573743a'
          AND n1.key < X'676174653a756e69745f746573743b'
        GROUP BY n1.key
    ),
    latest_gate AS MATERIALIZED (
        SELECT
            lge.crate_name,
            CASE WHEN substr(CAST(n2.key AS TEXT), 1, 6) = 'input:' THEN substr(CAST(n2.key AS TEXT), 7) ELSE CAST(n2.key AS TEXT) END AS closure_digest,
            CASE WHEN substr(CAST(n4.key AS TEXT), 1, 7) = 'status:' THEN substr(CAST(n4.key AS TEXT), 8) ELSE CAST(n4.key AS TEXT) END AS status
        FROM latest_gate_edge lge
        CROSS JOIN edges e ON e.rowid = lge.max_rowid
        CROSS JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
        CROSS JOIN nodes n2 ON n2.id = i2.node_id
        CROSS JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
        CROSS JOIN nodes n4 ON n4.id = i4.node_id
    )
SELECT
    substr(CAST(c.key AS TEXT), 7) AS crate_name,
    COALESCE(lg.closure_digest, '') AS closure_digest,
    COALESCE(lg.status, 'stale') AS status,
    CASE WHEN COALESCE(lg.status, 'stale') = 'ok' THEN 1 ELSE 0 END AS is_fresh
FROM nodes c
LEFT JOIN latest_gate lg ON lg.crate_name = substr(CAST(c.key AS TEXT), 7)
WHERE c.key >= X'63726174653a' AND c.key < X'63726174653b';

CREATE VIEW IF NOT EXISTS v_stride AS
SELECT
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 7) = 'stride:' THEN substr(CAST(n2.key AS TEXT), 8) ELSE CAST(n2.key AS TEXT) END AS control_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 7) = 'stride:' THEN substr(CAST(n2.key AS TEXT), 8) ELSE CAST(n2.key AS TEXT) END AS title
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a737472696465';

CREATE VIEW IF NOT EXISTS v_formal AS
SELECT
    i0.edge_id AS artifact_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS path,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 6) = 'proof:' THEN substr(CAST(n2.key AS TEXT), 7) ELSE CAST(n2.key AS TEXT) END AS kind
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a666f726d616c';

CREATE VIEW IF NOT EXISTS v_clones AS
SELECT
    MIN(node_id) AS edge_id,
    body_t2_hash AS signature,
    COUNT(*) AS member_count
FROM node_vectors
WHERE body_t2_hash != ''
GROUP BY body_t2_hash
HAVING COUNT(*) > 1;

CREATE VIEW IF NOT EXISTS v_parse_failures AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS path,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 5) = 'lang:' THEN substr(CAST(n2.key AS TEXT), 6) ELSE CAST(n2.key AS TEXT) END AS language,
    'errors=' || e.samples AS detail
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN edges e ON e.id = i0.edge_id
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a70617273655f6661696c';

CREATE VIEW IF NOT EXISTS v_vectors AS
SELECT
    nv.node_id AS node_id,
    nv.vec_kind AS kind,
    nv.dim AS dim,
    length(nv.qvec) AS norm,
    hex(substr(nv.qvec, 1, 8)) AS tier1_hash,
    nv.body_t2_hash AS tier2_hash,
    nv.node_id AS updated_at
FROM node_vectors nv;

CREATE VIEW IF NOT EXISTS v_opt_candidates AS
WITH
    call_raw AS MATERIALIZED (
        SELECT i2.node_id AS caller_id, i3.node_id AS callee_id, 1 AS is_fn_call
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
        WHERE n0.key = X'6964783a666e5f63616c6c'
        UNION ALL
        SELECT i1.node_id AS caller_id, i2.node_id AS callee_id, 0 AS is_fn_call
        FROM nodes n0
        CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
        CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
        CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
        WHERE n0.key = X'6964783a63616c6c'
    ),
    fan_in_raw AS (
        SELECT callee_id, is_fn_call, COUNT(*) AS cnt
        FROM call_raw
        GROUP BY callee_id, is_fn_call
    ),
    fan_in_by_name AS MATERIALIZED (
        SELECT
            CASE
                WHEN r.is_fn_call = 1 AND substr(CAST(n.key AS TEXT), 1, 7) = 'fn_sym:' THEN substr(CAST(n.key AS TEXT), 8)
                WHEN r.is_fn_call = 0 AND substr(CAST(n.key AS TEXT), 1, 7) = 'callee:' THEN substr(CAST(n.key AS TEXT), 8)
                ELSE CAST(n.key AS TEXT)
            END AS fn_name,
            SUM(r.cnt) AS cnt
        FROM fan_in_raw r
        CROSS JOIN nodes n ON n.id = r.callee_id
        GROUP BY fn_name
    ),
    fan_out_by_id AS MATERIALIZED (
        SELECT caller_id AS node_id, COUNT(*) AS cnt
        FROM call_raw
        GROUP BY caller_id
    ),
    vec_by_node AS MATERIALIZED (
        SELECT node_id, MIN(body_t2_hash) AS tier2_hash
        FROM node_vectors
        GROUP BY node_id
    ),
    t2_clusters AS MATERIALIZED (
        SELECT body_t2_hash AS tier2_hash, COUNT(*) AS cluster_size
        FROM node_vectors
        WHERE body_t2_hash != ''
        GROUP BY body_t2_hash
    )
SELECT
    f.node_id AS node_id,
    f.file AS file,
    f.name AS name,
    f.language AS language,
    f.lines AS lines,
    f.cyclomatic AS cyclomatic,
    COALESCE(fi.cnt, 0) AS fan_in,
    COALESCE(fo.cnt, 0) AS fan_out,
    CASE WHEN vn.node_id IS NOT NULL THEN 1 ELSE 0 END AS has_vector,
    COALESCE(vn.tier2_hash, '') AS tier2_hash,
    COALESCE(tc.cluster_size, 0) AS clone_cluster_size,
    (f.cyclomatic * 2 + f.lines + COALESCE(fi.cnt, 0) * 10) AS opt_score
FROM v_functions f
LEFT JOIN fan_in_by_name fi ON fi.fn_name = f.name
LEFT JOIN fan_out_by_id fo ON fo.node_id = f.node_id
LEFT JOIN vec_by_node vn ON vn.node_id = f.node_id
LEFT JOIN t2_clusters tc ON tc.tier2_hash = vn.tier2_hash;

CREATE VIEW IF NOT EXISTS v_c11_sinks AS
SELECT
    i0.edge_id AS edge_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 5) = 'sink:' THEN substr(CAST(n2.key AS TEXT), 6) ELSE CAST(n2.key AS TEXT) END AS sink,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n3.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
LEFT JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
LEFT JOIN nodes n3 ON n3.id = i3.node_id
WHERE n0.key = X'6964783a6331315f73696e6b';

CREATE VIEW IF NOT EXISTS v_ir_matches AS
SELECT
    i0.edge_id AS edge_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 9) = 'ir_match:' THEN substr(CAST(n2.key AS TEXT), 10) ELSE CAST(n2.key AS TEXT) END AS match_info,
    CASE WHEN substr(CAST(n2.key AS TEXT), -9) = ':wildcard' THEN 1 ELSE 0 END AS is_wildcard
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a69725f6d61746368';

CREATE VIEW IF NOT EXISTS v_test_spawns AS
SELECT
    i0.edge_id AS edge_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 11) = 'test_spawn:' THEN substr(CAST(n2.key AS TEXT), 12) ELSE CAST(n2.key AS TEXT) END AS spawn_info,
    CASE WHEN substr(CAST(n2.key AS TEXT), -8) = ':guarded' THEN 1 ELSE 0 END AS is_guarded
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
WHERE n0.key = X'6964783a746573745f737061776e';

CREATE VIEW IF NOT EXISTS v_fn_allocs AS
SELECT
    i0.edge_id AS edge_id,
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS function_name,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 11) = 'alloc_kind:' THEN substr(CAST(n3.key AS TEXT), 12) ELSE CAST(n3.key AS TEXT) END AS alloc_kind,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n4.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
LEFT JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
LEFT JOIN nodes n3 ON n3.id = i3.node_id
LEFT JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
LEFT JOIN nodes n4 ON n4.id = i4.node_id
WHERE n0.key = X'6964783a666e5f616c6c6f63';

CREATE VIEW IF NOT EXISTS v_file_hotspots AS
WITH hotspot_rows AS MATERIALIZED (
    SELECT file, lines, cyclomatic, opt_score
    FROM v_opt_candidates
)
SELECT
    file,
    COUNT(*) AS fn_count,
    SUM(lines) AS total_lines,
    MAX(cyclomatic) AS max_complexity,
    SUM(opt_score) AS total_opt_score,
    MAX(opt_score) AS max_opt_score
FROM hotspot_rows
GROUP BY file;

CREATE VIEW IF NOT EXISTS v_skill_findings AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 5) = 'rule:' THEN substr(CAST(n2.key AS TEXT), 6) ELSE CAST(n2.key AS TEXT) END AS rule_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 9) = 'severity:' THEN substr(CAST(n3.key AS TEXT), 10) ELSE CAST(n3.key AS TEXT) END AS severity,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n4.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line,
    CASE
        WHEN n5.key IS NULL THEN ''
        WHEN substr(CAST(n5.key AS TEXT), 1, 7) = 'detail:' THEN substr(CAST(n5.key AS TEXT), 8)
        ELSE CAST(n5.key AS TEXT)
    END AS detail
FROM nodes n0
CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
CROSS JOIN nodes n1 ON n1.id = i1.node_id
CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
CROSS JOIN nodes n2 ON n2.id = i2.node_id
CROSS JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3
CROSS JOIN nodes n3 ON n3.id = i3.node_id
LEFT JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
LEFT JOIN nodes n4 ON n4.id = i4.node_id
LEFT JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
LEFT JOIN nodes n5 ON n5.id = i5.node_id
WHERE n0.key = X'6964783a736b696c6c5f66696e64696e67';
"#;

/// Ensure all 20 read-only policy views exist and match the current optimized DDL.
///
/// Compares stored `sqlite_master` view SQL first so up-to-date or read-only
/// connections take zero write locks; only missing or stale views are recreated.
pub(super) fn ensure_policy_views(conn: &Connection) -> rusqlite::Result<()> {
    let existing = load_existing_view_sql(conn)?;
    let stale = collect_stale_view_ddl(&existing);
    if stale.is_empty() || is_connection_readonly(conn) {
        return Ok(());
    }
    let mut batch = String::new();
    for (name, create_sql) in stale {
        batch.push_str("DROP VIEW IF EXISTS ");
        batch.push_str(name);
        batch.push_str(";\n");
        batch.push_str(&create_sql);
        batch.push_str(";\n");
    }
    conn.execute_batch(&batch)
}

fn load_existing_view_sql(conn: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'view' AND sql IS NOT NULL")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (name, sql) = row?;
        map.insert(name, sql);
    }
    Ok(map)
}

fn collect_stale_view_ddl(existing: &BTreeMap<String, String>) -> Vec<(&'static str, String)> {
    const PREFIX: &str = "CREATE VIEW IF NOT EXISTS ";
    let mut stale = Vec::new();
    for chunk in SQL_CREATE_POLICY_VIEWS.split(PREFIX).skip(1) {
        let trimmed = chunk.trim().trim_end_matches(';').trim();
        let Some(name) = trimmed.split_whitespace().next() else {
            continue;
        };
        let expected = format!("CREATE VIEW {trimmed}");
        if existing.get(name).map(|s| s.trim()) != Some(expected.as_str()) {
            stale.push((name, expected));
        }
    }
    stale
}

fn is_connection_readonly(conn: &Connection) -> bool {
    if conn.is_readonly(rusqlite::MAIN_DB).unwrap_or(false) {
        return true;
    }
    conn.query_row("PRAGMA query_only", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        != 0
}

/// Validate that `sql` is a single read-only `SELECT` or `WITH` query.
pub fn validate_readonly_hql(sql: &str) -> Result<String, String> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        let msg = "HQL query is empty".to_owned();
        return Err(msg);
    }
    let stripped = strip_sql_comments_and_literals(trimmed)?;
    let without_trailing_semi = stripped.trim_end().trim_end_matches(';').trim();
    if without_trailing_semi.contains(';') {
        let msg = "HQL rejects multi-statement SQL containing ';'".to_owned();
        return Err(msg);
    }
    let first_word = without_trailing_semi
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if first_word != "SELECT" && first_word != "WITH" {
        let msg = format!("HQL must start with SELECT or WITH (got '{first_word}')");
        return Err(msg);
    }
    for token in tokenize_upper_identifiers(without_trailing_semi) {
        if FORBIDDEN_SQL_KEYWORDS.contains(&token.as_str()) {
            let msg = format!("HQL forbids non-read-only keyword '{token}'");
            return Err(msg);
        }
    }
    Ok(trimmed.trim_end_matches(';').trim().to_owned())
}

fn strip_sql_comments_and_literals(sql: &str) -> Result<String, String> {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\'' {
            i = skip_quoted(bytes, i, b'\'')?;
            out.push(' ');
        } else if bytes[i] == b'"' {
            i = skip_quoted(bytes, i, b'"')?;
            out.push(' ');
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push(' ');
        } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_block_comment(bytes, i)?;
            out.push(' ');
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    Ok(out)
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> Result<usize, String> {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return Ok(i + 1);
        }
        i += 1;
    }
    let msg = "unterminated SQL string literal".to_owned();
    Err(msg)
}

fn skip_block_comment(bytes: &[u8], start: usize) -> Result<usize, String> {
    let mut i = start + 2;
    while i + 1 < bytes.len() {
        if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            return Ok(i + 2);
        }
        i += 1;
    }
    let msg = "unterminated SQL block comment".to_owned();
    Err(msg)
}

fn tokenize_upper_identifiers(sql: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in sql.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch.to_ascii_uppercase());
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

struct QueryOnlyGuard<'a> {
    conn: &'a Connection,
}

impl Drop for QueryOnlyGuard<'_> {
    fn drop(&mut self) {
        let _ = self.conn.execute_batch("PRAGMA query_only = OFF;");
    }
}

fn hql_io_err(context: &str, err: impl std::fmt::Display) -> String {
    format!("{context}: {err}")
}

/// Execute a validated read-only HQL query over a dedicated `SQLITE_OPEN_READ_ONLY`
/// connection with a `progress_handler` step budget.
pub(super) fn execute_readonly_hql_on_file(
    db_path: &Path,
    sql: &str,
    max_rows: usize,
    max_steps: i32,
) -> Result<Vec<BTreeMap<String, serde_json::Value>>, String> {
    let clean_sql = validate_readonly_hql(sql)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut ro_conn = match Connection::open_with_flags(db_path, flags) {
        Ok(c) => c,
        Err(e) => {
            let msg = hql_io_err("failed to open read-only hypergraph", e);
            return Err(msg);
        }
    };
    let _ = ro_conn.execute_batch("PRAGMA query_only = ON;");
    let step_budget = max_steps.max(1);
    let ticks = Arc::new(AtomicI32::new(0));
    let ticks_cb = Arc::clone(&ticks);
    if let Err(e) = ro_conn.progress_handler(
        PROGRESS_HANDLER_INTERVAL,
        Some(move || ticks_cb.fetch_add(1, Ordering::Relaxed) >= step_budget),
    ) {
        let msg = hql_io_err("failed to install HQL progress handler", e);
        return Err(msg);
    }
    fetch_rows(&ro_conn, &clean_sql, max_rows)
}

/// Execute a validated read-only HQL query on an existing (in-memory) connection
/// with `PRAGMA query_only = ON`.
pub(super) fn execute_readonly_hql_on_conn(
    conn: &Connection,
    sql: &str,
    max_rows: usize,
) -> Result<Vec<BTreeMap<String, serde_json::Value>>, String> {
    let clean_sql = validate_readonly_hql(sql)?;
    let _ = ensure_policy_views(conn);
    if let Err(e) = conn.execute_batch("PRAGMA query_only = ON;") {
        let msg = hql_io_err("failed to enable SQLite query_only mode", e);
        return Err(msg);
    }
    let _guard = QueryOnlyGuard { conn };
    fetch_rows(conn, &clean_sql, max_rows)
}

fn fetch_rows(
    conn: &Connection,
    clean_sql: &str,
    max_rows: usize,
) -> Result<Vec<BTreeMap<String, serde_json::Value>>, String> {
    let mut stmt = match conn.prepare(clean_sql) {
        Ok(s) => s,
        Err(e) => {
            let msg = hql_io_err("HQL prepare failed", e);
            return Err(msg);
        }
    };
    if !stmt.readonly() {
        let msg = "HQL statement rejected by SQLite stmt.readonly() check".to_owned();
        return Err(msg);
    }
    let col_names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let mut rows_cursor = match stmt.query([]) {
        Ok(c) => c,
        Err(e) => {
            let msg = hql_io_err("HQL query failed", e);
            return Err(msg);
        }
    };

    let mut out = Vec::new();
    let row_cap = max_rows.max(1);
    while out.len() < row_cap {
        let next_row = match rows_cursor.next() {
            Ok(r) => r,
            Err(e) => {
                let msg = hql_io_err("HQL row fetch failed", e);
                return Err(msg);
            }
        };
        let Some(row) = next_row else {
            break;
        };
        let mut map = BTreeMap::new();
        for (idx, name) in col_names.iter().enumerate() {
            let val = match row.get_ref(idx) {
                Ok(v) => sqlite_value_to_json(v),
                Err(e) => {
                    let msg = hql_io_err("HQL column read failed", e);
                    return Err(msg);
                }
            };
            map.insert(name.clone(), val);
        }
        out.push(map);
    }
    Ok(out)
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
