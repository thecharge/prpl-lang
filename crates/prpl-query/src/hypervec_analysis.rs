//! Advanced `HyperVec` analysis layers (Alpha 8.7 Sections `18.6`–`18.9`):
//! - `18.6`: Static property-graph fusion & normalized hypergraph Laplacian diffusion.
//! - `18.7`: Closed-loop guided fuzzer target ranking & trace ingestion (`run:fuzz_trace`).
//! - `18.8`: Temporal hypergraph snapshots (`H_{t-1} -> H_t`), HED, and SQ8 vector drift.
//! - `18.9`: Counterfactual causal edge-cut / split sensitivity analysis (`do(cut(e))`).

use crate::sqlite_store::SqliteHyperGraph;
use crate::vector_embed::{bytes_to_sq8, cosine_sq8};
use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_FN, EDGE_IDX_SECURITY, EDGE_RUN_FUZZ_TRACE,
    HYPERVEC_DIM, VEC_KIND_FN_STRUCT,
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;

/// Risk diffusion output for one hypergraph node (`18.6`, Proof 05).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PropagatedRisk {
    /// Hypergraph node key (e.g. `file:...` or `fn:...`).
    pub node_key: String,
    /// Initial seed risk in `[0.0, 1.0]` from exact sinks, security rules, or crashes.
    pub initial_risk: f32,
    /// Post-diffusion risk in `[0.0, 1.0]` propagated across hyperedges.
    pub diffused_risk: f32,
    /// Whether this node has been observed in a recorded fuzzer trace.
    pub observed: bool,
}

/// Ranked high-risk, low-coverage fuzz target candidate (`18.7`, Proof 06).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FuzzTargetCandidate {
    /// Target function or file node key.
    pub node_key: String,
    /// Composite priority score in `[0.0, 1.0]`.
    pub score: f32,
    /// Normalized hypergraph degree centrality in `[0.0, 1.0]`.
    pub centrality: f32,
    /// SQ8 structural anomaly score in `[0.0, 1.0]`.
    pub anomaly: f32,
    /// Diffused risk score from `propagate_risk` in `[0.0, 1.0]`.
    pub diffused_risk: f32,
    /// Whether already covered by an ingested fuzzer trace.
    pub observed: bool,
}

/// One fuzzer trace observation to ingest back into the hypergraph (`18.7`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FuzzTraceRecord {
    /// Target function/file key (e.g. `fn:crates/foo/src/lib.rs::parse`).
    pub target: String,
    /// Trace outcome (`covered`, `crash`, `timeout`).
    pub status: String,
    /// Branch or site identifier covered by the fuzzer.
    pub branch: String,
    /// Number of execution hits observed.
    pub hits: u64,
}

/// Per-function SQ8 cosine drift between two temporal snapshots (`18.8`, Proof 07).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DriftedNode {
    /// Function node key.
    pub node_key: String,
    /// Cosine drift `1.0 - cosine_sq8(prev, curr)` in `[0.0, 2.0]`.
    pub cosine_drift: f32,
}

/// Temporal hypergraph edit distance & vector drift report (`18.8`, Proof 07).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TemporalDriftReport {
    /// Earlier snapshot identifier (`H_{t-1}`).
    pub from_snap: String,
    /// Later snapshot identifier (`H_t`).
    pub to_snap: String,
    /// Hyperedges present in `H_t` and absent in `H_{t-1}`.
    pub added_edges: usize,
    /// Hyperedges present in `H_{t-1}` and absent in `H_t`.
    pub deleted_edges: usize,
    /// Exact symmetric Hypergraph Edit Distance (`added_edges + deleted_edges`).
    pub hed_raw: usize,
    /// Normalized HED in `[0.0, 1.0]`.
    pub hed_normalized: f32,
    /// Top functions ranked by SQ8 cosine drift descending.
    pub drifted_nodes: Vec<DriftedNode>,
}

/// Counterfactual causal edge-cut / split impact report (`18.9`, Proof 08).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CutImpactReport {
    /// Node or edge endpoint subject to `do(cut(target))`.
    pub target: String,
    /// Total reachable dependency/call/sink pairs in baseline graph `H`.
    pub baseline_reach: usize,
    /// Total reachable pairs after cutting `target` (`H \ {target}`).
    pub post_cut_reach: usize,
    /// Exact reduction `baseline_reach - post_cut_reach`.
    pub delta_reach: usize,
    /// Sensitivity score `delta_reach / max(1, baseline_reach)` in `[0.0, 1.0]`.
    pub sensitivity: f32,
    /// Downstream nodes directly or transitively impacted by cutting `target`.
    pub affected_nodes: Vec<String>,
}

/// Run `steps` iterations of deterministic normalized hypergraph Laplacian diffusion (`18.6`).
///
/// Unexecuted branches remain in the hypergraph with `observed = false` and receive
/// bounded risk propagated from adjacent hot sinks, security alerts, and crash traces.
pub fn propagate_risk(
    store: &SqliteHyperGraph,
    alpha: f32,
    steps: usize,
    limit: usize,
) -> io::Result<Vec<PropagatedRisk>> {
    if !alpha.is_finite() || !(0.0..=1.0).contains(&alpha) {
        let msg = format!("alpha must be finite and within [0.0, 1.0], got {alpha}");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    let alpha = alpha.clamp(0.05, 0.95);
    let (nodes, hyperedges, seeds, observed) = load_property_hypergraph(store)?;
    if nodes.is_empty() {
        return Ok(Vec::new());
    }
    let n = nodes.len();
    let mut deg_v = vec![0.0f32; n];
    for e in &hyperedges {
        for &v in e {
            deg_v[v] += 1.0;
        }
    }
    let mut x = seeds.clone();
    for _ in 0..steps.max(1) {
        let mut next = vec![0.0f32; n];
        for e in &hyperedges {
            if e.is_empty() {
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let inv_de = 1.0 / (e.len() as f32);
            let mut sum = 0.0f32;
            for &u in e {
                if deg_v[u] > 0.0 {
                    sum += x[u] / deg_v[u].sqrt();
                }
            }
            for &v in e {
                if deg_v[v] > 0.0 {
                    next[v] += (inv_de / deg_v[v].sqrt()) * sum;
                }
            }
        }
        for i in 0..n {
            x[i] = ((1.0 - alpha) * seeds[i] + alpha * next[i]).clamp(0.0, 1.0);
        }
    }
    let mut out: Vec<PropagatedRisk> = nodes
        .into_iter()
        .enumerate()
        .map(|(i, node_key)| PropagatedRisk {
            observed: observed.contains(&node_key),
            node_key,
            initial_risk: round4(seeds[i]),
            diffused_risk: round4(x[i]),
        })
        .collect();
    out.sort_by(|a, b| {
        b.diffused_risk
            .total_cmp(&a.diffused_risk)
            .then_with(|| a.node_key.cmp(&b.node_key))
    });
    out.truncate(limit.max(1));
    Ok(out)
}

/// Rank high-risk, low-coverage (`unobserved`) targets for closed-loop guided fuzzing (`18.7`).
pub fn rank_fuzz_targets(
    store: &SqliteHyperGraph,
    alpha: f32,
    steps: usize,
    limit: usize,
) -> io::Result<Vec<FuzzTargetCandidate>> {
    let diffused = propagate_risk(store, alpha, steps, 4000)?;
    let risk_map: BTreeMap<String, (f32, bool)> = diffused
        .into_iter()
        .map(|r| (r.node_key, (r.diffused_risk, r.observed)))
        .collect();
    let deg_map = load_node_degrees(store)?;
    let max_deg = deg_map.values().copied().max().unwrap_or(1).max(1);
    let vecs = load_fn_vectors(store)?;
    let centroid = compute_centroid(&vecs);
    let mut out = Vec::new();
    for (key, qvec) in &vecs {
        let (risk, obs) = risk_map.get(key).copied().unwrap_or((0.0, false));
        let deg = deg_map.get(key).copied().unwrap_or(1);
        #[allow(clippy::cast_precision_loss)]
        let centrality = ((deg as f32) / (max_deg as f32)).clamp(0.0, 1.0);
        let anomaly = ((1.0 - cosine_sq8(qvec, &centroid)) * 0.5).clamp(0.0, 1.0);
        let unobs_boost = if obs { 0.5 } else { 1.0 };
        let priority_val =
            (risk * (0.65 + 0.20 * centrality + 0.15 * anomaly) * unobs_boost).clamp(0.0, 1.0);
        out.push(FuzzTargetCandidate {
            node_key: key.clone(),
            score: round4(priority_val),
            centrality: round4(centrality),
            anomaly: round4(anomaly),
            diffused_risk: round4(risk),
            observed: obs,
        });
    }
    out.sort_by(|a, b| {
        a.observed
            .cmp(&b.observed)
            .then_with(|| (b.diffused_risk > 0.0).cmp(&(a.diffused_risk > 0.0)))
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| b.centrality.total_cmp(&a.centrality))
            .then_with(|| b.anomaly.total_cmp(&a.anomaly))
            .then_with(|| a.node_key.cmp(&b.node_key))
    });
    out.truncate(limit.max(1));
    Ok(out)
}

/// Ingest fuzzer coverage and crash traces (`run:fuzz_trace`) back into the hypergraph (`18.7`).
pub fn ingest_fuzz_trace(
    store: &SqliteHyperGraph,
    traces: &[FuzzTraceRecord],
) -> io::Result<usize> {
    let mut count = 0usize;
    for tr in traces {
        let status_k = format!("status:{}", tr.status);
        let branch_k = format!("branch:{}", tr.branch);
        store
            .record_edge(
                &[EDGE_RUN_FUZZ_TRACE, &tr.target, &status_k, &branch_k],
                tr.hits.max(1),
                0,
            )
            .map_err(sqlite_to_io)?;
        count += 1;
    }
    Ok(count)
}

/// Immutable temporal snapshot summary with deterministic Merkle root (`18.8`, Task 6.2).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotReport {
    /// Snapshot identifier (`H_t`).
    pub snap_id: String,
    /// Number of static hyperedges captured in this snapshot.
    pub edges: usize,
    /// Number of SQ8 function vectors captured in this snapshot.
    pub vectors: usize,
    /// Deterministic SHA-256 binary Merkle root over all captured edges and vectors.
    pub merkle_root: String,
}

/// Capture an immutable named temporal snapshot (`H_t`) of static hyperedges and SQ8 function vectors (`18.8`).
///
/// Fails closed if `snap_id` already exists; use [`record_snapshot_with_options`] with `force = true`
/// to explicitly overwrite an existing snapshot.
pub fn record_snapshot(store: &SqliteHyperGraph, snap_id: &str) -> io::Result<(usize, usize)> {
    let report = record_snapshot_with_options(store, snap_id, false)?;
    Ok((report.edges, report.vectors))
}

/// Capture a named temporal snapshot (`H_t`), failing closed on duplicate `snap_id` unless `force` is true.
pub fn record_snapshot_with_options(
    store: &SqliteHyperGraph,
    snap_id: &str,
    force: bool,
) -> io::Result<SnapshotReport> {
    let edge_sigs = load_static_edge_signatures(store)?;
    let fn_vecs = load_fn_vectors(store)?;
    let vec_hex: BTreeMap<String, Vec<i8>> =
        fn_vecs.into_iter().map(|(k, q)| (k, q.to_vec())).collect();
    let mut leaves = Vec::with_capacity(edge_sigs.len() + vec_hex.len());
    for sig in &edge_sigs {
        leaves.push(format!("edge:{sig}"));
    }
    for (k, q) in &vec_hex {
        leaves.push(format!("vec:{k}:{q:?}"));
    }
    let merkle_root = crate::evidence::merkle_root(&leaves);
    let edges_json = serde_json::to_string(&edge_sigs).map_err(io::Error::other)?;
    let vectors_json = serde_json::to_string(&vec_hex).map_err(io::Error::other)?;
    let created_at = prpl_stdlib::iso::uuid_v7();
    let sql = if force {
        "INSERT OR REPLACE INTO graph_snapshots(snap_id, created_at, edges_json, vectors_json) \
         VALUES(?1, ?2, ?3, ?4)"
    } else {
        "INSERT INTO graph_snapshots(snap_id, created_at, edges_json, vectors_json) \
         VALUES(?1, ?2, ?3, ?4)"
    };
    store
        .conn()
        .execute(sql, params![snap_id, created_at, edges_json, vectors_json])
        .map_err(|err| {
            if !force
                && matches!(
                    err.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::ConstraintViolation)
                )
            {
                let msg = format!("snapshot '{snap_id}' already exists; pass --force to overwrite");
                io::Error::new(io::ErrorKind::AlreadyExists, msg)
            } else {
                sqlite_to_io(err)
            }
        })?;
    Ok(SnapshotReport {
        snap_id: snap_id.to_string(),
        edges: edge_sigs.len(),
        vectors: vec_hex.len(),
        merkle_root,
    })
}

/// Compute exact Hypergraph Edit Distance (HED) and SQ8 vector drift between two snapshots (`18.8`).
pub fn compute_temporal_drift(
    store: &SqliteHyperGraph,
    from_snap: &str,
    to_snap: &str,
    limit: usize,
) -> io::Result<TemporalDriftReport> {
    let (e_from, v_from) = load_snapshot(store, from_snap)?;
    let (e_to, v_to) = load_snapshot(store, to_snap)?;
    let added_edges = e_to.difference(&e_from).count();
    let deleted_edges = e_from.difference(&e_to).count();
    let hed_raw = added_edges + deleted_edges;
    let union_sz = e_from.union(&e_to).count().max(1);
    #[allow(clippy::cast_precision_loss)]
    let hed_normalized = round4((hed_raw as f32) / (union_sz as f32));

    let mut drifted = Vec::new();
    for (k, q_prev) in &v_from {
        if let Some(q_curr) = v_to.get(k) {
            let drift = (1.0 - cosine_sq8(q_prev, q_curr)).clamp(0.0, 2.0);
            if drift > 0.0001 {
                drifted.push(DriftedNode {
                    node_key: k.clone(),
                    cosine_drift: round4(drift),
                });
            }
        }
    }
    drifted.sort_by(|a, b| {
        b.cosine_drift
            .total_cmp(&a.cosine_drift)
            .then_with(|| a.node_key.cmp(&b.node_key))
    });
    drifted.truncate(limit.max(1));
    Ok(TemporalDriftReport {
        from_snap: from_snap.to_string(),
        to_snap: to_snap.to_string(),
        added_edges,
        deleted_edges,
        hed_raw,
        hed_normalized,
        drifted_nodes: drifted,
    })
}

/// Compute counterfactual edge-cut / split impact `do(cut(target))` (`18.9`, Proof 08).
///
/// Fails closed with `io::ErrorKind::NotFound` if `target` is not present as a node in the graph.
pub fn compute_cut_impact(store: &SqliteHyperGraph, target: &str) -> io::Result<CutImpactReport> {
    if !node_exists(store, target)? {
        let crate_candidate = format!("crate:{target}");
        let msg = if !target.starts_with("crate:") && node_exists(store, &crate_candidate)? {
            format!("unknown target node '{target}'; did you mean '{crate_candidate}'?")
        } else {
            format!("unknown target node '{target}' in hypergraph")
        };
        return Err(io::Error::new(io::ErrorKind::NotFound, msg));
    }
    let adj = load_dependency_graph(store)?;
    let all_nodes: BTreeSet<String> = adj
        .keys()
        .cloned()
        .chain(adj.values().flat_map(|v| v.iter().cloned()))
        .collect();
    let baseline_reach = total_reachable_pairs(&adj, &all_nodes, None);
    let post_cut_reach = total_reachable_pairs(&adj, &all_nodes, Some(target));
    let delta_reach = baseline_reach.saturating_sub(post_cut_reach);
    #[allow(clippy::cast_precision_loss)]
    let sensitivity = if baseline_reach == 0 {
        0.0
    } else {
        round4((delta_reach as f32) / (baseline_reach as f32))
    };
    let affected_nodes = reachable_from(&adj, target, None);
    Ok(CutImpactReport {
        target: target.to_string(),
        baseline_reach,
        post_cut_reach,
        delta_reach,
        sensitivity,
        affected_nodes,
    })
}

type PropGraph = (Vec<String>, Vec<Vec<usize>>, Vec<f32>, BTreeSet<String>);

fn load_property_hypergraph(store: &SqliteHyperGraph) -> io::Result<PropGraph> {
    let mut node_idx = BTreeMap::<String, usize>::new();
    let mut nodes = Vec::<String>::new();
    let mut seeds = Vec::<f32>::new();
    let mut observed = BTreeSet::<String>::new();
    let mut hyperedges = Vec::<Vec<usize>>::new();

    let mut intern = |k: &str, seed: f32, nodes: &mut Vec<String>, seeds: &mut Vec<f32>| -> usize {
        if let Some(&idx) = node_idx.get(k) {
            if seed > seeds[idx] {
                seeds[idx] = seed;
            }
            return idx;
        }
        let idx = nodes.len();
        node_idx.insert(k.to_string(), idx);
        nodes.push(k.to_string());
        seeds.push(seed);
        idx
    };

    let sql = "SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n2.key AS TEXT) \
               FROM edges e \
               JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
               JOIN nodes n0 ON n0.id = i0.node_id \
               JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1 \
               JOIN nodes n1 ON n1.id = i1.node_id \
               LEFT JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2 \
               LEFT JOIN nodes n2 ON n2.id = i2.node_id \
               WHERE n0.key IN (?1, ?2, ?3, ?4, ?5)";
    let mut stmt = store.conn().prepare(sql).map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map(
            params![
                EDGE_IDX_FN.as_bytes(),
                EDGE_IDX_C11_SINK.as_bytes(),
                EDGE_IDX_SECURITY.as_bytes(),
                EDGE_RUN_FUZZ_TRACE.as_bytes(),
                b"idx:loop_leak".as_slice(),
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .map_err(sqlite_to_io)?;

    for row in rows {
        let (kind, a, b_opt): (String, String, Option<String>) = row.map_err(sqlite_to_io)?;
        if kind == EDGE_RUN_FUZZ_TRACE {
            observed.insert(a.clone());
            let crash_seed = if b_opt.as_deref() == Some("status:crash") {
                1.0
            } else {
                0.0
            };
            let u = intern(&a, crash_seed, &mut nodes, &mut seeds);
            hyperedges.push(vec![u]);
            continue;
        }
        let seed = match kind.as_str() {
            EDGE_IDX_SECURITY | "idx:loop_leak" => 1.0,
            EDGE_IDX_C11_SINK => 0.8,
            _ => 0.0,
        };
        let u = intern(&a, seed, &mut nodes, &mut seeds);
        if let Some(b) = b_opt {
            let v = intern(&b, 0.0, &mut nodes, &mut seeds);
            hyperedges.push(vec![u, v]);
        } else {
            hyperedges.push(vec![u]);
        }
    }
    Ok((nodes, hyperedges, seeds, observed))
}

fn load_node_degrees(store: &SqliteHyperGraph) -> io::Result<BTreeMap<String, usize>> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n.key AS TEXT), COUNT(*) \
             FROM incidence i JOIN nodes n ON n.id = i.node_id \
             GROUP BY n.key",
        )
        .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(sqlite_to_io)?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (k, cnt) = row.map_err(sqlite_to_io)?;
        map.insert(k, usize::try_from(cnt).unwrap_or(0));
    }
    Ok(map)
}

fn load_fn_vectors(store: &SqliteHyperGraph) -> io::Result<Vec<(String, [i8; HYPERVEC_DIM])>> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n.key AS TEXT), v.qvec \
             FROM node_vectors v JOIN nodes n ON n.id = v.node_id \
             WHERE v.vec_kind = ?1 ORDER BY n.key",
        )
        .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map(params![VEC_KIND_FN_STRUCT], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })
        .map_err(sqlite_to_io)?;
    let mut out = Vec::new();
    for row in rows {
        let (k, blob) = row.map_err(sqlite_to_io)?;
        if let Some(q) = bytes_to_sq8(&blob) {
            out.push((k, q));
        }
    }
    Ok(out)
}

fn compute_centroid(vecs: &[(String, [i8; HYPERVEC_DIM])]) -> [i8; HYPERVEC_DIM] {
    if vecs.is_empty() {
        return [0i8; HYPERVEC_DIM];
    }
    let mut acc = [0.0f32; HYPERVEC_DIM];
    for (_, q) in vecs {
        for (dst, &v) in acc.iter_mut().zip(q.iter()) {
            *dst += f32::from(v);
        }
    }
    crate::vector_embed::quantize_sq8(&acc)
}

fn load_static_edge_signatures(store: &SqliteHyperGraph) -> io::Result<BTreeSet<String>> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT GROUP_CONCAT(CAST(n.key AS TEXT), '|') \
             FROM ( \
               SELECT i.edge_id, i.position, n.key \
               FROM incidence i \
               JOIN nodes n ON n.id = i.node_id \
               WHERE i.edge_id IN ( \
                 SELECT i0.edge_id FROM incidence i0 \
                 JOIN nodes n0 ON n0.id = i0.node_id \
                 WHERE i0.position = 0 AND CAST(n0.key AS TEXT) LIKE 'idx:%' \
               ) \
               ORDER BY i.edge_id, i.position \
             ) sub \
             JOIN nodes n ON n.key = sub.key \
             GROUP BY sub.edge_id",
        )
        .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sqlite_to_io)?;
    rows.collect::<rusqlite::Result<BTreeSet<_>>>()
        .map_err(sqlite_to_io)
}

type SnapshotData = (BTreeSet<String>, BTreeMap<String, [i8; HYPERVEC_DIM]>);

fn load_snapshot(store: &SqliteHyperGraph, snap_id: &str) -> io::Result<SnapshotData> {
    let (ej, vj): (String, String) = store
        .conn()
        .query_row(
            "SELECT edges_json, vectors_json FROM graph_snapshots WHERE snap_id = ?1",
            params![snap_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sqlite_to_io)?;
    let edges: BTreeSet<String> = serde_json::from_str(&ej).map_err(io::Error::other)?;
    let raw_vecs: BTreeMap<String, Vec<i8>> =
        serde_json::from_str(&vj).map_err(io::Error::other)?;
    let mut vecs = BTreeMap::new();
    for (k, v) in raw_vecs {
        if v.len() == HYPERVEC_DIM {
            let mut arr = [0i8; HYPERVEC_DIM];
            arr.copy_from_slice(&v);
            vecs.insert(k, arr);
        }
    }
    Ok((edges, vecs))
}

fn load_dependency_graph(
    store: &SqliteHyperGraph,
) -> io::Result<BTreeMap<String, BTreeSet<String>>> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT) \
             FROM edges e \
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
             JOIN nodes n0 ON n0.id = i0.node_id \
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1 \
             JOIN nodes n1 ON n1.id = i1.node_id \
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2 \
             JOIN nodes n2 ON n2.id = i2.node_id \
             WHERE n0.key IN (?1, ?2, ?3)",
        )
        .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map(
            params![
                EDGE_IDX_DEP.as_bytes(),
                EDGE_IDX_C11_SINK.as_bytes(),
                b"idx:call".as_slice(),
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(sqlite_to_io)?;
    let mut adj = BTreeMap::<String, BTreeSet<String>>::new();
    for row in rows {
        let (src, dst) = row.map_err(sqlite_to_io)?;
        adj.entry(src).or_default().insert(dst);
    }
    Ok(adj)
}

fn total_reachable_pairs(
    adj: &BTreeMap<String, BTreeSet<String>>,
    nodes: &BTreeSet<String>,
    cut: Option<&str>,
) -> usize {
    let mut total = 0usize;
    for start in nodes {
        if cut == Some(start.as_str()) {
            continue;
        }
        total += reachable_from(adj, start, cut).len();
    }
    total
}

fn reachable_from(
    adj: &BTreeMap<String, BTreeSet<String>>,
    start: &str,
    cut: Option<&str>,
) -> Vec<String> {
    let mut visited = BTreeSet::new();
    let mut q = VecDeque::new();
    q.push_back(start.to_string());
    while let Some(cur) = q.pop_front() {
        if let Some(nexts) = adj.get(&cur) {
            for nxt in nexts {
                if cut == Some(nxt.as_str()) || nxt == start {
                    continue;
                }
                if visited.insert(nxt.clone()) {
                    q.push_back(nxt.clone());
                }
            }
        }
    }
    visited.into_iter().collect()
}

fn node_exists(store: &SqliteHyperGraph, key: &str) -> io::Result<bool> {
    let found: Option<i64> = store
        .conn()
        .query_row(
            "SELECT 1 FROM nodes WHERE key = ?1 LIMIT 1",
            params![key.as_bytes()],
            |r| r.get(0),
        )
        .optional()
        .map_err(sqlite_to_io)?;
    Ok(found.is_some())
}

fn round4(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}

#[allow(clippy::needless_pass_by_value)]
fn sqlite_to_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}
