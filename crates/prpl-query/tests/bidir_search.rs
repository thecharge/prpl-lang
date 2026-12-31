//! Integration tests for Bidirectional CSR Search (`Task 4.7`).

use prpl_constants::graph::EDGE_IDX_DEP;
use prpl_query::bidir_search::{BidirSearchIndex, DirectedCsr};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_test_support::TempWorkspace;

fn build_layered_expander(layers: usize, width: usize) -> DirectedCsr {
    let total = layers * width + 2;
    let src = 0u32;
    let dst = u32::try_from(total - 1).unwrap();
    let mut edges = Vec::new();
    for w in 0..width {
        let first = u32::try_from(1 + w).unwrap();
        edges.push((src, first));
    }
    for l in 0..layers.saturating_sub(1) {
        for w in 0..width {
            let u = u32::try_from(1 + l * width + w).unwrap();
            for offset in 0..3 {
                let next_w = (w + offset) % width;
                let v = u32::try_from(1 + (l + 1) * width + next_w).unwrap();
                edges.push((u, v));
            }
        }
    }
    let last_layer = layers.saturating_sub(1);
    for w in 0..width {
        let u = u32::try_from(1 + last_layer * width + w).unwrap();
        edges.push((u, dst));
    }
    DirectedCsr::from_edges(total, &edges)
}

#[test]
fn bidir_search_matches_unidir_witness_with_strictly_fewer_expansions() {
    let csr = build_layered_expander(8, 12);
    let dst = u32::try_from(csr.node_count - 1).unwrap();
    let index = BidirSearchIndex::new(csr);

    let unidir = index.shortest_path_unidir_bfs(0, dst);
    let bidir = index.shortest_path_bidir(0, dst);

    assert!(unidir.reachable);
    assert!(bidir.reachable);
    assert_eq!(bidir.distance, unidir.distance);
    assert_eq!(bidir.witness.first(), Some(&0));
    assert_eq!(bidir.witness.last(), Some(&dst));
    assert_eq!(bidir.witness.len(), unidir.witness.len());
    // Every consecutive pair in witness must be a real directed edge
    for pair in bidir.witness.windows(2) {
        assert!(
            index.graph.fwd_neighbors(pair[0]).contains(&pair[1]),
            "witness edge {} -> {} must exist",
            pair[0],
            pair[1]
        );
    }
    assert!(
        bidir.expanded_nodes < unidir.expanded_nodes,
        "bidirectional search must expand strictly fewer nodes ({} vs {})",
        bidir.expanded_nodes,
        unidir.expanded_nodes
    );
}

#[test]
fn bidir_search_tier0_prunes_unreachable_pairs_with_zero_expansions() {
    // Disjoint DAGs: 0 -> 1 -> 2 and 3 -> 4 -> 5, plus reverse query 2 -> 0
    let csr = DirectedCsr::from_edges(6, &[(0, 1), (1, 2), (3, 4), (4, 5)]);
    let index = BidirSearchIndex::new(csr);

    let rev = index.shortest_path_bidir(2, 0);
    assert!(!rev.reachable);
    assert!(rev.pruned_by_tier0);
    assert_eq!(rev.expanded_nodes, 0);

    let cross = index.shortest_path_bidir(0, 5);
    assert!(!cross.reachable);
    assert!(cross.pruned_by_tier0);
    assert_eq!(cross.expanded_nodes, 0);
}

#[test]
fn bidir_search_integrates_with_packed_csr_graph() {
    let ws = TempWorkspace::new("bidir_csr");
    let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:a", "crate:b"], 1, 0)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:b", "crate:c"], 1, 0)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:c", "crate:d"], 1, 0)
        .unwrap();

    let packed = PackedCsrGraph::from_sqlite(&store).unwrap();
    let index = BidirSearchIndex::from_packed_csr(&packed);
    let a = packed.key_to_node_ord["crate:a"];
    let d = packed.key_to_node_ord["crate:d"];
    let res = index.shortest_path_bidir(a, d);
    assert!(res.reachable);
    assert_eq!(res.distance, Some(3));
    assert_eq!(res.witness.len(), 4);
}
