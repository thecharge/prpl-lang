//! Core compiler & execution subcommands: `run`, `build`, `check`, `fix`,
//! `fmt`, `ast`, `sec`, and `shake`.

use prpl_backend::BackendAdapter;
use prpl_backend_c11::{
    C11Backend, EmbeddedArch, build_rootless_container_bundle_with_caps, compile_c11_to_binary,
    compile_embedded_object, linux_sandbox_constructor_c,
};
use prpl_backend_llvm::{
    LlvmOptConfig, SimdIsa, WasiCapabilities, WasmTarget, compile_native_o3_simd,
    compile_wasm_via_llvm,
};
use prpl_check::{
    ClusterConfig, ast_metadata_to_json, check_compliance_and_security,
    check_compliance_and_security_at_level, check_level_gates, check_memory_boundaries,
    check_program, check_soundness_passes, parse_budget_bytes, parse_cluster_toml,
    validate_cluster_config,
};
use prpl_diag::{Diagnostic, Severity, apply_patches, to_json};
use prpl_expand::{DecoratorBudget, expand_decorators, shake_program};
use prpl_pir::{PirModule, lower_program};
use prpl_pkg::{ComplianceConfig, check_package_graph, load_manifest};
use prpl_syntax::ast::Program;
use prpl_syntax::{format_source, is_canonical, parse};
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn read_and_parse(path: &Path) -> Result<(String, Program), Vec<Diagnostic>> {
    let file = path.display().to_string();
    let src = std::fs::read_to_string(path).map_err(|e| {
        vec![Diagnostic::error(
            "E001",
            &file,
            1,
            format!("cannot read {file}"),
            format!("File error: {e}"),
            "Check that the file path exists.",
        )]
    })?;
    let parsed = parse(&src, &file);
    if parsed.diags.is_empty() {
        Ok((src, parsed.program))
    } else {
        Err(parsed.diags)
    }
}

pub(crate) fn parse_and_check_with_level(
    path: &Path,
    level: u8,
) -> Result<(String, Program, PirModule), Vec<Diagnostic>> {
    let file = path.display().to_string();
    let (src, prog) = read_and_parse(path)?;
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let bundled = prpl_pkg::bundle_package_program(&prog, work_dir, Some(path));
    let expanded = expand_decorators(&bundled, DecoratorBudget::default(), &file);
    let mut diags = expanded.diags;
    diags.extend(run_all_static_checks(path, &expanded.program, level));
    let errors: Vec<Diagnostic> = diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let checked = check_program(&expanded.program, &file);
    let pir = lower_program(&expanded.program, &checked);
    Ok((src, expanded.program, pir))
}

pub(crate) fn parse_and_check(
    path: &Path,
) -> Result<(String, Program, PirModule), Vec<Diagnostic>> {
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = resolve_effective_level(&[], work_dir);
    parse_and_check_with_level(path, level)
}

pub(crate) fn print_diags(diags: &[Diagnostic], json: bool) {
    if json {
        if let Ok(rendered) = to_json(diags) {
            println!("{rendered}");
        }
    } else {
        for d in diags {
            eprintln!("{d}");
        }
    }
}

pub(crate) fn find_positional(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(
            a.as_str(),
            "-o" | "--level"
                | "--pre"
                | "--set"
                | "--registry"
                | "--branch"
                | "--profile"
                | "--arch"
                | "--slab-bytes"
                | "--backend"
                | "--gpu-format"
                | "--simd"
                | "--pgo-use"
                | "--pgo-generate"
                | "--target"
                | "--fail-stage"
                | "--tier"
                | "--min"
                | "--min-epoch"
                | "--expect-sha256"
                | "--otel"
                | "--otel-out"
                | "--serve-stage"
                | "--listen"
                | "--baseline"
        ) {
            skip_next = true;
            continue;
        }
        if !a.starts_with('-') {
            return Some(a.as_str());
        }
    }
    None
}

pub(crate) fn find_flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let pos = args.iter().position(|a| a == flag)?;
    args.get(pos + 1).map(String::as_str)
}

fn load_dir_cluster_and_compliance(
    dir: &Path,
    diags: &mut Vec<Diagnostic>,
) -> (ClusterConfig, ComplianceConfig) {
    let mut cluster = ClusterConfig::default();
    let cluster_path = dir.join("cluster.toml");
    if let Ok(raw) = std::fs::read_to_string(&cluster_path) {
        match parse_cluster_toml(&raw, "cluster.toml") {
            Ok(cfg) => {
                diags.extend(validate_cluster_config(&cfg, "cluster.toml"));
                cluster = cfg;
            }
            Err(d) => diags.push(*d),
        }
    }
    let compliance = load_manifest(dir).map(|m| m.compliance).unwrap_or_default();
    (cluster, compliance)
}

fn resolve_effective_level(args: &[String], dir: &Path) -> u8 {
    if let Some(v) = find_flag_value(args, "--level").and_then(|v| v.parse::<u8>().ok()) {
        return v;
    }
    if let Ok(raw) = std::fs::read_to_string(dir.join("pkg.toml")) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("level")
                && let Some(val_str) = rest.trim_start().strip_prefix('=')
                && let Ok(lvl) = val_str.trim().parse::<u8>()
                && (1..=3).contains(&lvl)
            {
                return lvl;
            }
        }
    }
    1
}

fn run_all_static_checks(path: &Path, prog: &Program, level: u8) -> Vec<Diagnostic> {
    let file = path.display().to_string();
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut diags = Vec::new();
    let (cluster, compliance) = load_dir_cluster_and_compliance(dir, &mut diags);
    diags.extend(check_program(prog, &file).diags);
    diags.extend(check_soundness_passes(prog, &file));
    diags.extend(check_level_gates(prog, level, &file));
    let (_, sec_diags) = check_compliance_and_security_at_level(prog, &compliance, level, &file);
    diags.extend(sec_diags);
    let mem_res = check_memory_boundaries(prog, &cluster, &BTreeMap::new(), &file);
    diags.extend(mem_res.diags);
    diags.extend(check_package_graph(path, prog));
    diags
}

pub(crate) fn cmd_check(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl check [--json] [--level 1|2|3] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = resolve_effective_level(args, dir);
    let (_, prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let diags = run_all_static_checks(path, &prog, level);
    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    if diags.is_empty() {
        if json {
            println!("[]");
        }
        0
    } else {
        print_diags(&diags, json);
        if has_errors { 3 } else { 0 }
    }
}

pub(crate) fn cmd_fix(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl fix <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    let Err(diags) = parse_and_check(path) else {
        println!("No fixes needed.");
        return 0;
    };
    let (patched, count) = apply_patches(&src, file, &diags);
    if count > 0 {
        if let Err(e) = std::fs::write(path, patched) {
            eprintln!("Cannot write {file}: {e}");
            return 3;
        }
        println!("Applied {count} fix(es) to {file}.");
    } else {
        println!("No automated patches available.");
    }
    0
}

pub(crate) fn cmd_fmt(args: &[String]) -> u8 {
    let check_only = args.iter().any(|a| a == "--check" || a == "-c");
    let to_stdout = args.iter().any(|a| a == "--stdout");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl fmt [--check|--stdout|--write] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    if check_only {
        if is_canonical(&src) {
            println!("canonical");
            return 0;
        }
        println!("not canonical: {file}\nFix: run prpl fmt {file}.");
        return 1;
    }
    let formatted = format_source(&src);
    if to_stdout {
        print!("{formatted}");
        return 0;
    }
    if let Err(e) = std::fs::write(path, formatted) {
        eprintln!("Cannot write {file}: {e}");
        return 3;
    }
    0
}

pub(crate) fn cmd_ast(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl ast [--json] <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let (meta, _) = check_compliance_and_security(&prog, &ComplianceConfig::default(), file);
    if json {
        println!("{}", ast_metadata_to_json(&meta));
    } else {
        println!(
            "AST {file}: {} item(s), {} fn(s), {} escape hatch(es)",
            prog.items.len(),
            meta.functions.len(),
            meta.escape_hatches.len()
        );
    }
    0
}

pub(crate) fn cmd_sec(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let target_str = find_positional(args).unwrap_or(".");
    let target_path = Path::new(target_str);
    if !target_path.exists() {
        eprintln!("Usage: prpl sec [--json] <file.prpl|dir>");
        return 3;
    }
    let (pkg_dir, prpl_files) = collect_sec_targets(target_path);
    if prpl_files.is_empty() && !pkg_dir.join("pkg.toml").is_file() {
        eprintln!("Usage: prpl sec [--json] <file.prpl|dir>");
        return 3;
    }

    let mut findings: Vec<Diagnostic> = Vec::new();
    let mut hatches: Vec<String> = Vec::new();
    for file_path in &prpl_files {
        let file_label = file_path.display().to_string();
        let (src, prog) = match read_and_parse(file_path) {
            Ok(ok) => ok,
            Err(diags) => {
                print_diags(&diags, json);
                return 3;
            }
        };
        scan_file_security(
            &src,
            &prog,
            file_path,
            &file_label,
            &mut findings,
            &mut hatches,
        );
    }

    let audit = collect_manifest_audit(&pkg_dir, &mut findings);
    if json {
        let payload = serde_json::json!({
            "findings": findings,
            "hatches": hatches,
            "freezes": audit.freezes,
            "license_exceptions": audit.license_exceptions,
            "capabilities": audit.capabilities,
            "spill_policy": audit.spill_policy,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        for d in &findings {
            println!("{d}");
        }
        if !hatches.is_empty() {
            println!("escape hatches ({}): {}", hatches.len(), hatches.join(", "));
        }
        if !audit.freezes.is_empty() {
            println!(
                "freezes ({}): {}",
                audit.freezes.len(),
                audit.freezes.join("; ")
            );
        }
        if !audit.license_exceptions.is_empty() {
            println!(
                "license exceptions ({}): {}",
                audit.license_exceptions.len(),
                audit.license_exceptions.join("; ")
            );
        }
        if let Some(caps) = &audit.capabilities {
            println!("capabilities: {caps}");
        }
        println!("{} security finding(s).", findings.len());
    }
    u8::from(findings.iter().any(|f| f.code.starts_with('E')))
}

#[derive(Default)]
struct ManifestAuditSummary {
    freezes: Vec<String>,
    license_exceptions: Vec<String>,
    capabilities: Option<String>,
    spill_policy: Option<String>,
}

fn collect_sec_targets(target: &Path) -> (PathBuf, Vec<PathBuf>) {
    if target.is_file() {
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        return (dir, vec![target.to_path_buf()]);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(target)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("prpl"))
        .collect();
    files.sort();
    (target.to_path_buf(), files)
}

fn scan_file_security(
    src: &str,
    prog: &prpl_syntax::ast::Program,
    file_path: &Path,
    file_label: &str,
    findings: &mut Vec<Diagnostic>,
    hatches: &mut Vec<String>,
) {
    let (_, mut sec_diags) =
        check_compliance_and_security(prog, &ComplianceConfig::default(), file_label);
    sec_diags.retain(|d| matches!(d.code.as_str(), "E016" | "W016" | "E035" | "E036"));
    findings.extend(sec_diags);
    for d in check_package_graph(file_path, prog) {
        if matches!(d.code.as_str(), "E015" | "E033" | "E049" | "E052") {
            findings.push(d);
        }
    }
    for item in &prog.items {
        match item {
            prpl_syntax::ast::Item::ExternDecl(ef) => {
                hatches.push(format!("{file_label}:{}: extern fn {}", ef.line, ef.name));
            }
            prpl_syntax::ast::Item::FnDecl(fd) => {
                for dec in &fd.decorators {
                    if matches!(
                        dec.name.as_str(),
                        "unsafe_mem" | "allow_taint" | "allow_secret"
                    ) {
                        hatches.push(format!(
                            "{file_label}:{}: @{} on fn {}",
                            dec.line, dec.name, fd.name
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    for (idx, line_txt) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line_txt.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if has_secret_pattern(line_txt)
            && !findings
                .iter()
                .any(|d| d.code == "E035" && d.line == line_no && d.file == file_label)
        {
            findings.push(Diagnostic::error(
                "E035",
                file_label,
                line_no,
                "a secret is in the code",
                "Keys in code leak through version control.",
                "Move it to an environment variable.",
            ));
        }
        if has_weak_crypto_token(line_txt)
            && !findings
                .iter()
                .any(|d| d.code == "E036" && d.line == line_no && d.file == file_label)
        {
            findings.push(Diagnostic::error(
                "E036",
                file_label,
                line_no,
                "weak crypto is used",
                "MD5, SHA-1, DES, RC4, and ECB are broken.",
                "Use SHA-256 or AES-GCM.",
            ));
        }
    }
}

fn collect_manifest_audit(pkg_dir: &Path, findings: &mut Vec<Diagnostic>) -> ManifestAuditSummary {
    let mut summary = ManifestAuditSummary::default();
    let Ok(manifest) = load_manifest(pkg_dir) else {
        return summary;
    };
    let caps = &manifest.capabilities;
    summary.capabilities = Some(format!(
        "fs={} net={} exec={} env={} ffi={} gpu={} stage={}",
        caps.fs, caps.net, caps.exec, caps.env, caps.ffi, caps.gpu, caps.stage
    ));
    summary.spill_policy = Some(manifest.memory.spill_policy.clone());
    for frz in &manifest.freeze {
        summary
            .freezes
            .push(format!("{}={} ({})", frz.package, frz.version, frz.reason));
    }
    for exc in &manifest.licenses.exceptions {
        summary.license_exceptions.push(format!(
            "{} [{}] ({})",
            exc.package, exc.license, exc.reason
        ));
    }
    let empty_prog = prpl_syntax::ast::Program { items: Vec::new() };
    for d in check_package_graph(&pkg_dir.join("pkg.toml"), &empty_prog) {
        if matches!(d.code.as_str(), "E033" | "E049" | "E052")
            && !findings
                .iter()
                .any(|x| x.code == d.code && x.message == d.message)
        {
            findings.push(d);
        }
    }
    summary
}

fn has_secret_pattern(line: &str) -> bool {
    let prefixes = [
        "AKIA",
        "ASIA",
        "sk_live_",
        "sk_test_",
        "ghp_",
        "gho_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "AIza",
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
    ];
    if prefixes.iter().any(|p| line.contains(p)) {
        return true;
    }
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(23) {
        if &bytes[i..i + 3] == b"sk-" {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let tail_ok = bytes[i + 3..i + 23]
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'_');
            if prev_ok && tail_ok {
                return true;
            }
        }
    }
    false
}

fn has_weak_crypto_token(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    if lower.contains("sha-1") || lower.contains("3des") || lower.contains("aes128ecb") {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|tok| matches!(tok, "md4" | "md5" | "sha1" | "rc4" | "ecb"))
        || lower.contains("crypto.des")
        || lower.contains("\"des\"")
}

pub(crate) fn cmd_shake(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl shake <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let res = shake_program(&prog, false);
    for item in &prog.items {
        let decl = match item {
            prpl_syntax::ast::Item::FnDecl(fd) => Some((fd.name.as_str(), fd.line)),
            prpl_syntax::ast::Item::TypeDecl(td) => Some((td.name.as_str(), td.line)),
            prpl_syntax::ast::Item::EnumDecl(ed) => Some((ed.name.as_str(), ed.line)),
            prpl_syntax::ast::Item::ExternDecl(ex) => Some((ex.name.as_str(), ex.line)),
            _ => None,
        };
        if let Some((name, line)) = decl
            && res.removed.contains(name)
        {
            println!("removed main.{name} (line {line}): nothing reaches it");
        }
    }
    println!(
        "kept {} declarations, removed {}",
        res.kept.len(),
        res.removed.len()
    );
    0
}

fn apply_manifest_c11_hardening(
    mut c_src: String,
    work_dir: &Path,
    args: &[String],
    include_sandbox: bool,
) -> String {
    if let Ok(m) = load_manifest(work_dir) {
        if m.memory.spill_policy == "forbid" {
            c_src = format!("#define PRPL_SPILL_FORBID 1\n{c_src}");
        }
        if include_sandbox
            && (args.iter().any(|a| a == "--sandbox") || work_dir.join("pkg.toml").exists())
        {
            let allow_net = args.iter().any(|a| a == "--allow-net")
                || m.capabilities.net
                || m.capabilities.stage;
            let allow_fs_write =
                args.iter().any(|a| a == "--allow-fs-write") || m.capabilities.fs == "write";
            c_src.push_str(&linux_sandbox_constructor_c(
                allow_net,
                allow_fs_write,
                m.capabilities.exec,
            ));
        }
    }
    c_src
}

fn build_container_target(
    pir: &PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let dir = out_path.unwrap_or_else(|| path.with_extension("oci"));
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let manifest_opt = load_manifest(work_dir).ok();
    let allow_net = args.iter().any(|a| a == "--allow-net")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.net || m.capabilities.stage);
    let allow_fs_write = args.iter().any(|a| a == "--allow-fs-write")
        || manifest_opt
            .as_ref()
            .is_some_and(|m| m.capabilities.fs == "write");
    match build_rootless_container_bundle_with_caps(pir, name, &dir, allow_net, allow_fs_write) {
        Ok(rep) => {
            println!(
                "Built rootless MIT OCI bundle in {} (sha256={})",
                rep.bundle_dir.display(),
                &rep.binary_sha256[..12]
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

pub(crate) fn cmd_build(args: &[String]) -> u8 {
    let emit_c = args.iter().any(|a| a == "--emit-c");
    let container = args.iter().any(|a| a == "--container");
    let profile = find_flag_value(args, "--profile");
    let target = find_flag_value(args, "--target");
    let out_path = find_flag_value(args, "-o").map(PathBuf::from);
    let Some(file) = find_positional(args) else {
        eprintln!(
            "Usage: prpl build <file.prpl> [-o <out>] [--emit-c|--backend c11|llvm|gpu [--simd avx512|neon|sve|auto|--gpu-format spirv|ptx]|--target wasm32-wasip1|wasm32-unknown-unknown|--profile embedded|--container [--allow-net]]"
        );
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = resolve_effective_level(args, work_dir);
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let (otel_mode, otel_out) = resolve_otel_settings(args, &cluster, work_dir);
    let mut tracer = prpl_pir::PassTracer::default();
    let (_, prog, pir) = match tracer.trace("parse_check_lower", || {
        parse_and_check_with_level(path, level)
    }) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    if let Some(triple) = target {
        if let Err(code) = check_wasm_cli_gate(&prog, path) {
            return code;
        }
        return build_wasm_target(&pir, path, triple, args, out_path);
    }
    match find_flag_value(args, "--backend") {
        None | Some("c11") => {}
        Some("llvm") => return build_llvm_tier2(&pir, path, args, out_path),
        Some("gpu") => return build_gpu_target(&pir, path, args, out_path),
        Some(other) => {
            eprintln!("Unsupported --backend `{other}`. Use c11, llvm, or gpu.");
            return 3;
        }
    }
    if profile == Some("embedded") {
        if let Err(code) = check_embedded_cli_gate(&prog, path) {
            return code;
        }
        return build_embedded_profile(&pir, path, args, emit_c, out_path);
    }
    if container {
        return build_container_target(&pir, path, work_dir, args, out_path);
    }
    let c_src = match tracer.trace("emit_c11", || C11Backend.emit(&pir)) {
        Ok(c) => apply_manifest_c11_hardening(c, work_dir, args, true),
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    if emit_c {
        if let Some(out) = out_path {
            if let Err(e) = std::fs::write(&out, &c_src) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
        } else {
            print!("{c_src}");
        }
        flush_build_otel_spans(&tracer, &otel_mode, otel_out.as_deref());
        return 0;
    }
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));
    if let Err(e) = tracer.trace("compile_native", || compile_c11_to_binary(&c_src, &bin)) {
        eprintln!("{e}");
        return 3;
    }
    flush_build_otel_spans(&tracer, &otel_mode, otel_out.as_deref());
    0
}

fn build_gpu_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let fmt = find_flag_value(args, "--gpu-format").unwrap_or_else(|| {
        if out_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            == Some("ptx")
        {
            "ptx"
        } else {
            "spirv"
        }
    });
    let kernels = match prpl_backend_gpu::extract_gpu_kernels(pir) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("GPU backend error: {e}");
            return 3;
        }
    };
    let kernel = &kernels[0];
    match fmt {
        "spirv" => {
            let bytes = match prpl_backend_gpu::emit_spirv_bytes(kernel) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("GPU SPIR-V error: {e}");
                    return 3;
                }
            };
            let out = out_path.unwrap_or_else(|| path.with_extension("spv"));
            if let Err(e) = std::fs::write(&out, &bytes) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
            println!(
                "Built GPU SPIR-V shader {} (entry={}, {} bytes, local_size_x={})",
                out.display(),
                kernel.name,
                bytes.len(),
                kernel.local_size_x
            );
            0
        }
        "ptx" => {
            let ptx = match prpl_backend_gpu::emit_ptx(kernel) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("GPU PTX error: {e}");
                    return 3;
                }
            };
            let out = out_path.unwrap_or_else(|| path.with_extension("ptx"));
            if let Err(e) = std::fs::write(&out, &ptx) {
                eprintln!("Cannot write {}: {e}", out.display());
                return 3;
            }
            println!(
                "Built GPU PTX 8.0 kernel {} (entry={}, {} bytes, reqntid={})",
                out.display(),
                kernel.name,
                ptx.len(),
                kernel.local_size_x
            );
            0
        }
        other => {
            eprintln!("Unsupported --gpu-format `{other}`. Use spirv or ptx.");
            3
        }
    }
}

fn build_llvm_tier2(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let simd_isa = match find_flag_value(args, "--simd").unwrap_or("auto") {
        "auto" => SimdIsa::Auto,
        "avx512" => SimdIsa::Avx512,
        "neon" => SimdIsa::ArmNeon,
        "sve" => SimdIsa::ArmSve,
        other => {
            eprintln!("Unsupported --simd `{other}`. Use auto, avx512, neon, or sve.");
            return 3;
        }
    };
    let opts = LlvmOptConfig {
        opt_level_3: true,
        lto: !args.iter().any(|a| a == "--no-lto"),
        pgo_generate: find_flag_value(args, "--pgo-generate").map(ToOwned::to_owned),
        pgo_profile: find_flag_value(args, "--pgo-use").map(ToOwned::to_owned),
        simd_vectorize: true,
        simd_isa,
    };
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));
    match compile_native_o3_simd(pir, &bin, &opts) {
        Ok(rep) => {
            println!(
                "Built Tier-2 LLVM binary {} ({} bytes, sha256={}, flags={})",
                bin.display(),
                rep.binary_bytes,
                &rep.sha256[..12],
                rep.flags.join(" ")
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn check_embedded_cli_gate(prog: &prpl_syntax::ast::Program, path: &Path) -> Result<(), u8> {
    let file_str = path.display().to_string();
    let mut diags = Vec::new();
    for item in &prog.items {
        if let prpl_syntax::ast::Item::Use {
            path: mod_path,
            line,
        } = item
            && mod_path.starts_with("std/")
            && let Err(d) = prpl_stdlib::check_module_target_support(
                mod_path,
                prpl_stdlib::TargetProfile::Embedded,
                &file_str,
                *line,
            )
        {
            diags.push(*d);
        }
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if dir.join("pkg.toml").is_file()
        && let Ok(manifest) = load_manifest(dir)
        && !manifest.memory.supported.is_empty()
        && !manifest.memory.supported.iter().any(|b| b == "fixed_slab")
    {
        let pkg_name = manifest
            .package
            .as_ref()
            .map_or("package", |p| p.name.as_str());
        diags.push(Diagnostic::error(
            "E049",
            &file_str,
            1,
            format!("package '{pkg_name}' does not support fixed_slab for --profile embedded"),
            "Embedded profile requires fixed_slab in [memory].supported.",
            "Add \"fixed_slab\" to memory.supported in pkg.toml.",
        ));
    }
    if !diags.is_empty() {
        print_diags(&diags, false);
        return Err(3);
    }
    Ok(())
}

fn build_embedded_profile(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    emit_c: bool,
    out_path: Option<PathBuf>,
) -> u8 {
    let arch = match find_flag_value(args, "--arch").unwrap_or("cortex-m4") {
        "cortex-m4" | "arm" | "thumb" => EmbeddedArch::ArmCortexM4,
        "riscv32" | "rv32" => EmbeddedArch::Riscv32Imac,
        other => {
            eprintln!("Unsupported embedded --arch `{other}`. Use cortex-m4 or riscv32.");
            return 3;
        }
    };
    let slab_bytes = find_flag_value(args, "--slab-bytes")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(16_384);
    if emit_c {
        return match prpl_backend_c11::emit_embedded_c11(pir, slab_bytes) {
            Ok(c) => {
                print!("{c}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                3
            }
        };
    }
    let obj = out_path.unwrap_or_else(|| path.with_extension("o"));
    match compile_embedded_object(pir, arch, slab_bytes, &obj) {
        Ok(rep) => {
            println!(
                "Built no_std embedded object {} ({} bytes, target={}, slab={}B, undef={})",
                obj.display(),
                rep.object_bytes,
                rep.target,
                rep.slab_bytes,
                rep.undefined_symbols.len()
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

fn check_wasm_cli_gate(prog: &prpl_syntax::ast::Program, path: &Path) -> Result<(), u8> {
    let file_str = path.display().to_string();
    let mut diags = Vec::new();
    for item in &prog.items {
        if let prpl_syntax::ast::Item::Use {
            path: mod_path,
            line,
        } = item
            && mod_path.starts_with("std/")
            && let Err(d) = prpl_stdlib::check_module_target_support(
                mod_path,
                prpl_stdlib::TargetProfile::Wasm,
                &file_str,
                *line,
            )
        {
            diags.push(*d);
        }
    }
    if !diags.is_empty() {
        print_diags(&diags, false);
        return Err(3);
    }
    Ok(())
}

fn build_wasm_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    triple: &str,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let wasm_target = match triple {
        "wasm32-wasip1" | "wasm32-wasi" => WasmTarget::WasiP1,
        "wasm32-wasip2" => WasmTarget::WasiP2,
        "wasm32-unknown-unknown" => WasmTarget::BrowserUnknown,
        other => {
            eprintln!(
                "Unsupported --target `{other}`. Use wasm32-wasip1, wasm32-wasip2, or wasm32-unknown-unknown."
            );
            return 3;
        }
    };
    let mut caps = WasiCapabilities::default();
    if args.iter().any(|a| a == "--allow-fs") {
        caps = caps.allow_fs();
    }
    if args.iter().any(|a| a == "--allow-net") {
        caps = caps.allow_net();
    }
    let out_wasm = out_path.unwrap_or_else(|| path.with_extension("wasm"));
    match compile_wasm_via_llvm(pir, wasm_target, caps, &out_wasm) {
        Ok(rep) => {
            println!(
                "Built {} ({} bytes, memory={}, imports={}, sha256={})",
                out_wasm.display(),
                rep.wasm_bytes,
                rep.memory_backend,
                rep.imports.len(),
                &rep.sha256[..12]
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

pub(crate) fn cmd_run(args: &[String]) -> u8 {
    let use_vm = args.iter().any(|a| a == "--vm");
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl run [--vm] [--level 1|2|3] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = resolve_effective_level(args, work_dir);
    if use_vm {
        return run_on_vm(path, work_dir, level, args);
    }
    let (_, prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let bundled = prpl_pkg::bundle_package_program(&prog, work_dir, Some(path));
    let diags = run_all_static_checks(path, &bundled, level);
    let errors: Vec<Diagnostic> = diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        print_diags(&errors, false);
        return 3;
    }
    let checked = check_program(&bundled, file);
    let pir = lower_program(&bundled, &checked);
    let c_src = match C11Backend.emit(&pir) {
        Ok(c) => apply_manifest_c11_hardening(c, work_dir, args, false),
        Err(e) => {
            eprintln!("Backend error: {e}");
            return 3;
        }
    };
    let Ok(tmp_dir) = tempfile::Builder::new().prefix("prpl_run_").tempdir() else {
        eprintln!("Cannot create temp run dir");
        return 2;
    };
    let tmp_bin = tmp_dir.path().join("prog");
    if let Err(e) = compile_c11_to_binary(&c_src, &tmp_bin) {
        eprintln!("{e}");
        return 3;
    }
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let mut cmd = Command::new(&tmp_bin);
    cmd.current_dir(work_dir);
    forward_trailing_run_args(&mut cmd, args, file);
    configure_run_child_env(&mut cmd, args, &cluster, work_dir);
    let status = cmd.status();
    drop(tmp_dir);
    match status {
        Ok(s) => u8::try_from(s.code().unwrap_or(1)).unwrap_or(1),
        Err(e) => {
            eprintln!("Run failed: {e}");
            2
        }
    }
}

fn configure_run_child_env(
    cmd: &mut Command,
    args: &[String],
    cluster: &prpl_check::ClusterConfig,
    work_dir: &Path,
) {
    if let Some(st) = find_flag_value(args, "--fail-stage") {
        cmd.env("PRPL_FAIL_STAGE", st);
    }
    let (otel_mode, otel_out) = resolve_otel_settings(args, cluster, work_dir);
    if otel_mode != "off" {
        cmd.env("PRPL_OTEL_MODE", &otel_mode);
        if let Some(outp) = &otel_out {
            cmd.env("PRPL_OTEL_OUT", outp);
        }
    }
    if let Some(budget) = cluster
        .memory
        .budget
        .as_deref()
        .and_then(parse_budget_bytes)
    {
        cmd.env("PRPL_MEM_BUDGET", budget.to_string());
    }
}

fn forward_trailing_run_args(cmd: &mut Command, args: &[String], file: &str) {
    let Some(pos) = args.iter().position(|a| a == file) else {
        return;
    };
    let mut i = pos + 1;
    while i < args.len() {
        if matches!(
            args[i].as_str(),
            "--level" | "--fail-stage" | "--otel" | "--otel-out"
        ) {
            i += 2;
            continue;
        }
        if matches!(args[i].as_str(), "--vm" | "--trace") {
            i += 1;
            continue;
        }
        cmd.arg(&args[i]);
        i += 1;
    }
}

fn run_on_vm(path: &Path, work_dir: &Path, level: u8, args: &[String]) -> u8 {
    let (_, prog) = match read_and_parse(path) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let bundled = prpl_pkg::bundle_package_program(&prog, work_dir, Some(path));
    let diags = run_all_static_checks(path, &bundled, level);
    let errors: Vec<Diagnostic> = diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        print_diags(&errors, false);
        return 3;
    }
    let mut failed_stages = std::collections::BTreeSet::new();
    if let Some(st) = find_flag_value(args, "--fail-stage") {
        failed_stages.insert(st.to_owned());
    }
    let mut dummy = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(work_dir, &mut dummy);
    let global_mem_budget = cluster
        .memory
        .budget
        .as_deref()
        .and_then(parse_budget_bytes);
    let trace_sched = args.iter().any(|a| a == "--trace");
    let sched_mode = cluster.scheduler.mode.clone();
    let sched_cores = cluster.scheduler.cores.unwrap_or(2);
    let (otel_mode, otel_out) = resolve_otel_settings(args, &cluster, work_dir);
    let telemetry_stream = otel_mode == "stream";
    let sandbox_fs = args.iter().any(|a| a == "--sandbox")
        || std::env::var("PRPL_VM_SANDBOX").as_deref() == Ok("1");
    let out = run_program(
        &bundled,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            global_mem_budget,
            failed_stages,
            trace_sched,
            sched_mode,
            sched_cores,
            telemetry_stream,
            otel_mode,
            otel_out,
            sandbox_fs,
            ..VmConfig::default()
        },
    );
    print!("{}", out.stdout);
    if !out.stderr.is_empty() {
        eprint!("{}", out.stderr);
    }
    if let Some(f) = &out.fault {
        eprintln!("{}: {} (line {})", f.code, f.message, f.line);
    } else if let Some(msg) = &out.exit_message {
        eprintln!("{msg}");
    }
    u8::try_from(out.exit_code).unwrap_or(1)
}

pub(crate) fn resolve_otel_settings(
    args: &[String],
    cluster: &prpl_check::ClusterConfig,
    work_dir: &Path,
) -> (String, Option<PathBuf>) {
    let mode = find_flag_value(args, "--otel")
        .map(ToOwned::to_owned)
        .or_else(|| {
            std::env::var("PRPL_OTEL_MODE")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| cluster.otel.mode.clone());
    let out_raw = find_flag_value(args, "--otel-out")
        .map(ToOwned::to_owned)
        .or_else(|| {
            std::env::var("PRPL_OTEL_OUT")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .or_else(|| cluster.otel.file.clone())
        .or_else(|| cluster.otel.endpoint.clone());
    let out_path = out_raw.map(|p| {
        let pb = PathBuf::from(&p);
        if pb.is_absolute() {
            pb
        } else {
            work_dir.join(pb)
        }
    });
    (mode, out_path)
}

fn flush_build_otel_spans(tracer: &prpl_pir::PassTracer, mode: &str, out_path: Option<&Path>) {
    if mode == "off" || tracer.spans().is_empty() {
        return;
    }
    let mut buf = String::new();
    for (idx, sp) in tracer.spans().iter().enumerate() {
        let dur_ns = sp.duration_us.saturating_mul(1000);
        let line = format!(
            "{{\"trace_id\":\"00000000000000000000000000000001\",\"span_id\":\"{:016x}\",\"parent_span_id\":\"0000000000000000\",\"name\":\"build.{}\",\"node_id\":\"compiler\",\"transport\":\"local\",\"duration_ns\":{dur_ns}}}\n",
            idx + 1,
            sp.name.replace('"', "\\\"")
        );
        buf.push_str(&line);
    }
    if mode == "stream" {
        eprint!("{buf}");
    } else if mode == "file" {
        let dest = out_path.unwrap_or_else(|| Path::new("spans.jsonl"));
        let _ = std::fs::write(dest, buf);
    }
}

pub(crate) fn temp_bin_path(tag: &str) -> PathBuf {
    let pid = std::process::id();
    std::env::temp_dir().join(format!("prpl_{tag}_{pid}"))
}
