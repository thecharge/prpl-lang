//! Unit and integration tests covering Tasks 3.1–3.4:
//! package loader, `pkg.toml` validation, `[licenses]`, `[memory]` contracts, and capabilities.

use prpl_pkg::{
    AppMemoryConfig, Author, Capabilities, LicenseException, LicensePolicy, LicenseSubject,
    MemoryContract, PointerBits, ValidationContext, check_capability_attenuation,
    check_import_cycles, check_memory_compatibility, evaluate_license_policy, load_manifest,
    load_package, merge_non_loosening_license_policy, parse_manifest, render_cyclonedx_sbom,
    render_third_party_licenses, validate_manifest,
};
use std::collections::BTreeMap;
use std::fs;
use tempfile::tempdir;

#[test]
fn package_loader_merges_files_partitions_tests_and_enforces_visibility() {
    let dir = tempdir().expect("tempdir");
    fs::write(
        dir.path().join("z_main.prpl"),
        "use \"std/text\"\nexport fn greet(x: int): int { return x }\nfn helper(): int { return 1 }\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("a_extra.prpl"),
        "export fn greet(x: text): text { return x }\nexport type User = { name: text }\nexport enum Role { Admin, Guest }\nexport let answer = 42\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("a_extra_test.prpl"),
        "fn test_only(): int { return 9 }\ntest \"smoke\" { assert(true, \"ok\") }\n",
    )
    .unwrap();

    // Production load excludes *_test.prpl.
    let (prod, diags) = load_package(dir.path(), "demo", false);
    assert!(diags.is_empty(), "diags: {diags:?}");
    assert_eq!(prod.files.len(), 2);
    assert_eq!(prod.test_files.len(), 1);
    assert_eq!(prod.files[0].file, "a_extra.prpl");
    assert_eq!(prod.files[1].file, "z_main.prpl");
    assert!(!prod.symbols.contains_key("test_only"));
    assert_eq!(prod.exports["greet"].len(), 2);

    // Export visibility checks (S-PKG-3, S-PKG-4).
    assert!(prod.resolve_export("greet", "app.prpl", 3).is_ok());
    let priv_err = prod.resolve_export("helper", "app.prpl", 4).unwrap_err();
    assert_eq!(priv_err.code, "E002");
    assert!(priv_err.message.contains("private"));
    let unk_err = prod.resolve_export("missing", "app.prpl", 5).unwrap_err();
    assert_eq!(unk_err.code, "E002");

    // Test load includes *_test.prpl.
    let (with_tests, tdiags) = load_package(dir.path(), "demo", true);
    assert!(tdiags.is_empty());
    assert!(with_tests.symbols.contains_key("test_only"));
}

#[test]
fn package_loader_detects_collisions_duplicates_and_import_cycles() {
    let dir = tempdir().expect("tempdir");
    fs::write(
        dir.path().join("a.prpl"),
        "use \"acme/math\"\nfn show(x: int): int { return x }\ntype T = int\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("b.prpl"),
        "use \"other/math\"\nfn show(y: int): int { return y }\ntype T = text\n",
    )
    .unwrap();
    let (_, diags) = load_package(dir.path(), "bad", false);
    assert!(
        diags
            .iter()
            .any(|d| d.code == "E014" && d.message.contains("collides"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == "E014" && d.message.contains("duplicate name"))
    );
    assert!(diags.iter().any(|d| d.code == "E054"));

    // Import cycle A -> B -> C -> A (E013).
    let mut graph = BTreeMap::new();
    graph.insert("a".to_owned(), vec!["b".to_owned()]);
    graph.insert("b".to_owned(), vec!["c".to_owned()]);
    graph.insert("c".to_owned(), vec!["a".to_owned()]);
    let cycle_diags = check_import_cycles(&graph, "pkg.toml");
    assert_eq!(cycle_diags.len(), 1);
    assert_eq!(cycle_diags[0].code, "E013");
    assert!(cycle_diags[0].message.contains("a -> b -> c -> a"));
}

#[test]
fn manifest_validator_accepts_rich_metadata_and_rejects_invalid_fields() {
    let dir = tempdir().expect("tempdir");
    fs::write(dir.path().join("LICENSE"), "MIT").unwrap();
    let valid_toml = r#"
[package]
name = "vault"
version = "1.2.0"
prpl = ">=1.0, <2.0"
level = 3
owner = "prpl-foundation"
description = "Authenticated encryption with zero-spill memory."
license = "MIT"
license_file = "LICENSE"
deprecated = "Use vault@2 instead."

[[package.authors]]
name = "Ada Lovelace"
email = "ada@example.org"
role = "creator"

[package.provenance]
signing = "sigstore"
require_clean_git = true

[release]
default_branch = "main"
release_branches = ["main", "release/*"]
prerelease_branches = ["next", "dev"]
channels = ["stable", "rc", "beta", "alpha"]
tag_format = "v{version}"
auto_version = "compiler"
changelog = "CHANGELOG.md"
sign_tags = true
"#;
    fs::write(dir.path().join("pkg.toml"), valid_toml).unwrap();
    let m = load_manifest(dir.path()).expect("valid manifest");
    let ctx = ValidationContext {
        pkg_dir: Some(dir.path()),
        publish_mode: true,
        git_branch: Some("release/1.x"),
        release_channel: Some("stable"),
        git_clean: Some(true),
    };
    let diags = validate_manifest(&m, "pkg.toml", &ctx);
    assert!(diags.iter().all(|d| d.code == "W001"), "diags: {diags:?}");

    // Unauthorized feature branch and dirty git tree fail with E050.
    let bad_ctx = ValidationContext {
        pkg_dir: Some(dir.path()),
        publish_mode: true,
        git_branch: Some("feat/wip"),
        release_channel: Some("stable"),
        git_clean: Some(false),
    };
    let bad_diags = validate_manifest(&m, "pkg.toml", &bad_ctx);
    assert!(bad_diags.iter().filter(|d| d.code == "E050").count() >= 2);

    // Invalid manifest fields produce E050.
    let broken = parse_manifest(
        r#"
[package]
name = "Bad Name!"
version = "not-semver"
prpl = "???bad"
level = 9
description = "This sentence deliberately contains way more than twenty words so that the plain English validation rule rejects it with error E050 immediately."
license = "NOT-A-VALID-SPDX-LICENSE"
license_file = "MISSING_LICENSE"

[[package.authors]]
name = ""
role = "wizard"

[package.provenance]
signing = "pgp-unknown"

[release]
tag_format = "no-placeholder"
auto_version = "magic"
"#,
        "pkg.toml",
    )
    .expect("syntactically valid toml");
    let errs = validate_manifest(
        &broken,
        "pkg.toml",
        &ValidationContext {
            pkg_dir: Some(dir.path()),
            publish_mode: true,
            git_branch: Some("main"),
            release_channel: Some("nightly"),
            git_clean: Some(true),
        },
    );
    assert!(errs.iter().filter(|d| d.code == "E050").count() >= 10);
}

fn make_subject(
    id: &str,
    ver: &str,
    owner: Option<&str>,
    lic: Option<&str>,
    chain: &[&str],
    freeze: Option<&str>,
) -> LicenseSubject {
    LicenseSubject {
        identity: id.to_owned(),
        version: ver.to_owned(),
        owner: owner.map(ToOwned::to_owned),
        license: lic.map(ToOwned::to_owned),
        authors: vec![Author {
            name: "Ada".to_owned(),
            ..Author::default()
        }],
        chain: chain.iter().map(|s| (*s).to_owned()).collect(),
        freeze_reason: freeze.map(ToOwned::to_owned),
    }
}

#[test]
fn license_policy_blocks_copyleft_unlicensed_and_exports_sbom_with_exceptions() {
    let ws = LicensePolicy {
        allow: vec!["MIT".to_owned(), "Apache-2.0".to_owned()],
        deny: vec!["GPL-3.0-only".to_owned()],
        allow_unlicensed: false,
        exceptions: vec![LicenseException {
            package: "legacy@1".to_owned(),
            license: "MPL-2.0".to_owned(),
            reason: "Isolated behind a dynamic process boundary.".to_owned(),
        }],
    };
    let member = LicensePolicy {
        allow: vec!["MIT".to_owned(), "GPL-3.0-only".to_owned()],
        deny: vec![],
        allow_unlicensed: true,
        exceptions: vec![],
    };
    let merged = merge_non_loosening_license_policy(&ws, &member);
    assert!(!merged.allow_unlicensed);
    assert_eq!(merged.allow, vec!["MIT".to_owned()]);
    assert!(merged.deny.contains(&"GPL-3.0-only".to_owned()));

    let subjects = vec![
        make_subject(
            "good@1",
            "1.0.0",
            Some("prpl-team"),
            Some("MIT"),
            &["app", "good@1"],
            None,
        ),
        make_subject(
            "legacy@1",
            "1.1.0",
            Some("legacy-org"),
            Some("MPL-2.0"),
            &["app", "legacy@1"],
            Some("Audited version pinned for release."),
        ),
        make_subject(
            "copyleft@1",
            "1.0.0",
            None,
            Some("GPL-3.0-only"),
            &["app", "mid@1", "copyleft@1"],
            None,
        ),
        make_subject("nolic@1", "1.0.0", None, None, &["app", "nolic@1"], None),
    ];

    let (applied, diags) = evaluate_license_policy(&merged, &subjects, "pkg.toml");
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].package, "legacy@1");
    assert_eq!(diags.iter().filter(|d| d.code == "E052").count(), 2);
    assert!(
        diags
            .iter()
            .any(|d| d.message.contains("app -> mid@1 -> copyleft@1"))
    );

    let txt = render_third_party_licenses(&subjects[..2], &applied);
    assert!(txt.contains("good@1 1.0.0 | license: MIT | owner: prpl-team"));
    assert!(txt.contains("exception-reason: Isolated behind a dynamic process boundary."));
    assert!(txt.contains("freeze-reason: Audited version pinned for release."));

    let sbom = render_cyclonedx_sbom("app", "1.0.0", &subjects[..2], &applied);
    assert!(sbom.contains("\"bomFormat\": \"CycloneDX\""));
    assert!(sbom.contains("prpl:license_exception"));
    assert!(sbom.contains("prpl:freeze_reason"));
}

#[test]
fn memory_contracts_and_capability_attenuation_emit_e049_w002_and_e015() {
    let embedded_pkg = MemoryContract {
        preferred: Some("fixed_slab".to_owned()),
        supported: vec!["fixed_slab".to_owned()],
        zero_storage_safe: false,
        spill_policy: "forbid".to_owned(),
        pointer_bits: PointerBits::Bits(64),
        isolation: "isolated_arena".to_owned(),
    };
    let app = AppMemoryConfig {
        backend: "tree".to_owned(),
        spill: "none".to_owned(),
        pointer_bits: 32,
        package_overrides: BTreeMap::new(),
        mem_limit_wrapped: vec![],
    };
    let diags = check_memory_compatibility("sensor", &embedded_pkg, &app, "cluster.toml");
    // Backend unsupported, not zero_storage_safe, and 64-bit pointer mismatch -> 3 E049 errors.
    assert_eq!(diags.iter().filter(|d| d.code == "E049").count(), 3);

    // Preferred backend overridden -> W002.
    let flex_pkg = MemoryContract {
        preferred: Some("slab".to_owned()),
        supported: vec!["tree".to_owned(), "slab".to_owned()],
        zero_storage_safe: true,
        spill_policy: "allow".to_owned(),
        pointer_bits: PointerBits::Mode("any".to_owned()),
        isolation: "shared_owner_table".to_owned(),
    };
    let w_diags = check_memory_compatibility("flex", &flex_pkg, &app, "cluster.toml");
    assert_eq!(w_diags.len(), 1);
    assert_eq!(w_diags[0].code, "W002");

    // Capability attenuation (E015).
    let req = Capabilities {
        fs: "write".to_owned(),
        net: true,
        exec: true,
        ..Capabilities::default()
    };
    let granted = Capabilities {
        fs: "read".to_owned(),
        net: false,
        exec: false,
        ..Capabilities::default()
    };
    let cap_diags = check_capability_attenuation("csv", &req, &granted, "pkg.toml");
    assert_eq!(cap_diags.iter().filter(|d| d.code == "E015").count(), 3);
}
