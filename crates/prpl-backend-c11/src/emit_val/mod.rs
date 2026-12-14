//! Strict ISO C11 value-based `Sync` emitter (`Task 6.6`):
//! lowers full Level 1–3 `Sync` PIR (expressions, statements, structs, `sizeof`/`offsetof`,
//! `extern fn`, closures, nested destructuring, spread, negative indexing/slicing,
//! `if ... is`, `T or E`, `defer`, `for`/`skip`/`stop`, CSV validation, and Day-1 methods)
//! without GNU extensions (`-std=c11 -Wall -Wextra -Werror`, ASan+LSan+UBSan clean).

mod data;
mod expr;
mod helpers;
mod stmt;
mod unboxed;

use crate::c_runtime::push_c_runtime;
use crate::c_runtime_std::push_c_runtime_std;
use crate::emit_val_ext::{c_fn_ident, emit_overload_dispatchers};
use crate::{C11_PREAMBLE, STATE_MACHINE_RUNTIME, emit_build_meta, escape_c_str};
use helpers::{
    emit_fn_wrapper, emit_stage_server_dispatch, emit_val_csv_loader, fn_c_signature,
    fn_needs_wrapper, fn_raw_c_signature, scalar_c_type,
};
use prpl_check::{RecordSchema, Ty};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, PirTest};
use prpl_syntax::ast::BinOp;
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
        if (f.name == "main" && !f.params.is_empty())
            || f.has_rest_param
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
    unboxed_sigs: BTreeMap<String, unboxed::UnboxedSig>,
    hoisted_lambdas: String,
    uses_data: bool,
    pub(crate) schema_functions: BTreeMap<String, String>,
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
        let unboxed_sigs = unboxed::analyze_unboxed_fns(module, &overloaded_bases);
        Self {
            module,
            fn_names,
            overloaded_bases,
            fn_mut_params,
            unboxed_sigs,
            hoisted_lambdas: String::new(),
            uses_data: false,
            schema_functions: BTreeMap::new(),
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
        main_buf.push_str("    int _main_rc = 0;\n");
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
                    "    prpl_val_t _cli_args = pv_list_new();\n    for (int _ai = 1; _ai < _c_argc; ++_ai) pv_list_push_mut(_cli_args.as.list, pv_text(_c_argv[_ai]));\n    prpl_val_t _margv[1] = { _cli_args };\n    prpl_val_t _mret = prpl_fn_main(NULL, 1, _margv);\n    if (_mret.tag == PV_INT) _main_rc = (int)_mret.as.i;\n",
                );
            }
        }
        main_buf.push_str(
            "    prpl_otel_span_exit(&_root_span);\n    prpl_otel_rt_flush();\n    return _main_rc;\n}\n",
        );

        let (schema_decls, schemas) = crate::emit_val_ext::emit_nested_schemas(self);
        if !self.errors.is_empty() {
            return Err(self.errors.join("; "));
        }
        let mut out = head;
        if self.uses_data {
            data::append_codecs(&mut out);
        }
        out.push_str(&schema_decls);
        out.push_str(&self.hoisted_lambdas);
        out.push_str(&schemas);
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
        push_c_runtime(&mut head);
        push_c_runtime_std(&mut head);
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
        for (uname, usig) in &self.unboxed_sigs {
            unboxed::emit_unboxed_proto(&mut head, uname, usig);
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
        if let Some(usig) = self.unboxed_sigs.get(&f.name) {
            unboxed::emit_unboxed_fn_and_bridge(out, f, usig, &self.unboxed_sigs);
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

    pub(crate) fn declare_var(&mut self, name: &str) {
        if let Some(s) = self.local_vars.last_mut() {
            s.insert(name.to_owned());
        }
    }

    pub(super) fn push_scope_var(&mut self, name: &str) {
        let mut s = BTreeSet::new();
        s.insert(name.to_owned());
        self.local_vars.push(s);
    }

    pub(super) fn is_declared_in_cur_scope(&self, name: &str) -> bool {
        self.local_vars.last().is_some_and(|s| s.contains(name))
    }

    pub(super) fn is_any_local(&self, name: &str) -> bool {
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
