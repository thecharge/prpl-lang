//! Core compiler subcommands: `check`, `fix`, `fmt`, `ast`, `sec`, and `shake`.

pub(crate) use crate::commands_build::{
    cmd_build, cmd_run, compile_run_binary, resolve_otel_settings,
};
use prpl_check::{
    ClusterConfig, ast_metadata_to_json, check_compliance_and_security, check_program,
    parse_cluster_toml, validate_cluster_config,
};
use prpl_config::compliance::ComplianceOverrides;
use prpl_diag::cli_message;
use prpl_diag::{Diagnostic, Severity, apply_patches, to_json};
use prpl_expand::shake_program;
use prpl_pir::{PirModule, lower_program};
use prpl_pkg::{ComplianceConfig, check_package_graph, load_manifest};
use prpl_syntax::ast::Program;
use prpl_syntax::{format_source_checked, is_canonical, parse};
use std::path::{Path, PathBuf};

pub(crate) fn read_and_parse(path: &Path) -> Result<(String, Program), Vec<Diagnostic>> {
    let src = read_source(path)?;
    let file = path.display().to_string();
    let parsed = parse(&src, &file);
    if parsed.diags.is_empty() {
        Ok((src, parsed.program))
    } else {
        Err(parsed.diags)
    }
}

fn read_source(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let file = path.display().to_string();
    std::fs::read_to_string(path)
        .map_err(|e| vec![prpl_diag::driver::source_read(&file, 1, &file, &e)])
}

/// Validate imports before bundling erases module boundaries and visibility.
pub(crate) fn read_checked_entry(path: &Path) -> Result<(String, Program), Vec<Diagnostic>> {
    let (src, prog) = read_and_parse(path)?;
    let diags = prpl_pkg::graph_check::check_link_inputs(path, &prog);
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
    crate::package_check::check_package(path, level, true)?.into_valid()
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
                | "--max-depth"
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
                | "--tls"
                | "--fail-stage"
                | "--tier"
                | "--filter"
                | "--seed"
                | "--timeout-ms"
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
                | "--cbom"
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
) -> (ClusterConfig, ComplianceOverrides) {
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
    let manifest = prpl_pkg::manifest::load_runtime_settings(dir).ok();
    if !cluster_path.exists() {
        cluster.memory.backend = manifest
            .as_ref()
            .and_then(|m| m.memory.preferred.clone())
            .unwrap_or_else(|| prpl_constants::memory::TREE.to_owned());
        if manifest
            .as_ref()
            .is_some_and(|m| m.memory.spill_policy == "forbid")
        {
            "none".clone_into(&mut cluster.memory.spill);
        }
    }
    if cluster.memory.budget.is_none() {
        cluster.memory.budget = manifest.as_ref().and_then(|m| m.memory.limit.clone());
    }
    let member_compliance = manifest.map(|m| m.compliance).unwrap_or_default();
    let compliance = merge_workspace_compliance(dir, &member_compliance);
    (cluster, compliance)
}

fn merge_workspace_compliance(dir: &Path, member: &ComplianceOverrides) -> ComplianceOverrides {
    let ws_root = prpl_pkg::resolver::find_workspace_root(dir);
    let Ok(ws_manifest) = prpl_pkg::manifest::load_manifest(&ws_root) else {
        return member.clone();
    };
    match ws_manifest.workspace.and_then(|ws| ws.compliance) {
        Some(ws_comp) => ws_comp.merge_stricter(member),
        None => member.clone(),
    }
}

pub(crate) fn resolve_effective_level(args: &[String], dir: &Path) -> u8 {
    if let Some(v) = find_flag_value(args, "--level").and_then(|v| v.parse::<u8>().ok()) {
        return v;
    }
    std::fs::read_to_string(dir.join(prpl_constants::MANIFEST_FILE))
        .ok()
        .and_then(|source| prpl_config::manifest::package_level(&source))
        .unwrap_or_else(prpl_config::manifest::default_level)
}

pub(crate) fn cmd_check(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let show_types = args.iter().any(|a| a == "--types");
    let profile = find_flag_value(args, "--profile");
    if let Some(prof) = profile
        && !crate::commands_build::profile_gate::is_valid_cli_profile(prof)
    {
        eprintln!(cli_message!(option_value), "--profile");
        return 3;
    }
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(check_usage));
        return 3;
    };
    let path = Path::new(file);
    let started = std::time::Instant::now();
    let mut diags = crate::source_directory::check(path, args);
    if path.is_file()
        && let Ok((_, prog)) = read_and_parse(path)
    {
        let _ = crate::commands_build::query_dag::record_check_pipeline(file, &prog);
        if let Some(prof) = profile {
            diags.extend(crate::commands_build::profile_gate::check_cli_profile(
                &prog, file, prof,
            ));
        }
    }
    let has_errors = diags.iter().any(|d| d.severity == Severity::Error);
    crate::commands_build_shared::flush_cli_hypergraph(
        "surface:check",
        "pass:check",
        file,
        if has_errors { "error" } else { "ok" },
        1,
        u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
        args,
    );
    if show_types {
        print_type_stats(path, json);
    }
    if diags.is_empty() {
        if json && !show_types {
            println!("[]");
        }
        0
    } else {
        print_diags(&diags, json);
        if has_errors { 3 } else { 0 }
    }
}

fn print_type_stats(path: &Path, json: bool) {
    let Ok(src) = std::fs::read_to_string(path) else {
        return;
    };
    let parsed = parse(&src, &path.display().to_string());
    let stats =
        prpl_check::soundness::collect_type_stats(&parsed.program, &path.display().to_string());
    if json {
        if let Ok(out) = serde_json::to_string_pretty(&stats) {
            println!("{out}");
        }
    } else {
        println!(
            "{}: checked={} any={} unresolved={}",
            stats.source, stats.checked, stats.any, stats.unresolved
        );
        for (kind, counts) in &stats.by_kind {
            println!(
                "  {kind}: checked={} any={} unresolved={}",
                counts.checked, counts.any, counts.unresolved
            );
        }
    }
}

pub(crate) fn cmd_fix(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(fix_usage));
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!(cli_message!(cannot_read), file);
        return 3;
    };
    let Err(diags) = parse_and_check(path) else {
        println!("No fixes needed.");
        return 0;
    };
    let (patched, count) = apply_patches(&src, file, &diags);
    if count > 0 {
        if let Err(e) = std::fs::write(path, patched) {
            eprintln!(cli_message!(cannot_write), file, e);
            return 3;
        }
        println!("Applied {count} fix(es) to {file}.");
    } else {
        println!("No automated patches available.");
    }
    0
}

fn fmt_usage(args: &[String]) -> Option<u8> {
    let usage = prpl_config::cli::CLI_COMMANDS
        .iter()
        .find(|spec| spec.name == "fmt")?
        .usage;
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{usage}");
                return Some(0);
            }
            "--check" | "-c" | "--stdout" | "--max-depth" => {}
            other if other.starts_with('-') => {
                eprintln!("{usage}");
                return Some(3);
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn cmd_fmt(args: &[String]) -> u8 {
    if let Some(status) = fmt_usage(args) {
        return status;
    }
    let check_only = args.iter().any(|a| a == "--check" || a == "-c");
    let to_stdout = args.iter().any(|a| a == "--stdout");
    let max_depth = if args.iter().any(|arg| arg == "--max-depth") {
        let Some(depth) = find_flag_value(args, "--max-depth").and_then(|v| v.parse().ok()) else {
            eprintln!(cli_message!(invalid_fmt_depth));
            return 3;
        };
        depth
    } else {
        prpl_config::FmtConfig::default().max_depth
    };
    let target = Path::new(find_positional(args).unwrap_or("."));
    let mut files = Vec::new();
    if let Err(code) = collect_prpl_files_depth(target, 0, max_depth, &mut files) {
        return code;
    }
    files.sort();
    if files.is_empty() {
        eprintln!(cli_message!(no_source_files), target.display());
        return 3;
    }
    let mut non_canonical = 0usize;
    for path in &files {
        if let Err(code) = fmt_one_file(path, check_only, to_stdout, &mut non_canonical) {
            return code;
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

fn fmt_one_file(
    path: &Path,
    check_only: bool,
    to_stdout: bool,
    non_canonical: &mut usize,
) -> Result<(), u8> {
    let src = match read_and_parse(path) {
        Ok((source, _)) => source,
        Err(diags) => {
            print_diags(&diags, false);
            return Err(3);
        }
    };
    if check_only {
        if !is_canonical(&src) {
            println!(
                "not canonical: {}\nFix: run prpl fmt {}.",
                path.display(),
                path.display()
            );
            *non_canonical += 1;
        }
        return Ok(());
    }
    let Some(formatted) = checked_format(&src, path) else {
        return Err(3);
    };
    if to_stdout {
        print!("{formatted}");
        return Ok(());
    }
    if formatted != src
        && let Err(e) = std::fs::write(path, formatted)
    {
        eprintln!(cli_message!(cannot_write), path.display(), e);
        return Err(3);
    }
    Ok(())
}

fn checked_format(src: &str, path: &Path) -> Option<String> {
    match format_source_checked(src, &path.display().to_string()) {
        Ok(text) => Some(text),
        Err(diags) => {
            print_diags(&diags, false);
            None
        }
    }
}

fn collect_prpl_files_depth(
    target: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<std::path::PathBuf>,
) -> Result<(), u8> {
    if target.is_file() {
        out.push(target.to_path_buf());
        return Ok(());
    }
    if !target.is_dir() || (max_depth > 0 && depth >= max_depth) {
        return Ok(());
    }
    let entries = std::fs::read_dir(target).map_err(|error| {
        eprintln!(cli_message!(file_read_error), target.display(), error);
        3
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            eprintln!(cli_message!(file_read_error), target.display(), error);
            3
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if prpl_constants::is_skipped_dir(&name) {
            continue;
        }
        if path.is_dir() {
            collect_prpl_files_depth(&path, depth + 1, max_depth, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some(prpl_constants::PRPL_FILE_EXT) {
            out.push(path);
        }
    }
    Ok(())
}

fn inspect_entry(
    file: &str,
) -> Result<
    (
        prpl_syntax::parser::ParseOutput,
        Vec<prpl_syntax::parser::PatternBinding>,
    ),
    Vec<Diagnostic>,
> {
    let path = Path::new(file);
    let source = read_source(path)?;
    let (mut parsed, bindings) = prpl_syntax::parser::parse_with_bindings(&source, file);
    let files = prpl_pkg::project::disk_sources(path)
        .map_err(|e| vec![prpl_diag::driver::source_read(file, 1, file, &e)])?;
    prpl_pkg::project::prepend(
        &mut parsed,
        files
            .iter()
            .map(|(path, text)| (path.as_path(), text.as_str())),
    );
    let entry = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let workspace = prpl_pkg::bundle::workspace::Workspace::load(&entry, None);
    parsed
        .diags
        .extend(workspace.link(&entry, &mut parsed.program));
    if !parsed.diags.is_empty() {
        return Err(parsed.diags);
    }
    Ok((parsed, bindings))
}

pub(crate) fn cmd_ast(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(ast_usage));
        return 3;
    };
    let (parsed, bindings) = match inspect_entry(file) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, json);
            return 3;
        }
    };
    let prog = parsed.program;
    let (mut meta, _) = check_compliance_and_security(&prog, &ComplianceConfig::default(), file);
    meta.bindings = bindings;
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
    let cbom_opt = crate::commands_audit::cbom::parse_cbom_flag(args);
    let profile = find_flag_value(args, "--profile");
    if let Some(prof) = profile
        && !crate::commands_build::profile_gate::is_valid_cli_profile(prof)
    {
        eprintln!(cli_message!(option_value), "--profile");
        return 3;
    }
    let target_str = find_positional(args).unwrap_or(".");
    let target_path = Path::new(target_str);
    if !target_path.exists() {
        eprintln!(cli_message!(security_usage));
        return 3;
    }
    let (pkg_dir, prpl_files) = collect_sec_targets(target_path);
    if prpl_files.is_empty() && !pkg_dir.join("pkg.toml").is_file() {
        eprintln!(cli_message!(security_usage));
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
        if let Some(prof) = profile {
            findings.extend(crate::commands_build::profile_gate::check_cli_profile(
                &prog,
                &file_label,
                prof,
            ));
        }
    }

    let audit = collect_manifest_audit(&pkg_dir, &mut findings);
    if let Some(cbom_target) = cbom_opt {
        return emit_sec_cbom(&pkg_dir, target_path, profile, cbom_target, &findings);
    }
    print_sec_report(json, &findings, &hatches, &audit);
    u8::from(findings.iter().any(|f| f.code.starts_with('E')))
}

fn emit_sec_cbom(
    pkg_dir: &Path,
    target_path: &Path,
    profile: Option<&str>,
    cbom_target: crate::commands_audit::cbom::CbomTarget<'_>,
    findings: &[Diagnostic],
) -> u8 {
    let manifest = load_manifest(pkg_dir).ok();
    let root_name = manifest
        .as_ref()
        .and_then(|m| m.package.as_ref())
        .map_or("workspace", |p| p.name.as_str());
    let root_ver = manifest
        .as_ref()
        .and_then(|m| m.package.as_ref())
        .map_or("0.0.0", |p| p.version.as_str());
    let effective_profile = profile
        .or_else(|| {
            manifest
                .as_ref()
                .and_then(|m| m.security.crypto_profile.as_deref())
        })
        .unwrap_or("standard");
    crate::commands_audit::cbom::emit_cbom_document(
        target_path,
        root_name,
        root_ver,
        effective_profile,
        cbom_target,
        findings,
    )
}

fn print_sec_report(
    json: bool,
    findings: &[Diagnostic],
    hatches: &[String],
    audit: &ManifestAuditSummary,
) {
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
        return;
    }
    for d in findings {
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
    sec_diags.retain(|d| {
        matches!(
            d.code.as_str(),
            prpl_diag::code::E016 | prpl_diag::code::E035 | prpl_diag::code::E036
        )
    });
    findings.extend(sec_diags);
    for d in check_package_graph(file_path, prog) {
        if matches!(
            d.code.as_str(),
            prpl_diag::code::E015
                | prpl_diag::code::E033
                | prpl_diag::code::E049
                | prpl_diag::code::E052
        ) {
            findings.push(d);
        }
    }
    collect_source_hatches(prog, file_label, hatches);
    for (idx, line_txt) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line_txt.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if prpl_check::compliance::source_has_secret(line_txt)
            && !findings.iter().any(|d| {
                d.code == prpl_diag::code::E035 && d.line == line_no && d.file == file_label
            })
        {
            findings.push(prpl_diag::security::source_secret(file_label, line_no));
        }
        if has_weak_crypto_token(line_txt)
            && !findings.iter().any(|d| {
                d.code == prpl_diag::code::E036 && d.line == line_no && d.file == file_label
            })
        {
            findings.push(prpl_diag::security::weak_cryptography(file_label, line_no));
        }
    }
}

pub(crate) fn collect_source_hatches(
    prog: &prpl_syntax::ast::Program,
    label: &str,
    hatches: &mut Vec<String>,
) {
    use prpl_syntax::ast::Item;
    for item in &prog.items {
        let (outer, item) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            _ => (&[][..], item),
        };
        match item {
            Item::ExternDecl(extern_fn) => hatches.push(format!(
                cli_message!(extern_hatch),
                label, extern_fn.line, extern_fn.name
            )),
            Item::FnDecl(function) => {
                for decorator in outer.iter().chain(&function.decorators) {
                    if prpl_constants::ESCAPE_HATCH_DECORATORS.contains(&decorator.name.as_str()) {
                        hatches.push(format!(
                            cli_message!(function_hatch),
                            label, decorator.line, decorator.name, function.name
                        ));
                    }
                }
            }
            _ => {}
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
        eprintln!(cli_message!(shake_usage));
        return 3;
    };
    let (parsed, _) = match inspect_entry(file) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let prog = parsed.program;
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
