//! Built-in quality scorecard, `SemVer` breaking-change detector, unified supply-chain gate,
//! and SARIF 2.1.0 / JSON / HTML reporters (`prpl quality`, Tasks 15.12 & 15.14).

use prpl_check::compliance::{
    FunctionQualityMetrics, SqaleDebt, analyze_program_quality, compute_sqale_debt,
};
use prpl_check::lint::{PedanticFinding, check_pedantic_lints};
use prpl_config::quality::{QualityProfile, ResolvedQualityThresholds};
use prpl_diag::{cli_message, error_text};
use prpl_pkg::{
    ApiSurface, BumpKind, LicenseSubject, Manifest, SurfaceDiff, ValidationContext,
    diff_api_surface, enforce_manifest_freezes, evaluate_license_policy, extract_api_surface,
    load_manifest, load_package, validate_manifest,
};
use prpl_query::quality_metrics::{
    ArchLayerRule, ArchPolicy, ArchitectureReport, DeadCodeReport, DuplicationReport,
    PackageSafetyInput, SafetyDensityReport, analyze_dead_code, analyze_duplication,
    analyze_safety_density, check_architecture_rules,
};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// One gate violation emitted into text, JSON, SARIF 2.1.0, and HTML scorecards.
#[derive(Debug, Clone)]
pub struct GateFinding {
    /// Machine-readable rule identifier (e.g. `Q001`..`Q012`, `ARCH001`, `SEMVER001`, `SC001`).
    pub rule_id: String,
    /// Severity (`"error"` or `"warning"`).
    pub level: String,
    /// Source file path.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// Plain-English explanation.
    pub message: String,
}

/// Unified supply-chain gate summary (licenses, freezes, manifest/security checks).
#[derive(Debug, Clone)]
pub struct SupplyChainGateSummary {
    /// True when zero supply-chain violations exist.
    pub passed: bool,
    /// License policy violations.
    pub license_violations: Vec<String>,
    /// Audited `[[freeze]]` violations.
    pub freeze_violations: Vec<String>,
    /// Manifest/security policy violations.
    pub policy_violations: Vec<String>,
}

/// Complete machine-readable quality & supply-chain scorecard.
#[derive(Debug, Clone)]
pub struct QualityScorecard {
    /// Package or workspace name.
    pub package: String,
    /// Active quality profile (`standard`, `strict`, `enterprise`, `safety`).
    pub profile: String,
    /// Resolved thresholds applied to this run.
    pub thresholds: ResolvedQualityThresholds,
    /// True when all hard-rule gates passed.
    pub gate_passed: bool,
    /// Total lines of code analyzed.
    pub total_loc: usize,
    /// Highest function Cognitive Complexity observed.
    pub max_cognitive: usize,
    /// Highest function Cyclomatic Complexity observed.
    pub max_cyclomatic: usize,
    /// Lowest Maintainability Index observed (`0..=100`).
    pub min_maintainability_index: f64,
    /// Aggregated SQALE technical debt and A–E rating.
    pub sqale: SqaleDebt,
    /// Per-function complexity/Halstead/MI metrics.
    pub functions: Vec<FunctionQualityMetrics>,
    /// `HyperVec` Type 1–3 duplication report.
    pub duplication: DuplicationReport,
    /// `knip`-style dead code & unused export/dep report.
    pub dead_code: DeadCodeReport,
    /// `cargo-geiger`-style escape-hatch & FFI safety density.
    pub safety: SafetyDensityReport,
    /// `dependency-cruiser`-style architectural layer & cycle report.
    pub architecture: ArchitectureReport,
    /// Optional `SemVer` API surface diff against `--semver-baseline`.
    pub semver_diff: Option<SurfaceDiff>,
    /// Unified supply-chain gate summary.
    pub supply_chain: SupplyChainGateSummary,
    /// Pedantic lint findings.
    pub pedantic_findings: Vec<PedanticFinding>,
    /// All gate violations for CI and SARIF output.
    pub findings: Vec<GateFinding>,
}

struct QualityCliOpts {
    dir: PathBuf,
    gate: bool,
    format: String,
    profile_override: Option<QualityProfile>,
    semver_baseline: Option<PathBuf>,
    output: Option<PathBuf>,
}

pub(crate) fn cmd_quality(args: &[String]) -> u8 {
    let opts = match parse_quality_args(args) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!(cli_message!(quality_error), msg);
            return 3;
        }
    };
    let manifest = match load_manifest(&opts.dir) {
        Ok(m) => m,
        Err(d) => {
            eprintln!(cli_message!(quality_diag_error), d.code, d.message);
            return 3;
        }
    };
    let scorecard = match build_scorecard(&opts, &manifest) {
        Ok(s) => s,
        Err(msg) => {
            eprintln!(cli_message!(quality_error), msg);
            return 3;
        }
    };
    let rendered = match opts.format.as_str() {
        "json" => render_json_scorecard(&scorecard),
        "sarif" => render_sarif(&scorecard),
        "html" => render_html_scorecard(&scorecard),
        "text" => render_text_scorecard(&scorecard),
        other => {
            eprintln!(cli_message!(quality_unknown_format), other);
            return 3;
        }
    };
    if let Some(out_path) = &opts.output {
        if let Err(err) = fs::write(out_path, &rendered) {
            eprintln!(cli_message!(quality_write_error), out_path.display(), err);
            return 3;
        }
    } else {
        println!("{rendered}");
    }
    u8::from(opts.gate && !scorecard.gate_passed)
}

fn parse_quality_args(args: &[String]) -> Result<QualityCliOpts, String> {
    let mut dir = PathBuf::from(".");
    let mut gate = false;
    let mut format = "text".to_owned();
    let mut profile_override = None;
    let mut semver_baseline = None;
    let mut output = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--gate" => gate = true,
            "--format" => {
                i += 1;
                format.clone_from(args.get(i).ok_or(error_text!(quality_format_value))?);
            }
            "--profile" => {
                i += 1;
                let raw = args.get(i).ok_or(error_text!(quality_profile_value))?;
                profile_override = Some(
                    QualityProfile::parse(raw)
                        .ok_or_else(|| format!(error_text!(quality_unknown_profile), raw))?,
                );
            }
            "--semver-baseline" => {
                i += 1;
                let p = args
                    .get(i)
                    .ok_or(error_text!(quality_semver_baseline_path))?;
                semver_baseline = Some(PathBuf::from(p));
            }
            "--output" => {
                i += 1;
                let p = args.get(i).ok_or(error_text!(quality_output_path))?;
                output = Some(PathBuf::from(p));
            }
            flag if flag.starts_with('-') => {
                return Err(format!(error_text!(quality_unknown_flag), flag));
            }
            pos => dir = PathBuf::from(pos),
        }
        i += 1;
    }
    Ok(QualityCliOpts {
        dir,
        gate,
        format,
        profile_override,
        semver_baseline,
        output,
    })
}

fn build_scorecard(opts: &QualityCliOpts, manifest: &Manifest) -> Result<QualityScorecard, String> {
    let mut qcfg = manifest.quality.clone();
    if let Some(p) = opts.profile_override {
        qcfg.profile = p;
    }
    let thresholds = qcfg.resolve();
    let pkg_name = manifest
        .package
        .as_ref()
        .map_or_else(|| "workspace".to_owned(), |p| p.name.clone());
    let (loaded, _load_diags) = load_package(&opts.dir, &pkg_name, false);
    let scan = scan_loaded_files(&opts.dir, &loaded, &thresholds);
    let total_loc = scan.functions.iter().map(|f| f.lines).sum::<usize>().max(1);
    let sqale = compute_sqale_debt(&scan.functions, total_loc, scan.total_hatches);
    let max_cognitive = scan
        .functions
        .iter()
        .map(|f| f.cognitive)
        .max()
        .unwrap_or(0);
    let max_cyclomatic = scan
        .functions
        .iter()
        .map(|f| f.cyclomatic)
        .max()
        .unwrap_or(0);
    let min_mi = scan
        .functions
        .iter()
        .map(|f| f.maintainability_index)
        .fold(100.0_f64, f64::min);

    let duplication = analyze_duplication(&scan.files, 4);
    let declared_deps: Vec<String> = manifest.dependencies.keys().cloned().collect();
    let dead_code = analyze_dead_code(&scan.files, &declared_deps);
    let safety = analyze_safety_density(&[PackageSafetyInput {
        package: pkg_name.clone(),
        is_transitive: false,
        files: scan.files,
    }]);
    let architecture = evaluate_architecture(&scan.import_edges, &qcfg.architecture);
    let semver_diff = evaluate_semver_diff(opts.semver_baseline.as_deref(), &loaded, manifest)?;
    let supply_chain = evaluate_supply_chain(&opts.dir, manifest);
    let findings = collect_gate_findings(
        &thresholds,
        &scan.functions,
        &sqale,
        &duplication,
        &dead_code,
        &safety,
        &architecture,
        semver_diff.as_ref(),
        &supply_chain,
        &scan.pedantic_findings,
    );
    let gate_passed = findings.iter().all(|f| f.level != "error");

    Ok(QualityScorecard {
        package: pkg_name,
        profile: thresholds.profile.as_str().to_owned(),
        thresholds,
        gate_passed,
        total_loc,
        max_cognitive,
        max_cyclomatic,
        min_maintainability_index: min_mi,
        sqale,
        functions: scan.functions,
        duplication,
        dead_code,
        safety,
        architecture,
        semver_diff,
        supply_chain,
        pedantic_findings: scan.pedantic_findings,
        findings,
    })
}

struct ScannedPackage {
    files: Vec<(String, String)>,
    functions: Vec<FunctionQualityMetrics>,
    total_hatches: usize,
    pedantic_findings: Vec<PedanticFinding>,
    import_edges: Vec<(String, String)>,
}

fn scan_loaded_files(
    dir: &Path,
    loaded: &prpl_pkg::LoadedPackage,
    thresholds: &ResolvedQualityThresholds,
) -> ScannedPackage {
    let mut out = ScannedPackage {
        files: Vec::new(),
        functions: Vec::new(),
        total_hatches: 0,
        pedantic_findings: Vec::new(),
        import_edges: Vec::new(),
    };
    for pf in &loaded.files {
        let Ok(src) = fs::read_to_string(dir.join(&pf.file)) else {
            continue;
        };
        let q = analyze_program_quality(&pf.program, &pf.file);
        out.functions.extend(q.functions);
        out.total_hatches += q.escape_hatches;
        if thresholds.pedantic_lints {
            out.pedantic_findings.extend(check_pedantic_lints(
                &pf.program,
                &src,
                &pf.file,
                thresholds.profile,
            ));
        }
        let mod_name = pf.file.trim_end_matches(".prpl").replace('\\', "/");
        for item in &pf.program.items {
            if let prpl_syntax::ast::Item::Use { path, .. } = item
                && !path.starts_with("std/")
            {
                out.import_edges.push((mod_name.clone(), path.clone()));
            }
        }
        out.files.push((pf.file.clone(), src));
    }
    out
}

fn evaluate_architecture(
    edges: &[(String, String)],
    cfg: &prpl_config::quality::ArchitectureConfig,
) -> ArchitectureReport {
    let arch_policy = ArchPolicy {
        deny_cycles: cfg.deny_cycles,
        layers: cfg.layers.clone(),
        rules: cfg
            .rules
            .iter()
            .map(|r| ArchLayerRule {
                from: r.from.clone(),
                allow: r.allow.clone(),
                deny: r.deny.clone(),
                reason: r.reason.clone(),
            })
            .collect(),
    };
    check_architecture_rules(edges, &arch_policy)
}

fn evaluate_semver_diff(
    baseline_path: Option<&Path>,
    loaded: &prpl_pkg::LoadedPackage,
    manifest: &Manifest,
) -> Result<Option<SurfaceDiff>, String> {
    let Some(path) = baseline_path else {
        return Ok(None);
    };
    let raw = fs::read_to_string(path)
        .map_err(|e| format!(error_text!(quality_read_baseline), path.display(), e))?;
    let baseline: ApiSurface = serde_json::from_str(&raw)
        .map_err(|e| format!(error_text!(quality_invalid_baseline), e))?;
    let current = extract_api_surface(loaded, manifest);
    Ok(Some(diff_api_surface(&baseline, &current)))
}

fn evaluate_supply_chain(dir: &Path, manifest: &Manifest) -> SupplyChainGateSummary {
    let manifest_diags = validate_manifest(
        manifest,
        "pkg.toml",
        &ValidationContext {
            pkg_dir: Some(dir),
            publish_mode: false,
            ..ValidationContext::default()
        },
    );
    let policy_violations: Vec<String> = manifest_diags
        .iter()
        .map(|d| format!("[{}] {}", d.code, d.message))
        .collect();

    let mut subjects = Vec::new();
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
    }
    let (_, lic_diags) = evaluate_license_policy(&manifest.licenses, &subjects, "pkg.toml");
    let license_violations: Vec<String> = lic_diags
        .iter()
        .map(|d| format!("[{}] {}", d.code, d.message))
        .collect();

    let freeze_diags = enforce_manifest_freezes(dir, manifest, &[], "pkg.toml");
    let freeze_violations: Vec<String> = freeze_diags
        .iter()
        .map(|d| format!("[{}] {}", d.code, d.message))
        .collect();

    let passed = policy_violations.is_empty()
        && license_violations.is_empty()
        && freeze_violations.is_empty();
    SupplyChainGateSummary {
        passed,
        license_violations,
        freeze_violations,
        policy_violations,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_gate_findings(
    t: &ResolvedQualityThresholds,
    fns: &[FunctionQualityMetrics],
    sqale: &SqaleDebt,
    dup: &DuplicationReport,
    dead: &DeadCodeReport,
    safety: &SafetyDensityReport,
    arch: &ArchitectureReport,
    semver: Option<&SurfaceDiff>,
    sc: &SupplyChainGateSummary,
    pedantic: &[PedanticFinding],
) -> Vec<GateFinding> {
    let mut out = Vec::new();
    for f in fns {
        if f.cognitive > t.max_cognitive_complexity {
            out.push(GateFinding {
                rule_id: "Q001".to_owned(),
                level: "error".to_owned(),
                file: f.file.clone(),
                line: f.line,
                message: format!(
                    "Function `{}` Cognitive Complexity {} exceeds limit {}.",
                    f.name, f.cognitive, t.max_cognitive_complexity
                ),
            });
        }
        if f.cyclomatic > t.max_cyclomatic_complexity {
            out.push(GateFinding {
                rule_id: "Q002".to_owned(),
                level: "error".to_owned(),
                file: f.file.clone(),
                line: f.line,
                message: format!(
                    "Function `{}` Cyclomatic Complexity {} exceeds limit {}.",
                    f.name, f.cyclomatic, t.max_cyclomatic_complexity
                ),
            });
        }
        if f.max_nesting > t.max_nesting {
            out.push(GateFinding {
                rule_id: "Q003".to_owned(),
                level: "error".to_owned(),
                file: f.file.clone(),
                line: f.line,
                message: format!(
                    "Function `{}` nesting depth {} exceeds limit {}.",
                    f.name, f.max_nesting, t.max_nesting
                ),
            });
        }
        if f.maintainability_index < f64::from(t.min_maintainability_index) {
            out.push(GateFinding {
                rule_id: "Q004".to_owned(),
                level: "error".to_owned(),
                file: f.file.clone(),
                line: f.line,
                message: format!(
                    "Function `{}` Maintainability Index {:.1} below minimum {}.",
                    f.name, f.maintainability_index, t.min_maintainability_index
                ),
            });
        }
    }
    collect_aggregate_findings(
        t, sqale, dup, dead, safety, arch, semver, sc, pedantic, &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_aggregate_findings(
    t: &ResolvedQualityThresholds,
    sqale: &SqaleDebt,
    dup: &DuplicationReport,
    dead: &DeadCodeReport,
    safety: &SafetyDensityReport,
    arch: &ArchitectureReport,
    semver: Option<&SurfaceDiff>,
    sc: &SupplyChainGateSummary,
    pedantic: &[PedanticFinding],
    out: &mut Vec<GateFinding>,
) {
    if sqale.rating > t.max_sqale_rating {
        out.push(GateFinding {
            rule_id: "Q005".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: format!(
                "SQALE rating {} is worse than allowed {}.",
                sqale.rating, t.max_sqale_rating
            ),
        });
    }
    if dup.duplication_pct > f64::from(t.max_duplication_pct) {
        out.push(GateFinding {
            rule_id: "Q006".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: format!(
                "Code duplication {:.1}% exceeds maximum {}%.",
                dup.duplication_pct, t.max_duplication_pct
            ),
        });
    }
    if safety.overall_density_per_kloc > f64::from(t.max_escape_hatch_density) {
        out.push(GateFinding {
            rule_id: "Q007".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: format!(
                "Escape-hatch safety density {:.1}/kLoC exceeds limit {}/kLoC.",
                safety.overall_density_per_kloc, t.max_escape_hatch_density
            ),
        });
    }
    if dead.unused_exports.len() > t.max_dead_exports {
        out.push(GateFinding {
            rule_id: "Q008".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: format!(
                "Found {} unused exports (limit {}).",
                dead.unused_exports.len(),
                t.max_dead_exports
            ),
        });
    }
    if dead.unused_dependencies.len() > t.max_unused_deps {
        out.push(GateFinding {
            rule_id: "Q009".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: format!(
                "Found {} unused dependencies: {}.",
                dead.unused_dependencies.len(),
                dead.unused_dependencies.join(", ")
            ),
        });
    }
    collect_policy_findings(arch, semver, sc, pedantic, out);
}

fn collect_policy_findings(
    arch: &ArchitectureReport,
    semver: Option<&SurfaceDiff>,
    sc: &SupplyChainGateSummary,
    pedantic: &[PedanticFinding],
    out: &mut Vec<GateFinding>,
) {
    for v in &arch.violations {
        out.push(GateFinding {
            rule_id: "ARCH001".to_owned(),
            level: "error".to_owned(),
            file: v.from.clone(),
            line: 1,
            message: v.message.clone(),
        });
    }
    for cyc in &arch.cycles {
        out.push(GateFinding {
            rule_id: "ARCH002".to_owned(),
            level: "error".to_owned(),
            file: cyc
                .first()
                .cloned()
                .unwrap_or_else(|| "pkg.toml".to_owned()),
            line: 1,
            message: format!("Dependency cycle detected: {}", cyc.join(" -> ")),
        });
    }
    if let Some(diff) = semver
        && diff.required_bump == BumpKind::Major
    {
        for reason in &diff.breaking_reasons {
            out.push(GateFinding {
                rule_id: "SEMVER001".to_owned(),
                level: "error".to_owned(),
                file: "pkg.toml".to_owned(),
                line: 1,
                message: format!("Breaking API change: {reason}"),
            });
        }
    }
    for msg in sc
        .license_violations
        .iter()
        .chain(&sc.freeze_violations)
        .chain(&sc.policy_violations)
    {
        out.push(GateFinding {
            rule_id: "SC001".to_owned(),
            level: "error".to_owned(),
            file: "pkg.toml".to_owned(),
            line: 1,
            message: msg.clone(),
        });
    }
    for p in pedantic {
        out.push(GateFinding {
            rule_id: p.code.clone(),
            level: "warning".to_owned(),
            file: p.file.clone(),
            line: p.line,
            message: p.message.clone(),
        });
    }
}

/// Emit canonical JSON scorecard (Task 15.14).
fn render_json_scorecard(card: &QualityScorecard) -> String {
    let findings_json: Vec<serde_json::Value> = card
        .findings
        .iter()
        .map(|f| {
            serde_json::json!({
                "rule_id": f.rule_id,
                "level": f.level,
                "file": f.file,
                "line": f.line,
                "message": f.message,
            })
        })
        .collect();
    let val = serde_json::json!({
        "package": card.package,
        "profile": card.profile,
        "thresholds": card.thresholds,
        "gate_passed": card.gate_passed,
        "total_loc": card.total_loc,
        "max_cognitive": card.max_cognitive,
        "max_cyclomatic": card.max_cyclomatic,
        "min_maintainability_index": card.min_maintainability_index,
        "sqale": card.sqale,
        "functions": card.functions,
        "duplication": card.duplication,
        "dead_code": card.dead_code,
        "safety": card.safety,
        "architecture": card.architecture,
        "semver_diff": card.semver_diff,
        "supply_chain": {
            "passed": card.supply_chain.passed,
            "license_violations": card.supply_chain.license_violations,
            "freeze_violations": card.supply_chain.freeze_violations,
            "policy_violations": card.supply_chain.policy_violations,
        },
        "pedantic_findings": card.pedantic_findings,
        "findings": findings_json,
    });
    serde_json::to_string_pretty(&val).unwrap_or_default()
}

/// Emit schema-valid SARIF 2.1.0 JSON for CI & GitHub Code Scanning (Task 15.14).
fn render_sarif(card: &QualityScorecard) -> String {
    let mut rule_ids = BTreeSet::new();
    for f in &card.findings {
        rule_ids.insert(f.rule_id.as_str());
    }
    let rules: Vec<serde_json::Value> = rule_ids
        .into_iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "shortDescription": { "text": format!("PRPL quality rule {id}") }
            })
        })
        .collect();
    let results: Vec<serde_json::Value> = card
        .findings
        .iter()
        .map(|f| {
            serde_json::json!({
                "ruleId": f.rule_id,
                "level": f.level,
                "message": { "text": f.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": { "startLine": f.line.max(1) }
                    }
                }]
            })
        })
        .collect();
    let sarif = serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "prpl quality",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": prpl_constants::PRPL_WEBSITE,
                    "rules": rules
                }
            },
            "results": results
        }]
    });
    serde_json::to_string_pretty(&sarif).unwrap_or_default()
}

/// Emit a self-contained HTML5 quality scorecard with inline styles (Task 15.14).
fn render_html_scorecard(card: &QualityScorecard) -> String {
    let status = if card.gate_passed { "PASS" } else { "FAIL" };
    let mut rows = String::new();
    for f in &card.functions {
        let _ = writeln!(
            rows,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.1}</td></tr>",
            html_escape(&f.file),
            html_escape(&f.name),
            f.cognitive,
            f.cyclomatic,
            f.max_nesting,
            f.maintainability_index
        );
    }
    let mut finding_rows = String::new();
    for f in &card.findings {
        let _ = writeln!(
            finding_rows,
            "<li><strong>[{}]</strong> {}:{} — {}</li>",
            html_escape(&f.rule_id),
            html_escape(&f.file),
            f.line,
            html_escape(&f.message)
        );
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\"><title>PRPL Quality Scorecard — {}</title>\
<style>body{{font-family:system-ui,sans-serif;margin:2rem;color:#111}}table{{border-collapse:collapse;width:100%}}\
th,td{{border:1px solid #ddd;padding:6px 10px;text-align:left}}.kpi{{display:flex;gap:1rem;margin-bottom:1.5rem}}\
.card{{border:1px solid #ccc;border-radius:8px;padding:12px 16px;min-width:120px}}</style></head>\n\
<body><h1>PRPL Quality Scorecard: {} ({})</h1>\n\
<div class=\"kpi\">\
<div class=\"card\"><strong>Gate</strong><div>{}</div></div>\
<div class=\"card\"><strong>SQALE</strong><div>{} ({}m)</div></div>\
<div class=\"card\"><strong>Max Cognitive</strong><div>{}</div></div>\
<div class=\"card\"><strong>Duplication</strong><div>{:.1}%</div></div>\
<div class=\"card\"><strong>Safety Density</strong><div>{:.1}/kLoC</div></div>\
</div>\n<h2>Functions</h2><table><thead><tr><th>File</th><th>Function</th><th>Cognitive</th><th>Cyclomatic</th><th>Nesting</th><th>MI</th></tr></thead><tbody>\n{}\
</tbody></table>\n<h2>Findings ({})</h2><ul>\n{}</ul></body></html>\n",
        html_escape(&card.package),
        html_escape(&card.package),
        html_escape(&card.profile),
        status,
        html_escape(&card.sqale.rating),
        card.sqale.remediation_minutes,
        card.max_cognitive,
        card.duplication.duplication_pct,
        card.safety.overall_density_per_kloc,
        rows,
        card.findings.len(),
        finding_rows
    )
}

fn render_text_scorecard(card: &QualityScorecard) -> String {
    let status = if card.gate_passed { "PASS" } else { "FAIL" };
    let mut out = format!(
        "PRPL Quality Scorecard: {} (profile: {}, gate: {})\n\
         SQALE: {} ({} min, {:.2}% debt ratio) | Max Cognitive: {} | Max Cyclomatic: {} | Min MI: {:.1}\n\
         Duplication: {:.1}% | Unused Exports: {} | Unused Deps: {} | Safety Density: {:.1}/kLoC\n\
         Supply-Chain Gate: {}\n",
        card.package,
        card.profile,
        status,
        card.sqale.rating,
        card.sqale.remediation_minutes,
        card.sqale.debt_ratio_pct,
        card.max_cognitive,
        card.max_cyclomatic,
        card.min_maintainability_index,
        card.duplication.duplication_pct,
        card.dead_code.unused_exports.len(),
        card.dead_code.unused_dependencies.len(),
        card.safety.overall_density_per_kloc,
        if card.supply_chain.passed {
            "PASS"
        } else {
            "FAIL"
        },
    );
    for f in &card.findings {
        let _ = writeln!(
            out,
            "  [{}] {}:{} ({}) {}",
            f.rule_id, f.file, f.line, f.level, f.message
        );
    }
    out
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
#[path = "commands_quality_tests.rs"]
mod tests;
