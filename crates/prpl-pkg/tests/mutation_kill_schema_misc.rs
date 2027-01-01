//! Targeted mutation-killing tests for `manifest_schema`, `fetch`, `resolver`, `permissions`,
//! and `graph_check` in `prpl-pkg`.

use prpl_constants::{LOCK_FILE, MANIFEST_FILE};
use prpl_pkg::check_package_graph;
use prpl_pkg::fetch::{FetchOptions, fetch_dependency_with_options};
use prpl_pkg::manifest::{DepSpec, DetailedDep, FreezeRule, Manifest, PackageMeta};
use prpl_pkg::manifest_schema::validate_raw_manifest;
use prpl_pkg::resolver::{enforce_manifest_freezes, find_matching_freeze};
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use semver::Version;
use std::collections::BTreeMap;
use toml::Value as Tv;

const FIXTURE_VALID: &str = include_str!("../../../assets/prpl/mut_group_c/valid_fn.prpl");
const FIXTURE_CHILD_NET: &str = include_str!("../../../assets/prpl/mut_group_c/child_net.prpl");
const FIXTURE_USE_DEP_LIB: &str = include_str!("../../../assets/prpl/mut_group_c/use_dep_lib.prpl");

fn tbl(entries: &[(&str, Tv)]) -> Tv {
    let mut map = toml::map::Map::new();
    for (k, v) in entries {
        map.insert((*k).to_owned(), v.clone());
    }
    Tv::Table(map)
}

fn to_toml_doc(entries: &[(&str, Tv)]) -> String {
    let val = tbl(entries);
    toml::to_string(&val).expect("serialize toml table")
}

#[test]
fn manifest_schema_rejects_unknown_keys_part_a() {
    let cases: Vec<(&str, String)> = vec![
        (
            "package.provenance",
            to_toml_doc(&[(
                "package",
                tbl(&[
                    ("name", Tv::String("demo".into())),
                    ("version", Tv::String("1.0.0".into())),
                    ("provenance", tbl(&[("bogus_key", Tv::Boolean(true))])),
                ]),
            )]),
        ),
        (
            "freeze",
            to_toml_doc(&[(
                "freeze",
                Tv::Array(vec![tbl(&[
                    ("package", Tv::String("a".into())),
                    ("version", Tv::String("1.0.0".into())),
                    ("bogus_key", Tv::String("x".into())),
                ])]),
            )]),
        ),
        (
            "dependencies.foo",
            to_toml_doc(&[(
                "dependencies",
                tbl(&[("foo", tbl(&[("bogus_key", Tv::String("x".into()))]))]),
            )]),
        ),
        (
            "auth.myreg",
            to_toml_doc(&[(
                "auth",
                tbl(&[("myreg", tbl(&[("bogus_key", Tv::String("x".into()))]))]),
            )]),
        ),
        (
            "registries.myreg",
            to_toml_doc(&[(
                "registries",
                tbl(&[(
                    "myreg",
                    tbl(&[
                        ("url", Tv::String("https://r.example".into())),
                        ("bogus_key", Tv::String("x".into())),
                    ]),
                )]),
            )]),
        ),
    ];
    for (label, doc) in cases {
        assert!(
            validate_raw_manifest(&doc, MANIFEST_FILE).is_err(),
            "expected schema error for {label}"
        );
    }
}

#[test]
fn manifest_schema_rejects_unknown_keys_part_b() {
    let cases: Vec<(&str, String)> = vec![
        (
            "quality",
            to_toml_doc(&[("quality", tbl(&[("bogus_key", Tv::Integer(1))]))]),
        ),
        (
            "quality.architecture",
            to_toml_doc(&[(
                "quality",
                tbl(&[("architecture", tbl(&[("bogus_key", Tv::Boolean(true))]))]),
            )]),
        ),
        (
            "quality.architecture.rules",
            to_toml_doc(&[(
                "quality",
                tbl(&[(
                    "architecture",
                    tbl(&[(
                        "rules",
                        Tv::Array(vec![tbl(&[("bogus_key", Tv::String("x".into()))])]),
                    )]),
                )]),
            )]),
        ),
        (
            "build",
            to_toml_doc(&[("build", tbl(&[("bogus_key", Tv::String("x".into()))]))]),
        ),
        (
            "security.crypto_profile",
            to_toml_doc(&[(
                "security",
                tbl(&[("crypto_profile", Tv::String("weak-custom".into()))]),
            )]),
        ),
    ];
    for (label, doc) in cases {
        assert!(
            validate_raw_manifest(&doc, MANIFEST_FILE).is_err(),
            "expected schema error for {label}"
        );
    }

    let valid = to_toml_doc(&[
        (
            "registries",
            tbl(&[(
                "myreg",
                tbl(&[("url", Tv::String("https://r.example".into()))]),
            )]),
        ),
        (
            "quality",
            tbl(&[(
                "architecture",
                tbl(&[(
                    "rules",
                    Tv::Array(vec![tbl(&[("from", Tv::String("a".into()))])]),
                )]),
            )]),
        ),
        (
            "security",
            tbl(&[("crypto_profile", Tv::String("pqc-hybrid".into()))]),
        ),
    ]);
    validate_raw_manifest(&valid, MANIFEST_FILE).expect("valid manifest");
}

#[test]
fn fetch_validate_safe_dep_name_rejections() {
    let ws = TempWorkspace::new("pkg-fetch-name-mut");
    let cache = ws.path().join("cache");
    std::fs::create_dir_all(&cache).expect("mkdir cache");
    let mut regs = BTreeMap::new();
    regs.insert("default".to_owned(), "https://reg.example".to_owned());
    let spec = DetailedDep {
        version: Some("1.0.0".into()),
        ..DetailedDep::default()
    };
    let opts = FetchOptions {
        offline: true,
        ..FetchOptions::default()
    };

    for bad in [
        "",
        "-leading-dash",
        "bad..dots",
        "bad space",
        "unscoped/pkg",
        "@-bad/pkg",
        "@org/-bad",
        "@org/a..b",
        "@org/bad space",
        "@/pkg",
        "@org/",
    ] {
        let err = fetch_dependency_with_options(bad, &spec, ws.path(), &regs, &cache, &opts)
            .expect_err("invalid dep name must fail");
        assert_eq!(err.code, prpl_diag::code::E033, "bad name: {bad}");
    }
}

#[test]
fn resolver_enforce_manifest_freezes_transitive_path_deps() {
    let ws = TempWorkspace::new("pkg-freeze-mut");
    let dep_a = ws.path().join("dep_a");
    let dep_b = ws.path().join("dep_b");
    std::fs::create_dir_all(&dep_a).expect("mkdir dep_a");
    std::fs::create_dir_all(&dep_b).expect("mkdir dep_b");

    let m_b = ManifestBuilder::new("dep_b", "2.0.0").build_toml();
    std::fs::write(dep_b.join(MANIFEST_FILE), m_b).expect("write dep_b");

    let m_a = to_toml_doc(&[
        (
            "package",
            tbl(&[
                ("name", Tv::String("dep_a".into())),
                ("version", Tv::String("1.0.0".into())),
            ]),
        ),
        (
            "dependencies",
            tbl(&[("dep_b", tbl(&[("path", Tv::String("../dep_b".into()))]))]),
        ),
    ]);
    std::fs::write(dep_a.join(MANIFEST_FILE), m_a).expect("write dep_a");

    let mut root_deps = BTreeMap::new();
    root_deps.insert(
        "dep_a".to_owned(),
        DepSpec::Detailed(Box::new(DetailedDep {
            path: Some("dep_a".into()),
            ..DetailedDep::default()
        })),
    );
    let manifest = Manifest {
        package: Some(PackageMeta {
            name: "root".into(),
            version: "0.1.0".into(),
            ..PackageMeta::default()
        }),
        dependencies: root_deps,
        freeze: vec![FreezeRule {
            package: "dep_b".into(),
            version: "1.5.0".into(),
            reason: "pinned for audit".into(),
            issue: None,
        }],
        ..Manifest::default()
    };

    let diags = enforce_manifest_freezes(ws.path(), &manifest, &[], MANIFEST_FILE);
    assert!(
        diags.iter().any(|d| d.code == prpl_diag::code::E053),
        "expected E053 for transitive frozen dep, got {diags:?}"
    );

    let mut collect_diags = Vec::new();
    let freezes =
        prpl_pkg::resolver::collect_freezes(&manifest, &[], MANIFEST_FILE, &mut collect_diags);
    assert!(collect_diags.is_empty());
    let matched = find_matching_freeze(&freezes, "dep_b", &Version::new(2, 0, 0));
    assert!(matched.is_some());
}

#[test]
fn permissions_parent_restricted_capability_reports_blocker() {
    let ws = TempWorkspace::new("pkg-perm-blocker-mut");
    let child_dir = ws.path().join("child_pkg");
    std::fs::create_dir_all(&child_dir).expect("mkdir child");

    let child_manifest = to_toml_doc(&[
        (
            "package",
            tbl(&[
                ("name", Tv::String("child_pkg".into())),
                ("version", Tv::String("0.1.0".into())),
            ]),
        ),
        ("capabilities", tbl(&[("net", Tv::Boolean(true))])),
    ]);
    std::fs::write(child_dir.join(MANIFEST_FILE), child_manifest).expect("write child pkg.toml");
    std::fs::write(child_dir.join("main.prpl"), FIXTURE_CHILD_NET).expect("write child main.prpl");

    let parent_manifest = to_toml_doc(&[
        (
            "package",
            tbl(&[
                ("name", Tv::String("parent_app".into())),
                ("version", Tv::String("0.1.0".into())),
            ]),
        ),
        ("capabilities", tbl(&[("net", Tv::Boolean(true))])),
        (
            "dependencies",
            tbl(&[(
                "child_pkg",
                tbl(&[
                    ("path", Tv::String("child_pkg".into())),
                    ("capabilities", tbl(&[("net", Tv::Boolean(false))])),
                ]),
            )]),
        ),
    ]);
    ws.write_file(MANIFEST_FILE, &parent_manifest);
    let main_path = ws.write_file("main.prpl", FIXTURE_VALID);
    let parsed = prpl_syntax::parse(FIXTURE_VALID, "main.prpl");
    assert!(parsed.diags.is_empty());

    let diags = check_package_graph(&main_path, &parsed.program);
    assert!(
        diags
            .iter()
            .any(|d| d.format_plain().contains("parent_app")),
        "expected blocker name `parent_app` in diagnostic, got {diags:?}"
    );
}

#[test]
fn graph_check_license_deny_triggers() {
    let ws = TempWorkspace::new("pkg-graph-chk-mut");
    let dep_dir = ws.path().join("deps").join("dep_lib");
    std::fs::create_dir_all(&dep_dir).expect("mkdir dep_lib");

    let dep_toml = to_toml_doc(&[(
        "package",
        tbl(&[
            ("name", Tv::String("dep_lib".into())),
            ("version", Tv::String("1.0.0".into())),
            ("license", Tv::String("Apache-2.0".into())),
        ]),
    )]);
    std::fs::write(dep_dir.join(MANIFEST_FILE), dep_toml).expect("write dep pkg.toml");
    std::fs::write(dep_dir.join("main.prpl"), FIXTURE_VALID).expect("write dep main.prpl");

    let root_toml = to_toml_doc(&[
        (
            "package",
            tbl(&[
                ("name", Tv::String("app".into())),
                ("version", Tv::String("0.1.0".into())),
            ]),
        ),
        (
            "licenses",
            tbl(&[("allow", Tv::Array(vec![Tv::String("MIT".into())]))]),
        ),
        (
            "dependencies",
            tbl(&[(
                "dep_lib",
                tbl(&[("path", Tv::String("deps/dep_lib".into()))]),
            )]),
        ),
    ]);
    ws.write_file(MANIFEST_FILE, &root_toml);
    let main_path = ws.write_file("main.prpl", FIXTURE_USE_DEP_LIB);
    let parsed = prpl_syntax::parse(FIXTURE_USE_DEP_LIB, "main.prpl");
    assert!(parsed.diags.is_empty());

    let diags = check_package_graph(&main_path, &parsed.program);
    assert!(
        diags.iter().any(|d| d.code == prpl_diag::code::E052),
        "expected denied license E052, got {diags:?}"
    );
}

#[test]
fn graph_check_lockfile_and_freeze_and_license_exceptions() {
    let ws = TempWorkspace::new("pkg-lock-frz-mut");
    let root_toml = to_toml_doc(&[
        (
            "package",
            tbl(&[
                ("name", Tv::String("app".into())),
                ("version", Tv::String("0.1.0".into())),
            ]),
        ),
        (
            "freeze",
            Tv::Array(vec![tbl(&[
                ("package", Tv::String("dep_x".into())),
                ("version", Tv::String("1.0.0".into())),
                ("reason", Tv::String("Security freeze for audit.".into())),
            ])]),
        ),
    ]);
    ws.write_file(MANIFEST_FILE, &root_toml);
    let main_path = ws.write_file("main.prpl", FIXTURE_VALID);
    let lock_toml = to_toml_doc(&[
        ("lockfile_version", Tv::Integer(1)),
        ("prpl_toolchain", Tv::String("1.0.0".into())),
        ("root", Tv::Array(vec![])),
        (
            "package",
            Tv::Array(vec![tbl(&[
                ("identity", Tv::String("dep_x@1".into())),
                ("version", Tv::String("1.2.0".into())),
                (
                    "source",
                    tbl(&[
                        ("kind", Tv::String("path".into())),
                        ("path", Tv::String("dep_x".into())),
                    ]),
                ),
                ("tree_sha256", Tv::String("0".repeat(64))),
                ("artifact_sha256", Tv::String("0".repeat(64))),
                ("capabilities", tbl(&[])),
                ("memory_contract", tbl(&[])),
            ])]),
        ),
    ]);
    ws.write_file(LOCK_FILE, &lock_toml);
    prpl_pkg::Lockfile::from_toml(&lock_toml, LOCK_FILE).expect("valid lockfile");

    let lock_diags =
        prpl_pkg::graph_check::check_lockfile_with_cache(ws.path(), MANIFEST_FILE, None);
    assert!(!lock_diags.is_empty(), "expected lockfile mismatch diags");

    let parsed = prpl_syntax::parse(FIXTURE_VALID, "main.prpl");
    let graph_diags = check_package_graph(&main_path, &parsed.program);
    assert!(
        graph_diags.iter().any(|d| d.code == prpl_diag::code::E053),
        "expected lockfile freeze E053, got {graph_diags:?}"
    );
}

#[test]
fn licenses_matched_and_unmatched_exceptions() {
    let policy = prpl_pkg::LicensePolicy {
        allow: vec!["MIT".into()],
        deny: vec![],
        allow_unlicensed: false,
        exceptions: vec![prpl_pkg::LicenseException {
            package: "legacy@1".into(),
            license: "MPL-2.0".into(),
            reason: "Approved legacy component with legal review.".into(),
        }],
    };
    let subj = prpl_pkg::LicenseSubject {
        identity: "legacy@1".into(),
        version: "1.0.0".into(),
        owner: None,
        license: Some("MPL-2.0".into()),
        authors: vec![],
        chain: vec!["app".into(), "legacy@1".into()],
        freeze_reason: None,
    };
    let (applied, ldiags) = prpl_pkg::evaluate_license_policy(&policy, &[subj], MANIFEST_FILE);
    assert_eq!(applied.len(), 1);
    assert!(
        ldiags.is_empty(),
        "matched exception should have 0 diags: {ldiags:?}"
    );

    // Unmatched exception must emit a diagnostic.
    let (_, unmatched_diags) = prpl_pkg::evaluate_license_policy(&policy, &[], MANIFEST_FILE);
    assert!(
        !unmatched_diags.is_empty(),
        "expected unmatched exception diag"
    );
}
