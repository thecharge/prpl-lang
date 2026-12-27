//! Compile-time semantic linter and first-class compiler marker enforcement (`46.1`, `46.2`).
//!
//! Validates `@pure`, `@hot`, `@cold`, `@noalias`, `@align(N)`, `@const_eval`,
//! and `@verify(pre, post)` declarations, plus unambiguous crossed-argument warnings.

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Decorator, ElseBranch, Expr, FnDecl, Item, Pattern, Program, Stmt};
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
    match stmt {
        Stmt::Let { value, line, .. }
        | Stmt::Assign { value, line, .. }
        | Stmt::Expr { expr: value, line } => {
            check_expr_crossed(value, *line, file, fn_params, diags);
        }
        Stmt::Return {
            value: Some(e),
            line,
        } => check_expr_crossed(e, *line, file, fn_params, diags),
        Stmt::If {
            cond,
            then_block,
            else_branch,
            line,
        } => {
            check_expr_crossed(cond, *line, file, fn_params, diags);
            for s in &then_block.stmts {
                check_stmt_lints(s, file, fn_params, diags);
            }
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => {
                        for s in &b.stmts {
                            check_stmt_lints(s, file, fn_params, diags);
                        }
                    }
                    ElseBranch::ElseIf(s) => check_stmt_lints(s, file, fn_params, diags),
                }
            }
        }
        _ => {}
    }
}

fn check_expr_crossed(
    expr: &Expr,
    line: usize,
    file: &str,
    fn_params: &BTreeMap<String, Vec<String>>,
    diags: &mut Vec<Diagnostic>,
) {
    if let Expr::Call { callee, args, .. } = expr
        && let Expr::Ident { name, .. } = callee.as_ref()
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
