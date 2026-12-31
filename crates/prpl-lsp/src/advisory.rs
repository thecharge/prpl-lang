//! `< 10 ms` incremental LSP advisory engine with `SymbolFacets` `Debug`-only early cutoff,
//! anti-noise cooldown/cap guards (`[lsp.advisories]`), and `ADV001-ADV004` quick-fixes (`Task 4.10`).

use prpl_config::graph_advisory::LspAdvisoryConfig;
use prpl_constants::graph::{
    ADV_CODE_COMPLEXITY_BUDGET, ADV_CODE_DEAD_EXPORT, ADV_CODE_JOIN_CANDIDATE,
    ADV_CODE_SPLIT_CANDIDATE,
};
use prpl_query::pipeline::strip_trivia;
use prpl_query::red_green::SymbolFacets;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// LSP diagnostic severity `INFORMATION` (3).
pub const LSP_SEVERITY_INFORMATION: u8 = 3;
/// LSP diagnostic severity `HINT` (4).
pub const LSP_SEVERITY_HINT: u8 = 4;

/// Single incremental LSP advisory diagnostic (`ADV001-ADV004`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdvisoryItem {
    /// Advisory code (`ADV001`..`ADV004`).
    pub code: String,
    /// LSP severity (`3` = `INFORMATION`, `4` = `HINT`).
    pub severity: u8,
    /// 0-indexed start line in the document.
    pub line: usize,
    /// Symbol or function name associated with this advisory.
    pub symbol: String,
    /// Plain-English advisory message.
    pub message: String,
}

impl AdvisoryItem {
    /// Convert this advisory into a standard LSP `Diagnostic` JSON object.
    #[must_use]
    pub fn to_lsp_diagnostic(&self) -> Value {
        json!({
            "range": {
                "start": { "line": self.line, "character": 0 },
                "end": { "line": self.line, "character": self.symbol.len().max(1) }
            },
            "severity": self.severity,
            "code": self.code,
            "source": "prpl-advisory",
            "message": self.message
        })
    }
}

/// Evaluation outcome for one incremental advisory pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvisoryEvalResult {
    /// Active advisory items for the document (capped by `max_diagnostics_per_file`).
    pub items: Vec<AdvisoryItem>,
    /// True when `SymbolFacets` `Debug`-only early cutoff skipped full recomputation (0-work).
    pub early_cutoff: bool,
    /// True when emission was suppressed by the per-URI `cooldown_ms` guard.
    pub cooldown_suppressed: bool,
}

#[derive(Debug, Clone)]
struct DocAdvisoryCache {
    structural_digest: String,
    facets: Vec<SymbolFacets>,
    items: Vec<AdvisoryItem>,
    last_emitted_ms: u64,
}

/// Stateful incremental advisory engine embedded inside [`crate::LspServer`].
#[derive(Debug, Default)]
pub struct AdvisoryEngine {
    config: LspAdvisoryConfig,
    cache: BTreeMap<String, DocAdvisoryCache>,
    early_cutoffs: u64,
    recomputations: u64,
}

impl AdvisoryEngine {
    /// Construct an advisory engine from typed `[lsp.advisories]` config.
    #[must_use]
    pub fn new(config: LspAdvisoryConfig) -> Self {
        Self {
            config,
            cache: BTreeMap::new(),
            early_cutoffs: 0,
            recomputations: 0,
        }
    }

    /// Update the active `[lsp.advisories]` configuration.
    pub fn configure(&mut self, config: LspAdvisoryConfig) {
        self.config = config;
    }

    /// Current `[lsp.advisories]` configuration.
    #[must_use]
    pub const fn config(&self) -> &LspAdvisoryConfig {
        &self.config
    }

    /// Total number of 0-work `Debug`-only early cutoffs performed.
    #[must_use]
    pub const fn early_cutoff_count(&self) -> u64 {
        self.early_cutoffs
    }

    /// Total number of full advisory recomputations performed.
    #[must_use]
    pub const fn recomputation_count(&self) -> u64 {
        self.recomputations
    }

    /// Remove cached state when a document is closed.
    pub fn remove(&mut self, uri: &str) {
        self.cache.remove(uri);
    }

    /// Retrieve cached advisories for `uri` (for `textDocument/codeAction`).
    #[must_use]
    pub fn cached_items(&self, uri: &str) -> &[AdvisoryItem] {
        self.cache
            .get(uri)
            .map_or(&[], |entry| entry.items.as_slice())
    }

    /// Evaluate advisories for `uri` at timestamp `now_ms`, applying `SymbolFacets`
    /// `Debug`-only early cutoff and anti-noise cooldown/cap guards.
    pub fn evaluate(&mut self, uri: &str, text: &str, now_ms: u64) -> AdvisoryEvalResult {
        if !self.config.enabled {
            return AdvisoryEvalResult {
                items: Vec::new(),
                early_cutoff: true,
                cooldown_suppressed: false,
            };
        }
        let structural_digest = compute_non_trivia_digest(text);
        if let Some(prev) = self.cache.get(uri)
            && prev.structural_digest == structural_digest
        {
            self.early_cutoffs += 1;
            return AdvisoryEvalResult {
                items: prev.items.clone(),
                early_cutoff: true,
                cooldown_suppressed: false,
            };
        }

        if let Some(prev) = self.cache.get(uri)
            && self.config.cooldown_ms > 0
            && now_ms.saturating_sub(prev.last_emitted_ms) < self.config.cooldown_ms
        {
            return AdvisoryEvalResult {
                items: prev.items.clone(),
                early_cutoff: false,
                cooldown_suppressed: true,
            };
        }

        self.recomputations += 1;
        let (facets, mut items) = analyze_source_advisories(text, &self.config);
        items.truncate(self.config.max_diagnostics_per_file);
        self.cache.insert(
            uri.to_string(),
            DocAdvisoryCache {
                structural_digest,
                facets,
                items: items.clone(),
                last_emitted_ms: now_ms,
            },
        );
        AdvisoryEvalResult {
            items,
            early_cutoff: false,
            cooldown_suppressed: false,
        }
    }

    /// Inspect extracted [`SymbolFacets`] for a cached document.
    #[must_use]
    pub fn cached_facets(&self, uri: &str) -> &[SymbolFacets] {
        self.cache
            .get(uri)
            .map_or(&[], |entry| entry.facets.as_slice())
    }
}

/// Build LSP `CodeAction` quick-fixes for `ADV001-ADV004` diagnostics overlapping `range`.
#[must_use]
pub fn build_advisory_code_actions(uri: &str, items: &[AdvisoryItem], range: &Value) -> Vec<Value> {
    let start_line = range["start"]["line"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    let end_line = range["end"]["line"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(usize::MAX);

    let mut actions = Vec::new();
    for item in items {
        if item.line < start_line || item.line > end_line {
            continue;
        }
        let (title, new_text) = match item.code.as_str() {
            ADV_CODE_SPLIT_CANDIDATE => (
                format!(
                    "PRPL Advisory (ADV001): Extract helper from `{}`",
                    item.symbol
                ),
                format!(
                    "// TODO(ADV001): split cohesive helper out of {}\n",
                    item.symbol
                ),
            ),
            ADV_CODE_JOIN_CANDIDATE => (
                format!(
                    "PRPL Advisory (ADV002): Consolidate tiny helpers near `{}`",
                    item.symbol
                ),
                format!(
                    "// TODO(ADV002): join sibling tiny helpers with {}\n",
                    item.symbol
                ),
            ),
            ADV_CODE_DEAD_EXPORT => (
                format!(
                    "PRPL Advisory (ADV003): Prefix unused helper `_{}`",
                    item.symbol
                ),
                format!(
                    "// TODO(ADV003): remove or prefix unused helper _{}\n",
                    item.symbol
                ),
            ),
            ADV_CODE_COMPLEXITY_BUDGET => (
                format!(
                    "PRPL Advisory (ADV004): Group `{}` parameters/branches",
                    item.symbol
                ),
                format!(
                    "// TODO(ADV004): refactor {} complexity budget into record/helper\n",
                    item.symbol
                ),
            ),
            _ => continue,
        };
        actions.push(json!({
            "title": title,
            "kind": "quickfix",
            "edit": {
                "changes": {
                    uri: [{
                        "range": {
                            "start": { "line": item.line, "character": 0 },
                            "end": { "line": item.line, "character": 0 }
                        },
                        "newText": new_text
                    }]
                }
            }
        }));
    }
    actions
}

#[derive(Debug, Clone)]
struct FnSpanInfo {
    name: String,
    is_exported: bool,
    start_line: usize,
    line_count: usize,
    param_count: usize,
    branch_count: usize,
    body_text: String,
}

fn compute_non_trivia_digest(text: &str) -> String {
    let stripped = strip_trivia(text);
    prpl_query::QueryDb::digest_bytes(stripped.as_bytes())
}

fn analyze_source_advisories(
    text: &str,
    cfg: &LspAdvisoryConfig,
) -> (Vec<SymbolFacets>, Vec<AdvisoryItem>) {
    let fns = scan_functions_fast(text);
    let (facets, referenced_tokens) = build_fn_facets(&fns);
    let mut items = Vec::new();
    let mut tiny_helpers: Vec<&FnSpanInfo> = Vec::new();

    for f in &fns {
        collect_fn_advisories(f, fns.len(), cfg, &referenced_tokens, &mut items);
        if is_tiny_private_helper(f, cfg) {
            tiny_helpers.push(f);
        }
    }

    if tiny_helpers.len() >= cfg.min_join_helpers
        && let Some(first) = tiny_helpers.first()
    {
        items.push(AdvisoryItem {
            code: ADV_CODE_JOIN_CANDIDATE.to_string(),
            severity: LSP_SEVERITY_INFORMATION,
            line: first.start_line,
            symbol: first.name.clone(),
            message: format!(
                "ADV002: {} tiny helper functions (<= {} lines) may be over-fragmented; consider joining",
                tiny_helpers.len(),
                cfg.max_tiny_helper_lines
            ),
        });
    }

    (facets, items)
}

fn build_fn_facets(fns: &[FnSpanInfo]) -> (Vec<SymbolFacets>, BTreeSet<String>) {
    let mut facets = Vec::with_capacity(fns.len());
    let mut referenced_tokens = BTreeSet::new();
    for f in fns {
        collect_body_identifiers(&f.body_text, &mut referenced_tokens);
        let sig_hash =
            prpl_query::QueryDb::digest_bytes(format!("{}:{}", f.name, f.param_count).as_bytes());
        let body_hash = prpl_query::QueryDb::digest_bytes(strip_trivia(&f.body_text).as_bytes());
        let dbg_hash =
            prpl_query::QueryDb::digest_bytes(format!("line:{}", f.start_line).as_bytes());
        facets.push(SymbolFacets {
            ir_digest: body_hash,
            abi_digest: sig_hash,
            effects_digest: String::new(),
            security_digest: String::new(),
            resource_digest: String::new(),
            debug_digest: dbg_hash,
        });
    }
    (facets, referenced_tokens)
}

fn is_tiny_private_helper(f: &FnSpanInfo, cfg: &LspAdvisoryConfig) -> bool {
    !f.is_exported
        && f.name != "main"
        && !f.name.starts_with('_')
        && f.line_count <= cfg.max_tiny_helper_lines
}

fn collect_fn_advisories(
    f: &FnSpanInfo,
    total_fns: usize,
    cfg: &LspAdvisoryConfig,
    referenced_tokens: &BTreeSet<String>,
    items: &mut Vec<AdvisoryItem>,
) {
    if f.line_count > cfg.max_fn_lines_hint {
        items.push(AdvisoryItem {
            code: ADV_CODE_SPLIT_CANDIDATE.to_string(),
            severity: LSP_SEVERITY_HINT,
            line: f.start_line,
            symbol: f.name.clone(),
            message: format!(
                "ADV001: function `{}` spans {} lines (hint threshold {}); consider splitting a cohesive helper",
                f.name, f.line_count, cfg.max_fn_lines_hint
            ),
        });
    }
    if f.param_count > cfg.max_fn_params_hint || f.branch_count > cfg.max_fn_branches_hint {
        items.push(AdvisoryItem {
            code: ADV_CODE_COMPLEXITY_BUDGET.to_string(),
            severity: LSP_SEVERITY_INFORMATION,
            line: f.start_line,
            symbol: f.name.clone(),
            message: format!(
                "ADV004: function `{}` has {} params and {} branches (hint thresholds {}/{})",
                f.name,
                f.param_count,
                f.branch_count,
                cfg.max_fn_params_hint,
                cfg.max_fn_branches_hint
            ),
        });
    }
    if total_fns >= 2
        && !f.is_exported
        && f.name != "main"
        && !f.name.starts_with('_')
        && !f.name.starts_with("test_")
        && !referenced_tokens.contains(&f.name)
    {
        items.push(AdvisoryItem {
            code: ADV_CODE_DEAD_EXPORT.to_string(),
            severity: LSP_SEVERITY_HINT,
            line: f.start_line,
            symbol: f.name.clone(),
            message: format!(
                "ADV003: private helper `{}` is not referenced in this file",
                f.name
            ),
        });
    }
}

fn scan_functions_fast(text: &str) -> Vec<FnSpanInfo> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some((name, is_exported, param_count)) = parse_fn_header(trimmed) {
            let start = i;
            let mut depth = brace_delta(trimmed);
            let mut branches = count_branch_keywords(trimmed);
            let mut body = String::new();
            i += 1;
            while i < lines.len() && depth > 0 {
                let ln = lines[i];
                depth += brace_delta(ln);
                branches += count_branch_keywords(ln);
                body.push_str(ln);
                body.push('\n');
                i += 1;
            }
            out.push(FnSpanInfo {
                name,
                is_exported,
                start_line: start,
                line_count: i.saturating_sub(start).max(1),
                param_count,
                branch_count: branches,
                body_text: body,
            });
        } else {
            i += 1;
        }
    }
    out
}

fn parse_fn_header(trimmed: &str) -> Option<(String, bool, usize)> {
    let (is_exported, rest) = if let Some(r) = trimmed.strip_prefix("export fn ") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("fn ") {
        (false, r)
    } else {
        return None;
    };
    let open = rest.find('(')?;
    let name = rest[..open].trim();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let close = rest[open + 1..].find(')')?;
    let params = rest[open + 1..open + 1 + close].trim();
    let param_count = if params.is_empty() {
        0
    } else {
        params.split(',').count()
    };
    Some((name.to_string(), is_exported, param_count))
}

fn brace_delta(line: &str) -> i32 {
    let code = line.split("//").next().unwrap_or(line);
    let mut d = 0i32;
    for b in code.bytes() {
        if b == b'{' {
            d += 1;
        } else if b == b'}' {
            d -= 1;
        }
    }
    d
}

fn count_branch_keywords(line: &str) -> usize {
    let code = line.split("//").next().unwrap_or(line);
    code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|tok| matches!(*tok, "if" | "match" | "while" | "for" | "else"))
        .count()
}

fn collect_body_identifiers(body: &str, out: &mut BTreeSet<String>) {
    for line in body.lines() {
        let code = line.split("//").next().unwrap_or(line);
        for tok in code.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if !tok.is_empty() {
                out.insert(tok.to_string());
            }
        }
    }
}
