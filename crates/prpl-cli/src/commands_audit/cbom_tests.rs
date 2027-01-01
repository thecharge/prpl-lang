use super::*;

const FIXTURE_CBOM: &str = include_str!("../../../../assets/prpl/mut_group_c/cbom_crypto.prpl");
const FIXTURE_PLAIN: &str = include_str!("../../../../assets/prpl/mut_group_c/valid_fn.prpl");

#[test]
fn parse_cbom_flag_handles_absent_stdout_flag_and_file() {
    assert!(parse_cbom_flag(&[]).is_none());
    assert!(matches!(
        parse_cbom_flag(&["--cbom".into()]),
        Some(CbomTarget::Stdout)
    ));
    assert!(matches!(
        parse_cbom_flag(&["--cbom".into(), "--json".into()]),
        Some(CbomTarget::Stdout)
    ));
    assert!(matches!(
        parse_cbom_flag(&["--cbom".into(), "out.json".into()]),
        Some(CbomTarget::File("out.json"))
    ));
    assert!(matches!(
        parse_cbom_flag(&["--cbom".into(), "out-".into()]),
        Some(CbomTarget::File("out-"))
    ));
}

#[test]
fn rule_matches_callee_and_hypergraph_callees() {
    let x25519 = CBOM_RULES
        .iter()
        .find(|r| r.bom_ref == "crypto/x25519")
        .expect("x25519 rule");
    assert!(!rule_matches_callee(x25519, "x25519_mlkem768_encap"));
    assert!(rule_matches_callee(x25519, "x25519_dh"));
    assert!(!rule_matches_callee(x25519, "ed25519_sign"));

    let sha256 = CBOM_RULES
        .iter()
        .find(|r| r.bom_ref == "crypto/sha-256")
        .expect("sha256 rule");
    assert!(!rule_matches_callee(sha256, "lms_sha256_192_sign"));
    assert!(rule_matches_callee(sha256, "sha256_digest"));
    assert!(!rule_matches_callee(sha256, "blake3_digest"));

    let mut graph = HyperGraph::new();
    let _ = prpl_query::index_prpl_source(&mut graph, "cbom_crypto.prpl", FIXTURE_CBOM);
    let callees = extract_hypergraph_callees(&graph);
    assert!(callees.contains("mlkem1024_keygen"), "callees: {callees:?}");
    assert!(callees.contains("serve_tls"), "callees: {callees:?}");
    assert!(callees.contains("tls_connect"), "callees: {callees:?}");
}

#[test]
fn collect_and_build_cbom_components_profiles_and_skipped_dirs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sub = dir.path().join("pkg");
    let skip_git = dir.path().join(".git");
    let skip_target = dir.path().join("target");
    fs::create_dir_all(&sub).expect("mkdir pkg");
    fs::create_dir_all(&skip_git).expect("mkdir .git");
    fs::create_dir_all(&skip_target).expect("mkdir target");

    let prpl_file = sub.join("crypto.prpl");
    fs::write(&prpl_file, FIXTURE_CBOM).expect("write crypto.prpl");
    fs::write(dir.path().join("notes.txt"), FIXTURE_CBOM).expect("write notes.txt");
    fs::write(skip_git.join("ignored.prpl"), FIXTURE_CBOM).expect("write .git prpl");
    fs::write(skip_target.join("ignored.prpl"), FIXTURE_CBOM).expect("write target prpl");

    // Non-prpl single file yields empty components.
    assert!(build_cbom_components(&dir.path().join("notes.txt"), "pqc-hybrid").is_empty());

    // Plain prpl file without crypto yields empty components.
    let plain_file = dir.path().join("plain.prpl");
    fs::write(&plain_file, FIXTURE_PLAIN).expect("write plain.prpl");
    assert!(build_cbom_components(&plain_file, "pqc-hybrid").is_empty());

    // Directory scan finds pkg/crypto.prpl and skips .git / target.
    let cnsa = build_cbom_components(dir.path(), "pqc-cnsa2");
    let tls_cnsa = cnsa
        .iter()
        .find(|c| c["bom-ref"] == "protocol/tls")
        .expect("tls component");
    assert_eq!(tls_cnsa["name"], "TLS 1.3");
    assert_eq!(
        tls_cnsa["cryptoProperties"]["protocolProperties"]["cryptoRefArray"][0],
        "MLKEM1024:SecP384r1MLKEM1024"
    );
    assert_eq!(tls_cnsa["properties"][0]["value"], "cnsa2-approved");

    let hybrid = build_cbom_components(&prpl_file, "pqc-hybrid");
    let tls_hyb = hybrid
        .iter()
        .find(|c| c["bom-ref"] == "protocol/tls")
        .expect("tls hybrid");
    assert_eq!(tls_hyb["name"], "TLS 1.2+");
    assert_eq!(tls_hyb["properties"][0]["value"], "hybrid-transition");
}

#[test]
fn emit_cbom_document_exit_codes_and_file_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out_file = dir.path().join("cbom.json");
    let out_str = out_file.to_str().expect("utf8");

    assert_eq!(
        emit_cbom_document(
            dir.path(),
            "app",
            "1.0.0",
            "pqc-hybrid",
            CbomTarget::File(out_str),
            &[]
        ),
        0
    );
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&out_file).expect("read")).expect("json");
    assert_eq!(written["bomFormat"], "CycloneDX");
    assert_eq!(written["specVersion"], "1.6");

    let base_diag = prpl_diag::testing::no_sources("a.prpl");

    let mut warn_w = base_diag.clone();
    warn_w.severity = Severity::Warning;
    warn_w.code = prpl_diag::code::W001.to_owned();
    assert_eq!(
        emit_cbom_document(
            dir.path(),
            "app",
            "1.0.0",
            "pqc-hybrid",
            CbomTarget::File(out_str),
            &[warn_w]
        ),
        0
    );

    let mut err_w = base_diag.clone();
    err_w.severity = Severity::Error;
    err_w.code = prpl_diag::code::W001.to_owned();
    assert_eq!(
        emit_cbom_document(
            dir.path(),
            "app",
            "1.0.0",
            "pqc-hybrid",
            CbomTarget::File(out_str),
            &[err_w]
        ),
        1
    );

    let mut warn_e = base_diag;
    warn_e.severity = Severity::Warning;
    warn_e.code = prpl_diag::code::E001.to_owned();
    assert_eq!(
        emit_cbom_document(
            dir.path(),
            "app",
            "1.0.0",
            "pqc-hybrid",
            CbomTarget::File(out_str),
            &[warn_e]
        ),
        1
    );

    let bad_path = dir.path().join("no_such_dir").join("cbom.json");
    assert_eq!(
        emit_cbom_document(
            dir.path(),
            "app",
            "1.0.0",
            "pqc-hybrid",
            CbomTarget::File(bad_path.to_str().expect("utf8")),
            &[]
        ),
        3
    );
}
