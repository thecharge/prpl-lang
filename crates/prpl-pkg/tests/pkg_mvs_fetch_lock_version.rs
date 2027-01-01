//! Integration tests covering Tasks 3.5–3.9:
//! MVS & workspaces, path/registry/git fetchers, `prpl.lock` v1, audited `[[freeze]]`,
//! and compiler-verified auto-versioning (`prpl version`, `E051`).

use prpl_pkg::{
    BumpKind, Capabilities, ComplianceConfig, DetailedDep, FetchedSource, LOCKFILE_VERSION,
    LicensePolicy, LockedRoot, LockedSource, Lockfile, MemoryContract, PackageIndex,
    RegistryRelease, VersionRequest, apply_version_plan, build_locked_package,
    check_plain_english_sentences, collect_freezes, compute_version_plan, diff_api_surface,
    diff_lockfiles, extract_api_surface, fetch_dependency, hash_tree_sha256, load_package,
    load_workspace, parse_manifest, resolve_mvs, upgrade_lockfile, verify_frozen_lockfile,
};
use prpl_test_support::{GitRepoFixture, ManifestBuilder, TempWorkspace};
use semver::Version;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn make_release(
    name: &str,
    ver: &str,
    deps: &[(&str, &str)],
    sec_fix: Option<&str>,
) -> RegistryRelease {
    let mut dep_map = BTreeMap::new();
    for &(dn, dv) in deps {
        dep_map.insert(dn.to_owned(), Version::parse(dv).unwrap());
    }
    RegistryRelease {
        name: name.to_owned(),
        version: Version::parse(ver).unwrap(),
        owner: Some("prpl-org".to_owned()),
        license: Some("MIT".to_owned()),
        deps: dep_map,
        capabilities: Capabilities::default(),
        memory_contract: MemoryContract::default(),
        security_advisory_fixed_in: sec_fix.map(|s| Version::parse(s).unwrap()),
    }
}

fn git_cmd(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn mvs_diamond_and_side_by_side_majors_resolve_deterministically() {
    let mut idx = PackageIndex::default();
    idx.insert(make_release(
        "a",
        "1.0.0",
        &[("c", "1.1.0"), ("geo", "1.0.0")],
        None,
    ));
    idx.insert(make_release(
        "b",
        "1.0.0",
        &[("c", "1.3.0"), ("geo", "2.0.0")],
        None,
    ));
    idx.insert(make_release("c", "1.1.0", &[], None));
    idx.insert(make_release("c", "1.3.0", &[], None));
    idx.insert(make_release("c", "1.9.0", &[], None));
    idx.insert(make_release("geo", "1.0.0", &[], None));
    idx.insert(make_release("geo", "2.0.0", &[], None));

    let mut root_deps = BTreeMap::new();
    root_deps.insert("a".to_owned(), Version::parse("1.0.0").unwrap());
    root_deps.insert("b".to_owned(), Version::parse("1.0.0").unwrap());

    let res = resolve_mvs("app", &root_deps, &idx, &BTreeMap::new(), "pkg.toml");
    assert!(res.diags.is_empty(), "diags: {:?}", res.diags);
    assert_eq!(
        res.packages["c@1"].version,
        Version::parse("1.3.0").unwrap()
    );
    assert_eq!(
        res.packages["geo@1"].version,
        Version::parse("1.0.0").unwrap()
    );
    assert_eq!(
        res.packages["geo@2"].version,
        Version::parse("2.0.0").unwrap()
    );
}

#[test]
fn workspace_enforces_non_loosening_compliance_and_license_inheritance() {
    let ws_dir = TempWorkspace::new("ws_compliance");
    ws_dir.write_file(
        "pkg.toml",
        include_str!("fixtures/manifests/workspace-inheritance.toml"),
    );
    let core_manifest = ManifestBuilder::new("core", "1.0.0").raw_section(
        r#"[compliance]
format = "off"
max_fn_lines = 200
max_escape_hatches = 99

[licenses]
allow = ["MIT", "GPL-3.0-only"]
allow_unlicensed = true"#,
    );
    ws_dir.write_file("libs/core/pkg.toml", &core_manifest.build_toml());
    let ws = load_workspace(ws_dir.path()).expect("workspace loads");
    let core = &ws.members["core"];
    assert_eq!(
        core.effective_compliance,
        ComplianceConfig {
            format: "error".to_owned(),
            max_fn_lines: 50,
            max_complexity: 10,
            max_nesting: 3,
            taint: "error".to_owned(),
            secrets: "error".to_owned(),
            weak_crypto: "error".to_owned(),
            max_escape_hatches: 1,
            ..ComplianceConfig::default()
        }
    );
    assert_eq!(
        core.effective_licenses,
        LicensePolicy {
            allow: vec!["MIT".to_owned()],
            deny: vec![],
            allow_unlicensed: false,
            exceptions: vec![],
        }
    );
}

#[test]
fn source_fetchers_support_path_and_mock_private_registry() {
    let ws = TempWorkspace::new("fetch_path_reg");
    let cache = ws.path().join("cache");

    ws.write_prpl("local_lib/lib.prpl", "export fn one(): int { return 1 }\n");
    let fetched_path = fetch_dependency(
        "local_lib",
        &DetailedDep {
            path: Some("local_lib".to_owned()),
            ..DetailedDep::default()
        },
        ws.path(),
        &BTreeMap::<String, String>::new(),
        &cache,
    )
    .expect("path fetch");
    assert_eq!(fetched_path.tree_sha256.len(), 64);

    let reg_root = ws.path().join("registry");
    ws.write_prpl("registry/csv/1.4.0/csv.prpl", "export let v = 1\n");
    ws.write_file("registry/csv/1.4.0/artifact.tar.gz", "fake-tarball");
    let mut regs = BTreeMap::new();
    regs.insert("corp".to_owned(), reg_root.display().to_string());
    let fetched_reg = fetch_dependency(
        "csv",
        &DetailedDep {
            version: Some("1.4.0".to_owned()),
            registry: Some("corp".to_owned()),
            ..DetailedDep::default()
        },
        ws.path(),
        &regs,
        &cache,
    )
    .expect("registry fetch");
    assert_ne!(fetched_reg.tree_sha256, fetched_reg.artifact_sha256);
}

#[test]
fn source_fetcher_supports_git_branch_release_and_monorepo_subdir() {
    let ws = TempWorkspace::new("fetch_git_mono");
    let cache = ws.path().join("cache");
    let mono = ws.path().join("mono_origin");
    ws.write_prpl("mono_origin/libs/geo/geo.prpl", "export let earth = 6371\n");
    git_cmd(&mono, &["init", "-q", "-b", "main"]);
    git_cmd(&mono, &["config", "user.email", "test@prpl.dev"]);
    git_cmd(&mono, &["config", "user.name", "PRPL Test"]);
    git_cmd(&mono, &["add", "."]);
    git_cmd(&mono, &["commit", "-q", "-m", "feat: initial geo"]);
    let rev1 = git_cmd(&mono, &["rev-parse", "HEAD"]);
    git_cmd(&mono, &["tag", "v1.0.0"]);

    git_cmd(&mono, &["checkout", "-q", "-b", "release/2.x"]);
    ws.write_prpl("mono_origin/libs/geo/geo.prpl", "export let earth = 6378\n");
    git_cmd(&mono, &["commit", "-q", "-am", "feat: v2 radius"]);
    let rev2 = git_cmd(&mono, &["rev-parse", "HEAD"]);
    git_cmd(&mono, &["tag", "v2.0.0-rc.1"]);

    let url = mono.display().to_string();
    let f_branch = fetch_dependency(
        "geo_branch",
        &DetailedDep {
            git: Some(url.clone()),
            branch: Some("release/2.x".to_owned()),
            subdir: Some("libs/geo".to_owned()),
            ..DetailedDep::default()
        },
        ws.path(),
        &BTreeMap::<String, String>::new(),
        &cache,
    )
    .expect("git branch+subdir");
    assert!(matches!(
        &f_branch.source,
        FetchedSource::Git { commit, subdir, .. }
            if commit == &rev2 && subdir.as_deref() == Some("libs/geo")
    ));

    let f_stable = fetch_dependency(
        "geo_rel",
        &DetailedDep {
            git: Some(url.clone()),
            release: Some("latest-stable".to_owned()),
            subdir: Some("libs/geo".to_owned()),
            ..DetailedDep::default()
        },
        ws.path(),
        &BTreeMap::<String, String>::new(),
        &cache,
    )
    .expect("git latest-stable");
    assert!(matches!(&f_stable.source, FetchedSource::Git { commit, .. } if commit == &rev1));

    let f_rc = fetch_dependency(
        "geo_rc",
        &DetailedDep {
            git: Some(url),
            release: Some("rc".to_owned()),
            subdir: Some("libs/geo".to_owned()),
            ..DetailedDep::default()
        },
        ws.path(),
        &BTreeMap::<String, String>::new(),
        &cache,
    )
    .expect("git rc");
    assert!(matches!(&f_rc.source, FetchedSource::Git { commit, .. } if commit == &rev2));
}

fn tls_index() -> PackageIndex {
    let mut idx = PackageIndex::default();
    idx.insert(make_release("tls", "1.4.2", &[], None));
    idx.insert(make_release("tls", "1.4.3", &[], Some("1.4.3")));
    idx.insert(make_release("net", "1.0.0", &[("tls", "1.4.0")], None));
    idx.insert(make_release("net", "1.1.0", &[("tls", "1.4.2")], None));
    idx.insert(make_release("bad_dep", "1.0.0", &[("tls", "1.5.0")], None));
    idx
}

#[test]
fn audited_freezes_enforce_e053_and_emit_w004_on_security_fixes() {
    let idx = tls_index();
    let bad = parse_manifest(
        &ManifestBuilder::new("app", "1.0.0")
            .raw_section("[dependencies]\ntls = { version = \"1.4.2\", freeze = true }")
            .build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let mut fdiags = Vec::new();
    let _ = collect_freezes(&bad, &[], "pkg.toml", &mut fdiags);
    assert!(fdiags.iter().any(|d| d.code == "E053"));

    let valid = parse_manifest(
        &ManifestBuilder::new("app", "1.0.0")
            .raw_section(
                r##"[[freeze]]
package = "tls@1"
version = "1.4.2"
reason = "FIPS-audited release; 1.4.3 pending review."
issue = "#412""##,
            )
            .build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let mut ok_diags = Vec::new();
    let freezes = collect_freezes(&valid, &[], "pkg.toml", &mut ok_diags);
    assert!(ok_diags.is_empty());

    let mut conflict = BTreeMap::new();
    conflict.insert("bad_dep".to_owned(), Version::parse("1.0.0").unwrap());
    let cres = resolve_mvs("app", &conflict, &idx, &freezes, "pkg.toml");
    assert!(cres.diags.iter().any(|d| d.code == "E053"));

    let mut root = BTreeMap::new();
    root.insert("net".to_owned(), Version::parse("1.0.0").unwrap());
    let res = resolve_mvs("app", &root, &idx, &freezes, "pkg.toml");
    assert_eq!(
        res.packages["tls@1"].version,
        Version::parse("1.4.2").unwrap()
    );
    assert!(res.packages["tls@1"].frozen);
    assert!(res.diags.iter().any(|d| d.code == "W004"));
}

#[test]
fn lockfile_roundtrip_frozen_tamper_e033_and_upgrade_diff() {
    let idx = tls_index();
    let valid = parse_manifest(
        &ManifestBuilder::new("app", "1.0.0")
            .raw_section(
                "[[freeze]]\npackage = \"tls@1\"\nversion = \"1.4.2\"\nreason = \"Audited release.\"",
            )
            .build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let mut ok_diags = Vec::new();
    let freezes = collect_freezes(&valid, &[], "pkg.toml", &mut ok_diags);
    let mut root = BTreeMap::new();
    root.insert("net".to_owned(), Version::parse("1.0.0").unwrap());
    let res = resolve_mvs("app", &root, &idx, &freezes, "pkg.toml");

    let ws = TempWorkspace::new("lockfile_roundtrip");
    ws.write_prpl("tls/tls.prpl", "export let ok = true\n");
    let tls_dir = ws.path().join("tls");
    let tls_hash = hash_tree_sha256(&tls_dir).unwrap();

    let lock = Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: ">=1.0, <2.0".to_owned(),
        root: vec![LockedRoot {
            name: "app".to_owned(),
            version: "1.0.0".to_owned(),
            api_sha256: "aa".repeat(32),
            source_sha256: None,
        }],
        package: vec![
            build_locked_package(
                &res.packages["net@1"],
                LockedSource {
                    registry: Some("default".to_owned()),
                    ..LockedSource::default()
                },
                "00".repeat(32),
                "00".repeat(32),
                None,
            ),
            build_locked_package(
                &res.packages["tls@1"],
                LockedSource {
                    registry: Some("default".to_owned()),
                    ..LockedSource::default()
                },
                tls_hash,
                "11".repeat(32),
                Some("sigstore:rekor".to_owned()),
            ),
        ],
    };
    let toml_text = lock.to_canonical_toml().unwrap();
    assert_eq!(
        lock,
        Lockfile::from_toml(&toml_text, prpl_constants::LOCK_FILE).unwrap()
    );
    assert_eq!(lock.sha256_hex().unwrap().len(), 64);

    let mut cached = BTreeMap::new();
    cached.insert("tls@1".to_owned(), tls_dir.as_path());
    assert!(verify_frozen_lockfile(&lock, &lock, &cached, prpl_constants::LOCK_FILE).is_empty());

    ws.write_prpl("tls/tls.prpl", "export let ok = false\n");
    let tamper = verify_frozen_lockfile(&lock, &lock, &cached, prpl_constants::LOCK_FILE);
    assert!(
        tamper
            .iter()
            .any(|d| d.code == "E033" && d.message.contains("tree_sha256"))
    );

    let (upgraded, diff, up_diags) =
        upgrade_lockfile(&lock, &idx, &freezes, None, prpl_constants::LOCK_FILE);
    assert_eq!(diff.upgraded.len(), 1);
    assert_eq!(diff.kept_frozen.len(), 1);
    assert!(up_diags.iter().any(|d| d.code == "W004"));
    assert_eq!(diff_lockfiles(&lock, &upgraded).upgraded.len(), 1);
}

#[test]
fn auto_versioning_blocks_under_bumps_with_e051_and_supports_prerelease() {
    let d1 = TempWorkspace::new("autover_v1");
    d1.write_prpl(
        "lib.prpl",
        "export fn charge(amount: int(0, 1000)): int { return amount }\n",
    );
    let m1 = parse_manifest(
        &ManifestBuilder::new("pay", "1.2.0").build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let s1 = extract_api_surface(&load_package(d1.path(), "pay", false).0, &m1);

    let d2 = TempWorkspace::new("autover_v2");
    d2.write_prpl(
        "lib.prpl",
        "export fn charge(amount: int(0, 500)): int { return amount }\n",
    );
    let m2 = parse_manifest(
        &ManifestBuilder::new("pay", "1.2.0")
            .raw_section("[capabilities]\nnet = true")
            .build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let s2 = extract_api_surface(&load_package(d2.path(), "pay", false).0, &m2);
    assert_ne!(s1.api_sha256(), s2.api_sha256());

    let breaking = diff_api_surface(&s1, &s2);
    assert_eq!(breaking.required_bump, BumpKind::Major);
    let commits = vec!["fix: tighten parser limits".to_owned()];

    let err = compute_version_plan(
        &VersionRequest {
            pkg_name: "pay",
            current: "1.2.0",
            tag_format: "v{version}",
            pre_channel: None,
            forced_bump: Some(BumpKind::Patch),
            file: "pkg.toml",
        },
        &breaking,
        &commits,
    )
    .unwrap_err();
    assert_eq!(err.code, "E051");

    let pre = compute_version_plan(
        &VersionRequest {
            pkg_name: "pay",
            current: "1.2.0",
            tag_format: "v{version}",
            pre_channel: Some("rc"),
            forced_bump: None,
            file: "pkg.toml",
        },
        &breaking,
        &commits,
    )
    .unwrap();
    assert_eq!(pre.next, "2.0.0-rc.1");
    assert_eq!(pre.tag, "v2.0.0-rc.1");
}

#[test]
fn malformed_current_version_reports_the_manifest_and_recovery() {
    let request = VersionRequest {
        pkg_name: "demo",
        current: "1..2",
        tag_format: "v{version}",
        pre_channel: None,
        forced_bump: None,
        file: "packages/demo/pkg.toml",
    };
    let issue = compute_version_plan(&request, &prpl_pkg::SurfaceDiff::default(), &[]).unwrap_err();
    assert_eq!(issue.code, "E050");
    assert_eq!(issue.file, request.file);
    assert_eq!(issue.line, 1);
    assert_eq!(issue.message, "invalid current version '1..2'");
    assert_eq!(issue.fix, "Set package.version to a valid SemVer version.");
}

#[test]
fn auto_versioning_updates_manifest_ste_changelog_and_creates_git_tag() {
    let base = TempWorkspace::new("autover_base");
    base.write_prpl(
        "lib.prpl",
        "export fn charge(amount: int(0, 1000)): int { return amount }\n",
    );
    let m1 = parse_manifest(
        &ManifestBuilder::new("pay", "1.2.0").build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let s1 = extract_api_surface(&load_package(base.path(), "pay", false).0, &m1);

    let repo = TempWorkspace::new("autover_repo");
    git_cmd(repo.path(), &["init", "-q", "-b", "main"]);
    git_cmd(repo.path(), &["config", "user.email", "test@prpl.dev"]);
    git_cmd(repo.path(), &["config", "user.name", "PRPL Test"]);
    repo.write_manifest(&ManifestBuilder::new("pay", "1.2.0"));
    repo.write_prpl(
        "lib.prpl",
        "export fn charge(amount: int(0, 1000)): int { return amount }\nexport fn refund(id: int): int { return id }\n",
    );
    git_cmd(repo.path(), &["add", "."]);
    git_cmd(
        repo.path(),
        &["commit", "-q", "-m", "feat: add refund helper"],
    );

    let s2 = extract_api_surface(&load_package(repo.path(), "pay", false).0, &m1);
    let diff = diff_api_surface(&s1, &s2);
    assert_eq!(diff.required_bump, BumpKind::Minor);

    let plan = compute_version_plan(
        &VersionRequest {
            pkg_name: "pay",
            current: "1.2.0",
            tag_format: "v{version}",
            pre_channel: None,
            forced_bump: None,
            file: "pkg.toml",
        },
        &diff,
        &["feat: add refund helper".to_owned()],
    )
    .unwrap();
    assert_eq!(plan.next, "1.3.0");
    let unchanged = fs::read_to_string(repo.path().join("pkg.toml")).unwrap();
    check_missing_version_manifest(&plan);
    let comment = "# Previous version = \"1.2.0\"\n";
    repo.write_file("pkg.toml", &format!("{comment}{unchanged}"));
    apply_version_plan(repo.path(), &plan, "CHANGELOG.md", true, false).unwrap();

    let updated_toml = fs::read_to_string(repo.path().join("pkg.toml")).unwrap();
    assert!(updated_toml.starts_with(comment));
    assert_eq!(
        parse_manifest(&updated_toml, "pkg.toml")
            .unwrap()
            .package
            .unwrap()
            .version,
        "1.3.0"
    );
    let changelog = fs::read_to_string(repo.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## v1.3.0"));
    for line in changelog.lines().filter(|l| l.starts_with("- ")) {
        assert!(check_plain_english_sentences(&line[2..]).is_ok());
    }
    let tags = git_cmd(repo.path(), &["tag", "--list"]);
    assert!(tags.lines().any(|t| t == "v1.3.0"));
    check_stale_version_plan(&repo, &plan, &updated_toml, &changelog);
}

fn check_missing_version_manifest(plan: &prpl_pkg::VersionPlan) {
    let absent = TempWorkspace::new("missing_version_manifest");
    let error = apply_version_plan(absent.path(), plan, "CHANGELOG.md", false, false).unwrap_err();
    assert_eq!(error.code, "E050");
    assert_eq!(error.message, "cannot read pkg.toml for version update");
    assert!(!absent.path().join("CHANGELOG.md").exists());
    let original = prpl_test_support::minimal_manifest("pay", &plan.current);
    absent.write_file("pkg.toml", &original);
    fs::create_dir(absent.path().join("CHANGELOG.md")).unwrap();
    let unreadable =
        apply_version_plan(absent.path(), plan, "CHANGELOG.md", false, false).unwrap_err();
    assert_eq!(unreadable.message, "cannot read changelog");
    assert_eq!(
        fs::read_to_string(absent.path().join("pkg.toml")).unwrap(),
        original
    );
}

fn check_stale_version_plan(
    repo: &TempWorkspace,
    plan: &prpl_pkg::VersionPlan,
    updated_toml: &str,
    changelog: &str,
) {
    apply_version_plan(repo.path(), plan, "CHANGELOG.md", false, false).unwrap();
    let conflicting = prpl_pkg::VersionPlan {
        next: "2.0.0".to_owned(),
        ..plan.clone()
    };
    let stale =
        apply_version_plan(repo.path(), &conflicting, "CHANGELOG.md", false, false).unwrap_err();
    assert_eq!(stale.code, "E050");
    assert_eq!(stale.message, "cannot apply version plan");
    assert_eq!(
        fs::read_to_string(repo.path().join("pkg.toml")).unwrap(),
        updated_toml
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("CHANGELOG.md")).unwrap(),
        changelog
    );
}

#[test]
fn private_repo_rejects_embedded_credentials_and_invalid_auth() {
    use prpl_pkg::{
        ValidationContext, has_embedded_url_credentials, sanitize_url_for_storage,
        validate_manifest,
    };
    let bad_url = ManifestBuilder::new("app", "1.0.0")
        .raw_section(
            "[dependencies]\npriv = { git = \"https://user:ghp_secret123@git.example.com/org/priv.git\" }",
        )
        .build_toml();
    assert_eq!(
        parse_manifest(&bad_url, "pkg.toml").unwrap_err().code,
        "E035"
    );

    let bad_auth = ManifestBuilder::new("app", "1.0.0")
        .raw_section("[auth.corp]\ntoken_env = \"ghp_rawSecret\"")
        .build_toml();
    assert_eq!(
        parse_manifest(&bad_auth, "pkg.toml").unwrap_err().code,
        "E035"
    );

    let bad_sec = parse_manifest(
        &ManifestBuilder::new("app", "1.0.0")
            .raw_section("[compliance]\nsecrets = \"off\"\nweak_crypto = \"warn\"")
            .build_toml(),
        "pkg.toml",
    )
    .unwrap();
    let vdiags = validate_manifest(&bad_sec, "pkg.toml", &ValidationContext::default());
    assert!(vdiags.iter().filter(|d| d.code == "E050").count() >= 2);
    assert!(has_embedded_url_credentials(
        "https://alice:tok@git.internal/repo.git"
    ));
    assert_eq!(
        sanitize_url_for_storage("https://alice:tok@git.internal/repo.git"),
        "https://git.internal/repo.git"
    );
}

#[test]
fn private_repo_supports_mirrors_and_offline_cache() {
    use prpl_pkg::{FetchOptions, fetch_dependency_with_options};
    let repo = GitRepoFixture::init_package(
        "privlib",
        "1.0.0",
        "v1.0.0",
        "export fn answer(): int { return 42 }\n",
    );

    let cache = TempWorkspace::new("offline_cache");
    let mut mirrors = BTreeMap::new();
    mirrors.insert(
        "https://git.corp.internal/org/privlib.git".to_owned(),
        repo.path().display().to_string(),
    );
    let spec = DetailedDep {
        git: Some("https://git.corp.internal/org/privlib.git".to_owned()),
        ..DetailedDep::default()
    };
    let online_opts = FetchOptions {
        offline: false,
        mirrors: mirrors.clone(),
        auth: BTreeMap::new(),
    };
    let fetched = fetch_dependency_with_options(
        "privlib",
        &spec,
        cache.path(),
        &BTreeMap::<String, String>::new(),
        cache.path(),
        &online_opts,
    )
    .unwrap();
    assert!(matches!(fetched.source, FetchedSource::Git { .. }));

    let offline_opts = FetchOptions {
        offline: true,
        mirrors,
        auth: BTreeMap::new(),
    };
    let cached = fetch_dependency_with_options(
        "privlib",
        &spec,
        cache.path(),
        &BTreeMap::<String, String>::new(),
        cache.path(),
        &offline_opts,
    )
    .unwrap();
    assert_eq!(cached.tree_sha256, fetched.tree_sha256);
}
