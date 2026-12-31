//! Integration tests for 100M `LoC` deterministic 64-shard federation (`Task 4.11`).

use prpl_constants::graph::{
    DEFAULT_SHARD_COUNT, EDGE_IDX_DEP, MAX_ATTACHED_SHARDS, MAX_RESIDENT_SHARD_CSRS,
    SHARD_CATALOG_FILE,
};
use prpl_query::shard_federation::{FederatedHyperGraph, ShardRouter};
use prpl_test_support::TempWorkspace;
use std::collections::BTreeSet;

#[test]
fn shard_federation_routes_deterministically_and_merges_k4_keyset() {
    let ws = TempWorkspace::new("shard_fed_k4");
    let fed = FederatedHyperGraph::open(ws.path(), DEFAULT_SHARD_COUNT).unwrap();
    assert!(ws.path().join(SHARD_CATALOG_FILE).exists());

    // Deterministic routing across 64 shards
    let router = ShardRouter::default();
    let s1 = router.shard_for_key("fn:crates/prpl-query/src/lib.rs::main");
    let s2 = router.shard_for_key("fn:crates/prpl-query/src/lib.rs::main");
    assert_eq!(s1, s2);
    assert!(s1 < DEFAULT_SHARD_COUNT);

    // Record edges spanning multiple shards
    let mut touched_shards = BTreeSet::new();
    for i in 0..24 {
        let src = format!("crate:unit_{i:02}");
        let dst = format!("crate:unit_{:02}", (i + 7) % 24);
        let sid = fed
            .record_federated_edge(&[EDGE_IDX_DEP, &src, &dst], 1, 10)
            .unwrap();
        touched_shards.insert(sid);
    }
    assert!(
        touched_shards.len() >= 4,
        "expected edges across >= 4 shards"
    );

    // Cross-shard summary CSR is populated
    let summary = fed.load_cross_shard_csr().unwrap();
    assert_eq!(summary.shard_count, DEFAULT_SHARD_COUNT);
    assert!(!summary.targets.is_empty());

    // K <= 4 federated keyset merge succeeds and returns sorted keys
    let first_four: Vec<usize> = touched_shards
        .iter()
        .copied()
        .take(MAX_ATTACHED_SHARDS)
        .collect();
    let page1 = fed.federated_keyset_nodes(&first_four, "", 5).unwrap();
    assert!(!page1.is_empty());
    assert!(page1.len() <= 5);
    for pair in page1.windows(2) {
        assert!(pair[0].key <= pair[1].key, "merged keyset must be sorted");
    }

    // Next keyset page strictly follows last key of page 1
    let last_key = page1.last().unwrap().key.clone();
    let page2 = fed
        .federated_keyset_nodes(&first_four, &last_key, 5)
        .unwrap();
    for row in &page2 {
        assert!(
            row.key > last_key,
            "keyset page 2 must be strictly > cursor"
        );
    }

    // K > 4 must fail closed
    let five_shards: Vec<usize> = (0..=MAX_ATTACHED_SHARDS).collect();
    let err = fed
        .federated_keyset_nodes(&five_shards, "", 10)
        .unwrap_err();
    assert!(err.to_string().contains("K <= 4"));
}

#[test]
fn shard_federation_enforces_lru_w2_eviction_and_passive_checkpoint() {
    let ws = TempWorkspace::new("shard_fed_lru");
    let mut fed = FederatedHyperGraph::open(ws.path(), DEFAULT_SHARD_COUNT).unwrap();

    // Populate 3 distinct shards directly
    for sid in [0usize, 1, 2] {
        let store = fed.open_shard(sid).unwrap();
        let k = format!("file:shard_{sid}.prpl");
        store
            .record_edge(&[EDGE_IDX_DEP, &k, "crate:core"], 1, 0)
            .unwrap();
    }

    // Load shard 0, shard 1 -> resident == 2, evictions == 0
    let _ = fed.shard_csr(0).unwrap();
    let _ = fed.shard_csr(1).unwrap();
    assert_eq!(fed.csr_cache().resident_count(), MAX_RESIDENT_SHARD_CSRS);
    assert_eq!(fed.csr_cache().eviction_count(), 0);

    // Touch shard 0 again (hit), then load shard 2 -> evicts LRU shard 1
    let _ = fed.shard_csr(0).unwrap();
    let _ = fed.shard_csr(2).unwrap();
    assert_eq!(fed.csr_cache().resident_count(), MAX_RESIDENT_SHARD_CSRS);
    assert_eq!(fed.csr_cache().eviction_count(), 1);

    // Background passive checkpoint succeeds cleanly
    let ckpt = fed.checkpoint_shard_passive(0).unwrap();
    assert_eq!(ckpt.busy, 0);
}
