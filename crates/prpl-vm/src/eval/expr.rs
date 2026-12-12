//! Expression evaluation for the Tier-0 PRPL VM.

use super::ops::{apply_binary, make_float_value};
use super::pattern::match_is_target;
use super::{Control, Vm};
use crate::methods::{eval_value_attr, resolve_signed_index};
use crate::value::{Value, VmFault, show_value, size_of_value};
use indexmap::IndexMap;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart, TypeExpr,
    UnaryOp,
};
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(crate) fn eval_expr(&mut self, expr: &Expr) -> Result<Value, Control> {
        match expr {
            Expr::Int { value, unit, .. } => {
                if let Some(u) = unit.as_deref()
                    && let Some(mult) = prpl_stdlib::parse_mem_unit_multiplier(u)
                    && let Ok(m_i64) = i64::try_from(mult)
                {
                    return Ok(Value::Int(value.saturating_mul(m_i64)));
                }
                Ok(Value::Int(*value))
            }
            Expr::Float { value, unit, .. } => Ok(make_float_value(*value, unit.as_deref())),
            Expr::Bool { value, .. } => Ok(Value::Bool(*value)),
            Expr::Null { .. } => Ok(Value::Null),
            Expr::Ident { name, .. } => {
                if let Some(v) = self.lookup(name) {
                    Ok(v)
                } else if let Some(fd) = self.functions.get(name).and_then(|fs| fs.first()) {
                    Ok(Value::Closure {
                        params: fd.params.iter().map(|p| p.pat.clone()).collect(),
                        body: LambdaBody::Block(fd.body.clone()),
                        env: BTreeMap::new(),
                    })
                } else {
                    Ok(Value::Null)
                }
            }
            Expr::Str { parts, line, .. } => self.eval_str(parts, *line),
            Expr::List { items, line } => self.eval_list(items, *line),
            Expr::Record { fields, line } => self.eval_record(fields, *line),
            Expr::Unary { op, expr, line } => self.eval_unary(*op, expr, *line),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.eval_binary(*op, left, right, *line),
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => self.eval_range(start, end, *inclusive),
            Expr::Field { value, field, .. } => self.eval_field(value, field),
            Expr::Index {
                value,
                indices,
                line,
            } => self.eval_index(value, indices, *line),
            Expr::As { expr, ty, .. } => {
                let v = self.eval_expr(expr)?;
                Ok(self.validate_as(v, ty, ""))
            }
            Expr::Or { left, action, .. } => self.eval_or(left, action),
            Expr::Is { expr, target, .. } => {
                let v = self.eval_expr(expr)?;
                let mut dummy = Vec::new();
                Ok(Value::Bool(match_is_target(&v, target, &mut dummy)))
            }
            Expr::Pipe { left, right, line } => self.eval_pipe(left, right, *line),
            Expr::Call { callee, args, line } => self.eval_call(callee, args, *line),
            Expr::Lambda { params, body, .. } => Ok(self.make_closure(params, body)),
            Expr::For { kind, body, line } => self.eval_for(kind, body, *line),
        }
    }

    fn eval_str(&mut self, parts: &[StrPart], line: usize) -> Result<Value, Control> {
        let mut out = String::new();
        for p in parts {
            match p {
                StrPart::Literal(s) => out.push_str(s),
                StrPart::Interp(e) => out.push_str(&show_value(&self.eval_expr(e)?)),
            }
        }
        let val = Value::Text(out);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn eval_list(&mut self, items: &[(bool, Expr)], line: usize) -> Result<Value, Control> {
        let mut out = Vec::new();
        for (spread, item) in items {
            let v = self.eval_expr(item)?;
            if *spread && let Value::List(sub) = v {
                out.extend(sub);
            } else {
                out.push(v);
            }
        }
        let val = Value::List(out);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn eval_record(&mut self, fields: &[RecordFieldInit], line: usize) -> Result<Value, Control> {
        let mut map = IndexMap::new();
        for f in fields {
            match f {
                RecordFieldInit::Field { name, value } => {
                    map.insert(name.clone(), self.eval_expr(value)?);
                }
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(sub) = self.eval_expr(e)? {
                        map.extend(sub);
                    }
                }
            }
        }
        let val = Value::Record(map);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn eval_unary(&mut self, op: UnaryOp, expr: &Expr, line: usize) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        match (op, v) {
            (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnaryOp::Neg, Value::Int(n)) => n
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            (UnaryOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnaryOp::Neg, Value::Quantity(f, dims)) => Ok(Value::Quantity(-f, dims)),
            (_, other) => Ok(other),
        }
    }

    fn eval_range(&mut self, start: &Expr, end: &Expr, inclusive: bool) -> Result<Value, Control> {
        let Value::Int(lo) = self.eval_expr(start)? else {
            return Ok(Value::List(Vec::new()));
        };
        let Value::Int(hi) = self.eval_expr(end)? else {
            return Ok(Value::List(Vec::new()));
        };
        let items: Vec<Value> = if inclusive {
            (lo..=hi).map(Value::Int).collect()
        } else {
            (lo..hi).map(Value::Int).collect()
        };
        Ok(Value::List(items))
    }

    fn eval_field(&mut self, value: &Expr, field: &str) -> Result<Value, Control> {
        if let Expr::Ident { name, .. } = value
            && self.enums.contains_key(name)
        {
            return Ok(Value::Enum {
                enum_name: name.clone(),
                variant: field.to_owned(),
                fields: Vec::new(),
            });
        }
        if let Expr::Ident { name, .. } = value
            && let Some(m) = self.modules.get(name)
            && let Some(v) = m.globals.get(field)
        {
            return Ok(v.clone());
        }
        match self.eval_expr(value)? {
            Value::Record(map) => {
                if let Some(v) = map.get(field) {
                    Ok(v.clone())
                } else {
                    Ok(eval_value_attr(&Value::Record(map), field).unwrap_or(Value::Null))
                }
            }
            Value::Err {
                message, fields, ..
            } => {
                if field == "message" {
                    Ok(Value::Text(message))
                } else {
                    Ok(fields.get(field).cloned().unwrap_or(Value::Null))
                }
            }
            other => Ok(eval_value_attr(&other, field).unwrap_or(Value::Null)),
        }
    }

    fn eval_pipe(&mut self, left: &Expr, right: &Expr, line: usize) -> Result<Value, Control> {
        let lhs = self.eval_expr(left)?;
        if let Expr::Call { callee, args, .. } = right {
            let mut eval_args = vec![lhs];
            for (_, a) in args {
                eval_args.push(self.eval_expr(a)?);
            }
            self.eval_call_values(callee, eval_args, line)
        } else {
            self.eval_call_values(right, vec![lhs], line)
        }
    }

    fn eval_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
        {
            if name == "mem" && field == "limit" {
                return self.eval_mem_limit(args, line);
            }
            if name == "gpu" && field == "run" {
                return self.eval_gpu_run(args, line);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if name == "sizeof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
            {
                return Ok(Value::Int(self.compute_sizeof(tname)));
            }
            if name == "offsetof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
                && let Some((_, field_expr)) = args.get(1)
            {
                let fname = show_value(&self.eval_expr(field_expr)?);
                return Ok(Value::Int(self.compute_offsetof(tname, &fname)));
            }
        }
        let mut eval_args = Vec::new();
        let mut arg_idents: Vec<Option<String>> = Vec::new();
        for (spread, a) in args {
            let v = self.eval_expr(a)?;
            if *spread && let Value::List(sub) = v {
                for item in sub {
                    eval_args.push(item);
                    arg_idents.push(None);
                }
            } else {
                arg_idents.push(match a {
                    Expr::Ident { name, .. } => Some(name.clone()),
                    _ => None,
                });
                eval_args.push(v);
            }
        }
        if let Expr::Ident { name, .. } = callee
            && let Some(overloads) = self.functions.get(name).cloned()
            && let Some(fd) = self.select_overload(&overloads, &eval_args)
            && fd.params.iter().any(|p| p.is_mut)
        {
            return self.invoke_fn_with_mut(&fd, &eval_args, &arg_idents, line);
        }
        self.eval_call_values(callee, eval_args, line)
    }

    fn make_closure(&self, params: &[(Pattern, Option<TypeExpr>)], body: &LambdaBody) -> Value {
        let mut env = BTreeMap::new();
        for s in &self.scopes {
            env.extend(s.clone());
        }
        Value::Closure {
            params: params.iter().map(|(p, _)| p.clone()).collect(),
            body: body.clone(),
            env,
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
    ) -> Result<Value, Control> {
        if op == BinOp::And {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(false) {
                Ok(Value::Bool(false))
            } else {
                self.eval_expr(right)
            };
        }
        if op == BinOp::Or {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(true) {
                Ok(Value::Bool(true))
            } else {
                self.eval_expr(right)
            };
        }
        let lv = self.eval_expr(left)?;
        let rv = self.eval_expr(right)?;
        apply_binary(op, &lv, &rv, line)
    }

    fn eval_index(
        &mut self,
        value: &Expr,
        indices: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        let base = self.eval_expr(value)?;
        self.eval_index_axes(base, indices, line)
    }

    fn eval_opt_int(&mut self, expr: Option<&Expr>) -> Result<Option<i64>, Control> {
        let Some(e) = expr else {
            return Ok(None);
        };
        Ok(match self.eval_expr(e)? {
            Value::Int(i) => Some(i),
            _ => None,
        })
    }

    fn eval_slice_indices(
        &mut self,
        start: Option<&Expr>,
        end: Option<&Expr>,
        step_expr: Option<&Expr>,
        len: usize,
        inclusive: bool,
        line: usize,
    ) -> Result<Vec<usize>, Control> {
        let len_i = i64::try_from(len).unwrap_or(i64::MAX);
        let norm = |i: i64| if i < 0 { len_i + i } else { i };
        let s_opt = self.eval_opt_int(start)?.map(norm);
        let e_opt = self.eval_opt_int(end)?.map(norm);
        let explicit_step = self.eval_opt_int(step_expr)?;
        if explicit_step == Some(0) {
            return Err(Control::Fault(VmFault::new(
                "F003",
                line,
                "slice step cannot be zero",
            )));
        }
        Ok(collect_slice_indices(
            s_opt,
            e_opt,
            explicit_step,
            len_i,
            inclusive,
        ))
    }

    fn eval_index_axes(
        &mut self,
        base: Value,
        indices: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        let Some((first, rest)) = indices.split_first() else {
            return Ok(base);
        };
        match (base, first) {
            (Value::List(xs), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        "F003",
                        line,
                        "index must be int",
                    )));
                };
                let u = resolve_signed_index(i, xs.len()).ok_or_else(|| {
                    Control::Fault(VmFault::new(
                        "F003",
                        line,
                        format!("index {i} out of bounds for length {}", xs.len()),
                    ))
                })?;
                let elem = xs[u].clone();
                self.eval_index_axes(elem, rest, line)
            }
            (Value::Text(s), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        "F003",
                        line,
                        "index must be int",
                    )));
                };
                let chars: Vec<char> = s.chars().collect();
                let u = resolve_signed_index(i, chars.len()).ok_or_else(|| {
                    Control::Fault(VmFault::new(
                        "F003",
                        line,
                        format!("index {i} out of bounds for length {}", chars.len()),
                    ))
                })?;
                Ok(Value::Text(chars[u].to_string()))
            }
            (
                Value::List(xs),
                IndexItem::Slice {
                    start,
                    end,
                    step,
                    inclusive,
                },
            ) => self.eval_list_slice(
                &xs,
                start.as_deref(),
                end.as_deref(),
                step.as_deref(),
                *inclusive,
                rest,
                line,
            ),
            (
                Value::Text(s),
                IndexItem::Slice {
                    start,
                    end,
                    step,
                    inclusive,
                },
            ) => {
                let chars: Vec<char> = s.chars().collect();
                let idxs = self.eval_slice_indices(
                    start.as_deref(),
                    end.as_deref(),
                    step.as_deref(),
                    chars.len(),
                    *inclusive,
                    line,
                )?;
                Ok(Value::Text(idxs.into_iter().map(|i| chars[i]).collect()))
            }
            _ => Ok(Value::Null),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_list_slice(
        &mut self,
        xs: &[Value],
        start: Option<&Expr>,
        end: Option<&Expr>,
        step: Option<&Expr>,
        inclusive: bool,
        rest: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        let idxs = self.eval_slice_indices(start, end, step, xs.len(), inclusive, line)?;
        let slice: Vec<Value> = idxs.into_iter().map(|i| xs[i].clone()).collect();
        if rest.is_empty() {
            return Ok(Value::List(slice));
        }
        let mut out = Vec::with_capacity(slice.len());
        for item in slice {
            out.push(self.eval_index_axes(item, rest, line)?);
        }
        Ok(Value::List(out))
    }

    fn eval_or(&mut self, left: &Expr, action: &OrAction) -> Result<Value, Control> {
        let v = self.eval_expr(left)?;
        let is_error_enum =
            matches!(&v, Value::Enum { enum_name, .. } if enum_name.ends_with("Error"));
        if !matches!(v, Value::Err { .. } | Value::Null) && !is_error_enum {
            return Ok(v);
        }
        match action {
            OrAction::Default(def) => self.eval_expr(def),
            OrAction::Return(opt) => {
                let ret = match opt {
                    Some(e) => self.eval_expr(e)?,
                    None => v,
                };
                Err(Control::Return(ret))
            }
            OrAction::Exit(opt) => {
                let msg = match opt {
                    Some(e) => Some(show_value(&self.eval_expr(e)?)),
                    None => Some(show_value(&v)),
                };
                Err(Control::Exit(msg))
            }
            OrAction::Skip => Err(Control::Skip),
            OrAction::Stop => Err(Control::Stop),
        }
    }
}

fn collect_slice_indices(
    s_opt: Option<i64>,
    e_opt: Option<i64>,
    explicit_step: Option<i64>,
    len_i: i64,
    inclusive: bool,
) -> Vec<usize> {
    if len_i <= 0 {
        return Vec::new();
    }
    let step = match explicit_step {
        Some(k) => k,
        None if matches!((s_opt, e_opt), (Some(s), Some(e)) if s > e) => -1,
        None => 1,
    };
    let mut out = Vec::new();
    if step > 0 {
        let lo = s_opt.unwrap_or(0).clamp(0, len_i);
        let hi = e_opt.map_or(len_i, |e| {
            let raw = if inclusive { e.saturating_add(1) } else { e };
            raw.clamp(0, len_i)
        });
        let mut cur = lo;
        while cur < hi {
            if let Ok(u) = usize::try_from(cur) {
                out.push(u);
            }
            cur = cur.saturating_add(step);
        }
        return out;
    }
    let lo = s_opt.unwrap_or(len_i - 1).clamp(-1, len_i - 1);
    let stop_excl = e_opt.map_or(-1, |e| if inclusive { e.saturating_sub(1) } else { e });
    let mut cur = lo;
    while cur > stop_excl && cur >= 0 {
        if cur < len_i
            && let Ok(u) = usize::try_from(cur)
        {
            out.push(u);
        }
        cur = cur.saturating_add(step);
    }
    out
}
