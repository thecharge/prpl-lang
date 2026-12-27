//! Keep early returns and defers inside a single attempt. The caller owns the retry budget.
use super::{DecoratorBudget, extract_int_arg, retry_for};
use prpl_syntax::ast::{
    Block, Decorator, Expr, FnDecl, IsTarget, Item, OrAction, Pattern, Program, Stmt, TypeExpr,
};
use std::borrow::Cow;
use std::collections::BTreeSet;

pub(super) fn function_names(program: &Program) -> BTreeSet<String> {
    program
        .items
        .iter()
        .filter_map(|item| declaration(item).map(|(function, _)| function.name.clone()))
        .collect()
}

fn private_name(wrapper: &FnDecl, names: &mut BTreeSet<String>) -> String {
    let mut name = format!("__prpl_retry_{}_{}", wrapper.name, wrapper.line);
    while !names.insert(name.clone()) {
        name.push('_');
    }
    name
}

fn identifier(name: String, line: usize) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name,
        line,
    }
}

pub(super) fn split_attempt(
    wrapper: &mut FnDecl,
    attempts: i64,
    line: usize,
    names: &mut BTreeSet<String>,
) -> FnDecl {
    let mut attempt = wrapper.clone();
    attempt.decorators.clear();
    attempt.doc.clear();
    attempt.name = private_name(wrapper, names);
    let mut args = Vec::new();
    for (index, param) in wrapper.params.iter_mut().enumerate() {
        let name = match &param.pat {
            Pattern::Ident(name) => name.clone(),
            _ => format!("__prpl_argument_{index}"),
        };
        param.pat = Pattern::Ident(name.clone());
        let mut arg = identifier(name, line);
        if let Expr::Ident { mut_arg, .. } = &mut arg {
            *mut_arg = param.is_mut;
        }
        args.push((param.is_rest, arg));
    }
    let call = Expr::Call {
        callee: Box::new(identifier(attempt.name.clone(), line)),
        args,
        line,
    };
    let block = retry_body(&attempt, &call, line);
    // The final error belongs to the caller. A successful result exits immediately.
    wrapper.body.stmts = vec![
        retry_for(block, attempts - 1, line),
        Stmt::Return {
            value: Some(call),
            line,
        },
    ];
    attempt
}

fn retry_body(function: &FnDecl, call: &Expr, line: usize) -> Block {
    let end_line = function.end_line;
    let mut stmts = Vec::new();
    let value = if let Some(TypeExpr::Named { path, .. }) =
        function.ret.as_ref().and_then(|ret| ret.err_ty.as_ref())
    {
        // A successful optional result may itself be null. Test only the declared error.
        let name = "__prpl_retry_result".to_owned();
        stmts.push(Stmt::Let {
            decorators: vec![],
            is_mut: false,
            pat: Pattern::Ident(name.clone()),
            ty: None,
            value: call.clone(),
            line,
        });
        let result = identifier(name, line);
        stmts.push(Stmt::If {
            cond: Expr::Is {
                expr: Box::new(result.clone()),
                target: IsTarget::Named {
                    path: path.clone(),
                    bindings: vec![],
                },
                line,
            },
            then_block: Block {
                stmts: vec![Stmt::Skip { line }],
                line,
                end_line,
            },
            else_branch: None,
            line,
        });
        result
    } else {
        Expr::Or {
            boundary: None,
            left: Box::new(call.clone()),
            action: OrAction::Skip,
            line,
        }
    };
    stmts.push(Stmt::Return {
        value: Some(value),
        line,
    });
    Block {
        stmts,
        line,
        end_line,
    }
}

fn retry_count(function: &FnDecl, outer: &[Decorator]) -> Option<(i64, usize)> {
    let fallible = function.ret.as_ref().is_some_and(|r| r.err_ty.is_some());
    if !fallible {
        return None;
    }
    let decorators = outer.iter().chain(&function.decorators);
    if !decorators.clone().any(|d| d.name == "idempotent") {
        return None;
    }
    let retry = decorators.clone().find(|d| d.name == "retry")?;
    let count = extract_int_arg(&retry.args).unwrap_or(3);
    (count > 0 && usize::try_from(count).ok()? <= DecoratorBudget::default().max_nodes)
        .then_some((count, retry.line))
}

fn declaration(item: &Item) -> Option<(&FnDecl, &[Decorator])> {
    match item {
        Item::FnDecl(function) => Some((function, &[])),
        Item::Export {
            item, decorators, ..
        } => match item.as_ref() {
            Item::FnDecl(function) => Some((function, decorators)),
            _ => None,
        },
        _ => None,
    }
}

/// Apply the same lowering to checked programs entering a backend without full expansion.
pub fn lower_retries(program: &Program) -> Cow<'_, Program> {
    if prpl_syntax::aliases::custom_decorators(program).contains("retry") {
        return Cow::Borrowed(program);
    }
    let mut result = Cow::Borrowed(program);
    let mut names = None;
    for (index, item) in program.items.iter().enumerate() {
        let Some((function, outer)) = declaration(item) else {
            continue;
        };
        let Some((limit, line)) = retry_count(function, outer) else {
            continue;
        };
        let items = &mut result.to_mut().items;
        let mut wrapper = function.clone();
        wrapper.decorators.retain(|d| d.name != "retry");
        let attempt = split_attempt(
            &mut wrapper,
            limit,
            line,
            names.get_or_insert_with(|| function_names(program)),
        );
        let replacement = Item::FnDecl(wrapper);
        match &mut items[index] {
            Item::Export {
                item, decorators, ..
            } => {
                decorators.retain(|d| d.name != "retry");
                **item = replacement;
            }
            slot => *slot = replacement,
        }
        items.push(Item::FnDecl(attempt));
    }
    result
}
