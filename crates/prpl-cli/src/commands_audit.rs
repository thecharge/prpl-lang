//! Enterprise package review (`prpl audit`), built-in offline spell checking (`prpl spell`),
//! and attribution/version summary (`prpl about`).

use crate::commands_core::{find_positional, print_diags};
use prpl_check::check_compliance_and_security;
use prpl_diag::Diagnostic;
use prpl_diag::cli_message;
use prpl_pkg::{
    ComplianceConfig, LicenseSubject, Manifest, ValidationContext, check_package_graph,
    evaluate_license_policy, load_manifest, load_package, load_workspace, render_cyclonedx_sbom,
    validate_manifest,
};
use prpl_spell::{SpellChecker, SpellIssue};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

mod board;
pub(crate) mod cbom;

pub(crate) fn cmd_about() -> u8 {
    println!("PRPL {}", prpl_stdlib_meta::PRPL_VERSION);
    println!("{}", prpl_stdlib_meta::PRPL_ABOUT);
    println!("Author: {}", prpl_stdlib_meta::PRPL_AUTHOR);
    println!("Website: {}", prpl_stdlib_meta::PRPL_WEBSITE);
    println!("License: {}", prpl_stdlib_meta::PRPL_LICENSE);
    println!("Repository: https://github.com/thecharge/prpl-lang");
    0
}

pub(crate) fn cmd_audit(args: &[String]) -> u8 {
    let json_mode = args.iter().any(|a| a == "--json");
    let sbom_mode = args.iter().any(|a| a == "--sbom");
    let cbom_opt = cbom::parse_cbom_flag(args);
    let cli_profile = crate::commands_core::find_flag_value(args, "--profile");
    if let Some(prof) = cli_profile
        && !crate::commands_build::profile_gate::is_valid_cli_profile(prof)
    {
        eprintln!(cli_message!(option_value), "--profile");
        return 3;
    }
    let licenses_only = args.iter().any(|a| a == "--licenses");
    let strict = args.iter().any(|a| a == "--strict");
    let dir = Path::new(find_audit_positional(args).unwrap_or("."));

    let manifest = match load_manifest(dir) {
        Ok(m) => m,
        Err(d) => {
            print_diags(&[*d], json_mode);
            return 3;
        }
    };

    let mut findings = validate_manifest(
        &manifest,
        "pkg.toml",
        &ValidationContext {
            pkg_dir: Some(dir),
            publish_mode: false,
            ..ValidationContext::default()
        },
    );
    let mut subjects = Vec::new();
    let mut seen_dirs = BTreeSet::new();
    let mut hatches = Vec::new();
    let mut spell_issues = Vec::new();

    let mut root_spell = manifest.spell.clone();
    root_spell.load_dictionary_file(dir);
    audit_workspace_or_package(
        dir,
        &manifest,
        &root_spell,
        &mut seen_dirs,
        &mut subjects,
        &mut findings,
        &mut hatches,
        &mut spell_issues,
    );

    let (exceptions, lic_diags) =
        evaluate_license_policy(&manifest.licenses, &subjects, "pkg.toml");
    findings.extend(lic_diags);
    if let Some(prof) = cli_profile {
        apply_cli_profile_to_dir(dir, prof, &mut findings);
    }
    if let Some(cbom_target) = cbom_opt {
        return emit_audit_cbom_output(dir, &manifest, cli_profile, cbom_target, &findings);
    }
    if sbom_mode {
        return emit_audit_sbom(&manifest, &subjects, &exceptions, &findings);
    }
    emit_audit_report(
        &subjects,
        &findings,
        &hatches,
        &spell_issues,
        json_mode,
        licenses_only,
        strict,
    )
}

#[allow(clippy::too_many_arguments)]
fn audit_workspace_or_package(
    dir: &Path,
    manifest: &Manifest,
    root_spell: &prpl_spell::SpellConfig,
    seen_dirs: &mut BTreeSet<PathBuf>,
    subjects: &mut Vec<LicenseSubject>,
    findings: &mut Vec<Diagnostic>,
    hatches: &mut Vec<String>,
    spell_issues: &mut Vec<SpellIssue>,
) {
    if manifest.workspace.is_some() {
        match load_workspace(dir) {
            Ok(ws) => {
                for m in ws.members.values() {
                    audit_package_dir(
                        &m.dir,
                        &m.manifest,
                        root_spell,
                        seen_dirs,
                        subjects,
                        findings,
                        hatches,
                        spell_issues,
                    );
                }
            }
            Err(ds) => findings.extend(ds),
        }
    } else {
        audit_package_dir(
            dir,
            manifest,
            root_spell,
            seen_dirs,
            subjects,
            findings,
            hatches,
            spell_issues,
        );
    }
}

fn emit_audit_cbom_output(
    dir: &Path,
    manifest: &Manifest,
    cli_profile: Option<&str>,
    cbom_target: cbom::CbomTarget<'_>,
    findings: &[Diagnostic],
) -> u8 {
    let root_name = manifest
        .package
        .as_ref()
        .map_or("workspace", |p| p.name.as_str());
    let root_ver = manifest
        .package
        .as_ref()
        .map_or("0.0.0", |p| p.version.as_str());
    let profile = cli_profile
        .or(manifest.security.crypto_profile.as_deref())
        .unwrap_or("standard");
    cbom::emit_cbom_document(dir, root_name, root_ver, profile, cbom_target, findings)
}

fn emit_audit_sbom(
    manifest: &Manifest,
    subjects: &[LicenseSubject],
    exceptions: &[prpl_pkg::AppliedLicenseException],
    findings: &[Diagnostic],
) -> u8 {
    let root_name = manifest
        .package
        .as_ref()
        .map_or("workspace", |p| p.name.as_str());
    let root_ver = manifest
        .package
        .as_ref()
        .map_or("0.0.0", |p| p.version.as_str());
    println!(
        "{}",
        render_cyclonedx_sbom(root_name, root_ver, subjects, exceptions)
    );
    u8::from(!findings.is_empty())
}

fn find_audit_positional(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if matches!(arg.as_str(), "--cbom" | "--profile") {
            skip_next = true;
            continue;
        }
        if !arg.starts_with('-') {
            return Some(arg.as_str());
        }
    }
    None
}

fn apply_cli_profile_to_dir(dir: &Path, profile: &str, findings: &mut Vec<Diagnostic>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.extension().and_then(|s| s.to_str()) == Some("prpl")
            && let Ok((_, prog)) = crate::commands_core::read_and_parse(&path)
        {
            let label = path.display().to_string();
            findings.extend(crate::commands_build::profile_gate::check_cli_profile(
                &prog, &label, profile,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_package_dir(
    dir: &Path,
    manifest: &Manifest,
    inherited_spell: &prpl_spell::SpellConfig,
    seen_dirs: &mut BTreeSet<PathBuf>,
    subjects: &mut Vec<LicenseSubject>,
    findings: &mut Vec<Diagnostic>,
    hatches: &mut Vec<String>,
    spell_issues: &mut Vec<SpellIssue>,
) {
    let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if !seen_dirs.insert(canon) {
        return;
    }
    if let Some(pkg) = &manifest.package {
        let major = pkg.version.split('.').next().unwrap_or("0");
        subjects.push(LicenseSubject {
            identity: format!("{}@{major}", pkg.name),
            version: pkg.version.clone(),
            license: pkg.license.clone(),
            owner: pkg.owner.clone(),
            authors: pkg.authors.clone(),
            chain: vec![pkg.name.clone()],
            freeze_reason: None,
        });
        let (loaded, load_diags) = load_package(dir, &pkg.name, false);
        findings.extend(load_diags);
        let mut spell_cfg = inherited_spell.clone();
        spell_cfg
            .extra_words
            .extend(manifest.spell.extra_words.clone());
        spell_cfg.ignore.extend(manifest.spell.ignore.clone());
        spell_cfg
            .exclude_paths
            .extend(manifest.spell.exclude_paths.clone());
        if manifest.spell.dictionary_file.is_some() {
            spell_cfg
                .dictionary_file
                .clone_from(&manifest.spell.dictionary_file);
            spell_cfg.load_dictionary_file(dir);
        }
        let checker = SpellChecker::new(spell_cfg);
        for pf in &loaded.files {
            let file_path = dir.join(&pf.file);
            let Ok(src) = fs::read_to_string(&file_path) else {
                continue;
            };
            audit_source_file(
                &pf.file,
                &file_path,
                &src,
                &manifest.compliance.resolve(2),
                &checker,
                findings,
                hatches,
                spell_issues,
            );
        }
    }
    for (dep_name, dep) in &manifest.dependencies {
        let detailed = dep.detailed();
        let dep_dir = if let Some(rel) = detailed.path.as_deref() {
            Some(dir.join(rel))
        } else {
            let cache_root = dir.join(prpl_constants::CACHE_DIR_NAME);
            let git_dir = cache_root.join("git").join(dep_name);
            let reg_dir = cache_root.join("registry").join(dep_name);
            if git_dir.is_dir() {
                Some(git_dir)
            } else if reg_dir.is_dir() {
                Some(reg_dir)
            } else {
                None
            }
        };
        if let Some(dep_dir) = dep_dir
            && let Ok(dep_manifest) = load_manifest(&dep_dir)
        {
            audit_package_dir(
                &dep_dir,
                &dep_manifest,
                inherited_spell,
                seen_dirs,
                subjects,
                findings,
                hatches,
                spell_issues,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_source_file(
    label: &str,
    file_path: &Path,
    src: &str,
    compliance: &ComplianceConfig,
    checker: &SpellChecker,
    findings: &mut Vec<Diagnostic>,
    hatches: &mut Vec<String>,
    spell_issues: &mut Vec<SpellIssue>,
) {
    let parsed = prpl_syntax::parse(src, label);
    findings.extend(parsed.diags);
    let (_, sec_diags) = check_compliance_and_security(&parsed.program, compliance, label);
    findings.extend(sec_diags);
    findings.extend(check_package_graph(file_path, &parsed.program));
    crate::commands_core::collect_source_hatches(&parsed.program, label, hatches);
    spell_issues.extend(checker.check_prpl(label, src));
}

fn emit_audit_report(
    subjects: &[LicenseSubject],
    findings: &[Diagnostic],
    hatches: &[String],
    spell_issues: &[SpellIssue],
    json_mode: bool,
    licenses_only: bool,
    strict: bool,
) -> u8 {
    let has_errors = findings.iter().any(|d| {
        matches!(
            d.severity,
            prpl_diag::Severity::Error | prpl_diag::Severity::Fault
        )
    });
    let failed = has_errors || (strict && (!findings.is_empty() || !spell_issues.is_empty()));
    if json_mode {
        let payload = serde_json::json!({
            "packages_audited": subjects.len(),
            "licenses": subjects.iter().map(|s| serde_json::json!({
                "identity": s.identity,
                "version": s.version,
                "license": s.license,
                "owner": s.owner,
            })).collect::<Vec<_>>(),
            "findings": findings,
            "escape_hatches": hatches,
            "spell_issues": spell_issues.len(),
            "passed": !failed,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
        );
        return u8::from(failed);
    }
    if licenses_only {
        for s in subjects {
            println!(
                "{} ({}) — {} [owner: {}]",
                s.identity,
                s.version,
                s.license.as_deref().unwrap_or("UNLICENSED"),
                s.owner.as_deref().unwrap_or("unknown")
            );
        }
        return u8::from(failed);
    }
    println!(
        "PRPL Package Audit: {} package(s), {} finding(s), {} escape hatch(es), {} spell warning(s).",
        subjects.len(),
        findings.len(),
        hatches.len(),
        spell_issues.len()
    );
    if !findings.is_empty() {
        print_diags(findings, false);
    }
    for h in hatches {
        println!("  escape hatch: {h}");
    }
    u8::from(failed)
}

/// Collect transitive license subjects starting at `dir` for `prpl publish` SBOM generation.
pub(crate) fn collect_transitive_license_subjects(
    dir: &Path,
    manifest: &Manifest,
) -> Vec<LicenseSubject> {
    let mut subjects = Vec::new();
    let mut seen = BTreeSet::new();
    collect_subjects_rec(dir, manifest, &mut seen, &mut subjects);
    subjects
}

fn collect_subjects_rec(
    dir: &Path,
    manifest: &Manifest,
    seen: &mut BTreeSet<PathBuf>,
    subjects: &mut Vec<LicenseSubject>,
) {
    let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if !seen.insert(canon) {
        return;
    }
    if let Some(pkg) = &manifest.package {
        subjects.push(LicenseSubject {
            identity: format!("{}@{}", pkg.name, pkg.version),
            version: pkg.version.clone(),
            license: pkg.license.clone(),
            owner: pkg.owner.clone(),
            authors: pkg.authors.clone(),
            chain: vec![pkg.name.clone()],
            freeze_reason: None,
        });
    }
    for dep in manifest.dependencies.values() {
        if let Some(rel) = dep.detailed().path.as_deref() {
            let dep_dir = dir.join(rel);
            if let Ok(dep_manifest) = load_manifest(&dep_dir) {
                collect_subjects_rec(&dep_dir, &dep_manifest, seen, subjects);
            }
        }
    }
}

pub(crate) fn cmd_config(args: &[String]) -> u8 {
    if args.iter().any(|arg| arg == "--board") {
        return board::report(args);
    }
    let manifest = prpl_config::CompilerConfigManifest::default();
    if args.iter().any(|a| a == "--json") {
        println!("{}", manifest.to_json_pretty());
        return 0;
    }
    if args.iter().any(|a| a == "--markdown" || a == "--md") {
        print!("{}", manifest.to_markdown());
        return 0;
    }
    println!("{}", manifest.to_json_pretty());
    0
}

pub(crate) fn cmd_diag(args: &[String]) -> u8 {
    if args.iter().any(|a| a == "--markdown" || a == "--md") {
        print!("{}", prpl_diag::render_catalog_markdown());
        return 0;
    }
    if args.iter().any(|a| a == "--json") {
        let rows: Vec<serde_json::Value> = prpl_diag::CATALOG
            .iter()
            .map(|e| {
                serde_json::json!({
                    "code": e.code,
                    "severity": format!("{:?}", e.severity).to_lowercase(),
                    "rule": e.rule,
                    "summary": e.summary,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).unwrap_or_else(|_| "[]".to_owned())
        );
        return 0;
    }
    if let Some(code) = find_positional(args) {
        if let Some(entry) = prpl_diag::lookup_code(code) {
            println!(
                "{} ({:?}, {}): {}",
                entry.code, entry.severity, entry.rule, entry.summary
            );
            return 0;
        }
        eprintln!(cli_message!(unknown_diagnostic), code);
        return 3;
    }
    print!("{}", prpl_diag::render_catalog_markdown());
    0
}
