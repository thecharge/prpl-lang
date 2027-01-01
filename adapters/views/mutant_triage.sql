-- Index-backed, zero-SCAN, zero-USE-TEMP-B-TREE hypergraph views for
-- mutation triage: crate-level priority ranking by 80% kill-rate deficit and
-- complexity hotspot density, plus file-level surviving-mutant hotspots.

CREATE TEMP VIEW IF NOT EXISTS v_mutant_priority AS
SELECT
    crate_name,
    killed,
    survived,
    CASE
        WHEN (killed + survived) > 0 THEN (killed * 100) / (killed + survived)
        ELSE 0
    END AS kill_pct,
    CASE
        WHEN (killed + survived) = 0 THEN 80
        WHEN (killed * 100) / (killed + survived) < 80 THEN 80 - ((killed * 100) / (killed + survived))
        ELSE 0
    END AS deficit_pct,
    hotspot_fn_count,
    hotspot_lines,
    max_cyclomatic,
    (CASE
        WHEN (killed + survived) = 0 THEN 80
        WHEN (killed * 100) / (killed + survived) < 80 THEN 80 - ((killed * 100) / (killed + survived))
        ELSE 0
    END) * 100 + (survived * 2) + (hotspot_fn_count * 5) + max_cyclomatic AS priority_score
FROM (
    SELECT
        substr(CAST(c.key AS TEXT), 7) AS crate_name,
        (
            SELECT COUNT(*)
            FROM nodes nu
            CROSS JOIN incidence i6 ON i6.node_id = nu.id AND i6.position = 6
            CROSS JOIN incidence i0 ON i0.edge_id = i6.edge_id AND i0.position = 0
            CROSS JOIN incidence i4 ON i4.edge_id = i6.edge_id AND i4.position = 4
            WHERE nu.key = CAST('unit:' || substr(CAST(c.key AS TEXT), 7) AS BLOB)
              AND i0.node_id = (SELECT id FROM nodes WHERE key = X'72756e3a6d7574616e74')
              AND i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a6b696c6c6564')
        ) AS killed,
        (
            SELECT COUNT(*)
            FROM nodes nu
            CROSS JOIN incidence i6 ON i6.node_id = nu.id AND i6.position = 6
            CROSS JOIN incidence i0 ON i0.edge_id = i6.edge_id AND i0.position = 0
            CROSS JOIN incidence i4 ON i4.edge_id = i6.edge_id AND i4.position = 4
            WHERE nu.key = CAST('unit:' || substr(CAST(c.key AS TEXT), 7) AS BLOB)
              AND i0.node_id = (SELECT id FROM nodes WHERE key = X'72756e3a6d7574616e74')
              AND i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a7375727669766564')
        ) AS survived,
        (
            SELECT COUNT(*)
            FROM nodes nf
            CROSS JOIN incidence if1 ON if1.node_id = nf.id AND if1.position = 1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            CROSS JOIN edges ef ON ef.id = if1.edge_id
            WHERE nf.key >= CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '/' AS BLOB)
              AND nf.key < CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '0' AS BLOB)
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
              AND ef.samples >= 8
        ) AS hotspot_fn_count,
        COALESCE((
            SELECT SUM(ef.total_ns)
            FROM nodes nf
            CROSS JOIN incidence if1 ON if1.node_id = nf.id AND if1.position = 1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            CROSS JOIN edges ef ON ef.id = if1.edge_id
            WHERE nf.key >= CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '/' AS BLOB)
              AND nf.key < CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '0' AS BLOB)
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
        ), 0) AS hotspot_lines,
        COALESCE((
            SELECT MAX(ef.samples)
            FROM nodes nf
            CROSS JOIN incidence if1 ON if1.node_id = nf.id AND if1.position = 1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            CROSS JOIN edges ef ON ef.id = if1.edge_id
            WHERE nf.key >= CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '/' AS BLOB)
              AND nf.key < CAST('file:crates/' || substr(CAST(c.key AS TEXT), 7) || '0' AS BLOB)
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
        ), 0) AS max_cyclomatic
    FROM nodes c
    WHERE c.key >= X'63726174653a'
      AND c.key < X'63726174653b'
);

CREATE TEMP VIEW IF NOT EXISTS v_mutant_survivor_hotspots AS
SELECT
    crate_name,
    file,
    survived,
    killed,
    CASE
        WHEN (killed + survived) > 0 THEN (killed * 100) / (killed + survived)
        ELSE 0
    END AS kill_pct,
    CASE
        WHEN (killed + survived) > 0 AND (killed * 100) / (killed + survived) < 80
            THEN 80 - ((killed * 100) / (killed + survived))
        ELSE 0
    END AS deficit_pct,
    fn_count,
    total_lines,
    max_cyclomatic,
    (survived * 10) + (max_cyclomatic * 3) + (fn_count * 2) AS hotspot_priority_score
FROM (
    SELECT
        substr(
            substr(CAST(nf.key AS TEXT), 13),
            1,
            instr(substr(CAST(nf.key AS TEXT), 13), '/') - 1
        ) AS crate_name,
        substr(CAST(nf.key AS TEXT), 6) AS file,
        (
            SELECT COUNT(*)
            FROM nodes nm
            CROSS JOIN incidence i1 ON i1.node_id = nm.id AND i1.position = 1
            CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
            CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
            WHERE nm.key >= CAST(
                'mut_id:' || substr(substr(CAST(nf.key AS TEXT), 13), 1, instr(substr(CAST(nf.key AS TEXT), 13), '/') - 1)
                || ':' || substr(CAST(nf.key AS TEXT), 6) || ':' AS BLOB
            )
              AND nm.key < CAST(
                'mut_id:' || substr(substr(CAST(nf.key AS TEXT), 13), 1, instr(substr(CAST(nf.key AS TEXT), 13), '/') - 1)
                || ':' || substr(CAST(nf.key AS TEXT), 6) || ';' AS BLOB
            )
              AND i0.node_id = (SELECT id FROM nodes WHERE key = X'72756e3a6d7574616e74')
              AND i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a7375727669766564')
        ) AS survived,
        (
            SELECT COUNT(*)
            FROM nodes nm
            CROSS JOIN incidence i1 ON i1.node_id = nm.id AND i1.position = 1
            CROSS JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0
            CROSS JOIN incidence i4 ON i4.edge_id = i1.edge_id AND i4.position = 4
            WHERE nm.key >= CAST(
                'mut_id:' || substr(substr(CAST(nf.key AS TEXT), 13), 1, instr(substr(CAST(nf.key AS TEXT), 13), '/') - 1)
                || ':' || substr(CAST(nf.key AS TEXT), 6) || ':' AS BLOB
            )
              AND nm.key < CAST(
                'mut_id:' || substr(substr(CAST(nf.key AS TEXT), 13), 1, instr(substr(CAST(nf.key AS TEXT), 13), '/') - 1)
                || ':' || substr(CAST(nf.key AS TEXT), 6) || ';' AS BLOB
            )
              AND i0.node_id = (SELECT id FROM nodes WHERE key = X'72756e3a6d7574616e74')
              AND i4.node_id = (SELECT id FROM nodes WHERE key = X'7374617475733a6b696c6c6564')
        ) AS killed,
        (
            SELECT COUNT(*)
            FROM incidence if1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            WHERE if1.node_id = nf.id AND if1.position = 1
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
        ) AS fn_count,
        COALESCE((
            SELECT SUM(ef.total_ns)
            FROM incidence if1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            CROSS JOIN edges ef ON ef.id = if1.edge_id
            WHERE if1.node_id = nf.id AND if1.position = 1
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
        ), 0) AS total_lines,
        COALESCE((
            SELECT MAX(ef.samples)
            FROM incidence if1
            CROSS JOIN incidence if0 ON if0.edge_id = if1.edge_id AND if0.position = 0
            CROSS JOIN edges ef ON ef.id = if1.edge_id
            WHERE if1.node_id = nf.id AND if1.position = 1
              AND if0.node_id = (SELECT id FROM nodes WHERE key = X'6964783a666e')
        ), 0) AS max_cyclomatic
    FROM nodes nf
    WHERE nf.key >= CAST('file:crates/' AS BLOB)
      AND nf.key < CAST('file:crates0' AS BLOB)
      AND instr(substr(CAST(nf.key AS TEXT), 13), '/') > 1
)
WHERE survived > 0;
