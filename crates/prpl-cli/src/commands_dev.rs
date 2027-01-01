//! Developer ecosystem subcommands (`Task 9.1` & `Task 9.3`):
//! `lsp`, `sig` (<2,000-token signature with memory badges), `learn`, and `publish`.

use crate::commands_core::{find_flag_value, find_positional, print_diags};
use prpl_backend_cranelift::ReplSession;
use prpl_diag::cli_message;
#[cfg(feature = "lsp")]
use prpl_lsp::{run_dap_stdio_server, run_stdio_server};
use prpl_pkg::{
    ApiSurface, BumpKind, Manifest, PackageMeta, ValidationContext, branch_matches,
    diff_api_surface, extract_api_surface, hash_tree_sha256, load_manifest, load_package,
    render_cyclonedx_sbom, validate_manifest,
};
use prpl_test::{TestRunConfig, run_test_source};
use semver::Version;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

#[cfg(feature = "lsp")]
pub(crate) fn cmd_lsp() -> u8 {
    // The executable ships its own verified catalog, independent of the project directory.
    match run_stdio_server(None) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!(cli_message!(lsp_error), e);
            4
        }
    }
}

#[cfg(not(feature = "lsp"))]
pub(crate) fn cmd_lsp() -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "LSP server is not enabled in this build (rebuild with `--features lsp` or default features)"
    );
    3
}

#[cfg(feature = "lsp")]
pub(crate) fn cmd_dap() -> u8 {
    match run_dap_stdio_server() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!(cli_message!(dap_error), e);
            4
        }
    }
}

#[cfg(not(feature = "lsp"))]
pub(crate) fn cmd_dap() -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "DAP server is not enabled in this build (rebuild with `--features lsp` or default features)"
    );
    3
}

pub(crate) fn cmd_repl() -> u8 {
    use std::io::{self, BufRead, IsTerminal, Write};
    let mut session = ReplSession::default();
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let interactive = stdin.is_terminal();
    if interactive {
        let _ = writeln!(
            stdout,
            "PRPL {} REPL — VM interpreter (type :help for commands, :quit to exit)",
            env!("CARGO_PKG_VERSION")
        );
    }
    let mut locked = stdin.lock();
    let mut line = String::new();
    loop {
        if interactive {
            let prompt = if session.is_multiline() {
                "...   "
            } else {
                "prpl> "
            };
            let _ = write!(stdout, "{prompt}");
            let _ = stdout.flush();
        }
        line.clear();
        match locked.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed_eol = line.trim_end_matches(['\r', '\n']);
        if !session.is_multiline() && matches!(trimmed_eol.trim(), ":quit" | ":exit") {
            break;
        }
        match session.eval_line(trimmed_eol) {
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
    crate::checkpoint::cmd_resume(args)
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
        eprintln!(cli_message!(missing_metadata));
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

pub(crate) const LEARN_TOPICS: &[(&str, &str, &str)] = &[
    (
        "basics",
        "PRPL Basics: Level 1 immutable bindings, explicit `mut`, and zero semicolons",
        "let x = 10\nlet mut n = 0\nfn add(a: int, b: int): int {\n    return a + b\n}\nprint(add(x, n))\n",
    ),
    (
        "errors",
        "PRPL Errors: explicit `T or E` results and Level 1 `enum` + `if ... is`",
        "enum LoadError { BadData(text) }\nfn load(ok: bool): int or LoadError {\n    if !ok {\n        return LoadError.BadData(`bad`)\n    }\n    return 42\n}\nlet val = load(true) or 0\nprint(val)\n",
    ),
    (
        "parallel",
        "PRPL Parallel Loops: `cap` bounds concurrency while keeping results in input order",
        "fn work(x: int): int {\n    return x * 2\n}\nlet ys = for x in 1..=4 cap 2 {\n    yield work(x)\n}\nprint(ys)\n",
    ),
    (
        "memory",
        "PRPL Memory: zero GC, O(1) region exit, and unit-typed `mem.limit` trailing blocks",
        "use `std/mem`\nlet res = mem.limit(64<MB>) {\n    return [1, 2, 3]\n}\nprint(res)\n",
    ),
    (
        "proofs",
        "PRPL Proofs: static SMT verification via vendored Z3 / cvc5 (`prpl prove file.prpl`)",
        "fn clamp_pos(x: int): int {\n    if x < 0 {\n        return 0\n    }\n    return x\n}\nprove `clamp_non_negative` {\n    let x: int = any()\n    assert(clamp_pos(x) >= 0, `result is non-negative`)\n}\n",
    ),
];

fn write_starter_file(path: &Path, contents: &[u8], force: bool) -> io::Result<()> {
    use std::io::Write as _;
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let permissions = fs::symlink_metadata(path)
            .ok()
            .filter(fs::Metadata::is_file)
            .map_or_else(|| fs::Permissions::from_mode(0o666), |m| m.permissions());
        builder.permissions(permissions);
    }
    let mut file = builder.tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(contents)?;
    if force {
        file.persist(path)?;
    } else {
        file.persist_noclobber(path)?;
    }
    Ok(())
}

pub(crate) fn cmd_init(args: &[String]) -> u8 {
    let force = args.iter().any(|a| a == "--force" || a == "-f");
    let target = find_positional(args).unwrap_or(".");
    let dir = Path::new(target);
    let pkg_name = prpl_config::starter::package_name(dir);
    let files = prpl_config::starter::files(&pkg_name);
    for (name, _) in &files {
        let destination = dir.join(name);
        if let Ok(metadata) = destination.symlink_metadata()
            && (!force || !metadata.is_file())
        {
            eprintln!(cli_message!(overwrite_manifest), destination.display());
            return 3;
        }
    }
    if let Err(e) = fs::create_dir_all(dir) {
        eprintln!(cli_message!(create_path), dir.display(), e);
        return 3;
    }
    for (rel, body) in files {
        if let Err(e) = write_starter_file(&dir.join(rel), body.as_bytes(), force) {
            eprintln!(cli_message!(cannot_write), rel, e);
            return 3;
        }
    }
    println!(
        cli_message!(initialized_project),
        pkg_name,
        dir.display(),
        dir.display(),
        dir.display()
    );
    0
}

pub(crate) fn cmd_learn(args: &[String]) -> u8 {
    let topic = args.first().map_or("index", String::as_str);
    if let Some((_, header, snippet)) = LEARN_TOPICS.iter().find(|(t, _, _)| *t == topic) {
        println!("{header}");
        for line in snippet.lines() {
            println!("  {line}");
        }
    } else {
        println!(
            "PRPL Interactive Guide (`prpl learn <topic>`):\n  Topics: basics, errors, parallel, memory, proofs"
        );
    }
    0
}

pub(crate) fn cmd_publish(args: &[String]) -> u8 {
    let registry_dir = find_flag_value(args, "--registry").unwrap_or("registry");
    let dir = Path::new(find_positional(args).unwrap_or("."));
    let detected_branch = detect_git_branch(dir);
    let branch = find_flag_value(args, "--branch")
        .or(detected_branch.as_deref())
        .unwrap_or("main");
    let require_signature = args.iter().any(|a| a == "--require-signature");
    let allow_dirty = args.iter().any(|a| a == "--allow-dirty");

    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], false);
            return 3;
        }
    };
    let Some(pkg) = manifest.package.as_ref() else {
        eprintln!(cli_message!(missing_package));
        return 3;
    };
    if !is_safe_pkg_name(&pkg.name) {
        eprintln!(cli_message!(invalid_package), pkg.name);
        return 3;
    }
    if let Err(code) = verify_publish_policy(&manifest, dir, branch, allow_dirty) {
        return code;
    }

    match stage_publication(
        dir,
        &manifest,
        pkg,
        &Path::new(registry_dir).join(&pkg.name),
        require_signature,
    ) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!(cli_message!(publish_error), e);
            3
        }
    }
}

fn is_safe_pkg_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn detect_git_branch(dir: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args([
            "-C",
            &dir.display().to_string(),
            "rev-parse",
            "--abbrev-ref",
            "HEAD",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn check_git_clean(dir: &Path) -> bool {
    let in_repo = std::process::Command::new("git")
        .args([
            "-C",
            &dir.display().to_string(),
            "rev-parse",
            "--is-inside-work-tree",
        ])
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true");
    if !in_repo {
        return true;
    }
    std::process::Command::new("git")
        .args(["-C", &dir.display().to_string(), "status", "--porcelain"])
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && o.stdout.is_empty())
}

fn verify_publish_policy(
    manifest: &Manifest,
    dir: &Path,
    branch: &str,
    allow_dirty: bool,
) -> Result<(), u8> {
    let mut diagnostics = Vec::new();
    let (cluster, _) = crate::commands_core::load_dir_cluster_and_compliance(dir, &mut diagnostics);
    if let Some(pkg) = &manifest.package {
        diagnostics.extend(prpl_pkg::check_memory_compatibility(
            &pkg.name,
            &manifest.memory,
            &cluster.to_app_memory_config(Vec::new()),
            prpl_constants::MANIFEST_FILE,
        ));
    }
    if diagnostics
        .iter()
        .any(|d| d.severity == prpl_diag::Severity::Error)
    {
        print_diags(&diagnostics, false);
        return Err(3);
    }
    let git_clean = check_git_clean(dir);
    let ctx = ValidationContext {
        pkg_dir: Some(dir),
        publish_mode: true,
        git_branch: Some(branch),
        release_channel: Some("stable"),
        git_clean: Some(git_clean),
    };
    let val_diags = validate_manifest(manifest, "pkg.toml", &ctx);
    if !val_diags.is_empty() {
        print_diags(&val_diags, false);
        return Err(3);
    }
    if !git_clean && !allow_dirty {
        eprintln!(cli_message!(dirty_publish));
        return Err(3);
    }
    if !manifest.release.release_branches.is_empty()
        && !manifest
            .release
            .release_branches
            .iter()
            .any(|pat| branch_matches(pat, branch))
    {
        eprintln!(cli_message!(release_branch), branch);
        return Err(3);
    }
    Ok(())
}

fn run_supported_backend_tests(
    dir: &Path,
    manifest: &Manifest,
    loaded: &prpl_pkg::LoadedPackage,
) -> Result<(), u8> {
    let concrete: Vec<Option<String>> = manifest
        .memory
        .supported
        .iter()
        .filter(|b| b.as_str() != "auto")
        .cloned()
        .map(Some)
        .collect();
    let targets: Vec<Option<String>> = if concrete.is_empty() {
        vec![None]
    } else {
        concrete
    };
    for backend in &targets {
        let label = backend.as_deref().unwrap_or("default");
        let mem_budget = (backend.as_deref() == Some("fixed_slab")).then_some(64 * 1024);
        for tf in &loaded.test_files {
            let path = dir.join(&tf.file);
            let Ok(source) = fs::read_to_string(&path) else {
                eprintln!(cli_message!(publish_test_read), tf.file);
                return Err(4);
            };
            let rep = run_test_source(
                &tf.file,
                &source,
                &TestRunConfig {
                    base_dir: dir.to_path_buf(),
                    memory_backend: backend.clone(),
                    global_mem_budget: mem_budget,
                    ..TestRunConfig::default()
                },
            );
            if !rep.is_ok() {
                eprintln!(cli_message!(publish_test_failure), label, tf.file);
                return Err(1);
            }
        }
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    let mut out = String::with_capacity(64);
    for b in h.finalize() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let mut out = String::with_capacity(64);
    for b in outer.finalize() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

// The loader accepts root-level sources. Never pass the working tree to tar.
fn stage_sources(dir: &Path, pkg: &PackageMeta, dest: &Path) -> io::Result<Vec<String>> {
    let mut names = std::collections::BTreeSet::new();
    if let Some(include) = &pkg.include {
        names.extend(include.iter().cloned());
    } else {
        for entry in fs::read_dir(dir)? {
            let name = entry?
                .file_name()
                .into_string()
                .map_err(|_| io::Error::other(prpl_diag::error_text!(invalid_utf8_filename)))?;
            if matches!(
                Path::new(&name).extension().and_then(|s| s.to_str()),
                Some("prpl")
            ) || matches!(name.as_str(), "LICENSE" | "README.md" | "prpl.lock")
            {
                names.insert(name);
            }
        }
    }
    names.extend(pkg.license_file.iter().chain(&pkg.readme).cloned());
    for name in &pkg.exclude {
        names.remove(name);
    }
    names.insert("pkg.toml".into());
    let in_worktree = std::process::Command::new("git")
        .current_dir(dir)
        .args(["rev-parse", "--show-toplevel"])
        .env_remove(prpl_constants::env::SIGNING_KEY)
        .output()?
        .status
        .success();
    let mut files = Vec::new();
    for name in names {
        copy_publish_file(dir, dest, &name, in_worktree)?;
        files.push(format!("./{name}"));
    }
    Ok(files)
}

fn copy_publish_file(dir: &Path, dest: &Path, name: &str, in_worktree: bool) -> io::Result<()> {
    let path = dir.join(name);
    let allowed = matches!(name, "pkg.toml" | "prpl.lock" | "LICENSE")
        || matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("prpl" | "md" | "txt" | "csv" | "json")
        );
    if !allowed
        || name.starts_with(['.', '-'])
        || name.contains(['/', '\\'])
        || !path.symlink_metadata()?.is_file()
    {
        return Err(io::Error::other(format!(
            prpl_diag::error_text!(unsafe_package_file),
            name
        )));
    }
    if in_worktree {
        let status = std::process::Command::new("git")
            .current_dir(dir)
            .args(["check-ignore", "--no-index", "-q", "--", name])
            .env_remove(prpl_constants::env::SIGNING_KEY)
            .output()?
            .status;
        match status.code() {
            Some(1) => (),
            Some(0) => {
                return Err(io::Error::other(format!(
                    prpl_diag::error_text!(ignored_package_file),
                    name
                )));
            }
            _ => {
                return Err(io::Error::other(prpl_diag::error_text!(
                    check_ignored_files
                )));
            }
        }
    }
    let contents = fs::read_to_string(path)?;
    if contents.contains('\0') {
        return Err(io::Error::other(prpl_diag::error_text!(
            binary_package_file
        )));
    }
    fs::write(dest.join(name), contents)
}

fn stage_publication(
    dir: &Path,
    manifest: &Manifest,
    pkg: &PackageMeta,
    reg_pkg_dir: &Path,
    require_signature: bool,
) -> io::Result<()> {
    let signing_key = std::env::var(prpl_constants::env::SIGNING_KEY)
        .ok()
        .filter(|k| !k.is_empty());
    if require_signature && signing_key.is_none() {
        return Err(io::Error::other(prpl_diag::error_text!(
            signature_key_missing
        )));
    }
    Version::parse(&pkg.version).map_err(io::Error::other)?;
    let final_dir = reg_pkg_dir.join(&pkg.version);
    if final_dir.try_exists()? {
        return Err(io::Error::other(prpl_diag::error_text!(version_published)));
    }
    let source = tempfile::tempdir()?;
    let files = stage_sources(dir, pkg, source.path())?;
    let loaded = verify_staged_package(source.path(), manifest, pkg)?;
    let surface = extract_api_surface(&loaded, manifest);
    check_registry_semver(reg_pkg_dir, &pkg.version, &surface)
        .map_err(|_| io::Error::other(prpl_diag::error_text!(invalid_version_bump)))?;
    fs::create_dir_all(reg_pkg_dir)?;
    // A competing successful rename installs a nonempty directory, which rename cannot replace.
    let pending = tempfile::tempdir_in(reg_pkg_dir)?;
    write_published_artifacts(
        dir,
        manifest,
        pkg,
        pending.path(),
        &surface,
        (source.path(), &files),
        signing_key,
    )?;
    fs::rename(pending.path(), &final_dir)?;
    println!(
        "Published {}@{} to {}",
        pkg.name,
        pkg.version,
        final_dir.display()
    );
    Ok(())
}

fn verify_staged_package(
    source: &Path,
    manifest: &Manifest,
    pkg: &PackageMeta,
) -> io::Result<prpl_pkg::LoadedPackage> {
    let before = hash_tree_sha256(source)
        .map_err(|_| io::Error::other(prpl_diag::error_text!(tree_hash)))?;
    let (loaded, diagnostics) = load_package(source, &pkg.name, true);
    if !diagnostics.is_empty() {
        print_diags(&diagnostics, false);
        return Err(io::Error::other(prpl_diag::error_text!(
            invalid_staged_sources
        )));
    }
    if loaded.files.is_empty() {
        return Err(io::Error::other(prpl_diag::error_text!(
            empty_source_selection
        )));
    }
    run_supported_backend_tests(source, manifest, &loaded)
        .map_err(|_| io::Error::other(prpl_diag::error_text!(package_test_failure)))?;
    let after = hash_tree_sha256(source)
        .map_err(|_| io::Error::other(prpl_diag::error_text!(tree_hash)))?;
    if before != after {
        return Err(io::Error::other(prpl_diag::error_text!(
            staged_files_changed
        )));
    }
    Ok(loaded)
}

fn archive_sources(release_dir: &Path, source: &Path, files: &[String]) -> io::Result<String> {
    let archive_path = release_dir.join("artifact.tar.gz");
    let status = std::process::Command::new("tar")
        .env_remove(prpl_constants::env::TAR_OPTIONS)
        .env_remove(prpl_constants::env::SIGNING_KEY)
        .arg("-czf")
        .arg(&archive_path)
        .arg("-C")
        .arg(source)
        .arg("--")
        .args(files)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(prpl_diag::error_text!(archive_failure)));
    }
    Ok(sha256_hex(&fs::read(archive_path)?))
}

fn write_published_artifacts(
    dir: &Path,
    manifest: &Manifest,
    pkg: &PackageMeta,
    release_dir: &Path,
    surface: &ApiSurface,
    (source, files): (&Path, &[String]),
    signing_key: Option<String>,
) -> io::Result<()> {
    let tree_sha = hash_tree_sha256(source)
        .map_err(|_| io::Error::other(prpl_diag::error_text!(tree_hash)))?;
    let subjects = crate::commands_audit::collect_transitive_license_subjects(dir, manifest);
    let sbom = render_cyclonedx_sbom(&pkg.name, &pkg.version, &subjects, &[]);
    let archive_sha = archive_sources(release_dir, source, files)?;
    let surface_json = serde_json::to_string_pretty(surface)?;
    let api_sha = surface.api_sha256();
    let sbom_sha = sha256_hex(sbom.as_bytes());
    let canonical_payload = format!(
        "prpl-release-v2\narchive_sha256={archive_sha}\nname={}\nversion={}\ntree_sha256={tree_sha}\napi_sha256={api_sha}\nsbom_sha256={sbom_sha}\n",
        pkg.name, pkg.version
    );
    let payload_sha256 = sha256_hex(canonical_payload.as_bytes());
    let (algorithm, signature_hex) = match &signing_key {
        Some(key) => (
            "hmac-sha256",
            hmac_sha256_hex(key.as_bytes(), canonical_payload.as_bytes()),
        ),
        None => ("sha256-digest", payload_sha256.clone()),
    };
    let sig_json = serde_json::json!({
        "name": pkg.name,
        "version": pkg.version,
        "archive_sha256": archive_sha,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": payload_sha256,
        "algorithm": algorithm,
        "signature": signature_hex,
        "signed_by": pkg.owner.as_deref().unwrap_or("local-publisher"),
    });
    fs::write(release_dir.join("surface.json"), &surface_json)?;
    fs::write(release_dir.join("sbom.cdx.json"), &sbom)?;
    let sig = release_dir.join("signature.json");
    fs::write(&sig, serde_json::to_vec_pretty(&sig_json)?)?;
    let stored: serde_json::Value = serde_json::from_slice(&fs::read(sig)?)?;
    let expected = signing_key.map_or(payload_sha256, |key| {
        hmac_sha256_hex(key.as_bytes(), canonical_payload.as_bytes())
    });
    if stored != sig_json {
        return Err(io::Error::other(prpl_diag::error_text!(
            published_metadata_changed
        )));
    }
    if stored["signature"] != expected {
        return Err(io::Error::other(prpl_diag::error_text!(signature_mismatch)));
    }
    verify_archived_contents(release_dir, &archive_sha, &surface_json, &sbom)
}

fn verify_archived_contents(
    release_dir: &Path,
    archive_sha: &str,
    surface_json: &str,
    sbom: &str,
) -> io::Result<()> {
    let archive_path = release_dir.join("artifact.tar.gz");
    if sha256_hex(&fs::read(archive_path)?) != archive_sha {
        return Err(io::Error::other(prpl_diag::error_text!(
            archive_digest_mismatch
        )));
    }
    if fs::read_to_string(release_dir.join("surface.json"))? != surface_json {
        return Err(io::Error::other(prpl_diag::error_text!(
            api_surface_mismatch
        )));
    }
    if fs::read_to_string(release_dir.join("sbom.cdx.json"))? != sbom {
        return Err(io::Error::other(prpl_diag::error_text!(sbom_mismatch)));
    }
    Ok(())
}

fn check_registry_semver(
    reg_pkg_dir: &Path,
    new_ver_str: &str,
    new_surface: &ApiSurface,
) -> Result<(), u8> {
    let Ok(new_ver) = Version::parse(new_ver_str) else {
        eprintln!(cli_message!(invalid_version), new_ver_str);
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
            eprintln!(cli_message!(major_bump), old_ver, new_ver);
            return Err(3);
        }
    }
    Ok(())
}
