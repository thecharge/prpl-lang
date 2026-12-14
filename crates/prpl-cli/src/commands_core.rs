//! Core compiler subcommands: `check`, `fix`, `fmt`, `ast`, `sec`, and `shake`.

pub(crate) use crate::commands_build::{cmd_build, cmd_run, resolve_otel_settings, temp_bin_path};
use prpl_check::{
    ClusterConfig, ast_metadata_to_json, check_compliance_and_security,
    check_compliance_and_security_at_level, check_level_gates, check_memory_boundaries,
    check_program, check_soundness_passes, parse_cluster_toml, validate_cluster_config,
};
use prpl_diag::{Diagnostic, Severity, apply_patches, to_json};
use prpl_expand::{DecoratorBudget, expand_decorators, shake_program};
use prpl_pir::{PirModule, lower_program};
use prpl_pkg::{ComplianceConfig, check_package_graph, load_manifest};
use prpl_syntax::ast::Program;
use prpl_syntax::{format_source, is_canonical, parse};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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

/// Validate imports before bundling erases module boundaries and visibility.
pub(crate) fn read_checked_entry(path: &Path) -> Result<(String, Program), Vec<Diagnostic>> {
    let (src, prog) = read_and_parse(path)?;
    let diags = check_package_graph(path, &prog);
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(diags);
    }
    Ok((src, prog))
}

pub(crate) fn parse_and_check_with_level(
    path: &Path,
    level: u8,
) -> Result<(String, Program, PirModule), Vec<Diagnostic>> {
    let (src, prog) = checked_build_program(path, level)?;
    let checked = check_program(&prog, &path.display().to_string());
    let pir = lower_program(&prog, &checked);
    Ok((src, prog, pir))
}

pub(crate) fn checked_build_program(
    path: &Path,
    level: u8,
) -> Result<(String, Program), Vec<Diagnostic>> {
    let file = path.display().to_string();
    let (src, prog) = read_checked_entry(path)?;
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
    Ok((src, expanded.program))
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
                | "--mem-engine"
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
                | "--dict"
                | "--exclude"
                | "--flamegraph"
                | "--mcu"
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

pub(crate) fn load_dir_cluster_and_compliance(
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

pub(crate) fn resolve_effective_level(args: &[String], dir: &Path) -> u8 {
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

pub(crate) fn run_all_static_checks(path: &Path, prog: &Program, level: u8) -> Vec<Diagnostic> {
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
    let max_depth = find_flag_value(args, "--max-depth")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or_else(|| prpl_config::FmtConfig::default().max_depth);
    let target = Path::new(find_positional(args).unwrap_or("."));
    let mut files = Vec::new();
    collect_prpl_files_depth(target, 0, max_depth, &mut files);
    files.sort();
    if files.is_empty() {
        eprintln!("No .prpl files found at {}", target.display());
        return 3;
    }
    let mut non_canonical = 0usize;
    for path in &files {
        let Ok(src) = std::fs::read_to_string(path) else {
            eprintln!("Cannot read {}", path.display());
            return 3;
        };
        if check_only {
            if !is_canonical(&src) {
                println!(
                    "not canonical: {}\nFix: run prpl fmt {}.",
                    path.display(),
                    path.display()
                );
                non_canonical += 1;
            }
            continue;
        }
        let formatted = format_source(&src);
        if to_stdout {
            print!("{formatted}");
            continue;
        }
        if formatted != src
            && let Err(e) = std::fs::write(path, formatted)
        {
            eprintln!("Cannot write {}: {e}", path.display());
            return 3;
        }
    }
    if check_only {
        if non_canonical > 0 {
            return 1;
        }
        println!("canonical");
    }
    0
}

fn collect_prpl_files_depth(
    target: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<std::path::PathBuf>,
) {
    if target.is_file() {
        out.push(target.to_path_buf());
        return;
    }
    if !target.is_dir() || (max_depth > 0 && depth >= max_depth) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(target) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if prpl_constants::is_skipped_dir(&name) {
            continue;
        }
        if path.is_dir() {
            collect_prpl_files_depth(&path, depth + 1, max_depth, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some(prpl_constants::PRPL_FILE_EXT) {
            out.push(path);
        }
    }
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
                        "allow_mutation" | "allow_unsafe" | "ignore_metric"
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
