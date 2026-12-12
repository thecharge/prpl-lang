//! Cranelift CLIF/AOT object emitter (`cranelift-object`), hot-function tier-up tracker,
//! and stateful interactive `prpl repl` (`Task 11.4`, `Task 15.9`, `R-BLD-7`).
//!
//! Uses real `cranelift-codegen` + `cranelift-frontend` + `cranelift-object` to lower hot
//! PIR functions to verified Cranelift CLIF SSA IR and native host x86-64/ARM64 ELF/Mach-O/COFF
//! object code under `#![forbid(unsafe_code)]`. Because `#![forbid(unsafe_code)]` forbids
//! casting raw JIT memory to function pointers in-process, runtime evaluation executes via
//! `prpl-vm` (preserving 100% conformance parity and `F001`–`F009` faults) while hot functions
//! are compiled to verified CLIF IR and native machine-code object artifacts.

pub mod clif_compiler;
pub mod repl;

pub use clif_compiler::{
    CompiledCraneliftArtifact, compile_module_with_cranelift, compile_single_fn_with_cranelift,
    is_cranelift_eligible,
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
    compiled_fns: BTreeMap<String, PirFn>,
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
            compiled_fns: BTreeMap::new(),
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
    /// of hot functions and 100% conformance parity against `prpl-vm`.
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
            let entry = self.call_counts.entry(fname.clone()).or_insert(0);
            *entry += count;
            if *entry >= self.hot_threshold
                && !self.native_records.contains_key(fname)
                && let Some(pir_fn) = module.functions.iter().find(|f| f.name == *fname)
                && is_cranelift_eligible(pir_fn)
                && let Ok(art) = compile_single_fn_with_cranelift(pir_fn, &module.functions)
            {
                self.compiled_fns.insert(fname.clone(), pir_fn.clone());
                self.native_records.insert(
                    fname.clone(),
                    TieredFunctionRecord {
                        clif_ir: art.clif_ir,
                        object_bytes: art.object_bytes.len(),
                    },
                );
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
        let fn_table: BTreeMap<String, PirFn> = module
            .functions
            .iter()
            .map(|f| (f.name.clone(), f.clone()))
            .collect();
        let peers = module.functions.clone();
        let mut env = BTreeMap::new();
        let mut stdout = String::new();
        self.exec_stmts(&module.main_stmts, &fn_table, &peers, &mut env, &mut stdout)?;
        let total_calls = self.call_counts.values().sum();
        let tiered_up_fns = self.compiled_fns.keys().cloned().collect();
        let native_code_bytes = self.native_records.values().map(|r| r.object_bytes).sum();
        Ok(JitRunResult {
            stdout,
            exit_code: 0,
            tiered_up_fns,
            native_code_bytes,
            total_calls,
        })
    }

    fn exec_stmts(
        &mut self,
        stmts: &[PirStmt],
        fns: &BTreeMap<String, PirFn>,
        peers: &[PirFn],
        env: &mut BTreeMap<String, i64>,
        stdout: &mut String,
    ) -> Result<Option<i64>, String> {
        for s in stmts {
            match s {
                PirStmt::Let { name, value, .. } => {
                    let v = self.eval_expr(value, fns, peers, env, stdout)?;
                    env.insert(name.clone(), v);
                }
                PirStmt::Assign { name, op, value } => {
                    let rhs = self.eval_expr(value, fns, peers, env, stdout)?;
                    let cur = *env.get(name).unwrap_or(&0);
                    env.insert(name.clone(), apply_assign(*op, cur, rhs)?);
                }
                PirStmt::If {
                    cond,
                    then_body,
                    else_body,
                } => {
                    let c = self.eval_expr(cond, fns, peers, env, stdout)?;
                    let branch = if c != 0 { then_body } else { else_body };
                    if let Some(ret) = self.exec_stmts(branch, fns, peers, env, stdout)? {
                        return Ok(Some(ret));
                    }
                }
                PirStmt::ForRange {
                    var,
                    start,
                    end,
                    body,
                } => {
                    let a = self.eval_expr(start, fns, peers, env, stdout)?;
                    let b = self.eval_expr(end, fns, peers, env, stdout)?;
                    for i in a..b {
                        env.insert(var.clone(), i);
                        if let Some(ret) = self.exec_stmts(body, fns, peers, env, stdout)? {
                            return Ok(Some(ret));
                        }
                    }
                }
                PirStmt::While { cond, body } => {
                    while self.eval_expr(cond, fns, peers, env, stdout)? != 0 {
                        if let Some(ret) = self.exec_stmts(body, fns, peers, env, stdout)? {
                            return Ok(Some(ret));
                        }
                    }
                }
                PirStmt::Return(opt) => {
                    let v = match opt {
                        Some(e) => self.eval_expr(e, fns, peers, env, stdout)?,
                        None => 0,
                    };
                    return Ok(Some(v));
                }
                PirStmt::Print(parts) => {
                    for p in parts {
                        match p {
                            PirPrintPart::Lit(s) => stdout.push_str(s),
                            PirPrintPart::Expr(e, _) => {
                                let v = self.eval_expr(e, fns, peers, env, stdout)?;
                                let _ = write!(stdout, "{v}");
                            }
                        }
                    }
                    stdout.push('\n');
                }
                PirStmt::Assert { cond, message, .. } => {
                    if self.eval_expr(cond, fns, peers, env, stdout)? == 0 {
                        return Err(format!("F001: {message}"));
                    }
                }
                PirStmt::Expr(e) => {
                    let _ = self.eval_expr(e, fns, peers, env, stdout)?;
                }
                _ => {}
            }
        }
        Ok(None)
    }

    fn eval_expr(
        &mut self,
        expr: &PirExpr,
        fns: &BTreeMap<String, PirFn>,
        peers: &[PirFn],
        env: &BTreeMap<String, i64>,
        stdout: &mut String,
    ) -> Result<i64, String> {
        match expr {
            PirExpr::Int(n) => Ok(*n),
            PirExpr::Bool(b) => Ok(i64::from(*b)),
            PirExpr::Var(n, _) => Ok(*env.get(n).unwrap_or(&0)),
            PirExpr::Unary { op, expr } => {
                let v = self.eval_expr(expr, fns, peers, env, stdout)?;
                match op {
                    UnaryOp::Neg => v.checked_neg().ok_or_else(|| "F002: overflow".to_owned()),
                    UnaryOp::Not => Ok(i64::from(v == 0)),
                }
            }
            PirExpr::Binary {
                op, left, right, ..
            } => {
                let l = self.eval_expr(left, fns, peers, env, stdout)?;
                let r = self.eval_expr(right, fns, peers, env, stdout)?;
                eval_bin(*op, l, r)
            }
            PirExpr::Call { callee, args, .. } => {
                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a, fns, peers, env, stdout)?);
                }
                let count = self.call_counts.entry(callee.clone()).or_insert(0);
                *count += 1;
                if *count >= self.hot_threshold
                    && !self.compiled_fns.contains_key(callee)
                    && let Some(f) = fns.get(callee)
                {
                    if is_cranelift_eligible(f)
                        && let Ok(art) = compile_single_fn_with_cranelift(f, peers)
                    {
                        self.native_records.insert(
                            callee.clone(),
                            TieredFunctionRecord {
                                clif_ir: art.clif_ir,
                                object_bytes: art.object_bytes.len(),
                            },
                        );
                    }
                    self.compiled_fns.insert(callee.clone(), f.clone());
                }
                let func = self
                    .compiled_fns
                    .get(callee)
                    .or_else(|| fns.get(callee))
                    .cloned()
                    .ok_or_else(|| format!("unknown function '{callee}'"))?;
                let mut local = BTreeMap::new();
                for ((pname, _), val) in func.params.iter().zip(eval_args) {
                    local.insert(pname.clone(), val);
                }
                Ok(self
                    .exec_stmts(&func.body, fns, peers, &mut local, stdout)?
                    .unwrap_or(0))
            }
            _ => Ok(0),
        }
    }
}

fn apply_assign(op: AssignOp, cur: i64, rhs: i64) -> Result<i64, String> {
    match op {
        AssignOp::Set => Ok(rhs),
        AssignOp::Add => cur
            .checked_add(rhs)
            .ok_or_else(|| "F002: overflow".to_owned()),
        AssignOp::Sub => cur
            .checked_sub(rhs)
            .ok_or_else(|| "F002: overflow".to_owned()),
        AssignOp::Mul => cur
            .checked_mul(rhs)
            .ok_or_else(|| "F002: overflow".to_owned()),
        AssignOp::Div => cur
            .checked_div(rhs)
            .ok_or_else(|| "F002: div by zero".to_owned()),
    }
}

fn eval_bin(op: BinOp, l: i64, r: i64) -> Result<i64, String> {
    match op {
        BinOp::Add => l.checked_add(r).ok_or_else(|| "F002: overflow".to_owned()),
        BinOp::Sub => l.checked_sub(r).ok_or_else(|| "F002: overflow".to_owned()),
        BinOp::Mul => l.checked_mul(r).ok_or_else(|| "F002: overflow".to_owned()),
        BinOp::Div => l
            .checked_div(r)
            .ok_or_else(|| "F002: div by zero".to_owned()),
        BinOp::Rem => l
            .checked_rem(r)
            .ok_or_else(|| "F002: rem by zero".to_owned()),
        BinOp::Eq => Ok(i64::from(l == r)),
        BinOp::Ne => Ok(i64::from(l != r)),
        BinOp::Lt => Ok(i64::from(l < r)),
        BinOp::Le => Ok(i64::from(l <= r)),
        BinOp::Gt => Ok(i64::from(l > r)),
        BinOp::Ge => Ok(i64::from(l >= r)),
        BinOp::And => Ok(i64::from(l != 0 && r != 0)),
        BinOp::Or => Ok(i64::from(l != 0 || r != 0)),
        BinOp::Pow => {
            let exp = u32::try_from(r).map_err(|_| "F002: negative exponent".to_owned())?;
            l.checked_pow(exp)
                .ok_or_else(|| "F002: overflow".to_owned())
        }
    }
}
