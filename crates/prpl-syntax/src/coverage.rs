//! Executable statement identities for S-TST-5 and S-TST-14. Statement
//! ordinals are local to the original source, before any engine lowers it.
//! Distinct statements on a single line retain distinct ordinals.

use crate::ast::{Block, ElseBranch, Expr, Item, Program, Stmt, StrPart};
use crate::origins::Sources;
use crate::visitor::rewrite::{AstVisitorMut, walk_stmt};
use std::collections::BTreeMap;
use std::path::Path;

/// This name is outside the PRPL identifier grammar.
pub const HIT: &str = "$statement_hit";

/// Decode only markers emitted by this pass.
pub fn decode_marker(stmt: &Stmt) -> Option<(&str, usize)> {
    let Stmt::Expr {
        expr: Expr::Call { callee, args, .. },
        ..
    } = stmt
    else {
        return None;
    };
    if !matches!(callee.as_ref(),Expr::Ident{name,..} if name == HIT) {
        return None;
    }
    let [
        (false, Expr::Str { parts, .. }),
        (false, Expr::Int { value, .. }),
    ] = args.as_slice()
    else {
        return None;
    };
    let [StrPart::Literal(file)] = parts.as_slice() else {
        return None;
    };
    Some((file, usize::try_from(*value).ok()?))
}

/// Indexed by source basename, with one source line for each ordinal.
pub type Inventory = BTreeMap<String, Vec<usize>>;

/// Record all executable statements in a local source, including the entry
/// function. Ignore test cases themselves and declarations outside the package.
pub fn instrument(program: &mut Program, sources: Sources<'_>) -> Inventory {
    let mut files = Inventory::new();
    let dir = parent(sources.entry);
    let paths: Vec<_> = sources.items(program).map(|(_, owner)| owner).collect();
    for (item, path) in program.items.iter_mut().zip(paths) {
        let Item::FnDecl(function) = (match item {
            Item::Export { item, .. } => item.as_mut(),
            other => other,
        }) else {
            continue;
        };
        let Some(file) = Path::new(path).file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        if file.ends_with("_test.prpl") || (path != sources.entry && parent(path) != dir) {
            continue;
        }
        let lines = files.entry(file.to_owned()).or_default();
        Mark { file, lines }.visit_block(&mut function.body);
    }
    files
}

fn parent(path: &str) -> std::path::PathBuf {
    let dir = Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())
}

struct Mark<'a> {
    file: &'a str,
    lines: &'a mut Vec<usize>,
}

impl AstVisitorMut for Mark<'_> {
    fn visit_block(&mut self, block: &mut Block) {
        let original = std::mem::take(&mut block.stmts);
        for mut stmt in original {
            let line = stmt_line(&stmt);
            let position = self.lines.len();
            self.lines.push(line);
            block.stmts.push(marker(self.file, position, line));
            // The false branch has to run its own probe before an else-if.
            if let Stmt::If {
                else_branch: Some(branch),
                ..
            } = &mut stmt
                && let ElseBranch::ElseIf(nested) = branch
            {
                let first = stmt_line(nested);
                *branch = ElseBranch::Block(Block {
                    stmts: vec![*nested.clone()],
                    line: first,
                    end_line: block.end_line,
                });
            }
            walk_stmt(self, &mut stmt);
            block.stmts.push(stmt);
        }
    }
}

fn marker(file: &str, position: usize, line: usize) -> Stmt {
    let name = Expr::Str {
        parts: vec![StrPart::Literal(file.to_owned())],
        multiline: false,
        line,
    };
    let slot = Expr::Int {
        unsigned_pattern: false,
        value: i64::try_from(position).expect("statement count fits in i64"),
        unit: None,
        line,
    };
    let callee = Box::new(Expr::Ident {
        mut_arg: false,
        name: HIT.to_owned(),
        line,
        span: None,
    });
    Stmt::Expr {
        expr: Expr::Call {
            callee,
            args: vec![(false, name), (false, slot)],
            line,
        },
        line,
    }
}

/// First source line of an executable statement.
pub const fn stmt_line(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Let { line, .. }
        | Stmt::Assign { line, .. }
        | Stmt::If { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::Yield { line, .. }
        | Stmt::Skip { line }
        | Stmt::Stop { line }
        | Stmt::Defer { line, .. }
        | Stmt::Exit { line, .. }
        | Stmt::Expr { line, .. } => *line,
    }
}
