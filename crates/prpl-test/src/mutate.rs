//! Mutation testing (`prpl mutate`, `S-TST-6`, `S-TST-13`, `E044`) and type-driven fuzzer (`prpl test --fuzz`, `B-TST-2`).

use crate::runner::{SeededRng, TestRunConfig, run_test_source};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, Item, Stmt, StrPart, TypeExpr,
};
use prpl_syntax::{lex, parse};
use prpl_vm::{VmConfig, run_program};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
}

impl MutationReport {
    /// Kill percentage (`0..=100`).
    pub fn kill_score_pct(&self) -> u8 {
        if self.mutants.is_empty() {
            return 100;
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
    let target_files = collect_code_files(file, src, &cfg.base_dir);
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

    // Collect every AST mutant across all target code files
    let mut sites = Vec::new();
    let mut file_sources: BTreeMap<String, String> = BTreeMap::new();
    for (base, f_src, f_prog, is_test_file) in target_files {
        file_sources.insert(base.clone(), f_src);
        let mut line_occ: BTreeMap<(usize, String), usize> = BTreeMap::new();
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
        report.mutants.push(MutantRecord {
            id: next_id,
            file: site.file_base,
            line: site.line,
            description: site.description,
            killed: !res.is_ok(),
        });
        next_id += 1;
    }

    report
}

fn collect_code_files(
    file: &str,
    src: &str,
    base_dir: &Path,
) -> Vec<(String, String, prpl_syntax::ast::Program, bool)> {
    let mut out = Vec::new();
    let is_pkg = base_dir.join("pkg.toml").is_file();
    if is_pkg && let Ok(entries) = fs::read_dir(base_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("prpl")
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|s| s.ends_with("_test.prpl"))
            })
            .collect();
        files.sort();
        for f in files {
            if let Ok(f_src) = fs::read_to_string(&f) {
                let parsed = parse(&f_src, &f.display().to_string());
                if parsed.diags.is_empty() {
                    let base = f
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_owned();
                    out.push((base, f_src, parsed.program, false));
                }
            }
        }
    }
    if out.is_empty() {
        let parsed = parse(src, file);
        let base = Path::new(file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(file)
            .to_owned();
        out.push((base, src.to_owned(), parsed.program, true));
    }
    out
}

#[allow(clippy::too_many_lines)]
fn collect_source_exclusions(
    file_base: &str,
    src: &str,
    prog: &prpl_syntax::ast::Program,
    by_line: &mut BTreeMap<(String, usize), String>,
    by_fn: &mut BTreeMap<(String, String), String>,
    diags: &mut Vec<Diagnostic>,
) {
    for (idx, line_txt) in src.lines().enumerate() {
        let line_no = idx + 1;
        // Check `// mutate: skip "reason"` comment
        if let Some(pos) = line_txt.find("//") {
            let comment = line_txt[pos + 2..].trim();
            if let Some(rest) = comment.strip_prefix("mutate:") {
                let rest = rest.trim();
                if let Some(after_skip) = rest.strip_prefix("skip") {
                    let reason = extract_quoted_reason(after_skip).map_or("", str::trim);
                    let target_line = if line_txt[..pos].trim().is_empty() {
                        line_no + 1
                    } else {
                        line_no
                    };
                    if reason.is_empty() {
                        diags.push(Diagnostic::error(
                            "E044",
                            file_base,
                            line_no,
                            format!(
                                "{file_base}:{line_no}: a mutate skip needs a reason, like // mutate: skip \"same result when equal\""
                            ),
                            "Every mutation exclusion must explain why the line is excluded.",
                            "Add a quoted plain-English reason after // mutate: skip.",
                        ));
                    } else {
                        by_line.insert((file_base.to_owned(), target_line), reason.to_owned());
                    }
                }
            }
        }
        // Preserve legacy `@mutate("reason")` / `@mutate` check for existing unit tests
        let trimmed = line_txt.trim();
        if trimmed.starts_with("@mutate(") || trimmed == "@mutate" {
            let reason = extract_quoted_reason(trimmed).map_or("", str::trim);
            if reason.is_empty() {
                diags.push(Diagnostic::error(
                    "E044",
                    file_base,
                    line_no,
                    "@mutate exclusion requires a non-empty reason",
                    "Every mutation exclusion must explain why the line is excluded.",
                    "Write @mutate(\"reason\") with a plain-English reason.",
                ));
            } else {
                by_line.insert((file_base.to_owned(), line_no + 1), reason.to_owned());
            }
        }
    }

    // Check `@mutate_skip("reason")` on functions
    for item in &prog.items {
        let (exp_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        if let Item::FnDecl(fd) = inner {
            for d in exp_decs.iter().chain(fd.decorators.iter()) {
                if d.name == "mutate_skip" {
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
                        diags.push(Diagnostic::error(
                            "E044",
                            file_base,
                            d.line,
                            format!("{file_base}:{}: @mutate_skip needs a reason", d.line),
                            "Every mutation exclusion must explain why the function is excluded.",
                            "Write @mutate_skip(\"reason\").",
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
            diags.push(Diagnostic::error(
                "E044",
                "pkg.toml",
                1,
                format!("pkg.toml: the exclusion of {f}:{line} needs a reason"),
                "Every [[mutation.exclude]] entry must state a reason.",
                "Add reason = \"...\" to the exclusion entry.",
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
            _ => {}
        }
    }
}

#[allow(clippy::too_many_lines)]
fn collect_expr_mutants(
    file_base: &str,
    is_test_file: bool,
    fn_name: &str,
    expr: &Expr,
    line_occ: &mut BTreeMap<(usize, String), usize>,
    out: &mut Vec<MutantSite>,
) {
    match expr {
        Expr::Binary {
            op,
            left,
            right,
            line,
        } => {
            if let Some((old_s, new_s)) = swap_bin_op(*op) {
                let occ = *line_occ
                    .entry((*line, old_s.to_owned()))
                    .and_modify(|c| *c += 1)
                    .or_insert(0);
                out.push(MutantSite {
                    file_base: file_base.to_owned(),
                    is_test_file,
                    line: *line,
                    fn_name: fn_name.to_owned(),
                    description: format!("`{old_s}` became `{new_s}`"),
                    kind: MutantKind::ReplaceToken {
                        old_tok: old_s.to_owned(),
                        new_tok: new_s.to_owned(),
                        occ_on_line: occ,
                    },
                });
            }
            collect_expr_mutants(file_base, is_test_file, fn_name, left, line_occ, out);
            collect_expr_mutants(file_base, is_test_file, fn_name, right, line_occ, out);
        }
        Expr::Bool { value, line } => {
            let old_s = if *value { "true" } else { "false" };
            let new_s = if *value { "false" } else { "true" };
            let occ = *line_occ
                .entry((*line, old_s.to_owned()))
                .and_modify(|c| *c += 1)
                .or_insert(0);
            out.push(MutantSite {
                file_base: file_base.to_owned(),
                is_test_file,
                line: *line,
                fn_name: fn_name.to_owned(),
                description: format!("`{old_s}` became `{new_s}`"),
                kind: MutantKind::ReplaceToken {
                    old_tok: old_s.to_owned(),
                    new_tok: new_s.to_owned(),
                    occ_on_line: occ,
                },
            });
        }
        Expr::Int { value, line, unit } if unit.is_none() => {
            let old_s = value.to_string();
            let new_s = value.saturating_add(1).to_string();
            let occ = *line_occ
                .entry((*line, old_s.clone()))
                .and_modify(|c| *c += 1)
                .or_insert(0);
            out.push(MutantSite {
                file_base: file_base.to_owned(),
                is_test_file,
                line: *line,
                fn_name: fn_name.to_owned(),
                description: format!("`{old_s}` became `{new_s}`"),
                kind: MutantKind::ReplaceToken {
                    old_tok: old_s,
                    new_tok: new_s,
                    occ_on_line: occ,
                },
            });
        }
        Expr::For { kind, body, .. } => {
            match kind {
                ForKind::While(cond) => {
                    collect_expr_mutants(file_base, is_test_file, fn_name, cond, line_occ, out);
                }
                ForKind::Each { iter, .. } => {
                    collect_expr_mutants(file_base, is_test_file, fn_name, iter, line_occ, out);
                }
                ForKind::Forever => {}
            }
            collect_block_mutants(file_base, is_test_file, fn_name, body, line_occ, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_expr_mutants(file_base, is_test_file, fn_name, callee, line_occ, out);
            for (_, a) in args {
                collect_expr_mutants(file_base, is_test_file, fn_name, a, line_occ, out);
            }
        }
        Expr::Index { value, indices, .. } => {
            collect_expr_mutants(file_base, is_test_file, fn_name, value, line_occ, out);
            for idx in indices {
                if let prpl_syntax::ast::IndexItem::Single(e) = idx {
                    collect_expr_mutants(file_base, is_test_file, fn_name, e, line_occ, out);
                }
            }
        }
        Expr::Unary { expr: e, .. }
        | Expr::Or { left: e, .. }
        | Expr::As { expr: e, .. }
        | Expr::Field { value: e, .. } => {
            collect_expr_mutants(file_base, is_test_file, fn_name, e, line_occ, out);
        }
        Expr::Pipe { left, right, .. } => {
            collect_expr_mutants(file_base, is_test_file, fn_name, left, line_occ, out);
            collect_expr_mutants(file_base, is_test_file, fn_name, right, line_occ, out);
        }
        Expr::List { items, .. } => {
            for (_, it) in items {
                collect_expr_mutants(file_base, is_test_file, fn_name, it, line_occ, out);
            }
        }
        _ => {}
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
    let start = line.find('"')? + 1;
    let rest = &line[start..];
    let end = rest.find('"')?;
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
            let args: Vec<String> = fd
                .params
                .iter()
                .map(|p| fuzz_arg_literal(&p.ty, iter, &mut rng))
                .collect();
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

fn fuzz_arg_literal(ty: &TypeExpr, iter: usize, rng: &mut SeededRng) -> String {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map_or("", String::as_str) {
            "int" | "i64" | "i32" | "u64" | "u32" => match iter {
                0 => "0".to_owned(),
                1 => "-1".to_owned(),
                2 => "1".to_owned(),
                3 => i64::MAX.to_string(),
                _ => (i64::try_from(rng.next_u64() % 201).unwrap_or(0) - 100).to_string(),
            },
            "float" | "f64" | "f32" => match iter {
                0 => "0.0".to_owned(),
                1 => "-1.5".to_owned(),
                _ => format!(
                    "{}.5",
                    i64::try_from(rng.next_u64() % 101).unwrap_or(0) - 50
                ),
            },
            "bool" => {
                if iter.is_multiple_of(2) {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            "text" => match iter {
                0 => "\"\"".to_owned(),
                1 => "\"a\"".to_owned(),
                _ => format!("\"s{}\"", rng.next_u64() % 1000),
            },
            _ => "0".to_owned(),
        },
        TypeExpr::Limits { base, .. } => fuzz_arg_literal(base, iter, rng),
        TypeExpr::List(_) => "[]".to_owned(),
        _ => "0".to_owned(),
    }
}
