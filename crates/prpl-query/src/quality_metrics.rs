//! `HyperVec` Type 1–3 code duplication %, `knip`-style dead code / unused exports,
//! `cargo-geiger`-style safety density, and `dependency-cruiser`-style architectural
//! layer & cycle enforcement (Tasks 15.9–15.11).

use crate::graph::HyperGraph;
use crate::vector_embed::{cosine_sq8, embed_function_struct};
use prpl_syntax::ast::{Decorator, Expr, FnDecl, Item, Program, Stmt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Per-function quality metric persisted into the hypergraph (Task 15.9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QualityMetricRecord {
    /// Source file path.
    pub file: String,
    /// Function name.
    pub function: String,
    /// `SonarQube` Cognitive Complexity.
    pub cognitive: usize,
    /// Cyclomatic Complexity.
    pub cyclomatic: usize,
    /// Maximum nesting depth.
    pub max_nesting: usize,
    /// Normalized Maintainability Index (`0..=100`).
    pub maintainability_index: f64,
    /// Remediation effort in minutes.
    pub remediation_minutes: u32,
}

/// Record per-function quality metrics as `obs:quality_metric` hyperedges in `graph`.
pub fn record_quality_metrics(graph: &mut HyperGraph, records: &[QualityMetricRecord]) {
    for r in records {
        let file_node = format!("file:{}", r.file);
        let func_node = format!("fn:{}:{}", r.file, r.function);
        let cog_key = format!("cog:{}", r.cognitive);
        let cyc_key = format!("cyc:{}", r.cyclomatic);
        let mi_key = format!("mi:{:.0}", r.maintainability_index);
        let _ = graph.add_edge(
            &[
                "obs:quality_metric",
                &file_node,
                &func_node,
                &cog_key,
                &cyc_key,
                &mi_key,
            ],
            u64::from(r.remediation_minutes),
            0,
        );
    }
}

/// One detected Type 1, Type 2, or Type 3 function clone pair (Task 15.10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClonePair {
    /// First file path.
    pub file_a: String,
    /// First function name.
    pub fn_a: String,
    /// Second file path.
    pub file_b: String,
    /// Second function name.
    pub fn_b: String,
    /// Clone type (`1` = exact, `2` = renamed identifiers, `3` = near-miss `HyperVec`).
    pub clone_type: u8,
    /// `HyperVec` cosine similarity (`0.0..=1.0`).
    pub similarity: f32,
    /// Duplicated line count contributed by the pair.
    pub lines: usize,
}

/// Workspace code duplication summary (Task 15.10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DuplicationReport {
    /// Total function lines scanned.
    pub total_lines: usize,
    /// Lines belonging to Type 1–3 clones.
    pub duplicated_lines: usize,
    /// Duplication percentage (`0.0..=100.0`).
    pub duplication_pct: f64,
    /// Detected clone pairs.
    pub clones: Vec<ClonePair>,
}

const TYPE3_MIN_LINES: usize = 6;
const TYPE3_MIN_STMTS: usize = 3;
const TYPE3_SHINGLE_K: usize = 5;
const TYPE3_MIN_SHINGLES: usize = 20;
const TYPE3_COSINE_MIN: f32 = 0.90;
const TYPE3_JACCARD_MIN: f32 = 0.60;

struct EmbeddedFn {
    file: String,
    name: String,
    lines: usize,
    stmt_count: usize,
    token_count: usize,
    raw_body: String,
    t2_hash: String,
    vec: [i8; 64],
    shingles: BTreeSet<u64>,
}

/// Compute `HyperVec` Type 1–3 code duplication percentage across PRPL source files (Task 15.10).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn analyze_duplication(files: &[(String, String)], min_lines: usize) -> DuplicationReport {
    let mut fns = Vec::new();
    let mut total_lines = 0usize;
    for (file, src) in files {
        let parsed = prpl_syntax::parse(src, file);
        let src_lines: Vec<&str> = src.lines().collect();
        for item in &parsed.program.items {
            if let Some(fd) = unwrap_fn(item) {
                let len = fd.end_line.saturating_sub(fd.line) + 1;
                total_lines += len;
                if len < min_lines {
                    continue;
                }
                fns.push(build_embedded_fn(file, fd, &src_lines, len));
            }
        }
    }
    let (clones, dup_indices) = detect_clone_pairs(&fns, min_lines);
    let duplicated_lines: usize = dup_indices.iter().map(|&idx| fns[idx].lines).sum();
    let duplication_pct = if total_lines > 0 {
        (duplicated_lines as f64 / total_lines as f64) * 100.0
    } else {
        0.0
    };
    DuplicationReport {
        total_lines,
        duplicated_lines,
        duplication_pct,
        clones,
    }
}

fn build_embedded_fn(file: &str, fd: &FnDecl, src_lines: &[&str], len: usize) -> EmbeddedFn {
    let start = fd.line.saturating_sub(1).min(src_lines.len());
    let end = fd.end_line.min(src_lines.len());
    let raw_body = src_lines[start..end].join("\n");
    let (vec, t2_hash) = embed_function_struct(&raw_body, 1, len, 1);
    let body_src = extract_body_source(&raw_body);
    let norm_tokens = tokenize_body_norm(body_src);
    let shingles = build_token_shingles(&norm_tokens);
    EmbeddedFn {
        file: file.to_owned(),
        name: fd.name.clone(),
        lines: len,
        stmt_count: count_stmts(&fd.body.stmts),
        token_count: norm_tokens.len(),
        raw_body: raw_body.trim().to_owned(),
        t2_hash,
        vec,
        shingles,
    }
}

fn detect_clone_pairs(fns: &[EmbeddedFn], min_lines: usize) -> (Vec<ClonePair>, BTreeSet<usize>) {
    let mut clones = Vec::new();
    let mut dup_indices = BTreeSet::new();
    for i in 0..fns.len() {
        for j in (i + 1)..fns.len() {
            let a = &fns[i];
            let b = &fns[j];
            let cos = cosine_sq8(&a.vec, &b.vec);
            let matched = if a.raw_body == b.raw_body {
                Some((1u8, 1.0f32))
            } else if a.t2_hash == b.t2_hash {
                Some((2u8, cos.max(0.95)))
            } else {
                match_type3_clone(a, b, min_lines, cos).map(|sim| (3u8, sim))
            };
            if let Some((ct, sim)) = matched {
                dup_indices.insert(j);
                clones.push(ClonePair {
                    file_a: a.file.clone(),
                    fn_a: a.name.clone(),
                    file_b: b.file.clone(),
                    fn_b: b.name.clone(),
                    clone_type: ct,
                    similarity: sim,
                    lines: b.lines,
                });
            }
        }
    }
    (clones, dup_indices)
}

fn match_type3_clone(
    a: &EmbeddedFn,
    b: &EmbeddedFn,
    min_lines: usize,
    cosine_sim: f32,
) -> Option<f32> {
    if cosine_sim < TYPE3_COSINE_MIN {
        return None;
    }
    let min_t3_lines = min_lines.max(TYPE3_MIN_LINES);
    let large_enough = a.lines >= min_t3_lines
        && b.lines >= min_t3_lines
        && a.stmt_count >= TYPE3_MIN_STMTS
        && b.stmt_count >= TYPE3_MIN_STMTS
        && a.shingles.len() >= TYPE3_MIN_SHINGLES
        && b.shingles.len() >= TYPE3_MIN_SHINGLES;
    if !large_enough {
        return None;
    }
    let parity_ok = ratio_at_least(a.lines, b.lines, 7, 10)
        && ratio_at_least(a.stmt_count, b.stmt_count, 6, 10)
        && ratio_at_least(a.token_count, b.token_count, 7, 10);
    if !parity_ok {
        return None;
    }
    let jacc = shingle_jaccard(&a.shingles, &b.shingles);
    (jacc >= TYPE3_JACCARD_MIN).then_some(jacc)
}

fn ratio_at_least(a: usize, b: usize, num: usize, den: usize) -> bool {
    let lo = a.min(b);
    let hi = a.max(b);
    hi > 0 && lo.saturating_mul(den) >= hi.saturating_mul(num)
}

fn count_stmts(stmts: &[Stmt]) -> usize {
    use prpl_syntax::AstVisitor;
    struct StmtCounter(usize);
    impl AstVisitor for StmtCounter {
        fn visit_stmt(&mut self, stmt: &Stmt) {
            self.0 += 1;
            prpl_syntax::walk_stmt(self, stmt);
        }
    }
    let mut counter = StmtCounter(0);
    for stmt in stmts {
        counter.visit_stmt(stmt);
    }
    counter.0
}

fn extract_body_source(raw: &str) -> &str {
    raw.find('{').map_or(raw, |idx| &raw[idx..])
}

fn tokenize_body_norm(src: &str) -> Vec<&str> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i = skip_line_comment(bytes, i + 2);
        } else if matches!(b, b'"' | b'\'' | b'`') {
            out.push("STR");
            i = skip_quoted_lit(bytes, i, b);
        } else if b.is_ascii_digit() {
            out.push("NUM");
            i = skip_word_tail(bytes, i);
        } else if b.is_ascii_alphabetic() || b == b'_' {
            let end = skip_word_tail(bytes, i);
            let word = &src[i..end];
            out.push(norm_keyword_or_id(word));
            i = end;
        } else {
            let (tok, step) = read_punct_tok(src, bytes, i);
            out.push(tok);
            i += step;
        }
    }
    out
}

fn skip_line_comment(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn skip_word_tail(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    i
}

fn skip_quoted_lit(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

const NORM_KEYWORDS: &[&str] = &[
    "as", "cap", "defer", "else", "exit", "false", "for", "if", "in", "is", "let", "match", "mut",
    "or", "return", "skip", "stop", "true", "while", "yield",
];

fn norm_keyword_or_id(word: &str) -> &'static str {
    NORM_KEYWORDS
        .binary_search(&word)
        .map_or("ID", |idx| NORM_KEYWORDS[idx])
}

fn read_punct_tok<'a>(src: &'a str, bytes: &[u8], i: usize) -> (&'a str, usize) {
    if !bytes[i].is_ascii() {
        let step = src[i..].chars().next().map_or(1, char::len_utf8);
        return (&src[i..i + step], step);
    }
    if i + 1 < bytes.len() && bytes[i + 1].is_ascii() {
        let pair = &src[i..i + 2];
        if matches!(
            pair,
            "==" | "!=" | "<=" | ">=" | "&&" | "||" | "+=" | "-=" | "*=" | "/=" | ".." | "->"
        ) {
            return (pair, 2);
        }
    }
    (&src[i..=i], 1)
}

fn build_token_shingles(tokens: &[&str]) -> BTreeSet<u64> {
    let mut set = BTreeSet::new();
    if tokens.len() < TYPE3_SHINGLE_K {
        return set;
    }
    for win in tokens.windows(TYPE3_SHINGLE_K) {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for tok in win {
            for &b in tok.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h ^= 0x1f;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        set.insert(h);
    }
    set
}

#[allow(clippy::cast_precision_loss)]
fn shingle_jaccard(a: &BTreeSet<u64>, b: &BTreeSet<u64>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count();
    let union = a.len() + b.len() - inter;
    if union == 0 {
        0.0
    } else {
        (inter as f32) / (union as f32)
    }
}

/// Source location of a dead function or unused export (Task 15.10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolLocation {
    /// File path.
    pub file: String,
    /// Symbol name.
    pub name: String,
    /// 1-based line number.
    pub line: usize,
}

/// `knip`-style dead code, unused exports, and unused dependencies report (Task 15.10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadCodeReport {
    /// Non-exported functions never referenced anywhere.
    pub dead_functions: Vec<SymbolLocation>,
    /// Exported functions never referenced outside their declaring file.
    pub unused_exports: Vec<SymbolLocation>,
    /// Declared package dependencies never imported by any source file.
    pub unused_dependencies: Vec<String>,
}

/// Detect dead private functions, unused exports, and unused declared dependencies (Task 15.10).
#[must_use]
pub fn analyze_dead_code(files: &[(String, String)], declared_deps: &[String]) -> DeadCodeReport {
    let mut private_fns: Vec<SymbolLocation> = Vec::new();
    let mut exported_fns: Vec<SymbolLocation> = Vec::new();
    let mut refs_by_file: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut imported_roots: BTreeSet<String> = BTreeSet::new();

    for (file, src) in files {
        let parsed = prpl_syntax::parse(src, file);
        let mut refs = BTreeSet::new();
        collect_program_symbols_and_refs(
            &parsed.program,
            file,
            &mut private_fns,
            &mut exported_fns,
            &mut refs,
            &mut imported_roots,
        );
        refs_by_file.insert(file.clone(), refs);
    }

    let all_refs: BTreeSet<&str> = refs_by_file
        .values()
        .flat_map(|s| s.iter().map(String::as_str))
        .collect();
    let dead_functions = private_fns
        .into_iter()
        .filter(|sym| sym.name != "main" && !all_refs.contains(sym.name.as_str()))
        .collect();
    let unused_exports = exported_fns
        .into_iter()
        .filter(|sym| {
            !refs_by_file
                .iter()
                .any(|(f, refs)| f != &sym.file && refs.contains(&sym.name))
        })
        .collect();
    let unused_dependencies = declared_deps
        .iter()
        .filter(|dep| !imported_roots.contains(dep.as_str()))
        .cloned()
        .collect();
    DeadCodeReport {
        dead_functions,
        unused_exports,
        unused_dependencies,
    }
}

fn collect_program_symbols_and_refs(
    program: &Program,
    file: &str,
    private_fns: &mut Vec<SymbolLocation>,
    exported_fns: &mut Vec<SymbolLocation>,
    refs: &mut BTreeSet<String>,
    imported_roots: &mut BTreeSet<String>,
) {
    use prpl_syntax::AstVisitor;
    struct RefCollector<'a>(&'a mut BTreeSet<String>);
    impl AstVisitor for RefCollector<'_> {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Ident { name, .. } = expr {
                self.0.insert(name.clone());
            } else if let Expr::Field { field, .. } = expr {
                self.0.insert(field.clone());
            }
            prpl_syntax::walk_expr(self, expr);
        }
    }
    let mut collector = RefCollector(refs);
    for item in &program.items {
        match item {
            Item::Use { path, .. } => {
                if let Some(root) = path.split('/').next() {
                    imported_roots.insert(root.to_owned());
                }
            }
            Item::Export { item: inner, .. } => {
                if let Item::FnDecl(fd) = inner.as_ref() {
                    exported_fns.push(SymbolLocation {
                        file: file.to_owned(),
                        name: fd.name.clone(),
                        line: fd.line,
                    });
                    for s in &fd.body.stmts {
                        collector.visit_stmt(s);
                    }
                }
            }
            Item::FnDecl(fd) => {
                private_fns.push(SymbolLocation {
                    file: file.to_owned(),
                    name: fd.name.clone(),
                    line: fd.line,
                });
                for s in &fd.body.stmts {
                    collector.visit_stmt(s);
                }
            }
            _ => prpl_syntax::walk_item(&mut collector, item),
        }
    }
}

/// Input for one package's `cargo-geiger`-style safety density tally (Task 15.10).
#[derive(Debug, Clone)]
pub struct PackageSafetyInput {
    /// Package name.
    pub package: String,
    /// True if this is a transitive dependency rather than the root package.
    pub is_transitive: bool,
    /// `(file_path, source_text)` pairs in this package.
    pub files: Vec<(String, String)>,
}

/// Per-package escape-hatch & FFI safety density summary (Task 15.10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PackageSafetyStats {
    /// Package name.
    pub package: String,
    /// True for transitive dependencies.
    pub is_transitive: bool,
    /// Physical lines of code.
    pub loc: usize,
    /// Count of `@allow_unsafe`.
    pub allow_unsafe: usize,
    /// Count of `@allow_mutation`.
    pub allow_mutation: usize,
    /// Count of `@ignore_metric`.
    pub ignore_metric: usize,
    /// Count of `extern fn` FFI declarations.
    pub ffi_externs: usize,
    /// Total escape hatches per 1,000 `LoC`.
    pub density_per_kloc: f64,
}

/// Aggregated workspace safety density report (Task 15.10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SafetyDensityReport {
    /// Per-package breakdown (root + transitive deps).
    pub packages: Vec<PackageSafetyStats>,
    /// Total escape hatches across all packages.
    pub total_hatches: usize,
    /// Overall escape-hatch density per 1,000 `LoC`.
    pub overall_density_per_kloc: f64,
}

/// Compute `cargo-geiger`-style escape-hatch & FFI density across packages (Task 15.10).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn analyze_safety_density(inputs: &[PackageSafetyInput]) -> SafetyDensityReport {
    let mut packages = Vec::new();
    let mut total_hatches = 0usize;
    let mut total_loc = 0usize;
    for inp in inputs {
        let mut stats = PackageSafetyStats {
            package: inp.package.clone(),
            is_transitive: inp.is_transitive,
            ..PackageSafetyStats::default()
        };
        for (file, src) in &inp.files {
            stats.loc += src.lines().count();
            let parsed = prpl_syntax::parse(src, file);
            for item in &parsed.program.items {
                tally_safety_item(item, &mut stats);
            }
        }
        let hatches =
            stats.allow_unsafe + stats.allow_mutation + stats.ignore_metric + stats.ffi_externs;
        stats.density_per_kloc = if stats.loc > 0 {
            (hatches as f64) * 1000.0 / (stats.loc as f64)
        } else {
            0.0
        };
        total_hatches += hatches;
        total_loc += stats.loc;
        packages.push(stats);
    }
    let overall_density_per_kloc = if total_loc > 0 {
        (total_hatches as f64) * 1000.0 / (total_loc as f64)
    } else {
        0.0
    };
    SafetyDensityReport {
        packages,
        total_hatches,
        overall_density_per_kloc,
    }
}

fn tally_safety_item(item: &Item, stats: &mut PackageSafetyStats) {
    match item {
        Item::Export {
            decorators,
            item: inner,
            ..
        } => {
            tally_safety_decs(decorators, stats);
            tally_safety_item(inner, stats);
        }
        Item::FnDecl(fd) => tally_safety_decs(&fd.decorators, stats),
        Item::TypeDecl(td) => tally_safety_decs(&td.decorators, stats),
        Item::EnumDecl(ed) => tally_safety_decs(&ed.decorators, stats),
        Item::ExternDecl(ex) => {
            stats.ffi_externs += 1;
            tally_safety_decs(&ex.decorators, stats);
        }
        Item::Stmt(Stmt::Let { decorators, .. }) => tally_safety_decs(decorators, stats),
        Item::Use { .. }
        | Item::TestDecl(_)
        | Item::ProveDecl(_)
        | Item::Stmt(
            Stmt::Assign { .. }
            | Stmt::If { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. },
        ) => {}
    }
}

fn tally_safety_decs(decs: &[Decorator], stats: &mut PackageSafetyStats) {
    for d in decs {
        match d.name.as_str() {
            "allow_unsafe" => stats.allow_unsafe += 1,
            "allow_mutation" => stats.allow_mutation += 1,
            "ignore_metric" => stats.ignore_metric += 1,
            _ => {}
        }
    }
}

/// Declarative architectural layer policy (Task 15.11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchPolicy {
    /// Fail closed on any dependency cycle.
    pub deny_cycles: bool,
    /// Named layers mapped to glob patterns (e.g. `"domain" -> ["domain/*"]`).
    pub layers: BTreeMap<String, Vec<String>>,
    /// Declarative `allow` / `deny` rules.
    pub rules: Vec<ArchLayerRule>,
}

/// One architectural layer rule (Task 15.11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchLayerRule {
    /// Source layer or module glob.
    pub from: String,
    /// Explicitly allowed target layers/globs.
    pub allow: Vec<String>,
    /// Explicitly forbidden target layers/globs.
    pub deny: Vec<String>,
    /// Optional human-readable rationale.
    pub reason: Option<String>,
}

/// One forbidden cross-layer dependency edge (Task 15.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerViolation {
    /// Source module/package.
    pub from: String,
    /// Target module/package.
    pub to: String,
    /// Matched source layer.
    pub from_layer: String,
    /// Matched target layer.
    pub to_layer: String,
    /// Human-readable violation explanation.
    pub message: String,
}

/// Result of architectural layer & cycle enforcement (Task 15.11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureReport {
    /// Layer rule violations.
    pub violations: Vec<LayerViolation>,
    /// Detected dependency cycles (each cycle is `[a, b, ..., a]`).
    pub cycles: Vec<Vec<String>>,
}

impl ArchitectureReport {
    /// True when zero layer violations and zero cycles were detected.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty() && self.cycles.is_empty()
    }
}

/// Evaluate `[quality.architecture]` layer rules and cycle enforcement over module/package edges (Task 15.11).
#[must_use]
pub fn check_architecture_rules(
    edges: &[(String, String)],
    policy: &ArchPolicy,
) -> ArchitectureReport {
    let mut violations = Vec::new();
    for (from, to) in edges {
        let from_layer = resolve_layer(from, &policy.layers);
        let to_layer = resolve_layer(to, &policy.layers);
        for rule in &policy.rules {
            if !layer_or_glob_matches(&rule.from, from, &from_layer) {
                continue;
            }
            let denied = rule
                .deny
                .iter()
                .any(|p| layer_or_glob_matches(p, to, &to_layer));
            let not_allowed = !rule.allow.is_empty()
                && from_layer != to_layer
                && !rule
                    .allow
                    .iter()
                    .any(|p| layer_or_glob_matches(p, to, &to_layer));
            if denied || not_allowed {
                let reason = rule
                    .reason
                    .as_deref()
                    .unwrap_or("violates [quality.architecture] layer boundary");
                violations.push(LayerViolation {
                    from: from.clone(),
                    to: to.clone(),
                    from_layer: from_layer.clone(),
                    to_layer: to_layer.clone(),
                    message: format!(
                        "Forbidden dependency `{from}` ({from_layer}) -> `{to}` ({to_layer}): {reason}"
                    ),
                });
            }
        }
    }
    let cycles = if policy.deny_cycles {
        detect_cycles(edges)
    } else {
        Vec::new()
    };
    ArchitectureReport { violations, cycles }
}

fn resolve_layer(node: &str, layers: &BTreeMap<String, Vec<String>>) -> String {
    for (layer, patterns) in layers {
        if patterns.iter().any(|p| glob_match(p, node)) {
            return layer.clone();
        }
    }
    node.to_owned()
}

fn layer_or_glob_matches(pattern: &str, node: &str, layer: &str) -> bool {
    pattern == layer || glob_match(pattern, node)
}

fn glob_match(pattern: &str, text: &str) -> bool {
    if pattern == "*" || pattern == "**" || pattern == text {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix("/**") {
        return text == prefix || text.starts_with(&format!("{prefix}/"));
    }
    if let Some(prefix) = pattern.strip_suffix("/*") {
        return text.starts_with(&format!("{prefix}/"));
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return text.starts_with(prefix);
    }
    false
}

fn detect_cycles(edges: &[(String, String)]) -> Vec<Vec<String>> {
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (u, v) in edges {
        adj.entry(u.clone()).or_default().insert(v.clone());
        adj.entry(v.clone()).or_default();
    }
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut cycles: Vec<Vec<String>> = Vec::new();
    let nodes: Vec<String> = adj.keys().cloned().collect();
    for node in nodes {
        if state.get(&node).copied().unwrap_or(0) == 0 {
            dfs_cycles(&node, &adj, &mut state, &mut stack, &mut cycles);
        }
    }
    cycles
}

fn dfs_cycles(
    node: &str,
    adj: &BTreeMap<String, BTreeSet<String>>,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    state.insert(node.to_owned(), 1);
    stack.push(node.to_owned());
    if let Some(neighbors) = adj.get(node) {
        for next in neighbors {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_cycles(next, adj, state, stack, cycles),
                1 => {
                    if let Some(pos) = stack.iter().position(|n| n == next) {
                        let mut cyc = stack[pos..].to_vec();
                        cyc.push(next.clone());
                        cycles.push(cyc);
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node.to_owned(), 2);
}

fn unwrap_fn(item: &Item) -> Option<&FnDecl> {
    match item {
        Item::FnDecl(fd) => Some(fd),
        Item::Export { item: inner, .. } => unwrap_fn(inner),
        _ => None,
    }
}

#[cfg(test)]
#[path = "quality_metrics_tests.rs"]
mod quality_metrics_tests;
