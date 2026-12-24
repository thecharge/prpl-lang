//! Build Allow only on a dispatch miss. Use the same typed path matcher for each method.
use super::{ROUTER_VAR, RouteEntry, call_expr, field_access, ident, str_lit};
use prpl_syntax::ast::{AssignOp, BinOp, Block, Expr, Pattern, RecordFieldInit, Stmt};
use std::collections::BTreeSet;

const ALLOW: &str = "__prpl_allow";

fn branch(cond: Expr, stmts: Vec<Stmt>, line: usize) -> Stmt {
    Stmt::If {
        cond,
        then_block: Block {
            stmts,
            line,
            end_line: line,
        },
        else_branch: None,
        line,
    }
}

fn has_allowed(line: usize) -> Expr {
    Expr::Binary {
        op: BinOp::Ne,
        left: Box::new(ident(ALLOW, line)),
        right: Box::new(str_lit("", line)),
        line,
    }
}

fn append(text: &str, line: usize) -> Stmt {
    Stmt::Assign {
        target: ident(ALLOW, line),
        op: AssignOp::Add,
        value: str_lit(text, line),
        line,
    }
}

fn matches_path(method: &str, line: usize) -> Expr {
    let lookup = call_expr(
        field_access(ident("http", line), "route", line),
        vec![
            ident(ROUTER_VAR, line),
            str_lit(method, line),
            field_access(ident("req", line), "path", line),
        ],
        line,
    );
    Expr::Binary {
        op: BinOp::Ge,
        left: Box::new(lookup),
        right: Box::new(Expr::Int {
            unsigned_pattern: false,
            value: 0,
            unit: None,
            line,
        }),
        line,
    }
}

fn mismatch(line: usize) -> Stmt {
    let field = |key: &str, value| RecordFieldInit::Field {
        name: key.into(),
        value,
    };
    let headers = Expr::Record {
        fields: vec![field("allow", ident(ALLOW, line))],
        line,
    };
    let status = Expr::Int {
        unsigned_pattern: false,
        value: 405,
        unit: None,
        line,
    };
    let body = str_lit(prpl_diag::runtime::HTTP_METHOD_NOT_ALLOWED, line);
    let response = Expr::Record {
        fields: vec![
            field("status", status),
            field("content_type", str_lit("application/json", line)),
            field("body", body),
            field("headers", headers),
        ],
        line,
    };
    branch(
        has_allowed(line),
        vec![Stmt::Return {
            value: Some(response),
            line,
        }],
        line,
    )
}

pub(super) fn append_mismatch(stmts: &mut Vec<Stmt>, routes: &[RouteEntry], line: usize) {
    stmts.push(Stmt::Let {
        decorators: Vec::new(),
        is_mut: true,
        pat: Pattern::Ident(ALLOW.into()),
        ty: None,
        value: str_lit("", line),
        line,
    });
    let methods: BTreeSet<_> = routes.iter().map(|route| route.method.as_str()).collect();
    for method in methods {
        let separator = branch(has_allowed(line), vec![append(", ", line)], line);
        stmts.push(branch(
            matches_path(method, line),
            vec![separator, append(method, line)],
            line,
        ));
    }
    stmts.push(mismatch(line));
}
