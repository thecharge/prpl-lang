use super::*;

const FIXTURE_V1: &str =
    include_str!("../../../../assets/prpl/crates/prpl-cli/incremental_facets_v1.prpl");
const FIXTURE_V2: &str =
    include_str!("../../../../assets/prpl/crates/prpl-cli/incremental_facets_v2_body_edit.prpl");
const FIXTURE_V3: &str =
    include_str!("../../../../assets/prpl/crates/prpl-cli/incremental_facets_v3_abi_edit.prpl");

fn lower_fixture(src: &str, file: &str) -> PirModule {
    let parsed = prpl_syntax::parse(src, file);
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, file);
    prpl_pir::lower_program(&parsed.program, &checked)
}

#[test]
fn persistent_facets_cache_hits_cutoff_for_untouched_functions_on_single_fn_edit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache_path = dir.path().join(".prpl-cache").join("fn_facets.json");
    let file = "incremental_facets.prpl";

    // Build 1 (cold): all 3 functions invalidated and persisted to fn_facets.json.
    let pir1 = lower_fixture(FIXTURE_V1, file);
    let (_, rep1) =
        optimize_pir_incremental(file, pir1, 3, "c11", "host", Some(&cache_path)).expect("build 1");
    assert_eq!(rep1.total_fns, 3);
    assert_eq!(rep1.cutoff_hits, 0);
    assert_eq!(rep1.invalidated_fns.len(), 3);
    assert!(cache_path.is_file(), "fn_facets.json must be persisted");

    // Build 2 (no edit): all 3 functions hit early cutoff.
    let pir2 = lower_fixture(FIXTURE_V1, file);
    let (_, rep2) =
        optimize_pir_incremental(file, pir2, 3, "c11", "host", Some(&cache_path)).expect("build 2");
    assert_eq!(rep2.cutoff_hits, 3);
    assert!(rep2.invalidated_fns.is_empty());

    // Build 3 (1-function body edit in helper_a, same signature):
    // helper_a is invalidated; helper_b and caller_a hit early cutoff.
    let pir3 = lower_fixture(FIXTURE_V2, file);
    let (opt3, rep3) =
        optimize_pir_incremental(file, pir3, 3, "c11", "host", Some(&cache_path)).expect("build 3");
    assert_eq!(rep3.invalidated_fns, vec!["helper_a".to_owned()]);
    assert_eq!(
        rep3.unchanged_fns,
        vec!["caller_a".to_owned(), "helper_b".to_owned()]
    );
    assert_eq!(rep3.cutoff_hits, 2);
    assert!(prpl_pir::pir_verify(&opt3).is_ok());

    // Build 4 (ABI edit in helper_a + call update in caller_a):
    // helper_b remains untouched and still hits cutoff.
    let pir4 = lower_fixture(FIXTURE_V3, file);
    let (opt4, rep4) =
        optimize_pir_incremental(file, pir4, 3, "c11", "host", Some(&cache_path)).expect("build 4");
    assert_eq!(rep4.unchanged_fns, vec!["helper_b".to_owned()]);
    assert_eq!(
        rep4.invalidated_fns,
        vec!["caller_a".to_owned(), "helper_a".to_owned()]
    );
    assert!(prpl_pir::pir_verify(&opt4).is_ok());
}

fn make_facets(tag: &str) -> SymbolFacets {
    SymbolFacets {
        ir_digest: format!("ir-{tag}"),
        abi_digest: format!("abi-{tag}"),
        effects_digest: format!("eff-{tag}"),
        security_digest: format!("sec-{tag}"),
        resource_digest: format!("res-{tag}"),
        debug_digest: format!("dbg-{tag}"),
    }
}

#[test]
fn query_dag_callees_cache_serde_and_semantics_equal() {
    let pir = lower_fixture(FIXTURE_V1, "callees.prpl");
    let caller = pir
        .functions
        .iter()
        .find(|f| f.name == "caller_a")
        .expect("caller_a");
    let callees = collect_stmt_callees(&caller.body);
    assert!(
        callees.contains(&"helper_a".to_owned()),
        "callees: {callees:?}"
    );

    let def_path = default_facets_cache_path();
    assert!(!def_path.as_os_str().is_empty());

    let f1 = make_facets("1");
    assert!(!opt_cache_key("sha", 2, &f1).is_empty());
    let entry = CachedFnEntry {
        facets: f1.clone(),
        callees: vec!["foo".into()],
        opt_level: 2,
        backend: "c11".into(),
        target_flags: "host".into(),
    };
    let val = entry_to_json(&entry).expect("to json");
    assert_eq!(parse_cached_entry(&val), Some(entry.clone()));
    assert!(parse_cached_entry(&serde_json::json!(42)).is_none());
    assert!(parse_cached_entry(&serde_json::json!({"facets": {}})).is_none());

    for drop_key in ["facets", "callees", "opt_level", "backend", "target_flags"] {
        let mut obj = val.as_object().expect("obj").clone();
        obj.remove(drop_key);
        assert!(parse_cached_entry(&Value::Object(obj)).is_none());
    }
    let mut bad_opt = val.as_object().expect("obj").clone();
    bad_opt.insert("opt_level".into(), serde_json::json!(999));
    assert!(parse_cached_entry(&Value::Object(bad_opt)).is_none());
}

#[test]
fn query_dag_semantics_equal_checks_all_five_semantic_digests() {
    let f1 = make_facets("1");
    let mut same_sem = f1.clone();
    same_sem.debug_digest = "different-dbg".into();
    assert!(semantics_equal(&f1, &same_sem));
    let mut diff = f1.clone();
    diff.ir_digest = "x".into();
    assert!(!semantics_equal(&f1, &diff));
    let mut diff = f1.clone();
    diff.abi_digest = "x".into();
    assert!(!semantics_equal(&f1, &diff));
    let mut diff = f1.clone();
    diff.effects_digest = "x".into();
    assert!(!semantics_equal(&f1, &diff));
    let mut diff = f1.clone();
    diff.security_digest = "x".into();
    assert!(!semantics_equal(&f1, &diff));
    let mut diff = f1.clone();
    diff.resource_digest = "x".into();
    assert!(!semantics_equal(&f1, &diff));
}

#[test]
fn query_dag_load_save_classify_and_pipeline() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("sub").join("fn_facets.json");
    let mut cache = empty_cache("sha-good");
    let f1 = make_facets("a");
    cache.entries.insert(
        "f.prpl::alpha".into(),
        CachedFnEntry {
            facets: f1.clone(),
            callees: vec![],
            opt_level: 2,
            backend: "c11".into(),
            target_flags: "host".into(),
        },
    );
    save_facets_cache(&path, &cache);
    assert_eq!(load_facets_cache(&path, "sha-good").entries.len(), 1);
    assert!(load_facets_cache(&path, "sha-other").entries.is_empty());

    // Wrong version in cache file resets to empty.
    let bad_ver = serde_json::json!({
        "version": 999,
        "compiler_sha256": "sha-good",
        "entries": {}
    });
    fs::write(
        &path,
        serde_json::to_vec(&bad_ver).expect("serialize bad ver"),
    )
    .expect("write bad ver");
    assert!(load_facets_cache(&path, "sha-good").entries.is_empty());

    // classify_dirty_functions: opt_level, backend, target_flags, ir-only, abi, effects.
    let mut cur = BTreeMap::new();
    cur.insert("alpha".into(), (f1.clone(), vec![]));
    assert!(
        classify_dirty_functions("f.prpl", &cur, &cache, 2, "c11", "host")
            .0
            .is_empty()
    );
    assert!(
        classify_dirty_functions("f.prpl", &cur, &cache, 3, "c11", "host")
            .0
            .contains("alpha")
    );
    assert!(
        classify_dirty_functions("f.prpl", &cur, &cache, 2, "llvm", "host")
            .0
            .contains("alpha")
    );
    assert!(
        classify_dirty_functions("f.prpl", &cur, &cache, 2, "c11", "wasm")
            .0
            .contains("alpha")
    );

    let mut ir_only = f1.clone();
    ir_only.ir_digest = "ir-changed".into();
    cur.insert("alpha".into(), (ir_only, vec![]));
    let (d1, a1) = classify_dirty_functions("f.prpl", &cur, &cache, 2, "c11", "host");
    assert!(d1.contains("alpha") && !a1.contains("alpha"));

    let mut eff_only = f1.clone();
    eff_only.effects_digest = "eff-changed".into();
    cur.insert("alpha".into(), (eff_only, vec![]));
    let (d2, a2) = classify_dirty_functions("f.prpl", &cur, &cache, 2, "c11", "host");
    assert!(d2.contains("alpha") && a2.contains("alpha"));

    // opt_level 0 returns early; record_check_pipeline handles empty and non-empty programs.
    let pir0 = lower_fixture(FIXTURE_V1, "opt0.prpl");
    let (out0, _) = optimize_pir_incremental("opt0.prpl", pir0, 0, "c11", "host", Some(&path))
        .expect("opt0 ok");
    assert_eq!(out0.functions.len(), 3);

    let empty_prog = Program { items: vec![] };
    assert!(fn_decl_items(&empty_prog).is_empty());
    let empty_edges = record_check_pipeline("empty.prpl", &empty_prog);
    assert!(empty_edges > 0);

    let parsed = prpl_syntax::parse(FIXTURE_V1, "v1.prpl");
    let decls = fn_decl_items(&parsed.program);
    assert_eq!(decls.len(), 3);
    let full_edges = record_check_pipeline("v1.prpl", &parsed.program);
    assert!(full_edges > empty_edges);
}

#[test]
fn optimize_pir_incremental_compares_opt_levels_and_mixes_cached_and_dirty_fns() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = dir.path().join("inc_cache.json");

    let pir0 = lower_fixture(FIXTURE_V1, "mix.prpl");
    let (out0, _) =
        optimize_pir_incremental("mix.prpl", pir0.clone(), 0, "c11", "host", Some(&cache))
            .expect("opt0");
    assert_eq!(out0.functions.len(), pir0.functions.len());

    let pir3_first = lower_fixture(FIXTURE_V1, "mix.prpl");
    let (out3_first, rep1) =
        optimize_pir_incremental("mix.prpl", pir3_first, 3, "c11", "host", Some(&cache))
            .expect("opt3 first");
    assert_eq!(out3_first.functions.len(), 3);
    assert!(rep1.unchanged_fns.is_empty());

    let pir3_cached = lower_fixture(FIXTURE_V1, "mix.prpl");
    let (out3_cached, rep2) =
        optimize_pir_incremental("mix.prpl", pir3_cached, 3, "c11", "host", Some(&cache))
            .expect("opt3 cached");
    assert_eq!(out3_cached.functions.len(), 3);
    assert_eq!(rep2.unchanged_fns.len(), 3);

    let pir3_mixed = lower_fixture(FIXTURE_V2, "mix.prpl");
    let (out3_mixed, rep3) =
        optimize_pir_incremental("mix.prpl", pir3_mixed, 3, "c11", "host", Some(&cache))
            .expect("opt3 mixed");
    assert_eq!(out3_mixed.functions.len(), 3);
    assert!(!rep3.unchanged_fns.is_empty());
    assert!(!rep3.invalidated_fns.is_empty());
    let names: Vec<&str> = out3_mixed
        .functions
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, vec!["helper_a", "helper_b", "caller_a"]);
}
