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

pub(crate) fn cmd_about() -> u8 {
    println!("PRPL {}", prpl_stdlib::PRPL_VERSION);
    println!("{}", prpl_stdlib::PRPL_ABOUT);
    println!("Author: {}", prpl_stdlib::PRPL_AUTHOR);
    println!("Website: {}", prpl_stdlib::PRPL_WEBSITE);
    println!("License: {}", prpl_stdlib::PRPL_LICENSE);
    println!("Repository: https://github.com/thecharge/prpl-lang");
    0
}

pub(crate) fn cmd_audit(args: &[String]) -> u8 {
    let json_mode = args.iter().any(|a| a == "--json");
    let sbom_mode = args.iter().any(|a| a == "--sbom");
    let cbom_opt = parse_cbom_flag(args);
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

    if manifest.workspace.is_some() {
        match load_workspace(dir) {
            Ok(ws) => {
                for m in ws.members.values() {
                    audit_package_dir(
                        &m.dir,
                        &m.manifest,
                        &root_spell,
                        &mut seen_dirs,
                        &mut subjects,
                        &mut findings,
                        &mut hatches,
                        &mut spell_issues,
                    );
                }
            }
            Err(ds) => findings.extend(ds),
        }
    } else {
        audit_package_dir(
            dir,
            &manifest,
            &root_spell,
            &mut seen_dirs,
            &mut subjects,
            &mut findings,
            &mut hatches,
            &mut spell_issues,
        );
    }

    let (exceptions, lic_diags) =
        evaluate_license_policy(&manifest.licenses, &subjects, "pkg.toml");
    findings.extend(lic_diags);
    if let Some(cbom_target) = cbom_opt {
        return emit_audit_cbom(dir, &manifest, cbom_target);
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

#[derive(Clone, Copy)]
enum CbomTarget<'a> {
    Stdout,
    File(&'a str),
}

fn parse_cbom_flag(args: &[String]) -> Option<CbomTarget<'_>> {
    let pos = args.iter().position(|a| a == "--cbom")?;
    let next = args.get(pos + 1).map(String::as_str);
    match next {
        Some(p) if !p.starts_with('-') => Some(CbomTarget::File(p)),
        _ => Some(CbomTarget::Stdout),
    }
}

fn find_audit_positional(args: &[String]) -> Option<&str> {
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--cbom" {
            skip_next = true;
            continue;
        }
        if !arg.starts_with('-') {
            return Some(arg.as_str());
        }
    }
    None
}

struct CbomRule {
    needle: &'static str,
    bom_ref: &'static str,
    name: &'static str,
    primitive: &'static str,
    param_set: &'static str,
    oid: &'static str,
    nist_level: u8,
    usg_status: &'static str,
}

const CBOM_RULES: &[CbomRule] = &[
    CbomRule {
        needle: "mlkem1024_",
        bom_ref: "crypto/ml-kem-1024",
        name: "ML-KEM-1024",
        primitive: "kem",
        param_set: "1024",
        oid: "2.16.840.1.101.3.4.4.3",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "mlkem768_",
        bom_ref: "crypto/ml-kem-768",
        name: "ML-KEM-768",
        primitive: "kem",
        param_set: "768",
        oid: "2.16.840.1.101.3.4.4.2",
        nist_level: 3,
        usg_status: "nist-approved",
    },
    CbomRule {
        needle: "x25519_mlkem768_",
        bom_ref: "crypto/x25519-ml-kem-768",
        name: "X25519MLKEM768",
        primitive: "kem",
        param_set: "768",
        oid: "1.3.6.1.4.1.22554.5.7.1",
        nist_level: 3,
        usg_status: "hybrid-transition",
    },
    CbomRule {
        needle: "p384_mlkem1024_",
        bom_ref: "crypto/secp384r1-ml-kem-1024",
        name: "SecP384r1MLKEM1024",
        primitive: "kem",
        param_set: "1024",
        oid: "1.3.6.1.4.1.22554.5.7.2",
        nist_level: 5,
        usg_status: "hybrid-transition",
    },
    CbomRule {
        needle: "mldsa87_",
        bom_ref: "crypto/ml-dsa-87",
        name: "ML-DSA-87",
        primitive: "signature",
        param_set: "87",
        oid: "2.16.840.1.101.3.4.3.19",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "mldsa65_",
        bom_ref: "crypto/ml-dsa-65",
        name: "ML-DSA-65",
        primitive: "signature",
        param_set: "65",
        oid: "2.16.840.1.101.3.4.3.18",
        nist_level: 3,
        usg_status: "nist-approved",
    },
    CbomRule {
        needle: "slh_dsa_256f_",
        bom_ref: "crypto/slh-dsa-shake-256f",
        name: "SLH-DSA-SHAKE-256f",
        primitive: "signature",
        param_set: "256f",
        oid: "2.16.840.1.101.3.4.3.31",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "lms_sha256_192_",
        bom_ref: "crypto/lms-sha256-192",
        name: "LMS-SHA256/192",
        primitive: "signature",
        param_set: "192",
        oid: "1.2.840.113549.1.9.16.3.17",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "ed25519_",
        bom_ref: "crypto/ed25519",
        name: "Ed25519",
        primitive: "signature",
        param_set: "25519",
        oid: "1.3.101.112",
        nist_level: 0,
        usg_status: "deprecated-2027",
    },
    CbomRule {
        needle: "x25519_",
        bom_ref: "crypto/x25519",
        name: "X25519",
        primitive: "key-agree",
        param_set: "25519",
        oid: "1.3.101.110",
        nist_level: 0,
        usg_status: "deprecated-2028",
    },
    CbomRule {
        needle: "aes256_gcm_",
        bom_ref: "crypto/aes-256-gcm",
        name: "AES-256-GCM",
        primitive: "ae",
        param_set: "256",
        oid: "2.16.840.1.101.3.4.1.46",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "sha3_256",
        bom_ref: "crypto/sha3-256",
        name: "SHA3-256",
        primitive: "hash",
        param_set: "256",
        oid: "2.16.840.1.101.3.4.2.8",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
    CbomRule {
        needle: "sha3_512",
        bom_ref: "crypto/sha3-512",
        name: "SHA3-512",
        primitive: "hash",
        param_set: "512",
        oid: "2.16.840.1.101.3.4.2.10",
        nist_level: 5,
        usg_status: "cnsa2-approved",
    },
];

fn collect_cbom_assets(
    dir: &Path,
    found: &mut std::collections::BTreeMap<&'static str, (BTreeSet<String>, &'static CbomRule)>,
    tls_files: &mut BTreeSet<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !matches!(name, "target" | ".git" | ".prpl") {
                collect_cbom_assets(&path, found, tls_files);
            }
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some("prpl") {
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let label = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("src.prpl");
        let lower = src.to_ascii_lowercase();
        for rule in CBOM_RULES {
            if lower.contains(rule.needle) {
                found
                    .entry(rule.bom_ref)
                    .or_insert_with(|| (BTreeSet::new(), rule))
                    .0
                    .insert(label.to_owned());
            }
        }
        if lower.contains("serve_tls") || lower.contains("tls_") || lower.contains("https://") {
            tls_files.insert(label.to_owned());
        }
    }
}

fn build_cbom_components(dir: &Path, profile: &str) -> Vec<serde_json::Value> {
    let mut found = std::collections::BTreeMap::new();
    let mut tls_files = BTreeSet::new();
    collect_cbom_assets(dir, &mut found, &mut tls_files);
    let mut components: Vec<serde_json::Value> = found
        .values()
        .map(|(files, rule)| {
            let file_list: Vec<&str> = files.iter().map(String::as_str).collect();
            serde_json::json!({
                "type": "cryptographic-asset",
                "bom-ref": rule.bom_ref,
                "name": rule.name,
                "cryptoProperties": {
                    "assetType": "algorithm",
                    "oid": rule.oid,
                    "algorithmProperties": {
                        "primitive": rule.primitive,
                        "parameterSetIdentifier": rule.param_set,
                        "nistQuantumSecurityLevel": rule.nist_level,
                    }
                },
                "properties": [
                    { "name": "prpl:usg_2026_status", "value": rule.usg_status },
                    { "name": "prpl:source_files", "value": file_list.join(",") }
                ]
            })
        })
        .collect();
    if !tls_files.is_empty() {
        let tls_ver = if profile == "pqc-cnsa2" {
            "1.3"
        } else {
            "1.2+"
        };
        let kem_group = if profile == "pqc-cnsa2" {
            "MLKEM1024:SecP384r1MLKEM1024"
        } else {
            "X25519MLKEM768:SecP256r1MLKEM768:SecP384r1MLKEM1024:MLKEM1024"
        };
        let usg_tls = if profile == "pqc-cnsa2" {
            "cnsa2-approved"
        } else {
            "hybrid-transition"
        };
        components.push(serde_json::json!({
            "type": "cryptographic-asset",
            "bom-ref": "protocol/tls",
            "name": format!("TLS {tls_ver}"),
            "cryptoProperties": {
                "assetType": "protocol",
                "protocolProperties": {
                    "type": "tls",
                    "version": tls_ver,
                    "cryptoRefArray": [kem_group]
                }
            },
            "properties": [
                { "name": "prpl:usg_2026_status", "value": usg_tls }
            ]
        }));
    }
    components
}

fn emit_audit_cbom(dir: &Path, manifest: &Manifest, out_target: CbomTarget<'_>) -> u8 {
    let root_name = manifest
        .package
        .as_ref()
        .map_or("workspace", |p| p.name.as_str());
    let root_ver = manifest
        .package
        .as_ref()
        .map_or("0.0.0", |p| p.version.as_str());
    let profile = manifest
        .security
        .crypto_profile
        .as_deref()
        .unwrap_or("standard");
    let doc = serde_json::json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": root_name,
                "version": root_ver,
            },
            "properties": [
                { "name": "prpl:crypto_profile", "value": profile }
            ]
        },
        "components": build_cbom_components(dir, profile),
    });
    let rendered = serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_owned());
    match out_target {
        CbomTarget::File(path) => {
            if fs::write(path, format!("{rendered}\n")).is_err() {
                return 3;
            }
        }
        CbomTarget::Stdout => println!("{rendered}"),
    }
    0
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
