//! Compile-time semantic linter and first-class compiler marker enforcement (`46.1`, `46.2`).
//!
//! Validates `@pure`, `@hot`, `@cold`, `@noalias`, `@align(N)`, `@const_eval`,
//! and `@verify(pre, post)` declarations, plus unambiguous crossed-argument warnings.

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Decorator, Expr, FnDecl, Item, Pattern, Program, Stmt};
use std::collections::{BTreeMap, BTreeSet};

const IMPURE_CALLEES: &[&str] = &[
    "print",
    "read",
    "write",
    "write_csv",
    "write_json",
    "exit",
    "sleep",
    "now",
    "now_ns",
    "fs.read",
    "fs.write",
    "fs.delete",
    "fs.append",
    "fs.lock_directory",
    "http.get",
    "http.post",
    "http.put",
    "http.delete",
    "http.serve",
    "board.put",
    "board.set",
    "board.delete",
    "board.open",
    "queue.push",
    "queue.pop",
    "log.info",
    "log.warn",
    "log.error",
    "log.debug",
    "log.set_level",
];

/// Run compiler-marker validation and semantic lint checks over a parsed `Program`.
#[must_use]
pub fn check_markers_and_lint(program: &Program, file: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut fn_params: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut impure_fns: BTreeSet<String> = BTreeSet::new();
    collect_fn_info(program, &mut fn_params, &mut impure_fns);

    for item in &program.items {
        check_item(item, file, &fn_params, &impure_fns, &mut diags);
    }
    diags
}

fn collect_fn_info(
    program: &Program,
    fn_params: &mut BTreeMap<String, Vec<String>>,
    impure_fns: &mut BTreeSet<String>,
) {
    let mut callers = BTreeMap::<String, Vec<&str>>::new();
    for item in &program.items {
        if let Some(fd) = unwrap_fn_decl(item) {
            let names: Vec<String> = fd
                .params
                .iter()
                .map(|p| match &p.pat {
                    Pattern::Ident(name) => name.clone(),
                    _ => String::new(),
                })
                .collect();
            fn_params.insert(fd.name.clone(), names);
            for (callee, _) in calls(&fd.body.stmts) {
                callers.entry(callee).or_default().push(&fd.name);
            }
        }
    }
    // Propagate known effects back to callers independently of declaration order.
    let mut pending = IMPURE_CALLEES.to_vec();
    while let Some(callee) = pending.pop() {
        for &caller in callers.get(callee).into_iter().flatten() {
            if impure_fns.insert(caller.to_owned()) {
                pending.push(caller);
            }
        }
    }
}

fn unwrap_fn_decl(item: &Item) -> Option<&FnDecl> {
    match item {
        Item::FnDecl(fd) => Some(fd),
        Item::Export { item: inner, .. } => unwrap_fn_decl(inner),
        _ => None,
    }
}

fn check_item(
    item: &Item,
    file: &str,
    fn_params: &BTreeMap<String, Vec<String>>,
    impure_fns: &BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    match item {
        Item::FnDecl(fd) => check_fn(fd, &[], file, fn_params, impure_fns, diags),
        Item::Export {
            item: inner,
            decorators,
            ..
        } => {
            if let Item::FnDecl(fd) = inner.as_ref() {
                check_fn(fd, decorators, file, fn_params, impure_fns, diags);
            } else {
                check_item(inner, file, fn_params, impure_fns, diags);
            }
        }
        Item::Stmt(stmt) => check_stmt_lints(stmt, file, fn_params, diags),
        _ => {}
    }
}

fn check_fn(
    fd: &FnDecl,
    outer: &[Decorator],
    file: &str,
    fn_params: &BTreeMap<String, Vec<String>>,
    impure_fns: &BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    let markers = outer.iter().chain(&fd.decorators);
    let has = |name| markers.clone().any(|d| d.name == name);
    let has_hot = has("hot");
    let has_cold = has("cold");
    if has_hot && has_cold {
        diags.push(prpl_diag::checking::invalid_compiler_marker(
            file,
            fd.line,
            "hot",
            "function cannot carry both `@hot` and `@cold`",
        ));
    }
    for dec in markers.clone() {
        check_marker_args(dec, file, diags);
    }
    if has("pure")
        && let Some((callee, line)) = body_calls_impure(&fd.body.stmts, impure_fns)
    {
        diags.push(prpl_diag::checking::impure_in_pure(
            file, line, &fd.name, &callee,
        ));
    }
    if has("const_eval")
        && let Some((callee, line)) = body_calls_impure(&fd.body.stmts, impure_fns)
    {
        diags.push(prpl_diag::checking::invalid_compiler_marker(
            file,
            line,
            "const_eval",
            &format!("cannot evaluate impure call '{callee}' at compile time"),
        ));
    }
    for stmt in &fd.body.stmts {
        check_stmt_lints(stmt, file, fn_params, diags);
    }
}

fn check_marker_args(dec: &Decorator, file: &str, diags: &mut Vec<Diagnostic>) {
    match dec.name.as_str() {
        "align" => {
            let valid = matches!(
                dec.args.as_slice(),
                [Expr::Int { value, .. }]
                    if (1..=4096).contains(value)
                        && u64::try_from(*value).is_ok_and(u64::is_power_of_two)
            );
            if !valid {
                diags.push(prpl_diag::checking::invalid_compiler_marker(
                    file,
                    dec.line,
                    "align",
                    "alignment must be a power of two from 1 to 4096",
                ));
            }
        }
        "verify" if dec.args.is_empty() || dec.args.len() > 2 => {
            diags.push(prpl_diag::checking::invalid_compiler_marker(
                file,
                dec.line,
                "verify",
                "expected `@verify(post)` or `@verify(pre, post)`",
            ));
        }
        _ => {}
    }
}

fn calls(stmts: &[Stmt]) -> Vec<(String, usize)> {
    use prpl_syntax::AstVisitor;
    struct Calls(Vec<(String, usize)>);
    impl AstVisitor for Calls {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Call { callee, line, .. } = expr
                && let Some(name) = crate::compliance::callee_dotted_name(callee)
            {
                self.0.push((name, *line));
            }
            prpl_syntax::walk_expr(self, expr);
        }
    }
    let mut calls = Calls(Vec::new());
    for stmt in stmts {
        calls.visit_stmt(stmt);
    }
    calls.0
}

fn body_calls_impure(stmts: &[Stmt], impure_fns: &BTreeSet<String>) -> Option<(String, usize)> {
    calls(stmts)
        .into_iter()
        .find(|(name, _)| IMPURE_CALLEES.contains(&name.as_str()) || impure_fns.contains(name))
}

fn check_stmt_lints(
    stmt: &Stmt,
    file: &str,
    fn_params: &BTreeMap<String, Vec<String>>,
    diags: &mut Vec<Diagnostic>,
) {
    use prpl_syntax::AstVisitor;
    struct CrossedVisitor<'a> {
        file: &'a str,
        fn_params: &'a BTreeMap<String, Vec<String>>,
        diags: &'a mut Vec<Diagnostic>,
    }
    impl AstVisitor for CrossedVisitor<'_> {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Call {
                callee, args, line, ..
            } = expr
            {
                check_call_crossed(callee, args, *line, self.file, self.fn_params, self.diags);
            }
            prpl_syntax::walk_expr(self, expr);
        }
    }
    let mut visitor = CrossedVisitor {
        file,
        fn_params,
        diags,
    };
    visitor.visit_stmt(stmt);
}

fn check_call_crossed(
    callee: &Expr,
    args: &[(bool, Expr)],
    line: usize,
    file: &str,
    fn_params: &BTreeMap<String, Vec<String>>,
    diags: &mut Vec<Diagnostic>,
) {
    if let Expr::Ident { name, .. } = callee
        && let Some(params) = fn_params.get(name)
        && params.len() == args.len()
        && params.len() >= 2
    {
        for i in 0..params.len() {
            for j in (i + 1)..params.len() {
                if let ((_, Expr::Ident { name: a, .. }), (_, Expr::Ident { name: b, .. })) =
                    (&args[i], &args[j])
                    && a == &params[j]
                    && b == &params[i]
                    && a != b
                    && a.len() >= 3
                    && b.len() >= 3
                {
                    diags.push(prpl_diag::checking::crossed_argument_names(
                        file, line, name, a, b,
                    ));
                }
            }
        }
    }
}

/// A machine-applicable source fix produced by a pedantic lint (Task 15.13).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LintFix {
    /// 1-based line number to rewrite.
    pub line: usize,
    /// Exact substring on that line to replace.
    pub old_text: String,
    /// Replacement substring.
    pub new_text: String,
    /// Short plain-English explanation.
    pub message: String,
}

/// One pedantic lint finding with optional machine-applicable `--fix` (Task 15.13).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PedanticFinding {
    /// Lint rule code (`P001`..`P006`).
    pub code: String,
    /// Category (`"correctness"`, `"style"`, `"performance"`).
    pub category: String,
    /// Source file path.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// Human-readable lint message.
    pub message: String,
    /// Optional safe machine-applicable fix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<LintFix>,
}

/// Run pedantic correctness, style, and performance lints mapped to `[quality]` profiles (Task 15.13).
#[must_use]
pub fn check_pedantic_lints(
    program: &Program,
    source: &str,
    file: &str,
    profile: prpl_config::quality::QualityProfile,
) -> Vec<PedanticFinding> {
    let strict_style = !matches!(profile, prpl_config::quality::QualityProfile::Standard);
    let lines: Vec<&str> = source.lines().collect();
    let mut findings = Vec::new();
    for item in &program.items {
        if let Some(fd) = unwrap_fn_decl(item) {
            check_fn_pedantic(fd, &lines, file, strict_style, &mut findings);
        } else if let Item::Stmt(stmt) = item {
            check_stmt_pedantic(stmt, &lines, file, strict_style, &mut findings);
        }
    }
    findings
}

/// Apply all machine-applicable [`LintFix`] suggestions to `source` deterministically (Task 15.13).
#[must_use]
pub fn apply_lint_fixes(source: &str, findings: &[PedanticFinding]) -> String {
    let had_trailing_nl = source.ends_with('\n');
    let mut lines: Vec<String> = source.lines().map(ToOwned::to_owned).collect();
    for f in findings {
        if let Some(fix) = &f.fix
            && fix.line >= 1
            && fix.line <= lines.len()
        {
            let slot = &mut lines[fix.line - 1];
            if slot.contains(&fix.old_text) {
                *slot = slot.replacen(&fix.old_text, &fix.new_text, 1);
            }
        }
    }
    let mut out = lines.join("\n");
    if had_trailing_nl {
        out.push('\n');
    }
    out
}

fn check_fn_pedantic(
    fd: &FnDecl,
    lines: &[&str],
    file: &str,
    strict_style: bool,
    out: &mut Vec<PedanticFinding>,
) {
    let used_idents = collect_used_idents(&fd.body.stmts);
    for stmt in &fd.body.stmts {
        if let Stmt::Let {
            pat: Pattern::Ident(name),
            line,
            ..
        } = stmt
            && !name.starts_with('_')
            && !used_idents.contains(name)
        {
            let fix = lines.get(line.saturating_sub(1)).and_then(|src_line| {
                let old = format!("let {name}");
                src_line.contains(&old).then(|| LintFix {
                    line: *line,
                    old_text: old,
                    new_text: format!("let _{name}"),
                    message: format!("Prefix unused binding `{name}` with `_`."),
                })
            });
            out.push(PedanticFinding {
                code: "P005".to_owned(),
                category: "correctness".to_owned(),
                file: file.to_owned(),
                line: *line,
                message: format!("Unused local binding `{name}`."),
                fix,
            });
        }
        check_stmt_pedantic(stmt, lines, file, strict_style, out);
    }
}

fn collect_used_idents(stmts: &[Stmt]) -> BTreeSet<String> {
    use prpl_syntax::AstVisitor;
    struct IdentCollector(BTreeSet<String>);
    impl AstVisitor for IdentCollector {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Ident { name, .. } = expr {
                self.0.insert(name.clone());
            }
            prpl_syntax::walk_expr(self, expr);
        }
    }
    let mut c = IdentCollector(BTreeSet::new());
    for s in stmts {
        c.visit_stmt(s);
    }
    c.0
}

fn check_stmt_pedantic(
    stmt: &Stmt,
    lines: &[&str],
    file: &str,
    strict_style: bool,
    out: &mut Vec<PedanticFinding>,
) {
    if let Stmt::If {
        then_block,
        else_branch,
        line,
        ..
    } = stmt
    {
        if then_block.stmts.is_empty() {
            out.push(PedanticFinding {
                code: "P004".to_owned(),
                category: "style".to_owned(),
                file: file.to_owned(),
                line: *line,
                message: "Empty `if` branch has no effect.".to_owned(),
                fix: None,
            });
        }
        if strict_style
            && let Some(prpl_syntax::ast::ElseBranch::Block(eb)) = else_branch
            && is_bool_return_block(then_block, true)
            && is_bool_return_block(eb, false)
        {
            out.push(PedanticFinding {
                code: "P006".to_owned(),
                category: "style".to_owned(),
                file: file.to_owned(),
                line: *line,
                message:
                    "Simplify `if cond { return true } else { return false }` to `return cond`."
                        .to_owned(),
                fix: None,
            });
        }
    }
    let mut v = ExprPedantic { lines, file, out };
    prpl_syntax::walk_stmt(&mut v, stmt);
}

struct ExprPedantic<'a> {
    lines: &'a [&'a str],
    file: &'a str,
    out: &'a mut Vec<PedanticFinding>,
}

impl prpl_syntax::AstVisitor for ExprPedantic<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        check_expr_pedantic(expr, self.lines, self.file, self.out);
        prpl_syntax::walk_expr(self, expr);
    }
}

fn is_bool_return_block(block: &prpl_syntax::ast::Block, expected: bool) -> bool {
    matches!(
        block.stmts.as_slice(),
        [Stmt::Return {
            value: Some(Expr::Bool { value, .. }),
            ..
        }] if *value == expected
    )
}

fn check_expr_pedantic(expr: &Expr, lines: &[&str], file: &str, out: &mut Vec<PedanticFinding>) {
    use prpl_syntax::ast::BinOp;
    let Expr::Binary {
        op,
        left,
        right,
        line,
    } = expr
    else {
        return;
    };
    // P001: redundant boolean comparison (`x == true` / `x == false`)
    if matches!(op, BinOp::Eq | BinOp::Ne)
        && let (Expr::Ident { name, .. }, Expr::Bool { value, .. }) =
            (left.as_ref(), right.as_ref())
    {
        let op_str = if *op == BinOp::Eq { "==" } else { "!=" };
        let old = format!("{name} {op_str} {value}");
        let negate = (*op == BinOp::Eq) != *value;
        let replacement = if negate {
            format!("!{name}")
        } else {
            name.clone()
        };
        let fix = lines
            .get(line.saturating_sub(1))
            .filter(|l| l.contains(&old))
            .map(|_| LintFix {
                line: *line,
                old_text: old.clone(),
                new_text: replacement.clone(),
                message: format!("Replace `{old}` with `{replacement}`."),
            });
        out.push(PedanticFinding {
            code: "P001".to_owned(),
            category: "style".to_owned(),
            file: file.to_owned(),
            line: *line,
            message: format!("Redundant boolean comparison `{old}`; use `{replacement}`."),
            fix,
        });
    }
    // P002: self-comparison (`x == x`, `x != x`, `x < x`, `x > x`)
    if matches!(op, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt)
        && let (Expr::Ident { name: a, .. }, Expr::Ident { name: b, .. }) =
            (left.as_ref(), right.as_ref())
        && a == b
    {
        out.push(PedanticFinding {
            code: "P002".to_owned(),
            category: "correctness".to_owned(),
            file: file.to_owned(),
            line: *line,
            message: format!("Self-comparison on `{a}` is always constant."),
            fix: None,
        });
    }
    // P003: identity arithmetic (`x + 0`, `x * 1`)
    if let (Expr::Ident { name, .. }, Expr::Int { value, .. }) = (left.as_ref(), right.as_ref())
        && ((*op == BinOp::Add && *value == 0) || (*op == BinOp::Mul && *value == 1))
    {
        let op_str = if *op == BinOp::Add { "+" } else { "*" };
        let old = format!("{name} {op_str} {value}");
        let fix = lines
            .get(line.saturating_sub(1))
            .filter(|l| l.contains(&old))
            .map(|_| LintFix {
                line: *line,
                old_text: old.clone(),
                new_text: name.clone(),
                message: format!("Simplify `{old}` to `{name}`."),
            });
        out.push(PedanticFinding {
            code: "P003".to_owned(),
            category: "performance".to_owned(),
            file: file.to_owned(),
            line: *line,
            message: format!("Identity arithmetic `{old}` can be simplified to `{name}`."),
            fix,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_syntax::parse;

    #[test]
    fn exported_markers_and_transitive_effects() {
        let body = "export fn tested(): int { return middle() }\nfn middle(): int { return leaf() }\nfn leaf(): int { print(1)\n return 1 }";
        for marker in ["@verify()", "@verify(true, true, true)", "@pure"] {
            let parsed = parse(&format!("{marker}\n{body}"), "test.prpl");
            assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
            let errors = check_markers_and_lint(&parsed.program, "test.prpl");
            assert_eq!(errors.len(), 1, "{marker}: {errors:?}");
            assert_eq!(errors[0].code, "E014");
        }
        let good = format!(
            "@pure\n@verify(result == 1)\n{}",
            body.replace("print(1)", "")
        );
        let parsed = parse(&good, "test.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        assert!(check_markers_and_lint(&parsed.program, "test.prpl").is_empty());
    }

    #[test]
    fn pure_marker_rejects_io_and_recovers() {
        let bad = "@pure\nfn f(x: int): int {\n    print(x)\n    return x\n}\n";
        let out = parse(bad, "pure.prpl");
        let diags = check_markers_and_lint(&out.program, "pure.prpl");
        assert!(diags.iter().any(|d| d.code == "E014"));

        let good = "@pure\nfn f(x: int): int {\n    return x + 1\n}\n";
        let out_ok = parse(good, "pure.prpl");
        assert!(check_markers_and_lint(&out_ok.program, "pure.prpl").is_empty());
    }

    #[test]
    fn align_and_hot_cold_markers_validate_cleanly() {
        let bad_align = "@align(3)\nfn f(): int { return 1 }\n";
        let diags = check_markers_and_lint(&parse(bad_align, "a.prpl").program, "a.prpl");
        assert!(diags.iter().any(|d| d.code == "E014"));

        let bad_hc = "@hot\n@cold\nfn f(): int { return 1 }\n";
        let diags = check_markers_and_lint(&parse(bad_hc, "a.prpl").program, "a.prpl");
        assert!(diags.iter().any(|d| d.code == "E014"));

        let good = "@hot\n@pure\n@align(64)\n@noalias\nfn f(x: int): int { return x }\n";
        assert!(check_markers_and_lint(&parse(good, "a.prpl").program, "a.prpl").is_empty());
    }

    #[test]
    fn warns_on_unambiguous_crossed_argument_names() {
        let src = concat!(
            "fn rect(width: int, height: int): int { return width * height }\n",
            "let width = 10\n",
            "let height = 20\n",
            "let area = rect(height, width)\n",
        );
        let diags = check_markers_and_lint(&parse(src, "swap.prpl").program, "swap.prpl");
        assert!(diags.iter().any(|d| d.code == "W003"));
    }
}
