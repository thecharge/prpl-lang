//! Expression evaluation for the Tier-0 PRPL VM.

use super::ops::{apply_binary, make_float_value};
use super::{Control, Vm};
use crate::methods::{eval_value_attr, resolve_signed_index};
use crate::value::{Value, VmFault, show_value, size_of_value};
use indexmap::IndexMap;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart, TypeExpr,
    UnaryOp,
};
use prpl_syntax::bindings::Bindings;
use prpl_syntax::primary::Primary;

impl Vm<'_> {
    pub(crate) fn eval_expr(&mut self, expr: &Expr) -> Result<Value, Control> {
        self.eval_expression_value(expr).map(Value::materialize)
    }

    pub(super) fn eval_expression_value(&mut self, expr: &Expr) -> Result<Value, Control> {
        match expr {
            Expr::Unary { op, expr, line } => self.eval_unary(*op, expr, *line),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.eval_binary(*op, left, right, *line),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => self.eval_ternary(cond, then_expr, else_expr),
            Expr::Range {
                start,
                end,
                inclusive,
                line,
            } => self.eval_range(start, end, *inclusive, *line),
            Expr::Field { value, field, .. } => self.eval_field(value, field),
            Expr::Index {
                value,
                indices,
                line,
            } => self.eval_index(value, indices, *line),
            Expr::As { expr, ty, .. } => self.eval_as(expr, ty),
            Expr::Or { left, action, line } => self.eval_or(left, action, *line),
            Expr::Is { expr, target, .. } => self.eval_is(expr, target),
            Expr::Pipe { left, right, line } => self.eval_pipe(left, right, *line),
            Expr::Call { callee, args, line } => self.eval_call(callee, args, *line),
            Expr::Lambda { params, body, .. } => Ok(self.make_closure(params, body)),
            Expr::For { kind, body, line } => self.eval_for(kind, body, *line),
            Expr::Int { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. } => {
                let value = expr.primary().expect("primary expression");
                self.eval_primary(value)
            }
        }
    }

    fn eval_ternary(
        &mut self,
        cond: &Expr,
        then_expr: &Expr,
        else_expr: &Expr,
    ) -> Result<Value, Control> {
        if matches!(self.eval_expr(cond)?, Value::Bool(true)) {
            self.eval_expr(then_expr)
        } else {
            self.eval_expr(else_expr)
        }
    }

    fn eval_as(&mut self, expr: &Expr, ty: &prpl_syntax::ast::TypeExpr) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        Ok(self.validate_as(v, ty, ""))
    }

    fn eval_is(
        &mut self,
        expr: &Expr,
        target: &prpl_syntax::ast::IsTarget,
    ) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        let mut dummy = Vec::new();
        Ok(Value::Bool(self.matches_type(&v, target, &mut dummy)))
    }

    fn eval_primary(&mut self, value: Primary<'_>) -> Result<Value, Control> {
        match value {
            Primary::Text(parts, line) => self.eval_str(parts, line),
            Primary::List(items, line) => self.eval_list(items, line),
            Primary::Record(fields, line) => self.eval_record(
                fields,
                line,
                &prpl_syntax::record_ranges::FieldGuards::new(),
                line,
            ),
            Primary::Int(value, unit) => Ok(make_int_value(value, unit)),
            Primary::Float(value, unit) => Ok(make_float_value(value, unit)),
            Primary::Decimal(raw) => Ok(Value::Decimal(raw.to_owned())),
            Primary::Bool(value) => Ok(Value::Bool(value)),
            Primary::Null => Ok(Value::Null),
            Primary::Name(name, _) => Ok(self.identifier_value(name)),
        }
    }

    fn identifier_value(&self, name: &str) -> Value {
        self.lookup(name)
            .or_else(|| {
                self.functions
                    .get(name)?
                    .first()
                    .map(|fd| Value::Function(Box::new(fd.as_ref().clone())))
            })
            .unwrap_or(Value::Null)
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

    pub(super) fn eval_record(
        &mut self,
        fields: &[RecordFieldInit],
        line: usize,
        guards: &prpl_syntax::record_ranges::FieldGuards,
        binding_line: usize,
    ) -> Result<Value, Control> {
        let mut map = IndexMap::new();
        for (index, f) in fields.iter().enumerate() {
            match f {
                RecordFieldInit::Field { name, value } => {
                    let checked =
                        self.eval_record_field(value, guards.get(&index), binding_line)?;
                    map.insert(name.clone(), checked);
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

    pub(super) fn eval_record_field(
        &mut self,
        value: &Expr,
        guard: Option<&prpl_syntax::record_ranges::FieldGuard>,
        line: usize,
    ) -> Result<Value, Control> {
        use prpl_syntax::record_ranges::FieldCheck;
        match (guard.map(|guard| &guard.check), value) {
            (Some(FieldCheck::Integer(limits)), _) => {
                let value = self.eval_expr(value)?;
                self.check_range(value, limits, line)
            }
            (
                Some(FieldCheck::Record(children)),
                Expr::Record {
                    fields,
                    line: literal_line,
                },
            ) => self.eval_record(fields, *literal_line, children, line),
            _ => self.eval_expression_value(value),
        }
    }

    fn eval_unary(&mut self, op: UnaryOp, expr: &Expr, line: usize) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        match (op, v) {
            (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnaryOp::Neg, Value::Int(n)) => n.checked_neg().map(Value::Int).ok_or_else(|| {
                Control::Fault(VmFault::new(
                    prpl_diag::code::F002,
                    line,
                    prpl_diag::runtime::INTEGER_OVERFLOW,
                ))
            }),
            (UnaryOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnaryOp::Neg, Value::Decimal(s)) => {
                let negated = prpl_stdlib::decimal::neg(&s).map_err(|msg| {
                    Control::Fault(VmFault::new(prpl_diag::code::F002, line, msg))
                })?;
                Ok(Value::Decimal(negated))
            }
            (UnaryOp::Neg, Value::Quantity(f, dims)) => Ok(Value::Quantity(-f, dims)),
            (_, other) => Ok(other),
        }
    }

    fn eval_range(
        &mut self,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        line: usize,
    ) -> Result<Value, Control> {
        let Value::Int(lo) = self.eval_expr(start)? else {
            return Ok(Value::List(Vec::new()));
        };
        let Value::Int(hi) = self.eval_expr(end)? else {
            return Ok(Value::List(Vec::new()));
        };
        self.range_values(lo, hi, inclusive, line)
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
        if let Some(Value::Record(fields)) = self.local_value(value)
            && let Some(member) = fields.get(field)
        {
            return Ok(member.clone());
        }
        match self.eval_expression_value(value)? {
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

    // User functions accept packed lists. Spreads and builtins still consume ordinary lists.
    fn eval_argument(&mut self, callee: &Expr, arg: &Expr, spread: bool) -> Result<Value, Control> {
        if !spread
            && let Expr::Ident { name, .. } = callee
            && self.functions.contains_key(name)
        {
            return self.eval_expression_value(arg);
        }
        self.eval_expr(arg)
    }

    fn eval_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        if let Some(value) = self.eval_intrinsic(callee, args, line)? {
            return Ok(value);
        }
        let mut eval_args = Vec::new();
        let mut arg_idents: Vec<Option<String>> = Vec::new();
        for (spread, a) in args {
            let v = self.eval_argument(callee, a, *spread)?;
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
            && let Some(overloads) = self.functions.get(name)
            && let Some(fd) = self.select_overload(overloads, &eval_args)
            && fd.params.iter().any(|p| p.is_mut)
        {
            return self.invoke_fn_with_mut(&fd, &eval_args, &arg_idents, line);
        }
        self.eval_call_values(callee, eval_args, line)
    }

    fn eval_intrinsic(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
        {
            if name == "mem" && field == "limit" {
                return self.eval_mem_limit(args, line).map(Some);
            }
            if name == "gpu" && field == "run" {
                return self.eval_gpu_run(args, line).map(Some);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if name == "sizeof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
            {
                return Ok(Some(Value::Int(self.compute_sizeof(tname))));
            }
            if name == "offsetof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
                && let Some((_, field_expr)) = args.get(1)
            {
                let fname = show_value(&self.eval_expr(field_expr)?);
                return Ok(Some(Value::Int(self.compute_offsetof(tname, &fname))));
            }
        }
        Ok(None)
    }

    fn make_closure(&self, params: &[(Pattern, Option<TypeExpr>)], body: &LambdaBody) -> Value {
        use prpl_syntax::visitor::AstVisitor;
        let mut captures = Captures {
            scopes: &self.scopes,
            env: Bindings::default(),
        };
        match body {
            LambdaBody::Block(block) => captures.visit_block(block),
            LambdaBody::Expr(expr) => captures.visit_expr(expr),
        }
        let env = captures.env;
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
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let lv = self.eval_expression_value(left)?;
            let rv = self.eval_expression_value(right)?;
            return apply_binary(op, &lv, &rv, line);
        }
        let lv = self.eval_expr(left)?;
        let rv = self.eval_expr(right)?;
        apply_binary(op, &lv, &rv, line)
    }

    fn local_value(&self, expr: &Expr) -> Option<&Value> {
        let Expr::Ident { name, .. } = expr else {
            return None;
        };
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    // Computed indices can mutate the source. Keep their usual snapshot semantics.
    fn local_element(&self, source: &Expr, indices: &[IndexItem]) -> Option<Value> {
        let [IndexItem::Single(index)] = indices else {
            return None;
        };
        let Value::Int(i) = self.local_value(index)? else {
            return None;
        };
        match self.local_value(source)? {
            Value::List(items) => Some(items[resolve_signed_index(*i, items.len())?].clone()),
            Value::FloatList(items) => {
                Some(Value::Float(items[resolve_signed_index(*i, items.len())?]))
            }
            _ => None,
        }
    }

    fn eval_index(
        &mut self,
        value: &Expr,
        indices: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        if let Some(element) = self.local_element(value, indices) {
            return Ok(element);
        }
        let base = self.eval_expression_value(value)?;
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
                prpl_diag::code::F003,
                line,
                prpl_diag::native::SLICE_STEP_CANNOT_BE_ZERO,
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

    fn list_index(&mut self, idx_expr: &Expr, len: usize, line: usize) -> Result<usize, Control> {
        let Value::Int(i) = self.eval_expr(idx_expr)? else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                prpl_diag::native::INDEX_MUST_BE_INT,
            )));
        };
        let u = resolve_signed_index(i, len).ok_or_else(|| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                prpl_diag::runtime::index_bounds(i, len),
            ))
        })?;
        Ok(u)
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
            (Value::FloatList(xs), IndexItem::Single(index)) => {
                let at = self.list_index(index, xs.len(), line)?;
                self.eval_index_axes(Value::Float(xs[at]), rest, line)
            }
            (row @ (Value::InputList(_) | Value::FloatList(_)), _) => {
                self.eval_index_axes(row.materialize(), indices, line)
            }
            (Value::List(xs), IndexItem::Single(idx_expr)) => {
                let elem = xs[self.list_index(idx_expr, xs.len(), line)?].clone();
                self.eval_index_axes(elem, rest, line)
            }
            (Value::Text(s), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        prpl_diag::code::F003,
                        line,
                        prpl_diag::native::INDEX_MUST_BE_INT,
                    )));
                };
                let chars: Vec<char> = s.chars().collect();
                let u = resolve_signed_index(i, chars.len()).ok_or_else(|| {
                    Control::Fault(VmFault::new(
                        prpl_diag::code::F003,
                        line,
                        prpl_diag::runtime::index_bounds(i, chars.len()),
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

    fn eval_or(&mut self, left: &Expr, action: &OrAction, line: usize) -> Result<Value, Control> {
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
                Err(Control::Return(ret, line))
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

fn make_int_value(value: i64, unit: Option<&str>) -> Value {
    let factor = unit
        .and_then(prpl_stdlib::parse_mem_unit_multiplier)
        .and_then(|n| i64::try_from(n).ok())
        .unwrap_or(1);
    Value::Int(value.saturating_mul(factor))
}

// Capture only referenced names, including assignment targets and nested lambdas.
// A memory boundary inside a loop must not copy the caller's entire batch.
struct Captures<'a> {
    scopes: &'a [Bindings<Value>],
    env: Bindings<Value>,
}

impl prpl_syntax::visitor::AstVisitor for Captures<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Ident { name, .. } = expr {
            if self.env.contains_key(name) {
                return;
            }
            for scope in self.scopes.iter().rev() {
                if let Some(value) = scope.get(name) {
                    if let Some(limits) = scope.limits(name) {
                        self.env.insert_bounded(name.clone(), value.clone(), limits);
                    } else {
                        self.env.insert(name.clone(), value.clone());
                    }
                    break;
                }
            }
        } else {
            prpl_syntax::visitor::walk_expr(self, expr);
        }
    }
}
