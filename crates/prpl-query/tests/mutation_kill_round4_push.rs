#![forbid(unsafe_code)]
//! Round-4 targeted mutation-killing tests for `packed_csr.rs`, `red_green.rs`,
//! `release_plan.rs`, `sqlite_store/queries.rs`, and `vector_embed.rs`.

use prpl_constants::graph::{EDGE_IDX_DEP, EDGE_IDX_FILE};
use prpl_query::packed_csr::{PackedCsrGraph, edge_kind};
use prpl_query::red_green::{FacetKind, QueryDb, SymbolFacets};
use prpl_query::release_plan::compute_release_plan;
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::vector_embed::embed_function_struct;
use prpl_test_support::{TempWorkspace, minimal_workspace_manifest};

#[test]
fn packed_csr_needs_rebuild_and_effective_edges_boundaries() {
    let ws = TempWorkspace::new("csr_r4");
    let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();

    // Empty graph: base.max(1) = 1, delta = 0 -> ratio 0.0 < 0.5 -> false (kills max -> min div0).
    let empty_csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    assert!(!empty_csr.needs_rebuild(0.5));
    assert!(empty_csr.needs_rebuild(0.0));

    // 2 base edges: 1 delta edge -> ratio 0.5.
    store
        .record_edge(&[EDGE_IDX_DEP, "file:a.rs", "file:b.rs"], 1, 10)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "file:b.rs", "file:c.rs"], 1, 10)
        .unwrap();
    let mut csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    let na = csr.key_to_node_ord["file:a.rs"];
    let nb = csr.key_to_node_ord["file:b.rs"];

    let d1 = csr.apply_add_edge(
        "d1".to_owned(),
        edge_kind::IDX_DEP,
        1,
        1,
        &[(nb, 2), (na, 1)],
    );
    assert!(csr.needs_rebuild(0.5));
    assert!(!csr.needs_rebuild(0.51));

    // effective_edges_for_node merges sorted base + delta and excludes deleted edges.
    let d2 = csr.apply_add_edge("d2".to_owned(), edge_kind::IDX_DEP, 1, 1, &[(na, 0)]);
    let eff = csr.effective_edges_for_node(na);
    assert!(eff.windows(2).all(|w| w[0] <= w[1]));
    assert!(eff.iter().any(|&(e, _)| e == d1));
    assert!(eff.iter().any(|&(e, _)| e == d2));

    assert!(csr.apply_delete_edge(d1));
    let eff2 = csr.effective_edges_for_node(na);
    assert!(!eff2.iter().any(|&(e, _)| e == d1));
    assert!(eff2.iter().any(|&(e, _)| e == d2));
}

#[test]
fn red_green_comment_isolation_nested_fn_and_scc_memo_recording() {
    let base = "fn alpha() {\n    let x = 1\n}\n";
    let f_base = SymbolFacets::from_source(base);

    // Pure comments / blank lines / inline comments must leave Ir identical to base.
    for variant in [
        format!("\n\n{base}"),
        format!("// line comment\n{base}"),
        format!("# hash comment\n{base}"),
        format!("/* block comment */\n{base}"),
        "fn alpha() {\n    let x = 1 // trailing\n}\n".to_owned(),
    ] {
        let f_var = SymbolFacets::from_source(&variant);
        assert_eq!(
            f_var.get(FacetKind::Ir),
            f_base.get(FacetKind::Ir),
            "variant:\n{variant}"
        );
        assert_ne!(f_var.get(FacetKind::Debug), f_base.get(FacetKind::Debug));
    }

    // Suffix-only comment tokens are NOT comments and must change Ir (kills starts_with -> ends_with).
    for non_comment in [
        "fn alpha() {\n    let x = 1\n    let y = a//\n}\n",
        "fn alpha() {\n    let x = 1\n    let y = a#\n}\n",
        "fn alpha() {\n    let x = 1\n    let y = a/*\n}\n",
    ] {
        let f_nc = SymbolFacets::from_source(non_comment);
        assert_ne!(f_nc.get(FacetKind::Ir), f_base.get(FacetKind::Ir));
    }

    // Second `fn ` line inside body goes to Ir (not Abi), killing `sig_lines.is_empty()` -> `true`.
    let nested_fn = "fn alpha() {\n    fn inner() {}\n}\n";
    let f_nested = SymbolFacets::from_source(nested_fn);
    assert_eq!(f_nested.get(FacetKind::Abi), f_base.get(FacetKind::Abi));
    assert_ne!(f_nested.get(FacetKind::Ir), f_base.get(FacetKind::Ir));

    // Plain code has no effect/security/resource tokens -> matches empty for those 3 facets.
    let empty = SymbolFacets::from_source("");
    assert_eq!(
        f_base.get(FacetKind::Effects),
        empty.get(FacetKind::Effects)
    );
    assert_eq!(
        f_base.get(FacetKind::Security),
        empty.get(FacetKind::Security)
    );
    assert_eq!(
        f_base.get(FacetKind::Resource),
        empty.get(FacetKind::Resource)
    );

    // eval_cyclic_scc records its fixpoint evaluation in QueryDb graph.
    let mut db = QueryDb::new("comp1");
    let before = db.graph().edge_count();
    let _ = db.eval_cyclic_scc("scc_1", vec![1], 2, |cur, _| cur.to_vec());
    let after_conv = db.graph().edge_count();
    assert!(after_conv > before);

    let _ = db.eval_cyclic_scc("scc_2", vec![1], 2, |cur, _| vec![cur[0] + 1]);
    let after_nc = db.graph().edge_count();
    assert!(after_nc > after_conv);
}

#[test]
fn release_plan_whitespace_version_and_dirty_package_with_existing_dist() {
    let ws = TempWorkspace::new("rp_r4");
    let root = ws.path();
    std::fs::create_dir_all(root.join("crates")).unwrap();
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&[])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    std::fs::write(root.join("VERSION"), "   \n").unwrap();
    std::fs::create_dir_all(root.join("dist/v0.0.0")).unwrap();
    std::fs::write(root.join("dist/v0.0.0/SHA256SUMS.txt"), "abc").unwrap();

    let mut store = SqliteHyperGraph::open(&root.join("g.sqlite")).unwrap();
    let plan = compute_release_plan(&mut store, root, "HEAD", "comp1").unwrap();
    // Whitespace-only VERSION falls back to 0.0.0.
    assert_eq!(plan.version, "0.0.0");
    // Even though SHA256SUMS.txt exists, `package` is dirty -> requires_package_rebuild == true.
    assert!(plan.requires_package_rebuild);
    assert_eq!(plan.gate_plans.len(), 14);
    assert!(
        plan.gate_plans
            .iter()
            .all(|g| g.status == "dirty" && g.closure_digest.is_empty())
    );
}

#[test]
fn sqlite_query_affected_handles_prefixed_and_unprefixed_file_keys() {
    let ws = TempWorkspace::new("aff_r4");
    let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_FILE,
                "file:crates/a/src/lib.rs",
                "lang:rust",
                "crate:a",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_FILE,
                "file:crates/b/src/lib.rs",
                "lang:rust",
                "crate:b",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:b", "crate:a"], 1, 0)
        .unwrap();

    let a1 = store
        .query_affected(&["crates/a/src/lib.rs".to_owned()])
        .unwrap();
    assert!(a1.iter().any(|x| x == "crate:b"), "a1={a1:?}");

    let a2 = store
        .query_affected(&["file:crates/a/src/lib.rs".to_owned()])
        .unwrap();
    assert!(a2.iter().any(|x| x == "crate:b"), "a2={a2:?}");
}

#[test]
fn vector_embed_distinguishes_transposed_idents_whitespace_and_quotes() {
    // Alpha-normalized local identifiers map to the same structural vector & hash.
    let (v_ab, h_ab) = embed_function_struct("fn f() { let ab = 1; }", 1, 1, 1);
    let (v_ba, h_ba) = embed_function_struct("fn f() { let ba = 1; }", 1, 1, 1);
    assert_eq!(v_ab, v_ba);
    assert_eq!(h_ab, h_ba);

    // Distinct token orderings / keywords must produce different structural vectors.
    let (v_k1, _) = embed_function_struct("fn f() { if a { return 1; } else { break; } }", 2, 1, 1);
    let (v_k2, _) = embed_function_struct("fn f() { else { break; } if a { return 1; } }", 2, 1, 1);
    assert_ne!(v_k1, v_k2);

    let (v_sep, _) = embed_function_struct("fn f() { let a = b + c; }", 1, 1, 1);
    let (v_join, _) = embed_function_struct("fn f() { let a = bc; }", 1, 1, 1);
    assert_ne!(v_sep, v_join);

    // Escaped quote inside string and unterminated string at EOF must not panic or mis-tokenize.
    let (v_esc, h_esc) = embed_function_struct("fn f() { let s = \"a\\\"b\"; return 1; }", 1, 1, 1);
    let (v_eof, h_eof) = embed_function_struct("fn f() { let s = \"unterminated", 1, 1, 1);
    assert_ne!(h_esc, h_eof);
    assert_ne!(v_esc, v_eof);
}
