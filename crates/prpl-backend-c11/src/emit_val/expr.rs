//! Expression, call, method, lambda, and operator lowering for `ValEmitter`.

use super::ValEmitter;
use super::helpers::{is_known_c11_builtin, native_module_methods};
use crate::emit_val_ext::{emit_as_validate, emit_bound, emit_gpu_run};
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirIndexItem, PirIsTarget, PirOrAction, PirRecordField, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::BTreeSet;
use std::fmt::Write as _;

impl ValEmitter<'_> {
    fn emit_atom(&mut self, expr: &PirExpr) -> Option<String> {
        Some(match expr {
            PirExpr::Int(n) => format!("pv_int({})", crate::emit_val_ext::integer_literal(*n)),
            PirExpr::Float(f) => format!("pv_float({f:?})"),
            PirExpr::Decimal(raw) => format!("pv_dec(\"{}\")", escape_c_str(raw)),
            PirExpr::Bool(b) => format!("pv_bool({b})"),
            PirExpr::Null => "pv_null()".to_owned(),
            PirExpr::Text(s) => super::text_literal(s),
            PirExpr::Var(name, _) => self.emit_variable_value(name),
            _ => return None,
        })
    }

    pub(crate) fn emit_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
        if let Some(atom) = self.emit_atom(expr) {
            return atom;
        }
        match expr {
            PirExpr::Word {
                format,
                operation,
                line,
            } => self.emit_word(out, pad, *format, operation, *line),
            PirExpr::ListLen(var) => {
                let vr = self.var_ref(var);
                format!("pv_attr({vr}, \"len\")")
            }
            PirExpr::Field { base, field, .. } => {
                let vr = self.var_ref(base);
                format!("pv_attr({vr}, \"{}\")", escape_c_str(field))
            }
            PirExpr::FieldExpr {
                base, field, line, ..
            } => self.emit_field_value(out, pad, base, field, *line),
            PirExpr::Unary {
                op,
                expr: inner,
                line,
            } => {
                let iv = self.emit_expr(out, inner, pad);
                match op {
                    UnaryOp::Neg => format!("pv_neg({iv}, {line})"),
                    UnaryOp::Not => format!("pv_bool(!pv_truthy({iv}))"),
                    UnaryOp::Complement => {
                        format!("pv_bit({iv}, pv_int(-1), PRPL_XOR, 63, {line})")
                    }
                }
            }
            PirExpr::Binary {
                op,
                left,
                right,
                line,
                ..
            } => self.emit_binary(out, pad, *op, left, right, *line),
            PirExpr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let rv = self.fresh("tern");
                let cv = self.emit_expr(out, cond, pad);
                let _ = writeln!(out, "{pad}prpl_val_t {rv} = pv_null();");
                let _ = writeln!(out, "{pad}if (pv_truthy({cv})) {{");
                let tv = self.emit_expr(out, then_expr, &format!("{pad}    "));
                let _ = writeln!(out, "{pad}    {rv} = {tv};");
                let _ = writeln!(out, "{pad}}} else {{");
                let ev = self.emit_expr(out, else_expr, &format!("{pad}    "));
                let _ = writeln!(out, "{pad}    {rv} = {ev};");
                let _ = writeln!(out, "{pad}}}");
                rv
            }
            PirExpr::Format(parts) => {
                let (n, array) = self.emit_print_parts(out, pad, parts);
                let result = self.fresh("str");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {result} = pv_concat_parts({n}, {array});"
                );
                result
            }
            call @ (PirExpr::Call { .. }
            | PirExpr::MethodCall { .. }
            | PirExpr::IndirectCall { .. }) => {
                let value = self.emit_complex_expr(out, call, pad);
                format!("PRPL_CALL_VALUE({value})")
            }
            other => self.emit_complex_expr(out, other, pad),
        }
    }

    fn emit_variable_value(&self, name: &str) -> String {
        if self.fn_names.contains(name)
            && !self.is_any_local(name)
            && !self.mut_functions.contains_key(name)
        {
            format!("pv_fn(prpl_fn_{name}, NULL)")
        } else {
            self.var_ref(name)
        }
    }

    fn emit_field_value(
        &mut self,
        out: &mut String,
        pad: &str,
        base: &PirExpr,
        field: &str,
        line: usize,
    ) -> String {
        if let PirExpr::Var(ename, _) = base
            && self.module.enums.contains_key(ename)
        {
            return format!(
                "pv_enum_new(\"{}\", \"{}\", 0, NULL)",
                escape_c_str(ename),
                escape_c_str(field)
            );
        }
        if let PirExpr::Index {
            base: idx_base,
            index,
            line: idx_line,
            ..
        } = base
        {
            let lv = self.emit_expr(out, idx_base, pad);
            let iv = self.emit_expr(out, index, pad);
            return format!(
                "pv_index_field({lv}, {iv}, \"{}\", {idx_line}, {line})",
                escape_c_str(field)
            );
        }
        let bv = self.emit_expr(out, base, pad);
        format!("pv_attr_at({bv}, \"{}\", {line})", escape_c_str(field))
    }

    fn emit_range_expr(
        &mut self,
        out: &mut String,
        pad: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        line: usize,
    ) -> String {
        let sv = self.emit_expr(out, start, pad);
        let arr = self.fresh("rg");
        let _ = writeln!(out, "{pad}prpl_val_t {arr}[2]; {arr}[0] = {sv};");
        let ev = self.emit_expr(out, end, pad);
        let _ = writeln!(out, "{pad}{arr}[1] = {ev};");
        let bname = if inclusive { "range_inc" } else { "range" };
        format!("pv_invoke_{bname}(&(pv_builtin_args){{2, {arr}, {line}}})")
    }

    fn emit_complex_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
        match expr {
            PirExpr::Call {
                callee, args, line, ..
            } => self.emit_call(out, pad, callee, args, *line),
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                line,
                ..
            } => self.emit_method_call(out, pad, receiver, method, args, *line),
            PirExpr::IndirectCall { callee, args, .. } => {
                let cv = self.emit_first(out, pad, callee, args);
                let (an, av) = self.emit_arg_list(out, pad, args);
                format!("pv_call_val({cv}, {an}, {av})")
            }
            PirExpr::OrElse {
                left,
                fallback,
                action,
                ..
            } => self.emit_or_else(out, pad, left, fallback, action),
            PirExpr::Is {
                expr: inner,
                target,
            } => self.emit_is(out, pad, inner, target),
            PirExpr::As {
                expr: inner,
                target_name,
                type_args,
                limits,
                ..
            } => emit_as_validate(
                self,
                out,
                pad,
                inner,
                target_name,
                type_args,
                limits.as_ref(),
            ),
            PirExpr::Quantity { value, unit } => super::units_parse::emit_quantity_c(*value, unit),
            PirExpr::CheckContract {
                expr,
                guard,
                fallible,
                line,
            } => {
                let value = self.emit_expr(out, expr, pad);
                self.guard_call(guard, &value, &[], *fallible, *line)
            }
            PirExpr::CheckRecord { expr, ranges, line } => {
                let value = self.emit_expr(out, expr, pad);
                let record = self.fresh("checked_record");
                let _ = writeln!(out, "{pad}prpl_val_t {record} = {value};");
                super::record_ranges::emit(out, pad, &record, ranges, *line);
                record
            }
            PirExpr::CheckRange {
                scalar,
                expr: inner,
                lo,
                hi,
                message,
                line,
            } => {
                let iv = self.emit_expr(out, inner, pad);
                let message = crate::emit_val_ext::emit_range_message(*lo, *hi, message.as_deref());
                let lo = emit_bound(*lo);
                let hi = emit_bound(*hi);
                let tag = scalar_tag(*scalar);
                format!("pv_check_range({iv}, {tag}, {lo}, {hi}, {message}, {line})")
            }
            PirExpr::Lambda { params, body, .. } => self.emit_lambda(out, pad, params, body),
            PirExpr::Spread(inner) => self.emit_expr(out, inner, pad),
            PirExpr::ForExpr(stmt, line) => self.emit_for_expr(out, pad, stmt, *line),
            other => self.emit_collection_expr(out, other, pad),
        }
    }

    fn emit_collection_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
        match expr {
            PirExpr::List { items, .. } => self.emit_list_lit(out, pad, items),
            PirExpr::RecordLit { fields, .. } => self.emit_record_lit(out, pad, fields),
            PirExpr::Range {
                start,
                end,
                inclusive,
                line,
            } => self.emit_range_expr(out, pad, start, end, *inclusive, *line),
            PirExpr::Index {
                base, index, line, ..
            } => {
                let bv = self.emit_first(out, pad, base, std::slice::from_ref(index.as_ref()));
                let iv = self.emit_expr(out, index, pad);
                if let (PirExpr::Var(arr, _), PirExpr::Var(idx, _)) =
                    (base.as_ref(), index.as_ref())
                    && self.proven_bounds.get(idx).is_some_and(|b| b == arr)
                {
                    format!("pv_index_unchecked({bv}, {iv}, {line})")
                } else {
                    format!("pv_index({bv}, {iv}, {line})")
                }
            }
            PirExpr::Slice {
                base, items, line, ..
            } => self.emit_multi_axis_slice(out, pad, base, items, *line),
            other => {
                self.errors
                    .push(format!("unsupported C11 PIR expression: {other:?}"));
                "pv_null()".to_owned()
            }
        }
    }

    fn emit_list_lit(&mut self, out: &mut String, pad: &str, items: &[(bool, PirExpr)]) -> String {
        if let Some(lv) = super::const_table::try_emit(self, out, pad, items) {
            return lv;
        }
        let lv = self.fresh("lst");
        let _ = writeln!(out, "{pad}prpl_val_t {lv} = pv_list_new();");
        for (spread, item) in items {
            let iv = self.emit_expr(out, item, pad);
            if *spread {
                let _ = writeln!(out, "{pad}pv_list_spread_mut({lv}.as.list, {iv});");
            } else {
                let _ = writeln!(out, "{pad}pv_list_push_mut({lv}.as.list, {iv});");
            }
        }
        lv
    }

    fn emit_record_lit(
        &mut self,
        out: &mut String,
        pad: &str,
        fields: &[PirRecordField],
    ) -> String {
        let rv = self.fresh("rec");
        let _ = writeln!(out, "{pad}prpl_val_t {rv} = pv_rec_new();");
        for f in fields {
            match f {
                PirRecordField::Spread(e) => {
                    let ev = self.emit_expr(out, e, pad);
                    let _ = writeln!(out, "{pad}pv_rec_spread_mut({rv}.as.rec, {ev});");
                }
                PirRecordField::Field { name, value } => {
                    let vv = self.emit_expr(out, value, pad);
                    let _ = writeln!(
                        out,
                        "{pad}pv_rec_write({rv}.as.rec, \"{}\", {vv}, true);",
                        escape_c_str(name)
                    );
                }
            }
        }
        rv
    }

    fn emit_multi_axis_slice(
        &mut self,
        out: &mut String,
        pad: &str,
        base: &PirExpr,
        items: &[PirIndexItem],
        line: usize,
    ) -> String {
        let bv = self.emit_expr(out, base, pad);
        self.emit_axes_rec(out, pad, &bv, items, line)
    }

    fn emit_axes_rec(
        &mut self,
        out: &mut String,
        pad: &str,
        cur: &str,
        items: &[PirIndexItem],
        line: usize,
    ) -> String {
        let Some((first, rest)) = items.split_first() else {
            return cur.to_owned();
        };
        match first {
            PirIndexItem::Single(idx_e) => {
                let iv = self.emit_expr(out, idx_e, pad);
                let elem = self.fresh("ax");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {elem} = pv_index({cur}, {iv}, {line});"
                );
                self.emit_axes_rec(out, pad, &elem, rest, line)
            }
            PirIndexItem::Slice {
                start,
                end,
                step,
                inclusive,
            } => {
                let (hlo, lov) = match start {
                    Some(e) => ("true", self.emit_expr(out, e, pad)),
                    None => ("false", "pv_int(0)".to_owned()),
                };
                let (hhi, hiv) = match end {
                    Some(e) => ("true", self.emit_expr(out, e, pad)),
                    None => ("false", "pv_int(0)".to_owned()),
                };
                let (hstep, stepv) = match step {
                    Some(e) => ("true", self.emit_expr(out, e, pad)),
                    None => ("false", "pv_int(1)".to_owned()),
                };
                let inc_s = if *inclusive { "true" } else { "false" };
                let sl = self.fresh("sl");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {sl} = pv_slice_step({cur}, {hlo}, {lov}, {hhi}, {hiv}, {hstep}, {stepv}, {inc_s}, {line});"
                );
                if rest.is_empty() {
                    return sl;
                }
                let res = self.fresh("msl");
                let k = self.fresh("k");
                let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_list_new();");
                let _ = writeln!(
                    out,
                    "{pad}if ({sl}.tag == PV_LIST && {sl}.as.list) for (int64_t {k} = 0; {k} < {sl}.as.list->len; ++{k}) {{"
                );
                let ip = format!("{pad}    ");
                let row_v = format!("pv_at({sl}.as.list, {k})");
                let sub = self.emit_axes_rec(out, &ip, &row_v, rest, line);
                let _ = writeln!(out, "{ip}pv_list_push_mut({res}.as.list, {sub});");
                let _ = writeln!(out, "{pad}}}");
                res
            }
        }
    }

    fn field_operand<'a>(&self, expr: &'a PirExpr) -> Option<(String, &'a str)> {
        match expr {
            PirExpr::Field { base, field, .. } => Some((self.var_ref(base), field)),
            PirExpr::ListLen(name) => Some((self.var_ref(name), "len")),
            PirExpr::FieldExpr { base, field, .. } => {
                let PirExpr::Var(name, _) = base.as_ref() else {
                    return None;
                };
                (!self.module.enums.contains_key(name))
                    .then(|| (self.var_ref(name), field.as_str()))
            }
            _ => None,
        }
    }

    fn scalar_comparison(&self, op: BinOp, left: &PirExpr, right: &PirExpr) -> Option<String> {
        let (a, field) = self.field_operand(left)?;
        if field == "len"
            && let PirExpr::Var(name, _) = right
        {
            let comparison = match op {
                BinOp::Lt => "<",
                BinOp::Gt => ">",
                BinOp::Le => "<=",
                BinOp::Ge => ">=",
                _ => return None,
            };
            let b = self.var_ref(name);
            return Some(format!(
                "pv_bool(pv_compare_length({a}, {b}) {comparison} 0)"
            ));
        }
        let (b, other) = self.field_operand(right)?;
        if field != other {
            return None;
        }
        let direction = match op {
            BinOp::Lt => -1,
            BinOp::Gt => 1,
            BinOp::Eq => 0,
            _ => return None,
        };
        let ordinal = self
            .module
            .records
            .values()
            .find_map(|schema| schema.fields.iter().position(|f| f.name == field))
            .unwrap_or_default();
        Some(format!(
            "pv_bool(pv_compare_fields({a}, {b}, \"{}\", {direction}, {ordinal}))",
            escape_c_str(field)
        ))
    }

    fn emit_binary(
        &mut self,
        out: &mut String,
        pad: &str,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
        line: usize,
    ) -> String {
        if let Some(result) = self.scalar_comparison(op, left, right) {
            return result;
        }
        if let Some(result) = self.emit_word_mask_check(out, pad, op, left, right) {
            return result;
        }
        if matches!(op, BinOp::And | BinOp::Or) {
            let disjunction = op == BinOp::Or;
            let name = if disjunction { "or" } else { "and" };
            let negate = if disjunction { "!" } else { "" };
            let rv = self.fresh(name);
            let lv = self.emit_expr(out, left, pad);
            let _ = writeln!(out, "{pad}prpl_val_t {rv} = pv_bool({disjunction});");
            let _ = writeln!(out, "{pad}if ({negate}pv_truthy({lv})) {{");
            let rrhs = self.emit_expr(out, right, &format!("{pad}    "));
            let _ = writeln!(out, "{pad}    {rv} = pv_bool(pv_truthy({rrhs}));");
            let _ = writeln!(out, "{pad}}}");
            return rv;
        }
        let lv = self.emit_first(out, pad, left, std::slice::from_ref(right));
        let rv = self.emit_expr(out, right, pad);
        Self::eager_operator(op, &lv, &rv, line)
    }

    pub(super) fn eager_operator(op: BinOp, lv: &str, rv: &str, line: usize) -> String {
        match op {
            BinOp::Add => format!("pv_add({lv}, {rv}, {line})"),
            BinOp::Sub => format!("pv_sub({lv}, {rv}, {line})"),
            BinOp::Mul => format!("pv_mul({lv}, {rv}, {line})"),
            BinOp::Div => format!("pv_div({lv}, {rv}, {line})"),
            BinOp::Rem => format!("pv_rem({lv}, {rv}, {line})"),
            BinOp::Pow => format!("pv_pow({lv}, {rv}, {line})"),
            BinOp::Bit(bit) => format!(
                "pv_bit({lv}, {rv}, {}, {}, {line})",
                crate::emit_sync::bit_symbol(bit),
                bit.limit()
            ),
            BinOp::Eq => format!("pv_bool(pv_eq_raw({lv}, {rv}))"),
            BinOp::Ne => format!("pv_bool(!pv_eq_raw({lv}, {rv}))"),
            BinOp::Lt => format!("pv_bool(pv_cmp_raw({lv}, {rv}) < 0)"),
            BinOp::Le => format!("pv_bool(pv_cmp_raw({lv}, {rv}) <= 0)"),
            BinOp::Gt => format!("pv_bool(pv_cmp_raw({lv}, {rv}) > 0)"),
            BinOp::Ge => format!("pv_bool(pv_cmp_raw({lv}, {rv}) >= 0)"),
            BinOp::And | BinOp::Or => unreachable!(),
        }
    }

    fn emit_call(
        &mut self,
        out: &mut String,
        pad: &str,
        callee: &str,
        args: &[PirExpr],
        line: usize,
    ) -> String {
        if callee == prpl_pir::CHECK_TYPE_GUARD {
            return self.emit_type_guard_call(out, pad, args, line);
        }
        if let Some(special) = self.emit_intrinsic(callee, args, line) {
            return special;
        }
        // Check `mut`-param user functions (pass pointer to local variable for writeback!)
        if !self.is_any_local(callee)
            && let Some(&function) = self.mut_functions.get(callee)
        {
            return self.emit_mut_call(out, pad, function, args);
        }
        if !self.is_any_local(callee)
            && !self.fn_names.contains(callee)
            && !is_known_c11_builtin(callee)
            && let Some(ex) = self
                .module
                .externs
                .iter()
                .find(|e| e.name == callee)
                .cloned()
        {
            return self.emit_extern_call(out, pad, &ex, args);
        }
        if let Some(expr) = self.emit_min_max2(out, pad, callee, args) {
            return expr;
        }
        let (an, av) = self.emit_arg_list(out, pad, args);
        if self.is_any_local(callee) {
            let vr = self.var_ref(callee);
            return format!("pv_call_val({vr}, {an}, {av})");
        }
        if self.fn_names.contains(callee) {
            return format!("prpl_fn_{callee}(NULL, {an}, {av})");
        }
        if callee == "print" {
            return format!("(pv_print_args({an}, {av}), pv_null())");
        }
        if is_known_c11_builtin(callee) {
            return format!("pv_invoke_{callee}(&(pv_builtin_args){{{an}, {av}, {line}}})");
        }
        self.errors.push(format!(
            "unsupported native C11 call '{callee}' (no runtime implementation)"
        ));
        "pv_null()".to_owned()
    }

    fn emit_min_max2(
        &mut self,
        out: &mut String,
        pad: &str,
        callee: &str,
        args: &[PirExpr],
    ) -> Option<String> {
        if (callee != "min" && callee != "max")
            || self.is_any_local(callee)
            || self.fn_names.contains(callee)
        {
            return None;
        }
        let [PirExpr::List { items, .. }] = args else {
            return None;
        };
        let [(false, a), (false, b)] = items.as_slice() else {
            return None;
        };
        let ea = self.emit_first(out, pad, a, std::slice::from_ref(b));
        let eb = self.emit_expr(out, b, pad);
        Some(format!("pv_{callee}2({ea}, {eb})"))
    }

    fn emit_intrinsic(&self, callee: &str, args: &[PirExpr], line: usize) -> Option<String> {
        if callee == prpl_check::test_tiers::IO_GUARD
            && let [PirExpr::Text(message)] = args
        {
            return Some(format!(
                "(prpl_fault(PRPL_CODE_F007, \"{}\", {line}), pv_null())",
                escape_c_str(message)
            ));
        }
        if callee == "sizeof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && self.module.records.contains_key(tname)
        {
            return Some(format!("pv_int((int64_t)sizeof(prpl_rec_{tname}))"));
        }
        if callee == "offsetof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && let Some(PirExpr::Text(fname)) = args.get(1)
            && let Some(schema) = self.module.records.get(tname)
            && let Some(idx) = schema.fields.iter().position(|f| f.name == *fname)
        {
            let fname = super::member_name(super::needs_member_names(schema), idx, fname);
            return Some(format!(
                "pv_int((int64_t)offsetof(prpl_rec_{tname}, {fname}))"
            ));
        }
        None
    }

    fn emit_extern_call(
        &mut self,
        out: &mut String,
        pad: &str,
        ex: &prpl_pir::PirExternFn,
        args: &[PirExpr],
    ) -> String {
        let mut ex_args = Vec::with_capacity(args.len());
        for (arg, (_, ty)) in args.iter().zip(ex.params.iter()) {
            // C leaves argument order unspecified. Sequence PRPL effects before conversion.
            let value = self.emit_expr(out, arg, pad);
            let v = self.fresh("extern_arg");
            let _ = writeln!(out, "{pad}prpl_val_t {v} = {value};");
            ex_args.push(match ty {
                Ty::Float => {
                    format!("(({v}).tag == PV_FLOAT ? ({v}).as.f : (double)({v}).as.i)")
                }
                Ty::Bool => format!("pv_truthy({v})"),
                Ty::Text => format!("pv_to_str({v})"),
                _ => format!("({v}).as.i"),
            });
        }
        let call = format!("{}({})", ex.name, ex_args.join(", "));
        match ex.ret {
            Ty::Float => format!("pv_float({call})"),
            Ty::Bool => format!("pv_bool({call})"),
            Ty::Text => format!("pv_text({call})"),
            Ty::Void => format!("({call}, pv_null())"),
            _ => format!("pv_int({call})"),
        }
    }

    fn emit_native_method_special(
        &mut self,
        mname: &str,
        method: &str,
        an: &str,
        av: &str,
        argc: usize,
        line: usize,
    ) -> Option<String> {
        match (mname, method, argc) {
            ("math", _, _) => Some(super::math::scalar(method, an, av, line)),
            ("stats", _, _) if prpl_stdlib::inference::arity(method).is_some() => Some(format!(
                "pv_std_inference(\"{method}\", {an}, {av}, {line})"
            )),
            ("http", "route", 3) => {
                self.uses_routes = true;
                Some(format!(
                    "prpl_route_lookup(prpl_routers, sizeof(prpl_routers)/sizeof(*prpl_routers)-1, {av})"
                ))
            }
            ("board", "get", 2) => Some(format!("pv_indexed_get({av}[0], {av}[1])")),
            ("csv", "write", _) => Some(format!("pv_std_csv_write({an}, {av})")),
            _ => None,
        }
    }

    fn emit_native_method(
        &mut self,
        out: &mut String,
        pad: &str,
        mname: &str,
        method: &str,
        args: &[PirExpr],
        line: usize,
    ) -> String {
        if (mname, method) == ("frame", "group_fixed") {
            self.cap_width = self.cap_width.max(prpl_constants::FRAME_GROUP_LANES);
        }
        if mname == "frame" && prpl_stdlib::frame::arity(method) != Some(args.len()) {
            self.errors.push(prpl_diag::native::FRAME_SCHEMA.to_owned());
            return "pv_null()".into();
        }
        if (mname, method) == ("http", "Router") {
            if let Some(value) = self.compile_routes(args) {
                return value;
            }
            self.errors
                .push(prpl_diag::expressions::ROUTER_RULES.to_owned());
            return "pv_null()".into();
        }
        let (an, av) = self.emit_arg_list(out, pad, args);
        if let Some(special) =
            self.emit_native_method_special(mname, method, &an, &av, args.len(), line)
        {
            return special;
        }
        if (mname, method) == ("http", "serve")
            && let Some(schema) = self.http_schema(out, pad, args)
        {
            return format!("prpl_serve_args({an}, {av}, {schema})");
        }
        self.uses_data |= mname == "data";
        let line_arg = if super::data::LINE_ARG_MODS.contains(&mname) {
            format!(", {line}")
        } else {
            String::new()
        };
        self.format_std_call(mname, method, &an, &av, &line_arg)
    }

    fn emit_method_call(
        &mut self,
        out: &mut String,
        pad: &str,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
        line: usize,
    ) -> String {
        if let PirExpr::Var(mname, _) = receiver
            && !self.is_any_local(mname)
        {
            let mname = mname.strip_prefix("std/").unwrap_or(mname);
            if mname == "mem" && method == "limit" && args.len() >= 2 {
                return self.emit_mem_limit_call(out, pad, &args[0], &args[1]);
            }
            if mname == "gpu" && matches!(method, "run" | "dispatch") {
                return emit_gpu_run(self, out, pad, args, method == "dispatch", line);
            }
            if let Some(methods) = native_module_methods(mname) {
                if !super::helpers::is_supported_native_method(mname, method, methods) {
                    self.errors
                        .push(format!("unsupported native C11 call '{mname}.{method}'"));
                    return "pv_null()".to_owned();
                }
                return self.emit_native_method(out, pad, mname, method, args, line);
            }
        }
        if let PirExpr::Var(ename, _) = receiver
            && self.module.enums.contains_key(ename)
        {
            let (an, av) = self.emit_arg_list(out, pad, args);
            return format!(
                "pv_enum_new(\"{}\", \"{}\", {an}, {av})",
                escape_c_str(ename),
                escape_c_str(method)
            );
        }
        let rv = self.emit_first(out, pad, receiver, args);
        let (an, av) = self.emit_arg_list(out, pad, args);
        let handler = |family| {
            if prpl_stdlib::catalog::core_type_members(family)
                .iter()
                .any(|entry| entry.is_method && entry.name == method)
            {
                format!("pv_member_{family}_{method}")
            } else {
                "NULL".into()
            }
        };
        format!(
            "pv_method(&(pv_method_args){{{rv}, {an}, {av}, {line}}}, \"{}\", {}, {})",
            escape_c_str(method),
            handler("list"),
            handler("text")
        )
    }

    fn emit_mem_limit_call(
        &mut self,
        out: &mut String,
        pad: &str,
        limit_expr: &PirExpr,
        body_fn_expr: &PirExpr,
    ) -> String {
        let lv = self.emit_expr(out, limit_expr, pad);
        let scope = self.fresh("lsc");
        let budget = self.fresh("lbd");
        let ceiling = self.fresh("lcl");
        let mres = self.fresh("mres");
        let _ = writeln!(out, "{pad}prpl_scope {scope};");
        let _ = writeln!(out, "{pad}prpl_mem_budget_t {budget};");
        let _ = writeln!(
            out,
            "{pad}int64_t {ceiling} = prpl_limit_enter(&{scope}, &{budget}, {lv});"
        );
        let fv = self.emit_expr(out, body_fn_expr, pad);
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {mres} = prpl_limit_finish(&{scope}, &{budget}, {ceiling}, {fv});"
        );
        mres
    }

    fn emit_or_else(
        &mut self,
        out: &mut String,
        pad: &str,
        left: &PirExpr,
        fallback: &PirExpr,
        action: &PirOrAction,
    ) -> String {
        let lv = self.emit_expr(out, left, pad);
        let res = self.fresh("orv");
        let _ = writeln!(out, "{pad}prpl_val_t {res} = {lv};");
        let _ = writeln!(out, "{pad}if (pv_is_fail({res})) {{");
        let ip = format!("{pad}    ");
        match action {
            PirOrAction::Default => {
                let fv = self.emit_expr(out, fallback, &ip);
                let _ = writeln!(out, "{ip}{res} = {fv};");
            }
            PirOrAction::Return(opt) => {
                let rv = opt
                    .as_ref()
                    .map_or_else(|| res.clone(), |e| self.emit_expr(out, e, &ip));
                if self.return_target == super::ReturnTarget::Entry {
                    let _ = writeln!(out, "{ip}(void)({rv});");
                    self.emit_active_defers_unwind(out, &ip);
                    let _ = writeln!(out, "{ip}return 0;");
                } else {
                    let rtmp = self.fresh("orret");
                    let _ = writeln!(out, "{ip}prpl_val_t {rtmp} = {rv};");
                    self.emit_active_defers_unwind(out, &ip);
                    let _ = writeln!(out, "{ip}g_prpl_call_depth = _prpl_cd;");
                    let _ = writeln!(out, "{ip}return {rtmp};");
                }
            }
            PirOrAction::Exit(opt) => {
                let mv = opt
                    .as_ref()
                    .map_or_else(|| res.clone(), |e| self.emit_expr(out, e, &ip));
                self.emit_active_defers_unwind(out, &ip);
                let _ = writeln!(out, "{ip}fprintf(stderr, \"%s\\n\", pv_to_str({mv}));");
                let _ = writeln!(out, "{ip}exit(1);");
            }
            PirOrAction::Skip => self.emit_loop_jump(out, &ip, "continue"),
            PirOrAction::Stop => self.emit_loop_jump(out, &ip, "break"),
        }
        let _ = writeln!(out, "{pad}}}");
        res
    }

    fn emit_is(
        &mut self,
        out: &mut String,
        pad: &str,
        inner: &PirExpr,
        target: &PirIsTarget,
    ) -> String {
        let iv = self.emit_expr(out, inner, pad);
        let tmp = self.fresh("isv");
        let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {iv};");
        match target {
            PirIsTarget::Null => format!("pv_bool({tmp}.tag == PV_NULL)"),
            PirIsTarget::Named { path, .. } => match path.as_slice() {
                [single] => match single.as_str() {
                    prpl_constants::types::LIST => format!("pv_bool({tmp}.tag == PV_LIST)"),
                    prpl_constants::types::RECORD => format!("pv_bool({tmp}.tag == PV_REC)"),
                    prpl_constants::types::UINT64 => format!("pv_bool(pv_is_uint64({tmp}))"),
                    "int" => format!("pv_bool({tmp}.tag == PV_INT)"),
                    "float" => format!("pv_bool({tmp}.tag == PV_FLOAT)"),
                    "decimal" | "Decimal" => format!("pv_bool({tmp}.tag == PV_DECIMAL)"),
                    "bool" => format!("pv_bool({tmp}.tag == PV_BOOL)"),
                    "text" => format!("pv_bool({tmp}.tag == PV_TEXT)"),
                    other if self.module.records.contains_key(other) => {
                        super::stmt::record_guard(&self.module.records[other], &tmp)
                    }
                    other => format!(
                        "pv_bool(({tmp}.tag == PV_ERR && strcmp({tmp}.as.err->kind, \"{}\") == 0) || ({tmp}.tag == PV_ENUM && strcmp({tmp}.as.en->enum_name, \"{}\") == 0))",
                        escape_c_str(other),
                        escape_c_str(other)
                    ),
                },
                [ename, variant] => format!(
                    "pv_bool({tmp}.tag == PV_ENUM && strcmp({tmp}.as.en->enum_name, \"{}\") == 0 && strcmp({tmp}.as.en->variant, \"{}\") == 0)",
                    escape_c_str(ename),
                    escape_c_str(variant)
                ),
                _ => "pv_bool(false)".to_owned(),
            },
        }
    }

    fn emit_lambda(
        &mut self,
        out: &mut String,
        pad: &str,
        params: &[(String, Ty)],
        body: &[PirStmt],
    ) -> String {
        let lname = self.next_lambda_name();

        // Capture only visible local variables actually referenced by the lambda body.
        let referenced = super::stmt::collect_lambda_refs(body);
        let param_set: BTreeSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
        let captured: Vec<String> = self
            .local_vars
            .iter()
            .flat_map(|s| s.iter())
            .filter(|name| !param_set.contains(*name) && referenced.contains(*name))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let env_expr = if captured.is_empty() {
            "NULL".to_owned()
        } else {
            let env_var = self.fresh("env");
            let _ = writeln!(
                out,
                "{pad}prpl_vrec_t *{env_var} = pv_rec_alloc({});",
                captured.len().max(4)
            );
            for cap in &captured {
                let vr = self.var_ref(cap);
                let _ = writeln!(
                    out,
                    "{pad}pv_rec_set_mut({env_var}, \"{}\", {vr});",
                    escape_c_str(cap)
                );
            }
            env_var
        };

        let mut lam_buf = String::new();
        let _ = writeln!(
            lam_buf,
            "static prpl_val_t {lname}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
        );
        lam_buf.push_str("    (void)_env; (void)_argc; (void)_argv;\n");
        lam_buf.push_str("    size_t _prpl_cd = prpl_call_enter(1);\n");

        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let saved_defers = std::mem::take(&mut self.active_defers);
        self.local_vars = vec![BTreeSet::new()];

        for cap in &captured {
            self.local_vars[0].insert(cap.clone());
            let _ = writeln!(
                lam_buf,
                "    prpl_val_t prpl_v_{cap} = _env ? pv_rec_get_field((prpl_val_t){{ .tag = PV_REC, .as.rec = _env }}, \"{}\") : pv_null();",
                escape_c_str(cap)
            );
            let _ = writeln!(lam_buf, "    (void)prpl_v_{cap};");
        }
        for (idx, (pname, _)) in params.iter().enumerate() {
            self.local_vars[0].insert(pname.clone());
            let _ = writeln!(
                lam_buf,
                "    prpl_val_t prpl_v_{pname} = ({idx} < _argc) ? pv_share(_argv[{idx}]) : pv_null();"
            );
            let _ = writeln!(lam_buf, "    (void)prpl_v_{pname};");
        }
        let saved_result = self.result_array.take();
        let saved_fmark = self.fn_arena_mark.take();
        let saved_loop_scopes = std::mem::take(&mut self.active_loop_scopes);
        self.emit_block(&mut lam_buf, body, 1, true);
        self.active_loop_scopes = saved_loop_scopes;
        self.fn_arena_mark = saved_fmark;
        self.result_array = saved_result;
        lam_buf.push_str("    g_prpl_call_depth = _prpl_cd;\n    return pv_null();\n}\n\n");

        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        self.active_defers = saved_defers;
        self.hoisted_lambdas.push_str(&lam_buf);

        format!("pv_fn({lname}, {env_expr})")
    }
}

const fn scalar_tag(scalar: prpl_syntax::range_guard::Scalar) -> &'static str {
    use prpl_syntax::range_guard::Scalar;
    match scalar {
        Scalar::Int => "PV_INT",
        Scalar::Float => "PV_FLOAT",
        Scalar::Text => "PV_TEXT",
    }
}
