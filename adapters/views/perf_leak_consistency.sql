-- Index-backed, zero-SCAN read-only hypergraph views for quadratic loops,
-- cross-function nested loops, lock-held loops, unbounded collection growth,
-- and state-mutation-before-validation findings.

CREATE TEMP VIEW IF NOT EXISTS v_quad_loops AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS function_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n3.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 7) = 'callee:' THEN substr(CAST(n4.key AS TEXT), 8) ELSE CAST(n4.key AS TEXT) END AS callee,
    CASE WHEN substr(CAST(n5.key AS TEXT), 1, 7) = 'weight:' THEN CAST(substr(CAST(n5.key AS TEXT), 8) AS INTEGER) ELSE 0 END AS weight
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
CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
CROSS JOIN nodes n5 ON n5.id = i5.node_id
WHERE n0.key = CAST('idx:quad_loop_call' AS BLOB);

CREATE TEMP VIEW IF NOT EXISTS v_leak_risks AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 6) = 'scope:' THEN substr(CAST(n2.key AS TEXT), 7) ELSE CAST(n2.key AS TEXT) END AS scope_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n3.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 7) = 'target:' THEN substr(CAST(n4.key AS TEXT), 8) ELSE CAST(n4.key AS TEXT) END AS target,
    CASE WHEN substr(CAST(n5.key AS TEXT), 1, 3) = 'op:' THEN substr(CAST(n5.key AS TEXT), 4) ELSE CAST(n5.key AS TEXT) END AS op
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
CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
CROSS JOIN nodes n5 ON n5.id = i5.node_id
WHERE n0.key = CAST('idx:unbounded_growth' AS BLOB);

CREATE TEMP VIEW IF NOT EXISTS v_state_before_validate AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS function_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(n3.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS line,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 6) = 'state:' THEN substr(CAST(n4.key AS TEXT), 7) ELSE CAST(n4.key AS TEXT) END AS state_expr,
    CASE WHEN substr(CAST(n5.key AS TEXT), 1, 11) = 'check_line:' THEN CAST(substr(CAST(n5.key AS TEXT), 12) AS INTEGER) ELSE 0 END AS check_line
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
CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
CROSS JOIN nodes n5 ON n5.id = i5.node_id
WHERE n0.key = CAST('idx:state_before_validate' AS BLOB);


CREATE TEMP VIEW IF NOT EXISTS v_nested_loop_calls AS
SELECT
    CASE WHEN substr(CAST(nf1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(nf1.key AS TEXT), 6) ELSE CAST(nf1.key AS TEXT) END AS caller_file,
    CASE WHEN substr(CAST(nfn1.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(nfn1.key AS TEXT), 4) ELSE CAST(nfn1.key AS TEXT) END AS caller_function_id,
    CASE WHEN substr(CAST(nl1.key AS TEXT), 1, 5) = 'line:' THEN CAST(substr(CAST(nl1.key AS TEXT), 6) AS INTEGER) ELSE 0 END AS call_line,
    CASE WHEN substr(CAST(ntgt.key AS TEXT), 1, 8) = 'fn_name:' THEN substr(CAST(ntgt.key AS TEXT), 9) ELSE CAST(ntgt.key AS TEXT) END AS callee_name,
    CASE WHEN substr(CAST(nf2.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(nf2.key AS TEXT), 6) ELSE CAST(nf2.key AS TEXT) END AS callee_file,
    CASE WHEN substr(CAST(nfn2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(nfn2.key AS TEXT), 4) ELSE CAST(nfn2.key AS TEXT) END AS callee_function_id,
    CASE WHEN substr(CAST(nl2.key AS TEXT), 1, 10) = 'loop_line:' THEN CAST(substr(CAST(nl2.key AS TEXT), 11) AS INTEGER) ELSE 0 END AS callee_loop_line
FROM nodes n_call_kind
CROSS JOIN incidence ic0 ON ic0.node_id = n_call_kind.id AND ic0.position = 0
CROSS JOIN incidence ic4 ON ic4.edge_id = ic0.edge_id AND ic4.position = 4
CROSS JOIN nodes ntgt ON ntgt.id = ic4.node_id
CROSS JOIN incidence il3 ON il3.node_id = ntgt.id AND il3.position = 3
CROSS JOIN incidence il0 ON il0.edge_id = il3.edge_id AND il0.position = 0
CROSS JOIN nodes n_loop_kind ON n_loop_kind.id = il0.node_id AND n_loop_kind.key = CAST('idx:fn_has_loop' AS BLOB)
CROSS JOIN incidence ic1 ON ic1.edge_id = ic0.edge_id AND ic1.position = 1
CROSS JOIN nodes nf1 ON nf1.id = ic1.node_id
CROSS JOIN incidence ic2 ON ic2.edge_id = ic0.edge_id AND ic2.position = 2
CROSS JOIN nodes nfn1 ON nfn1.id = ic2.node_id
CROSS JOIN incidence ic3 ON ic3.edge_id = ic0.edge_id AND ic3.position = 3
CROSS JOIN nodes nl1 ON nl1.id = ic3.node_id
CROSS JOIN incidence il1 ON il1.edge_id = il3.edge_id AND il1.position = 1
CROSS JOIN nodes nf2 ON nf2.id = il1.node_id
CROSS JOIN incidence il2 ON il2.edge_id = il3.edge_id AND il2.position = 2
CROSS JOIN nodes nfn2 ON nfn2.id = il2.node_id
CROSS JOIN incidence il4 ON il4.edge_id = il3.edge_id AND il4.position = 4
CROSS JOIN nodes nl2 ON nl2.id = il4.node_id
WHERE n_call_kind.key = CAST('idx:loop_call_target' AS BLOB)
  AND ntgt.key != CAST('fn_name:func' AS BLOB)
  AND nfn1.id != nfn2.id;

CREATE TEMP VIEW IF NOT EXISTS v_lock_held_loops AS
SELECT
    CASE WHEN substr(CAST(n1.key AS TEXT), 1, 5) = 'file:' THEN substr(CAST(n1.key AS TEXT), 6) ELSE CAST(n1.key AS TEXT) END AS file,
    CASE WHEN substr(CAST(n2.key AS TEXT), 1, 3) = 'fn:' THEN substr(CAST(n2.key AS TEXT), 4) ELSE CAST(n2.key AS TEXT) END AS function_id,
    CASE WHEN substr(CAST(n3.key AS TEXT), 1, 10) = 'lock_line:' THEN CAST(substr(CAST(n3.key AS TEXT), 11) AS INTEGER) ELSE 0 END AS lock_line,
    CASE WHEN substr(CAST(n4.key AS TEXT), 1, 10) = 'loop_line:' THEN CAST(substr(CAST(n4.key AS TEXT), 11) AS INTEGER) ELSE 0 END AS loop_line,
    CASE WHEN substr(CAST(n5.key AS TEXT), 1, 8) = 'lock_op:' THEN substr(CAST(n5.key AS TEXT), 9) ELSE CAST(n5.key AS TEXT) END AS lock_op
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
CROSS JOIN incidence i5 ON i5.edge_id = i0.edge_id AND i5.position = 5
CROSS JOIN nodes n5 ON n5.id = i5.node_id
WHERE n0.key = CAST('idx:lock_held_loop' AS BLOB);
