//! Detailed circular import diagnostics with participating edges and ranked repairs (`C7`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Item, Program};
use prpl_syntax::visitor::{AstVisitor, walk_expr, walk_item, walk_program};
use std::path::{Path, PathBuf};

/// One import edge traversed during package graph inspection.
#[derive(Debug, Clone)]
pub(crate) struct ImportEdge {
    pub file: String,
    pub line: usize,
    pub alias: String,
    pub used: bool,
}

/// Format an `E013` diagnostic listing the cycle chain, participating edges, and ranked repairs.
pub(crate) fn build_cycle_diagnostic(
    visiting: &[PathBuf],
    edges: &[ImportEdge],
    target: &Path,
    closing_edge: &ImportEdge,
) -> Diagnostic {
    let start = visiting.iter().position(|d| d == target).unwrap_or(0);
    let mut cycle_nodes: Vec<String> = visiting[start..].iter().map(|d| dir_label(d)).collect();
    cycle_nodes.push(dir_label(target));
    let chain = cycle_nodes.join(" -> ");

    let mut cycle_edges: Vec<&ImportEdge> = edges.iter().skip(start).collect();
    cycle_edges.push(closing_edge);

    let edge_desc: Vec<String> = cycle_edges
        .iter()
        .map(|e| format!("{}:{} (use {})", e.file, e.line, e.alias))
        .collect();

    let mut repairs = Vec::new();
    for edge in &cycle_edges {
        if !edge.used {
            repairs.push(format!(
                "1. Remove unused import '{}' at {}:{}.",
                edge.alias, edge.file, edge.line
            ));
        }
    }
    let next_rank = repairs.len() + 1;
    repairs.push(format!(
        "{next_rank}. Move shared types or small independent declarations into a lower package."
    ));
    repairs.push(format!(
        "{}. Pass a computed value or callback function instead of importing back.",
        next_rank + 1
    ));
    repairs.push(format!(
        "{}. Merge tightly coupled packages only if neither split is possible.",
        next_rank + 2
    ));

    prpl_diag::imports::circular_import_detailed(
        closing_edge.file.clone(),
        closing_edge.line,
        &chain,
        &edge_desc.join("; "),
        &repairs.join(" "),
    )
}

fn dir_label(dir: &Path) -> String {
    dir.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("package")
        .to_owned()
}

/// Check whether an imported module alias is referenced anywhere in `program` AST
/// (excluding comments and string literals by construction).
pub(crate) fn program_uses_alias(program: &Program, alias: &str) -> bool {
    struct Finder<'a> {
        alias: &'a str,
        prefix: String,
        found: bool,
    }
    impl AstVisitor for Finder<'_> {
        fn visit_item(&mut self, item: &Item) {
            if self.found {
                return;
            }
            if let Item::TypeDecl(td) = item
                && format!("{td:?}").contains(&self.prefix)
            {
                self.found = true;
                return;
            }
            walk_item(self, item);
        }

        fn visit_expr(&mut self, expr: &Expr) {
            if self.found {
                return;
            }
            if let Expr::Ident { name, .. } = expr
                && name == self.alias
            {
                self.found = true;
                return;
            }
            walk_expr(self, expr);
        }
    }
    let mut finder = Finder {
        alias,
        prefix: format!("{alias}."),
        found: false,
    };
    walk_program(&mut finder, program);
    finder.found
}
