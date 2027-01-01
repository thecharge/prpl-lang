use crate::ast::{Block, ElseBranch, Expr, Stmt};

/// Statement loops and branches share the current yield destination. A loop
/// used as the value of a binding or another expression has its own collector.
pub fn block_has_yield(block: &Block) -> bool {
    block.stmts.iter().any(statement_yields)
}

fn statement_yields(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Yield { .. } => true,
        Stmt::Expr {
            expr: Expr::For { body, .. },
            ..
        } => block_has_yield(body),
        Stmt::If {
            then_block,
            else_branch,
            ..
        } => {
            block_has_yield(then_block)
                || match else_branch {
                    Some(ElseBranch::Block(b)) => block_has_yield(b),
                    Some(ElseBranch::ElseIf(next)) => statement_yields(next),
                    None => false,
                }
        }
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::Return { .. }
        | Stmt::Defer { .. }
        | Stmt::Exit { .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. }
        | Stmt::Expr { .. } => false,
    }
}
