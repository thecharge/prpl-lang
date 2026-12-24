//! Inventory each parsed word default without running code from the release.
use prpl_check::soundness::words::inventory;
use prpl_syntax::ast::{Expr, OrAction};
use prpl_syntax::{AstVisitor, parse};
use std::collections::BTreeMap;

#[derive(Default)]
struct Defaults(BTreeMap<usize, (usize, usize, bool, String)>);

fn origin(expr: &Expr) -> String {
    match expr {
        Expr::Ident { name, .. } => name.clone(),
        Expr::Field { value, field, .. } => format!("{}.{field}", origin(value)),
        Expr::Call { callee, .. } => format!("{}()", origin(callee)),
        Expr::As { .. } => "cast".into(),
        Expr::Or { .. } => "fallback".into(),
        Expr::Pipe { right, .. } => origin(right),
        _ => "expression".into(),
    }
}

impl AstVisitor for Defaults {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Or {
            boundary: Some(word),
            action: OrAction::Default(right),
            line,
            left,
            ..
        } = expr
        {
            self.0.insert(
                word.span.start,
                (
                    word.span.end,
                    *line,
                    matches!(right.as_ref(), Expr::Bool { .. }),
                    origin(left),
                ),
            );
        }
        prpl_syntax::walk_expr(self, expr);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let files: BTreeMap<String, String> = serde_json::from_reader(std::io::stdin().lock())?;
    for (path, text) in files {
        let parsed = parse(&text, &path);
        if !parsed.diags.is_empty() {
            eprintln!("{path}: {} parse diagnostics", parsed.diags.len());
        }
        let mut defaults = Defaults::default();
        prpl_syntax::walk_program(&mut defaults, &parsed.program);
        if defaults.0.is_empty() {
            continue;
        }
        let domains: BTreeMap<_, _> = inventory(&parsed.program, &path)
            .into_iter()
            .map(|w| (w.span.start, w.domain))
            .collect();
        for (start, (end, line, boolean, source)) in defaults.0 {
            let domain = domains.get(&start).unwrap_or(&"unresolved");
            assert_eq!(&text[start..end], "or", "{path} line {line}");
            println!("{path}\t{line}\t{start}\t{end}\t{domain}\t{source}\t{boolean}");
        }
    }
    Ok(())
}
