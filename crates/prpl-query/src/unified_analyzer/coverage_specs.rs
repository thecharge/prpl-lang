//! Pre-mutation unit-test gap & `OpenSpec` traceability strategies borrowing [`AnalysisContext`].

use super::context::split_ident_tokens;
use super::{
    AnalysisConfig, AnalysisContext, AnalysisDomain, AnalysisFinding, AnalysisStrategy, Severity,
    SpecTraceabilityMetrics, edge_key_at, is_non_production_path,
};
use crate::packed_csr::edge_kind;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

/// Stable strategy identifier for pre-mutation unit-test gap detection.
pub const STRATEGY_MUTANT_GAPS: &str = "mutant_test_gaps";
/// Stable strategy identifier for `OpenSpec` requirement traceability.
pub const STRATEGY_SPEC_TRACE: &str = "spec_traceability";

const SPEC_STOPWORDS: &[&str] = &[
    "and", "the", "for", "with", "from", "that", "must", "shall", "into", "over", "under", "each",
    "every", "all", "via", "using", "based", "only", "zero", "full", "pure", "core", "support",
    "system", "engine", "module", "pipeline", "layer", "mode", "level",
];
const MIN_KEYWORD_LEN: usize = 4;

/// Built-in strategy detecting production Rust and PRPL files with `idx:mut_site > 0`
/// and zero linked unit tests before `cargo-mutastic` executes.
pub struct MutantGapStrategy;

impl AnalysisStrategy for MutantGapStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_MUTANT_GAPS
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::QualityMutants
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        let mut findings = Vec::new();
        detect_untested_mutable_files(ctx, cfg, &mut findings);
        Ok(findings)
    }
}

/// Built-in strategy mapping `openspec/specs/*/spec.md` requirements to indexed
/// implementation and test nodes in [`AnalysisContext`].
pub struct SpecTraceabilityStrategy;

impl AnalysisStrategy for SpecTraceabilityStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_SPEC_TRACE
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::SpecTraceability
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        let mut findings = Vec::new();
        let metrics = scan_specs(ctx, cfg, Some(&mut findings))?;
        if cfg.min_spec_coverage_pct_x10 > 0
            && metrics.total_requirements > 0
            && metrics.coverage_pct_x10 < cfg.min_spec_coverage_pct_x10
        {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SpecTraceability,
                severity: Severity::High,
                rule: "spec_coverage_below_threshold".to_string(),
                subject: "openspec/specs".to_string(),
                detail: format!(
                    "spec coverage {}.{}% is below configured minimum {}.{}%",
                    metrics.coverage_pct_x10 / 10,
                    metrics.coverage_pct_x10 % 10,
                    cfg.min_spec_coverage_pct_x10 / 10,
                    cfg.min_spec_coverage_pct_x10 % 10
                ),
            });
        }
        Ok(findings)
    }
}

/// Compute aggregate `OpenSpec` traceability metrics from `ctx` without mutating findings.
pub fn compute_spec_metrics(ctx: &AnalysisContext) -> io::Result<SpecTraceabilityMetrics> {
    scan_specs(ctx, &AnalysisConfig::default(), None)
}

fn detect_untested_mutable_files(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut mut_counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for (idx, &kind) in ctx.csr.edge_kinds.iter().enumerate() {
        if kind != edge_kind::IDX_MUT_SITE {
            continue;
        }
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        let Some(file_k) = edge_key_at(&ctx.csr, e_ord, 1) else {
            continue;
        };
        let lang_k = edge_key_at(&ctx.csr, e_ord, 3).unwrap_or("lang:unknown");
        let lang = lang_k.strip_prefix("lang:").unwrap_or(lang_k);
        if !matches!(lang, "rust" | "prpl") {
            continue;
        }
        let rel = file_k.strip_prefix("file:").unwrap_or(file_k);
        if !is_production_mutable_target(rel, lang) {
            continue;
        }
        let entry = mut_counts
            .entry(rel.to_string())
            .or_insert_with(|| (lang.to_string(), 0));
        entry.1 += 1;
    }

    let mut untested: Vec<(usize, String, String)> = Vec::new();
    for (rel, (lang, count)) in mut_counts {
        if ctx.covered_files.contains(&rel) || file_has_linked_tests(&ctx.root, &rel, &lang) {
            continue;
        }
        untested.push((count, rel, lang));
    }
    untested.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    for (sites, rel, lang) in untested.into_iter().take(cfg.max_findings_per_detector) {
        let severity = if sites >= cfg.high_mut_gap_sites {
            Severity::High
        } else {
            Severity::Medium
        };
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::QualityMutants,
            severity,
            rule: "untested_mutable_file".to_string(),
            subject: rel,
            detail: format!(
                "{lang} production file has {sites} indexed mutable sites and zero linked unit tests"
            ),
        });
    }
}

fn is_production_mutable_target(rel: &str, lang: &str) -> bool {
    if is_non_production_path(rel) {
        return false;
    }
    if lang == "rust" {
        return rel.starts_with("crates/") && rel.contains("/src/");
    }
    true
}

fn file_has_linked_tests(root: &Path, rel: &str, lang: &str) -> bool {
    let full = root.join(rel);
    let Ok(src) = std::fs::read_to_string(&full) else {
        return false;
    };
    if lang == "rust" {
        if src.contains("#[test]") || src.contains("#[cfg(test)]") || src.contains("mod tests;") {
            return true;
        }
        return full.parent().is_some_and(|p| p.join("tests.rs").is_file());
    }
    if src.contains("\ntest ") || src.starts_with("test ") {
        return true;
    }
    let sibling_test = rel.trim_end_matches(".prpl").to_string() + "_test.prpl";
    root.join(sibling_test).is_file()
}

fn collect_spec_files(root: &Path, spec_dirs: &[String]) -> io::Result<Vec<std::path::PathBuf>> {
    let mut spec_files = Vec::new();
    for rel_dir in spec_dirs {
        let specs_dir = root.join(rel_dir);
        if !specs_dir.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&specs_dir)? {
            let p = entry?.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("md") {
                spec_files.push(p);
            } else if p.join("spec.md").is_file() {
                spec_files.push(p.join("spec.md"));
            }
        }
    }
    spec_files.sort();
    spec_files.dedup();
    Ok(spec_files)
}

fn scan_specs(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
    mut findings: Option<&mut Vec<AnalysisFinding>>,
) -> io::Result<SpecTraceabilityMetrics> {
    let spec_files = collect_spec_files(&ctx.root, &cfg.spec_dirs)?;
    if spec_files.is_empty() {
        return Ok(SpecTraceabilityMetrics::default());
    }

    let mut metrics = SpecTraceabilityMetrics {
        total_specs: spec_files.len(),
        ..SpecTraceabilityMetrics::default()
    };
    let mut unlinked_emitted = 0usize;

    for spec_path in spec_files {
        let spec_name = spec_path
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(raw) = std::fs::read_to_string(&spec_path) else {
            continue;
        };
        for req_title in extract_spec_requirements(&raw) {
            metrics.total_requirements += 1;
            let kws = extract_keywords(&spec_name, &req_title);
            let linked = kws
                .iter()
                .any(|k| ctx.impl_tokens.contains(k) || ctx.test_tokens.contains(k));
            if linked {
                metrics.linked_requirements += 1;
                continue;
            }
            metrics.unlinked_requirements += 1;
            if let Some(ref mut out) = findings
                && unlinked_emitted < cfg.max_findings_per_detector
            {
                out.push(AnalysisFinding {
                    domain: AnalysisDomain::SpecTraceability,
                    severity: Severity::Medium,
                    rule: "spec_requirement_unlinked".to_string(),
                    subject: format!("{spec_name}::{req_title}"),
                    detail: "requirement has no matching indexed implementation or test node"
                        .to_string(),
                });
                unlinked_emitted += 1;
            }
        }
    }

    if let Some(pct) = metrics
        .linked_requirements
        .saturating_mul(1000)
        .checked_div(metrics.total_requirements)
    {
        metrics.coverage_pct_x10 = u32::try_from(pct).unwrap_or(1000);
    }

    if let Some(out) = findings {
        out.push(AnalysisFinding {
            domain: AnalysisDomain::SpecTraceability,
            severity: Severity::Info,
            rule: "spec_traceability_summary".to_string(),
            subject: "openspec/specs".to_string(),
            detail: format!(
                "{}/{} requirements linked across {} specs ({}.{}% coverage)",
                metrics.linked_requirements,
                metrics.total_requirements,
                metrics.total_specs,
                metrics.coverage_pct_x10 / 10,
                metrics.coverage_pct_x10 % 10
            ),
        });
    }

    Ok(metrics)
}

fn extract_spec_requirements(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter_map(|line| line.trim().strip_prefix("### Requirement:"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn extract_keywords(spec_name: &str, req_title: &str) -> Vec<String> {
    let mut kws = BTreeSet::new();
    for tok in split_ident_tokens(req_title) {
        if tok.len() >= MIN_KEYWORD_LEN && !SPEC_STOPWORDS.contains(&tok.as_str()) {
            kws.insert(tok);
        }
    }
    if kws.is_empty() {
        for tok in split_ident_tokens(spec_name) {
            if tok.len() >= MIN_KEYWORD_LEN && !SPEC_STOPWORDS.contains(&tok.as_str()) {
                kws.insert(tok);
            }
        }
    }
    kws.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_test_support::TempWorkspace;

    #[test]
    fn extract_keywords_filters_stopwords_short_tokens_and_falls_back_to_spec_name() {
        // Length boundary: 4-char kept ("code"), 3-char dropped ("abc"), stopword dropped ("must").
        let kws = extract_keywords("fallback_spec", "must abc code widget");
        assert_eq!(kws, vec!["code".to_owned(), "widget".to_owned()]);

        // When req_title yields no keywords, falls back to spec_name (still filtering len < 4 & stopwords).
        let fb = extract_keywords("must_xy_abcd_core", "and the for xy");
        assert_eq!(fb, vec!["abcd".to_owned()]);

        // Empty requirement titles after prefix are skipped.
        let reqs = extract_spec_requirements("### Requirement:   \n### Requirement: Real One\n");
        assert_eq!(reqs, vec!["Real One".to_owned()]);
    }

    #[test]
    fn production_mutable_target_and_linked_test_detection_cover_all_branches() {
        assert!(!is_production_mutable_target("tests/a.rs", "rust"));
        assert!(!is_production_mutable_target("crates/a/lib.rs", "rust"));
        assert!(is_production_mutable_target("crates/a/src/lib.rs", "rust"));
        assert!(is_production_mutable_target("src/app.prpl", "prpl"));
        assert!(!is_production_mutable_target("tests/app.prpl", "prpl"));

        let ws = TempWorkspace::new("cov_unit");
        std::fs::write(ws.path().join("cfg_only.rs"), "#[cfg(test)]\nmod t {}\n").unwrap();
        std::fs::write(
            ws.path().join("nl_test.prpl"),
            "fn f(): int { return 1 }\ntest `t` {}\n",
        )
        .unwrap();
        std::fs::write(ws.path().join("plain.prpl"), "fn f(): int { return 1 }\n").unwrap();

        assert!(file_has_linked_tests(ws.path(), "cfg_only.rs", "rust"));
        assert!(file_has_linked_tests(ws.path(), "nl_test.prpl", "prpl"));
        assert!(!file_has_linked_tests(ws.path(), "plain.prpl", "prpl"));
        assert!(!file_has_linked_tests(ws.path(), "missing.rs", "rust"));
    }
}
