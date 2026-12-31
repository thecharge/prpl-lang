//! Redundant validated-contract elimination for [`super::optimize_pure_hot_wrappers`].

use super::hoist::{collect_mutated, target_root};
use prpl_pir::{PirExpr, PirStmt};
use prpl_syntax::range_guard::{Field, Guard, Node};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn eliminate_redundant_contracts(
    stmts: &mut Vec<PirStmt>,
    validated: &mut BTreeMap<String, Guard>,
) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        if is_redundant_contract(&stmt, validated) {
            continue;
        }
        update_validated_stmt(&mut stmt, validated);
        out.push(stmt);
    }
    *stmts = out;
}

fn is_redundant_contract(stmt: &PirStmt, validated: &BTreeMap<String, Guard>) -> bool {
    let PirStmt::Expr(PirExpr::CheckContract {
        expr,
        guard,
        fallible: false,
        ..
    }) = stmt
    else {
        return false;
    };
    matches!(
        expr.as_ref(),
        PirExpr::Var(var, _) if validated.get(var).is_some_and(|g| guards_equivalent(g, guard))
    )
}

fn guards_equivalent(a: &Guard, b: &Guard) -> bool {
    let mut visited = BTreeSet::new();
    guard_nodes_eq(a.nodes(), a.root(), b.nodes(), b.root(), &mut visited)
}

fn resolve_alias(nodes: &[Node], mut idx: usize) -> Option<usize> {
    let mut seen = BTreeSet::new();
    while seen.insert(idx) {
        match nodes.get(idx)? {
            Node::Alias(next) => idx = *next,
            _ => return Some(idx),
        }
    }
    None
}

fn guard_nodes_eq(
    a_nodes: &[Node],
    a_idx: usize,
    b_nodes: &[Node],
    b_idx: usize,
    visited: &mut BTreeSet<(usize, usize)>,
) -> bool {
    let (Some(ai), Some(bi)) = (resolve_alias(a_nodes, a_idx), resolve_alias(b_nodes, b_idx))
    else {
        return false;
    };
    if !visited.insert((ai, bi)) {
        return true;
    }
    match (&a_nodes[ai], &b_nodes[bi]) {
        (Node::Any, Node::Any) => true,
        (Node::Kind(x), Node::Kind(y)) => x == y,
        (Node::Word(x), Node::Word(y)) => x == y,
        (Node::Optional(x), Node::Optional(y)) | (Node::Items(x), Node::Items(y)) => {
            guard_nodes_eq(a_nodes, *x, b_nodes, *y, visited)
        }
        (
            Node::Limits {
                base: ba,
                lo: la,
                hi: ha,
                ..
            },
            Node::Limits {
                base: bb,
                lo: lb,
                hi: hb,
                ..
            },
        ) => la == lb && ha == hb && guard_nodes_eq(a_nodes, *ba, b_nodes, *bb, visited),
        (Node::Fields(fa, ia), Node::Fields(fb, ib)) => {
            guard_fields_eq(a_nodes, b_nodes, fa, *ia, fb, *ib, visited)
        }
        (Node::Union(ua), Node::Union(ub)) => {
            ua.len() == ub.len()
                && ua
                    .iter()
                    .zip(ub)
                    .all(|(x, y)| guard_nodes_eq(a_nodes, *x, b_nodes, *y, visited))
        }
        _ => false,
    }
}

fn guard_fields_eq(
    a_nodes: &[Node],
    b_nodes: &[Node],
    fa: &[Field],
    ia: Option<usize>,
    fb: &[Field],
    ib: Option<usize>,
    visited: &mut BTreeSet<(usize, usize)>,
) -> bool {
    let fields_ok = fa.len() == fb.len()
        && fa.iter().zip(fb).all(|(x, y)| {
            x.name == y.name
                && x.may_omit == y.may_omit
                && guard_nodes_eq(a_nodes, x.node, b_nodes, y.node, visited)
        });
    let index_ok = match (ia, ib) {
        (None, None) => true,
        (Some(x), Some(y)) => guard_nodes_eq(a_nodes, x, b_nodes, y, visited),
        _ => false,
    };
    fields_ok && index_ok
}

fn update_validated_stmt(stmt: &mut PirStmt, validated: &mut BTreeMap<String, Guard>) {
    match stmt {
        PirStmt::Expr(PirExpr::CheckContract {
            expr,
            guard,
            fallible: false,
            ..
        }) => {
            if let PirExpr::Var(var, _) = expr.as_ref() {
                validated.insert(var.clone(), guard.clone());
            }
        }
        PirStmt::Let { name, value, .. } => {
            if let PirExpr::ForExpr(inner, _) = value {
                update_validated_loop_stmt(inner, validated);
            }
            if let Some(guard) = inferred_binding_guard(value, validated) {
                validated.insert(name.clone(), guard);
            } else {
                validated.remove(name);
            }
        }
        PirStmt::Return(Some(PirExpr::ForExpr(inner, _))) => {
            update_validated_loop_stmt(inner, validated);
        }
        PirStmt::Assign { name, .. } | PirStmt::LoadCsv { var_name: name, .. } => {
            validated.remove(name);
        }
        PirStmt::AssignTarget { target, .. } => {
            if let Some(root) = target_root(target) {
                validated.remove(root);
            }
        }
        PirStmt::LetPattern { names, .. } => {
            for name in names {
                validated.remove(name);
            }
        }
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => {
            let mut mutated = BTreeSet::new();
            collect_mutated(then_body, &mut mutated);
            collect_mutated(else_body, &mut mutated);
            let mut then_v = validated.clone();
            let mut else_v = validated.clone();
            eliminate_redundant_contracts(then_body, &mut then_v);
            eliminate_redundant_contracts(else_body, &mut else_v);
            for var in mutated {
                validated.remove(&var);
            }
        }
        _ => update_validated_loop_stmt(stmt, validated),
    }
}

fn update_validated_loop_stmt(stmt: &mut PirStmt, validated: &mut BTreeMap<String, Guard>) {
    match stmt {
        PirStmt::ForRange { var, body, .. }
        | PirStmt::CapFor { var, body, .. }
        | PirStmt::ForRecordList { var, body, .. } => {
            let mut inner_v = validated.clone();
            inner_v.remove(var);
            remove_mutated(body, &mut inner_v);
            eliminate_redundant_contracts(body, &mut inner_v);
            remove_mutated(body, validated);
        }
        PirStmt::ForEach {
            pat_names, body, ..
        } => {
            let mut inner_v = validated.clone();
            for p in pat_names {
                inner_v.remove(p);
            }
            remove_mutated(body, &mut inner_v);
            eliminate_redundant_contracts(body, &mut inner_v);
            remove_mutated(body, validated);
        }
        PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::MemLimit { body, .. } => {
            let mut inner_v = validated.clone();
            remove_mutated(body, &mut inner_v);
            eliminate_redundant_contracts(body, &mut inner_v);
            remove_mutated(body, validated);
        }
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::If { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => {}
    }
}

fn remove_mutated(body: &[PirStmt], validated: &mut BTreeMap<String, Guard>) {
    let mut mutated = BTreeSet::new();
    collect_mutated(body, &mut mutated);
    for var in mutated {
        validated.remove(&var);
    }
}

fn inferred_binding_guard(value: &PirExpr, validated: &BTreeMap<String, Guard>) -> Option<Guard> {
    match value {
        PirExpr::CheckContract {
            guard,
            fallible: false,
            ..
        } => Some(guard.clone()),
        PirExpr::Var(src, _) => validated.get(src).cloned(),
        PirExpr::Index { base, .. } => {
            let PirExpr::Var(arr, _) = base.as_ref() else {
                return None;
            };
            validated.get(arr).and_then(Guard::item)
        }
        _ => None,
    }
}
