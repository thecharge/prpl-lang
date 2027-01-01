use super::*;

const FIXTURE_VALID: &str = include_str!("../../../../assets/prpl/mut_group_c/valid_fn.prpl");

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn graph_cache_flags_normalize_and_input_collection() {
    assert!(!is_cache_enabled(&[]));
    assert!(is_cache_enabled(&svec(&["--cached"])));
    assert!(!is_cache_enabled(&svec(&["--cached", "--no-cache"])));
    assert!(!is_cache_enabled(&svec(&["--cached", "--update"])));

    let sorted = collect_extra_flags(&svec(&["--coverage", "--ci", "--tier", "smoke"]));
    assert_eq!(sorted, svec(&["--ci", "--coverage", "--tier=smoke"]));

    let dir = tempfile::tempdir().expect("tempdir");
    assert_eq!(normalize_rel_path(dir.path(), dir.path()), ".");
    let prpl_path = dir.path().join("demo.prpl");
    let txt_path = dir.path().join("notes.txt");
    std::fs::write(&prpl_path, FIXTURE_VALID).expect("write prpl");
    std::fs::write(&txt_path, "ignore me").expect("write txt");
    assert_eq!(normalize_rel_path(dir.path(), &prpl_path), "demo.prpl");

    // Directory collection includes .prpl and excludes .txt.
    let files = collect_input_files(dir.path(), dir.path()).expect("collect dir");
    assert!(files.contains(&prpl_path));
    assert!(!files.contains(&txt_path));

    // Unreadable base_dir when path.is_dir() fails closed with None.
    assert!(collect_input_files(dir.path(), &dir.path().join("nope")).is_none());
}

#[test]
fn graph_cache_closure_digest_sensitivity_and_roundtrip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let f1 = dir.path().join("a.prpl");
    let f2 = dir.path().join("b.prpl");
    std::fs::write(&f1, FIXTURE_VALID).expect("write a");
    std::fs::write(&f2, FIXTURE_VALID).expect("write b");

    let mut set1 = BTreeSet::new();
    set1.insert(f1.clone());
    let d_base = compute_closure_digest(dir.path(), &set1, "c11:both:L2", &[], "comp-1")
        .expect("base digest");
    let d_comp = compute_closure_digest(dir.path(), &set1, "c11:both:L2", &[], "comp-2")
        .expect("comp digest");
    let d_prof = compute_closure_digest(dir.path(), &set1, "vm:both:L2", &[], "comp-1")
        .expect("prof digest");
    let d_flag =
        compute_closure_digest(dir.path(), &set1, "c11:both:L2", &svec(&["--ci"]), "comp-1")
            .expect("flag digest");
    assert_ne!(d_base, d_comp);
    assert_ne!(d_base, d_prof);
    assert_ne!(d_base, d_flag);

    let mut set_b = BTreeSet::new();
    set_b.insert(f2);
    let d_name = compute_closure_digest(dir.path(), &set_b, "c11:both:L2", &[], "comp-1")
        .expect("name digest");
    assert_ne!(d_base, d_name);

    let mut set_missing = BTreeSet::new();
    set_missing.insert(dir.path().join("missing.prpl"));
    assert!(
        compute_closure_digest(dir.path(), &set_missing, "c11:both:L2", &[], "comp-1").is_none()
    );

    // Prepare + miss + record_pass + hit roundtrip.
    assert!(
        TestCacheContext::prepare(&dir.path().join("missing.prpl"), &svec(&["--cached"])).is_none()
    );
    let ctx = TestCacheContext::prepare(&f1, &svec(&["--cached", "--json"])).expect("prepare");
    assert!(ctx.try_hit().is_none());
    ctx.record_pass(0, 100);
    assert_eq!(ctx.try_hit(), Some(0));
}
