//! Guard typed bindings and align arithmetic along trailing dimensions.
use super::{Control, Vm, ops};
use crate::value::{Value, VmFault};
use prpl_syntax::ast::{ArrayDim, BinOp, Expr, TypeExpr};
use std::collections::BTreeMap;

fn mismatch(line: usize) -> Control {
    Control::Fault(VmFault::new(
        prpl_diag::code::F009,
        line,
        prpl_diag::native::SHAPE_MISMATCH,
    ))
}

pub(super) fn check(value: &Value, dims: &[ArrayDim], line: usize) -> Result<(), Control> {
    constrain(value, dims, line, &mut BTreeMap::new())
}

pub(super) fn constrain(
    value: &Value,
    dims: &[ArrayDim],
    line: usize,
    symbols: &mut BTreeMap<String, usize>,
) -> Result<(), Control> {
    matches_axes(value, dims, symbols)
        .then_some(())
        .ok_or_else(|| mismatch(line))
}

// Casts report a recoverable ValidationError. Bindings and calls fault with
// F009. Both paths use the same rectangularity and named-axis rules.
pub(crate) fn matches_array_shape(value: &Value, dims: &[ArrayDim]) -> bool {
    matches_axes(value, dims, &mut BTreeMap::new())
}

fn matches_axes(value: &Value, dims: &[ArrayDim], symbols: &mut BTreeMap<String, usize>) -> bool {
    let mut extents = vec![None; dims.len()];
    if !check_rows(value, &mut extents) {
        return false;
    }
    for (axis, extent) in dims.iter().zip(extents) {
        let Some(n) = extent else { continue };
        let expected = match axis {
            ArrayDim::Fixed(n) => *n,
            ArrayDim::Named(name) if name == "_" => continue,
            ArrayDim::Named(name) => *symbols.entry(name.clone()).or_insert(n),
        };
        if n != expected {
            return false;
        }
    }
    true
}

fn check_rows(value: &Value, dims: &mut [Option<usize>]) -> bool {
    let Some((extent, rest)) = dims.split_first_mut() else {
        return !matches!(
            value,
            Value::List(_) | Value::FloatList(_) | Value::InputList(_)
        );
    };
    let rows = match value {
        Value::List(rows) => rows.as_slice(),
        Value::InputList(rows) => rows.as_ref(),
        Value::FloatList(row) => {
            return rest.is_empty() && *extent.get_or_insert(row.len()) == row.len();
        }
        _ => return false,
    };
    *extent.get_or_insert(rows.len()) == rows.len() && rows.iter().all(|row| check_rows(row, rest))
}

impl Vm<'_> {
    pub(super) fn array_rank(&self, expr: &Expr) -> usize {
        match expr {
            Expr::Ident { name, .. } => self
                .lexical_scopes()
                .find(|scope| scope.contains_key(name))
                .and_then(|scope| scope.array_rank(name))
                .unwrap_or_default(),
            Expr::Binary {
                op, left, right, ..
            } if op.is_arithmetic() => self.array_rank(left).max(self.array_rank(right)),
            Expr::Call { callee, .. } => self.result_rank(callee).unwrap_or_default(),
            _ => 0,
        }
    }

    fn result_rank(&self, callee: &Expr) -> Option<usize> {
        let Expr::Ident { name, .. } = callee else {
            return None;
        };
        let overloads = self.functions.get(name)?;
        let mut ranks = overloads.iter().map(|f| match &f.ret {
            Some(ret) if !ret.is_yield => match &ret.ok_ty {
                TypeExpr::Array { dims, .. } => dims.len(),
                _ => 0,
            },
            _ => 0,
        });
        let rank = ranks.next()?;
        ranks.all(|r| r == rank).then_some(rank)
    }
}

fn depth(v: &Value) -> usize {
    match v {
        Value::FloatList(_) => 1,
        Value::List(rows) => 1 + rows.first().map_or(0, depth),
        Value::InputList(rows) => 1 + rows.first().map_or(0, depth),
        _ => 0,
    }
}

pub(super) fn broadcast(
    op: BinOp,
    a: &Value,
    b: &Value,
    ranks: (usize, usize),
    line: usize,
) -> Result<Value, Control> {
    let ranks = (ranks.0.max(depth(a)), ranks.1.max(depth(b)));
    expand(op, a, b, ranks, line)
}

fn expand(
    op: BinOp,
    a: &Value,
    b: &Value,
    ranks: (usize, usize),
    line: usize,
) -> Result<Value, Control> {
    if matches!(a, Value::InputList(_) | Value::FloatList(_)) {
        return expand(op, &a.clone().materialize(), b, ranks, line);
    }
    if matches!(b, Value::InputList(_) | Value::FloatList(_)) {
        return expand(op, a, &b.clone().materialize(), ranks, line);
    }
    let (da, db) = ranks;
    if da == 0 && db == 0 {
        return scalar(op, a, b, line);
    }
    let xs = axis(a, da >= db, line)?;
    let ys = axis(b, db >= da, line)?;
    let n = match (xs.len(), ys.len()) {
        (1, n) | (n, 1) => n,
        (x, y) if x == y => x,
        (x, y) => {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F009,
                line,
                prpl_diag::runtime::array_shape(x, y),
            )));
        }
    };
    let inner = (da - usize::from(da >= db), db - usize::from(db >= da));
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(expand(
            op,
            &xs[if xs.len() == 1 { 0 } else { i }],
            &ys[if ys.len() == 1 { 0 } else { i }],
            inner,
            line,
        )?);
    }
    Ok(Value::List(out))
}

fn axis(value: &Value, present: bool, line: usize) -> Result<&[Value], Control> {
    if !present {
        return Ok(std::slice::from_ref(value));
    }
    match value {
        Value::List(rows) => Ok(rows),
        _ => Err(mismatch(line)),
    }
}

fn scalar(op: BinOp, a: &Value, b: &Value, line: usize) -> Result<Value, Control> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) if op == BinOp::Div => {
            prpl_stdlib::builtins::checked_div_i64(*x, *y)
                .map(Value::Int)
                .map_err(|code| {
                    let message = if *y == 0 {
                        prpl_diag::native::DIVISION_BY_ZERO
                    } else {
                        prpl_diag::native::WHOLE_NUMBER_OVERFLOW
                    };
                    Control::Fault(VmFault::new(code, line, message))
                })
        }
        // A deeper row than the rank determined by its siblings is ragged.
        // Never re-enter broadcasting from a scalar operation.
        _ if has_axis(a) || has_axis(b) => Err(mismatch(line)),
        _ => ops::scalar_binary(op, a, b, line),
    }
}

pub(super) const fn has_axis(value: &Value) -> bool {
    matches!(
        value,
        Value::List(_) | Value::InputList(_) | Value::FloatList(_)
    )
}
