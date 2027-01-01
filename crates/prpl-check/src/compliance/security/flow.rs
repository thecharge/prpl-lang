//! Propagate source masks along normal control flow, loop back edges and exits.
use super::{
    Masks, SecCtx, TAINT_ALL, assign_taint, bind_pattern_taint, eval_expr_security,
    merge_taint_maps,
};
use prpl_syntax::ast::{AssignOp, Block, ElseBranch, Expr, ForKind, Pattern, Stmt};

// None marks an unreachable path. Some(empty) means we did reach this point,
// with every variable clean. Keep stop and skip apart until the owning loop.
#[derive(Default)]
pub(super) struct Exits {
    pub(super) returned: u8,
    pub(super) yielded: u8,
    skips: Option<Masks>,
    stops: Option<Masks>,
}

fn join(paths: &mut Option<Masks>, values: &Masks) {
    merge_taint_maps(paths.get_or_insert_with(Masks::new), values);
}

fn restore(values: &mut Masks, hidden: &Masks) {
    for (name, mask) in hidden {
        if *mask == 0 {
            values.remove(name);
        } else {
            values.insert(name.clone(), *mask);
        }
    }
}

fn remember(pat: &Pattern, hidden: &mut Masks, current: &Masks) {
    let mut names = Masks::new();
    bind_pattern_taint(pat, TAINT_ALL, &mut names);
    for name in names.into_keys() {
        let mask = current.get(&name).copied().unwrap_or_default();
        hidden.entry(name).or_insert(mask);
    }
}

impl Exits {
    fn absorb(&mut self, step: Self, hidden: &Masks) {
        self.returned |= step.returned;
        self.yielded |= step.yielded;
        for (mut path, destination) in
            [(step.stops, &mut self.stops), (step.skips, &mut self.skips)]
        {
            if let Some(values) = &mut path {
                restore(values, hidden);
                join(destination, values);
            }
        }
    }
}

pub(super) fn block(
    body: &Block,
    values: &mut Masks,
    sec: &mut SecCtx<'_>,
    exits: &mut Exits,
) -> bool {
    let mut hidden = Masks::new();
    for stmt in &body.stmts {
        if let Stmt::Let { pat, .. } = stmt {
            remember(pat, &mut hidden, values);
        }
        let mut step = Exits::default();
        let falls_through = statement(stmt, values, sec, &mut step);
        exits.absorb(step, &hidden);
        if !falls_through {
            return false;
        }
    }
    restore(values, &hidden);
    true
}

pub(super) fn statement(
    stmt: &Stmt,
    values: &mut Masks,
    sec: &mut SecCtx<'_>,
    exits: &mut Exits,
) -> bool {
    match stmt {
        Stmt::Let { pat, value, .. } => {
            let mask = eval_expr_security(value, values, sec);
            bind_pattern_taint(pat, mask, values);
        }
        Stmt::Assign {
            target, value, op, ..
        } => {
            let previous = eval_expr_security(target, values, sec);
            let mut mask = eval_expr_security(value, values, sec);
            if *op != AssignOp::Set {
                mask |= previous;
            }
            assign_taint(values, target, mask);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            eval_expr_security(cond, values, sec);
            return branch(then_block, else_branch.as_ref(), values, sec, exits);
        }
        Stmt::Expr {
            expr: Expr::For { kind, body, .. },
            ..
        } => {
            let result = iteration(kind, body, values, sec);
            exits.returned |= result.returned;
            exits.yielded |= result.yielded;
        }
        Stmt::Yield { value, .. } => exits.yielded |= eval_expr_security(value, values, sec),
        Stmt::Expr { expr, .. } | Stmt::Defer { expr, .. } => {
            eval_expr_security(expr, values, sec);
        }
        _ => return transfer(stmt, values, sec, exits),
    }
    true
}

fn transfer(stmt: &Stmt, values: &mut Masks, sec: &mut SecCtx<'_>, exits: &mut Exits) -> bool {
    match stmt {
        Stmt::Stop { .. } => join(&mut exits.stops, values),
        Stmt::Skip { .. } => join(&mut exits.skips, values),
        Stmt::Return {
            value: Some(expr), ..
        } => exits.returned |= eval_expr_security(expr, values, sec),
        Stmt::Exit {
            message: Some(expr),
            ..
        } => {
            eval_expr_security(expr, values, sec);
        }
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::If { .. }
        | Stmt::Return { value: None, .. }
        | Stmt::Yield { .. }
        | Stmt::Defer { .. }
        | Stmt::Exit { message: None, .. }
        | Stmt::Expr { .. } => {}
    }
    false
}

fn branch(
    yes: &Block,
    no: Option<&ElseBranch>,
    values: &mut Masks,
    sec: &mut SecCtx<'_>,
    exits: &mut Exits,
) -> bool {
    let mut then_values = values.clone();
    let then_continues = block(yes, &mut then_values, sec, exits);
    let else_continues = match no {
        None => true,
        Some(ElseBranch::Block(body)) => block(body, values, sec, exits),
        Some(ElseBranch::ElseIf(stmt)) => statement(stmt, values, sec, exits),
    };
    if then_continues {
        if else_continues {
            merge_taint_maps(values, &then_values);
        } else {
            *values = then_values;
        }
    }
    then_continues || else_continues
}

// Only the distinctions zero, one and several matter to the back edge.
// A dynamic trip count must also preserve the incoming state.
fn trips(kind: &ForKind) -> Option<usize> {
    match kind {
        ForKind::While(cond) if matches!(cond.as_ref(), Expr::Bool { value: false, .. }) => Some(0),
        ForKind::Each { iter, .. } => match iter.as_ref() {
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                let (Expr::Int { value: lo, .. }, Expr::Int { value: hi, .. }) =
                    (start.as_ref(), end.as_ref())
                else {
                    return None;
                };
                usize::try_from(
                    (i128::from(*hi) - i128::from(*lo) + i128::from(*inclusive)).clamp(0, 2),
                )
                .ok()
            }
            Expr::List { items, .. } if items.iter().all(|(spread, _)| !spread) => {
                Some(items.len())
            }
            _ => None,
        },
        _ => None,
    }
}

fn pass(
    kind: &ForKind,
    body: &Block,
    element: u8,
    header: &Masks,
    sec: &mut SecCtx<'_>,
) -> (Option<Masks>, Exits) {
    let mut local = header.clone();
    let mut hidden = Masks::new();
    match kind {
        ForKind::Each { pat, .. } => {
            remember(pat, &mut hidden, header);
            bind_pattern_taint(pat, element, &mut local);
        }
        ForKind::While(cond) => {
            eval_expr_security(cond, &mut local, sec);
        }
        ForKind::Forever => {}
    }
    let mut exits = Exits::default();
    let normal = block(body, &mut local, sec, &mut exits);
    let mut back = exits.skips.take();
    if normal {
        join(&mut back, &local);
    }
    for values in back.iter_mut().chain(&mut exits.stops) {
        restore(values, &hidden);
    }
    (back, exits)
}

pub(super) fn iteration(
    kind: &ForKind,
    body: &Block,
    values: &mut Masks,
    sec: &mut SecCtx<'_>,
) -> Exits {
    let element = match kind {
        ForKind::Each { iter, .. } => eval_expr_security(iter, values, sec),
        _ => 0,
    };
    let count = trips(kind);
    if count == Some(0) {
        return Exits::default();
    }
    let mut header = values.clone();
    let start = sec.diags.len();
    loop {
        // Each pass can only add bits to the header. Only retain diagnostics
        // from the stable pass, including calls before the first assignment.
        sec.diags.truncate(start);
        let (back, exits) = pass(kind, body, element, &header, sec);
        if count != Some(1)
            && let Some(next) = &back
        {
            let old = header.clone();
            merge_taint_maps(&mut header, next);
            if header != old {
                continue;
            }
        }
        if count.is_some() {
            values.clear();
        }
        for path in back.iter().chain(&exits.stops) {
            merge_taint_maps(values, path);
        }
        return exits;
    }
}
