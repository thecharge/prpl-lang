//! Developer ecosystem subcommands (`Task 9.1` & `Task 9.3`):
//! `lsp`, `sig` (<2,000-token signature with memory badges), `learn`, and `publish`.

use crate::commands_core::{find_flag_value, find_positional, print_diags};
use prpl_backend_cranelift::ReplSession;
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

pub(crate) fn cmd_dap() -> u8 {
    match run_dap_stdio_server() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("DAP error: {e}");
            4
        }
    }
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
            "PRPL {} REPL — Cranelift CLIF/AOT tier-up (type :help for commands, :quit to exit)",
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

pub(crate) const LEARN_TOPICS: &[(&str, &str, &str)] = &[
    (
        "basics",
        "PRPL Basics: Level 1 immutable bindings, explicit `mut`, and zero semicolons",
        "let x = 10\nlet mut n = 0\nfn add(a: int, b: int): int {\n    return a + b\n}\nprint(add(x, n))\n",
    ),
    (
        "errors",
        "PRPL Errors: explicit `T or E` results and Level 1 `enum` + `if ... is`",
        "enum LoadError { BadData(text) }\nfn load(ok: bool): int or LoadError {\n    if !ok {\n        return LoadError.BadData(\"bad\")\n    }\n    return 42\n}\nlet val = load(true) or 0\nprint(val)\n",
    ),
    (
        "parallel",
        "PRPL Parallel Loops: `cap` bounds concurrency while keeping results in input order",
        "fn work(x: int): int {\n    return x * 2\n}\nlet ys = for x in 1..=4 cap 2 {\n    yield work(x)\n}\nprint(ys)\n",
    ),
    (
        "memory",
        "PRPL Memory: zero GC, O(1) region exit, and unit-typed `mem.limit` trailing blocks",
        "use \"std/mem\"\nlet res = mem.limit(64<MB>) {\n    return [1, 2, 3]\n}\nprint(res)\n",
    ),
    (
        "proofs",
        "PRPL Proofs: static SMT verification via vendored Z3 / cvc5 (`prpl prove file.prpl`)",
        "fn clamp_pos(x: int): int {\n    if x < 0 {\n        return 0\n    }\n    return x\n}\nprove \"clamp_non_negative\" {\n    let x: int = any()\n    assert(clamp_pos(x) >= 0, \"result is non-negative\")\n}\n",
    ),
];

pub(crate) fn cmd_init(args: &[String]) -> u8 {
    let force = args.iter().any(|a| a == "--force" || a == "-f");
    let target = find_positional(args).unwrap_or(".");
    let dir = Path::new(target);
    let pkg_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| *s != "." && !s.is_empty())
        .unwrap_or("my_prpl_app")
        .replace(['-', ' '], "_");
    let manifest_path = dir.join("pkg.toml");
    if manifest_path.exists() && !force {
        eprintln!(
            "Refusing to overwrite existing {}. Pass --force to reinitialize.",
            manifest_path.display()
        );
        return 3;
    }
    if let Err(e) = fs::create_dir_all(dir) {
        eprintln!("Cannot create {}: {e}", dir.display());
        return 3;
    }
    let pkg_toml = format!(
        "[package]\nname = \"{pkg_name}\"\nversion = \"0.1.0\"\nlevel = 1\nlicense = \"MIT\"\nowner = \"team@example.com\"\ndescription = \"Starter PRPL application.\"\n"
    );
    let main_prpl = "fn greet(name: text): text {\n    return \"Hello, {name}!\"\n}\n\nprint(greet(\"PRPL\"))\n";
    let test_prpl = "fn greet(name: text): text {\n    return \"Hello, {name}!\"\n}\n\n@unit\ntest \"greet returns greeting\" {\n    assert(greet(\"PRPL\") == \"Hello, PRPL!\", \"greets caller\")\n}\n";
    let gitignore = "\
# Build and runtime artifacts
target/
.prpl-cache/
dist/
*.out
*.o
*.a
*.wasm
*.spv
*.ptx
spans.jsonl
*.folded
*.checkpoint.json

# Secrets and private keys (NEVER commit)
.env
.env.*
!.env.example
*.pem
*.key
*.p12
*.secret

# Editor and OS files
.vscode/
.idea/
.DS_Store
Thumbs.db
*.swp
";
    for (rel, body) in [
        ("pkg.toml", pkg_toml.as_str()),
        ("main.prpl", main_prpl),
        ("main_test.prpl", test_prpl),
        (".gitignore", gitignore),
    ] {
        if let Err(e) = fs::write(dir.join(rel), body) {
            eprintln!("Cannot write {rel}: {e}");
            return 3;
        }
    }
    println!(
        "Initialized PRPL project '{pkg_name}' in {}.\nNext:\n  prpl run {}/main.prpl\n  prpl test {}/main_test.prpl",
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
        eprintln!("pkg.toml missing [package]");
        return 3;
    };
    if !is_safe_pkg_name(&pkg.name) {
        eprintln!("E050: invalid package name '{}'", pkg.name);
        return 3;
    }
    if let Err(code) = verify_publish_policy(&manifest, dir, branch, allow_dirty) {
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
    write_published_artifacts(
        dir,
        &manifest,
        pkg,
        &reg_pkg_dir,
        &surface,
        require_signature,
    )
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
        eprintln!("E050: git working tree is dirty; commit changes before publishing");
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
        let mem_budget = (backend == "fixed_slab").then_some(64 * 1024);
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
                    memory_backend: Some(backend.clone()),
                    global_mem_budget: mem_budget,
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

fn write_published_artifacts(
    dir: &Path,
    manifest: &Manifest,
    pkg: &PackageMeta,
    reg_pkg_dir: &Path,
    surface: &ApiSurface,
    require_signature: bool,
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
    let subjects = crate::commands_audit::collect_transitive_license_subjects(dir, manifest);
    let sbom = render_cyclonedx_sbom(&pkg.name, &pkg.version, &subjects, &[]);
    let archive_path = release_dir.join("artifact.tar.gz");
    let _ = std::process::Command::new("tar")
        .args([
            "--exclude=.git",
            "--exclude=target",
            "--exclude=.prpl-cache",
            "-czf",
            archive_path.to_str().unwrap_or(""),
            "-C",
            dir.to_str().unwrap_or("."),
            ".",
        ])
        .output();
    let surface_json = serde_json::to_string_pretty(surface).unwrap_or_else(|_| "{}".to_owned());
    let api_sha = surface.api_sha256();
    let sbom_sha = sha256_hex(sbom.as_bytes());
    let canonical_payload = format!(
        "prpl-release-v1\nname={}\nversion={}\ntree_sha256={tree_sha}\napi_sha256={api_sha}\nsbom_sha256={sbom_sha}\n",
        pkg.name, pkg.version
    );
    let payload_sha256 = sha256_hex(canonical_payload.as_bytes());
    let signing_key = std::env::var("PRPL_SIGNING_KEY")
        .ok()
        .filter(|k| !k.is_empty());
    if require_signature && signing_key.is_none() {
        eprintln!("E050: --require-signature set but PRPL_SIGNING_KEY is not configured");
        return 3;
    }
    let (algorithm, signature_hex) = match signing_key {
        Some(key) => (
            "hmac-sha256",
            hmac_sha256_hex(key.as_bytes(), canonical_payload.as_bytes()),
        ),
        None => ("sha256-digest", payload_sha256.clone()),
    };
    let sig_json = serde_json::json!({
        "name": pkg.name,
        "version": pkg.version,
        "tree_sha256": tree_sha,
        "api_sha256": api_sha,
        "sbom_sha256": sbom_sha,
        "payload_sha256": payload_sha256,
        "algorithm": algorithm,
        "signature": signature_hex,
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
        "Published {}@{} to {} (tree_sha256={}, alg={algorithm}, sbom=sbom.cdx.json)",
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
