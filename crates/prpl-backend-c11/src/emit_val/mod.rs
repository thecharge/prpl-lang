//! Strict ISO C11 value-based `Sync` emitter (`Task 6.6`):
//! lowers full Level 1–3 `Sync` PIR (expressions, statements, structs, `sizeof`/`offsetof`,
//! `extern fn`, closures, nested destructuring, spread, negative indexing/slicing,
//! `if ... is`, `T or E`, `defer`, `for`/`skip`/`stop`, CSV validation, and Day-1 methods)
//! without GNU extensions (`-std=c11 -Wall -Wextra -Werror`, ASan+LSan+UBSan clean).

mod arguments;
mod comprehension;
mod data;
mod expr;
mod guards;
pub(crate) mod helpers;
mod http_schema;
mod math;
mod module_bindings;
mod packages;
mod record_ranges;
pub(crate) mod record_schema;
pub(crate) mod record_store;
mod router;
mod stmt;
mod words;
pub(crate) use stmt::array_matches;
mod units;
mod units_parse;
pub(crate) use units::emit_units;
mod unboxed;

use crate::c_runtime::push_c_runtime_with_external_unicode;
use crate::c_runtime_std::{StdRuntimeFeatures, push_c_runtime_std_for};
use crate::emit_val_ext::{c_fn_ident, emit_overload_dispatchers};
use crate::{STATE_MACHINE_RUNTIME, emit_build_meta, escape_c_str, push_preamble};
use helpers::needs_member_names;
use helpers::{
    emit_fn_wrapper, emit_stage_server_dispatch, fn_c_signature, fn_needs_wrapper,
    fn_raw_c_signature, scalar_c_type,
};
use prpl_check::{RecordSchema, Ty};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, PirTest};
use prpl_syntax::ast::BinOp;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Return true when a `Sync` module uses rich value features that benefit from
/// the full `prpl_val_t` strict ISO C11 emitter (`Task 6.6`).
pub fn needs_value_emitter(module: &PirModule, test_index: Option<usize>) -> bool {
    if module.records.values().any(helpers::needs_member_names) {
        return true;
    }
    if !module_bindings::captured(module).is_empty() {
        return true;
    }
    let has_constrained_type_check = module.type_checks.values().any(|tc| {
        tc.limits.is_some() || tc.check.is_some() || tc.fields.iter().any(|f| f.limits.is_some())
    });
    if !module.enums.is_empty() || !module.externs.is_empty() || has_constrained_type_check {
        return true;
    }
    if module.functions.iter().any(function_needs_values) {
        return true;
    }
    if test_index.is_some() && !module.main_stmts.is_empty() {
        return true;
    }
    let stmts = match test_index {
        Some(i) => module.tests.get(i).map_or(&[][..], |t| t.body.as_slice()),
        None => module.main_stmts.as_slice(),
    };
    stmts_need_val(stmts)
}

fn member_name(renamed: bool, idx: usize, name: &str) -> String {
    if renamed {
        format!("prpl_member_{idx}")
    } else {
        name.to_owned()
    }
}

fn requires_call_wrapper(f: &PirFn) -> bool {
    f.mut_params.contains(&true) || has_call_modifiers(f)
}

fn has_call_modifiers(f: &PirFn) -> bool {
    f.has_rest_param
        || f.has_quantity_signature
        || !f.arrays.params.is_empty()
        || f.arrays.result.is_some()
        || f.param_defaults.iter().any(Option::is_some)
        || f.is_isolated
        || f.is_checkpoint
        || f.stage_name.is_some()
        || f.span_name.is_some()
        || !f.decorators.is_empty()
}

fn function_needs_values(f: &PirFn) -> bool {
    (f.name == "main" && !f.params.is_empty())
        || helpers::is_known_c11_builtin(&f.name)
        || requires_call_wrapper(f)
        || f.name.contains('$')
        || if f.is_generator {
            !crate::statemachine::can_use_frame(f)
        } else {
            f.wait_kind == prpl_check::WaitKind::MayWait || stmts_need_val(&f.body)
        }
}

struct NeedsValueEmitter;

impl prpl_pir::visit::Visitor for NeedsValueEmitter {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            // Even a literal defer needs an unwind frame when a later operation faults.
            PirStmt::Defer(_)
            | PirStmt::LetPattern { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::MemLimit { .. }
            | PirStmt::Let {
                ty: Ty::Unknown | Ty::List(_) | Ty::Data,
                ..
            } => return Err(()),
            PirStmt::Exit(Some(expr)) if !matches!(expr, PirExpr::Text(_)) => return Err(()),
            PirStmt::Assert { message, .. } if !matches!(message, PirExpr::Text(_)) => {
                return Err(());
            }
            PirStmt::Assign { op, value, ty, .. }
                if op.binary().is_some()
                    && (value.is_text() || matches!(ty, Ty::Text | Ty::Decimal | Ty::List(_))) =>
            {
                return Err(());
            }
            PirStmt::Print(parts)
                if parts.iter().any(|part| {
                    matches!(
                        part,
                        PirPrintPart::Expr(_, Ty::Unknown | Ty::List(_) | Ty::Float)
                    ) || matches!(part, PirPrintPart::Lit(s) if s.contains('\0'))
                }) =>
            {
                return Err(());
            }
            _ => {}
        }
        prpl_pir::visit::walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if expr_needs_val(expr) {
            Err(())
        } else {
            Ok(())
        }
    }
}

fn stmts_need_val(stmts: &[PirStmt]) -> bool {
    use prpl_pir::visit::Visitor;
    // The scalar emitter has no fault unwinder. It can replay literal cleanup
    // only when the rest of the outer scope is guaranteed to fall through.
    let first = stmts
        .iter()
        .position(|stmt| matches!(stmt, PirStmt::Defer(_)))
        .unwrap_or(stmts.len());
    let (body, tail) = stmts.split_at(first);
    NeedsValueEmitter.block(body).is_err()
        || tail.iter().any(|stmt| match stmt {
            PirStmt::Defer(expr) => !literal_cleanup(expr),
            PirStmt::Print(parts) => !parts.iter().all(|part| match part {
                PirPrintPart::Lit(s) => !s.contains('\0'),
                PirPrintPart::Expr(expr, _) => matches!(expr, PirExpr::Int(_) | PirExpr::Bool(_)),
            }),
            _ => true,
        })
}

pub(crate) fn literal_cleanup(expr: &PirExpr) -> bool {
    matches!(expr, PirExpr::Call { callee, args, .. }
        if callee == "print" && matches!(args.as_slice(), [PirExpr::Text(s)] if !s.contains('\0')))
}

fn expr_needs_val(expr: &PirExpr) -> bool {
    match expr {
        PirExpr::Text(s) => s.contains('\0'),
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
        | PirExpr::Decimal(_)
        | PirExpr::Quantity { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Word { .. }
        | PirExpr::Is { .. }
        | PirExpr::OrElse { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(..)
        | PirExpr::Index { .. } => true,
        PirExpr::Call { callee, args, .. } => {
            matches!(
                callee.as_str(),
                "sizeof"
                    | "offsetof"
                    | prpl_check::test_tiers::IO_GUARD
                    | prpl_syntax::coverage::HIT
            ) || (helpers::is_known_c11_builtin(callee)
                && !matches!(
                    callee.as_str(),
                    "abs" | "sqrt" | "dot_i8" | "norm2_i8" | "div" | "fill"
                ))
                || args.iter().any(expr_needs_val)
        }
        PirExpr::Unary { expr: inner, .. } => expr_needs_val(inner),
        PirExpr::Binary {
            op, left, right, ..
        } => {
            *op == BinOp::Pow
                || left.is_text()
                || right.is_text()
                || expr_needs_val(left)
                || expr_needs_val(right)
        }
        _ => false,
    }
}

fn text_literal(text: &str) -> String {
    let escaped = escape_c_str(text);
    if text.contains('\0') {
        format!("pv_text_n(\"{escaped}\", {})", text.len())
    } else {
        format!("pv_text(\"{escaped}\")")
    }
}

/// Emit a complete strict ISO C11 program using `prpl_val_t` + exact C11 structs for `sizeof`/`offsetof`.
pub fn emit_sync_val_module(
    module: &PirModule,
    test_index: Option<usize>,
) -> Result<String, String> {
    emit_with_headers(module, test_index, crate::HOSTED_HEADERS)
}

/// Emit C11 source for a shared library (emits `prpl_lib_main_init` instead of `main`).
pub fn emit_c11_library(module: &PirModule) -> Result<String, crate::shared_abi::SharedAbiError> {
    ValEmitter::new(module)
        .emit_all(None, crate::HOSTED_HEADERS, true)
        .map_err(crate::shared_abi::SharedAbiError::Emit)
}

pub(crate) fn emit_with_headers(
    module: &PirModule,
    test_index: Option<usize>,
    headers: &str,
) -> Result<String, String> {
    ValEmitter::new(module).emit_all(test_index, headers, false)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReturnTarget {
    Entry,
    Value,
}

#[derive(Clone)]
enum Cleanup {
    Actions(Vec<PirExpr>),
    Stream(String),
    Unlink,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RuntimeLayout {
    Inline,
    Separate,
}

pub(crate) struct ValEmitter<'a> {
    pub(crate) module: &'a PirModule,
    fn_names: BTreeSet<String>,
    overloaded_bases: BTreeSet<String>,
    pub(crate) mut_functions: BTreeMap<String, &'a PirFn>,
    unboxed_sigs: BTreeMap<String, unboxed::UnboxedSig>,
    separate_units: BTreeSet<String>,
    pub(super) runtime_layout: RuntimeLayout,
    routers: Vec<(prpl_stdlib::router::Router, Vec<String>)>,
    uses_routes: bool,
    hoisted_lambdas: String,
    cap_width: usize,
    auto_cap: bool,
    uses_data: bool,
    range_guards: Vec<prpl_syntax::range_guard::Guard>,
    pub(crate) schema_functions: BTreeMap<(String, bool), String>,
    tmp_counter: usize,
    lambda_counter: usize,
    pub(crate) local_vars: Vec<BTreeSet<String>>,
    pub(crate) proven_bounds: BTreeMap<String, String>,
    mut_ref_vars: BTreeSet<String>,
    cleanup_vars: BTreeSet<String>,
    pub(crate) frame_prefix: Option<String>,
    yield_target: Option<String>,
    yield_scope_base: usize,
    loop_defer_base: usize,
    active_loop_scopes: Vec<(String, String)>,
    fn_arena_mark: Option<String>,
    file_mark: Option<String>,
    active_defers: Vec<(String, Cleanup)>,
    result_array: Option<stmt::ArrayGuard>,
    // Program initializers and test bodies have an integer C return type.
    return_target: ReturnTarget,
    pub(crate) errors: Vec<String>,
}

impl<'a> ValEmitter<'a> {
    fn new(module: &'a PirModule) -> Self {
        let mut fn_names = BTreeSet::new();
        let mut base_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut mut_functions = BTreeMap::new();
        for f in &module.functions {
            let base = f.name.split('$').next().unwrap_or(&f.name).to_owned();
            *base_counts.entry(base.clone()).or_insert(0) += 1;
            fn_names.insert(base);
            fn_names.insert(f.name.clone());
            if f.mut_params.iter().any(|m| *m) {
                mut_functions.insert(f.name.clone(), f);
            }
        }
        let overloaded_bases: BTreeSet<String> = base_counts
            .into_iter()
            .filter_map(|(k, c)| (c > 1).then_some(k))
            .collect();
        let unboxed_sigs = if module.build_meta.memory.is_some() {
            BTreeMap::new()
        } else {
            unboxed::analyze_unboxed_fns(module, &overloaded_bases)
        };
        Self {
            module,
            fn_names,
            overloaded_bases,
            mut_functions,
            unboxed_sigs,
            separate_units: BTreeSet::new(),
            runtime_layout: RuntimeLayout::Inline,
            routers: Vec::new(),
            uses_routes: false,
            hoisted_lambdas: String::new(),
            cap_width: 1,
            auto_cap: false,
            uses_data: false,
            range_guards: Vec::new(),
            schema_functions: BTreeMap::new(),
            tmp_counter: 0,
            lambda_counter: 0,
            local_vars: vec![BTreeSet::new()],
            proven_bounds: BTreeMap::new(),
            mut_ref_vars: BTreeSet::new(),
            cleanup_vars: BTreeSet::new(),
            frame_prefix: None,
            yield_target: None,
            yield_scope_base: 0,
            loop_defer_base: 0,
            active_loop_scopes: Vec::new(),
            fn_arena_mark: None,
            file_mark: None,
            active_defers: Vec::new(),
            result_array: None,
            return_target: ReturnTarget::Value,
            errors: Vec::new(),
        }
    }

    pub(crate) fn fresh(&mut self, prefix: &str) -> String {
        let id = self.tmp_counter;
        self.tmp_counter += 1;
        format!("_{prefix}{id}")
    }

    fn emit_test(&mut self, main_buf: &mut String, idx: usize) -> Result<(), String> {
        main_buf.push_str(crate::TEST_ENTRY);
        // Initialize module-level `let` bindings visible to test blocks (e.g. `let cases = [...]`, package globals)
        let top_lets: Vec<PirStmt> = self
            .module
            .main_stmts
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    PirStmt::Let { .. } | PirStmt::LetPattern { .. } | PirStmt::LoadCsv { .. }
                )
            })
            .cloned()
            .collect();
        self.emit_block(main_buf, &top_lets, 1, false);
        let t: &PirTest = self
            .module
            .tests
            .get(idx)
            .ok_or_else(|| format!(prpl_diag::error_text!(test_index), idx))?;
        self.emit_block(main_buf, &t.body, 1, false);
        Ok(())
    }

    fn emit_all(
        &mut self,
        test_index: Option<usize>,
        headers: &str,
        library_mode: bool,
    ) -> Result<String, String> {
        let mut head = self.emit_preamble_and_decls(headers);
        if test_index.is_some() {
            head.insert_str(0, "#define PRPL_TEST_RUNNER 1\n");
        }
        let captured = module_bindings::captured(self.module);
        for name in &captured {
            let _ = writeln!(head, "static prpl_val_t prpl_v_{name};");
        }

        // Emit user function definitions + overload dispatchers
        let mut fns_buf = String::new();
        for f in &self.module.functions {
            self.emit_fn_def(&mut fns_buf, f);
        }
        emit_overload_dispatchers(self, &mut fns_buf);

        // Emit main() or shared library initializer
        let mut main_buf = String::new();
        let entry_sig = if library_mode {
            "static int prpl_lib_main_init(int _c_argc, char **_c_argv) {\n    (void)_c_argc; (void)_c_argv;\n    g_prpl_fault_hook = prpl_unwind_raise;\n    pv_init_global_budget();\n    prpl_otel_rt_init();\n"
        } else {
            "int main(int _c_argc, char **_c_argv) {\n    (void)_c_argc; (void)_c_argv;\n    g_prpl_fault_hook = prpl_unwind_raise;\n    pv_init_global_budget();\n    prpl_otel_rt_init();\n"
        };
        main_buf.push_str(entry_sig);
        let startup = main_buf.len();
        emit_stage_server_dispatch(&mut main_buf, self.module);
        main_buf.push_str("    prpl_otel_span_t _root_span = prpl_otel_span_enter(\"program\");\n");
        let app_router = captured.contains("__prpl_http_router");
        self.local_vars = vec![captured];
        self.mut_ref_vars.clear();
        self.active_defers.clear();
        main_buf.push_str("    int _main_rc = 0;\n");
        if let Some(idx) = test_index {
            self.emit_test(&mut main_buf, idx)?;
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
            if self.runtime_layout == RuntimeLayout::Separate {
                data::append_codecs_decl(&mut out);
            } else {
                data::append_codecs(&mut out);
            }
        }
        self.emit_guards(&mut out);
        out.push_str(&schema_decls);
        if self.cap_width > 1 || self.auto_cap {
            out.push_str(include_str!("../../c_src/cap_topology.c"));
            out.push_str(include_str!("../../c_src/cap_pool.c"));
            let width = self.cap_width;
            let auto = if self.auto_cap {
                "long cpus = sysconf(_SC_NPROCESSORS_ONLN); if (cpus > workers) workers = cpus;"
            } else {
                ""
            };
            main_buf.insert_str(startup, &format!("#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) && !defined(PRPL_EMBEDDED_NO_STD)\n    int64_t workers = {width}; {auto} prpl_cap_start(workers);\n#endif\n"));
        }
        self.emit_routes(&mut out, app_router);
        out.push_str(&self.hoisted_lambdas);
        out.push_str(&schemas);
        out.push_str(&fns_buf);
        out.push_str(&main_buf);
        Ok(out)
    }

    fn module_uses_unicode_case(module: &PirModule) -> bool {
        module.imports.iter().any(|(p, _)| {
            matches!(
                p.as_str(),
                "std/text" | "std/http" | "std/grep" | "std/regex"
            )
        }) || Self::uses_method(module, &["upper", "lower", "to_upper", "to_lower"])
    }

    fn uses_method(module: &PirModule, names: &[&str]) -> bool {
        use prpl_pir::visit::Visitor;
        struct Finder<'a>(&'a [&'a str]);
        impl Visitor for Finder<'_> {
            type Break = ();
            fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
                if matches!(
                    expr,
                    PirExpr::MethodCall { method, .. } | PirExpr::Call { callee: method, .. }
                        if self.0.contains(&method.as_str())
                ) {
                    return Err(());
                }
                prpl_pir::visit::walk_expr(self, expr)
            }
        }
        let mut finder = Finder(names);
        finder.block(&module.main_stmts).is_err()
            || module
                .functions
                .iter()
                .any(|f| finder.block(&f.body).is_err())
            || module.tests.iter().any(|t| finder.block(&t.body).is_err())
    }

    fn module_needs_data_runtime(module: &PirModule) -> bool {
        use prpl_pir::visit::Visitor;
        struct DataFinder;
        impl prpl_pir::visit::Visitor for DataFinder {
            type Break = ();
            fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
                if matches!(
                    stmt,
                    PirStmt::ForEach { .. }
                        | PirStmt::ForRange { .. }
                        | PirStmt::While { .. }
                        | PirStmt::Forever { .. }
                        | PirStmt::LoadCsv { .. }
                        | PirStmt::Defer(_)
                        | PirStmt::MemLimit { .. }
                        | PirStmt::AssignTarget { guard: Some(_), .. }
                ) {
                    return Err(());
                }
                prpl_pir::visit::walk_stmt(self, stmt)
            }
            fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
                if matches!(
                    expr,
                    PirExpr::As { .. }
                        | PirExpr::Quantity { .. }
                        | PirExpr::CheckRange { .. }
                        | PirExpr::CheckContract { .. }
                        | PirExpr::CheckRecord { .. }
                ) || matches!(
                    expr,
                    PirExpr::Call { callee, .. }
                        if matches!(
                            callee.as_str(),
                            "open"
                                | "create"
                                | "close"
                                | "read_line"
                                | "write_csv"
                                | "write_psv"
                                | "write_tsv"
                                | "write_json"
                                | "write_jsonl"
                        )
                ) {
                    return Err(());
                }
                prpl_pir::visit::walk_expr(self, expr)
            }
        }
        let mut finder = DataFinder;
        finder.block(&module.main_stmts).is_err()
            || module
                .functions
                .iter()
                .any(|f| f.is_generator || finder.block(&f.body).is_err())
    }

    fn module_has_suspending_io(module: &PirModule) -> bool {
        struct AsyncIoFinder(bool);
        impl prpl_pir::visit::Visitor for AsyncIoFinder {
            type Break = ();
            fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
                match expr {
                    PirExpr::Call { callee, .. } if callee == "sleep" => {
                        self.0 = true;
                        return Err(());
                    }
                    PirExpr::MethodCall {
                        receiver, method, ..
                    } if matches!(receiver.as_ref(), PirExpr::Var(n, _) if n == "http")
                        && matches!(
                            method.as_str(),
                            "get" | "post" | "put" | "delete" | "patch" | "head" | "request"
                        ) =>
                    {
                        self.0 = true;
                        return Err(());
                    }
                    PirExpr::MethodCall { receiver, .. } if matches!(receiver.as_ref(), PirExpr::Var(n, _) if n == "db") =>
                    {
                        self.0 = true;
                        return Err(());
                    }
                    _ => {}
                }
                prpl_pir::visit::walk_expr(self, expr)
            }
        }
        let mut finder = AsyncIoFinder(false);
        let _ = prpl_pir::visit::Visitor::block(&mut finder, &module.main_stmts);
        for f in &module.functions {
            if finder.0 {
                break;
            }
            let _ = prpl_pir::visit::Visitor::block(&mut finder, &f.body);
        }
        finder.0
    }

    fn needs_zone_data(module: &PirModule) -> bool {
        let imports = &module.imports;
        (imports.iter().any(|(p, _)| p == "std/time")
            && Self::uses_method(
                module,
                &["zoned", "resolve", "add_calendar_days", "format", "parse"],
            ))
            || (imports.iter().any(|(p, _)| p == "std/frame")
                && Self::uses_method(module, &["resample"]))
    }

    fn std_runtime_features(module: &PirModule) -> StdRuntimeFeatures {
        let imports = &module.imports;
        let has_stage = module
            .functions
            .iter()
            .any(|f| f.stage_name.is_some() || f.is_checkpoint);
        let http = imports
            .iter()
            .any(|(p, _)| matches!(p.as_str(), "std/http" | "std/net" | "std/resp"));
        let grep = imports
            .iter()
            .any(|(p, _)| matches!(p.as_str(), "std/grep" | "std/regex"));
        let stage_rpc = http
            || has_stage
            || !module.tests.is_empty()
            || imports
                .iter()
                .any(|(p, _)| matches!(p.as_str(), "std/log" | "std/stage"));
        let regex_fs = http
            || grep
            || imports
                .iter()
                .any(|(p, _)| matches!(p.as_str(), "std/fs" | "std/crypto"));
        let data = http
            || stage_rpc
            || !module.main_stmts.is_empty()
            || !module.records.is_empty()
            || !module.type_checks.is_empty()
            || !module.imports.is_empty()
            || Self::module_needs_data_runtime(module)
            || module.functions.iter().any(|f| {
                f.params.iter().any(|(_, ty)| {
                    !matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::List(_))
                })
            });
        let imported = |name: &str| imports.iter().any(|(path, _)| path == name);
        // Several imports can request the same runtime. Combine their flags as a set.
        let features = [
            (data, StdRuntimeFeatures::DATA),
            (http, StdRuntimeFeatures::HTTP),
            (stage_rpc, StdRuntimeFeatures::STAGE_RPC),
            (regex_fs, StdRuntimeFeatures::REGEX_FS),
            (grep, StdRuntimeFeatures::GREP),
            (Self::needs_zone_data(module), StdRuntimeFeatures::ZONES),
            (imported("std/frame"), StdRuntimeFeatures::FRAME),
            (imported("std/plot"), StdRuntimeFeatures::PLOT),
            (imported("std/integrate"), StdRuntimeFeatures::INTEGRATE),
            (imported("std/optimize"), StdRuntimeFeatures::OPTIMIZE),
            (imported("std/bpe"), StdRuntimeFeatures::BPE),
            (imported("std/db"), StdRuntimeFeatures::DB),
            (imported("std/iso"), StdRuntimeFeatures::REGISTRY),
            (imported("std/sort"), StdRuntimeFeatures::SORT_SEARCH),
            (imported("std/search"), StdRuntimeFeatures::SORT_SEARCH),
            (imported("std/graph"), StdRuntimeFeatures::GRAPH),
        ];
        let bits = features
            .into_iter()
            .filter_map(|(enabled, flag)| enabled.then_some(flag))
            .fold(0, std::ops::BitOr::bitor);
        StdRuntimeFeatures::from_bits(bits)
    }

    fn emit_preamble_and_decls(&self, headers: &str) -> String {
        let mut head = String::with_capacity(8192);
        push_preamble(&mut head, headers);
        emit_build_meta(&mut head, &self.module.build_meta);
        self.emit_packages(&mut head);
        if self.module.functions.iter().any(|f| f.is_generator) {
            head.push_str(STATE_MACHINE_RUNTIME);
        }
        if Self::module_has_suspending_io(self.module) {
            head.push_str("#define PRPL_MODULE_HAS_ASYNC 1\n");
        }
        push_c_runtime_with_external_unicode(
            &mut head,
            Self::module_uses_unicode_case(self.module),
            self.runtime_layout == RuntimeLayout::Separate,
        );
        push_c_runtime_std_for(&mut head, Self::std_runtime_features(self.module));
        for ex in &self.module.externs {
            crate::emit_extern_proto(&mut head, ex);
        }
        for schema in self.module.records.values() {
            self.emit_exact_struct(&mut head, schema);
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
            if fn_needs_wrapper(f) || (self.module.build_meta.memory.is_some() && !f.is_generator) {
                let cid = c_fn_ident(&f.name);
                let _ = writeln!(head, "{};", fn_raw_c_signature(f, &cid));
            }
        }
        for (uname, usig) in &self.unboxed_sigs {
            let signature = unboxed::signature(uname, usig, self.separate_units.contains(uname));
            let _ = writeln!(head, "{signature};");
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
        let renamed = needs_member_names(schema);
        for (idx, f) in schema.fields.iter().enumerate() {
            let member = member_name(renamed, idx, &f.name);
            let cty = self
                .module
                .record_field_c_types
                .get(&(schema.name.clone(), f.name.clone()))
                .map_or_else(|| scalar_c_type(&f.ty), String::as_str);
            if idx == 0
                && let Some(al) = align
            {
                let _ = writeln!(out, "    _Alignas({al}) {cty} {member};");
            } else {
                let _ = writeln!(out, "    {cty} {member};");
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
            if !self.separate_units.contains(&f.name) {
                unboxed::emit_native_body(out, f, usig, &self.unboxed_sigs, false);
            }
            if usig.has_mut_params() {
                unboxed::mutable::emit_wrapper(out, f, usig);
            } else {
                unboxed::emit_boxed_bridge(out, &f.name, usig);
            }
            return;
        }
        self.emit_boxed_fn(out, f);
    }

    fn emit_boxed_fn(&mut self, out: &mut String, f: &PirFn) {
        let base = f.name.split('$').next().unwrap_or(&f.name);
        let is_ov = self.overloaded_bases.contains(base);
        let cid = c_fn_ident(&f.name);
        let package = self.package_index(&f.name);
        let needs_wrapper = fn_needs_wrapper(f) || package.is_some();
        let sig = if needs_wrapper {
            fn_raw_c_signature(f, &cid)
        } else {
            fn_c_signature(f, is_ov)
        };
        let _ = writeln!(out, "{sig} {{");
        let _ = writeln!(out, "    size_t _prpl_cd = prpl_call_enter(1);");
        let saved_locals = std::mem::take(&mut self.local_vars);
        let saved_muts = std::mem::take(&mut self.mut_ref_vars);
        let saved_defers = std::mem::take(&mut self.active_defers);
        let saved_fmark = self.fn_arena_mark.take();
        self.local_vars = vec![BTreeSet::new()];

        self.bind_arguments(out, f);
        self.emit_parameter_setup(out, f, "_argc");
        if helpers::fn_can_rewind_scratch(self.module, f) {
            let fmark = self.fresh("fmark");
            let _ = writeln!(
                out,
                "    prpl_arena_mark_t {fmark} = prpl_arena_save(); (void){fmark};"
            );
            self.fn_arena_mark = Some(fmark);
        }
        if let Some(ref st) = f.stage_name {
            let _ = writeln!(
                out,
                "    const char *_fs = getenv(PRPL_ENV_FAIL_STAGE);\n    if (_fs && strcmp(_fs, \"{}\") == 0) return pv_err(\"NodeError\", PRPL_MSG_STAGE_DOWN);",
                escape_c_str(st)
            );
        }

        self.emit_block(out, f.statements(), 1, true);
        self.result_array = None;
        if let Some(ref fmark) = self.fn_arena_mark {
            let _ = writeln!(out, "    prpl_arena_rewind({fmark});");
        }
        out.push_str("    g_prpl_call_depth = _prpl_cd;\n    return pv_null();\n}\n\n");

        self.local_vars = saved_locals;
        self.mut_ref_vars = saved_muts;
        self.active_defers = saved_defers;
        self.fn_arena_mark = saved_fmark;

        if needs_wrapper {
            emit_fn_wrapper(out, f, is_ov, &cid, package);
        }
    }

    pub(super) fn emit_active_defers_unwind(&mut self, out: &mut String, pad: &str) {
        self.unwind_until(out, pad, 0);
    }

    fn emit_loop_jump(&mut self, out: &mut String, pad: &str, jump: &str) {
        self.unwind_until(out, pad, self.loop_defer_base);
        let _ = writeln!(out, "{pad}{jump};");
    }

    fn unwind_until(&mut self, out: &mut String, pad: &str, base: usize) {
        let frames: Vec<_> = self
            .active_defers
            .iter()
            .skip(base)
            .rev()
            .cloned()
            .collect();
        for (guard, action) in &frames {
            self.emit_cleanup(out, pad, guard, action);
        }
        if !frames.is_empty() {
            let _ = writeln!(out, "{pad}if (g_prpl_in_fault) prpl_rethrow_fault();");
        }
    }

    fn emit_cleanup(&mut self, out: &mut String, pad: &str, guard: &str, cleanup: &Cleanup) {
        let _ = writeln!(out, "{pad}g_prpl_unwind = {guard}.prev;");
        match cleanup {
            Cleanup::Actions(items) => {
                let refs: Vec<_> = items.iter().collect();
                self.emit_defer_mask_unwind(out, pad, guard, &refs);
            }
            Cleanup::Stream(col) => {
                let _ = writeln!(out, "{pad}pv_stream_finish({col});");
            }
            Cleanup::Unlink => {}
        }
    }

    fn emit_return_with_defers(
        &mut self,
        out: &mut String,
        pad: &str,
        opt: Option<&PirExpr>,
        in_fn: bool,
        fault_label: &str,
    ) {
        let rv = opt.map(|e| self.emit_expr(out, e, pad));
        let rtmp = self.fresh("rv");
        if in_fn {
            let ret_expr = rv.unwrap_or_else(|| "pv_null()".to_owned());
            let _ = writeln!(out, "{pad}prpl_val_t {rtmp} = {ret_expr};");
            if let Some(layout) = &self.result_array {
                let checked = layout.check(&rtmp, "_prpl_axes");
                let _ = writeln!(out, "{pad}if ({rtmp}.tag == PV_LIST) {rtmp} = {checked};");
            }
        }
        // A freestanding fault cannot longjmp. Finish the exceptional path
        // before any frame is unlinked for the normal return.
        Self::emit_fault_jump(out, pad, fault_label);
        self.emit_active_defers_unwind(out, pad);
        for (scope, open) in self.active_loop_scopes.iter().rev() {
            let _ = writeln!(out, "#ifndef PRPL_EMBEDDED_NO_STD");
            if in_fn {
                let _ = writeln!(
                    out,
                    "{pad}if ({open}) {{ {rtmp} = prpl_scope_end(&{scope}, {rtmp}, true); {open} = false; }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "{pad}if ({open}) {{ (void)prpl_scope_end(&{scope}, pv_null(), true); {open} = false; }}"
                );
            }
            let _ = writeln!(out, "#endif");
        }
        if in_fn {
            if let Some(ref fmark) = self.fn_arena_mark {
                let _ = writeln!(out, "{pad}prpl_arena_rewind({fmark});");
            }
            let _ = writeln!(out, "{pad}g_prpl_call_depth = _prpl_cd;");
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
        // Only bindings that survive a suspension live in the generator frame.
        // Comprehension locals have ordinary C scope, even when shadowing a slot.
        if let Some(ref pfx) = self.frame_prefix
            && self.local_vars.first().is_some_and(|s| s.contains(name))
            && !self.local_vars.iter().skip(1).any(|s| s.contains(name))
        {
            format!("{pfx}prpl_v_{name}")
        } else if self.mut_ref_vars.contains(name)
            && !self.local_vars.iter().skip(1).any(|s| s.contains(name))
        {
            format!("(*prpl_p_{name})")
        } else {
            format!("prpl_v_{name}")
        }
    }
}

#[cfg(test)]
mod tests;
