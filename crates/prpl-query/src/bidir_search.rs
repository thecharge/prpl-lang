//! Bidirectional CSR Search with Tier-0 `SccTopoIndex` + 128-bit `ReachBloomSummary`
//! pre-filter and Tier-2 degree-balanced Pohl MM bidirectional shortest-path search (`Task 4.7`).

use crate::fastrange::{fast_range64, mix64};
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Compact dual-orientation directed CSR adjacency graph for fast reachability queries.
#[derive(Debug, Clone)]
pub struct DirectedCsr {
    /// Total number of dense node ordinals `0..node_count`.
    pub node_count: usize,
    /// Forward CSR row offsets (length `node_count + 1`).
    pub fwd_offsets: Vec<u32>,
    /// Forward CSR neighbor targets.
    pub fwd_targets: Vec<u32>,
    /// Reverse CSR row offsets (length `node_count + 1`).
    pub rev_offsets: Vec<u32>,
    /// Reverse CSR predecessor targets.
    pub rev_targets: Vec<u32>,
}

/// Tier-0 Tarjan SCC condensation + topological rank index (`Task 4.7`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SccTopoIndex {
    /// Dense SCC component ID for each node `0..node_count`.
    pub comp_of: Vec<u32>,
    /// Topological rank for each SCC (`u -> v` across distinct SCCs implies `rank[u] < rank[v]`).
    pub topo_rank: Vec<u32>,
    /// Total number of strongly connected components.
    pub scc_count: usize,
}

/// Tier-0 128-bit transitive reachability Bloom summary propagated over the SCC DAG (`Task 4.7`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachBloomSummary {
    /// 128-bit reachability summary mask per SCC component.
    pub scc_masks: Vec<u128>,
}

/// Result of a shortest-path reachability query over [`DirectedCsr`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BidirSearchResult {
    /// Whether `dst` is reachable from `src`.
    pub reachable: bool,
    /// Shortest edge count (`witness.len() - 1`) when reachable.
    pub distance: Option<usize>,
    /// Exact shortest node-ordinal witness path `[src, ..., dst]`.
    pub witness: Vec<u32>,
    /// Number of nodes popped/expanded during search (`0` when pruned by Tier-0).
    pub expanded_nodes: usize,
    /// Whether Tier-0 (`SccTopoIndex` / `ReachBloomSummary`) pruned the query in `O(1)`.
    pub pruned_by_tier0: bool,
}

/// Bundled Tier-0 + Tier-2 bidirectional search index over a [`DirectedCsr`].
#[derive(Debug, Clone)]
pub struct BidirSearchIndex {
    /// Dual-orientation directed CSR graph.
    pub graph: DirectedCsr,
    /// Tier-0 Tarjan SCC + topological rank table.
    pub scc: SccTopoIndex,
    /// Tier-0 128-bit transitive reachability Bloom summary.
    pub bloom: ReachBloomSummary,
}

impl DirectedCsr {
    /// Build a [`DirectedCsr`] from raw `(src, dst)` edges over `0..node_count`.
    #[must_use]
    pub fn from_edges(node_count: usize, edges: &[(u32, u32)]) -> Self {
        let mut fwd_lists: Vec<Vec<u32>> = vec![Vec::new(); node_count];
        let mut rev_lists: Vec<Vec<u32>> = vec![Vec::new(); node_count];
        for &(u, v) in edges {
            if (u as usize) < node_count && (v as usize) < node_count {
                fwd_lists[u as usize].push(v);
                rev_lists[v as usize].push(u);
            }
        }
        let (fwd_offsets, fwd_targets) = pack_adj_lists(&mut fwd_lists);
        let (rev_offsets, rev_targets) = pack_adj_lists(&mut rev_lists);
        Self {
            node_count,
            fwd_offsets,
            fwd_targets,
            rev_offsets,
            rev_targets,
        }
    }

    /// Project directed dependency/call edges (`slot 1 -> slot 2`) from a [`PackedCsrGraph`].
    #[must_use]
    pub fn from_packed_csr(csr: &PackedCsrGraph) -> Self {
        let mut edges = Vec::new();
        for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
            if !matches!(
                kind,
                edge_kind::IDX_DEP | edge_kind::IDX_CALL | edge_kind::IDX_C11_SINK
            ) {
                continue;
            }
            let Ok(e_ord) = u32::try_from(idx) else {
                continue;
            };
            if let (Some(u), Some(v)) = (node_at_pos(csr, e_ord, 1), node_at_pos(csr, e_ord, 2)) {
                edges.push((u, v));
            }
        }
        Self::from_edges(csr.node_ids.len(), &edges)
    }

    /// Build a [`DirectedCsr`] and dense key table from a string adjacency map.
    #[must_use]
    pub fn from_string_adj(
        adj: &BTreeMap<String, BTreeSet<String>>,
    ) -> (Self, Vec<String>, BTreeMap<String, u32>) {
        let mut keys_set = BTreeSet::new();
        for (u, nbrs) in adj {
            keys_set.insert(u.clone());
            for v in nbrs {
                keys_set.insert(v.clone());
            }
        }
        let keys: Vec<String> = keys_set.into_iter().collect();
        let mut key_to_ord = BTreeMap::new();
        for (i, k) in keys.iter().enumerate() {
            if let Ok(ord) = u32::try_from(i) {
                key_to_ord.insert(k.clone(), ord);
            }
        }
        let mut edges = Vec::new();
        for (u, nbrs) in adj {
            if let Some(&uo) = key_to_ord.get(u) {
                for v in nbrs {
                    if let Some(&vo) = key_to_ord.get(v) {
                        edges.push((uo, vo));
                    }
                }
            }
        }
        (Self::from_edges(keys.len(), &edges), keys, key_to_ord)
    }

    /// Forward neighbors of node `u`.
    #[inline]
    #[must_use]
    pub fn fwd_neighbors(&self, u: u32) -> &[u32] {
        let idx = u as usize;
        if idx >= self.node_count {
            return &[];
        }
        let s = self.fwd_offsets[idx] as usize;
        let e = self.fwd_offsets[idx + 1] as usize;
        &self.fwd_targets[s..e]
    }

    /// Reverse neighbors (predecessors) of node `u`.
    #[inline]
    #[must_use]
    pub fn rev_neighbors(&self, u: u32) -> &[u32] {
        let idx = u as usize;
        if idx >= self.node_count {
            return &[];
        }
        let s = self.rev_offsets[idx] as usize;
        let e = self.rev_offsets[idx + 1] as usize;
        &self.rev_targets[s..e]
    }
}

impl SccTopoIndex {
    /// Compute Tarjan SCCs and topological ranks iteratively (stack-safe for deep graphs).
    #[must_use]
    pub fn build(graph: &DirectedCsr) -> Self {
        let n = graph.node_count;
        let mut index_of = vec![u32::MAX; n];
        let mut lowlink = vec![0u32; n];
        let mut on_stack = vec![false; n];
        let mut tarjan_stack: Vec<u32> = Vec::new();
        let mut comp_of = vec![u32::MAX; n];
        let mut next_index = 0u32;
        let mut scc_count = 0u32;

        for start in 0..n {
            if index_of[start] != u32::MAX {
                continue;
            }
            let Ok(start_u) = u32::try_from(start) else {
                break;
            };
            let mut frames: Vec<(u32, usize)> = vec![(start_u, 0)];
            index_of[start] = next_index;
            lowlink[start] = next_index;
            next_index += 1;
            tarjan_stack.push(start_u);
            on_stack[start] = true;

            while let Some((v, edge_pos)) = frames.pop() {
                let nbrs = graph.fwd_neighbors(v);
                if edge_pos < nbrs.len() {
                    frames.push((v, edge_pos + 1));
                    let w = nbrs[edge_pos];
                    let wi = w as usize;
                    if index_of[wi] == u32::MAX {
                        index_of[wi] = next_index;
                        lowlink[wi] = next_index;
                        next_index += 1;
                        tarjan_stack.push(w);
                        on_stack[wi] = true;
                        frames.push((w, 0));
                    } else if on_stack[wi] {
                        lowlink[v as usize] = lowlink[v as usize].min(index_of[wi]);
                    }
                } else {
                    if let Some(&(parent, _)) = frames.last() {
                        lowlink[parent as usize] =
                            lowlink[parent as usize].min(lowlink[v as usize]);
                    }
                    if lowlink[v as usize] == index_of[v as usize] {
                        while let Some(w) = tarjan_stack.pop() {
                            on_stack[w as usize] = false;
                            comp_of[w as usize] = scc_count;
                            if w == v {
                                break;
                            }
                        }
                        scc_count += 1;
                    }
                }
            }
        }
        // Tarjan emits SCCs in reverse topological order: comp_id 0 is a sink SCC.
        let mut topo_rank = vec![0u32; scc_count as usize];
        for c in 0..scc_count {
            topo_rank[c as usize] = (scc_count - 1) - c;
        }
        Self {
            comp_of,
            topo_rank,
            scc_count: scc_count as usize,
        }
    }

    /// Return `false` if topological rank ordering guarantees `dst` is unreachable from `src`.
    #[inline]
    #[must_use]
    pub fn can_reach_topo(&self, src: u32, dst: u32) -> bool {
        let (si, di) = (src as usize, dst as usize);
        if si >= self.comp_of.len() || di >= self.comp_of.len() {
            return false;
        }
        let cs = self.comp_of[si];
        let cd = self.comp_of[di];
        cs == cd || self.topo_rank[cs as usize] < self.topo_rank[cd as usize]
    }
}

impl ReachBloomSummary {
    /// Propagate 128-bit transitive reachability Bloom masks bottom-up over the SCC DAG.
    #[must_use]
    pub fn build(graph: &DirectedCsr, scc: &SccTopoIndex) -> Self {
        let mut scc_masks = vec![0u128; scc.scc_count];
        let mut dag_adj: Vec<Vec<u32>> = vec![Vec::new(); scc.scc_count];
        for u in 0..graph.node_count {
            let Ok(uu) = u32::try_from(u) else {
                break;
            };
            let cu = scc.comp_of[u];
            for &v in graph.fwd_neighbors(uu) {
                let cv = scc.comp_of[v as usize];
                if cu != cv {
                    dag_adj[cu as usize].push(cv);
                }
            }
        }
        // Tarjan SCC IDs 0..scc_count are already in reverse topological order (sinks first).
        for c in 0..scc.scc_count {
            let Ok(cu) = u32::try_from(c) else {
                break;
            };
            let mut mask = scc_bloom_bits(cu);
            for &next_c in &dag_adj[c] {
                mask |= scc_masks[next_c as usize];
            }
            scc_masks[c] = mask;
        }
        Self { scc_masks }
    }

    /// Return `false` if the 128-bit Bloom summary guarantees `dst` is unreachable from `src`.
    #[inline]
    #[must_use]
    pub fn may_reach(&self, scc: &SccTopoIndex, src: u32, dst: u32) -> bool {
        if !scc.can_reach_topo(src, dst) {
            return false;
        }
        let cs = scc.comp_of[src as usize];
        let cd = scc.comp_of[dst as usize];
        let need = scc_bloom_bits(cd);
        (self.scc_masks[cs as usize] & need) == need
    }
}

impl BidirSearchIndex {
    /// Build a complete Tier-0 + Tier-2 search index over `graph`.
    #[must_use]
    pub fn new(graph: DirectedCsr) -> Self {
        let scc = SccTopoIndex::build(&graph);
        let bloom = ReachBloomSummary::build(&graph, &scc);
        Self { graph, scc, bloom }
    }

    /// Build a search index directly from a [`PackedCsrGraph`].
    #[must_use]
    pub fn from_packed_csr(csr: &PackedCsrGraph) -> Self {
        Self::new(DirectedCsr::from_packed_csr(csr))
    }

    /// Tier-0 + Tier-2 degree-balanced Pohl MM bidirectional shortest-path search.
    #[must_use]
    pub fn shortest_path_bidir(&self, src: u32, dst: u32) -> BidirSearchResult {
        let n = self.graph.node_count;
        if (src as usize) >= n || (dst as usize) >= n {
            return unreachable_result(0, true);
        }
        if src == dst {
            return BidirSearchResult {
                reachable: true,
                distance: Some(0),
                witness: vec![src],
                expanded_nodes: 1,
                pruned_by_tier0: false,
            };
        }
        if !self.bloom.may_reach(&self.scc, src, dst) {
            return unreachable_result(0, true);
        }
        run_pohl_mm_bidir(&self.graph, src, dst)
    }

    /// Reference unidirectional BFS shortest-path search for parity & speedup verification.
    #[must_use]
    pub fn shortest_path_unidir_bfs(&self, src: u32, dst: u32) -> BidirSearchResult {
        let n = self.graph.node_count;
        if (src as usize) >= n || (dst as usize) >= n {
            return unreachable_result(0, false);
        }
        if src == dst {
            return BidirSearchResult {
                reachable: true,
                distance: Some(0),
                witness: vec![src],
                expanded_nodes: 1,
                pruned_by_tier0: false,
            };
        }
        let mut depths = vec![u32::MAX; n];
        let mut parent = vec![u32::MAX; n];
        let mut queue = VecDeque::new();
        depths[src as usize] = 0;
        queue.push_back(src);
        let mut expanded = 0usize;
        while let Some(u) = queue.pop_front() {
            expanded += 1;
            if u == dst {
                let witness = reconstruct_forward_path(src, dst, &parent);
                return BidirSearchResult {
                    reachable: true,
                    distance: Some(witness.len().saturating_sub(1)),
                    witness,
                    expanded_nodes: expanded,
                    pruned_by_tier0: false,
                };
            }
            let next_d = depths[u as usize] + 1;
            for &v in self.graph.fwd_neighbors(u) {
                if depths[v as usize] == u32::MAX {
                    depths[v as usize] = next_d;
                    parent[v as usize] = u;
                    queue.push_back(v);
                }
            }
        }
        unreachable_result(expanded, false)
    }
}

fn run_pohl_mm_bidir(graph: &DirectedCsr, src: u32, dst: u32) -> BidirSearchResult {
    let n = graph.node_count;
    let mut dist_f = vec![u32::MAX; n];
    let mut dist_b = vec![u32::MAX; n];
    let mut parent_f = vec![u32::MAX; n];
    let mut parent_b = vec![u32::MAX; n];
    let mut q_f = VecDeque::from([src]);
    let mut q_b = VecDeque::from([dst]);
    dist_f[src as usize] = 0;
    dist_b[dst as usize] = 0;

    let mut best_dist = u32::MAX;
    let mut meet_node = u32::MAX;
    let mut expanded = 0usize;

    while !q_f.is_empty() && !q_b.is_empty() {
        let min_f = q_f.front().map_or(u32::MAX, |&u| dist_f[u as usize]);
        let min_b = q_b.front().map_or(u32::MAX, |&u| dist_b[u as usize]);
        if min_f.saturating_add(min_b) >= best_dist {
            break;
        }
        let deg_f: usize = q_f.iter().map(|&u| graph.fwd_neighbors(u).len() + 1).sum();
        let deg_b: usize = q_b.iter().map(|&u| graph.rev_neighbors(u).len() + 1).sum();
        if deg_f <= deg_b {
            expand_level_fwd(
                graph,
                &mut q_f,
                &mut dist_f,
                &mut parent_f,
                &dist_b,
                &mut best_dist,
                &mut meet_node,
                &mut expanded,
            );
        } else {
            expand_level_bwd(
                graph,
                &mut q_b,
                &mut dist_b,
                &mut parent_b,
                &dist_f,
                &mut best_dist,
                &mut meet_node,
                &mut expanded,
            );
        }
    }

    if meet_node == u32::MAX {
        return unreachable_result(expanded, false);
    }
    let witness = reconstruct_bidir_path(src, dst, meet_node, &parent_f, &parent_b);
    BidirSearchResult {
        reachable: true,
        distance: Some(witness.len().saturating_sub(1)),
        witness,
        expanded_nodes: expanded,
        pruned_by_tier0: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_level_fwd(
    graph: &DirectedCsr,
    q_f: &mut VecDeque<u32>,
    dist_f: &mut [u32],
    parent_f: &mut [u32],
    dist_b: &[u32],
    best_dist: &mut u32,
    meet_node: &mut u32,
    expanded: &mut usize,
) {
    let level_len = q_f.len();
    for _ in 0..level_len {
        let Some(u) = q_f.pop_front() else {
            break;
        };
        *expanded += 1;
        let next_d = dist_f[u as usize] + 1;
        for &v in graph.fwd_neighbors(u) {
            if dist_f[v as usize] == u32::MAX {
                dist_f[v as usize] = next_d;
                parent_f[v as usize] = u;
                q_f.push_back(v);
            }
            if dist_b[v as usize] != u32::MAX {
                let cand = dist_f[v as usize].saturating_add(dist_b[v as usize]);
                if cand < *best_dist {
                    *best_dist = cand;
                    *meet_node = v;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_level_bwd(
    graph: &DirectedCsr,
    q_b: &mut VecDeque<u32>,
    dist_b: &mut [u32],
    parent_b: &mut [u32],
    dist_f: &[u32],
    best_dist: &mut u32,
    meet_node: &mut u32,
    expanded: &mut usize,
) {
    let level_len = q_b.len();
    for _ in 0..level_len {
        let Some(u) = q_b.pop_front() else {
            break;
        };
        *expanded += 1;
        let next_d = dist_b[u as usize] + 1;
        for &v in graph.rev_neighbors(u) {
            if dist_b[v as usize] == u32::MAX {
                dist_b[v as usize] = next_d;
                parent_b[v as usize] = u;
                q_b.push_back(v);
            }
            if dist_f[v as usize] != u32::MAX {
                let cand = dist_f[v as usize].saturating_add(dist_b[v as usize]);
                if cand < *best_dist {
                    *best_dist = cand;
                    *meet_node = v;
                }
            }
        }
    }
}

fn reconstruct_forward_path(src: u32, dst: u32, parent: &[u32]) -> Vec<u32> {
    let mut rev = vec![dst];
    let mut cur = dst;
    while cur != src && parent[cur as usize] != u32::MAX {
        cur = parent[cur as usize];
        rev.push(cur);
    }
    rev.reverse();
    rev
}

fn reconstruct_bidir_path(
    src: u32,
    dst: u32,
    meet: u32,
    parent_f: &[u32],
    parent_b: &[u32],
) -> Vec<u32> {
    let mut path = reconstruct_forward_path(src, meet, parent_f);
    let mut cur = meet;
    while cur != dst && parent_b[cur as usize] != u32::MAX {
        cur = parent_b[cur as usize];
        path.push(cur);
    }
    path
}

fn unreachable_result(expanded_nodes: usize, pruned_by_tier0: bool) -> BidirSearchResult {
    BidirSearchResult {
        reachable: false,
        distance: None,
        witness: Vec::new(),
        expanded_nodes,
        pruned_by_tier0,
    }
}

fn pack_adj_lists(lists: &mut [Vec<u32>]) -> (Vec<u32>, Vec<u32>) {
    let mut offsets = Vec::with_capacity(lists.len() + 1);
    let mut targets = Vec::new();
    offsets.push(0);
    for adj in lists.iter_mut() {
        adj.sort_unstable();
        adj.dedup();
        targets.extend_from_slice(adj);
        offsets.push(u32::try_from(targets.len()).unwrap_or(u32::MAX));
    }
    (offsets, targets)
}

fn node_at_pos(csr: &PackedCsrGraph, e_ord: u32, pos: u16) -> Option<u32> {
    csr.nodes_for_edge(e_ord)
        .iter()
        .find(|&&(_, p)| p == pos)
        .map(|&(n_ord, _)| n_ord)
}

#[inline]
fn scc_bloom_bits(scc_id: u32) -> u128 {
    let h1 = mix64(u64::from(scc_id).wrapping_add(1));
    let h2 = mix64(h1 ^ 0x517c_c1b7_2722_0a95);
    let b1 = fast_range64(h1, 128);
    let b2 = fast_range64(h2, 128);
    (1u128 << b1) | (1u128 << b2)
}
