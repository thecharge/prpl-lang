//! Comprehensive unit tests exercising edge branches across `prpl-pkg`
//! (loader, contracts, fetch, licenses, lockfile, manifest, resolver, versioning).

use prpl_pkg::{
    ApiSurface, AppMemoryConfig, BumpKind, Capabilities, DepSpec, DetailedDep, FetchedSource,
    FreezeRule, LOCKFILE_VERSION, LicenseException, LicensePolicy, LockedPackage, LockedSource,
    Lockfile, MemoryContract, PackageIndex, PointerBits, RegistryRelease, ValidationContext,
    VersionRequest, branch_matches, bump_from_commits, canonical_type_sig,
    check_capability_attenuation, check_memory_compatibility, collect_freezes,
    compute_version_plan, diff_api_surface, diff_lockfiles, evaluate_license_policy,
    extract_api_surface, fetch_dependency, hash_tree_sha256, load_manifest, load_package,
    load_workspace, merge_non_loosening_compliance, merge_non_loosening_license_policy,
    parse_manifest, resolve_mvs, upgrade_lockfile, validate_manifest, validate_memory_contract,
    verify_frozen_lockfile,
};
use prpl_syntax::parse;
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use semver::Version;
use std::collections::BTreeMap;
use std::path::Path;

#[test]
fn loader_covers_extern_destructuring_and_missing_dir() {
    let missing = load_package(Path::new("/nonexistent/prpl_missing_dir"), "x", false);
    assert!(missing.1.iter().any(|d| d.code == "E001"));

    let ws = TempWorkspace::new("loader_extern");
    ws.write_prpl(
        "all.prpl",
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/prpl/crates/prpl-pkg/pkg_unit_coverage_loader_covers_extern_destructuring_and_missing_d.prpl")),
    );
    let (pkg, diags) = load_package(ws.path(), "all", false);
    assert!(diags.is_empty(), "diags: {diags:?}");
    for sym in ["c_add", "a", "rest", "k", "more"] {
        assert!(pkg.symbols.contains_key(sym), "missing {sym}");
    }
    assert!(!pkg.symbols.contains_key("_"));
}

#[test]
fn loader_covers_all_canonical_type_sigs() {
    let sig_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-pkg/pkg_unit_coverage_loader_covers_all_canonical_type_sigs.prpl"
    ));
    let parsed = parse(sig_src, "sigs.prpl");
    assert!(parsed.diags.is_empty(), "diags: {:?}", parsed.diags);
    let sigs: Vec<String> = parsed
        .program
        .items
        .iter()
        .map(|it| match it {
            prpl_syntax::ast::Item::TypeDecl(t) => canonical_type_sig(&t.ty),
            _ => unreachable!(),
        })
        .collect();
    let expected = [
        "float<m/s>",
        "Box<int,4,1.5,\"USD\">",
        "int[]",
        "float[3,N]",
        "text?",
        "int|text",
        "A&B",
        "{a:text,z:int}",
        "fn(int,text)",
        "int",
    ];
    assert_eq!(sigs, expected);
}

#[test]
fn contracts_validate_every_invalid_memory_field_and_capability_edge() {
    let bad = MemoryContract {
        preferred: Some("bogus".to_owned()),
        supported: vec![],
        zero_storage_safe: false,
        spill_policy: "nope".to_owned(),
        pointer_bits: PointerBits::Bits(16),
        isolation: "unknown".to_owned(),
        limit: None,
    };
    let diags = validate_memory_contract(&bad, "bad", "pkg.toml");
    assert_eq!(diags.iter().filter(|d| d.code == "E049").count(), 5);

    let mismatch_pref = MemoryContract {
        preferred: Some("slab".to_owned()),
        supported: vec!["tree".to_owned(), "weird".to_owned()],
        zero_storage_safe: false,
        spill_policy: "allow".to_owned(),
        pointer_bits: PointerBits::Mode("bad".to_owned()),
        isolation: "shared_owner_table".to_owned(),
        limit: None,
    };
    let diags2 = validate_memory_contract(&mismatch_pref, "m", "pkg.toml");
    assert_eq!(diags2.iter().filter(|d| d.code == "E049").count(), 3);

    // mem_limit_wrapped allows zero_storage_safe = false under spill = none.
    let wrapped_app = AppMemoryConfig {
        backend: "tree".to_owned(),
        spill: "none".to_owned(),
        pointer_bits: 32,
        package_overrides: BTreeMap::new(),
        mem_limit_wrapped: vec!["legacy".to_owned()],
    };
    let legacy_mem = MemoryContract {
        zero_storage_safe: false,
        pointer_bits: PointerBits::Mode("32".to_owned()),
        ..MemoryContract::default()
    };
    assert!(
        check_memory_compatibility("legacy", &legacy_mem, &wrapped_app, "cluster.toml").is_empty()
    );

    // Invalid fs capability string emits E015.
    let bad_cap = Capabilities {
        fs: "root".to_owned(),
        env: true,
        ffi: true,
        gpu: true,
        stage: true,
        ..Capabilities::default()
    };
    let cdiags = check_capability_attenuation("p", &bad_cap, &Capabilities::default(), "pkg.toml");
    assert_eq!(cdiags.iter().filter(|d| d.code == "E015").count(), 5);
}

#[test]
fn manifest_licenses_and_fetch_error_paths_emit_normative_codes() {
    assert!(parse_manifest("= broken toml", "pkg.toml").is_err());
    assert!(load_manifest(Path::new("/nonexistent/pkg_dir")).is_err());
    assert!(branch_matches("release/*", "release/2.x"));
    assert!(!branch_matches("main", "dev"));

    let empty = parse_manifest("", "pkg.toml").unwrap();
    let diags = validate_manifest(&empty, "pkg.toml", &ValidationContext::default());
    assert!(diags.iter().any(|d| d.code == "E050"));

    // DepSpec::Simple normalizes cleanly.
    let simple = DepSpec::Simple("1.2.3".to_owned()).detailed();
    assert_eq!(simple.version.as_deref(), Some("1.2.3"));

    // Invalid exception reason & invalid SPDX on subject emit E052.
    let pol = LicensePolicy {
        allow: vec!["MIT".to_owned()],
        deny: vec![],
        allow_unlicensed: false,
        exceptions: vec![LicenseException {
            package: "x@1".to_owned(),
            license: "MPL-2.0".to_owned(),
            reason: String::new(),
        }],
    };
    let subj = prpl_pkg::LicenseSubject {
        identity: "y@1".to_owned(),
        version: "1.0.0".to_owned(),
        owner: None,
        license: Some("NOT VALID SPDX".to_owned()),
        authors: vec![],
        chain: vec!["app".to_owned(), "y@1".to_owned()],
        freeze_reason: None,
    };
    let (_, ldiags) = evaluate_license_policy(&pol, &[subj], "pkg.toml");
    assert_eq!(ldiags.iter().filter(|d| d.code == "E052").count(), 2);

    // Non-loosening merge when workspace has empty allow list.
    let merged = merge_non_loosening_license_policy(&LicensePolicy::default(), &pol);
    assert_eq!(merged.allow, vec!["MIT".to_owned()]);

    // Fetch error paths: nonexistent path, unknown registry, missing source.
    let ws = TempWorkspace::new("fetch_errors");
    assert_eq!(
        hash_tree_sha256(Path::new("/nonexistent/tree"))
            .unwrap_err()
            .code,
        "E033"
    );
    assert_eq!(
        fetch_dependency(
            "x",
            &DetailedDep {
                version: Some("1.0.0".to_owned()),
                ..DetailedDep::default()
            },
            ws.path(),
            &BTreeMap::<String, String>::new(),
            ws.path(),
        )
        .unwrap_err()
        .code,
        "E050"
    );
    assert_eq!(
        fetch_dependency(
            "x",
            &DetailedDep::default(),
            ws.path(),
            &BTreeMap::<String, String>::new(),
            ws.path()
        )
        .unwrap_err()
        .code,
        "E050"
    );
}

fn mk_locked_pkg(id: &str, ver: &str, net: bool, zs: bool) -> LockedPackage {
    LockedPackage {
        identity: id.to_owned(),
        version: ver.to_owned(),
        owner: None,
        license: Some("MIT".to_owned()),
        frozen: false,
        freeze_reason: None,
        source: LockedSource::default(),
        tree_sha256: "00".repeat(32),
        artifact_sha256: "00".repeat(32),
        provenance: None,
        capabilities: Capabilities {
            net,
            ..Capabilities::default()
        },
        memory_contract: MemoryContract {
            zero_storage_safe: zs,
            ..MemoryContract::default()
        },
        deps: vec![],
    }
}

#[test]
fn lockfile_diff_frozen_and_upgrade_edges() {
    assert!(
        LockedSource::from(&FetchedSource::Path {
            path: "a".to_owned()
        })
        .path
        .is_some()
    );
    assert!(
        LockedSource::from(&FetchedSource::Registry {
            registry: "r".to_owned(),
            version: "1.0.0".to_owned()
        })
        .registry
        .is_some()
    );
    assert!(
        LockedSource::from(&FetchedSource::Git {
            git: "g".to_owned(),
            commit: "abc".to_owned(),
            subdir: Some("s".to_owned()),
            release: None
        })
        .commit
        .is_some()
    );

    assert_eq!(
        Lockfile::from_toml("===", "prpl.lock").unwrap_err().code,
        "E033"
    );
    assert_eq!(
        Lockfile::from_toml(
            "lockfile_version = 99\nprpl_toolchain = \"1\"\n",
            "prpl.lock"
        )
        .unwrap_err()
        .code,
        "E033"
    );

    let l1 = Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: "1".to_owned(),
        root: vec![],
        package: vec![
            mk_locked_pkg("a@1", "1.0.0", false, true),
            mk_locked_pkg("old@1", "1.0.0", false, true),
        ],
    };
    let l2 = Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: "1".to_owned(),
        root: vec![],
        package: vec![
            mk_locked_pkg("a@1", "1.1.0", true, false),
            mk_locked_pkg("new@1", "1.0.0", false, true),
        ],
    };
    let diff = diff_lockfiles(&l1, &l2);
    assert_eq!(diff.added, vec!["new@1"]);
    assert_eq!(diff.removed, vec!["old@1"]);
    assert_eq!(diff.capability_changes, vec!["a@1"]);
    assert_eq!(diff.memory_changes, vec!["a@1"]);

    let fdiags = verify_frozen_lockfile(&l1, &l2, &BTreeMap::new(), "prpl.lock");
    assert_eq!(fdiags.iter().filter(|d| d.code == "E033").count(), 3);

    let mut idx = PackageIndex::default();
    idx.insert(RegistryRelease {
        name: "a".to_owned(),
        version: Version::parse("1.2.0").unwrap(),
        owner: None,
        license: Some("MIT".to_owned()),
        deps: BTreeMap::new(),
        capabilities: Capabilities::default(),
        memory_contract: MemoryContract::default(),
        security_advisory_fixed_in: None,
    });
    let (up, _, _) = upgrade_lockfile(&l1, &idx, &BTreeMap::new(), Some("other"), "prpl.lock");
    assert_eq!(up.package[0].version, "1.0.0");
}

#[test]
fn workspace_compliance_and_freeze_conflict_edges() {
    let ws = TempWorkspace::new("ws_non_workspace");
    ws.write_manifest(&ManifestBuilder::new("x", "1.0.0"));
    assert!(load_workspace(ws.path()).is_err());

    let strict = merge_non_loosening_compliance(
        &prpl_pkg::ComplianceConfig {
            format: "warn".to_owned(),
            ..prpl_pkg::ComplianceConfig::default()
        },
        &prpl_pkg::ComplianceConfig {
            format: "error".to_owned(),
            ..prpl_pkg::ComplianceConfig::default()
        },
    );
    assert_eq!(strict.format, "error");

    let mut freeze_diags = Vec::new();
    let rules = vec![
        FreezeRule {
            package: "x@1".to_owned(),
            version: "1.0.0".to_owned(),
            reason: "Pinned.".to_owned(),
            issue: None,
        },
        FreezeRule {
            package: "x@1".to_owned(),
            version: "1.1.0".to_owned(),
            reason: "Conflict.".to_owned(),
            issue: None,
        },
        FreezeRule {
            package: "y@1".to_owned(),
            version: "bad".to_owned(),
            reason: "Bad ver.".to_owned(),
            issue: None,
        },
    ];
    let m = parse_manifest(&ManifestBuilder::new("a", "1.0.0").build_toml(), "pkg.toml").unwrap();
    let _ = collect_freezes(&m, &rules, "pkg.toml", &mut freeze_diags);
    assert!(freeze_diags.iter().filter(|d| d.code == "E053").count() >= 2);

    let mut rdeps = BTreeMap::new();
    rdeps.insert("ghost".to_owned(), Version::parse("1.0.0").unwrap());
    let mres = resolve_mvs(
        "app",
        &rdeps,
        &PackageIndex::default(),
        &BTreeMap::new(),
        "pkg.toml",
    );
    assert!(mres.diags.iter().any(|d| d.code == "E050"));
}

fn surface_from(src: &str, toml: &str) -> ApiSurface {
    let ws = TempWorkspace::new("api_surface");
    ws.write_prpl("lib.prpl", src);
    let m = parse_manifest(toml, "pkg.toml").unwrap();
    let (pkg, diags) = load_package(ws.path(), "demo", false);
    assert!(diags.is_empty(), "diags: {diags:?}");
    extract_api_surface(&pkg, &m)
}

#[test]
#[allow(clippy::too_many_lines)]
fn versioning_diff_covers_types_enums_errors_limits_memory_commits_and_pre1() {
    let base_toml = ManifestBuilder::new("d", "0.2.3")
        .raw_section(
            "[memory]\nsupported = [\"tree\", \"slab\"]\nzero_storage_safe = true\nspill_policy = \"forbid\"",
        )
        .build_toml();
    let base_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-pkg/pkg_unit_coverage_versioning_diff_covers_types_enums_errors_limits.prpl"
    ));
    let s1 = surface_from(base_src, &base_toml);

    // Additive changes: widened limit (0, 100), narrowed error union (ErrA), optional param, added type/const/backend.
    let add_toml = ManifestBuilder::new("d", "0.2.3")
        .raw_section(
            "[memory]\nsupported = [\"tree\", \"slab\", \"fixed_slab\"]\nzero_storage_safe = true\nspill_policy = \"forbid\"",
        )
        .build_toml();
    let add_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-pkg/pkg_unit_coverage_versioning_diff_covers_types_enums_errors_limits_2.prpl"
    ));
    let s_add = surface_from(add_src, &add_toml);
    let d_add = diff_api_surface(&s1, &s_add);
    assert_eq!(d_add.required_bump, BumpKind::Minor);
    assert!(d_add.additive_reasons.len() >= 5);

    // Breaking changes: removed type/enum/const, widened error union, dropped backend, weakened zero_storage_safe & spill_policy.
    let brk_toml = ManifestBuilder::new("d", "0.2.3")
        .raw_section(
            "[capabilities]\nfs = \"write\"\n[memory]\nsupported = [\"tree\"]\nzero_storage_safe = false\nspill_policy = \"allow\"",
        )
        .build_toml();
    let brk_src =
        "export fn work(n: int(10, 50), req: int): text or ErrA | ErrB | ErrC { return `x` }\n";
    let s_brk = surface_from(brk_src, &brk_toml);
    let d_brk = diff_api_surface(&s1, &s_brk);
    assert_eq!(d_brk.required_bump, BumpKind::Major);
    assert!(d_brk.breaking_reasons.len() >= 6);

    // Pre-1.0 major bumps minor (0.2.3 -> 0.3.0), and conventional commits parse BREAKING / feat / perf.
    assert_eq!(
        bump_from_commits(&["feat!: rewrite".to_owned()]),
        BumpKind::Major
    );
    assert_eq!(
        bump_from_commits(&["fix: a\n\nBREAKING CHANGE: drop".to_owned()]),
        BumpKind::Major
    );
    assert_eq!(
        bump_from_commits(&["perf(core): fast".to_owned()]),
        BumpKind::Patch
    );
    assert_eq!(
        bump_from_commits(&["chore: docs".to_owned()]),
        BumpKind::None
    );

    let plan = compute_version_plan(
        &VersionRequest {
            pkg_name: "d",
            current: "0.2.3",
            tag_format: "{name}@v{version}",
            pre_channel: None,
            forced_bump: None,
            file: "pkg.toml",
        },
        &d_brk,
        &[],
    )
    .unwrap();
    assert_eq!(plan.next, "0.3.0");
    assert_eq!(plan.tag, "d@v0.3.0");

    // Patch bump on identical surface.
    let same = diff_api_surface(&s1, &s1);
    let patch_plan = compute_version_plan(
        &VersionRequest {
            pkg_name: "d",
            current: "1.0.0",
            tag_format: "v{version}",
            pre_channel: None,
            forced_bump: None,
            file: "pkg.toml",
        },
        &same,
        &["fix: bug".to_owned()],
    )
    .unwrap();
    assert_eq!(patch_plan.next, "1.0.1");
}

#[test]
fn manifest_defaults_are_canonical() {
    let m = parse_manifest(
        &prpl_test_support::minimal_manifest("a_b-1", "1.0.0"),
        "pkg.toml",
    )
    .unwrap();
    let pkg = m.package.as_ref().unwrap();
    assert_eq!(pkg.level, 1);
    assert_eq!(
        (
            m.release.default_branch.as_str(),
            m.release.tag_format.as_str(),
            m.release.auto_version.as_str(),
            m.release.changelog.as_str(),
        ),
        ("main", "v{version}", "compiler", "CHANGELOG.md")
    );
    assert_eq!(m.release.release_branches, vec!["main"]);
    assert_eq!(m.release.channels, vec!["stable", "rc", "beta", "alpha"]);
    assert!(m.memory.zero_storage_safe);
    let compliance = m.compliance.resolve(2);
    assert_eq!(
        (
            m.capabilities.fs.as_str(),
            compliance.format.as_str(),
            compliance.max_fn_lines,
            compliance.max_escape_hatches,
        ),
        ("none", "error", 60, 10)
    );
    assert_eq!(
        PointerBits::Mode("64".to_owned()).normalized(),
        Ok(Some(64))
    );
}

#[test]
fn manifest_isolated_publish_checks() {
    let m = parse_manifest(
        &prpl_test_support::minimal_manifest("a_b-1", "1.0.0"),
        "pkg.toml",
    )
    .unwrap();
    // Non-publish mode accepts minimal valid manifest with zero diagnostics.
    assert!(validate_manifest(&m, "pkg.toml", &ValidationContext::default()).is_empty());

    // Publish mode rejects missing description, license, owner, and authors.
    let pub_diags = validate_manifest(
        &m,
        "pkg.toml",
        &ValidationContext {
            publish_mode: true,
            ..ValidationContext::default()
        },
    );
    assert_eq!(pub_diags.iter().filter(|d| d.code == "E050").count(), 4);
}

#[test]
fn versioning_isolated_limits_errors_layouts_and_overloads() {
    let toml = ManifestBuilder::new("v", "1.0.0").build_toml();
    let base = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(10, 50)): int or ErrA | ErrB { return x }\n",
        &toml,
    );
    assert_eq!(
        base.functions["f"][0].params[0].int_limits,
        Some((Some(10), Some(50)))
    );
    assert_eq!(base.functions["f"][0].ret_errors, vec!["ErrA", "ErrB"]);
    assert!(!base.types["Rec"].layout_attrs.is_empty());

    // Isolated lower-bound narrowing -> Major.
    let lo_narrow = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(20, 50)): int or ErrA | ErrB { return x }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &lo_narrow).required_bump,
        BumpKind::Major
    );

    // Isolated upper-bound narrowing -> Major.
    let hi_narrow = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(10, 40)): int or ErrA | ErrB { return x }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &hi_narrow).required_bump,
        BumpKind::Major
    );

    // Isolated limit widening -> Minor.
    let widened = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(0, 100)): int or ErrA | ErrB { return x }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &widened).required_bump,
        BumpKind::Minor
    );

    // Isolated error-union narrowing -> Minor; widening -> Major.
    let err_narrow = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(10, 50)): int or ErrA { return x }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &err_narrow).required_bump,
        BumpKind::Minor
    );
    assert_eq!(
        diff_api_surface(&err_narrow, &base).required_bump,
        BumpKind::Major
    );

    // Isolated @pack removal -> Major; overload addition -> Minor, removal -> Major.
    let no_pack = surface_from(
        "export type Rec = { a: int }\nexport fn f(x: int(10, 50)): int or ErrA | ErrB { return x }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &no_pack).required_bump,
        BumpKind::Major
    );

    let extra_ov = surface_from(
        "@pack\nexport type Rec = { a: int }\nexport fn f(x: int(10, 50)): int or ErrA | ErrB { return x }\nexport fn f(s: text): text { return s }\n",
        &toml,
    );
    assert_eq!(
        diff_api_surface(&base, &extra_ov).required_bump,
        BumpKind::Minor
    );
    assert_eq!(
        diff_api_surface(&extra_ov, &base).required_bump,
        BumpKind::Major
    );
    assert_eq!(
        diff_api_surface(&base, &base).required_bump,
        BumpKind::Patch
    );
}

#[test]
fn contracts_loader_and_lockfile_exact_field_assertions() {
    let fs_none = Capabilities {
        fs: "none".to_owned(),
        ..Capabilities::default()
    };
    let fs_read = Capabilities {
        fs: "read".to_owned(),
        ..Capabilities::default()
    };
    let fs_write = Capabilities {
        fs: "write".to_owned(),
        ..Capabilities::default()
    };
    assert!(check_capability_attenuation("p", &fs_none, &fs_none, "pkg.toml").is_empty());
    assert!(check_capability_attenuation("p", &fs_read, &fs_read, "pkg.toml").is_empty());
    assert!(check_capability_attenuation("p", &fs_read, &fs_write, "pkg.toml").is_empty());
    assert_eq!(
        check_capability_attenuation("p", &fs_write, &fs_read, "pkg.toml").len(),
        1
    );

    let ws = TempWorkspace::new("loader_mod");
    ws.write_prpl("mod.prpl", "use `std/math`\nexport enum Kind { A, B }\n");
    let (pkg, diags) = load_package(ws.path(), "m", false);
    assert!(diags.is_empty());
    assert!(pkg.symbols.contains_key("Kind"));
    assert_eq!(pkg.imports[0].short_name, "math");

    let git_src = LockedSource::from(&FetchedSource::Git {
        git: "https://example.org/repo.git".to_owned(),
        commit: "abc123".to_owned(),
        subdir: Some("libs/a".to_owned()),
        release: None,
    });
    assert_eq!(git_src.git.as_deref(), Some("https://example.org/repo.git"));
    assert_eq!(git_src.commit.as_deref(), Some("abc123"));
    assert_eq!(git_src.subdir.as_deref(), Some("libs/a"));
}

#[test]
fn publish_manifest_distinguishes_defaults_from_an_empty_selection() {
    let base = prpl_test_support::minimal_manifest("demo", "0.1.0");
    let parse = |suffix: &str| {
        parse_manifest(&format!("{base}{suffix}"), "pkg.toml")
            .unwrap()
            .package
            .unwrap()
    };
    let default = parse("");
    assert!(default.include.is_none());
    assert!(default.exclude.is_empty());
    assert_eq!(parse("include = []").include, Some(Vec::new()));
    let explicit = parse("include = ['main.prpl', 'fixture.csv']\nexclude = ['fixture.csv']");
    assert_eq!(explicit.include.unwrap(), ["main.prpl", "fixture.csv"]);
    assert_eq!(explicit.exclude, ["fixture.csv"]);
    assert!(parse_manifest(&format!("{base}include = true"), "pkg.toml").is_err());
}

#[test]
fn frozen_lockfile_rejects_each_individual_digest_or_source_mismatch() {
    let base_pkg = mk_locked_pkg("dep", "1.0.0", false, false);
    let expected = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: String::new(),
        root: vec![],
        package: vec![base_pkg.clone()],
    };
    let empty_dirs = BTreeMap::new();
    assert!(verify_frozen_lockfile(&expected, &expected, &empty_dirs, "prpl.lock").is_empty());

    let mut bad_tree = base_pkg.clone();
    bad_tree.tree_sha256 = "11".repeat(32);
    let lf_tree = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: String::new(),
        root: vec![],
        package: vec![bad_tree],
    };
    assert_eq!(
        verify_frozen_lockfile(&lf_tree, &expected, &empty_dirs, "prpl.lock")[0].code,
        "E033"
    );

    let mut bad_src = base_pkg.clone();
    bad_src.source.path = Some("../other".to_owned());
    let lf_src = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: String::new(),
        root: vec![],
        package: vec![bad_src],
    };
    assert_eq!(
        verify_frozen_lockfile(&lf_src, &expected, &empty_dirs, "prpl.lock")[0].code,
        "E033"
    );

    let mut bad_art = base_pkg;
    bad_art.artifact_sha256 = "22".repeat(32);
    let lf_art = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: String::new(),
        root: vec![],
        package: vec![bad_art],
    };
    assert_eq!(
        verify_frozen_lockfile(&lf_art, &expected, &empty_dirs, "prpl.lock")[0].code,
        "E033"
    );
}
