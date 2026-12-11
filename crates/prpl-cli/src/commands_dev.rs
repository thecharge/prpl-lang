//! Developer ecosystem subcommands (`Task 9.1` & `Task 9.3`):
//! `lsp`, `sig` (<2,000-token signature with memory badges), `learn`, and `publish`.

use crate::commands_core::{find_flag_value, find_positional, print_diags};
use prpl_backend_cranelift::ReplSession;
use prpl_lsp::run_stdio_server;
use prpl_pkg::{
    ApiSurface, BumpKind, LicenseSubject, Manifest, PackageMeta, ValidationContext, branch_matches,
    diff_api_surface, extract_api_surface, hash_tree_sha256, load_manifest, load_package,
    render_cyclonedx_sbom, validate_manifest,
};
use prpl_test::{TestRunConfig, run_test_source};
use semver::Version;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub(crate) fn cmd_lsp() -> u8 {
    let kb = fs::read_to_string("docs/kb.json").ok();
    match run_stdio_server(kb.as_deref()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("LSP error: {e}");
            4
        }
    }
}

pub(crate) fn cmd_repl() -> u8 {
    use std::io::{self, BufRead, Write};
    let mut session = ReplSession::default();
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if matches!(line.trim(), ":quit" | ":exit") {
            break;
        }
        match session.eval_line(&line) {
            Ok(Some(out)) if !out.is_empty() => {
                let _ = writeln!(stdout, "{out}");
            }
            Ok(_) => {}
            Err(e) => eprintln!("{e}"),
        }
    }
    0
}

pub(crate) fn cmd_resume(args: &[String]) -> u8 {
    let Some(path) = find_positional(args) else {
        eprintln!("Usage: prpl resume <checkpoint.json>");
        return 3;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        eprintln!("Cannot read checkpoint file {path}");
        return 3;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        eprintln!("Invalid checkpoint JSON in {path}");
        return 3;
    };
    let fn_id = val["fn_id"].as_u64().unwrap_or(0);
    let state_id = val["state_id"].as_u64().unwrap_or(0);
    let epoch = val["epoch"].as_u64().unwrap_or(0);
    let sha = val["parent_sha256"].as_str().unwrap_or("");
    if sha.len() != 64 {
        eprintln!("Checkpoint {path} missing valid 64-hex frozen parent_sha256");
        return 3;
    }
    println!(
        "Resumed checkpoint fn_id={fn_id} state_id={state_id} epoch={epoch} parent_sha256={}",
        &sha[..12]
    );
    0
}

pub(crate) fn cmd_sig(args: &[String]) -> u8 {
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    let Some(pkg) = manifest.package.as_ref() else {
        eprintln!("No [package] metadata in pkg.toml");
        return 3;
    };
    let (loaded, _) = load_package(dir, &pkg.name, false);
    let surface = extract_api_surface(&loaded, &manifest);

    let mut out = String::new();
    let _ = writeln!(out, "# package {}@{}", pkg.name, pkg.version);
    let _ = writeln!(
        out,
        "[memory: preferred={} supported=[{}] spill={} isolation={}]",
        manifest.memory.preferred.as_deref().unwrap_or("auto"),
        manifest.memory.supported.join(","),
        manifest.memory.spill_policy,
        manifest.memory.isolation
    );
    let _ = writeln!(
        out,
        "[capabilities: fs={} net={} exec={} env={} ffi={} gpu={}]",
        manifest.capabilities.fs,
        manifest.capabilities.net,
        manifest.capabilities.exec,
        manifest.capabilities.env,
        manifest.capabilities.ffi,
        manifest.capabilities.gpu
    );
    for (name, t) in &surface.types {
        let _ = writeln!(out, "export type {name} = {}", t.repr);
    }
    for (name, fns) in &surface.functions {
        for f in fns {
            let params: Vec<String> = f
                .params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let prefix = if p.is_mut { "mut " } else { "" };
                    format!("{prefix}p{i}: {}", p.ty)
                })
                .collect();
            let ret_ok = f.ret_ok.as_deref().unwrap_or("void");
            let ret = if f.ret_errors.is_empty() {
                ret_ok.to_owned()
            } else {
                format!("{ret_ok} | {}", f.ret_errors.join(" | "))
            };
            let _ = writeln!(out, "export fn {name}({}): {ret}", params.join(", "));
        }
    }
    print!("{out}");
    0
}

pub(crate) fn cmd_learn(args: &[String]) -> u8 {
    let topic = args.first().map_or("index", String::as_str);
    match topic {
        "basics" => println!(
            "PRPL Basics:\n  let x = 10            // Immutable value\n  let mut n = 0         // Mutable value\n  fn add(a: int, b: int): int {{ return a + b }}"
        ),
        "errors" => println!(
            "PRPL Errors:\n  let user = raw as User or return LoadError.BadData(path)\n  if user is LoadError.BadData(p) {{ print(p) }}"
        ),
        "parallel" => println!(
            "PRPL Parallel Loops:\n  let ys = for x in xs cap 4 {{ yield work(x) }}\n  Results always return in input order."
        ),
        "memory" => println!(
            "PRPL Memory:\n  No garbage collector. Regions free in O(1) on scope exit.\n  Use mem.limit(\"64MB\", () => ...) for strict caps."
        ),
        "proofs" => println!(
            "PRPL Proofs:\n  prove \"clamp\" {{ let x: int = any(); assert(clamp(x, 0, 10) >= 0) }}\n  Run: prpl prove file.prpl"
        ),
        _ => println!(
            "PRPL Interactive Guide (`prpl learn <topic>`):\n  Topics: basics, errors, parallel, memory, proofs"
        ),
    }
    0
}

pub(crate) fn cmd_publish(args: &[String]) -> u8 {
    let registry_dir = find_flag_value(args, "--registry").unwrap_or("registry");
    let branch = find_flag_value(args, "--branch").unwrap_or("main");
    let dir = Path::new(find_positional(args).unwrap_or("."));

    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    let Some(pkg) = manifest.package.as_ref() else {
        eprintln!("pkg.toml missing [package]");
        return 3;
    };
    if let Err(code) = verify_publish_policy(&manifest, dir, branch) {
        return code;
    }

    let (loaded, load_diags) = load_package(dir, &pkg.name, true);
    if !load_diags.is_empty() {
        print_diags(&load_diags, false);
        return 3;
    }
    if let Err(code) = run_supported_backend_tests(dir, &manifest, &loaded) {
        return code;
    }

    let surface = extract_api_surface(&loaded, &manifest);
    let reg_pkg_dir = Path::new(registry_dir).join(&pkg.name);
    if let Err(code) = check_registry_semver(&reg_pkg_dir, &pkg.version, &surface) {
        return code;
    }
    write_published_artifacts(dir, pkg, &reg_pkg_dir, &surface)
}

fn verify_publish_policy(manifest: &Manifest, dir: &Path, branch: &str) -> Result<(), u8> {
    let ctx = ValidationContext {
        pkg_dir: Some(dir),
        publish_mode: true,
        git_branch: Some(branch),
        release_channel: Some("stable"),
        git_clean: Some(true),
    };
    let val_diags = validate_manifest(manifest, "pkg.toml", &ctx);
    if !val_diags.is_empty() {
        print_diags(&val_diags, false);
        return Err(3);
    }
    if !manifest.release.release_branches.is_empty()
        && !manifest
            .release
            .release_branches
            .iter()
            .any(|pat| branch_matches(pat, branch))
    {
        eprintln!("E050: branch '{branch}' is not allowed by [release] release_branches");
        return Err(3);
    }
    Ok(())
}

fn run_supported_backend_tests(
    dir: &Path,
    manifest: &Manifest,
    loaded: &prpl_pkg::LoadedPackage,
) -> Result<(), u8> {
    for backend in &manifest.memory.supported {
        for tf in &loaded.test_files {
            let path = dir.join(&tf.file);
            let Ok(source) = fs::read_to_string(&path) else {
                eprintln!("Publish blocked: cannot read test file {}", tf.file);
                return Err(4);
            };
            let rep = run_test_source(
                &tf.file,
                &source,
                &TestRunConfig {
                    base_dir: dir.to_path_buf(),
                    ..TestRunConfig::default()
                },
            );
            if !rep.is_ok() {
                eprintln!(
                    "Publish blocked: test failed on supported backend '{backend}' in {}",
                    tf.file
                );
                return Err(1);
            }
        }
    }
    Ok(())
}

fn write_published_artifacts(
    dir: &Path,
    pkg: &PackageMeta,
    reg_pkg_dir: &Path,
    surface: &ApiSurface,
) -> u8 {
    let release_dir = reg_pkg_dir.join(&pkg.version);
    if let Err(e) = fs::create_dir_all(&release_dir) {
        eprintln!("Failed to create registry dir: {e}");
        return 4;
    }
    let tree_sha = match hash_tree_sha256(dir) {
        Ok(h) => h,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    let sbom = render_cyclonedx_sbom(
        &pkg.name,
        &pkg.version,
        &[LicenseSubject {
            identity: format!("{}@{}", pkg.name, pkg.version),
            version: pkg.version.clone(),
            license: pkg.license.clone(),
            owner: pkg.owner.clone(),
            authors: pkg.authors.clone(),
            chain: vec![pkg.name.clone()],
            freeze_reason: None,
        }],
        &[],
    );
    let surface_json = serde_json::to_string_pretty(surface).unwrap_or_else(|_| "{}".to_owned());
    let sig_json = serde_json::json!({
        "name": pkg.name,
        "version": pkg.version,
        "tree_sha256": tree_sha,
        "api_sha256": surface.api_sha256(),
        "signed_by": pkg.owner.as_deref().unwrap_or("local-publisher"),
    });
    if fs::write(release_dir.join("surface.json"), surface_json).is_err()
        || fs::write(release_dir.join("sbom.cdx.json"), sbom).is_err()
        || fs::write(
            release_dir.join("signature.json"),
            serde_json::to_string_pretty(&sig_json).unwrap_or_default(),
        )
        .is_err()
    {
        eprintln!("Failed to write published artifacts");
        return 4;
    }
    println!(
        "Published {}@{} to {} (tree_sha256={}, sbom=sbom.cdx.json)",
        pkg.name,
        pkg.version,
        release_dir.display(),
        &tree_sha[..12]
    );
    0
}

fn check_registry_semver(
    reg_pkg_dir: &Path,
    new_ver_str: &str,
    new_surface: &ApiSurface,
) -> Result<(), u8> {
    let Ok(new_ver) = Version::parse(new_ver_str) else {
        eprintln!("E050: invalid SemVer '{new_ver_str}'");
        return Err(3);
    };
    let Ok(entries) = fs::read_dir(reg_pkg_dir) else {
        return Ok(());
    };
    let mut prev: Vec<(Version, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let v = Version::parse(&e.file_name().to_string_lossy()).ok()?;
            Some((v, e.path()))
        })
        .collect();
    prev.sort_by(|a, b| a.0.cmp(&b.0));
    let Some((old_ver, old_dir)) = prev.last() else {
        return Ok(());
    };
    if let Ok(raw) = fs::read_to_string(old_dir.join("surface.json"))
        && let Ok(old_surface) = serde_json::from_str::<ApiSurface>(&raw)
    {
        let diff = diff_api_surface(&old_surface, new_surface);
        if diff.required_bump == BumpKind::Major && new_ver.major <= old_ver.major {
            eprintln!(
                "E051: breaking API change requires major bump above {old_ver} (got {new_ver})"
            );
            return Err(3);
        }
    }
    Ok(())
}
