//! End-to-end integration test for real local Git dependency hydration:
//! fetching into `.prpl-cache`, recording exact commit SHA and `tree_sha256`
//! in `prpl.lock`, verifying `verify_frozen_lockfile` offline, and detecting
//! newly tagged releases after upstream updates.

use prpl_pkg::{
    Capabilities, FetchOptions, FetchedDep, FetchedSource, LOCKFILE_VERSION, LockedPackage,
    LockedRoot, LockedSource, Lockfile, MemoryContract, bundle_package_program, diff_lockfiles,
    fetch_dependency, fetch_dependency_with_options, hash_tree_sha256, load_manifest,
    verify_frozen_lockfile,
};
use prpl_syntax::ast::{Expr, Item, Stmt};
use prpl_syntax::parse;
use prpl_test_support::{GitRepoFixture, ManifestBuilder, ProgramFixture, TempWorkspace};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

fn git_head_sha(repo_dir: &Path) -> String {
    let out = Command::new("git")
        .current_dir(repo_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("invoke git rev-parse HEAD");
    assert!(
        out.status.success(),
        "git rev-parse HEAD failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn lockfile_for_fetched(identity: &str, version: &str, fetched: &FetchedDep) -> Lockfile {
    Lockfile {
        lockfile_version: LOCKFILE_VERSION,
        prpl_toolchain: ">=1.0, <2.0".to_owned(),
        root: vec![LockedRoot {
            name: "app".to_owned(),
            version: "1.0.0".to_owned(),
            api_sha256: "aa".repeat(32),
            source_sha256: None,
        }],
        package: vec![LockedPackage {
            identity: identity.to_owned(),
            version: version.to_owned(),
            owner: Some("Radoslav Sandov".to_owned()),
            license: Some("MIT".to_owned()),
            frozen: false,
            freeze_reason: None,
            source: LockedSource::from(&fetched.source),
            tree_sha256: fetched.tree_sha256.clone(),
            artifact_sha256: fetched.artifact_sha256.clone(),
            provenance: None,
            capabilities: Capabilities::default(),
            memory_contract: MemoryContract::default(),
            deps: vec![],
        }],
    }
}

#[test]
fn git_hydration_caches_locks_verifies_offline_and_detects_new_release() {
    let dep_repo = GitRepoFixture::init_package(
        "mathkit",
        "1.0.0",
        "v1.0.0",
        "export fn double(x: int): int { return x * 2 }\n",
    );
    let v1_commit = git_head_sha(dep_repo.path());

    let app_ws = TempWorkspace::new("git_hydration_e2e");
    app_ws.write_manifest(&ManifestBuilder::new("app", "1.0.0").dep_git(
        "mathkit",
        &dep_repo.file_url(),
        "release",
        "latest-stable",
    ));
    app_ws.write_prpl("main.prpl", &ProgramFixture::hello("hydrated"));

    let manifest = load_manifest(app_ws.path()).expect("load app manifest");
    let dep_spec = manifest.dependencies["mathkit"].detailed();
    let cache_dir = app_ws.path().join(".prpl-cache");

    // 1. Fetch real local git dependency into `.prpl-cache`.
    let fetched_v1 = fetch_dependency(
        "mathkit",
        &dep_spec,
        app_ws.path(),
        &BTreeMap::<String, String>::new(),
        &cache_dir,
    )
    .expect("fetch v1.0.0 into .prpl-cache");
    assert!(fetched_v1.root_dir.starts_with(&cache_dir));
    assert!(fetched_v1.root_dir.join("main.prpl").is_file());
    assert!(matches!(
        &fetched_v1.source,
        FetchedSource::Git { git, commit, release, .. }
            if git == &dep_repo.file_url()
                && commit == &v1_commit
                && release.as_deref() == Some("latest-stable")
    ));
    assert_eq!(
        fetched_v1.tree_sha256,
        hash_tree_sha256(&fetched_v1.root_dir).expect("hash cached v1 tree")
    );
    let cached_v1_manifest = load_manifest(&fetched_v1.root_dir).expect("cached v1 manifest");
    assert_eq!(
        cached_v1_manifest.package.as_ref().unwrap().version,
        "1.0.0"
    );

    // 2. Record exact commit SHA & `tree_sha256` in `prpl.lock` and roundtrip it.
    let lock_v1 = lockfile_for_fetched("mathkit@1", "1.0.0", &fetched_v1);
    let lock_v1_toml = lock_v1.to_canonical_toml().expect("render prpl.lock");
    app_ws.write_file(prpl_constants::LOCK_FILE, &lock_v1_toml);
    assert!(lock_v1_toml.contains(&v1_commit));
    assert!(lock_v1_toml.contains(&fetched_v1.tree_sha256));

    let reloaded_v1 =
        Lockfile::from_toml(&lock_v1_toml, prpl_constants::LOCK_FILE).expect("parse prpl.lock");
    assert_eq!(reloaded_v1, lock_v1);
    assert_eq!(
        reloaded_v1.package[0].source.commit.as_deref(),
        Some(v1_commit.as_str())
    );
    assert_eq!(reloaded_v1.package[0].tree_sha256, fetched_v1.tree_sha256);

    verify_offline_cache(
        &app_ws,
        &dep_spec,
        &cache_dir,
        &fetched_v1,
        &reloaded_v1,
        &v1_commit,
    );
    verify_upstream_upgrade(
        &app_ws,
        &dep_repo,
        &dep_spec,
        &cache_dir,
        &fetched_v1,
        &reloaded_v1,
        &v1_commit,
    );
}

fn verify_offline_cache(
    app_ws: &TempWorkspace,
    dep_spec: &prpl_pkg::DetailedDep,
    cache_dir: &Path,
    fetched_v1: &FetchedDep,
    reloaded_v1: &Lockfile,
    v1_commit: &str,
) {
    let offline_opts = FetchOptions {
        offline: true,
        ..FetchOptions::default()
    };
    let offline_v1 = fetch_dependency_with_options(
        "mathkit",
        dep_spec,
        app_ws.path(),
        &BTreeMap::<String, String>::new(),
        cache_dir,
        &offline_opts,
    )
    .expect("offline git cache hit");
    assert_eq!(offline_v1.tree_sha256, fetched_v1.tree_sha256);
    assert!(matches!(
        &offline_v1.source,
        FetchedSource::Git { commit, .. } if commit == v1_commit
    ));

    let mut cached_trees = BTreeMap::new();
    cached_trees.insert("mathkit@1".to_owned(), offline_v1.root_dir.as_path());
    let frozen_diags = verify_frozen_lockfile(
        reloaded_v1,
        reloaded_v1,
        &cached_trees,
        prpl_constants::LOCK_FILE,
    );
    assert!(
        frozen_diags.is_empty(),
        "expected clean offline frozen lockfile check, got: {frozen_diags:?}"
    );
}

fn verify_upstream_upgrade(
    app_ws: &TempWorkspace,
    dep_repo: &GitRepoFixture,
    dep_spec: &prpl_pkg::DetailedDep,
    cache_dir: &Path,
    fetched_v1: &FetchedDep,
    reloaded_v1: &Lockfile,
    v1_commit: &str,
) {
    dep_repo.release_update(
        "1.1.0",
        "v1.1.0",
        "mathkit",
        "export fn double(x: int): int { return x * 2 }\nexport fn triple(x: int): int { return x * 3 }\n",
    );
    let v2_commit = git_head_sha(dep_repo.path());
    assert_ne!(v1_commit, v2_commit);

    let fetched_v2 = fetch_dependency(
        "mathkit",
        dep_spec,
        app_ws.path(),
        &BTreeMap::<String, String>::new(),
        cache_dir,
    )
    .expect("fetch newly tagged v1.1.0");
    assert!(matches!(
        &fetched_v2.source,
        FetchedSource::Git { commit, .. } if commit == &v2_commit
    ));
    assert_ne!(fetched_v2.tree_sha256, fetched_v1.tree_sha256);
    let cached_v2_manifest = load_manifest(&fetched_v2.root_dir).expect("cached v2 manifest");
    assert_eq!(
        cached_v2_manifest.package.as_ref().unwrap().version,
        "1.1.0"
    );

    let mut updated_trees = BTreeMap::new();
    updated_trees.insert("mathkit@1".to_owned(), fetched_v2.root_dir.as_path());
    let drift_diags = verify_frozen_lockfile(
        reloaded_v1,
        reloaded_v1,
        &updated_trees,
        prpl_constants::LOCK_FILE,
    );
    assert!(
        drift_diags
            .iter()
            .any(|d| d.code == "E033" && d.message.contains("tree_sha256")),
        "expected E033 drift diagnostic, got: {drift_diags:?}"
    );

    let lock_v2 = lockfile_for_fetched("mathkit@1", "1.1.0", &fetched_v2);
    let diff = diff_lockfiles(reloaded_v1, &lock_v2);
    assert_eq!(
        diff.upgraded,
        vec![(
            "mathkit@1".to_owned(),
            "1.0.0".to_owned(),
            "1.1.0".to_owned()
        )]
    );
    assert!(
        verify_frozen_lockfile(
            &lock_v2,
            &lock_v2,
            &updated_trees,
            prpl_constants::LOCK_FILE
        )
        .is_empty()
    );
}

#[test]
fn bundle_auto_hydrates_git_dependency_and_exports_functions() {
    const CASE: &str = "TEST_GIT_CACHE_CASE";
    if let Ok(case) = std::env::var(CASE) {
        verify_bundled_git_dependency(case == "custom");
        return;
    }
    for case in ["default", "custom"] {
        let scratch = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args([
                "--exact",
                "bundle_auto_hydrates_git_dependency_and_exports_functions",
            ])
            .current_dir(scratch.path())
            .env(CASE, case)
            .env_remove(prpl_constants::CACHE_DIR_ENV)
            .env_remove(prpl_constants::env::OFFLINE);
        if case == "custom" {
            child.env(prpl_constants::CACHE_DIR_ENV, scratch.path().join("custom"));
        }
        let output = child.output().unwrap();
        assert!(
            output.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

fn verify_bundled_git_dependency(custom_cache: bool) {
    let vecmath_repo = GitRepoFixture::init_package(
        "vecmath",
        "1.0.0",
        "v1.0.0",
        "export fn dot2(a: int, b: int): int { return a * b }\n",
    );

    let app_ws = TempWorkspace::new("bundle_git_hydration_e2e");
    app_ws.write_manifest(&ManifestBuilder::new("app", "1.0.0").dep_git(
        "vecmath",
        &vecmath_repo.file_url(),
        "tag",
        "v1.0.0",
    ));
    let main_src = "use `vecmath`\n\nfn main(): int {\n    return vecmath.dot2(6, 7)\n}\n";
    let entry_path = app_ws.write_prpl("main.prpl", main_src);

    let default_cache = app_ws.path().join(".prpl-cache");
    let cache_dir = if custom_cache {
        std::env::current_dir().unwrap().join("custom")
    } else {
        default_cache.clone()
    };
    assert!(
        !cache_dir.exists(),
        "cache directory must not be pre-populated before bundling"
    );

    let parsed = parse(main_src, "main.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);

    let bundled = bundle_package_program(&parsed.program, app_ws.path(), Some(&entry_path));

    assert_eq!(default_cache.exists(), !custom_cache);
    assert!(
        cache_dir.is_dir(),
        "missing cache at {}",
        cache_dir.display()
    );
    let has_git_checkout = fs::read_dir(&cache_dir)
        .expect("read .prpl-cache")
        .flatten()
        .any(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            name.starts_with("git_vecmath_") && entry.path().join("main.prpl").is_file()
        });
    assert!(
        has_git_checkout,
        "expected hydrated git_vecmath_* checkout inside {}",
        cache_dir.display()
    );

    // Verify `vecmath`'s exported `dot2` function is emitted into the bundled Program.
    let dot2_fn = bundled
        .items
        .iter()
        .find_map(|item| match item {
            Item::FnDecl(fd) if fd.name.ends_with("dot2") => Some(fd),
            _ => None,
        })
        .expect("expected bundled Program to contain hydrated dot2 FnDecl");
    assert_eq!(dot2_fn.params.len(), 2);

    // Verify `main` now calls the rewritten bundled `dot2` identifier directly.
    let main_fn = bundled
        .items
        .iter()
        .find_map(|item| match item {
            Item::FnDecl(fd) if fd.name == "main" => Some(fd),
            _ => None,
        })
        .expect("expected bundled Program to contain main FnDecl");
    let rewritten_callee = main_fn.body.stmts.iter().find_map(|stmt| match stmt {
        Stmt::Return {
            value: Some(Expr::Call { callee, args, .. }),
            ..
        } if args.len() == 2 => match callee.as_ref() {
            Expr::Ident { name, .. } => Some(name.clone()),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(
        rewritten_callee.as_deref(),
        Some(dot2_fn.name.as_str()),
        "expected vecmath.dot2(6, 7) to be rewritten to call {}",
        dot2_fn.name
    );
}

#[test]
fn bundle_auto_hydrates_registry_dep_and_degrades_cleanly_on_missing_git() {
    // 1. Registry dependency declared via `[registries]` (and rewritten via `[mirrors]`).
    let reg_ws = TempWorkspace::new("bundle_registry_root");
    let pkg_root = reg_ws.path().join("scaler/1.2.0");
    fs::create_dir_all(&pkg_root).expect("create local registry package dir");
    fs::write(
        pkg_root.join("pkg.toml"),
        ManifestBuilder::new("scaler", "1.2.0").build_toml(),
    )
    .expect("write registry pkg.toml");
    fs::write(
        pkg_root.join("main.prpl"),
        "export fn scale(x: int): int { return x * 10 }\n",
    )
    .expect("write registry main.prpl");

    let app_ws = TempWorkspace::new("bundle_registry_app");
    let manifest_toml = ManifestBuilder::new("app", "1.0.0")
        .raw_section("[dependencies]\nscaler = { version = \"1.2.0\", registry = \"corp\" }")
        .raw_section("[registries]\ncorp = \"https://registry.invalid/prpl\"")
        .raw_section(&format!(
            "[mirrors]\n\"https://registry.invalid/prpl\" = \"{}\"",
            reg_ws.path().display()
        ))
        .build_toml();
    app_ws.write_file("pkg.toml", &manifest_toml);
    let src = "use `scaler`\n\nfn main(): int {\n    return scaler.scale(4)\n}\n";
    let entry_path = app_ws.write_prpl("main.prpl", src);

    let parsed = parse(src, "main.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let bundled = bundle_package_program(&parsed.program, app_ws.path(), Some(&entry_path));
    assert!(
        bundled
            .items
            .iter()
            .any(|it| matches!(it, Item::FnDecl(fd) if fd.name.ends_with("scale"))),
        "expected mirrored [registries] dependency function `scale` in bundled Program"
    );

    // 2. Unreachable git repository degrades cleanly without panicking.
    let broken_ws = TempWorkspace::new("bundle_unreachable_git");
    broken_ws.write_manifest(&ManifestBuilder::new("broken", "1.0.0").dep_git(
        "ghost",
        "file:///nonexistent/prpl_missing_git_repo",
        "tag",
        "v1.0.0",
    ));
    let broken_src = "use `ghost`\n\nfn main(): int {\n    return 0\n}\n";
    let broken_entry = broken_ws.write_prpl("main.prpl", broken_src);
    let broken_parsed = parse(broken_src, "main.prpl");
    let broken_bundled = bundle_package_program(
        &broken_parsed.program,
        broken_ws.path(),
        Some(&broken_entry),
    );
    assert!(
        broken_bundled
            .items
            .iter()
            .any(|it| matches!(it, Item::FnDecl(fd) if fd.name == "main")),
        "expected graceful degradation preserving main FnDecl on unreachable git dep"
    );
}
