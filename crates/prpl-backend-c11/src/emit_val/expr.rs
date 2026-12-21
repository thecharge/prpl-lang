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
            PirExpr::Text(s) => format!("pv_text(\"{}\")", escape_c_str(s)),
            PirExpr::Var(name, _) => self.emit_variable_value(name),
            _ => return None,
        })
    }

    pub(crate) fn emit_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
        if let Some(atom) = self.emit_atom(expr) {
            return atom;
        }
        match expr {
            PirExpr::ListLen(var) => {
                let vr = self.var_ref(var);
                format!("pv_attr({vr}, \"len\")")
            }
            PirExpr::Field { base, field, .. } => {
                let vr = self.var_ref(base);
                format!("pv_attr({vr}, \"{}\")", escape_c_str(field))
            }
            PirExpr::FieldExpr { base, field, .. } => self.emit_field_value(out, pad, base, field),
            PirExpr::Unary { op, expr: inner } => {
                let iv = self.emit_expr(out, inner, pad);
                match op {
                    UnaryOp::Neg => format!("pv_neg({iv}, 0)"),
                    UnaryOp::Not => format!("pv_bool(!pv_truthy({iv}))"),
                }
            }
            PirExpr::Binary {
                op, left, right, ..
            } => self.emit_binary(out, pad, *op, left, right),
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
            other => self.emit_complex_expr(out, other, pad),
        }
    }

    fn emit_variable_value(&self, name: &str) -> String {
        if self.fn_names.contains(name)
            && !self.is_any_local(name)
            && !self
                .fn_mut_params
                .get(name)
                .is_some_and(|m| m.iter().any(|b| *b))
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
        let bv = self.emit_expr(out, base, pad);
        format!("pv_attr({bv}, \"{}\")", escape_c_str(field))
    }

    fn emit_range_expr(
        &mut self,
        out: &mut String,
        pad: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
    ) -> String {
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let arr = self.fresh("rg");
        let _ = writeln!(out, "{pad}prpl_val_t {arr}[2] = {{ {sv}, {ev} }};");
        let bname = if inclusive { "range_inc" } else { "range" };
        format!("pv_invoke_{bname}(&(pv_builtin_args){{2, {arr}, 0}})")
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
                ..
            } => self.emit_method_call(out, pad, receiver, method, args),
            PirExpr::IndirectCall { callee, args, .. } => {
                let cv = self.emit_expr(out, callee, pad);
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
            PirExpr::Quantity { value, unit } => {
                format!("pv_qty_parse({value:?}, \"{}\")", escape_c_str(unit))
            }
            PirExpr::CheckRecord { expr, ranges, line } => {
                let value = self.emit_expr(out, expr, pad);
                let record = self.fresh("checked_record");
                let _ = writeln!(out, "{pad}prpl_val_t {record} = {value};");
                super::record_ranges::emit(out, pad, &record, ranges, *line);
                record
            }
            PirExpr::CheckRange {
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
                format!("pv_check_range({iv}, {lo}, {hi}, {message}, {line})")
            }
            PirExpr::Lambda { params, body, .. } => self.emit_lambda(out, pad, params, body),
            PirExpr::Spread(inner) => self.emit_expr(out, inner, pad),
            PirExpr::ForExpr(stmt) => self.emit_for_expr(out, pad, stmt),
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
            } => self.emit_range_expr(out, pad, start, end, *inclusive),
            PirExpr::Index { base, index, .. } => {
                let bv = self.emit_expr(out, base, pad);
                let iv = self.emit_expr(out, index, pad);
                format!("pv_index({bv}, {iv}, 0)")
            }
            PirExpr::Slice { base, items, .. } => self.emit_multi_axis_slice(out, pad, base, items),
            other => {
                self.errors
                    .push(format!("unsupported C11 PIR expression: {other:?}"));
                "pv_null()".to_owned()
            }
        }
    }

    fn emit_for_expr(&mut self, out: &mut String, pad: &str, stmt: &PirStmt) -> String {
        if let PirStmt::ForRange {
            start: PirExpr::Int(0),
            end,
            body,
            ..
        } = stmt
            && matches!(body.as_slice(), [PirStmt::Yield(PirExpr::Bool(false))])
        {
            let to = self.emit_expr(out, end, pad);
            return format!("pv_false_range(({to}).as.i)");
        }
        if let PirStmt::ForRange {
            var,
            start,
            end,
            body,
        } = stmt
            && let [PirStmt::Yield(PirExpr::Var(item, _))] = body.as_slice()
            && item == var
        {
            let from = self.emit_expr(out, start, pad);
            let to = self.emit_expr(out, end, pad);
            let range = self.fresh("range");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {range} = pv_int_range(({from}).as.i, ({to}).as.i);"
            );
            return range;
        }
        let res = self.fresh("fres");
        let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_list_new();");
        let prev = self.yield_target.replace(res.clone());
        let indent = pad.len() / 4;
        self.emit_stmt(out, stmt, indent, true);
        self.yield_target = prev;
        let _ = writeln!(out, "{pad}pv_finish_comprehension({res});");
        res
    }

    fn emit_list_lit(&mut self, out: &mut String, pad: &str, items: &[(bool, PirExpr)]) -> String {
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
    ) -> String {
        let bv = self.emit_expr(out, base, pad);
        self.emit_axes_rec(out, pad, &bv, items)
    }

    fn emit_axes_rec(
        &mut self,
        out: &mut String,
        pad: &str,
        cur: &str,
        items: &[PirIndexItem],
    ) -> String {
        let Some((first, rest)) = items.split_first() else {
            return cur.to_owned();
        };
        match first {
            PirIndexItem::Single(idx_e) => {
                let iv = self.emit_expr(out, idx_e, pad);
                let elem = self.fresh("ax");
                let _ = writeln!(out, "{pad}prpl_val_t {elem} = pv_index({cur}, {iv}, 0);");
                self.emit_axes_rec(out, pad, &elem, rest)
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
                    "{pad}prpl_val_t {sl} = pv_slice_step({cur}, {hlo}, {lov}, {hhi}, {hiv}, {hstep}, {stepv}, {inc_s});"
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
                let sub = self.emit_axes_rec(out, &ip, &row_v, rest);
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
    ) -> String {
        if let Some(result) = self.scalar_comparison(op, left, right) {
            return result;
        }
        self.emit_operator(out, pad, op, left, right)
    }

    fn emit_operator(
        &mut self,
        out: &mut String,
        pad: &str,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
    ) -> String {
        if op == BinOp::And {
            let rv = self.fresh("and");
            let lv = self.emit_expr(out, left, pad);
            let _ = writeln!(out, "{pad}prpl_val_t {rv} = pv_bool(false);");
            let _ = writeln!(out, "{pad}if (pv_truthy({lv})) {{");
            let rrhs = self.emit_expr(out, right, &format!("{pad}    "));
            let _ = writeln!(out, "{pad}    {rv} = pv_bool(pv_truthy({rrhs}));");
            let _ = writeln!(out, "{pad}}}");
            return rv;
        }
        if op == BinOp::Or {
            let rv = self.fresh("or");
            let lv = self.emit_expr(out, left, pad);
            let _ = writeln!(out, "{pad}prpl_val_t {rv} = pv_bool(true);");
            let _ = writeln!(out, "{pad}if (!pv_truthy({lv})) {{");
            let rrhs = self.emit_expr(out, right, &format!("{pad}    "));
            let _ = writeln!(out, "{pad}    {rv} = pv_bool(pv_truthy({rrhs}));");
            let _ = writeln!(out, "{pad}}}");
            return rv;
        }
        let lv = self.emit_expr(out, left, pad);
        let rv = self.emit_expr(out, right, pad);
        match op {
            BinOp::Add => format!("pv_add({lv}, {rv}, 0)"),
            BinOp::Sub => format!("pv_sub({lv}, {rv}, 0)"),
            BinOp::Mul => format!("pv_mul({lv}, {rv}, 0)"),
            BinOp::Div => format!("pv_div({lv}, {rv}, 0)"),
            BinOp::Rem => format!("pv_rem({lv}, {rv}, 0)"),
            BinOp::Pow => format!("pv_pow({lv}, {rv}, 0)"),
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
        if let Some(layout) = self.emit_record_layout(callee, args) {
            return layout;
        }
        // Check `mut`-param user functions (pass pointer to local variable for writeback!)
        if let Some(muts) = self.fn_mut_params.get(callee).cloned()
            && muts.iter().any(|b| *b)
        {
            let mut rendered = Vec::with_capacity(args.len());
            for (arg, is_m) in args.iter().zip(muts.iter()) {
                if *is_m && let PirExpr::Var(vname, _) = arg {
                    let vr = self.var_ref(vname);
                    rendered.push(format!("&({vr})"));
                } else {
                    rendered.push(self.emit_expr(out, arg, pad));
                }
            }
            return format!("prpl_fn_{callee}({})", rendered.join(", "));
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
        let ea = self.emit_expr(out, a, pad);
        let eb = self.emit_expr(out, b, pad);
        Some(format!("pv_{callee}2({ea}, {eb})"))
    }

    fn emit_record_layout(&self, callee: &str, args: &[PirExpr]) -> Option<String> {
        if callee == "sizeof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && self.module.records.contains_key(tname)
        {
            return Some(format!("pv_int((int64_t)sizeof(prpl_rec_{tname}))"));
        }
        if callee == "offsetof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && let Some(PirExpr::Text(fname)) = args.get(1)
            && self.module.records.contains_key(tname)
        {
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

    fn emit_native_method(
        &mut self,
        out: &mut String,
        pad: &str,
        mname: &str,
        method: &str,
        args: &[PirExpr],
    ) -> String {
        if mname == "http" && method == "Router" {
            if let Some(value) = self.compile_routes(args) {
                return value;
            }
            self.errors
                .push(prpl_diag::expressions::ROUTER_RULES.to_owned());
            return "pv_null()".into();
        }
        let (an, av) = self.emit_arg_list(out, pad, args);
        if mname == "http" && method == "route" && args.len() == 3 {
            self.uses_routes = true;
            return format!(
                "prpl_route_lookup(prpl_routers, sizeof(prpl_routers)/sizeof(*prpl_routers)-1, {av})"
            );
        }
        if mname == "board" && method == "get" && args.len() == 2 {
            return format!("pv_indexed_get({av}[0], {av}[1])");
        }
        if mname == "http"
            && method == "serve"
            && let Some(schema) = self.http_schema(out, pad, args)
        {
            return format!("prpl_serve_args({an}, {av}, {schema})");
        }
        self.uses_data |= mname == "data";
        let line_arg = if mname == "queue" { ", 0" } else { "" };
        format!("pv_std_{mname}(\"{method}\", {an}, {av}{line_arg})")
    }

    fn emit_method_call(
        &mut self,
        out: &mut String,
        pad: &str,
        receiver: &PirExpr,
        method: &str,
        args: &[PirExpr],
    ) -> String {
        if let PirExpr::Var(mname, _) = receiver
            && !self.is_any_local(mname)
        {
            if mname == "mem" && method == "limit" && args.len() >= 2 {
                return self.emit_mem_limit_call(out, pad, &args[0], &args[1]);
            }
            if mname == "gpu" && method == "run" {
                return emit_gpu_run(self, out, pad, args);
            }
            if let Some(methods) = native_module_methods(mname) {
                if !methods.contains(&method) {
                    self.errors
                        .push(format!("unsupported native C11 call '{mname}.{method}'"));
                    return "pv_null()".to_owned();
                }
                return self.emit_native_method(out, pad, mname, method, args);
            }
        }
        let (an, av) = self.emit_arg_list(out, pad, args);
        if let PirExpr::Var(ename, _) = receiver
            && self.module.enums.contains_key(ename)
        {
            return format!(
                "pv_enum_new(\"{}\", \"{}\", {an}, {av})",
                escape_c_str(ename),
                escape_c_str(method)
            );
        }
        let rv = self.emit_expr(out, receiver, pad);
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
            "pv_method(&(pv_method_args){{{rv}, {an}, {av}, 0}}, \"{}\", {}, {})",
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
        let fv = self.emit_expr(out, body_fn_expr, pad);
        let mres = self.fresh("mres");
        let _ = writeln!(out, "{pad}prpl_val_t {mres} = prpl_limit_call({lv}, {fv});");
        mres
    }

    fn emit_arg_list(&mut self, out: &mut String, pad: &str, args: &[PirExpr]) -> (String, String) {
        if args.is_empty() {
            return ("0".to_owned(), "NULL".to_owned());
        }
        let has_spread = args.iter().any(|a| matches!(a, PirExpr::Spread(_)));
        if has_spread {
            let lv = self.fresh("args");
            let _ = writeln!(out, "{pad}prpl_val_t {lv} = pv_list_new();");
            for a in args {
                match a {
                    PirExpr::Spread(inner) => {
                        let iv = self.emit_expr(out, inner, pad);
                        let _ = writeln!(out, "{pad}pv_list_spread_mut({lv}.as.list, {iv});");
                    }
                    other => {
                        let iv = self.emit_expr(out, other, pad);
                        let _ = writeln!(out, "{pad}pv_list_push_mut({lv}.as.list, {iv});");
                    }
                }
            }
            return (
                format!("(int){lv}.as.list->len"),
                format!("{lv}.as.list->items"),
            );
        }
        let arr = self.fresh("argv");
        let vals: Vec<String> = args.iter().map(|a| self.emit_expr(out, a, pad)).collect();
        let n = vals.len();
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
            vals.join(", ")
        );
        (n.to_string(), arr)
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
                self.emit_active_defers_unwind(out, &ip);
                let _ = writeln!(out, "{ip}return {rv};");
            }
            PirOrAction::Exit(opt) => {
                let mv = opt
                    .as_ref()
                    .map_or_else(|| res.clone(), |e| self.emit_expr(out, e, &ip));
                self.emit_active_defers_unwind(out, &ip);
                let _ = writeln!(out, "{ip}fprintf(stderr, \"%s\\n\", pv_to_str({mv}));");
                let _ = writeln!(out, "{ip}exit(1);");
            }
            PirOrAction::Skip => {
                let _ = writeln!(out, "{ip}continue;");
            }
            PirOrAction::Stop => {
                let _ = writeln!(out, "{ip}break;");
            }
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
                        record_guard(&self.module.records[other], &tmp)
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
        let id = self.lambda_counter;
        self.lambda_counter += 1;
        let lname = format!("prpl_lam_{id}");

        // Capture all currently visible local variables into a closure env record.
        let captured: Vec<String> = self
            .local_vars
            .iter()
            .flat_map(|s| s.iter().cloned())
            .collect();
        let env_var = self.fresh("env");
        let _ = writeln!(out, "{pad}prpl_vrec_t *{env_var} = pv_rec_alloc(4);");
        for cap in &captured {
            let vr = self.var_ref(cap);
            let _ = writeln!(
                out,
                "{pad}pv_rec_set_mut({env_var}, \"{}\", {vr});",
                escape_c_str(cap)
            );
        }

        let mut lam_buf = String::new();
        let _ = writeln!(
            lam_buf,
            "static prpl_val_t {lname}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv) {{"
        );
        lam_buf.push_str("    (void)_env; (void)_argc; (void)_argv;\n");

        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let saved_defers = std::mem::take(&mut self.active_defers);
        self.local_vars = vec![BTreeSet::new()];

        let param_set: BTreeSet<String> = params.iter().map(|(n, _)| n.clone()).collect();
        for cap in &captured {
            if !param_set.contains(cap) {
                self.local_vars[0].insert(cap.clone());
                let _ = writeln!(
                    lam_buf,
                    "    prpl_val_t prpl_v_{cap} = _env ? pv_rec_get_field((prpl_val_t){{ .tag = PV_REC, .as.rec = _env }}, \"{}\") : pv_null();",
                    escape_c_str(cap)
                );
                let _ = writeln!(lam_buf, "    (void)prpl_v_{cap};");
            }
        }
        for (idx, (pname, _)) in params.iter().enumerate() {
            self.local_vars[0].insert(pname.clone());
            let _ = writeln!(
                lam_buf,
                "    prpl_val_t prpl_v_{pname} = ({idx} < _argc) ? pv_share(_argv[{idx}]) : pv_null();"
            );
            let _ = writeln!(lam_buf, "    (void)prpl_v_{pname};");
        }
        self.emit_block(&mut lam_buf, body, 1, true);
        lam_buf.push_str("    return pv_null();\n}\n\n");

        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        self.active_defers = saved_defers;
        self.hoisted_lambdas.push_str(&lam_buf);

        format!("pv_fn({lname}, {env_var})")
    }
}

fn record_guard(schema: &prpl_check::RecordSchema, tmp: &str) -> String {
    let mut tests = vec![format!("{tmp}.tag == PV_REC")];
    for field in &schema.fields {
        use prpl_syntax::ast::GuardScalar;
        let tag = match field.guard_scalar {
            Some(GuardScalar::Text) => "PV_TEXT",
            Some(GuardScalar::Bool) => "PV_BOOL",
            Some(GuardScalar::Int) => "PV_INT",
            Some(GuardScalar::Float) => "PV_FLOAT",
            None => return "pv_bool(false)".into(),
        };
        let value = format!(
            "pv_rec_get_field({tmp}, \"{}\").tag",
            escape_c_str(&field.name)
        );
        tests.push(if field.optional {
            format!("({value} == PV_NULL || {value} == {tag})")
        } else {
            format!("{value} == {tag}")
        });
    }
    format!("pv_bool({})", tests.join(" && "))
}
