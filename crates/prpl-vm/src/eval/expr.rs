//! Expression evaluation for the Tier-0 PRPL VM.

use super::ops::{apply_binary, make_float_value};
use super::{Control, Vm};
use crate::methods::{eval_value_attr, resolve_signed_index};
use crate::value::Bindings;
use crate::value::{Value, VmFault, show_value, size_of_value};
use indexmap::IndexMap;
use prpl_syntax::ast::{
    BinOp, Expr, IndexItem, LambdaBody, OrAction, Pattern, RecordFieldInit, StrPart, TypeExpr,
    UnaryOp,
};
use prpl_syntax::primary::Primary;

type Arguments = (Vec<Value>, Vec<Option<String>>);

fn needs_syntax(callee: &Expr) -> bool {
    match callee {
        Expr::Ident { name, .. } => matches!(name.as_str(), "sizeof" | "offsetof"),
        Expr::Field { value, .. } => {
            matches!(value.as_ref(), Expr::Ident { name, .. } if matches!(name.as_str(), "mem" | "gpu"))
        }
        Expr::Int { .. }
        | Expr::WideInt { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Str { .. }
        | Expr::List { .. }
        | Expr::Record { .. }
        | Expr::Unary { .. }
        | Expr::Binary { .. }
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::As { .. }
        | Expr::Is { .. }
        | Expr::Or { .. }
        | Expr::Pipe { .. }
        | Expr::Call { .. }
        | Expr::Index { .. }
        | Expr::Lambda { .. }
        | Expr::For { .. } => false,
    }
}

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
            Expr::Field {
                value, field, line, ..
            } => self.eval_field(value, field, *line),
            Expr::Index {
                value,
                indices,
                line,
            } => self.eval_index(value, indices, *line),
            Expr::As { expr, ty, .. } => self.eval_as(expr, ty),
            Expr::Or {
                left, action, line, ..
            } => self.eval_or(left, action, *line),
            Expr::Is { expr, target, .. } => self.eval_is(expr, target),
            Expr::Pipe { left, right, line } => self.eval_pipe(left, right, *line),
            Expr::Call { callee, args, line } => self.eval_call(callee, None, args, *line),
            Expr::Lambda { params, body, line } => Ok(self.make_closure(params, body, *line)),
            Expr::For { kind, body, line } => self.eval_for(kind, body, *line),
            Expr::Int { .. }
            | Expr::WideInt { .. }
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
        let v = match self.integer_literal(expr, ty) {
            Some(v) => v,
            None => self.eval_expr(expr)?,
        };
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
            Primary::WideInt(limbs, _, line) => super::words::wide_literal(limbs, false, line),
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
            let rendered;
            let fragment = match p {
                StrPart::Literal(s) => s.as_str(),
                StrPart::Interp(e) => {
                    rendered = show_value(&self.eval_expr(e)?);
                    &rendered
                }
            };
            let size = out.len().saturating_add(fragment.len()).saturating_add(16);
            self.check_alloc(u64::try_from(size).unwrap_or(u64::MAX), line)?;
            out.push_str(fragment);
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
                self.check_collection(out.len() + sub.len(), line)?;
                out.extend(sub);
            } else {
                self.check_collection(out.len() + 1, line)?;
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
                    self.check_collection(map.len() + usize::from(!map.contains_key(name)), line)?;
                    map.insert(name.clone(), checked);
                }
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(sub) = self.eval_expr(e)? {
                        let added = sub.keys().filter(|key| !map.contains_key(*key)).count();
                        self.check_collection(map.len() + added, line)?;
                        map.extend(sub);
                    }
                }
            }
        }
        let val = Value::Record(map);
        self.charge_alloc(size_of_value(&val), line)?;
        if fields
            .iter()
            .any(|f| matches!(f, RecordFieldInit::Spread(_)))
            && let Some(plan) =
                prpl_syntax::range_guard::Guard::merged(fields, |e| self.inferred_guard(e))
        {
            crate::validate::guards::check(&plan, &val, &[], line)?;
        }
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
        if op == UnaryOp::Neg
            && let Expr::WideInt {
                limbs, unit: None, ..
            } = expr
        {
            return super::words::wide_literal(*limbs, true, line);
        }
        let v = self.eval_expr(expr)?;
        if matches!(op, UnaryOp::Neg | UnaryOp::Complement)
            && let Some(format) = self.operand_bits(expr).filter(|f| f.needs_word())
        {
            return super::words::unary(op, format, &v, line);
        }
        match (op, v) {
            (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnaryOp::Complement, Value::Int(n)) => Ok(Value::Int(
                self.operand_bits(expr)
                    .map_or(!n, |bits| bits.normalize(!n)),
            )),
            (UnaryOp::Complement, _) => Err(Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::native::EXPECTED_INT,
            ))),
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

    fn eval_field(&mut self, value: &Expr, field: &str, line: usize) -> Result<Value, Control> {
        if let Some((_, Some(code))) = prpl_check::soundness::registry::constant(value, field)
            && self.lexical_value("iso").is_none()
        {
            return Ok(Value::Text(code.to_owned()));
        }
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
        if let Some(found) = self.local_field_value(value, field) {
            return Ok(found);
        }
        let receiver = self.eval_expression_value(value)?;
        Self::field_value(receiver, field, line)
    }

    fn field_value(receiver: Value, field: &str, line: usize) -> Result<Value, Control> {
        match receiver {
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
            Value::Int(n) if field == "abs" => n.checked_abs().map(Value::Int).ok_or_else(|| {
                Control::Fault(VmFault::new(
                    prpl_diag::code::F002,
                    line,
                    prpl_diag::runtime::INTEGER_OVERFLOW,
                ))
            }),
            other => Ok(eval_value_attr(&other, field).unwrap_or(Value::Null)),
        }
    }

    fn eval_pipe(&mut self, left: &Expr, right: &Expr, line: usize) -> Result<Value, Control> {
        let (callee, tail) = match right {
            Expr::Call { callee, args, .. } => (callee.as_ref(), args.as_slice()),
            _ => (right, &[][..]),
        };
        // Keep the argument expressions. Their binding identities and spread
        // markers are part of the call contract, including through a pipe.
        self.eval_call(callee, Some(left), tail, line)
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
        head: Option<&Expr>,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        let receiver = self.eval_receiver(callee)?;
        let callback = self.local_callback(callee).cloned();
        if callback.is_none()
            && receiver.is_none()
            && let Some(value) = self.eval_intrinsic(callee, head, args, line)?
        {
            return Ok(value);
        }
        let (mut eval_args, arg_idents) = self.eval_arguments(callee, head, args)?;
        if let Some(target) = callback {
            return self.invoke_value(target, eval_args, line);
        }
        if let Expr::Ident { name, .. } = callee
            && let Some(overloads) = self.functions.get(name)
            && let Some(fd) = self.select_overload(overloads, &eval_args)
            && fd.params.iter().any(|p| p.is_mut)
        {
            // A mutable argument names a binding. A later expression can
            // change it before entry. Immutable arguments keep their snapshots.
            self.refresh_mutable_arguments(&fd, &arg_idents, &mut eval_args);
            return self.invoke_fn_with_mut(&fd, &eval_args, &arg_idents, line);
        }
        let guard = self.list_change_guard(callee);
        let result = self.eval_call_values(callee, receiver, eval_args, line)?;
        if let Some(plan) = guard {
            crate::validate::guards::check(&plan, &result, &[], line)?;
        }
        Ok(result)
    }

    fn eval_arguments(
        &mut self,
        callee: &Expr,
        head: Option<&Expr>,
        args: &[(bool, Expr)],
    ) -> Result<Arguments, Control> {
        let n = args.len() + usize::from(head.is_some());
        let mut values = Vec::with_capacity(n);
        let mut names = Vec::with_capacity(n);
        let first = head.into_iter().map(|e| (false, e));
        for (spread, expr) in first.chain(args.iter().map(|(sp, e)| (*sp, e))) {
            let value = self.eval_argument(callee, expr, spread)?;
            if spread && let Value::List(items) = value {
                values.extend(items);
                names.resize(values.len(), None);
            } else {
                names.push(match expr {
                    Expr::Ident { name, .. } => Some(name.clone()),
                    _ => None,
                });
                values.push(value);
            }
        }
        let builtin = matches!(callee, Expr::Ident { name, .. }
            if !self.functions.contains_key(name) && self.lexical_value(name).is_none());
        if let Some((index, item)) =
            prpl_syntax::range_guard::Guard::callback_item(callee, head, args, builtin, |source| {
                self.inferred_guard(source)
            })
            && let Some(Value::Closure { params, .. }) = values.last_mut()
            && let Some((_, plan, _)) = params.get_mut(index)
        {
            *plan = Some(item);
        }
        Ok((values, names))
    }

    // Ordinary arguments keep their value at evaluation time. A writable
    // slot is borrowed only on entry, after all argument effects have run.
    fn refresh_mutable_arguments(
        &self,
        fd: &prpl_syntax::ast::FnDecl,
        names: &[Option<String>],
        values: &mut [Value],
    ) {
        for (index, param) in fd.params.iter().enumerate() {
            if param.is_mut
                && let Some(Some(binding)) = names.get(index)
                && let Some(current) = self.lookup(binding)
            {
                values[index] = current;
            }
        }
    }

    fn eval_receiver(&mut self, callee: &Expr) -> Result<Option<Value>, Control> {
        let Expr::Field { value, .. } = callee else {
            return Ok(None);
        };
        if let Expr::Ident { name, span, .. } = value.as_ref() {
            // Module and enum names have no local receiver.
            if span.is_some_and(|s| {
                self.standard_receivers
                    .get(name)
                    .is_some_and(|spans| spans.contains(&s))
            }) {
                return Ok(None);
            }
            return Ok(self.lookup(name).map(Value::materialize));
        }
        self.eval_expr(value).map(Some)
    }

    fn eval_intrinsic(
        &mut self,
        callee: &Expr,
        head: Option<&Expr>,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        // Only syntax-sensitive intrinsics need an owned argument slice.
        // Ordinary pipelines borrow the previous stage without cloning its tree.
        let combined;
        let args = if let Some(value) = head {
            if !needs_syntax(callee) {
                return Ok(None);
            }
            combined = std::iter::once((false, value.clone()))
                .chain(args.iter().cloned())
                .collect::<Vec<_>>();
            &combined[..]
        } else {
            args
        };
        if let Some(found) = self.eval_list_intrinsic(callee, args)? {
            return Ok(Some(found));
        }
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
        {
            match (name.as_str(), field.as_str()) {
                ("map", "get" | "has" | "len") => return self.map_read(field, args),
                ("set", "has" | "len") => return self.set_read(field, args),
                ("mem", "limit") => return self.eval_mem_limit(args, line).map(Some),
                ("gpu", "run") => return self.eval_gpu_run(args, line).map(|_| Some(Value::Void)),
                ("gpu", "dispatch") => return self.eval_gpu_dispatch(args, line).map(Some),
                _ => {}
            }
        }
        self.eval_layout_query(callee, args)
    }

    fn eval_layout_query(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
    ) -> Result<Option<Value>, Control> {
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

    fn make_closure(
        &self,
        params: &[(Pattern, Option<TypeExpr>)],
        body: &LambdaBody,
        declaration: usize,
    ) -> Value {
        use prpl_syntax::visitor::AstVisitor;
        let mut captures = Captures {
            vm: self,
            env: Bindings::default(),
        };
        match body {
            LambdaBody::Block(block) => captures.visit_block(block),
            LambdaBody::Expr(expr) => captures.visit_expr(expr),
        }
        let env = captures.env;
        Value::Closure {
            params: params
                .iter()
                .map(|(p, annotation)| {
                    let plan = annotation.as_ref().and_then(|ty| {
                        prpl_syntax::range_guard::Guard::compile(ty, |name| self.records.get(name))
                    });
                    let check_ty = annotation
                        .as_ref()
                        .filter(|ty| {
                            crate::validate::checks::has_check_predicate(ty, &|n| {
                                self.records.get(n)
                            })
                        })
                        .cloned();
                    (p.clone(), plan, check_ty)
                })
                .collect(),
            declaration,
            body: body.clone(),
            env: Box::new(env),
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
    ) -> Result<Value, Control> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(op == BinOp::Or) {
                Ok(lv)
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
        if let BinOp::Bit(bit) = op
            && let Some(narrow) = self.operand_bits(left)
        {
            return super::bits::binary(bit, narrow, &lv, &rv, line);
        }
        if op.is_arithmetic() {
            let ranks = (self.array_rank(left), self.array_rank(right));
            if ranks != (0, 0) {
                return super::arrays::broadcast(op, &lv, &rv, ranks, line);
            }
            if op != BinOp::Div
                && let Some(format) = self.operand_bits(left).filter(|f| f.needs_word())
            {
                return super::words::binary(op, Some(format), &lv, &rv, line);
            }
        }
        apply_binary(op, &lv, &rv, line)
    }

    pub(super) fn local_value(&self, expr: &Expr) -> Option<&Value> {
        let Expr::Ident { name, .. } = expr else {
            return None;
        };
        self.lexical_value(name)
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
        if let Some(element) = self.eval_readonly_list_index(value, indices)? {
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

    fn record_key(&mut self, index: &Expr, line: usize) -> Result<String, Control> {
        let (Value::Text(key) | Value::JsonText(key)) = self.eval_expr(index)? else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                prpl_diag::native::INDEX_MUST_BE_TEXT,
            )));
        };
        Ok(key)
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
            (Value::Record(mut fields), IndexItem::Single(index)) => {
                let key = self.record_key(index, line)?;
                let item = fields.swap_remove(&key).unwrap_or(Value::Null);
                self.eval_index_axes(item, rest, line)
            }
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
            (Value::Text(s) | Value::JsonText(s), IndexItem::Single(idx_expr)) => {
                let chars: Vec<char> = s.chars().collect();
                let u = self.list_index(idx_expr, chars.len(), line)?;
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
                Value::Text(s) | Value::JsonText(s),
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

    fn eval_fallback(&mut self, left: &Expr, def: &Expr, line: usize) -> Result<Value, Control> {
        let value = self.eval_expr(def)?;
        if let Some(guard) = prpl_syntax::range_guard::Guard::handled_result(
            left,
            |n| self.result_type(n),
            |n| self.records.get(n),
        ) {
            crate::validate::guards::check(&guard, &value, &[], line)?;
        }
        Ok(value)
    }

    fn eval_or(&mut self, left: &Expr, action: &OrAction, line: usize) -> Result<Value, Control> {
        let v = self.eval_expr(left)?;
        let is_error_enum =
            matches!(&v, Value::Enum { enum_name, .. } if enum_name.ends_with("Error"));
        if !matches!(v, Value::Err { .. } | Value::Null) && !is_error_enum {
            return Ok(v);
        }
        match action {
            OrAction::Default(def) => self.eval_fallback(left, def, line),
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
struct Captures<'a, 'vm> {
    vm: &'a Vm<'vm>,
    env: Bindings<Value>,
}

impl prpl_syntax::visitor::AstVisitor for Captures<'_, '_> {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Ident { name, .. } = expr {
            if self.env.contains_key(name) {
                return;
            }
            for scope in self.vm.lexical_scopes() {
                if self.env.capture(scope, name) {
                    break;
                }
            }
        } else {
            prpl_syntax::visitor::walk_expr(self, expr);
        }
    }
}
