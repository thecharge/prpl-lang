//! Statement, loop, defer, pattern-binding, and control-flow lowering for `ValEmitter`.

mod cap_effects;
mod dot_pair;
mod read_kernel;
mod record_sink;
mod reduction;
mod window;

use super::ValEmitter;
use super::helpers::body_retains_loop_alloc;
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::{
    PirExpr, PirIsTarget, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt,
};
use prpl_syntax::ast::AssignOp;
use std::collections::BTreeSet;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
struct BlockCtx<'a> {
    pad: &'a str,
    indent: usize,
    in_fn: bool,
}

fn assignment_operator(op: AssignOp) -> Option<&'static str> {
    match op {
        AssignOp::Set => None,
        AssignOp::Add => Some("pv_add"),
        AssignOp::Sub => Some("pv_sub"),
        AssignOp::Mul => Some("pv_mul"),
        AssignOp::Div => Some("pv_div"),
    }
}

impl ValEmitter<'_> {
    fn emit_exit_stmt(&mut self, out: &mut String, pad: &str, msg: Option<&PirExpr>) {
        if let Some(expr) = msg {
            let value = self.emit_expr(out, expr, pad);
            let _ = writeln!(out, "{pad}fprintf(stderr, \"%s\\n\", pv_to_str({value}));");
        }
        let _ = writeln!(out, "{pad}exit({});", u8::from(msg.is_some()));
    }

    pub(super) fn emit_block(
        &mut self,
        out: &mut String,
        stmts: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        let defers: Vec<&PirExpr> = stmts
            .iter()
            .filter_map(|s| match s {
                PirStmt::Defer(e) => Some(e),
                _ => None,
            })
            .collect();
        if defers.is_empty() {
            if stmts.is_empty() {
                return;
            }
            let ulbl = self.fresh("wu");
            let mut remaining = stmts;
            while let Some((stmt, rest)) = remaining.split_first() {
                if self.emit_dot_pair(out, &pad, remaining) {
                    remaining = &rest[1..];
                } else {
                    remaining = rest;
                    match stmt {
                        PirStmt::Return(opt) => {
                            self.emit_return_with_defers(out, &pad, opt.as_ref(), in_fn);
                        }
                        other => self.emit_stmt(out, other, indent, in_fn),
                    }
                }
                let _ = writeln!(
                    out,
                    "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{pad}if (g_prpl_in_fault) goto {ulbl};\n#endif"
                );
            }
            let _ = writeln!(
                out,
                "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ulbl}: (void)0;\n#endif"
            );
            return;
        }

        let uf = self.fresh("uf");
        let ulbl = self.fresh("wu");
        let _ = writeln!(out, "{pad}prpl_unwind_frame_t {uf};");
        let _ = writeln!(out, "{pad}memset(&{uf}, 0, sizeof({uf}));");
        let _ = writeln!(out, "{pad}{uf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}g_prpl_unwind = &{uf};");
        let _ = writeln!(out, "{pad}if (setjmp({uf}.jb) == 0) {{");
        let ip = format!("{pad}    ");
        let owned_defers: Vec<PirExpr> = defers.iter().map(|e| (*e).clone()).collect();
        self.active_defers.push((uf.clone(), owned_defers));
        let mut defer_bit = 0usize;
        for stmt in stmts {
            match stmt {
                PirStmt::Defer(_) => {
                    let _ = writeln!(out, "{ip}{uf}.defer_mask |= (1ULL << {defer_bit}U);");
                    defer_bit += 1;
                }
                PirStmt::Return(opt) => {
                    self.emit_return_with_defers(out, &ip, opt.as_ref(), in_fn);
                }
                other => self.emit_stmt(out, other, indent + 1, in_fn),
            }
            let _ = writeln!(
                out,
                "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ip}if (g_prpl_in_fault) goto {ulbl};\n#endif"
            );
        }
        self.active_defers.pop();
        let _ = writeln!(out, "{pad}}}");
        let _ = writeln!(
            out,
            "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{ulbl}: (void)0;\n#endif"
        );
        let _ = writeln!(out, "{pad}g_prpl_unwind = {uf}.prev;");
        self.emit_defer_mask_unwind(out, &pad, &uf, &defers);
        let _ = writeln!(out, "{pad}if (g_prpl_in_fault) prpl_rethrow_fault();");
    }

    pub(super) fn emit_defer_mask_unwind(
        &mut self,
        out: &mut String,
        pad: &str,
        uf: &str,
        defers: &[&PirExpr],
    ) {
        let saved = self.fresh("df");
        let bitv = self.fresh("db");
        let _ = writeln!(out, "{pad}bool {saved} = g_prpl_in_fault;");
        let _ = writeln!(out, "{pad}g_prpl_in_fault = false;");
        let _ = writeln!(out, "{pad}for (int {bitv} = 63; {bitv} >= 0; --{bitv}) {{");
        let _ = writeln!(
            out,
            "{pad}    if (({uf}.defer_mask & (1ULL << (unsigned){bitv})) != 0ULL) {{"
        );
        let _ = writeln!(
            out,
            "{pad}        {uf}.defer_mask &= ~(1ULL << (unsigned){bitv});"
        );
        let _ = writeln!(out, "{pad}        switch ({bitv}) {{");
        let apad = format!("{pad}                ");
        for (idx, dexpr) in defers.iter().enumerate() {
            let _ = writeln!(out, "{pad}            case {idx}: {{");
            self.emit_defer_action(out, dexpr, &apad);
            let _ = writeln!(out, "{pad}                break;\n{pad}            }}");
        }
        let _ = writeln!(
            out,
            "{pad}            default: break;\n{pad}        }}\n{pad}    }}\n{pad}}}\n{pad}g_prpl_in_fault = {saved};"
        );
    }

    pub(crate) fn emit_defer_action(&mut self, out: &mut String, expr: &PirExpr, pad: &str) {
        if let PirExpr::Call { callee, args, .. } = expr
            && callee == "print"
        {
            if args.is_empty() {
                let _ = writeln!(out, "{pad}printf(\"\\n\");");
            } else {
                let arr = self.fresh("dp");
                let vals: Vec<String> = args.iter().map(|a| self.emit_expr(out, a, pad)).collect();
                let n = vals.len();
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
                    vals.join(", ")
                );
                let _ = writeln!(out, "{pad}pv_print_parts({n}, {arr});");
            }
            return;
        }
        let v = self.emit_expr(out, expr, pad);
        let _ = writeln!(out, "{pad}(void)({v});");
    }

    pub(crate) fn emit_stmt(
        &mut self,
        out: &mut String,
        stmt: &PirStmt,
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        match stmt {
            PirStmt::Let { name, ty, value } => self.emit_let(out, &pad, name, ty, value),
            PirStmt::LetPattern { pattern, value, .. } => {
                let rv = self.emit_expr(out, value, &pad);
                let tmp = self.fresh("pat");
                let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {rv};");
                self.emit_bind_pattern(out, &pad, pattern, &tmp);
            }
            PirStmt::LoadCsv {
                var_name,
                record_name,
                path,
                exit_msg,
            } => self.emit_load_csv(out, &pad, var_name, record_name, path, exit_msg),
            PirStmt::Assign { name, op, value } => self.emit_assign(out, &pad, name, *op, value),
            PirStmt::AssignTarget { target, op, value } => {
                self.emit_assign_target(out, &pad, target, *op, value);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.emit_if(
                out,
                BlockCtx {
                    pad: &pad,
                    indent,
                    in_fn,
                },
                cond,
                then_body,
                else_body,
            ),
            PirStmt::ForRange { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::MemLimit { .. } => self.emit_loop_stmt(out, stmt, indent, in_fn),
            PirStmt::Skip => {
                let _ = writeln!(out, "{pad}continue;");
            }
            PirStmt::Stop => {
                let _ = writeln!(out, "{pad}break;");
            }
            PirStmt::Print(parts) => self.emit_print_stmt(out, &pad, parts),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => {
                let cv = self.emit_expr(out, cond, &pad);
                let _ = writeln!(
                    out,
                    "{pad}if (!pv_truthy({cv})) prpl_fault(PRPL_CODE_F001, PRPL_MSG_ASSERT_FAILED_PREFIX \"{}\", {line});",
                    escape_c_str(message)
                );
            }
            PirStmt::Exit(msg) => self.emit_exit_stmt(out, &pad, msg.as_ref()),
            PirStmt::Expr(e) => self.emit_discarded(out, &pad, e),
            PirStmt::Yield(e) => self.emit_yield(out, &pad, e),
            PirStmt::Defer(_) | PirStmt::Return(_) => {}
        }
    }

    fn emit_discarded(&mut self, out: &mut String, pad: &str, e: &PirExpr) {
        if self.emit_record_sink(out, pad, e) {
            return;
        }
        let v = self.emit_expr(out, e, pad);
        let tmp = self.fresh("ex");
        let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {v};");
        let _ = writeln!(
            out,
            "{pad}if ({tmp}.tag == PV_STREAM && {tmp}.as.stream) {{ prpl_val_t _ig; while (pv_stream_next({tmp}.as.stream, &_ig)) {{}} }}"
        );
    }

    fn emit_yield(&mut self, out: &mut String, pad: &str, e: &PirExpr) {
        if let Some(target) = self.yield_target.clone() {
            let yv = self.emit_expr(out, e, pad);
            let _ = writeln!(out, "{pad}pv_list_push_mut({target}.as.list, {yv});");
        }
    }

    fn emit_load_csv(
        &mut self,
        out: &mut String,
        pad: &str,
        var_name: &str,
        record_name: &str,
        path: &str,
        exit_msg: &str,
    ) {
        self.declare_var(var_name);
        let source = format!("pv_read_table(\"{}\")", escape_c_str(path));
        let checked = crate::emit_val_ext::schema_call(self, &source, &format!("{record_name}[]"));
        let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{var_name} = {checked};");
        let _ = writeln!(
            out,
            "{pad}if (prpl_v_{var_name}.tag == PV_ERR) {{ fprintf(stderr, \"%s\\n\", \"{}\"); exit(1); }}",
            escape_c_str(exit_msg)
        );
    }

    fn emit_print_stmt(&mut self, out: &mut String, pad: &str, parts: &[PirPrintPart]) {
        let (n, array) = self.emit_print_parts(out, pad, parts);
        let _ = writeln!(out, "{pad}pv_print_parts({n}, {array});");
    }

    pub(super) fn emit_print_parts(
        &mut self,
        out: &mut String,
        pad: &str,
        parts: &[PirPrintPart],
    ) -> (usize, String) {
        if parts.is_empty() {
            return (0, "NULL".to_owned());
        }
        let arr = self.fresh("pr");
        let mut elems = Vec::with_capacity(parts.len());
        for p in parts {
            match p {
                PirPrintPart::Lit(s) => elems.push(format!("pv_text(\"{}\")", escape_c_str(s))),
                PirPrintPart::Expr(e, _) => elems.push(self.emit_expr(out, e, pad)),
            }
        }
        let n = elems.len();
        let _ = writeln!(
            out,
            "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
            elems.join(", ")
        );
        (n, arr)
    }

    fn emit_binding_value(&mut self, out: &mut String, pad: &str, value: &PirExpr) -> String {
        let rv = self.emit_expr(out, value, pad);
        match value {
            PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::ForExpr(_)
            | PirExpr::Bool(_)
            | PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Binary { ty: Ty::Bool, .. } => rv,
            _ => format!("pv_bind({rv})"),
        }
    }

    fn emit_let(&mut self, out: &mut String, pad: &str, name: &str, ty: &Ty, value: &PirExpr) {
        let rv = self.emit_binding_value(out, pad, value);
        if let Some(pfx) = self.frame_prefix.clone() {
            self.declare_var(name);
            let _ = writeln!(out, "{pad}{pfx}prpl_v_{name} = {rv};");
            return;
        }
        let needs_decl = !self.is_declared_in_cur_scope(name);
        self.declare_var(name);
        if needs_decl {
            let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{name} = {rv};");
        } else {
            let _ = writeln!(out, "{pad}prpl_v_{name} = {rv};");
        }
        // Apply record schema defaults when `let u: User = { ... }`
        if let Ty::Record(rname) = ty
            && let Some(schema) = self.module.records.get(rname)
        {
            let _ = writeln!(
                out,
                "{pad}if (prpl_v_{name}.tag == PV_REC && prpl_v_{name}.as.rec) {{"
            );
            for f in &schema.fields {
                if let Some(value) = crate::emit_val_ext::field_default(f) {
                    let key = escape_c_str(&f.name);
                    let _ = writeln!(
                        out,
                        "{pad}    if (pv_rec_get_field(prpl_v_{name}, \"{key}\").tag == PV_NULL) pv_rec_set_mut(prpl_v_{name}.as.rec, \"{key}\", {value});"
                    );
                }
            }
            let _ = writeln!(out, "{pad}}}");
        }
        let _ = writeln!(out, "{pad}(void)prpl_v_{name};");
    }

    fn emit_bind_pattern(&mut self, out: &mut String, pad: &str, pat: &PirPattern, src_var: &str) {
        match pat {
            PirPattern::Ident(n) if n != "_" => {
                let needs_decl = !self.is_declared_in_cur_scope(n);
                self.declare_var(n);
                if needs_decl {
                    let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{n} = pv_clone({src_var});");
                } else {
                    let _ = writeln!(out, "{pad}prpl_v_{n} = pv_clone({src_var});");
                }
                let _ = writeln!(out, "{pad}(void)prpl_v_{n};");
            }
            PirPattern::Ident(_) => {}
            PirPattern::Record(fields) => self.emit_bind_rec_pattern(out, pad, fields, src_var),
            PirPattern::List(items) => self.emit_bind_list_pattern(out, pad, items, src_var),
        }
    }

    fn emit_bind_rec_pattern(
        &mut self,
        out: &mut String,
        pad: &str,
        fields: &[PirRecPatField],
        src_var: &str,
    ) {
        let mut seen_keys = Vec::new();
        for f in fields {
            match f {
                PirRecPatField::Field { name, pat, default } => {
                    seen_keys.push(name.clone());
                    let fv = self.fresh("rf");
                    let _ = writeln!(
                        out,
                        "{pad}prpl_val_t {fv} = pv_rec_get_field({src_var}, \"{}\");",
                        escape_c_str(name)
                    );
                    let _ = writeln!(out, "{pad}(void){fv};");
                    if let Some(def_e) = default {
                        let _ = writeln!(out, "{pad}if ({fv}.tag == PV_NULL) {{");
                        let dv = self.emit_expr(out, def_e, &format!("{pad}    "));
                        let _ = writeln!(out, "{pad}    {fv} = {dv};");
                        let _ = writeln!(out, "{pad}}}");
                    }
                    self.emit_bind_pattern(out, pad, pat, &fv);
                }
                PirRecPatField::Rest(rname) if rname != "_" => {
                    let n = seen_keys.len();
                    if n > 0 {
                        let sk = self.fresh("skip");
                        let list = seen_keys
                            .iter()
                            .map(|k| format!("\"{}\"", escape_c_str(k)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let _ = writeln!(out, "{pad}const char *{sk}[{n}] = {{ {list} }};");
                        let rv = self.fresh("rest");
                        let _ = writeln!(
                            out,
                            "{pad}prpl_val_t {rv} = pv_rec_rest({src_var}, {n}, {sk});"
                        );
                        self.emit_bind_pattern(out, pad, &PirPattern::Ident(rname.clone()), &rv);
                    } else {
                        self.emit_bind_pattern(
                            out,
                            pad,
                            &PirPattern::Ident(rname.clone()),
                            src_var,
                        );
                    }
                }
                PirRecPatField::Rest(_) => {}
            }
        }
    }

    fn emit_bind_list_pattern(
        &mut self,
        out: &mut String,
        pad: &str,
        items: &[PirListPatItem],
        src_var: &str,
    ) {
        if let Some(rpos) = items
            .iter()
            .position(|it| matches!(it, PirListPatItem::Rest(_)))
        {
            let suffix_len = items.len() - rpos - 1;
            for (i, item) in items[..rpos].iter().enumerate() {
                self.emit_bind_list_item(out, pad, item, src_var, &format!("{i}"));
            }
            if let PirListPatItem::Rest(rname) = &items[rpos]
                && rname != "_"
            {
                let rv = self.fresh("lrest");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {rv} = pv_list_rest_mid({src_var}, {rpos}, {suffix_len});"
                );
                self.emit_bind_pattern(out, pad, &PirPattern::Ident(rname.clone()), &rv);
            }
            for (j, item) in items[rpos + 1..].iter().enumerate() {
                let off = suffix_len - j;
                let idx_expr = format!(
                    "({src_var}.tag == PV_LIST && {src_var}.as.list ? ({src_var}.as.list->len - {off}) : -1)"
                );
                self.emit_bind_list_item(out, pad, item, src_var, &idx_expr);
            }
        } else {
            for (i, item) in items.iter().enumerate() {
                self.emit_bind_list_item(out, pad, item, src_var, &format!("{i}"));
            }
        }
    }

    fn emit_bind_list_item(
        &mut self,
        out: &mut String,
        pad: &str,
        item: &PirListPatItem,
        src_var: &str,
        idx_c: &str,
    ) {
        if let PirListPatItem::Item { pat, default } = item {
            let iv = self.fresh("li");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {iv} = pv_list_get_opt({src_var}, {idx_c});"
            );
            let _ = writeln!(out, "{pad}(void){iv};");
            if let Some(def_e) = default {
                let _ = writeln!(out, "{pad}if ({iv}.tag == PV_NULL) {{");
                let dv = self.emit_expr(out, def_e, &format!("{pad}    "));
                let _ = writeln!(out, "{pad}    {iv} = {dv};");
                let _ = writeln!(out, "{pad}}}");
            }
            self.emit_bind_pattern(out, pad, pat, &iv);
        }
    }

    fn emit_assign(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
    ) {
        let lhs = self.var_ref(name);
        if matches!(op, AssignOp::Set) {
            if let PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            } = value
                && method == "push"
                && let PirExpr::Var(base, Ty::List(_)) = receiver.as_ref()
                && base == name
                && let [item] = args.as_slice()
                && !matches!(item, PirExpr::Spread(_))
            {
                let item = self.emit_expr(out, item, pad);
                let _ = writeln!(out, "{pad}pv_self_push(&({lhs}), {item});");
            } else {
                let rv = self.emit_binding_value(out, pad, value);
                let _ = writeln!(out, "{pad}{lhs} = {rv};");
            }
            return;
        }
        let rv = self.emit_expr(out, value, pad);
        if let Some(func) = assignment_operator(op) {
            let _ = writeln!(out, "{pad}{lhs} = {func}({lhs}, {rv}, 0);");
        }
    }

    fn emit_assign_target(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        op: AssignOp,
        value: &PirExpr,
    ) {
        let rv = self.emit_expr(out, value, pad);
        if let PirExpr::Index { base, index, .. } = target
            && let PirExpr::Var(bname, _) = base.as_ref()
        {
            let rhs = self.fresh("rhs");
            let _ = writeln!(out, "{pad}prpl_val_t {rhs} = {rv};");
            let iv = self.emit_expr(out, index, pad);
            let lhs = self.var_ref(bname);
            let index = self.fresh("index");
            let _ = writeln!(out, "{pad}prpl_val_t {index} = {iv};");
            if let Some(func) = assignment_operator(op) {
                let _ = writeln!(
                    out,
                    "{pad}{rhs} = {func}(pv_index({lhs}, {index}, 0), {rhs}, 0);"
                );
            }
            let _ = writeln!(out, "{pad}{lhs} = pv_set_index({lhs}, {index}, {rhs}, 0);");
        }
    }

    fn emit_if(
        &mut self,
        out: &mut String,
        ctx: BlockCtx<'_>,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
    ) {
        let BlockCtx { pad, indent, in_fn } = ctx;
        let cv = self.emit_expr(out, cond, pad);
        let _ = writeln!(out, "{pad}if (pv_truthy({cv})) {{");
        self.local_vars.push(BTreeSet::new());
        if let PirExpr::Is {
            expr: inner,
            target: PirIsTarget::Named { bindings, .. },
        } = cond
            && !bindings.is_empty()
        {
            let iv = self.emit_expr(out, inner, &format!("{pad}    "));
            for (bi, bname) in bindings.iter().enumerate() {
                if bname != "_" {
                    self.declare_var(bname);
                    let _ = writeln!(
                        out,
                        "{pad}    prpl_val_t prpl_v_{bname} = ({iv}.tag == PV_ENUM && {iv}.as.en->fields && {bi} < {iv}.as.en->fields->len) ? {iv}.as.en->fields->items[{bi}] : pv_null();"
                    );
                    let _ = writeln!(out, "{pad}    (void)prpl_v_{bname};");
                }
            }
        }
        self.emit_block(out, then_body, indent + 1, in_fn);
        self.local_vars.pop();
        if else_body.is_empty() {
            let _ = writeln!(out, "{pad}}}");
        } else {
            let _ = writeln!(out, "{pad}}} else {{");
            self.local_vars.push(BTreeSet::new());
            self.emit_block(out, else_body, indent + 1, in_fn);
            self.local_vars.pop();
            let _ = writeln!(out, "{pad}}}");
        }
    }
}

mod loops;

#[test]
fn assignment_helpers_distinguish_replacement_and_arithmetic() {
    for (op, expected) in [
        (AssignOp::Set, None),
        (AssignOp::Add, Some("pv_add")),
        (AssignOp::Sub, Some("pv_sub")),
        (AssignOp::Mul, Some("pv_mul")),
        (AssignOp::Div, Some("pv_div")),
    ] {
        assert_eq!(assignment_operator(op), expected);
    }
}
