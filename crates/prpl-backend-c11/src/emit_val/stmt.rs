//! Statement, loop, defer, pattern-binding, and control-flow lowering for `ValEmitter`.

mod cap_effects;
mod dot_pair;
mod nested;
use nested::StoreCheck;
mod read_kernel;
mod record_sink;
mod reduction;
mod rewind;
pub(super) use rewind::{collect_lambda_refs, is_std_mem_limit, record_guard};
mod window;

use super::helpers::body_retains_loop_alloc;
use super::{Cleanup, ValEmitter};
use crate::escape_c_str;
use prpl_check::Ty;
use prpl_pir::{
    PirExpr, PirIsTarget, PirListPatItem, PirPattern, PirPrintPart, PirRecPatField, PirStmt,
};
use prpl_syntax::ast::AssignOp;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

#[derive(Clone, Copy)]
struct BlockCtx<'a> {
    pad: &'a str,
    indent: usize,
    in_fn: bool,
}

#[derive(Default)]
struct Axes {
    names: std::collections::BTreeMap<String, usize>,
    sizes: Vec<String>,
}

pub(super) struct ArrayGuard {
    slots: Vec<String>,
    line: usize,
}

impl Axes {
    fn register(&mut self, layout: &prpl_pir::array::PirArray) -> ArrayGuard {
        self.dimensions(&layout.shape, layout.line)
    }

    fn dimensions(&mut self, shape: &[prpl_syntax::ast::ArrayDim], line: usize) -> ArrayGuard {
        use prpl_syntax::ast::ArrayDim;
        let mut slots = Vec::new();
        for dim in shape {
            let i = self.sizes.len();
            let slot = match dim {
                ArrayDim::Named(name) if name != "_" => {
                    *self.names.entry(name.clone()).or_insert(i)
                }
                _ => i,
            };
            slots.push(slot.to_string());
            if slot == i {
                self.sizes.push(match dim {
                    ArrayDim::Fixed(n) => n.to_string(),
                    ArrayDim::Named(_) => "-1".to_owned(),
                });
            }
        }
        ArrayGuard { slots, line }
    }
}

impl ArrayGuard {
    pub(super) fn check(&self, value: &str, sizes: &str) -> String {
        format!(
            "pv_checked_array({value}, {sizes}, (const int[]){{{}}}, {}, {})",
            self.slots.join(","),
            self.slots.len(),
            self.line
        )
    }
}

pub(crate) fn array_matches(value: &str, shape: &[prpl_syntax::ast::ArrayDim]) -> String {
    let mut axes = Axes::default();
    let guard = axes.dimensions(shape, 0);
    format!(
        "pv_match_axes({value}, (int64_t[]){{{}}}, (const int[]){{{}}}, 0, {})",
        axes.sizes.join(","),
        guard.slots.join(","),
        shape.len()
    )
}

fn checked_array(value: &str, layout: &prpl_pir::array::PirArray) -> String {
    let mut axes = Axes::default();
    let guard = axes.register(layout);
    guard.check(value, &format!("(int64_t[]){{{}}}", axes.sizes.join(",")))
}

impl ValEmitter<'_> {
    pub(super) fn emit_array_signature(
        &mut self,
        out: &mut String,
        f: &prpl_pir::PirFn,
    ) -> BTreeMap<usize, String> {
        let mut axes = Axes::default();
        let mut checks = BTreeMap::new();
        for (index, layout) in &f.arrays.params {
            let var = self.var_ref(&f.params[*index].0);
            let value = axes.register(layout).check(&var, "_prpl_axes");
            checks.insert(*index, format!("    {var} = {value};\n"));
        }
        self.result_array = f.arrays.result.as_ref().map(|layout| axes.register(layout));
        if !axes.sizes.is_empty() {
            let _ = writeln!(
                out,
                "    int64_t _prpl_axes[] = {{{}}};",
                axes.sizes.join(",")
            );
        }
        checks
    }
}

// Consume a binding only when evaluating the other argument cannot rebind it.
fn set_item_can_borrow(item: &PirExpr) -> bool {
    match item {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Decimal(_)
        | PirExpr::Var(..)
        | PirExpr::Text(_) => true,
        PirExpr::Format(parts) => parts.iter().all(|part| match part {
            PirPrintPart::Lit(_) => true,
            PirPrintPart::Expr(value, _) => set_item_can_borrow(value),
        }),
        PirExpr::Unary { expr, .. } => set_item_can_borrow(expr),
        PirExpr::Binary { left, right, .. } => {
            set_item_can_borrow(left) && set_item_can_borrow(right)
        }
        PirExpr::Word { .. }
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Call { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Index { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(..) => false,
    }
}

fn update_arguments<'a>(
    target: &str,
    module: &str,
    method: &str,
    args: &'a [PirExpr],
) -> Option<(Option<&'a PirExpr>, &'a PirExpr)> {
    let (PirExpr::Var(source, _), rest) = args.split_first()? else {
        return None;
    };
    if source != target {
        return None;
    }
    match (module, method, rest) {
        ("map" | "std/map", "set", [key, item]) => Some((Some(key), item)),
        ("set" | "std/set", "add", [item]) if set_item_can_borrow(item) => Some((None, item)),
        _ => None,
    }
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
        self.emit_active_defers_unwind(out, pad);
        let _ = writeln!(out, "{pad}exit({});", u8::from(msg.is_some()));
    }

    pub(super) fn emit_block(
        &mut self,
        out: &mut String,
        stmts: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let target = if in_fn {
            super::ReturnTarget::Value
        } else {
            super::ReturnTarget::Entry
        };
        let previous = std::mem::replace(&mut self.return_target, target);
        let saved = (indent == 1).then(|| {
            std::mem::replace(
                &mut self.cleanup_vars,
                super::module_bindings::deferred_reads(stmts),
            )
        });
        self.emit_block_body(out, stmts, indent, in_fn);
        if let Some(vars) = saved {
            self.cleanup_vars = vars;
        }
        self.return_target = previous;
    }

    fn emit_block_body(&mut self, out: &mut String, stmts: &[PirStmt], indent: usize, in_fn: bool) {
        if stmts.is_empty() {
            return;
        }
        let base = self.active_defers.len();
        let mut labels = vec![self.fresh("wu")];
        if matches!(stmts.first(), Some(PirStmt::Defer(_))) {
            Self::emit_fault_jump(out, &"    ".repeat(indent), &labels[0]);
        }
        let mut remaining = stmts;
        let mut depth = indent;
        while let Some((stmt, rest)) = remaining.split_first() {
            let pad = "    ".repeat(depth);
            if matches!(stmt, PirStmt::Defer(_)) {
                // Start the guard here. Earlier returns cannot see later bindings, and
                // the fault handler must stay inside the scope of every captured local.
                let count = self.begin_defer_group(out, &pad, remaining);
                remaining = &remaining[count..];
                labels.push(self.fresh("wu"));
                depth += 1;
                Self::emit_fault_jump(out, &pad, &labels[depth - indent]);
                continue;
            }
            if self.emit_dot_pair(out, &pad, remaining) {
                remaining = &rest[1..];
            } else {
                remaining = rest;
                match stmt {
                    PirStmt::Return(opt) => {
                        self.emit_return_with_defers(
                            out,
                            &pad,
                            opt.as_ref(),
                            in_fn,
                            &labels[depth - indent],
                        );
                    }
                    other => self.emit_stmt(out, other, depth, in_fn),
                }
            }
            Self::emit_fault_jump(out, &pad, &labels[depth - indent]);
        }
        for label in labels.iter().rev() {
            let pad = "    ".repeat(depth);
            let _ = writeln!(
                out,
                "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{label}: (void)0;\n#endif"
            );
            if self.active_defers.len() == base {
                break;
            }
            depth -= 1;
            let (uf, actions) = self.active_defers.pop().expect("registered defer group");
            let _ = writeln!(out, "{pad}}}");
            self.emit_cleanup(out, &pad, &uf, &actions);
            let _ = writeln!(out, "{pad}if (g_prpl_in_fault) prpl_rethrow_fault();");
        }
    }

    pub(crate) fn emit_fault_jump(out: &mut String, pad: &str, label: &str) {
        let _ = writeln!(
            out,
            "#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)\n{pad}if (g_prpl_in_fault) goto {label};\n#endif"
        );
    }

    fn begin_defer_group(&mut self, out: &mut String, pad: &str, stmts: &[PirStmt]) -> usize {
        let actions: Vec<_> = stmts
            .iter()
            .take(64)
            .map_while(|stmt| match stmt {
                PirStmt::Defer(expr) => Some(expr.clone()),
                _ => None,
            })
            .collect();
        let count = actions.len();
        let mask = u64::MAX >> (64 - count);
        let uf = self.fresh("uf");
        let _ = writeln!(
            out,
            "{pad}prpl_unwind_frame_t {uf};\n{pad}memset(&{uf}, 0, sizeof({uf}));\n\
             {pad}{uf}.prev = g_prpl_unwind;\n{pad}{uf}.defer_mask = {mask}ULL;\n\
             {pad}prpl_enter_frame(&{uf});\n{pad}if (setjmp({uf}.jb) == 0) {{"
        );
        self.active_defers.push((uf, Cleanup::Actions(actions)));
        count
    }

    pub(super) fn emit_defer_mask_unwind(
        &mut self,
        out: &mut String,
        pad: &str,
        uf: &str,
        defers: &[&PirExpr],
    ) {
        // Emit only the registered bits, in reverse order. A setjmp inside a
        // deferred action must not invalidate a loop counter used by cleanup.
        let inner = format!("{pad}    ");
        for (index, action) in defers.iter().enumerate().rev() {
            let _ = writeln!(out, "{pad}if ({uf}.defer_mask & (1ULL << {index}u)) {{");
            let _ = writeln!(out, "{inner}{uf}.defer_mask &= ~(1ULL << {index}u);");
            self.emit_defer_action(out, action, &inner);
            let _ = writeln!(out, "{pad}}}");
        }
    }

    pub(crate) fn emit_defer_action(&mut self, out: &mut String, expr: &PirExpr, pad: &str) {
        let guard = self.fresh("deferred");
        let _ = writeln!(out, "{pad}prpl_defer_guard_t {guard};");
        let _ = writeln!(out, "{pad}prpl_begin_defer(&{guard});");
        let _ = writeln!(out, "{pad}if (setjmp({guard}.frame.jb) == 0) {{");
        self.emit_deferred_expr(out, expr, &format!("{pad}    "));
        let _ = writeln!(out, "{pad}}}\n{pad}prpl_end_defer(&{guard});");
    }

    fn emit_deferred_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) {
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
            PirStmt::Let {
                name,
                ty,
                value,
                array,
                ..
            } => self.emit_let(out, &pad, name, ty, value, array.as_deref()),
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
            PirStmt::Assign {
                name,
                op,
                value,
                line,
                ..
            } => self.emit_assign(out, &pad, name, *op, value, *line),
            PirStmt::AssignTarget {
                target,
                op,
                value,
                contract,
                guard,
                line,
            } => {
                let check = StoreCheck::new(contract.as_deref(), guard.as_ref(), *line);
                self.emit_assign_target(out, &pad, target, *op, value, check);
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
            PirStmt::Skip => self.emit_loop_jump(out, &pad, "continue"),
            PirStmt::Stop => self.emit_loop_jump(out, &pad, "break"),
            PirStmt::Print(parts) => self.emit_print_stmt(out, &pad, parts),
            PirStmt::Assert {
                cond,
                message,
                line,
            } => self.emit_assert(out, &pad, cond, message, *line),
            PirStmt::Exit(msg) => self.emit_exit_stmt(out, &pad, msg.as_ref()),
            PirStmt::Expr(e) => self.emit_discarded(out, &pad, e),
            PirStmt::Yield(e) => self.emit_yield(out, &pad, e),
            PirStmt::Defer(_) | PirStmt::Return(_) => {}
        }
    }

    fn emit_assert(
        &mut self,
        out: &mut String,
        pad: &str,
        cond: &PirExpr,
        message: &PirExpr,
        line: usize,
    ) {
        let cv = self.emit_expr(out, cond, pad);
        let PirExpr::Text(message) = message else {
            let passed = self.fresh("passed");
            let text = self.fresh("message");
            let _ = writeln!(out, "{pad}bool {passed} = pv_truthy({cv});");
            let value = self.emit_expr(out, message, pad);
            let _ = writeln!(out, "{pad}prpl_val_t {text} = {value};");
            let _ = writeln!(
                out,
                "{pad}if (!{passed}) prpl_fault(PRPL_CODE_F001, pv_to_str({text}), {line});"
            );
            return;
        };
        let _ = writeln!(
            out,
            "{pad}if (!pv_truthy({cv})) prpl_fault(PRPL_CODE_F001, \"{}\", {line});",
            escape_c_str(message)
        );
    }

    fn emit_discarded(&mut self, out: &mut String, pad: &str, e: &PirExpr) {
        if let PirExpr::Call {
            callee, args, line, ..
        } = e
            && callee == prpl_syntax::coverage::HIT
            && let [PirExpr::Text(file), PirExpr::Int(slot)] = args.as_slice()
        {
            let seen = self.fresh("hit");
            let file = crate::escape_c_str(file);
            let _ = writeln!(out, "{pad}static _Thread_local bool {seen};");
            let _ = writeln!(
                out,
                "{pad}if (!{seen}) {{ {seen} = true; prpl_test_hit(\"{file}\", {slot}, {line}); }}"
            );
            return;
        }
        if self.emit_record_sink(out, pad, e) {
            return;
        }
        let v = self.emit_expr(out, e, pad);
        let tmp = self.fresh("ex");
        let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {v};");
        let _ = writeln!(
            out,
            "{pad}if ({tmp}.tag == PV_STREAM) pv_stream_drain(pv_stream_open({tmp}), NULL);"
        );
    }

    fn emit_yield(&mut self, out: &mut String, pad: &str, e: &PirExpr) {
        if let Some(target) = self.yield_target.clone() {
            let yv = self.emit_expr(out, e, pad);
            let scope_depth = self
                .active_loop_scopes
                .len()
                .saturating_sub(self.yield_scope_base);
            if scope_depth > 0 {
                let _ = writeln!(
                    out,
                    "{pad}pv_self_push_in_parent(&({target}), {yv}, {scope_depth});"
                );
            } else {
                let _ = writeln!(out, "{pad}pv_list_push_mut({target}.as.list, {yv});");
            }
        }
    }

    pub(super) fn write_binding(&mut self, out: &mut String, pad: &str, name: &str, rv: &str) {
        let needs_decl = !self.is_declared_in_cur_scope(name);
        self.declare_var(name);
        if needs_decl {
            let qualifier = self.local_qualifier(name);
            let _ = writeln!(out, "{pad}{qualifier}prpl_val_t prpl_v_{name} = {rv};");
        } else {
            let _ = writeln!(out, "{pad}prpl_v_{name} = {rv};");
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
        let source = format!("pv_read_table(\"{}\")", escape_c_str(path));
        let checked = crate::emit_val_ext::schema_call(self, &source, &format!("{record_name}[]"));
        self.write_binding(out, pad, var_name, &checked);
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

    fn emit_binding_value(&mut self, out: &mut String, pad: &str, value: &PirExpr) -> String {
        let rv = self.emit_expr(out, value, pad);
        let source = match value {
            PirExpr::CheckContract { expr, .. } => expr.as_ref(),
            _ => value,
        };
        match source {
            PirExpr::List { .. }
            | PirExpr::RecordLit { .. }
            | PirExpr::ForExpr(..)
            | PirExpr::Bool(_)
            | PirExpr::Int(_)
            | PirExpr::Float(_)
            | PirExpr::Binary { ty: Ty::Bool, .. } => rv,
            PirExpr::Call { callee, .. }
                if matches!(callee.as_str(), "fill" | "range" | "range_inc") =>
            {
                rv
            }
            _ => format!("pv_bind({rv})"),
        }
    }

    fn emit_let(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        ty: &Ty,
        value: &PirExpr,
        array: Option<&prpl_pir::array::PirArray>,
    ) {
        let mut rhs = String::new();
        let target: &mut String = if self.frame_prefix.is_none() {
            &mut rhs
        } else {
            &mut *out
        };
        let mut rv = self.emit_binding_value(target, pad, value);
        if let Some(layout) = array {
            rv = checked_array(&rv, layout);
        }
        if let Some(pfx) = self.frame_prefix.clone()
            && self.yield_target.is_none()
        {
            self.declare_var(name);
            let _ = writeln!(out, "{pad}{pfx}prpl_v_{name} = {rv};");
            return;
        }
        self.write_scoped_binding(out, pad, name, &rhs, &rv);
        // Apply record schema defaults when `let u: User = { ... }`
        if let Ty::Record(rname) = ty
            && let Some(schema) = self.module.records.get(rname)
            && schema
                .fields
                .iter()
                .any(|f| crate::emit_val_ext::field_default(f).is_some())
        {
            let _ = writeln!(
                out,
                "{pad}if (prpl_v_{name}.tag == PV_REC && prpl_v_{name}.as.rec) {{\n\
                 {pad}    prpl_v_{name} = pv_bind_rec_for_defaults(prpl_v_{name});"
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

    pub(super) fn local_qualifier(&self, name: &str) -> &'static str {
        if self.cleanup_vars.contains(name) {
            "volatile "
        } else {
            ""
        }
    }

    fn emit_bind_pattern(&mut self, out: &mut String, pad: &str, pat: &PirPattern, src_var: &str) {
        match pat {
            PirPattern::Ident(n) if n != "_" => {
                let needs_decl = !self.is_declared_in_cur_scope(n);
                self.declare_var(n);
                if let Some(prefix) = &self.frame_prefix
                    && self.yield_target.is_none()
                {
                    let _ = writeln!(out, "{pad}{prefix}prpl_v_{n} = pv_clone({src_var});");
                    return;
                }
                if needs_decl {
                    let qualifier = self.local_qualifier(n);
                    let _ = writeln!(
                        out,
                        "{pad}{qualifier}prpl_val_t prpl_v_{n} = pv_clone({src_var});"
                    );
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
                        "{pad}prpl_val_t {fv} = pv_rec_get_field({src_var}, \"{}\");\n{pad}(void){fv};",
                        escape_c_str(name)
                    );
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
                    let rest_src = if n > 0 {
                        let sk = self.fresh("skip");
                        let list = seen_keys
                            .iter()
                            .map(|k| format!("\"{}\"", escape_c_str(k)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let rv = self.fresh("rest");
                        let _ = writeln!(
                            out,
                            "{pad}const char *{sk}[{n}] = {{ {list} }};\n\
                             {pad}prpl_val_t {rv} = pv_rec_rest({src_var}, {n}, {sk});"
                        );
                        rv
                    } else {
                        src_var.to_owned()
                    };
                    self.emit_bind_pattern(out, pad, &PirPattern::Ident(rname.clone()), &rest_src);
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
                "{pad}prpl_val_t {iv} = pv_list_get_opt({src_var}, {idx_c});\n{pad}(void){iv};"
            );
            if let Some(def_e) = default {
                let _ = writeln!(out, "{pad}if ({iv}.tag == PV_NULL) {{");
                let dv = self.emit_expr(out, def_e, &format!("{pad}    "));
                let _ = writeln!(out, "{pad}    {iv} = {dv};");
                let _ = writeln!(out, "{pad}}}");
            }
            self.emit_bind_pattern(out, pad, pat, &iv);
        }
    }

    fn emit_collection_update(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        value: &PirExpr,
    ) -> bool {
        let PirExpr::MethodCall {
            receiver,
            method,
            args,
            line,
            ..
        } = value
        else {
            return false;
        };
        let PirExpr::Var(module, _) = receiver.as_ref() else {
            return false;
        };
        if self.is_any_local(module)
            || !self.is_any_local(name)
            || args
                .iter()
                .any(|a| matches!(a, PirExpr::Spread(_)) || self.may_write_var(a, name))
        {
            return false;
        }
        let Some((key, item)) = update_arguments(name, module, method, args) else {
            return false;
        };
        let lhs = self.var_ref(name);
        let saved = self.fresh("site");
        let _ = writeln!(out, "{pad}int {saved} = prpl_allocation_site({line});");
        if let Some(key) = key {
            let mark = self.fresh("mm");
            let _ = writeln!(out, "{pad}prpl_arena_mark_t {mark} = prpl_arena_save();");
            let key_slot = self.fresh("key");
            let key = self.emit_expr(out, key, pad);
            let _ = writeln!(out, "{pad}prpl_val_t {key_slot} = {key};");
            let item = self.emit_expr(out, item, pad);
            let _ = writeln!(
                out,
                "{pad}{lhs} = pv_map_update_reclaim({lhs}, {key_slot}, {item}, true, {mark});"
            );
        } else {
            let item = self.emit_expr(out, item, pad);
            let _ = writeln!(out, "{pad}{lhs} = pv_set_update({lhs}, {item}, true);");
        }
        let _ = writeln!(out, "{pad}prpl_allocation_site({saved});");
        true
    }

    fn emit_assign_set(&mut self, out: &mut String, pad: &str, name: &str, value: &PirExpr) {
        let lhs = self.var_ref(name);
        if self.emit_collection_update(out, pad, name, value) {
            return;
        }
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
            && !self.may_write_var(item, name)
        {
            self.emit_self_push(out, pad, name, &lhs, item);
            return;
        }
        let rv = self.emit_binding_value(out, pad, value);
        if matches!(
            value,
            PirExpr::CheckContract { .. } | PirExpr::CheckRange { .. }
        ) || matches!(
            value,
            PirExpr::Call { callee, .. } if callee == prpl_pir::CHECK_TYPE_GUARD
        ) {
            let tmp = self.fresh("checked");
            let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {rv};");
            let _ = writeln!(out, "{pad}if (!g_prpl_in_fault) {lhs} = {tmp};");
        } else {
            let _ = writeln!(out, "{pad}{lhs} = {rv};");
        }
    }

    fn emit_assign(
        &mut self,
        out: &mut String,
        pad: &str,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
        line: usize,
    ) {
        if matches!(op, AssignOp::Set) {
            self.emit_assign_set(out, pad, name, value);
            return;
        }
        let lhs = self.var_ref(name);
        let rv = self.emit_expr(out, value, pad);
        if let Some(func) = assignment_operator(op) {
            let _ = writeln!(out, "{pad}{lhs} = {func}({lhs}, {rv}, {line});");
            if let Some(mark) = &self.file_mark {
                let _ = writeln!(
                    out,
                    "{pad}if ({lhs}.tag != PV_INT && {lhs}.tag != PV_FLOAT) {mark} = prpl_arena_save();"
                );
            }
        }
    }

    fn emit_assign_target(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        op: AssignOp,
        value: &PirExpr,
        guard: StoreCheck<'_>,
    ) {
        if matches!(target,PirExpr::Index{base,..} if matches!(base.as_ref(),PirExpr::Index{..})) {
            self.emit_nested_store(out, pad, target, op, value, guard);
            return;
        }
        if self.try_emit_rec_field_push(out, pad, target, op, value, &guard) {
            return;
        }
        let line = guard.line;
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
                    "{pad}{rhs} = {func}(pv_index({lhs}, {index}, {line}), {rhs}, {line});"
                );
            }
            if let Some(contract) = guard.contract {
                super::record_store::emit(out, pad, &index, &rhs, contract, line);
            }
            if let Some(plan) = guard.plan {
                if op == AssignOp::Set {
                    let _ = writeln!(out, "{pad}(void)pv_index({lhs}, {index}, {line});");
                }
                self.check_store(out, pad, plan, &rhs, std::slice::from_ref(&index), line);
            }
            let set_call = if let Some(mark) = &self.file_mark {
                format!("pv_set_index_scoped({lhs}, {index}, {rhs}, {line}, &{mark})")
            } else {
                format!("pv_set_index({lhs}, {index}, {rhs}, {line})")
            };
            let _ = writeln!(out, "{pad}if (!g_prpl_in_fault) {lhs} = {set_call};");
        } else {
            Self::invalid_store(out, pad, line);
        }
    }

    fn invalid_store(out: &mut String, pad: &str, line: usize) {
        let _ = writeln!(
            out,
            "{pad}prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_OUT_OF_BOUNDS, {line});"
        );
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
                        "{pad}    prpl_val_t prpl_v_{bname} = ({iv}.tag == PV_ENUM && {iv}.as.en->fields && {bi} < {iv}.as.en->fields->len) ? pv_at({iv}.as.en->fields, {bi}) : pv_null();"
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

#[cfg(test)]
mod cap_tests;
mod loops;
