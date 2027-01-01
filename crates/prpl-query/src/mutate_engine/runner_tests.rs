use super::*;

#[test]
fn crate_worker_count_bounds_concurrency() {
    assert_eq!(crate_worker_count(0), 0);
    assert_eq!(crate_worker_count(1), 1);
    assert!(crate_worker_count(20) <= 2);
    assert!(crate_worker_count(20) >= 1);
}

#[test]
fn dynamic_mutastic_workers_scales_up_when_one_crate_remains() {
    assert_eq!(dynamic_mutastic_workers(8, 1, 2), 8);
    assert_eq!(dynamic_mutastic_workers(8, 2, 2), 4);
    assert_eq!(dynamic_mutastic_workers(8, 10, 2), 4);
    assert_eq!(dynamic_mutastic_workers(1, 4, 2), 1);
}

#[test]
fn temp_dir_guard_cleans_only_ephemeral_dirs() {
    let ws = prpl_test_support::TempWorkspace::new("mut_guard");
    let eph = ws.path().join("eph");
    let keep = ws.path().join("keep");
    std::fs::create_dir_all(&eph).unwrap();
    std::fs::create_dir_all(&keep).unwrap();
    {
        let _g1 = TempDirGuard {
            path: Some(eph.clone()),
            ephemeral: true,
        };
        let _g2 = TempDirGuard {
            path: Some(keep.clone()),
            ephemeral: false,
        };
    }
    assert!(!eph.exists());
    assert!(keep.exists());
}

#[test]
fn partition_cached_crates_respects_seeded_receipt_and_force_fresh_bypass() {
    let ws = prpl_test_support::TempWorkspace::new("mut_cache_bypass");
    let db_path = ws.path().join("graph.sqlite");
    let store = SqliteHyperGraph::open(&db_path).expect("open store");
    store
        .record_edge(
            &[
                prpl_constants::graph::EDGE_IDX_FILE,
                "file:crates/alpha/src/lib.rs",
                "lang:rust",
                "crate:alpha",
                "file_sha:deadbeef",
            ],
            10,
            0,
        )
        .expect("seed crate file edge");
    let closure = store.crate_closure_digest("alpha").expect("closure");
    store
        .record_gate_run("mut_bundle:alpha", &closure, "comp-sha", "ok", 5, 1_000)
        .expect("seed gate receipt");

    let dirty = vec!["alpha".to_owned()];
    let (cached_slots, uncached_default) =
        partition_cached_crates(&store, &dirty, "comp-sha", false).expect("cached partition");
    assert!(uncached_default.is_empty());
    assert!(cached_slots[0].as_ref().is_some_and(|r| r.cached));

    let (forced_slots, uncached_forced) =
        partition_cached_crates(&store, &dirty, "comp-sha", true).expect("forced partition");
    assert!(forced_slots[0].is_none());
    assert_eq!(uncached_forced.len(), 1);
    assert_eq!(uncached_forced[0].crate_name, "alpha");
}

#[test]
fn changed_crates_since_missing_base_ref_falls_back_to_all_workspace_crates() {
    let ws = prpl_test_support::TempWorkspace::new("mut_missing_ref");
    for name in ["alpha", "beta"] {
        let dir = ws.path().join("crates").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "# dummy workspace crate\n").unwrap();
    }
    let found = changed_crates_since(ws.path(), "nonexistent-ref-deadbeef").expect("fallback");
    assert_eq!(found, vec!["alpha".to_owned(), "beta".to_owned()]);
}

#[test]
fn worker_cap_and_raii_cleanup_on_panic_work() {
    assert_eq!(cap_worker_jobs(8, Some(2)), 2);
    assert_eq!(cap_worker_jobs(1, Some(4)), 1);
    assert_eq!(cap_worker_jobs(0, None), 1);
    assert_eq!(crate_worker_count_capped(6, Some(1)), 1);
    assert_eq!(crate_worker_count_capped(6, Some(2)), 2);

    let ws = prpl_test_support::TempWorkspace::new("mut_panic_guard");
    let worker_dir = ws.path().join("worker-0");
    std::fs::create_dir_all(&worker_dir).unwrap();
    let dir_clone = worker_dir.clone();
    let panicked = std::panic::catch_unwind(move || {
        let _guard = TempDirGuard {
            path: Some(dir_clone),
            ephemeral: true,
        };
        panic!("simulated worker panic");
    });
    assert!(panicked.is_err());
    assert!(
        !worker_dir.exists(),
        "ephemeral worker target dir must be cleaned up on panic"
    );
}
