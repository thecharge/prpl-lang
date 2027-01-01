use super::*;

fn lower_fixture(src: &str, file: &str) -> PirModule {
    let parsed = prpl_syntax::parse(src, file);
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, file);
    prpl_pir::lower_program(&parsed.program, &checked)
}

#[test]
fn persistent_facets_cache_hits_cutoff_for_untouched_functions_on_single_fn_edit() {
    let v1 = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/incremental_facets_v1.prpl"
    ));
    let v2 = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/incremental_facets_v2_body_edit.prpl"
    ));
    let v3 = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/incremental_facets_v3_abi_edit.prpl"
    ));

    let dir = tempfile::tempdir().expect("tempdir");
    let cache_path = dir.path().join(".prpl-cache").join("fn_facets.json");
    let file = "incremental_facets.prpl";

    // Build 1 (cold): all 3 functions invalidated and persisted to fn_facets.json.
    let pir1 = lower_fixture(v1, file);
    let (_, rep1) =
        optimize_pir_incremental(file, pir1, 3, "c11", "host", Some(&cache_path)).expect("build 1");
    assert_eq!(rep1.total_fns, 3);
    assert_eq!(rep1.cutoff_hits, 0);
    assert_eq!(rep1.invalidated_fns.len(), 3);
    assert!(cache_path.is_file(), "fn_facets.json must be persisted");

    // Build 2 (no edit): all 3 functions hit early cutoff.
    let pir2 = lower_fixture(v1, file);
    let (_, rep2) =
        optimize_pir_incremental(file, pir2, 3, "c11", "host", Some(&cache_path)).expect("build 2");
    assert_eq!(rep2.cutoff_hits, 3);
    assert!(rep2.invalidated_fns.is_empty());

    // Build 3 (1-function body edit in helper_a, same signature):
    // helper_a is invalidated; helper_b and caller_a hit early cutoff.
    let pir3 = lower_fixture(v2, file);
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
    let pir4 = lower_fixture(v3, file);
    let (opt4, rep4) =
        optimize_pir_incremental(file, pir4, 3, "c11", "host", Some(&cache_path)).expect("build 4");
    assert_eq!(rep4.unchanged_fns, vec!["helper_b".to_owned()]);
    assert_eq!(
        rep4.invalidated_fns,
        vec!["caller_a".to_owned(), "helper_a".to_owned()]
    );
    assert!(prpl_pir::pir_verify(&opt4).is_ok());
}
