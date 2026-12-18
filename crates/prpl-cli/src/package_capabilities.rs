//! Apply catalog permissions to free calls in each package before linking.
use prpl_config::manifest::Capabilities;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Item, Program};
use prpl_syntax::{AstVisitor, walk_expr, walk_program};
use std::collections::BTreeSet;

struct Calls<'a> {
    shadowed: BTreeSet<&'a str>,
    grants: Option<&'a Capabilities>,
    file: &'a str,
    errors: Vec<Diagnostic>,
}

impl AstVisitor for Calls<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Call { callee, line, .. } = expr
            && let Expr::Ident { name, .. } = callee.as_ref()
            && !self.shadowed.contains(name.as_str())
            && let Some(spec) = prpl_stdlib::lookup_builtin(name)
        {
            if let Some(grants) = self.grants {
                if let Some(cap) = spec.capability
                    && !permits(grants, cap)
                {
                    self.errors.push(prpl_diag::imports::builtin_capability(
                        self.file, *line, cap, name,
                    ));
                }
            } else if spec.capability.is_some() || matches!(name.as_str(), "close" | "read_line") {
                self.errors.push(prpl_diag::imports::freestanding_builtin(
                    self.file, *line, name,
                ));
            }
        }
        walk_expr(self, expr);
    }
}

fn permits(grants: &Capabilities, requirement: &str) -> bool {
    match requirement {
        "fs:read" => matches!(grants.fs.as_str(), "read" | "write"),
        "fs:write" => grants.fs == "write",
        "env" => grants.env,
        _ => false,
    }
}

fn function_name(item: &Item) -> Option<&str> {
    match item {
        Item::FnDecl(decl) => Some(&decl.name),
        Item::Export { item, .. } => function_name(item),
        _ => None,
    }
}

pub(super) fn check(
    program: &Program,
    grants: Option<&Capabilities>,
    file: &str,
) -> Vec<Diagnostic> {
    let mut calls = Calls {
        shadowed: program.items.iter().filter_map(function_name).collect(),
        file,
        grants,
        errors: Vec::new(),
    };
    walk_program(&mut calls, program);
    calls.errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn freestanding_errors(source: &str) -> Vec<String> {
        let file = "freestanding.prpl";
        let parsed = prpl_syntax::parse(source, file);
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        check(&parsed.program, None, file)
            .into_iter()
            .map(|error| error.code)
            .collect()
    }

    #[test]
    fn freestanding_rejects_host_calls_but_allows_local_functions() {
        for call in [r#"env("HOME")"#, "read_line()"] {
            assert_eq!(freestanding_errors(call), ["E015"]);
        }
        for prefix in ["", "export "] {
            let source =
                format!("{prefix}fn read_line(): text {{ return \"local\" }}\nread_line()");
            assert!(freestanding_errors(&source).is_empty());
            assert_eq!(
                freestanding_errors(&format!("{source}\nenv(\"HOME\")")),
                ["E015"]
            );
        }
    }
}
