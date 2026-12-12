//! Strict ISO C11 value-based `Sync` emitter (`Task 6.6`):
//! lowers full Level 1–3 `Sync` PIR (expressions, statements, structs, `sizeof`/`offsetof`,
//! `extern fn`, closures, nested destructuring, spread, negative indexing/slicing,
//! `if ... is`, `T or E`, `defer`, `for`/`skip`/`stop`, CSV validation, and Day-1 methods)
//! without GNU extensions (`-std=c11 -Wall -Wextra -Werror`, ASan+LSan+UBSan clean).

use crate::c_runtime::{PRPL_VAL_RUNTIME_PART1, PRPL_VAL_RUNTIME_PART2, PRPL_VAL_RUNTIME_PART3};
use crate::c_runtime_std::PRPL_VAL_RUNTIME_PART4;
use crate::emit_val_ext::{c_fn_ident, emit_as_validate, emit_gpu_run, emit_overload_dispatchers};
use crate::{C11_PREAMBLE, STATE_MACHINE_RUNTIME, emit_build_meta, escape_c_str};
use prpl_check::{RecordSchema, Ty};
use prpl_pir::{
    PirExpr, PirFn, PirIndexItem, PirIsTarget, PirListPatItem, PirModule, PirOrAction, PirPattern,
    PirPrintPart, PirRecPatField, PirRecordField, PirStmt, PirTest,
};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Return true when a `Sync` module uses rich value features that benefit from
/// the full `prpl_val_t` strict ISO C11 emitter (`Task 6.6`).
pub fn needs_value_emitter(module: &PirModule, test_index: Option<usize>) -> bool {
    let has_constrained_type_check = module.type_checks.values().any(|tc| {
        tc.limits.is_some() || tc.check.is_some() || tc.fields.iter().any(|f| f.limits.is_some())
    });
    if !module.enums.is_empty() || !module.externs.is_empty() || has_constrained_type_check {
        return true;
    }
    for f in &module.functions {
        if f.has_rest_param
            || f.param_defaults.iter().any(Option::is_some)
            || f.mut_params.iter().any(|m| *m)
            || f.is_isolated
            || f.is_checkpoint
            || f.stage_name.is_some()
            || f.span_name.is_some()
            || !f.decorators.is_empty()
            || f.name.contains('$')
            || has_defer_and_assert(&f.body)
            || stmts_need_val(&f.body)
        {
            return true;
        }
    }
    if test_index.is_some() && !module.main_stmts.is_empty() {
        return true;
    }
    let stmts = match test_index {
        Some(i) => module.tests.get(i).map_or(&[][..], |t| t.body.as_slice()),
        None => module.main_stmts.as_slice(),
    };
    has_defer_and_assert(stmts) || stmts_need_val(stmts)
}

fn has_defer_and_assert(stmts: &[PirStmt]) -> bool {
    let has_d = stmts.iter().any(|s| matches!(s, PirStmt::Defer(_)));
    let has_a = stmts.iter().any(|s| matches!(s, PirStmt::Assert { .. }));
    has_d && has_a
}

fn stmts_need_val(stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::LetPattern { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::CapFor { .. }
        | PirStmt::MemLimit { .. } => true,
        PirStmt::Let { ty, value, .. } => {
            matches!(ty, Ty::Unknown | Ty::List(_) | Ty::Data) || expr_needs_val(value)
        }
        PirStmt::Assign { value, .. }
        | PirStmt::Defer(value)
        | PirStmt::Yield(value)
        | PirStmt::Assert { cond: value, .. }
        | PirStmt::Expr(value)
        | PirStmt::Return(Some(value)) => expr_needs_val(value),
        PirStmt::Print(parts) => parts.iter().any(|p| {
            matches!(p, PirPrintPart::Expr(e, ty) if matches!(ty, Ty::Unknown | Ty::List(_) | Ty::Float) || expr_needs_val(e))
        }),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => expr_needs_val(cond) || stmts_need_val(then_body) || stmts_need_val(else_body),
        PirStmt::ForRange {
            start, end, body, ..
        } => expr_needs_val(start) || expr_needs_val(end) || stmts_need_val(body),
        PirStmt::While { cond, body } => expr_needs_val(cond) || stmts_need_val(body),
        PirStmt::Forever { body } | PirStmt::ForRecordList { body, .. } => stmts_need_val(body),
        _ => false,
    })
}

fn expr_needs_val(expr: &PirExpr) -> bool {
    match expr {
        PirExpr::Null
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::Range { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(_)
        | PirExpr::Index { .. } => true,
        PirExpr::Call { callee, args, .. } => {
            matches!(
                callee.as_str(),
                "sizeof"
                    | "offsetof"
                    | "float"
                    | "int"
                    | "text"
                    | "is_ok"
                    | "is_err"
                    | "sum"
                    | "sort"
                    | "map"
                    | "filter"
                    | "take"
                    | "first"
                    | "range"
                    | "crc32"
                    | "env"
                    | "len"
                    | "byte_len"
                    | "read"
                    | "write"
                    | "matmul"
                    | "collect"
                    | "sleep"
            ) || args.iter().any(expr_needs_val)
        }
        PirExpr::Unary { expr: inner, .. } => expr_needs_val(inner),
        PirExpr::Binary {
            op, left, right, ..
        } => *op == BinOp::Pow || expr_needs_val(left) || expr_needs_val(right),
        _ => false,
    }
}

/// Emit a complete strict ISO C11 program using `prpl_val_t` + exact C11 structs for `sizeof`/`offsetof`.
pub fn emit_sync_val_module(
    module: &PirModule,
    test_index: Option<usize>,
) -> Result<String, String> {
    let mut emitter = ValEmitter::new(module);
    emitter.emit_all(test_index)
}

pub(crate) struct ValEmitter<'a> {
    pub(crate) module: &'a PirModule,
    fn_names: BTreeSet<String>,
    overloaded_bases: BTreeSet<String>,
    pub(crate) fn_mut_params: BTreeMap<String, Vec<bool>>,
    hoisted_lambdas: String,
    tmp_counter: usize,
    lambda_counter: usize,
    pub(crate) local_vars: Vec<BTreeSet<String>>,
    mut_ref_vars: BTreeSet<String>,
    pub(crate) frame_prefix: Option<String>,
    yield_target: Option<String>,
    active_defers: Vec<(String, Vec<PirExpr>)>,
    pub(crate) errors: Vec<String>,
}

impl<'a> ValEmitter<'a> {
    fn new(module: &'a PirModule) -> Self {
        let mut fn_names = BTreeSet::new();
        let mut base_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut fn_mut_params = BTreeMap::new();
        for f in &module.functions {
            let base = f.name.split('$').next().unwrap_or(&f.name).to_owned();
            *base_counts.entry(base.clone()).or_insert(0) += 1;
            fn_names.insert(base);
            fn_names.insert(f.name.clone());
            fn_mut_params.insert(f.name.clone(), f.mut_params.clone());
        }
        let overloaded_bases: BTreeSet<String> = base_counts
            .into_iter()
            .filter_map(|(k, c)| (c > 1).then_some(k))
            .collect();
        Self {
            module,
            fn_names,
            overloaded_bases,
            fn_mut_params,
            hoisted_lambdas: String::new(),
            tmp_counter: 0,
            lambda_counter: 0,
            local_vars: vec![BTreeSet::new()],
            mut_ref_vars: BTreeSet::new(),
            frame_prefix: None,
            yield_target: None,
            active_defers: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub(crate) fn fresh(&mut self, prefix: &str) -> String {
        let id = self.tmp_counter;
        self.tmp_counter += 1;
        format!("_{prefix}{id}")
    }

    fn emit_all(&mut self, test_index: Option<usize>) -> Result<String, String> {
        let head = self.emit_preamble_and_decls();

        // Emit user function definitions + overload dispatchers
        let mut fns_buf = String::new();
        for f in &self.module.functions {
            self.emit_fn_def(&mut fns_buf, f);
        }
        emit_overload_dispatchers(self, &mut fns_buf);

        // Emit main()
        let mut main_buf = String::new();
        main_buf.push_str(
            "int main(int _c_argc, char **_c_argv) {\n    (void)_c_argc; (void)_c_argv;\n    g_prpl_fault_hook = prpl_unwind_raise;\n    pv_init_global_budget();\n    prpl_otel_rt_init();\n",
        );
        emit_stage_server_dispatch(&mut main_buf, self.module);
        main_buf.push_str("    prpl_otel_span_t _root_span = prpl_otel_span_enter(\"program\");\n");
        self.local_vars = vec![BTreeSet::new()];
        self.mut_ref_vars.clear();
        self.active_defers.clear();
        if let Some(idx) = test_index {
            // Initialize module-level `let` bindings visible to test blocks (e.g. `let cases = [...]`, package globals)
            let top_lets: Vec<PirStmt> = self
                .module
                .main_stmts
                .iter()
                .filter(|s| matches!(s, PirStmt::Let { .. } | PirStmt::LetPattern { .. }))
                .cloned()
                .collect();
            self.emit_block(&mut main_buf, &top_lets, 1, false);
            let t: &PirTest = self
                .module
                .tests
                .get(idx)
                .ok_or_else(|| format!("test index {idx} out of range"))?;
            self.emit_block(&mut main_buf, &t.body, 1, false);
        } else {
            self.emit_block(&mut main_buf, &self.module.main_stmts, 1, false);
            if self.fn_names.contains("main") {
                main_buf.push_str(
                    "    prpl_val_t _cli_args = pv_list_new();\n    for (int _ai = 1; _ai < _c_argc; ++_ai) pv_list_push_mut(_cli_args.as.list, pv_text(_c_argv[_ai]));\n    prpl_val_t _margv[1] = { _cli_args };\n    (void)prpl_fn_main(NULL, 1, _margv);\n",
                );
            }
        }
        main_buf.push_str(
            "    prpl_otel_span_exit(&_root_span);\n    prpl_otel_rt_flush();\n    return 0;\n}\n",
        );

        if !self.errors.is_empty() {
            return Err(self.errors.join("; "));
        }
        let mut out = head;
        out.push_str(&self.hoisted_lambdas);
        out.push_str(&fns_buf);
        out.push_str(&main_buf);
        Ok(out)
    }

    fn emit_preamble_and_decls(&self) -> String {
        let mut head = String::with_capacity(8192);
        head.push_str(C11_PREAMBLE);
        emit_build_meta(&mut head, &self.module.build_meta);
        if self.module.functions.iter().any(|f| f.is_generator) {
            head.push_str(STATE_MACHINE_RUNTIME);
        }
        head.push_str(PRPL_VAL_RUNTIME_PART1);
        head.push_str(PRPL_VAL_RUNTIME_PART2);
        head.push_str(PRPL_VAL_RUNTIME_PART3);
        head.push_str(PRPL_VAL_RUNTIME_PART4);
        for ex in &self.module.externs {
            crate::emit_extern_proto(&mut head, ex);
        }
        for schema in self.module.records.values() {
            self.emit_exact_struct(&mut head, schema);
            emit_val_csv_loader(&mut head, schema);
        }
        for base in &self.overloaded_bases {
            let _ = writeln!(
                head,
                "static prpl_val_t prpl_fn_{base}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv);"
            );
        }
        for f in &self.module.functions {
            let base = f.name.split('$').next().unwrap_or(&f.name);
            let is_ov = self.overloaded_bases.contains(base);
            let sig = fn_c_signature(f, is_ov);
            let _ = writeln!(head, "{sig};");
            if fn_needs_wrapper(f) {
                let cid = c_fn_ident(&f.name);
                let _ = writeln!(head, "{};", fn_raw_c_signature(f, &cid));
            }
        }
        head.push('\n');
        head
    }

    fn emit_exact_struct(&self, out: &mut String, schema: &RecordSchema) {
        let packed = self.module.packed_records.contains(&schema.name);
        let align = self.module.record_aligns.get(&schema.name).copied();
        let header = if packed {
            format!(
                "typedef struct __attribute__((packed)) prpl_rec_{} {{",
                schema.name
            )
        } else {
            format!("typedef struct prpl_rec_{} {{", schema.name)
        };
        let _ = writeln!(out, "{header}");
        for (idx, f) in schema.fields.iter().enumerate() {
            let cty = self
                .module
                .record_field_c_types
                .get(&(schema.name.clone(), f.name.clone()))
                .map_or_else(|| scalar_c_type(&f.ty), String::as_str);
            if idx == 0
                && let Some(al) = align
            {
                let _ = writeln!(out, "    _Alignas({al}) {cty} {};", f.name);
            } else {
                let _ = writeln!(out, "    {cty} {};", f.name);
            }
        }
        let _ = writeln!(out, "}} prpl_rec_{};\n", schema.name);
    }

    fn emit_fn_def(&mut self, out: &mut String, f: &PirFn) {
        if f.is_generator {
            crate::emit_coro::emit_generator_fn(self, out, f);
            return;
        }
        let base = f.name.split('$').next().unwrap_or(&f.name);
        let is_ov = self.overloaded_bases.contains(base);
        let cid = c_fn_ident(&f.name);
        let needs_wrapper = fn_needs_wrapper(f);
        let sig = if needs_wrapper {
            fn_raw_c_signature(f, &cid)
        } else {
            fn_c_signature(f, is_ov)
        };
        let _ = writeln!(out, "{sig} {{");
        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let saved_defers = std::mem::take(&mut self.active_defers);
        self.local_vars = vec![BTreeSet::new()];

        let uses_mut_sig = f.mut_params.iter().any(|m| *m);
        if uses_mut_sig {
            for ((n, _), is_m) in f.params.iter().zip(f.mut_params.iter()) {
                self.local_vars[0].insert(n.clone());
                if *is_m {
                    self.mut_ref_vars.insert(n.clone());
                }
            }
        } else {
            out.push_str("    (void)_env; (void)_argc; (void)_argv;\n");
            let nparams = f.params.len();
            for (idx, (name, _)) in f.params.iter().enumerate() {
                self.local_vars[0].insert(name.clone());
                if f.has_rest_param && idx + 1 == nparams {
                    let _ = writeln!(out, "    prpl_val_t prpl_v_{name} = pv_list_new();");
                    let _ = writeln!(
                        out,
                        "    for (int _ri = {idx}; _ri < _argc; ++_ri) pv_list_push_mut(prpl_v_{name}.as.list, _argv[_ri]);"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "    prpl_val_t prpl_v_{name} = ({idx} < _argc) ? _argv[{idx}] : pv_null();"
                    );
                    let _ = writeln!(out, "    (void)prpl_v_{name};");
                    if let Some(Some(def_expr)) = f.param_defaults.get(idx) {
                        let _ = writeln!(out, "    if (prpl_v_{name}.tag == PV_NULL) {{");
                        let dv = self.emit_expr(out, def_expr, "        ");
                        let _ = writeln!(out, "        prpl_v_{name} = {dv};");
                        out.push_str("    }\n");
                    }
                }
            }
        }

        if let Some(ref st) = f.stage_name {
            let _ = writeln!(
                out,
                "    const char *_fs = getenv(\"PRPL_FAIL_STAGE\");\n    if (_fs && strcmp(_fs, \"{}\") == 0) return pv_err(\"NodeError\", \"stage is down\");",
                escape_c_str(st)
            );
        }

        self.emit_block(out, &f.body, 1, true);
        out.push_str("    return pv_null();\n}\n\n");

        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        self.active_defers = saved_defers;

        if needs_wrapper {
            emit_fn_wrapper(out, f, is_ov, &cid);
        }
    }

    fn emit_return_with_defers(
        &mut self,
        out: &mut String,
        pad: &str,
        opt: Option<&PirExpr>,
        in_fn: bool,
    ) {
        let rv = opt.map(|e| self.emit_expr(out, e, pad));
        let rtmp = self.fresh("rv");
        if in_fn {
            let ret_expr = rv.unwrap_or_else(|| "pv_null()".to_owned());
            let _ = writeln!(out, "{pad}prpl_val_t {rtmp} = {ret_expr};");
        }
        let frames: Vec<(String, Vec<PirExpr>)> =
            self.active_defers.iter().rev().cloned().collect();
        for (duf, dexprs) in &frames {
            let refs: Vec<&PirExpr> = dexprs.iter().collect();
            let _ = writeln!(out, "{pad}g_prpl_unwind = {duf}.prev;");
            self.emit_defer_mask_unwind(out, pad, duf, &refs);
        }
        if in_fn {
            let _ = writeln!(out, "{pad}return {rtmp};");
        } else {
            let _ = writeln!(out, "{pad}return 0;");
        }
    }

    fn emit_block(&mut self, out: &mut String, stmts: &[PirStmt], indent: usize, in_fn: bool) {
        let pad = "    ".repeat(indent);
        let defers: Vec<&PirExpr> = stmts
            .iter()
            .filter_map(|s| match s {
                PirStmt::Defer(e) => Some(e),
                _ => None,
            })
            .collect();
        if defers.is_empty() {
            let ulbl = self.fresh("wu");
            for stmt in stmts {
                match stmt {
                    PirStmt::Return(opt) => {
                        self.emit_return_with_defers(out, &pad, opt.as_ref(), in_fn);
                    }
                    other => self.emit_stmt(out, other, indent, in_fn),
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

    fn emit_defer_mask_unwind(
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
            } => self.emit_if(out, &pad, cond, then_body, else_body, indent, in_fn),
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
                    "{pad}if (!pv_truthy({cv})) prpl_fault(\"F001\", \"assert failed: {}\", {line});",
                    escape_c_str(message)
                );
            }
            PirStmt::Exit(msg) => {
                if let Some(m) = msg {
                    let _ = writeln!(
                        out,
                        "{pad}fprintf(stderr, \"%s\\n\", \"{}\");",
                        escape_c_str(m)
                    );
                    let _ = writeln!(out, "{pad}exit(1);");
                } else {
                    let _ = writeln!(out, "{pad}exit(0);");
                }
            }
            PirStmt::Expr(e) => {
                let v = self.emit_expr(out, e, &pad);
                let tmp = self.fresh("ex");
                let _ = writeln!(out, "{pad}prpl_val_t {tmp} = {v};");
                let _ = writeln!(
                    out,
                    "{pad}if ({tmp}.tag == PV_STREAM && {tmp}.as.stream) {{ prpl_val_t _ig; while (pv_stream_next({tmp}.as.stream, &_ig)) {{}} }}"
                );
            }
            PirStmt::Yield(e) => {
                if let Some(target) = self.yield_target.clone() {
                    let yv = self.emit_expr(out, e, &pad);
                    let _ = writeln!(out, "{pad}pv_list_push_mut({target}.as.list, {yv});");
                }
            }
            PirStmt::Defer(_) | PirStmt::Return(_) => {}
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
        let _ = writeln!(
            out,
            "{pad}prpl_val_t prpl_v_{var_name} = pv_load_csv_{record_name}(\"{}\");",
            escape_c_str(path)
        );
        let _ = writeln!(
            out,
            "{pad}if (prpl_v_{var_name}.tag == PV_ERR) {{ fprintf(stderr, \"%s\\n\", \"{}\"); exit(1); }}",
            escape_c_str(exit_msg)
        );
    }

    fn emit_print_stmt(&mut self, out: &mut String, pad: &str, parts: &[PirPrintPart]) {
        let arr = self.fresh("pr");
        let mut elems = Vec::with_capacity(parts.len());
        for p in parts {
            match p {
                PirPrintPart::Lit(s) => elems.push(format!("pv_text(\"{}\")", escape_c_str(s))),
                PirPrintPart::Expr(e, _) => elems.push(self.emit_expr(out, e, pad)),
            }
        }
        let n = elems.len();
        if n == 0 {
            let _ = writeln!(out, "{pad}printf(\"\\n\");");
        } else {
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
                elems.join(", ")
            );
            let _ = writeln!(out, "{pad}pv_print_parts({n}, {arr});");
        }
    }

    fn emit_loop_stmt(&mut self, out: &mut String, stmt: &PirStmt, indent: usize, in_fn: bool) {
        let pad = "    ".repeat(indent);
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
            } => self.emit_for_range(out, &pad, var, start, end, body, indent, in_fn),
            PirStmt::CapFor {
                var,
                start,
                end,
                cap,
                body,
            } => self.emit_cap_for(out, &pad, var, start, end, *cap, body, indent, in_fn),
            PirStmt::ForRecordList {
                var,
                list_var,
                body,
                ..
            } => {
                let lv = self.var_ref(list_var);
                let iv = self.fresh("i");
                let _ = writeln!(
                    out,
                    "{pad}if (({lv}).tag == PV_LIST && ({lv}).as.list) for (int64_t {iv} = 0; {iv} < ({lv}).as.list->len; ++{iv}) {{"
                );
                let _ = writeln!(
                    out,
                    "{pad}    prpl_val_t prpl_v_{var} = ({lv}).as.list->items[{iv}];"
                );
                self.push_scope_var(var);
                self.emit_block(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::ForEach {
                pat_names,
                iter,
                body,
                ..
            } => self.emit_for_each(out, &pad, pat_names, iter, body, indent, in_fn),
            PirStmt::While { cond, body } => {
                let _ = writeln!(out, "{pad}for (;;) {{");
                let cpad = format!("{pad}    ");
                let cv = self.emit_expr(out, cond, &cpad);
                let _ = writeln!(out, "{cpad}if (!pv_truthy({cv})) break;");
                self.local_vars.push(BTreeSet::new());
                self.emit_block(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::Forever { body } => {
                let _ = writeln!(out, "{pad}for (;;) {{");
                self.local_vars.push(BTreeSet::new());
                self.emit_block(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            PirStmt::MemLimit { body, .. } => {
                let _ = writeln!(out, "{pad}{{");
                self.local_vars.push(BTreeSet::new());
                self.emit_block(out, body, indent + 1, in_fn);
                self.local_vars.pop();
                let _ = writeln!(out, "{pad}}}");
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_for_range(
        &mut self,
        out: &mut String,
        pad: &str,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let hi = self.fresh("end");
        let iv = self.fresh("idx");
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let snap = self.fresh("rsnap");
        let amark = self.fresh("amark");
        let _ = writeln!(out, "{pad}int64_t {hi} = ({ev}).as.i;");
        let _ = writeln!(
            out,
            "{pad}for (int64_t {iv} = ({sv}).as.i; {iv} < {hi}; ++{iv}) {{"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    int64_t {snap} = g_prpl_mem ? g_prpl_mem->used : 0;"
            );
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {amark} = prpl_arena_save();"
            );
        }
        let _ = writeln!(out, "{pad}    prpl_val_t prpl_v_{var} = pv_int({iv});");
        let _ = writeln!(out, "{pad}    (void)prpl_v_{var};");
        self.push_scope_var(var);
        self.emit_block(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({amark});");
            let _ = writeln!(
                out,
                "{pad}    if (g_prpl_mem && g_prpl_mem->used > {snap}) pv_mem_release(g_prpl_mem->used - {snap});"
            );
        }
        let _ = writeln!(out, "{pad}}}");
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_cap_for(
        &mut self,
        out: &mut String,
        pad: &str,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        cap: usize,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let sv = self.emit_expr(out, start, pad);
        let ev = self.emit_expr(out, end, pad);
        let lo = self.fresh("clo");
        let hi = self.fresh("chi");
        let w = self.fresh("cw");
        let wend = self.fresh("cwe");
        let iv = self.fresh("ci");
        let uf = self.fresh("cuf");
        let wf = self.fresh("cwf");
        let wcode = self.fresh("cwcd");
        let wmsg = self.fresh("cwmg");
        let wline = self.fresh("cwln");
        let wave_sz = if cap == 0 { 4 } else { cap };

        let _ = writeln!(out, "{pad}int64_t {lo} = ({sv}).as.i;");
        let _ = writeln!(out, "{pad}int64_t {hi} = ({ev}).as.i;");
        let _ = writeln!(
            out,
            "{pad}for (int64_t {w} = {lo}; {w} < {hi}; {w} += {wave_sz}) {{"
        );
        let _ = writeln!(
            out,
            "{pad}    int64_t {wend} = ({w} + {wave_sz} < {hi}) ? ({w} + {wave_sz}) : {hi};"
        );
        let _ = writeln!(
            out,
            "{pad}    volatile bool {wf} = false; const char *{wcode} = NULL; char {wmsg}[256] = {{0}}; int {wline} = 0;"
        );
        let _ = writeln!(
            out,
            "{pad}    for (int64_t {iv} = {w}; {iv} < {wend}; ++{iv}) {{"
        );
        let _ = writeln!(out, "{pad}        prpl_unwind_frame_t {uf};");
        let _ = writeln!(out, "{pad}        memset(&{uf}, 0, sizeof({uf}));");
        let _ = writeln!(out, "{pad}        {uf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}        g_prpl_unwind = &{uf};");
        let _ = writeln!(out, "{pad}        if (setjmp({uf}.jb) == 0) {{");
        let _ = writeln!(
            out,
            "{pad}            prpl_val_t prpl_v_{var} = pv_int({iv});"
        );
        let _ = writeln!(out, "{pad}            (void)prpl_v_{var};");
        self.push_scope_var(var);
        self.emit_block(out, body, indent + 3, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}        g_prpl_unwind = {uf}.prev;");
        let _ = writeln!(out, "{pad}        if (g_prpl_in_fault) {{");
        let _ = writeln!(out, "{pad}            if (!{wf}) {{");
        let _ = writeln!(
            out,
            "{pad}                {wf} = true; {wcode} = g_prpl_fault_code; memcpy({wmsg}, g_prpl_fault_msg, sizeof({wmsg})); {wline} = g_prpl_fault_line;"
        );
        let _ = writeln!(out, "{pad}            }}");
        let _ = writeln!(out, "{pad}            g_prpl_in_fault = false;");
        let _ = writeln!(out, "{pad}        }}");
        let _ = writeln!(out, "{pad}    }}");
        let _ = writeln!(out, "{pad}    if ({wf}) {{");
        let _ = writeln!(
            out,
            "{pad}        g_prpl_in_fault = true; g_prpl_fault_code = {wcode}; memcpy(g_prpl_fault_msg, {wmsg}, sizeof(g_prpl_fault_msg)); g_prpl_fault_line = {wline};"
        );
        let _ = writeln!(
            out,
            "{pad}        prpl_rethrow_fault();\n{pad}        break;"
        );
        let _ = writeln!(out, "{pad}    }}");
        let _ = writeln!(out, "{pad}}}");
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_for_each(
        &mut self,
        out: &mut String,
        pad: &str,
        pat_names: &[String],
        iter: &PirExpr,
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let it_v = self.emit_expr(out, iter, pad);
        let col = self.fresh("col");
        let iv = self.fresh("i");
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let lmark = self.fresh("lmark");
        let _ = writeln!(out, "{pad}prpl_val_t {col} = {it_v};");
        let _ = writeln!(
            out,
            "{pad}if ({col}.tag == PV_LIST && {col}.as.list) for (int64_t {iv} = 0; {iv} < {col}.as.list->len; ++{iv}) {{"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {lmark} = prpl_arena_save();"
            );
        }
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}    prpl_val_t prpl_v_{first} = {col}.as.list->items[{iv}];"
            );
            let _ = writeln!(out, "{pad}    (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 1, in_fn);
        self.local_vars.pop();
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({lmark});");
        }
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_STREAM && {col}.as.stream) {{"
        );
        let sit = self.fresh("sit");
        let snap = self.fresh("msnap");
        let smark = self.fresh("smark");
        let _ = writeln!(out, "{pad}    prpl_val_t {sit};");
        let _ = writeln!(
            out,
            "{pad}    int64_t {snap} = g_prpl_mem ? g_prpl_mem->used : 0;"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {smark} = prpl_arena_save();"
            );
            let _ = writeln!(
                out,
                "{pad}    while ((prpl_arena_rewind({smark}), pv_stream_next({col}.as.stream, &{sit}))) {{"
            );
        } else {
            let _ = writeln!(
                out,
                "{pad}    while (pv_stream_next({col}.as.stream, &{sit})) {{"
            );
        }
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(out, "{pad}        prpl_val_t prpl_v_{first} = {sit};");
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(
            out,
            "{pad}        if (g_prpl_mem && g_prpl_mem->used > {snap}) pv_mem_release(g_prpl_mem->used - {snap});"
        );
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({smark});");
        }
        self.emit_for_each_text(out, &col, pat_names, body, indent, in_fn);
        let _ = writeln!(out, "{pad}}}");
    }

    fn emit_for_each_text(
        &mut self,
        out: &mut String,
        col: &str,
        pat_names: &[String],
        body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
        let pad = "    ".repeat(indent);
        let release_temp = !body_retains_loop_alloc(self.module, body);
        let _ = writeln!(
            out,
            "{pad}}} else if ({col}.tag == PV_TEXT && {col}.as.s) {{"
        );
        let tp = self.fresh("tp");
        let tmark = self.fresh("tmark");
        let _ = writeln!(
            out,
            "{pad}    const unsigned char *{tp} = (const unsigned char *){col}.as.s;"
        );
        if release_temp {
            let _ = writeln!(
                out,
                "{pad}    prpl_arena_mark_t {tmark} = prpl_arena_save();"
            );
        }
        let _ = writeln!(out, "{pad}    while (*{tp}) {{");
        if release_temp {
            let _ = writeln!(out, "{pad}        prpl_arena_rewind({tmark});");
        }
        let clen = self.fresh("clen");
        let cbuf = self.fresh("cbuf");
        let _ = writeln!(out, "{pad}        size_t {clen} = 1;");
        let _ = writeln!(
            out,
            "{pad}        if ((*{tp} & 0xE0u) == 0xC0u && {tp}[1]) {clen} = 2; else if ((*{tp} & 0xF0u) == 0xE0u && {tp}[1] && {tp}[2]) {clen} = 3; else if ((*{tp} & 0xF8u) == 0xF0u && {tp}[1] && {tp}[2] && {tp}[3]) {clen} = 4;"
        );
        let _ = writeln!(
            out,
            "{pad}        char *{cbuf} = (char *)prpl_rt_alloc({clen} + 1); memcpy({cbuf}, {tp}, {clen}); {cbuf}[{clen}] = '\\0'; {tp} += {clen};"
        );
        self.local_vars.push(BTreeSet::new());
        if let Some(first) = pat_names.first() {
            let _ = writeln!(
                out,
                "{pad}        prpl_val_t prpl_v_{first} = pv_text({cbuf});"
            );
            let _ = writeln!(out, "{pad}        (void)prpl_v_{first};");
            if let Some(s) = self.local_vars.last_mut() {
                s.insert(first.clone());
            }
        }
        self.emit_block(out, body, indent + 2, in_fn);
        self.local_vars.pop();
        let _ = writeln!(out, "{pad}    }}");
        if release_temp {
            let _ = writeln!(out, "{pad}    prpl_arena_rewind({tmark});");
        }
    }

    fn emit_let(&mut self, out: &mut String, pad: &str, name: &str, ty: &Ty, value: &PirExpr) {
        let rv = self.emit_expr(out, value, pad);
        if let Some(pfx) = self.frame_prefix.clone() {
            self.declare_var(name);
            let _ = writeln!(out, "{pad}{pfx}prpl_v_{name} = pv_clone({rv});");
            return;
        }
        let needs_decl = !self.is_declared_in_cur_scope(name);
        self.declare_var(name);
        if needs_decl {
            let _ = writeln!(out, "{pad}prpl_val_t prpl_v_{name} = pv_clone({rv});");
        } else {
            let _ = writeln!(out, "{pad}prpl_v_{name} = pv_clone({rv});");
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
                if let Some(ref def_s) = f.default_text {
                    let _ = writeln!(
                        out,
                        "{pad}    if (pv_rec_get_field(prpl_v_{name}, \"{}\").tag == PV_NULL) pv_rec_set_mut(prpl_v_{name}.as.rec, \"{}\", pv_text(\"{}\"));",
                        f.name,
                        f.name,
                        escape_c_str(def_s)
                    );
                } else if let Some(def_i) = f.default_int {
                    let _ = writeln!(
                        out,
                        "{pad}    if (pv_rec_get_field(prpl_v_{name}, \"{}\").tag == PV_NULL) pv_rec_set_mut(prpl_v_{name}.as.rec, \"{}\", pv_int(INT64_C({def_i})));",
                        f.name, f.name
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
        let rv = self.emit_expr(out, value, pad);
        let lhs = self.var_ref(name);
        match op {
            AssignOp::Set => {
                let _ = writeln!(out, "{pad}{lhs} = pv_clone({rv});");
            }
            AssignOp::Add => {
                let _ = writeln!(out, "{pad}{lhs} = pv_add({lhs}, {rv}, 0);");
            }
            AssignOp::Sub => {
                let _ = writeln!(out, "{pad}{lhs} = pv_sub({lhs}, {rv}, 0);");
            }
            AssignOp::Mul => {
                let _ = writeln!(out, "{pad}{lhs} = pv_mul({lhs}, {rv}, 0);");
            }
            AssignOp::Div => {
                let _ = writeln!(out, "{pad}{lhs} = pv_div({lhs}, {rv}, 0);");
            }
        }
    }

    fn emit_assign_target(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        _op: AssignOp,
        value: &PirExpr,
    ) {
        let rv = self.emit_expr(out, value, pad);
        if let PirExpr::Index { base, index, .. } = target
            && let PirExpr::Var(bname, _) = base.as_ref()
        {
            let iv = self.emit_expr(out, index, pad);
            let lhs = self.var_ref(bname);
            let _ = writeln!(out, "{pad}{lhs} = pv_set_index({lhs}, {iv}, {rv}, 0);");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_if(
        &mut self,
        out: &mut String,
        pad: &str,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
        indent: usize,
        in_fn: bool,
    ) {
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

    pub(crate) fn emit_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
        match expr {
            PirExpr::Int(n) => format!("pv_int(INT64_C({n}))"),
            PirExpr::Float(f) => format!("pv_float({f:?})"),
            PirExpr::Bool(b) => format!("pv_bool({})", if *b { "true" } else { "false" }),
            PirExpr::Null => "pv_null()".to_owned(),
            PirExpr::Text(s) => format!("pv_text(\"{}\")", escape_c_str(s)),
            PirExpr::Var(name, _) => {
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
            PirExpr::ListLen(var) => {
                let vr = self.var_ref(var);
                format!("pv_attr({vr}, \"len\")")
            }
            PirExpr::Field { base, field, .. } => {
                let vr = self.var_ref(base);
                format!("pv_attr({vr}, \"{}\")", escape_c_str(field))
            }
            PirExpr::FieldExpr { base, field, .. } => {
                if let PirExpr::Var(ename, _) = base.as_ref()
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
            PirExpr::Format(parts) => {
                let arr = self.fresh("fmt");
                let mut elems = Vec::with_capacity(parts.len());
                for p in parts {
                    match p {
                        PirPrintPart::Lit(s) => {
                            elems.push(format!("pv_text(\"{}\")", escape_c_str(s)));
                        }
                        PirPrintPart::Expr(e, _) => elems.push(self.emit_expr(out, e, pad)),
                    }
                }
                let n = elems.len();
                let res = self.fresh("str");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {arr}[{n}] = {{ {} }};",
                    elems.join(", ")
                );
                let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_concat_parts({n}, {arr});");
                res
            }
            other => self.emit_complex_expr(out, other, pad),
        }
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
        format!("pv_builtin(\"{bname}\", 2, {arr}, 0)")
    }

    fn emit_complex_expr(&mut self, out: &mut String, expr: &PirExpr, pad: &str) -> String {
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
            PirExpr::Call { callee, args, .. } => self.emit_call(out, pad, callee, args),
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
            PirExpr::CheckRange {
                expr: inner,
                lo,
                hi,
                line,
            } => {
                let iv = self.emit_expr(out, inner, pad);
                let (hlo, lv) = lo.map_or(("false", 0.0), |v| ("true", v));
                let (hhi, hv) = hi.map_or(("false", 0.0), |v| ("true", v));
                format!("pv_check_range({iv}, {hlo}, {lv:?}, {hhi}, {hv:?}, {line})")
            }
            PirExpr::Lambda { params, body, .. } => self.emit_lambda(out, pad, params, body),
            PirExpr::Spread(inner) => self.emit_expr(out, inner, pad),
            PirExpr::ForExpr(stmt) => self.emit_for_expr(out, pad, stmt),
            other => {
                self.errors
                    .push(format!("unsupported C11 PIR expression: {other:?}"));
                "pv_null()".to_owned()
            }
        }
    }

    fn emit_for_expr(&mut self, out: &mut String, pad: &str, stmt: &PirStmt) -> String {
        let res = self.fresh("fres");
        let _ = writeln!(out, "{pad}prpl_val_t {res} = pv_list_new();");
        let prev = self.yield_target.replace(res.clone());
        let indent = pad.len() / 4;
        self.emit_stmt(out, stmt, indent, true);
        self.yield_target = prev;
        let _ = writeln!(out, "{pad}pv_mem_account(pv_mem_size_val({res}));");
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
                        "{pad}pv_rec_set_mut({rv}.as.rec, \"{}\", {vv});",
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
                let inc_s = if *inclusive { "true" } else { "false" };
                let sl = self.fresh("sl");
                let _ = writeln!(
                    out,
                    "{pad}prpl_val_t {sl} = pv_slice_ex({cur}, {hlo}, {lov}, {hhi}, {hiv}, {inc_s});"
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
                let row_v = format!("{sl}.as.list->items[{k}]");
                let sub = self.emit_axes_rec(out, &ip, &row_v, rest);
                let _ = writeln!(out, "{ip}pv_list_push_mut({res}.as.list, {sub});");
                let _ = writeln!(out, "{pad}}}");
                res
            }
        }
    }

    fn emit_binary(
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

    fn emit_call(&mut self, out: &mut String, pad: &str, callee: &str, args: &[PirExpr]) -> String {
        if callee == "sizeof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && self.module.records.contains_key(tname)
        {
            return format!("pv_int((int64_t)sizeof(prpl_rec_{tname}))");
        }
        if callee == "offsetof"
            && let Some(PirExpr::Var(tname, _)) = args.first()
            && let Some(PirExpr::Text(fname)) = args.get(1)
            && self.module.records.contains_key(tname)
        {
            return format!("pv_int((int64_t)offsetof(prpl_rec_{tname}, {fname}))");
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
            let mut ex_args = Vec::with_capacity(args.len());
            for (arg, (_, ty)) in args.iter().zip(ex.params.iter()) {
                let v = self.emit_expr(out, arg, pad);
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
            return match ex.ret {
                Ty::Float => format!("pv_float({call})"),
                Ty::Bool => format!("pv_bool({call})"),
                Ty::Text => format!("pv_text({call})"),
                Ty::Void => format!("({call}, pv_null())"),
                _ => format!("pv_int({call})"),
            };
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
            return format!("pv_builtin(\"{}\", {an}, {av}, 0)", escape_c_str(callee));
        }
        self.errors.push(format!(
            "unsupported native C11 call '{callee}' (no runtime implementation)"
        ));
        "pv_null()".to_owned()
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
            if matches!(
                mname.as_str(),
                "queue"
                    | "board"
                    | "bits"
                    | "http"
                    | "db"
                    | "testing"
                    | "html"
                    | "text"
                    | "stats"
                    | "json"
                    | "csv"
                    | "mem"
            ) {
                if !is_known_std_method(mname, method) {
                    self.errors
                        .push(format!("unsupported native C11 call '{mname}.{method}'"));
                    return "pv_null()".to_owned();
                }
                let (an, av) = self.emit_arg_list(out, pad, args);
                let em = escape_c_str(method);
                return match mname.as_str() {
                    "queue" => format!("pv_std_queue(\"{em}\", {an}, {av}, 0)"),
                    "board" => format!("pv_std_board(\"{em}\", {an}, {av})"),
                    "bits" => format!("pv_std_bits(\"{em}\", {an}, {av})"),
                    "http" => format!("pv_std_http(\"{em}\", {an}, {av})"),
                    "db" => format!("pv_std_db(\"{em}\", {an}, {av})"),
                    "html" => format!("pv_std_html(\"{em}\", {an}, {av})"),
                    "text" => format!("pv_std_text(\"{em}\", {an}, {av})"),
                    "stats" => format!("pv_std_stats(\"{em}\", {an}, {av})"),
                    "json" => format!("pv_std_json(\"{em}\", {an}, {av})"),
                    "csv" => format!("pv_std_csv(\"{em}\", {an}, {av})"),
                    "mem" => format!("pv_std_mem(\"{em}\", {an}, {av})"),
                    _ => format!("pv_std_testing(\"{em}\", {an}, {av})"),
                };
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
        format!(
            "pv_method({rv}, \"{}\", {an}, {av}, 0)",
            escape_c_str(method)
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
        let mb = self.fresh("mb");
        let muf = self.fresh("muf");
        let _ = writeln!(out, "{pad}prpl_val_t {mres} = pv_null();");
        let _ = writeln!(out, "{pad}prpl_mem_budget_t {mb};");
        let _ = writeln!(out, "{pad}memset(&{mb}, 0, sizeof({mb}));");
        let _ = writeln!(out, "{pad}{mb}.limit = pv_parse_mem_bytes({lv});");
        let _ = writeln!(
            out,
            "{pad}if (g_prpl_global_budget >= 0 && {mb}.limit > g_prpl_global_budget) {mb}.limit = g_prpl_global_budget;"
        );
        let _ = writeln!(out, "{pad}{mb}.prev = g_prpl_mem;");
        let _ = writeln!(out, "{pad}g_prpl_mem = &{mb};");
        let _ = writeln!(out, "{pad}prpl_unwind_frame_t {muf};");
        let _ = writeln!(out, "{pad}memset(&{muf}, 0, sizeof({muf}));");
        let _ = writeln!(out, "{pad}{muf}.prev = g_prpl_unwind;");
        let _ = writeln!(out, "{pad}g_prpl_unwind = &{muf};");
        let _ = writeln!(out, "{pad}if (setjmp({muf}.jb) == 0) {{");
        let _ = writeln!(out, "{pad}    {mres} = pv_call_val({fv}, 0, NULL);");
        let _ = writeln!(out, "{pad}}}");
        let _ = writeln!(out, "{pad}g_prpl_unwind = {muf}.prev;");
        let _ = writeln!(out, "{pad}g_prpl_mem = {mb}.prev;");
        let _ = writeln!(out, "{pad}if ({mb}.used > 0) pv_mem_release({mb}.used);");
        let _ = writeln!(out, "{pad}if ({mb}.tripped) {{");
        let _ = writeln!(out, "{pad}    g_prpl_in_fault = false;");
        let _ = writeln!(
            out,
            "{pad}    {mres} = pv_make_mem_full({mb}.needed, {mb}.limit);"
        );
        let _ = writeln!(out, "{pad}}} else if (g_prpl_in_fault) {{");
        let _ = writeln!(out, "{pad}    prpl_rethrow_fault();");
        let _ = writeln!(out, "{pad}}}");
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
                let _ = writeln!(out, "{ip}return {rv};");
            }
            PirOrAction::Exit(opt) => {
                if let Some(e) = opt {
                    let mv = self.emit_expr(out, e, &ip);
                    let _ = writeln!(out, "{ip}fprintf(stderr, \"%s\\n\", pv_to_str({mv}));");
                }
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
                    "int" => format!("pv_bool({tmp}.tag == PV_INT)"),
                    "float" => format!("pv_bool({tmp}.tag == PV_FLOAT)"),
                    "bool" => format!("pv_bool({tmp}.tag == PV_BOOL)"),
                    "text" => format!("pv_bool({tmp}.tag == PV_TEXT)"),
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
                "    prpl_val_t prpl_v_{pname} = ({idx} < _argc) ? _argv[{idx}] : pv_null();"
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

    pub(crate) fn declare_var(&mut self, name: &str) {
        if let Some(s) = self.local_vars.last_mut() {
            s.insert(name.to_owned());
        }
    }

    fn push_scope_var(&mut self, name: &str) {
        let mut s = BTreeSet::new();
        s.insert(name.to_owned());
        self.local_vars.push(s);
    }

    fn is_declared_in_cur_scope(&self, name: &str) -> bool {
        self.local_vars.last().is_some_and(|s| s.contains(name))
    }

    fn is_any_local(&self, name: &str) -> bool {
        self.local_vars.iter().any(|s| s.contains(name))
    }

    pub(crate) fn var_ref(&self, name: &str) -> String {
        if let Some(ref pfx) = self.frame_prefix {
            format!("{pfx}prpl_v_{name}")
        } else if self.mut_ref_vars.contains(name) {
            format!("(*prpl_p_{name})")
        } else {
            format!("prpl_v_{name}")
        }
    }
}

fn expr_is_pure_scalar(e: &PirExpr) -> bool {
    match e {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::ListLen(_) => true,
        PirExpr::Var(_, ty)
        | PirExpr::Field { ty, .. }
        | PirExpr::FieldExpr { ty, .. }
        | PirExpr::Call { ret_ty: ty, .. }
        | PirExpr::MethodCall { ret_ty: ty, .. } => matches!(ty, Ty::Int | Ty::Float | Ty::Bool),
        PirExpr::Unary { expr, .. } => expr_is_pure_scalar(expr),
        PirExpr::Binary {
            left, right, ty, ..
        } => {
            matches!(ty, Ty::Int | Ty::Float | Ty::Bool)
                && expr_is_pure_scalar(left)
                && expr_is_pure_scalar(right)
        }
        _ => false,
    }
}

fn expr_may_mutate_outer(module: &PirModule, e: &PirExpr) -> bool {
    match e {
        PirExpr::Call { callee, args, .. } => {
            let fn_mutates = module
                .functions
                .iter()
                .any(|f| f.name == *callee && f.mut_params.iter().any(|m| *m))
                || module.externs.iter().any(|ex| ex.name == *callee);
            fn_mutates || args.iter().any(|a| expr_may_mutate_outer(module, a))
        }
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            matches!(
                method.as_str(),
                "push" | "put" | "set" | "mock" | "mock_down" | "pop" | "run"
            ) || expr_may_mutate_outer(module, receiver)
                || args.iter().any(|a| expr_may_mutate_outer(module, a))
        }
        PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => true,
        PirExpr::Unary { expr, .. }
        | PirExpr::As { expr, .. }
        | PirExpr::CheckRange { expr, .. }
        | PirExpr::Is { expr, .. }
        | PirExpr::Spread(expr) => expr_may_mutate_outer(module, expr),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        }
        | PirExpr::Range {
            start: left,
            end: right,
            ..
        } => expr_may_mutate_outer(module, left) || expr_may_mutate_outer(module, right),
        PirExpr::OrElse { left, fallback, .. } => {
            expr_may_mutate_outer(module, left) || expr_may_mutate_outer(module, fallback)
        }
        PirExpr::List { items, .. } => items
            .iter()
            .any(|(_, it)| expr_may_mutate_outer(module, it)),
        PirExpr::RecordLit { fields, .. } => fields.iter().any(|f| match f {
            PirRecordField::Spread(ex) | PirRecordField::Field { value: ex, .. } => {
                expr_may_mutate_outer(module, ex)
            }
        }),
        PirExpr::Format(parts) => parts.iter().any(|p| match p {
            PirPrintPart::Expr(ex, _) => expr_may_mutate_outer(module, ex),
            PirPrintPart::Lit(_) => false,
        }),
        PirExpr::FieldExpr { base, .. } => expr_may_mutate_outer(module, base),
        PirExpr::Slice { base, items, .. } => {
            expr_may_mutate_outer(module, base)
                || items.iter().any(|it| match it {
                    PirIndexItem::Single(ex) => expr_may_mutate_outer(module, ex),
                    PirIndexItem::Slice { start, end, .. } => {
                        start
                            .as_deref()
                            .is_some_and(|s| expr_may_mutate_outer(module, s))
                            || end
                                .as_deref()
                                .is_some_and(|e| expr_may_mutate_outer(module, e))
                    }
                })
        }
        PirExpr::ForExpr(stmt) => stmt_may_mutate_outer(module, stmt),
        _ => false,
    }
}

fn stmt_may_mutate_outer(module: &PirModule, s: &PirStmt) -> bool {
    match s {
        PirStmt::Assign { .. } | PirStmt::AssignTarget { .. } | PirStmt::Defer(_) => true,
        PirStmt::Let { value, .. }
        | PirStmt::LetPattern { value, .. }
        | PirStmt::Expr(value)
        | PirStmt::Yield(value) => expr_may_mutate_outer(module, value),
        PirStmt::Return(Some(v)) => expr_may_mutate_outer(module, v),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_may_mutate_outer(module, cond)
                || then_body.iter().any(|st| stmt_may_mutate_outer(module, st))
                || else_body.iter().any(|st| stmt_may_mutate_outer(module, st))
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => body.iter().any(|st| stmt_may_mutate_outer(module, st)),
        _ => false,
    }
}

fn body_retains_loop_alloc(module: &PirModule, stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::Yield(_)
        | PirStmt::Return(_)
        | PirStmt::AssignTarget { .. }
        | PirStmt::Defer(_) => true,
        PirStmt::Assign { op, value, .. } => {
            let scalar_arith = matches!(
                op,
                AssignOp::Add | AssignOp::Sub | AssignOp::Mul | AssignOp::Div
            ) && expr_is_pure_scalar(value);
            let scalar_set = *op == AssignOp::Set && expr_is_pure_scalar(value);
            !(scalar_arith || scalar_set) || expr_may_mutate_outer(module, value)
        }
        PirStmt::Let { value, .. } | PirStmt::LetPattern { value, .. } | PirStmt::Expr(value) => {
            expr_may_mutate_outer(module, value)
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            expr_may_mutate_outer(module, cond)
                || body_retains_loop_alloc(module, then_body)
                || body_retains_loop_alloc(module, else_body)
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => body_retains_loop_alloc(module, body),
        _ => false,
    })
}

fn fn_needs_wrapper(f: &PirFn) -> bool {
    !f.decorators.is_empty()
        || f.is_isolated
        || f.is_checkpoint
        || f.stage_name.is_some()
        || f.span_name.is_some()
}

fn emit_stage_server_dispatch(out: &mut String, module: &PirModule) {
    let stages: Vec<(&str, String)> = module
        .functions
        .iter()
        .filter_map(|f| {
            let st = f.stage_name.as_deref()?;
            if f.mut_params.iter().any(|m| *m) {
                return None;
            }
            Some((st, c_fn_ident(&f.name)))
        })
        .collect();
    if stages.is_empty() {
        return;
    }
    out.push_str(
        "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n\
         \x20   const char *_srv_stage = NULL;\n\
         \x20   const char *_srv_listen = \"0.0.0.0:9001\";\n\
         \x20   for (int _si = 1; _si + 1 < _c_argc; ++_si) {\n\
         \x20       if (strcmp(_c_argv[_si], \"--serve-stage\") == 0) { _srv_stage = _c_argv[++_si]; }\n\
         \x20       else if (strcmp(_c_argv[_si], \"--listen\") == 0) { _srv_listen = _c_argv[++_si]; }\n\
         \x20   }\n\
         \x20   if (_srv_stage) {\n",
    );
    for (st, cid) in &stages {
        let est = escape_c_str(st);
        let _ = writeln!(
            out,
            "        if (strcmp(_srv_stage, \"{est}\") == 0) return prpl_stage_serve_loop(_srv_listen, \"{est}\", prpl_fn_raw_{cid});"
        );
    }
    out.push_str(
        "        fprintf(stderr, \"Unknown @stage '%s'\\n\", _srv_stage);\n\
         \x20       return 3;\n\
         \x20   }\n\
         #endif\n",
    );
}

fn fn_raw_c_signature(f: &PirFn, cid: &str) -> String {
    if f.mut_params.iter().any(|m| *m) {
        let params = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_val_t *prpl_p_{n}")
                } else {
                    format!("prpl_val_t prpl_v_{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("static prpl_val_t prpl_fn_raw_{cid}({params})")
    } else {
        format!(
            "static prpl_val_t prpl_fn_raw_{cid}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
        )
    }
}

fn emit_fn_wrapper(out: &mut String, f: &PirFn, is_ov: bool, cid: &str) {
    let pub_sig = fn_c_signature(f, is_ov);
    let _ = writeln!(out, "{pub_sig} {{");
    let has_mut = f.mut_params.iter().any(|m| *m);
    if !has_mut {
        out.push_str("    (void)_env;\n");
    }
    if let Some(st) = &f.stage_name
        && !has_mut
    {
        emit_stage_rpc_check(out, st);
    }
    let eff_span = f
        .span_name
        .clone()
        .or_else(|| f.stage_name.as_ref().map(|s| format!("stage.{s}")));
    if let Some(sname) = &eff_span {
        let _ = writeln!(
            out,
            "    prpl_otel_span_t _osp = prpl_otel_span_enter(\"{}\");",
            escape_c_str(sname)
        );
    }
    if has_mut {
        let pass: Vec<String> = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_p_{n}")
                } else {
                    format!("prpl_v_{n}")
                }
            })
            .collect();
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}({});",
            pass.join(", ")
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
        return;
    }
    if f.is_isolated {
        out.push_str(
            "    prpl_val_t _res = pv_null();\n    prpl_unwind_frame_t _iso;\n    memset(&_iso, 0, sizeof(_iso));\n    _iso.prev = g_prpl_unwind;\n    g_prpl_unwind = &_iso;\n    if (setjmp(_iso.jb) == 0) {\n",
        );
        let _ = writeln!(
            out,
            "        _res = prpl_fn_raw_{cid}(_env, _argc, _argv);\n    }}\n    if (g_prpl_in_fault) {{\n        g_prpl_in_fault = false;\n        _res = pv_err(\"Fault\", g_prpl_fault_msg);\n    }}\n    g_prpl_unwind = _iso.prev;"
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    } else if !f.decorators.is_empty() {
        let _ = writeln!(out, "    prpl_val_t _w = pv_fn(prpl_fn_raw_{cid}, NULL);");
        for dec in f.decorators.iter().rev() {
            let dcid = c_fn_ident(dec);
            let _ = writeln!(out, "    _w = prpl_fn_{dcid}(NULL, 1, &_w);");
        }
        out.push_str("    prpl_val_t _res = pv_call_val(_w, _argc, _argv);\n");
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    } else {
        let _ = writeln!(
            out,
            "    prpl_val_t _res = prpl_fn_raw_{cid}(_env, _argc, _argv);"
        );
        emit_wrapper_epilogue(out, f, eff_span.is_some());
    }
}

fn emit_stage_rpc_check(out: &mut String, stage_name: &str) {
    let est = escape_c_str(stage_name);
    let upper: String = stage_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let _ = writeln!(
        out,
        "#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n\
         \x20   const char *_fail_st = getenv(\"PRPL_FAIL_STAGE\");\n\
         \x20   if (_fail_st && strcmp(_fail_st, \"{est}\") == 0) return prpl_stage_make_node_err(\"Disconnected\", \"stage failed\");\n\
         \x20   const char *_st_addr = getenv(\"PRPL_STAGE_{upper}_ADDR\");\n\
         \x20   if (!_st_addr || !_st_addr[0]) _st_addr = getenv(\"PRPL_STAGE_ADDR\");\n\
         \x20   if (_st_addr && _st_addr[0]) return prpl_stage_client_call(\"{est}\", _st_addr, _argc, _argv);\n\
         #endif"
    );
}

fn emit_wrapper_epilogue(out: &mut String, f: &PirFn, has_span: bool) {
    if f.is_checkpoint {
        let _ = writeln!(
            out,
            "    prpl_checkpoint_emit_json(\"{}\", _res);",
            escape_c_str(&f.name)
        );
    }
    if has_span {
        out.push_str("    prpl_otel_span_exit(&_osp);\n");
    }
    out.push_str("    return _res;\n}\n\n");
}

fn fn_c_signature(f: &PirFn, is_overload: bool) -> String {
    let cid = c_fn_ident(&f.name);
    let suffix = if is_overload { "__impl" } else { "" };
    if f.mut_params.iter().any(|m| *m) {
        let params = f
            .params
            .iter()
            .zip(f.mut_params.iter())
            .map(|((n, _), is_m)| {
                if *is_m {
                    format!("prpl_val_t *prpl_p_{n}")
                } else {
                    format!("prpl_val_t prpl_v_{n}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("static prpl_val_t prpl_fn_{cid}{suffix}({params})")
    } else {
        format!(
            "static prpl_val_t prpl_fn_{cid}{suffix}(prpl_vrec_t *_env, int _argc, const prpl_val_t *_argv)"
        )
    }
}

fn scalar_c_type(ty: &Ty) -> &'static str {
    match ty {
        Ty::Float => "double",
        Ty::Bool => "bool",
        Ty::Text => "const char *",
        _ => "int64_t",
    }
}

fn emit_val_csv_loader(out: &mut String, schema: &RecordSchema) {
    let name = &schema.name;
    let fc = schema.fields.len();
    let _ = writeln!(
        out,
        "static prpl_val_t pv_load_csv_{name}(const char *path) {{"
    );
    out.push_str(
        "#ifdef PRPL_WASM_NO_FS\n\
         \x20   (void)path; return pv_err(\"ValidationError\", \"filesystem capability disabled\");\n\
         #else\n\
         \x20   FILE *fp = fopen(path, \"r\");\n\
         \x20   if (!fp) return pv_err(\"ValidationError\", \"cannot open csv\");\n\
         \x20   char buf[4096];\n\
         \x20   if (!fgets(buf, (int)sizeof(buf), fp)) { fclose(fp); return pv_err(\"ValidationError\", \"empty csv\"); }\n\
         \x20   prpl_chomp(buf);\n",
    );
    let _ = writeln!(out, "    int col_idx[{fc}];");
    let _ = writeln!(out, "    for (int i = 0; i < {fc}; ++i) col_idx[i] = -1;");
    out.push_str(
        "    int c = 0; char *tok = buf;\n\
         \x20   while (tok) { char *comma = strchr(tok, ','); if (comma) *comma = '\\0';\n",
    );
    for (idx, f) in schema.fields.iter().enumerate() {
        let _ = writeln!(
            out,
            "        if (strcmp(tok, \"{}\") == 0) col_idx[{idx}] = c;",
            f.name
        );
    }
    out.push_str(
        "        tok = comma ? comma + 1 : NULL; c++; }\n\
         \x20   prpl_val_t rows = pv_list_new();\n\
         \x20   while (fgets(buf, (int)sizeof(buf), fp)) {\n\
         \x20       prpl_chomp(buf); if (buf[0] == '\\0') continue;\n\
         \x20       char *cols[64]; int nc = 0; char *p = buf;\n\
         \x20       while (p && nc < 64) { char *cm = strchr(p, ','); if (cm) *cm = '\\0'; cols[nc++] = p; p = cm ? cm + 1 : NULL; }\n\
         \x20       prpl_val_t rec = pv_rec_new();\n",
    );
    for (idx, f) in schema.fields.iter().enumerate() {
        emit_csv_field_assign(out, idx, f);
    }
    out.push_str("        pv_list_push_mut(rows.as.list, rec);\n    }\n    fclose(fp);\n    return rows;\n#endif\n}\n\n");
}

fn emit_csv_field_assign(out: &mut String, idx: usize, f: &prpl_check::FieldInfo) {
    let _ = writeln!(
        out,
        "        const char *raw_{idx} = (col_idx[{idx}] >= 0 && col_idx[{idx}] < nc) ? cols[col_idx[{idx}]] : \"\";"
    );
    match f.ty {
        Ty::Int => {
            let def = f.default_int.unwrap_or(0);
            let _ = writeln!(
                out,
                "        int64_t val_{idx} = raw_{idx}[0] ? strtoll(raw_{idx}, NULL, 10) : INT64_C({def});\n        pv_rec_set_mut(rec.as.rec, \"{}\", pv_int(val_{idx}));",
                f.name
            );
        }
        Ty::Float => {
            let _ = writeln!(
                out,
                "        pv_rec_set_mut(rec.as.rec, \"{}\", pv_float(strtod(raw_{idx}, NULL)));",
                f.name
            );
        }
        Ty::Bool => {
            let _ = writeln!(
                out,
                "        pv_rec_set_mut(rec.as.rec, \"{}\", pv_bool(strcmp(raw_{idx}, \"true\") == 0));",
                f.name
            );
        }
        _ => {
            let def = f.default_text.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "        const char *str_{idx} = raw_{idx}[0] ? prpl_rt_strdup(raw_{idx}) : \"{}\";\n        pv_rec_set_mut(rec.as.rec, \"{}\", pv_text(str_{idx}));",
                escape_c_str(def),
                f.name
            );
        }
    }
}

fn is_known_c11_builtin(name: &str) -> bool {
    matches!(
        name,
        "len"
            | "byte_len"
            | "div"
            | "float"
            | "int"
            | "text"
            | "is_ok"
            | "is_err"
            | "abs"
            | "sqrt"
            | "floor"
            | "round"
            | "sum"
            | "mean"
            | "sort"
            | "filter"
            | "map"
            | "take"
            | "collect"
            | "sleep"
            | "first"
            | "range"
            | "crc32"
            | "matmul"
            | "read"
            | "read_lines"
            | "read_chunks"
            | "now_ns"
            | "now_ms"
            | "write"
            | "env"
            | "any"
    )
}

fn is_known_std_method(module: &str, method: &str) -> bool {
    match module {
        "queue" => matches!(method, "ring" | "push" | "pop" | "items" | "len"),
        "board" => matches!(method, "open" | "put" | "get" | "get_or_make"),
        "bits" => matches!(
            method,
            "add_carry"
                | "and"
                | "or"
                | "xor"
                | "shl"
                | "shr"
                | "not"
                | "wrap_add"
                | "wrap_sub"
                | "wrap_mul"
        ),
        "http" => matches!(method, "get"),
        "db" => matches!(method, "query" | "query_with"),
        "testing" => matches!(
            method,
            "mock" | "mock_down" | "tempdir" | "run" | "snapshot"
        ),
        "html" => matches!(method, "escape"),
        "text" => matches!(
            method,
            "trim" | "upper" | "lower" | "replace" | "join" | "split"
        ),
        "stats" => matches!(method, "mean" | "median" | "variance" | "stddev"),
        "json" => matches!(method, "parse" | "format"),
        "csv" => matches!(method, "parse"),
        "mem" => matches!(method, "rss_bytes" | "used" | "peak"),
        _ => false,
    }
}
