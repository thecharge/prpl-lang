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
use semver::Version;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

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
    let ws_dir = tempdir().unwrap();
    fs::write(
        ws_dir.path().join("pkg.toml"),
        r#"
[workspace]
members = ["libs/core"]

[workspace.compliance]
format = "error"
max_fn_lines = 50
max_complexity = 10
max_nesting = 3
taint = "error"
max_escape_hatches = 1

[workspace.licenses]
allow = ["MIT"]
allow_unlicensed = false
"#,
    )
    .unwrap();
    let core_dir = ws_dir.path().join("libs/core");
    fs::create_dir_all(&core_dir).unwrap();
    fs::write(
        core_dir.join("pkg.toml"),
        r#"
[package]
name = "core"
version = "1.0.0"

[compliance]
format = "off"
max_fn_lines = 200
max_escape_hatches = 99

[licenses]
allow = ["MIT", "GPL-3.0-only"]
allow_unlicensed = true
"#,
    )
    .unwrap();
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
    let tmp = tempdir().unwrap();
    let cache = tmp.path().join("cache");

    let local_pkg = tmp.path().join("local_lib");
    fs::create_dir_all(&local_pkg).unwrap();
    fs::write(
        local_pkg.join("lib.prpl"),
        "export fn one(): int { return 1 }\n",
    )
    .unwrap();
    let fetched_path = fetch_dependency(
        "local_lib",
        &DetailedDep {
            path: Some("local_lib".to_owned()),
            ..DetailedDep::default()
        },
        tmp.path(),
        &BTreeMap::new(),
        &cache,
    )
    .expect("path fetch");
    assert_eq!(fetched_path.tree_sha256.len(), 64);

    let reg_root = tmp.path().join("registry");
    let reg_pkg = reg_root.join("csv/1.4.0");
    fs::create_dir_all(&reg_pkg).unwrap();
    fs::write(reg_pkg.join("csv.prpl"), "export let v = 1\n").unwrap();
    fs::write(reg_pkg.join("artifact.tar.gz"), b"fake-tarball").unwrap();
    let mut regs = BTreeMap::new();
    regs.insert("corp".to_owned(), reg_root.display().to_string());
    let fetched_reg = fetch_dependency(
        "csv",
        &DetailedDep {
            version: Some("1.4.0".to_owned()),
            registry: Some("corp".to_owned()),
            ..DetailedDep::default()
        },
        tmp.path(),
        &regs,
        &cache,
    )
    .expect("registry fetch");
    assert_ne!(fetched_reg.tree_sha256, fetched_reg.artifact_sha256);
}

#[test]
fn source_fetcher_supports_git_branch_release_and_monorepo_subdir() {
    let tmp = tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let mono = tmp.path().join("mono_origin");
    fs::create_dir_all(mono.join("libs/geo")).unwrap();
    git_cmd(&mono, &["init", "-q", "-b", "main"]);
    git_cmd(&mono, &["config", "user.email", "test@prpl.dev"]);
    git_cmd(&mono, &["config", "user.name", "PRPL Test"]);
    fs::write(mono.join("libs/geo/geo.prpl"), "export let earth = 6371\n").unwrap();
    git_cmd(&mono, &["add", "."]);
    git_cmd(&mono, &["commit", "-q", "-m", "feat: initial geo"]);
    let rev1 = git_cmd(&mono, &["rev-parse", "HEAD"]);
    git_cmd(&mono, &["tag", "v1.0.0"]);

    git_cmd(&mono, &["checkout", "-q", "-b", "release/2.x"]);
    fs::write(mono.join("libs/geo/geo.prpl"), "export let earth = 6378\n").unwrap();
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
        tmp.path(),
        &BTreeMap::new(),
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
        tmp.path(),
        &BTreeMap::new(),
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
        tmp.path(),
        &BTreeMap::new(),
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
        "[package]\nname = \"app\"\nversion = \"1.0.0\"\n[dependencies]\ntls = { version = \"1.4.2\", freeze = true }\n",
        "pkg.toml",
    )
    .unwrap();
    let mut fdiags = Vec::new();
    let _ = collect_freezes(&bad, &[], "pkg.toml", &mut fdiags);
    assert!(fdiags.iter().any(|d| d.code == "E053"));

    let valid = parse_manifest(
        r##"
[package]
name = "app"
version = "1.0.0"

[[freeze]]
package = "tls@1"
version = "1.4.2"
reason = "FIPS-audited release; 1.4.3 pending review."
issue = "#412"
"##,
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
        "[package]\nname = \"app\"\nversion = \"1.0.0\"\n[[freeze]]\npackage = \"tls@1\"\nversion = \"1.4.2\"\nreason = \"Audited release.\"\n",
        "pkg.toml",
    )
    .unwrap();
    let mut ok_diags = Vec::new();
    let freezes = collect_freezes(&valid, &[], "pkg.toml", &mut ok_diags);
    let mut root = BTreeMap::new();
    root.insert("net".to_owned(), Version::parse("1.0.0").unwrap());
    let res = resolve_mvs("app", &root, &idx, &freezes, "pkg.toml");

    let tmp = tempdir().unwrap();
    let tls_dir = tmp.path().join("tls");
    fs::create_dir_all(&tls_dir).unwrap();
    fs::write(tls_dir.join("tls.prpl"), "export let ok = true\n").unwrap();
    let tls_hash = hash_tree_sha256(&tls_dir).unwrap();

    let lock = Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: ">=1.0, <2.0".to_owned(),
        root: vec![LockedRoot {
            name: "app".to_owned(),
            version: "1.0.0".to_owned(),
            api_sha256: "aa".repeat(32),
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
    assert_eq!(lock, Lockfile::from_toml(&toml_text, "prpl.lock").unwrap());
    assert_eq!(lock.sha256_hex().unwrap().len(), 64);

    let mut cached = BTreeMap::new();
    cached.insert("tls@1".to_owned(), tls_dir.as_path());
    assert!(verify_frozen_lockfile(&lock, &lock, &cached, "prpl.lock").is_empty());

    fs::write(tls_dir.join("tls.prpl"), "export let ok = false\n").unwrap();
    let tamper = verify_frozen_lockfile(&lock, &lock, &cached, "prpl.lock");
    assert!(
        tamper
            .iter()
            .any(|d| d.code == "E033" && d.message.contains("tree_sha256"))
    );

    let (upgraded, diff, up_diags) = upgrade_lockfile(&lock, &idx, &freezes, None, "prpl.lock");
    assert_eq!(diff.upgraded.len(), 1);
    assert_eq!(diff.kept_frozen.len(), 1);
    assert!(up_diags.iter().any(|d| d.code == "W004"));
    assert_eq!(diff_lockfiles(&lock, &upgraded).upgraded.len(), 1);
}

#[test]
fn auto_versioning_blocks_under_bumps_with_e051_and_supports_prerelease() {
    let d1 = tempdir().unwrap();
    fs::write(
        d1.path().join("lib.prpl"),
        "export fn charge(amount: int(0, 1000)): int { return amount }\n",
    )
    .unwrap();
    let m1 = parse_manifest(
        "[package]\nname = \"pay\"\nversion = \"1.2.0\"\n",
        "pkg.toml",
    )
    .unwrap();
    let s1 = extract_api_surface(&load_package(d1.path(), "pay", false).0, &m1);

    let d2 = tempdir().unwrap();
    fs::write(
        d2.path().join("lib.prpl"),
        "export fn charge(amount: int(0, 500)): int { return amount }\n",
    )
    .unwrap();
    let m2 = parse_manifest(
        "[package]\nname = \"pay\"\nversion = \"1.2.0\"\n[capabilities]\nnet = true\n",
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
fn auto_versioning_updates_manifest_ste_changelog_and_creates_git_tag() {
    let base = tempdir().unwrap();
    fs::write(
        base.path().join("lib.prpl"),
        "export fn charge(amount: int(0, 1000)): int { return amount }\n",
    )
    .unwrap();
    let m1 = parse_manifest(
        "[package]\nname = \"pay\"\nversion = \"1.2.0\"\n",
        "pkg.toml",
    )
    .unwrap();
    let s1 = extract_api_surface(&load_package(base.path(), "pay", false).0, &m1);

    let repo = tempdir().unwrap();
    git_cmd(repo.path(), &["init", "-q", "-b", "main"]);
    git_cmd(repo.path(), &["config", "user.email", "test@prpl.dev"]);
    git_cmd(repo.path(), &["config", "user.name", "PRPL Test"]);
    fs::write(
        repo.path().join("pkg.toml"),
        "[package]\nname = \"pay\"\nversion = \"1.2.0\"\n",
    )
    .unwrap();
    fs::write(
        repo.path().join("lib.prpl"),
        "export fn charge(amount: int(0, 1000)): int { return amount }\nexport fn refund(id: int): int { return id }\n",
    )
    .unwrap();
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
    apply_version_plan(repo.path(), &plan, "CHANGELOG.md", true, false).unwrap();

    let updated_toml = fs::read_to_string(repo.path().join("pkg.toml")).unwrap();
    assert!(updated_toml.contains("version = \"1.3.0\""));
    let changelog = fs::read_to_string(repo.path().join("CHANGELOG.md")).unwrap();
    assert!(changelog.contains("## v1.3.0"));
    for line in changelog.lines().filter(|l| l.starts_with("- ")) {
        assert!(check_plain_english_sentences(&line[2..]).is_ok());
    }
    let tags = git_cmd(repo.path(), &["tag", "--list"]);
    assert!(tags.lines().any(|t| t == "v1.3.0"));
}

#[test]
fn private_repo_rejects_embedded_credentials_and_invalid_auth() {
    use prpl_pkg::{
        ValidationContext, has_embedded_url_credentials, sanitize_url_for_storage,
        validate_manifest,
    };
    let bad_url = r#"
[package]
name = "app"
version = "1.0.0"

[dependencies]
priv = { git = "https://user:ghp_secret123@git.example.com/org/priv.git" }
"#;
    assert_eq!(
        parse_manifest(bad_url, "pkg.toml").unwrap_err().code,
        "E035"
    );

    let bad_auth = "[package]\nname = \"app\"\nversion = \"1.0.0\"\n[auth.corp]\ntoken_env = \"ghp_rawSecret\"\n";
    assert_eq!(
        parse_manifest(bad_auth, "pkg.toml").unwrap_err().code,
        "E035"
    );

    let bad_sec = parse_manifest(
        "[package]\nname = \"app\"\nversion = \"1.0.0\"\n[compliance]\nsecrets = \"off\"\nweak_crypto = \"warn\"\n",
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
    let repo = tempdir().unwrap();
    git_cmd(repo.path(), &["init", "-q"]);
    git_cmd(repo.path(), &["config", "user.email", "ci@prpl.dev"]);
    git_cmd(repo.path(), &["config", "user.name", "PRPL CI"]);
    fs::write(
        repo.path().join("pkg.toml"),
        "[package]\nname = \"privlib\"\nversion = \"1.0.0\"\nlicense = \"MIT\"\n",
    )
    .unwrap();
    fs::write(
        repo.path().join("lib.prpl"),
        "export fn answer(): int { return 42 }\n",
    )
    .unwrap();
    git_cmd(repo.path(), &["add", "."]);
    git_cmd(repo.path(), &["commit", "-q", "-m", "init"]);

    let cache = tempdir().unwrap();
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
        &BTreeMap::new(),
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
        &BTreeMap::new(),
        cache.path(),
        &offline_opts,
    )
    .unwrap();
    assert_eq!(cached.tree_sha256, fetched.tree_sha256);
}
