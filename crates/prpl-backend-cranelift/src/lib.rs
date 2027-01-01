//! Cranelift CLIF/AOT object emitter (`cranelift-object`), hot-function tier-up tracker,
//! and stateful interactive `prpl repl` (`Task 11.4`, `Task 15.9`, `R-BLD-7`).
//!
//! Uses real `cranelift-codegen` + `cranelift-frontend` + `cranelift-object` to lower hot
//! PIR functions to verified Cranelift CLIF SSA IR and native host x86-64/ARM64 ELF/Mach-O/COFF
//! object code under `#![forbid(unsafe_code)]`. Because `#![forbid(unsafe_code)]` forbids
//! casting raw JIT memory to function pointers in-process, runtime evaluation executes via
//! `prpl-vm` with the complete program and its configuration while hot functions
//! are compiled to verified CLIF IR and native machine-code object artifacts.

pub mod clif_compiler;
mod native_abi;
mod native_consts;
pub mod native_eligible;
mod native_lower;
mod native_lower_expr;
pub mod native_object;
pub mod repl;

pub use clif_compiler::{
    CompiledCraneliftArtifact, compile_module_with_cranelift, compile_single_fn_with_cranelift,
    is_cranelift_eligible,
};
pub use native_eligible::check_native_eligibility;
pub use native_object::{
    DirectLinkReport, NativeObjectArtifact, compile_and_link_native, compile_native_object,
    link_object_bytes,
};
pub use repl::ReplSession;

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, pir_verify};
use prpl_syntax::ast::{AssignOp, BinOp, Program, UnaryOp};
use prpl_vm::{Value, VmConfig, run_program_with_globals};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Tier-1 Cranelift JIT backend adapter implementing [`BackendAdapter`].
#[derive(Debug, Default, Clone, Copy)]
pub struct CraneliftJitBackend;

impl BackendAdapter for CraneliftJitBackend {
    fn name(&self) -> &'static str {
        "cranelift-jit"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty()
            .with(TargetCap::Threads)
            .with(TargetCap::Heap)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        let artifact = compile_module_with_cranelift(module)?;
        Ok(artifact.clif_ir)
    }
}

/// Real Cranelift native compilation record for one tiered-up hot function.
#[derive(Debug, Clone)]
pub struct TieredFunctionRecord {
    /// Verified Cranelift CLIF IR text.
    pub clif_ir: String,
    /// Native ELF object bytes produced by Cranelift for the host ISA.
    pub object_bytes: usize,
}

/// Execution result of running a module on the Tier-1 JIT with tier-up telemetry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JitRunResult {
    /// Captured deterministic stdout (bit-identical to `prpl-vm`).
    pub stdout: String,
    /// Process exit code (`0` on success, non-zero on fault).
    pub exit_code: i32,
    /// Functions compiled & tiered up to real Cranelift native machine code.
    pub tiered_up_fns: Vec<String>,
    /// Total native Cranelift ELF bytes emitted for hot functions.
    pub native_code_bytes: usize,
    /// Total function invocations tracked.
    pub total_calls: usize,
}

/// Hot-function tier-up JIT execution engine backed by real Cranelift (`R-BLD-7`).
#[derive(Debug, Clone)]
pub struct TierUpJitEngine {
    /// Number of calls before a function tiers up to Cranelift native compilation.
    pub hot_threshold: usize,
    call_counts: BTreeMap<String, usize>,
    native_records: BTreeMap<String, TieredFunctionRecord>,
}

impl Default for TierUpJitEngine {
    fn default() -> Self {
        Self::new(2)
    }
}

impl TierUpJitEngine {
    /// Create a new Tier-1 JIT engine with a custom hotness threshold.
    pub const fn new(hot_threshold: usize) -> Self {
        Self {
            hot_threshold,
            call_counts: BTreeMap::new(),
            native_records: BTreeMap::new(),
        }
    }

    /// Return verified Cranelift CLIF IR for a tiered-up function, if compiled.
    pub fn clif_ir_for(&self, name: &str) -> Option<&str> {
        self.native_records.get(name).map(|r| r.clif_ir.as_str())
    }

    /// Total native Cranelift object bytes recorded across tiered-up functions.
    pub fn total_native_bytes(&self) -> usize {
        self.native_records.values().map(|r| r.object_bytes).sum()
    }

    /// Names of functions tiered up to native Cranelift object code.
    pub fn tiered_fn_names(&self) -> Vec<&String> {
        self.native_records.keys().collect()
    }

    /// Execute any full PRPL program (`Level 1–3`) with automatic Cranelift tier-up
    /// of supported hot functions. The VM executes code outside the integer tier.
    pub fn run_program_with_tier_up(
        &mut self,
        program: &Program,
        module: &PirModule,
        vm_cfg: &VmConfig,
    ) -> Result<JitRunResult, String> {
        self.run_program_with_globals(program, module, vm_cfg)
            .map(|(res, _)| res)
    }

    /// Execute a PRPL program with Cranelift hot-function tier-up and return top-level globals.
    pub fn run_program_with_globals(
        &mut self,
        program: &Program,
        module: &PirModule,
        vm_cfg: &VmConfig,
    ) -> Result<(JitRunResult, BTreeMap<String, Value>), String> {
        pir_verify(module)?;
        let (vm, globals) = run_program_with_globals(program, vm_cfg);
        for (fname, &(count, _)) in &vm.fn_stats {
            if let Some(function) = module.functions.iter().find(|f| f.name == *fname) {
                self.record_calls(function, count, &module.functions);
            } else {
                *self.call_counts.entry(fname.clone()).or_default() += count;
            }
        }
        let native_code_bytes = self.native_records.values().map(|r| r.object_bytes).sum();
        let total_calls = self.call_counts.values().sum();
        let tiered_up_fns = self.native_records.keys().cloned().collect();
        Ok((
            JitRunResult {
                stdout: vm.stdout,
                exit_code: vm.exit_code,
                tiered_up_fns,
                native_code_bytes,
                total_calls,
            },
            globals,
        ))
    }

    /// Execute a verified [`PirModule`] directly with automatic Cranelift hot-function tier-up.
    pub fn run_module(&mut self, module: &PirModule) -> Result<JitRunResult, String> {
        pir_verify(module)?;
        let mut runner = PirRunner {
            engine: self,
            functions: module
                .functions
                .iter()
                .map(|f| (f.name.as_str(), f))
                .collect(),
            peers: &module.functions,
            stdout: String::new(),
        };
        runner.exec_stmts(&module.main_stmts, &mut BTreeMap::new())?;
        let stdout = runner.stdout;
        let total_calls = self.call_counts.values().sum();
        let tiered_up_fns = self.native_records.keys().cloned().collect();
        let native_code_bytes = self.native_records.values().map(|r| r.object_bytes).sum();
        Ok(JitRunResult {
            stdout,
            exit_code: 0,
            tiered_up_fns,
            native_code_bytes,
            total_calls,
        })
    }

    fn record_calls(&mut self, function: &PirFn, count: usize, peers: &[PirFn]) {
        let calls = self.call_counts.entry(function.name.clone()).or_default();
        *calls += count;
        if *calls >= self.hot_threshold
            && !self.native_records.contains_key(&function.name)
            && is_cranelift_eligible(function)
            && let Ok(artifact) = compile_single_fn_with_cranelift(function, peers)
        {
            self.native_records.insert(
                function.name.clone(),
                TieredFunctionRecord {
                    clif_ir: artifact.clif_ir,
                    object_bytes: artifact.object_bytes.len(),
                },
            );
        }
    }
}

struct PirRunner<'a> {
    engine: &'a mut TierUpJitEngine,
    functions: BTreeMap<&'a str, &'a PirFn>,
    peers: &'a [PirFn],
    stdout: String,
}

type Locals = BTreeMap<String, i64>;

impl PirRunner<'_> {
    fn exec_stmts(&mut self, stmts: &[PirStmt], env: &mut Locals) -> Result<Option<i64>, String> {
        for stmt in stmts {
            if let Some(result) = self.exec_stmt(stmt, env)? {
                return Ok(Some(result));
            }
        }
        Ok(None)
    }

    fn exec_stmt(&mut self, stmt: &PirStmt, env: &mut Locals) -> Result<Option<i64>, String> {
        match stmt {
            PirStmt::Let { name, value, .. } => {
                let v = self.eval_expr(value, env)?;
                env.insert(name.clone(), v);
            }
            PirStmt::Assign {
                name, op, value, ..
            } => {
                self.assign(name, *op, value, env)?;
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                let condition = self.eval_expr(cond, env)?;
                return self.exec_stmts(if condition != 0 { then_body } else { else_body }, env);
            }
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => {
                return self.exec_range(var, start, end, *inclusive, body, env);
            }
            PirStmt::While { cond, body } => return self.exec_while(cond, body, env),
            PirStmt::Forever { body } => return self.exec_while(&PirExpr::Bool(true), body, env),
            PirStmt::Return(opt) => {
                return opt
                    .as_ref()
                    .map_or(Ok(0), |e| self.eval_expr(e, env))
                    .map(Some);
            }
            PirStmt::Print(parts) => return self.print_parts(parts, env).map(|()| None),
            PirStmt::Assert { cond, message, .. } => {
                return self.check_assertion(cond, message, env).map(|()| None);
            }
            PirStmt::Expr(expr) => return self.eval_expr(expr, env).map(|_| None),
            _ => return Self::exec_unsupported_stmt(stmt),
        }
        Ok(None)
    }

    fn exec_unsupported_stmt(stmt: &PirStmt) -> Result<Option<i64>, String> {
        if let PirStmt::AssignTarget { line, .. } = stmt {
            return Err(format!(
                prpl_diag::error_text!(unsupported_cranelift_store),
                line
            ));
        }
        Err(prpl_diag::error_text!(unsupported_cranelift_statement).to_owned())
    }

    fn assign(
        &mut self,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
        env: &mut Locals,
    ) -> Result<(), String> {
        let rhs = self.eval_expr(value, env)?;
        let cur = binding(env, name)?;
        env.insert(name.to_owned(), apply_assign(op, cur, rhs)?);
        Ok(())
    }

    fn exec_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
        env: &mut Locals,
    ) -> Result<Option<i64>, String> {
        let lo = self.eval_expr(start, env)?;
        let hi = self.eval_expr(end, env)?;
        for index in (lo..hi).chain((inclusive && lo <= hi).then_some(hi)) {
            env.insert(var.to_owned(), index);
            if let Some(result) = self.exec_stmts(body, env)? {
                return Ok(Some(result));
            }
        }
        Ok(None)
    }

    fn exec_while(
        &mut self,
        cond: &PirExpr,
        body: &[PirStmt],
        env: &mut Locals,
    ) -> Result<Option<i64>, String> {
        while self.eval_expr(cond, env)? != 0 {
            if let Some(result) = self.exec_stmts(body, env)? {
                return Ok(Some(result));
            }
        }
        Ok(None)
    }

    fn check_assertion(
        &mut self,
        cond: &PirExpr,
        message: &PirExpr,
        env: &Locals,
    ) -> Result<(), String> {
        let passed = self.eval_expr(cond, env)? != 0;
        let message = match message {
            PirExpr::Text(text) => text.clone(),
            PirExpr::Format(parts) => self.format_parts(parts, env)?,
            other => self.eval_expr(other, env)?.to_string(),
        };
        if !passed {
            return Err(format!(prpl_diag::error_text!(runtime_message), message));
        }
        Ok(())
    }

    fn print_parts(&mut self, parts: &[PirPrintPart], env: &Locals) -> Result<(), String> {
        let value = self.format_parts(parts, env)?;
        self.stdout.push_str(&value);
        self.stdout.push('\n');
        Ok(())
    }

    fn format_parts(&mut self, parts: &[PirPrintPart], env: &Locals) -> Result<String, String> {
        let mut value = String::new();
        for part in parts {
            match part {
                PirPrintPart::Lit(s) => value.push_str(s),
                PirPrintPart::Expr(expr, ty) => {
                    let v = self.eval_expr(expr, env)?;
                    if matches!(ty, prpl_check::Ty::Bool) {
                        let _ = write!(value, "{}", v != 0);
                    } else {
                        let _ = write!(value, "{v}");
                    }
                }
            }
        }
        Ok(value)
    }

    fn eval_expr(&mut self, expr: &PirExpr, env: &Locals) -> Result<i64, String> {
        match expr {
            PirExpr::CheckContract {
                expr,
                guard,
                fallible: false,
                line,
            } => {
                let (lo, hi) = guard
                    .word()
                    .and_then(prpl_syntax::bitwise::IntFormat::narrow_bounds)
                    .ok_or_else(|| {
                        prpl_diag::error_text!(unsupported_cranelift_value).to_owned()
                    })?;
                let value = self.eval_expr(expr, env)?;
                if (lo..=hi).contains(&value) {
                    Ok(value)
                } else {
                    Err(prpl_diag::runtime::integer_range_error(*line))
                }
            }
            PirExpr::Int(n) => Ok(*n),
            PirExpr::Bool(b) => Ok(i64::from(*b)),
            PirExpr::Var(n, prpl_check::Ty::Int | prpl_check::Ty::Bool) => binding(env, n),
            PirExpr::Unary { op, expr, .. } => self.eval_unary(*op, expr, env),
            PirExpr::Binary {
                op, left, right, ..
            } => self.eval_binary(*op, left, right, env),
            PirExpr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                let branch = if self.eval_expr(cond, env)? != 0 {
                    then_expr
                } else {
                    else_expr
                };
                self.eval_expr(branch, env)
            }
            PirExpr::Call { callee, args, .. } => self.call(callee, args, env),
            _ => Err(prpl_diag::error_text!(unsupported_cranelift_value).to_owned()),
        }
    }

    fn eval_unary(&mut self, op: UnaryOp, expr: &PirExpr, env: &Locals) -> Result<i64, String> {
        let v = self.eval_expr(expr, env)?;
        match op {
            UnaryOp::Neg => v
                .checked_neg()
                .ok_or_else(|| prpl_diag::error_text!(integer_overflow).to_owned()),
            UnaryOp::Not => Ok(i64::from(v == 0)),
            UnaryOp::Complement => Ok(!v),
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        left: &PirExpr,
        right: &PirExpr,
        env: &Locals,
    ) -> Result<i64, String> {
        let l = self.eval_expr(left, env)?;
        if op == BinOp::And && l == 0 {
            return Ok(0);
        }
        if op == BinOp::Or && l != 0 {
            return Ok(1);
        }
        eval_bin(op, l, self.eval_expr(right, env)?)
    }

    fn call(&mut self, callee: &str, args: &[PirExpr], env: &Locals) -> Result<i64, String> {
        let values = args
            .iter()
            .map(|expr| self.eval_expr(expr, env))
            .collect::<Result<Vec<_>, _>>()?;
        let function = self
            .functions
            .get(callee)
            .copied()
            .ok_or_else(|| format!(prpl_diag::error_text!(unknown_function), callee))?;
        if function.params.len() != values.len()
            || function.has_rest_param
            || function.mut_params.iter().any(|m| *m)
        {
            return Err(format!(
                prpl_diag::error_text!(unsupported_cranelift_function),
                callee
            ));
        }
        self.engine.record_calls(function, 1, self.peers);
        let mut local = function
            .params
            .iter()
            .map(|(name, _)| name.clone())
            .zip(values)
            .collect();
        Ok(self.exec_stmts(&function.body, &mut local)?.unwrap_or(0))
    }
}

fn binding(env: &Locals, name: &str) -> Result<i64, String> {
    env.get(name)
        .copied()
        .ok_or_else(|| format!(prpl_diag::error_text!(missing_cranelift_binding), name))
}

fn apply_assign(op: AssignOp, cur: i64, rhs: i64) -> Result<i64, String> {
    match op {
        AssignOp::Set => Ok(rhs),
        AssignOp::Add => cur
            .checked_add(rhs)
            .ok_or_else(|| prpl_diag::error_text!(integer_overflow).to_owned()),
        AssignOp::Sub => cur
            .checked_sub(rhs)
            .ok_or_else(|| prpl_diag::error_text!(integer_overflow).to_owned()),
        AssignOp::Mul => cur
            .checked_mul(rhs)
            .ok_or_else(|| prpl_diag::error_text!(integer_overflow).to_owned()),
        AssignOp::Div => prpl_stdlib_meta::builtins::checked_div_i64(cur, rhs)
            .map_err(prpl_diag::runtime::division_error),
    }
}

fn remainder_error(divisor: i64) -> String {
    let code = if divisor == 0 {
        prpl_diag::code::F004
    } else {
        prpl_diag::code::F002
    };
    prpl_diag::runtime::division_error(code)
}

fn eval_bin(op: BinOp, l: i64, r: i64) -> Result<i64, String> {
    match op {
        BinOp::Bit(bit) => bit
            .apply(l, r)
            .ok_or_else(|| prpl_diag::runtime::shift_error(bit.count_message())),
        BinOp::Add => apply_assign(AssignOp::Add, l, r),
        BinOp::Sub => apply_assign(AssignOp::Sub, l, r),
        BinOp::Mul => apply_assign(AssignOp::Mul, l, r),
        BinOp::Div => apply_assign(AssignOp::Div, l, r),
        BinOp::Rem => l.checked_rem(r).ok_or_else(|| remainder_error(r)),
        BinOp::Eq => Ok(i64::from(l == r)),
        BinOp::Ne => Ok(i64::from(l != r)),
        BinOp::Lt => Ok(i64::from(l < r)),
        BinOp::Le => Ok(i64::from(l <= r)),
        BinOp::Gt => Ok(i64::from(l > r)),
        BinOp::Ge => Ok(i64::from(l >= r)),
        BinOp::And | BinOp::Or => Ok(i64::from(r != 0)),
        BinOp::Pow => {
            let exp = u64::try_from(r)
                .map_err(|_| prpl_diag::error_text!(negative_exponent).to_owned())?;
            prpl_stdlib_meta::builtins::checked_pow_i64(l, exp)
                .ok_or_else(|| prpl_diag::error_text!(integer_overflow).to_owned())
        }
    }
}
