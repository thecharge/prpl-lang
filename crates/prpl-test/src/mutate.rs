//! Mutation testing (`prpl mutate`, `S-TST-6`, `S-TST-13`, `E044`) and type-driven fuzzer (`prpl test --fuzz`, `B-TST-2`).

use crate::runner::{SeededRng, TestRunConfig, run_test_source};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    ArrayDim, BinOp, Block, ElseBranch, Expr, FnDecl, Item, Stmt, StrPart, TypeExpr,
};
use prpl_syntax::{lex, parse};
use prpl_vm::{VmConfig, run_program};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// One generated source mutant for `prpl mutate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutantRecord {
    /// 1-based mutant ID.
    pub id: usize,
    /// File basename where the mutant was generated.
    pub file: String,
    /// 1-based line number of mutated construct.
    pub line: usize,
    /// Human-readable description (e.g. `>=` became `>`, `50` became `51`).
    pub description: String,
    /// True if test suite killed this mutant.
    pub killed: bool,
}

/// One excluded mutation site with a mandatory plain-English reason (`S-TST-13`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludedMutant {
    /// File basename.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// Human-readable mutation description.
    pub description: String,
    /// Plain-English exclusion reason.
    pub reason: String,
}

/// Aggregate result of `prpl mutate`.
#[derive(Debug, Clone, Default)]
pub struct MutationReport {
    /// All evaluated (non-excluded) mutants.
    pub mutants: Vec<MutantRecord>,
    /// All excluded mutants with reasons.
    pub excluded: Vec<ExcludedMutant>,
    /// Diagnostics (`E044` for missing exclusion reason).
    pub diagnostics: Vec<Diagnostic>,
    /// Number of PIR schemata builds performed (`1` for bundled schemata).
    pub builds: usize,
    /// Single-build `PRPL_MUTANT_ID` PIR schemata plan (`3.4`).
    pub schemata_plan: Option<prpl_pir::SchemataPlan>,
    /// Hypergraph `run:mutant` edge count recorded for this campaign (`3.4`).
    pub hypergraph_edges: usize,
}

impl MutationReport {
    /// Kill percentage (`0..=100`). Zero eligible mutants is unmeasured (`0%`), never `100%`.
    pub fn kill_score_pct(&self) -> u8 {
        if self.mutants.is_empty() {
            return 0;
        }
        let killed = self.mutants.iter().filter(|m| m.killed).count();
        #[allow(clippy::cast_possible_truncation)]
        let pct = ((killed * 100) / self.mutants.len()).min(100) as u8;
        pct
    }
}

#[derive(Debug, Clone)]
enum MutantKind {
    ReplaceToken {
        old_tok: String,
        new_tok: String,
        occ_on_line: usize,
    },
    DeleteStmt,
}

#[derive(Debug, Clone)]
struct MutantSite {
    file_base: String,
    is_test_file: bool,
    line: usize,
    fn_name: String,
    description: String,
    kind: MutantKind,
}

/// Validate `// mutate: skip`, `@mutate_skip`, `[[mutation.exclude]]` (`E044`) and run
/// AST-guided deterministic mutation testing (`S-TST-6`, `S-TST-13`).
pub fn run_mutation_suite(file: &str, src: &str, cfg: &TestRunConfig) -> MutationReport {
    let mut report = MutationReport::default();
    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        report.diagnostics.extend(parsed.diags);
        return report;
    }

    // Collect target code files: sibling non-test files in a package dir, or `file` itself.
    let target_files = match collect_code_files(file, src, &cfg.base_dir) {
        Ok(files) => files,
        Err(diagnostics) => {
            return MutationReport {
                diagnostics,
                ..MutationReport::default()
            };
        }
    };
    let mut by_line: BTreeMap<(String, usize), String> = BTreeMap::new();
    let mut by_fn: BTreeMap<(String, String), String> = BTreeMap::new();

    for (base, f_src, f_prog, _) in &target_files {
        collect_source_exclusions(
            base,
            f_src,
            f_prog,
            &mut by_line,
            &mut by_fn,
            &mut report.diagnostics,
        );
    }
    collect_toml_exclusions(&cfg.base_dir, &mut by_line, &mut report.diagnostics);

    if !report.diagnostics.is_empty() {
        return report;
    }
    if let Err(diagnostics) = check_baseline(file, src, cfg) {
        report.diagnostics = diagnostics;
        return report;
    }

    let (sites, file_sources) = mutation_sites(target_files);
    // Single-build PIR mutant-schemata instrumentation (`PRPL_MUTANT_ID`, `builds == 1`).
    let checked = prpl_check::check_program(&parsed.program, file);
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    report.builds = 1;
    report.schemata_plan = Some(prpl_pir::instrument_mutant_schemata(&pir));
    evaluate_mutant_sites(
        file,
        src,
        cfg,
        sites,
        &file_sources,
        (&by_line, &by_fn),
        &mut report,
    );
    report
}

type ExclusionMaps<'a> = (
    &'a BTreeMap<(String, usize), String>,
    &'a BTreeMap<(String, String), String>,
);

#[allow(clippy::too_many_arguments)]
fn evaluate_mutant_sites(
    file: &str,
    src: &str,
    cfg: &TestRunConfig,
    sites: Vec<MutantSite>,
    file_sources: &BTreeMap<String, String>,
    exclusions: ExclusionMaps<'_>,
    report: &mut MutationReport,
) {
    let (by_line, by_fn) = exclusions;
    let mut graph = prpl_query::HyperGraph::new();
    let mut next_id = 1usize;
    for site in sites {
        if let Some(reason) = by_fn
            .get(&(site.file_base.clone(), site.fn_name.clone()))
            .or_else(|| by_line.get(&(site.file_base.clone(), site.line)))
        {
            report.excluded.push(ExcludedMutant {
                file: site.file_base,
                line: site.line,
                description: site.description,
                reason: reason.clone(),
            });
            continue;
        }
        let Some(orig_src) = file_sources.get(&site.file_base) else {
            continue;
        };
        let Some(mutated_src) = apply_mutant_to_source(orig_src, site.line, &site.kind) else {
            continue;
        };
        let mut run_cfg = cfg.clone();
        run_cfg.max_steps = Some(50_000);
        let res = if site.is_test_file {
            run_test_source(file, &mutated_src, &run_cfg)
        } else {
            run_cfg
                .mutated_files
                .insert(site.file_base.clone(), mutated_src);
            run_test_source(file, src, &run_cfg)
        };
        let killed = !res.is_ok();
        let status = if killed {
            "status:killed"
        } else {
            "status:survived"
        };
        let mut_key = format!("mut_id:{}:{}:{next_id}", site.file_base, site.line);
        let file_key = format!("file:{}", site.file_base);
        graph.add_edge(
            &[
                prpl_constants::graph::EDGE_RUN_MUTANT,
                &mut_key,
                &file_key,
                status,
            ],
            1,
            0,
        );
        report.mutants.push(MutantRecord {
            id: next_id,
            file: site.file_base,
            line: site.line,
            description: site.description,
            killed,
        });
        next_id += 1;
    }
    report.hypergraph_edges = graph.edge_count();
}

type CodeFile = (String, String, prpl_syntax::ast::Program, bool);

fn mutation_sites(target_files: Vec<CodeFile>) -> (Vec<MutantSite>, BTreeMap<String, String>) {
    let mut sites = Vec::new();
    let mut file_sources = BTreeMap::new();
    for (base, f_src, f_prog, is_test_file) in target_files {
        file_sources.insert(base.clone(), f_src);
        let mut line_occ = BTreeMap::new();
        for item in &f_prog.items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::FnDecl(fd) = inner {
                collect_fn_mutants(&base, is_test_file, fd, &mut line_occ, &mut sites);
            }
        }
    }
    (sites, file_sources)
}

fn check_baseline(
    file: &str,
    src: &str,
    cfg: &TestRunConfig,
) -> Result<(), Vec<prpl_diag::Diagnostic>> {
    let baseline = run_test_source(file, src, cfg);
    if !baseline.cases.is_empty() && baseline.is_ok() {
        return Ok(());
    }
    let mut errors = baseline.diagnostics;
    errors.push(prpl_diag::testing::mutation_baseline(file));
    Err(errors)
}

fn collect_code_files(
    file: &str,
    src: &str,
    base_dir: &Path,
) -> Result<Vec<CodeFile>, Vec<Diagnostic>> {
    let mut files = Vec::new();
    let entry = Path::new(file)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file);
    for source in crate::sources::package(base_dir)? {
        let current = source.name == entry;
        files.push((source.name, source.text, source.program, current));
    }
    if files.is_empty() {
        files.push((
            entry.to_owned(),
            src.to_owned(),
            parse(src, file).program,
            true,
        ));
    }
    Ok(files)
}

fn collect_source_exclusions(
    file_base: &str,
    src: &str,
    prog: &prpl_syntax::ast::Program,
    by_line: &mut BTreeMap<(String, usize), String>,
    by_fn: &mut BTreeMap<(String, String), String>,
    diags: &mut Vec<Diagnostic>,
) {
    for (idx, line_txt) in src.lines().enumerate() {
        collect_line_exclusions(file_base, idx + 1, line_txt, by_line, diags);
    }
    collect_fn_exclusions(file_base, prog, by_fn, diags);
}

fn collect_line_exclusions(
    file_base: &str,
    line_no: usize,
    line_txt: &str,
    by_line: &mut BTreeMap<(String, usize), String>,
    diags: &mut Vec<Diagnostic>,
) {
    if let Some(pos) = line_txt.find("//")
        && let Some(after_skip) = line_txt[pos + 2..]
            .trim()
            .strip_prefix("mutate:")
            .map(str::trim)
            .and_then(|r| r.strip_prefix("skip"))
    {
        let reason = extract_quoted_reason(after_skip).map_or("", str::trim);
        let target_line = if line_txt[..pos].trim().is_empty() {
            line_no + 1
        } else {
            line_no
        };
        if reason.is_empty() {
            diags.push(prpl_diag::testing::mutation_comment(
                file_base, line_no, file_base, line_no,
            ));
        } else {
            by_line.insert((file_base.to_owned(), target_line), reason.to_owned());
        }
    }
    let trimmed = line_txt.trim();
    if trimmed.starts_with("@mutate(") || trimmed == "@mutate" {
        let reason = extract_quoted_reason(trimmed).map_or("", str::trim);
        if reason.is_empty() {
            diags.push(prpl_diag::testing::exclusion_reason(file_base, line_no));
        } else {
            by_line.insert((file_base.to_owned(), line_no + 1), reason.to_owned());
        }
    }
}

fn collect_fn_exclusions(
    file_base: &str,
    prog: &prpl_syntax::ast::Program,
    by_fn: &mut BTreeMap<(String, String), String>,
    diags: &mut Vec<Diagnostic>,
) {
    for item in &prog.items {
        let (exp_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        let Item::FnDecl(fd) = inner else { continue };
        for d in exp_decs
            .iter()
            .chain(fd.decorators.iter())
            .filter(|d| d.name == "mutate_skip")
        {
            let reason = match d.args.first() {
                Some(Expr::Str { parts, .. }) => parts
                    .iter()
                    .filter_map(|p| match p {
                        StrPart::Literal(s) => Some(s.as_str()),
                        StrPart::Interp(_) => None,
                    })
                    .collect::<String>(),
                _ => String::new(),
            };
            if reason.trim().is_empty() {
                diags.push(prpl_diag::testing::mutation_reason(
                    file_base, d.line, file_base, d.line,
                ));
            } else {
                by_fn.insert(
                    (file_base.to_owned(), fd.name.clone()),
                    reason.trim().to_owned(),
                );
            }
        }
    }
}

fn collect_toml_exclusions(
    base_dir: &Path,
    by_line: &mut BTreeMap<(String, usize), String>,
    diags: &mut Vec<Diagnostic>,
) {
    let pkg_toml = base_dir.join("pkg.toml");
    let Ok(raw) = fs::read_to_string(&pkg_toml) else {
        return;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
        return;
    };
    let Some(excl) = val
        .get("mutation")
        .and_then(|m| m.get("exclude"))
        .and_then(toml::Value::as_array)
    else {
        return;
    };
    for entry in excl {
        let f = entry
            .get("file")
            .and_then(toml::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let line = entry
            .get("line")
            .and_then(toml::Value::as_integer)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(0);
        let reason = entry
            .get("reason")
            .and_then(toml::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if reason.is_empty() {
            diags.push(prpl_diag::testing::manifest_exclusion_reason(
                "pkg.toml", 1, &f, line,
            ));
        } else {
            by_line.insert((f, line), reason);
        }
    }
}

fn collect_fn_mutants(
    file_base: &str,
    is_test_file: bool,
    fd: &FnDecl,
    line_occ: &mut BTreeMap<(usize, String), usize>,
    out: &mut Vec<MutantSite>,
) {
    collect_block_mutants(file_base, is_test_file, &fd.name, &fd.body, line_occ, out);
}

fn collect_block_mutants(
    file_base: &str,
    is_test_file: bool,
    fn_name: &str,
    block: &Block,
    line_occ: &mut BTreeMap<(usize, String), usize>,
    out: &mut Vec<MutantSite>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => {
                out.push(MutantSite {
                    file_base: file_base.to_owned(),
                    is_test_file,
                    line: *line,
                    fn_name: fn_name.to_owned(),
                    description: "the statement was removed".to_owned(),
                    kind: MutantKind::DeleteStmt,
                });
                collect_expr_mutants(file_base, is_test_file, fn_name, target, line_occ, out);
                collect_expr_mutants(file_base, is_test_file, fn_name, value, line_occ, out);
            }
            Stmt::Expr { expr, line } => {
                if !matches!(expr, Expr::For { .. }) {
                    out.push(MutantSite {
                        file_base: file_base.to_owned(),
                        is_test_file,
                        line: *line,
                        fn_name: fn_name.to_owned(),
                        description: "the statement was removed".to_owned(),
                        kind: MutantKind::DeleteStmt,
                    });
                }
                collect_expr_mutants(file_base, is_test_file, fn_name, expr, line_occ, out);
            }
            Stmt::Let { value, .. }
            | Stmt::Yield { value, .. }
            | Stmt::Defer { expr: value, .. }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Exit {
                message: Some(value),
                ..
            } => {
                collect_expr_mutants(file_base, is_test_file, fn_name, value, line_occ, out);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                collect_expr_mutants(file_base, is_test_file, fn_name, cond, line_occ, out);
                collect_block_mutants(file_base, is_test_file, fn_name, then_block, line_occ, out);
                if let Some(ElseBranch::Block(b)) = else_branch {
                    collect_block_mutants(file_base, is_test_file, fn_name, b, line_occ, out);
                } else if let Some(ElseBranch::ElseIf(inner)) = else_branch {
                    let tmp = Block {
                        stmts: vec![(**inner).clone()],
                        line: block.line,
                        end_line: block.end_line,
                    };
                    collect_block_mutants(file_base, is_test_file, fn_name, &tmp, line_occ, out);
                }
            }
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
}

fn push_replace_mutant(
    file_base: &str,
    is_test_file: bool,
    fn_name: &str,
    line: usize,
    (old_tok, new_tok): (String, String),
    line_occ: &mut BTreeMap<(usize, String), usize>,
    out: &mut Vec<MutantSite>,
) {
    let occ = *line_occ
        .entry((line, old_tok.clone()))
        .and_modify(|c| *c += 1)
        .or_insert(0);
    out.push(MutantSite {
        file_base: file_base.to_owned(),
        is_test_file,
        line,
        fn_name: fn_name.to_owned(),
        description: format!("`{old_tok}` became `{new_tok}`"),
        kind: MutantKind::ReplaceToken {
            old_tok,
            new_tok,
            occ_on_line: occ,
        },
    });
}

fn collect_expr_mutants(
    file_base: &str,
    is_test_file: bool,
    fn_name: &str,
    expr: &Expr,
    line_occ: &mut BTreeMap<(usize, String), usize>,
    out: &mut Vec<MutantSite>,
) {
    use prpl_syntax::visitor::AstVisitor;
    MutantCollector {
        file_base,
        is_test_file,
        fn_name,
        line_occ,
        out,
    }
    .visit_expr(expr);
}

struct MutantCollector<'a> {
    file_base: &'a str,
    is_test_file: bool,
    fn_name: &'a str,
    line_occ: &'a mut BTreeMap<(usize, String), usize>,
    out: &'a mut Vec<MutantSite>,
}

impl prpl_syntax::visitor::AstVisitor for MutantCollector<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        let replacement = match expr {
            Expr::Binary { op, line, .. } => {
                swap_bin_op(*op).map(|(old, new)| (*line, (old.to_owned(), new.to_owned())))
            }
            Expr::Bool { value, line } => Some((*line, (value.to_string(), (!value).to_string()))),
            Expr::Int {
                value,
                line,
                unit: None,
                ..
            } => Some((
                *line,
                (value.to_string(), value.saturating_add(1).to_string()),
            )),
            _ => None,
        };
        if let Some((line, tokens)) = replacement {
            push_replace_mutant(
                self.file_base,
                self.is_test_file,
                self.fn_name,
                line,
                tokens,
                self.line_occ,
                self.out,
            );
        }
        prpl_syntax::visitor::walk_expr(self, expr);
    }

    fn visit_block(&mut self, block: &Block) {
        collect_block_mutants(
            self.file_base,
            self.is_test_file,
            self.fn_name,
            block,
            self.line_occ,
            self.out,
        );
    }
}

const fn swap_bin_op(op: BinOp) -> Option<(&'static str, &'static str)> {
    match op {
        BinOp::Lt => Some(("<", "<=")),
        BinOp::Le => Some(("<=", "<")),
        BinOp::Gt => Some((">", ">=")),
        BinOp::Ge => Some((">=", ">")),
        BinOp::Eq => Some(("==", "!=")),
        BinOp::Ne => Some(("!=", "==")),
        BinOp::Add => Some(("+", "-")),
        BinOp::Sub => Some(("-", "+")),
        BinOp::Mul => Some(("*", "+")),
        BinOp::Div => Some(("/", "*")),
        BinOp::And => Some(("&&", "||")),
        BinOp::Or => Some(("||", "&&")),
        _ => None,
    }
}

fn apply_mutant_to_source(src: &str, line: usize, kind: &MutantKind) -> Option<String> {
    let mut lines: Vec<String> = src.lines().map(ToOwned::to_owned).collect();
    if line == 0 || line > lines.len() {
        return None;
    }
    let idx = line - 1;
    match kind {
        MutantKind::DeleteStmt => {
            lines[idx] = String::new();
            Some(lines.join("\n") + "\n")
        }
        MutantKind::ReplaceToken {
            old_tok,
            new_tok,
            occ_on_line,
        } => {
            let line_str = &lines[idx];
            let (tokens, _) = lex(line_str, "<mut>");
            let mut seen = 0usize;
            for tok in &tokens {
                let raw = line_str.get(tok.span.start..tok.span.end).unwrap_or("");
                let normalized = raw.replace('_', "");
                if raw == old_tok || normalized == *old_tok {
                    if seen == *occ_on_line {
                        let mut replaced = String::with_capacity(line_str.len() + new_tok.len());
                        replaced.push_str(&line_str[..tok.span.start]);
                        replaced.push_str(new_tok);
                        replaced.push_str(&line_str[tok.span.end..]);
                        lines[idx] = replaced;
                        return Some(lines.join("\n") + "\n");
                    }
                    seen += 1;
                }
            }
            None
        }
    }
}

fn extract_quoted_reason(line: &str) -> Option<&str> {
    let delim = if line.contains('`') { '`' } else { '"' };
    let start = line.find(delim)? + 1;
    let rest = &line[start..];
    let end = rest.find(delim)?;
    Some(&rest[..end])
}

/// Failure found by type-driven fuzzing (`prpl test --fuzz`, `B-TST-2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzCrash {
    /// Target function name.
    pub function: String,
    /// Seed / iteration index.
    pub iteration: usize,
    /// Generated PRPL call expression that triggered the fault.
    pub repro_call: String,
    /// Fault code (`F001`–`F009`).
    pub fault_code: String,
    /// Fault message.
    pub message: String,
}

/// Run type-driven fuzzer over every top-level typed function in `src` (`B-TST-2`).
pub fn run_type_fuzzer(file: &str, src: &str, seed: u64, iterations: usize) -> Vec<FuzzCrash> {
    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        return Vec::new();
    }
    let declarations = prpl_syntax::aliases::declarations(&parsed.program);
    let mut rng = SeededRng::new(seed);
    let mut crashes = Vec::new();
    for item in &parsed.program.items {
        let Item::FnDecl(fd) = item else {
            continue;
        };
        if fd.name == "main" || fd.params.is_empty() {
            continue;
        }
        for iter in 0..iterations {
            let args: Option<Vec<String>> = fd
                .params
                .iter()
                .map(|p| {
                    let limits = prpl_syntax::aliases::integer_limits(&p.ty, |name| {
                        declarations.get(name).copied()
                    });
                    fuzz_arg_literal(limits.unwrap_or(&p.ty), iter, &mut rng)
                })
                .collect();
            let Some(args) = args else { continue };
            let call = format!("{}({})", fd.name, args.join(", "));
            let harness = format!("{src}\nlet _fuzz_out = {call}\n");
            let harness_parsed = parse(&harness, file);
            if !harness_parsed.diags.is_empty() {
                continue;
            }
            let out = run_program(
                &harness_parsed.program,
                &VmConfig {
                    max_steps: 50_000,
                    forbid_io: true,
                    ..VmConfig::default()
                },
            );
            if let Some(fault) = out.fault {
                crashes.push(FuzzCrash {
                    function: fd.name.clone(),
                    iteration: iter,
                    repro_call: call,
                    fault_code: fault.code.to_owned(),
                    message: fault.message,
                });
                break;
            }
        }
    }
    crashes
}

fn fuzz_arg_literal(ty: &TypeExpr, iter: usize, rng: &mut SeededRng) -> Option<String> {
    if let Some((lo, hi)) = prpl_syntax::aliases::integer_endpoints(ty) {
        let sample = match iter {
            0 => lo,
            1 => hi,
            _ => rng.integer_in(lo, hi),
        };
        // The positive magnitude of the minimum value cannot be an integer token.
        return Some(if sample == i64::MIN {
            format!("(-{} - 1)", i64::MAX)
        } else {
            sample.to_string()
        });
    }
    Some(match ty {
        TypeExpr::Named { path, .. } => {
            fuzz_scalar(path.last().map_or("", String::as_str), iter, rng)
        }
        TypeExpr::Limits { base, .. } => fuzz_arg_literal(base, iter, rng)?,
        TypeExpr::List(_) => "[]".to_owned(),
        TypeExpr::Array { elem, dims } => fuzz_array(elem, dims, iter, rng)?,
        _ => "0".to_owned(),
    })
}

// Bound source construction even for enormous fixed dimensions. Generate each
// symbolic dimension deterministically across the entire invocation.
fn fuzz_array(
    elem: &TypeExpr,
    dims: &[ArrayDim],
    iter: usize,
    rng: &mut SeededRng,
) -> Option<String> {
    const SOURCE_LIMIT: usize = 50_000;
    let mut row = fuzz_arg_literal(elem, iter, rng)?;
    for dim in dims.iter().rev() {
        let n = match dim {
            ArrayDim::Fixed(n) => *n,
            ArrayDim::Named(_) => iter % 3,
        };
        if (row.len() + 2).checked_mul(n)? > SOURCE_LIMIT {
            return None;
        }
        row = format!("[{}]", vec![row.as_str(); n].join(", "));
    }
    Some(row)
}

fn fuzz_float_like(iter: usize, rng: &mut SeededRng, suffix: &str) -> String {
    match iter {
        0 => format!("0{suffix}"),
        1 => format!("-1.5{suffix}"),
        _ => format!(
            "{}.5{suffix}",
            i64::try_from(rng.next_u64() % 101).unwrap_or(0) - 50
        ),
    }
}

fn fuzz_scalar(name: &str, iter: usize, rng: &mut SeededRng) -> String {
    match name {
        "int" | "i64" | "i32" | "u64" | "u32" => match iter {
            0 => "0".to_owned(),
            1 => "-1".to_owned(),
            2 => "1".to_owned(),
            3 => i64::MAX.to_string(),
            _ => (i64::try_from(rng.next_u64() % 201).unwrap_or(0) - 100).to_string(),
        },
        "float" | "f64" | "f32" => fuzz_float_like(iter, rng, if iter == 0 { ".0" } else { "" }),
        "decimal" | "Decimal" => fuzz_float_like(iter, rng, "d"),
        "bool" => iter.is_multiple_of(2).to_string(),
        "text" => match iter {
            0 => "``".to_owned(),
            1 => "`a`".to_owned(),
            _ => format!("`s{}`", rng.next_u64() % 1000),
        },
        _ => "0".to_owned(),
    }
}

#[test]
fn decimal_generators_preserve_type_suffixes_and_signs() {
    let mut rng = SeededRng::new(73);
    for name in ["decimal", "Decimal"] {
        assert_eq!(fuzz_scalar(name, 0, &mut rng), "0d");
        assert_eq!(fuzz_scalar(name, 1, &mut rng), "-1.5d");
        assert!(
            fuzz_scalar(name, 2, &mut rng)
                .strip_suffix(".5d")
                .is_some_and(|s| s.parse::<i64>().is_ok())
        );
    }
}
