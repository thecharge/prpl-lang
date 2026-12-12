//! Core Tier-0 PRPL AST evaluator (`Task 5.4`):
//! lexical scopes, `defer` LIFO unwind, `or`, `is`, `for`/`cap`, generators,
//! `as` validation, `Ring<T>`, `Board<T>`, `mem.limit`, `std/probe`, and `F001`–`F009`.

use crate::methods::{
    eval_value_attr, resolve_signed_index, resolve_slice_bound, resolve_slice_end,
};
use crate::pkg_loader::LoadedModule;
use crate::value::{StreamOp, Value, VmFault, show_value, size_deep_value, size_of_value};
use indexmap::IndexMap;
use prpl_stdlib::{MemBoundary, MvccBoard, ProbeCounter, RingBuf, text, unicode_scalar_len};
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, IsTarget, Item,
    LambdaBody, ListPatItem, OrAction, Pattern, Program, RecPatField, RecordFieldInit, Stmt,
    StrPart, TypeDecl, TypeExpr, UnaryOp,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

/// Execution configuration for the Tier-0 reference VM.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct VmConfig {
    /// Base directory used to resolve relative `read("...")` paths.
    pub base_dir: PathBuf,
    /// Optional explicit registry root (overrides `PRPL_REGISTRY` env var).
    pub registry_dir: Option<PathBuf>,
    /// Maximum VM evaluation steps before faulting with `F006`.
    pub max_steps: u64,
    /// Optional global memory budget in bytes (`F008` outside `mem.limit`).
    pub global_mem_budget: Option<u64>,
    /// Environment variable overrides for deterministic testing.
    pub env_vars: BTreeMap<String, String>,
    /// True when executing inside a `@unit` test (forbids real FS/net IO with `F007`).
    pub forbid_io: bool,
    /// Stages forced to fail with `NodeError` (`--fail-stage <name>`).
    pub failed_stages: BTreeSet<String>,
    /// Emit deterministic scheduler worker trace lines to `stderr` (`--trace`).
    pub trace_sched: bool,
    /// Scheduler mode (`"work_stealing"` or `"pinned"`).
    pub sched_mode: String,
    /// Worker core count for simulated `cap` scheduling.
    pub sched_cores: usize,
    /// Emit NDJSON `OTel` function/program spans to `stderr` (`[telemetry] mode = "stream"`).
    pub telemetry_stream: bool,
    /// OpenTelemetry export mode: `"off"`, `"file"`, or `"stream"`.
    pub otel_mode: String,
    /// Optional `OTel` JSONL output path when `otel_mode == "file"`.
    pub otel_out: Option<PathBuf>,
    /// Optional CLI arguments passed to `fn main(args: text[])`.
    pub cli_args: Vec<String>,
    /// True when executing inside `prpl test`.
    pub test_mode: bool,
    /// Active test case name (for snapshots and `E043` messages).
    pub test_name: Option<String>,
    /// Active test tier (`"unit"`, `"integration"`, `"e2e"`).
    pub test_tier: String,
    /// Source file path of the executing program or test (for snapshots & coverage).
    pub source_file: Option<PathBuf>,
    /// Snapshot CI mode (`--ci`: fail if missing).
    pub snapshot_ci: bool,
    /// Snapshot update mode (`--update`: overwrite changed snapshots).
    pub snapshot_update: bool,
    /// Deterministic PRNG seed for `any()`.
    pub seed: u64,
    /// Optional active mutant index passed into child `testing.run` runs.
    pub active_mutant: Option<usize>,
    /// Optional mutated child source override `(file_basename, mutated_source)` for E2E mutation testing.
    pub mutated_files: BTreeMap<String, String>,
    /// Optional in-memory virtual filesystem (`filename -> content`) for browser WASM execution.
    pub virtual_files: BTreeMap<String, String>,
    /// Confine `read`/`write`/`write_csv` to `base_dir` and block host `env()` access (`Task 14.10`).
    pub sandbox_fs: bool,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("."),
            registry_dir: None,
            max_steps: 1_000_000,
            global_mem_budget: None,
            env_vars: BTreeMap::new(),
            forbid_io: false,
            failed_stages: BTreeSet::new(),
            trace_sched: false,
            sched_mode: "work_stealing".to_owned(),
            sched_cores: 2,
            telemetry_stream: false,
            otel_mode: "off".to_owned(),
            otel_out: None,
            cli_args: Vec::new(),
            test_mode: false,
            test_name: None,
            test_tier: "unit".to_owned(),
            source_file: None,
            snapshot_ci: false,
            snapshot_update: false,
            seed: 1,
            active_mutant: None,
            mutated_files: BTreeMap::new(),
            virtual_files: BTreeMap::new(),
            sandbox_fs: false,
        }
    }
}

/// One captured OpenTelemetry span emitted by `prpl-vm` (`Task 16.3`).
#[derive(Debug, Clone)]
pub struct VmOtelSpan {
    /// 128-bit W3C trace ID (32 lowercase hex chars).
    pub trace_id: String,
    /// 64-bit span ID (16 lowercase hex chars).
    pub span_id: String,
    /// 64-bit parent span ID (16 lowercase hex chars, or zeros for root).
    pub parent_span_id: String,
    /// Span display name (`@span("name")`, function name, or `"program"`).
    pub name: String,
    /// Wall-clock start timestamp in UNIX nanoseconds.
    pub start_time_unix_nano: u64,
    /// Wall-clock end timestamp in UNIX nanoseconds.
    pub end_time_unix_nano: u64,
    /// Monotonic duration in nanoseconds.
    pub duration_ns: u64,
    /// Peak VM live bytes at span exit.
    pub rss_bytes: u64,
}

impl VmOtelSpan {
    /// Format as an OTLP-compatible JSONL span line.
    pub fn to_jsonl_line(&self) -> String {
        format!(
            "{{\"trace_id\":\"{}\",\"span_id\":\"{}\",\"parent_span_id\":\"{}\",\"name\":\"{}\",\"node_id\":\"vm\",\"transport\":\"local\",\"start_time_unix_nano\":{},\"end_time_unix_nano\":{},\"duration_ns\":{},\"attributes\":{{\"rss_bytes\":{}}}}}\n",
            self.trace_id,
            self.span_id,
            self.parent_span_id,
            self.name.replace('"', "\\\""),
            self.start_time_unix_nano,
            self.end_time_unix_nano,
            self.duration_ns,
            self.rss_bytes
        )
    }
}

/// Complete output of running a PRPL program on `prpl-vm`.
#[derive(Debug, Clone)]
pub struct VmOutcome {
    /// Captured standard output.
    pub stdout: String,
    /// Captured trace / telemetry standard error.
    pub stderr: String,
    /// Deterministic exit code (`0` ok, `1` `exit`, `2` fault `F001`–`F009`).
    pub exit_code: i32,
    /// Optional exit message from `exit "msg"`.
    pub exit_message: Option<String>,
    /// Optional runtime fault (`F001`–`F009`).
    pub fault: Option<VmFault>,
    /// Exact `std/probe` step and byte telemetry.
    pub probe: ProbeCounter,
    /// Peak live bytes observed during execution (tree backend).
    pub peak_bytes: u64,
    /// Per-function call count and total bytes allocated.
    pub fn_stats: BTreeMap<String, (usize, u64)>,
    /// Per-function measured wall time in nanoseconds.
    pub fn_timings_ns: BTreeMap<String, u64>,
    /// Per-imported-package bytes allocated.
    pub pkg_bytes: BTreeMap<String, u64>,
    /// Package `@memory("...")` hints discovered on imported modules.
    pub pkg_mem_hints: BTreeMap<String, String>,
    /// Number of telemetry spans executed (`program` + user functions).
    pub span_count: usize,
    /// Captured OpenTelemetry spans (populated when `otel_mode != "off"` or `telemetry_stream`).
    pub otel_spans: Vec<VmOtelSpan>,
    /// Executed statement lines inside `FnDecl` bodies `(file_basename, line)`.
    pub covered_lines: BTreeSet<(String, usize)>,
    /// Pending snapshot writes `(key -> value)` recorded during this test run.
    pub snapshot_writes: BTreeMap<String, String>,
    /// Files written into the in-memory virtual filesystem during execution (`write`, `write_csv`).
    pub written_files: BTreeMap<String, String>,
}

#[derive(Debug)]
pub(crate) enum Control {
    Next,
    Return(Value),
    MemFull(Value),
    Skip,
    Stop,
    StopGenerator,
    Exit(Option<String>),
    Fault(VmFault),
}

pub(crate) enum StreamStage {
    Filter { pred: Value, line: usize },
    Map { func: Value, line: usize },
}

pub(crate) struct StreamConsumer {
    pub(crate) stages: Vec<StreamStage>,
    pub(crate) limit: Option<usize>,
    pub(crate) out: Vec<Value>,
    pub(crate) for_loop: Option<(Pattern, Block, usize)>,
}

pub(crate) struct Vm<'a> {
    pub(crate) cfg: &'a VmConfig,
    pub(crate) functions: BTreeMap<String, Vec<FnDecl>>,
    pub(crate) records: BTreeMap<String, TypeDecl>,
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    pub(crate) modules: BTreeMap<String, LoadedModule>,
    pub(crate) scopes: Vec<BTreeMap<String, Value>>,
    pub(crate) yield_buf: Option<Vec<Value>>,
    pub(crate) stream_consumer: Option<StreamConsumer>,
    pub(crate) rings: Vec<RingBuf<Value>>,
    pub(crate) boards: Vec<MvccBoard<Value>>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) round_sleep_ms: u64,
    pub(crate) probe: ProbeCounter,
    pub(crate) boundaries: Vec<MemBoundary>,
    pub(crate) scope_bytes: Vec<u64>,
    pub(crate) live_bytes: u64,
    pub(crate) peak_bytes: u64,
    pub(crate) fn_stats: BTreeMap<String, (usize, u64)>,
    pub(crate) fn_timings_ns: BTreeMap<String, u64>,
    pub(crate) pkg_bytes: BTreeMap<String, u64>,
    pub(crate) pkg_mem_hints: BTreeMap<String, String>,
    pub(crate) span_count: usize,
    pub(crate) otel_trace_id: String,
    pub(crate) otel_span_seq: u64,
    pub(crate) otel_stack: Vec<String>,
    pub(crate) otel_spans: Vec<VmOtelSpan>,
    pub(crate) rng_state: u64,
    pub(crate) http_mocks: BTreeMap<String, HttpMockEntry>,
    pub(crate) snap_count: usize,
    pub(crate) snapshot_writes: BTreeMap<String, String>,
    pub(crate) temp_dirs: Vec<PathBuf>,
    pub(crate) current_file: String,
    pub(crate) in_fn_depth: usize,
    pub(crate) covered_lines: BTreeSet<(String, usize)>,
    pub(crate) virtual_fs: BTreeMap<String, String>,
    pub(crate) written_files: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub(crate) struct HttpMockEntry {
    pub(crate) down: bool,
    pub(crate) status: i64,
    pub(crate) body: String,
}

/// Execute a parsed PRPL [`Program`] on the Rust Tier-0 VM.
pub fn run_program(program: &Program, cfg: &VmConfig) -> VmOutcome {
    run_program_with_globals(program, cfg).0
}

/// Execute a parsed PRPL [`Program`] and return both its [`VmOutcome`] and top-level bindings.
pub fn run_program_with_globals(
    program: &Program,
    cfg: &VmConfig,
) -> (VmOutcome, BTreeMap<String, Value>) {
    let mut vm = Vm::new(cfg);
    let root_span_id = vm.enter_vm_span("program");
    let prog_start_mono = vm_mono_ns();
    let prog_start_unix = vm_unix_ns();
    vm.register_decls(program);
    let base_dir = cfg.base_dir.clone();
    vm.load_package_context(program, &base_dir);

    for item in &program.items {
        let ctrl = match item {
            Item::Stmt(s) => vm.exec_stmt(s),
            Item::Export { item: inner, .. } => {
                if let Item::Stmt(s) = inner.as_ref() {
                    vm.exec_stmt(s)
                } else {
                    Control::Next
                }
            }
            _ => Control::Next,
        };
        if let Some(outcome) = vm.finish_if_terminated(ctrl) {
            return (outcome, BTreeMap::new());
        }
    }

    if let Some(mains) = vm.functions.get("main").cloned()
        && let Some(main_fn) = mains.first()
    {
        let main_args = if main_fn.params.is_empty() {
            Vec::new()
        } else {
            vec![Value::List(
                cfg.cli_args
                    .iter()
                    .map(|s| Value::Text(s.clone()))
                    .collect(),
            )]
        };
        match vm.invoke_fn(main_fn, &main_args, main_fn.line) {
            Err(Control::Exit(msg)) => return (vm.exit_outcome(msg), BTreeMap::new()),
            Err(Control::Fault(f)) => return (vm.fault_outcome(f), BTreeMap::new()),
            Ok(_) | Err(_) => {}
        }
    }

    vm.cleanup_temp_dirs();
    vm.span_count += 1;
    vm.exit_vm_span("program", &root_span_id, prog_start_mono, prog_start_unix);
    vm.flush_otel_outputs();
    let globals = vm.scopes.first().cloned().unwrap_or_default();
    let outcome = VmOutcome {
        stdout: vm.stdout,
        stderr: vm.stderr,
        exit_code: 0,
        exit_message: None,
        fault: None,
        probe: vm.probe,
        peak_bytes: vm.peak_bytes,
        fn_stats: vm.fn_stats,
        fn_timings_ns: vm.fn_timings_ns,
        pkg_bytes: vm.pkg_bytes,
        pkg_mem_hints: vm.pkg_mem_hints,
        span_count: vm.span_count,
        otel_spans: vm.otel_spans,
        covered_lines: vm.covered_lines,
        snapshot_writes: vm.snapshot_writes,
        written_files: vm.written_files,
    };
    (outcome, globals)
}

impl<'a> Vm<'a> {
    fn new(cfg: &'a VmConfig) -> Self {
        let current_file = cfg
            .source_file
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        Self {
            cfg,
            functions: BTreeMap::new(),
            records: BTreeMap::new(),
            enums: BTreeMap::new(),
            modules: BTreeMap::new(),
            scopes: vec![BTreeMap::new()],
            yield_buf: None,
            stream_consumer: None,
            rings: Vec::new(),
            boards: Vec::new(),
            stdout: String::new(),
            stderr: String::new(),
            round_sleep_ms: 0,
            probe: ProbeCounter::default(),
            boundaries: Vec::new(),
            scope_bytes: vec![0],
            live_bytes: 0,
            peak_bytes: 0,
            fn_stats: BTreeMap::new(),
            fn_timings_ns: BTreeMap::new(),
            pkg_bytes: BTreeMap::new(),
            pkg_mem_hints: BTreeMap::new(),
            span_count: 0,
            otel_trace_id: vm_make_trace_id(cfg),
            otel_span_seq: 1,
            otel_stack: Vec::new(),
            otel_spans: Vec::new(),
            rng_state: cfg.seed.max(1) ^ 0x9E37_79B9_7F4A_7C15,
            http_mocks: BTreeMap::new(),
            snap_count: 0,
            snapshot_writes: BTreeMap::new(),
            temp_dirs: Vec::new(),
            current_file,
            in_fn_depth: 0,
            covered_lines: BTreeSet::new(),
            virtual_fs: cfg.virtual_files.clone(),
            written_files: BTreeMap::new(),
        }
    }

    fn cleanup_temp_dirs(&self) {
        for d in &self.temp_dirs {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    fn exit_outcome(&self, msg: Option<String>) -> VmOutcome {
        self.cleanup_temp_dirs();
        VmOutcome {
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            exit_code: 1,
            exit_message: msg,
            fault: None,
            probe: self.probe.clone(),
            peak_bytes: self.peak_bytes,
            fn_stats: self.fn_stats.clone(),
            fn_timings_ns: self.fn_timings_ns.clone(),
            pkg_bytes: self.pkg_bytes.clone(),
            pkg_mem_hints: self.pkg_mem_hints.clone(),
            span_count: self.span_count,
            otel_spans: self.otel_spans.clone(),
            covered_lines: self.covered_lines.clone(),
            snapshot_writes: self.snapshot_writes.clone(),
            written_files: self.written_files.clone(),
        }
    }

    fn fault_outcome(&self, f: VmFault) -> VmOutcome {
        self.cleanup_temp_dirs();
        VmOutcome {
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            exit_code: 2,
            exit_message: None,
            fault: Some(f),
            probe: self.probe.clone(),
            peak_bytes: self.peak_bytes,
            fn_stats: self.fn_stats.clone(),
            fn_timings_ns: self.fn_timings_ns.clone(),
            pkg_bytes: self.pkg_bytes.clone(),
            pkg_mem_hints: self.pkg_mem_hints.clone(),
            span_count: self.span_count,
            otel_spans: self.otel_spans.clone(),
            covered_lines: self.covered_lines.clone(),
            snapshot_writes: self.snapshot_writes.clone(),
            written_files: self.written_files.clone(),
        }
    }

    fn otel_enabled(&self) -> bool {
        self.cfg.telemetry_stream || self.cfg.otel_mode != "off"
    }

    fn enter_vm_span(&mut self, _name: &str) -> String {
        if !self.otel_enabled() {
            return String::new();
        }
        let id = format!(
            "{:016x}",
            self.otel_span_seq.wrapping_mul(0x517c_c1b7_2722_0a95)
        );
        self.otel_span_seq += 1;
        self.otel_stack.push(id.clone());
        id
    }

    fn exit_vm_span(&mut self, name: &str, span_id: &str, start_mono: u64, start_unix: u64) {
        if !self.otel_enabled() || span_id.is_empty() {
            return;
        }
        let _ = self.otel_stack.pop();
        let parent_span_id = self
            .otel_stack
            .last()
            .cloned()
            .unwrap_or_else(|| "0000000000000000".to_owned());
        let end_mono = vm_mono_ns();
        let end_unix = vm_unix_ns();
        let sp = VmOtelSpan {
            trace_id: self.otel_trace_id.clone(),
            span_id: span_id.to_owned(),
            parent_span_id,
            name: name.to_owned(),
            start_time_unix_nano: start_unix,
            end_time_unix_nano: end_unix,
            duration_ns: end_mono.saturating_sub(start_mono),
            rss_bytes: self.peak_bytes,
        };
        if self.cfg.telemetry_stream || self.cfg.otel_mode == "stream" {
            self.stderr.push_str(&sp.to_jsonl_line());
        }
        self.otel_spans.push(sp);
    }

    fn flush_otel_outputs(&self) {
        if self.cfg.otel_mode == "file" && !self.otel_spans.is_empty() {
            let path = self
                .cfg
                .otel_out
                .clone()
                .unwrap_or_else(|| PathBuf::from("spans.jsonl"));
            let mut body = String::new();
            for sp in &self.otel_spans {
                body.push_str(&sp.to_jsonl_line());
            }
            let _ = std::fs::write(path, body);
        }
    }

    fn finish_if_terminated(&self, ctrl: Control) -> Option<VmOutcome> {
        match ctrl {
            Control::Exit(msg) => Some(self.exit_outcome(msg)),
            Control::Fault(f) => Some(self.fault_outcome(f)),
            _ => None,
        }
    }

    pub(crate) fn register_decls(&mut self, program: &Program) {
        for item in &program.items {
            let (outer_decs, inner) = match item {
                Item::Export {
                    decorators, item, ..
                } => (decorators.as_slice(), item.as_ref()),
                other => (&[][..], other),
            };
            match inner {
                Item::FnDecl(fd) => {
                    let mut decl = fd.clone();
                    if !outer_decs.is_empty() {
                        let mut merged = outer_decs.to_vec();
                        merged.extend(decl.decorators);
                        decl.decorators = merged;
                    }
                    self.functions
                        .entry(fd.name.clone())
                        .or_default()
                        .push(decl);
                }
                Item::TypeDecl(td) => {
                    self.records.insert(td.name.clone(), td.clone());
                }
                Item::EnumDecl(ed) => {
                    self.enums.insert(
                        ed.name.clone(),
                        ed.variants.iter().map(|v| v.name.clone()).collect(),
                    );
                }
                _ => {}
            }
        }
    }

    fn step(&mut self, line: usize) -> Result<(), Control> {
        self.probe.add_steps(1);
        if self.probe.steps > self.cfg.max_steps {
            return Err(Control::Fault(VmFault::new(
                "F006",
                line,
                "step limit exceeded",
            )));
        }
        Ok(())
    }

    fn push_mem_scope(&mut self) {
        self.scope_bytes.push(0);
    }

    fn pop_mem_scope(&mut self, keep_bytes: u64) {
        if self.scope_bytes.len() <= 1 {
            return;
        }
        let scope_used = self.scope_bytes.pop().unwrap_or(0);
        let promoted = keep_bytes.min(scope_used);
        let freed = scope_used.saturating_sub(promoted);
        if let Some(parent) = self.scope_bytes.last_mut() {
            *parent += promoted;
        }
        self.live_bytes = self.live_bytes.saturating_sub(freed);
        for b in &mut self.boundaries {
            b.release(freed);
        }
    }

    fn charge_alloc(&mut self, bytes: u64, line: usize) -> Result<(), Control> {
        if bytes == 0 {
            return Ok(());
        }
        self.probe.add_bytes(bytes);
        if let Some(b) = self.boundaries.last_mut() {
            if let Err((needed, limit)) = b.try_alloc(bytes) {
                let mut fields = BTreeMap::new();
                fields.insert(
                    "needed".to_owned(),
                    Value::Int(i64::try_from(needed).unwrap_or(i64::MAX)),
                );
                fields.insert(
                    "limit".to_owned(),
                    Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
                );
                return Err(Control::MemFull(Value::Err {
                    kind: "MemoryError".to_owned(),
                    message: format!(
                        "memory is full: {needed} more bytes were needed, and the limit is {limit}"
                    ),
                    fields,
                }));
            }
            for outer in self.boundaries.iter_mut().rev().skip(1) {
                if let Err((needed, limit)) = outer.try_alloc(bytes) {
                    let mut fields = BTreeMap::new();
                    fields.insert(
                        "needed".to_owned(),
                        Value::Int(i64::try_from(needed).unwrap_or(i64::MAX)),
                    );
                    fields.insert(
                        "limit".to_owned(),
                        Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
                    );
                    return Err(Control::MemFull(Value::Err {
                        kind: "MemoryError".to_owned(),
                        message: format!(
                            "memory is full: {needed} more bytes were needed, and the limit is {limit}"
                        ),
                        fields,
                    }));
                }
            }
        }
        self.live_bytes += bytes;
        if self.live_bytes > self.peak_bytes {
            self.peak_bytes = self.live_bytes;
        }
        if let Some(cur) = self.scope_bytes.last_mut() {
            *cur += bytes;
        }
        if let Some(budget) = self.cfg.global_mem_budget
            && self.live_bytes > budget
            && self.boundaries.is_empty()
        {
            return Err(Control::Fault(VmFault::new(
                "F008",
                line,
                "memory budget exceeded outside mem.limit",
            )));
        }
        Ok(())
    }

    fn exec_block(&mut self, block: &Block) -> Control {
        self.scopes.push(BTreeMap::new());
        let mut defers: Vec<Expr> = Vec::new();
        let mut exit_ctrl = Control::Next;

        for stmt in &block.stmts {
            if let Stmt::Defer { expr, .. } = stmt {
                defers.push(expr.clone());
                continue;
            }
            let c = self.exec_stmt(stmt);
            if !matches!(c, Control::Next) {
                exit_ctrl = c;
                break;
            }
        }

        // LIFO defer unwinding on every block exit (`S-CTL-10`).
        for expr in defers.into_iter().rev() {
            let _ = self.eval_expr(&expr);
        }
        self.scopes.pop();
        exit_ctrl
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn exec_stmt(&mut self, stmt: &Stmt) -> Control {
        if self.in_fn_depth > 0 && !self.current_file.is_empty() {
            let ln = match stmt {
                Stmt::Let { line, .. }
                | Stmt::Assign { line, .. }
                | Stmt::If { line, .. }
                | Stmt::Return { line, .. }
                | Stmt::Yield { line, .. }
                | Stmt::Skip { line }
                | Stmt::Stop { line }
                | Stmt::Defer { line, .. }
                | Stmt::Exit { line, .. }
                | Stmt::Expr { line, .. } => *line,
            };
            self.covered_lines.insert((self.current_file.clone(), ln));
        }
        match stmt {
            Stmt::Let {
                pat,
                ty,
                value,
                line,
                ..
            } => {
                if let Err(c) = self.step(*line) {
                    return c;
                }
                let eval_res = if let Some(te) = ty {
                    if is_any_call(value) {
                        Ok(self.gen_any_for_type(te))
                    } else if let Expr::Record { fields, .. } = value
                        && fields
                            .iter()
                            .any(|f| matches!(f, RecordFieldInit::Spread(e) if is_any_call(e)))
                    {
                        self.eval_factory_record(te, fields)
                    } else {
                        self.eval_expr(value)
                    }
                } else {
                    self.eval_expr(value)
                };
                match eval_res {
                    Ok(mut v) => {
                        if let (
                            Value::Record(map),
                            Some(prpl_syntax::ast::TypeExpr::Named { path, .. }),
                        ) = (&v, ty)
                            && let Some(tname) = path.last()
                        {
                            v = self.apply_record_defaults(map.clone(), tname);
                        }
                        if let Some(lim @ prpl_syntax::ast::TypeExpr::Limits { .. }) = ty {
                            let checked = self.validate_as(v.clone(), lim, "");
                            if let Value::Err { message, .. } = checked {
                                return Control::Fault(VmFault::new("F005", *line, message));
                            }
                            v = checked;
                        }
                        self.bind_pattern(pat, v);
                        Control::Next
                    }
                    Err(c) => c,
                }
            }
            Stmt::Assign {
                target,
                op,
                value,
                line,
            } => self.exec_assign(target, *op, value, *line),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                line,
            } => self.exec_if(cond, then_block, else_branch.as_ref(), *line),
            Stmt::Return { value, line } => {
                if let Err(c) = self.step(*line) {
                    return c;
                }
                match value {
                    Some(e) => match self.eval_expr(e) {
                        Ok(v) => Control::Return(v),
                        Err(c) => c,
                    },
                    None => Control::Return(Value::Void),
                }
            }
            Stmt::Yield { value, line } => self.exec_yield(value, *line),
            Stmt::Exit { message, .. } => {
                let msg = message
                    .as_ref()
                    .and_then(|e| self.eval_expr(e).ok())
                    .map(|v| show_value(&v));
                Control::Exit(msg)
            }
            Stmt::Skip { .. } => Control::Skip,
            Stmt::Stop { .. } => Control::Stop,
            Stmt::Expr { expr, line } => {
                if let Err(c) = self.step(*line) {
                    return c;
                }
                match self.eval_expr(expr) {
                    Ok(_) => Control::Next,
                    Err(c) => c,
                }
            }
            Stmt::Defer { .. } => Control::Next,
        }
    }

    fn exec_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let rhs = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if let Expr::Index {
            value: base,
            indices,
            ..
        } = target
            && let Expr::Ident { name, .. } = base.as_ref()
            && let Some(IndexItem::Single(idx_expr)) = indices.first()
        {
            let idx_val = match self.eval_expr(idx_expr) {
                Ok(Value::Int(i)) => i,
                Ok(_) => return Control::Fault(VmFault::new("F003", line, "index must be int")),
                Err(c) => return c,
            };
            let Some(Value::List(mut xs)) = self.lookup(name) else {
                return Control::Next;
            };
            let len = i64::try_from(xs.len()).unwrap_or(0);
            let actual = if idx_val < 0 { len + idx_val } else { idx_val };
            let Ok(u_idx) = usize::try_from(actual) else {
                return Control::Fault(VmFault::new("F003", line, "index out of bounds"));
            };
            if u_idx >= xs.len() {
                return Control::Fault(VmFault::new("F003", line, "index out of bounds"));
            }
            xs[u_idx] = rhs;
            self.assign_var(name, Value::List(xs));
            return Control::Next;
        }
        if let Expr::Field {
            value: base, field, ..
        } = target
            && let Expr::Ident { name, .. } = base.as_ref()
            && let Some(Value::Record(mut map)) = self.lookup(name)
        {
            map.insert(field.clone(), rhs);
            self.assign_var(name, Value::Record(map));
            return Control::Next;
        }
        let Expr::Ident { name, .. } = target else {
            return Control::Next;
        };
        let next_val = if op == AssignOp::Set {
            rhs
        } else {
            let cur = self.lookup(name).unwrap_or(Value::Int(0));
            let bin = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Set => unreachable!(),
            };
            match apply_binary(bin, &cur, &rhs, line) {
                Ok(v) => v,
                Err(c) => return c,
            }
        };
        self.assign_var(name, next_val);
        Control::Next
    }

    fn exec_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        line: usize,
    ) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let mut is_bindings: Vec<(Pattern, Value)> = Vec::new();
        let matched = if let Expr::Is { expr, target, .. } = cond {
            match self.eval_expr(expr) {
                Ok(val) => match_is_target(&val, target, &mut is_bindings),
                Err(c) => return c,
            }
        } else {
            match self.eval_expr(cond) {
                Ok(Value::Bool(b)) => b,
                Ok(_) => false,
                Err(c) => return c,
            }
        };

        if matched {
            self.scopes.push(BTreeMap::new());
            for (pat, val) in is_bindings {
                self.bind_pattern(&pat, val);
            }
            let c = self.exec_block(then_block);
            self.scopes.pop();
            c
        } else if let Some(eb) = else_branch {
            match eb {
                ElseBranch::Block(b) => self.exec_block(b),
                ElseBranch::ElseIf(inner) => self.exec_stmt(inner),
            }
        } else {
            Control::Next
        }
    }

    pub(crate) fn eval_expr(&mut self, expr: &Expr) -> Result<Value, Control> {
        match expr {
            Expr::Int { value, unit, .. } => {
                if let Some(u) = unit.as_deref()
                    && let Some(mult) = prpl_stdlib::parse_mem_unit_multiplier(u)
                    && let Ok(m_i64) = i64::try_from(mult)
                {
                    return Ok(Value::Int(value.saturating_mul(m_i64)));
                }
                Ok(Value::Int(*value))
            }
            Expr::Float { value, unit, .. } => Ok(make_float_value(*value, unit.as_deref())),
            Expr::Bool { value, .. } => Ok(Value::Bool(*value)),
            Expr::Null { .. } => Ok(Value::Null),
            Expr::Ident { name, .. } => Ok(self.lookup(name).unwrap_or(Value::Null)),
            Expr::Str { parts, line, .. } => self.eval_str(parts, *line),
            Expr::List { items, line } => self.eval_list(items, *line),
            Expr::Record { fields, line } => self.eval_record(fields, *line),
            Expr::Unary { op, expr, line } => self.eval_unary(*op, expr, *line),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.eval_binary(*op, left, right, *line),
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => self.eval_range(start, end, *inclusive),
            Expr::Field { value, field, .. } => self.eval_field(value, field),
            Expr::Index {
                value,
                indices,
                line,
            } => self.eval_index(value, indices, *line),
            Expr::As { expr, ty, .. } => {
                let v = self.eval_expr(expr)?;
                Ok(self.validate_as(v, ty, ""))
            }
            Expr::Or { left, action, .. } => self.eval_or(left, action),
            Expr::Is { expr, target, .. } => {
                let v = self.eval_expr(expr)?;
                let mut dummy = Vec::new();
                Ok(Value::Bool(match_is_target(&v, target, &mut dummy)))
            }
            Expr::Pipe { left, right, line } => self.eval_pipe(left, right, *line),
            Expr::Call { callee, args, line } => self.eval_call(callee, args, *line),
            Expr::Lambda { params, body, .. } => Ok(self.make_closure(params, body)),
            Expr::For { kind, body, line } => self.eval_for(kind, body, *line),
        }
    }

    fn eval_str(&mut self, parts: &[StrPart], line: usize) -> Result<Value, Control> {
        let mut out = String::new();
        for p in parts {
            match p {
                StrPart::Literal(s) => out.push_str(s),
                StrPart::Interp(e) => out.push_str(&show_value(&self.eval_expr(e)?)),
            }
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
                out.extend(sub);
            } else {
                out.push(v);
            }
        }
        let val = Value::List(out);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn eval_record(&mut self, fields: &[RecordFieldInit], line: usize) -> Result<Value, Control> {
        let mut map = IndexMap::new();
        for f in fields {
            match f {
                RecordFieldInit::Field { name, value } => {
                    map.insert(name.clone(), self.eval_expr(value)?);
                }
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(sub) = self.eval_expr(e)? {
                        map.extend(sub);
                    }
                }
            }
        }
        let val = Value::Record(map);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn eval_unary(&mut self, op: UnaryOp, expr: &Expr, line: usize) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        match (op, v) {
            (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnaryOp::Neg, Value::Int(n)) => n
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            (UnaryOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnaryOp::Neg, Value::Quantity(f, dims)) => Ok(Value::Quantity(-f, dims)),
            (_, other) => Ok(other),
        }
    }

    fn eval_range(&mut self, start: &Expr, end: &Expr, inclusive: bool) -> Result<Value, Control> {
        let Value::Int(lo) = self.eval_expr(start)? else {
            return Ok(Value::List(Vec::new()));
        };
        let Value::Int(hi) = self.eval_expr(end)? else {
            return Ok(Value::List(Vec::new()));
        };
        let items: Vec<Value> = if inclusive {
            (lo..=hi).map(Value::Int).collect()
        } else {
            (lo..hi).map(Value::Int).collect()
        };
        Ok(Value::List(items))
    }

    fn eval_field(&mut self, value: &Expr, field: &str) -> Result<Value, Control> {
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
        match self.eval_expr(value)? {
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
            other => Ok(eval_value_attr(&other, field).unwrap_or(Value::Null)),
        }
    }

    fn eval_pipe(&mut self, left: &Expr, right: &Expr, line: usize) -> Result<Value, Control> {
        let lhs = self.eval_expr(left)?;
        if let Expr::Call { callee, args, .. } = right {
            let mut eval_args = vec![lhs];
            for (_, a) in args {
                eval_args.push(self.eval_expr(a)?);
            }
            self.eval_call_values(callee, eval_args, line)
        } else {
            self.eval_call_values(right, vec![lhs], line)
        }
    }

    fn eval_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
        {
            if name == "mem" && field == "limit" {
                return self.eval_mem_limit(args, line);
            }
            if name == "gpu" && field == "run" {
                return self.eval_gpu_run(args, line);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if name == "sizeof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
            {
                return Ok(Value::Int(self.compute_sizeof(tname)));
            }
            if name == "offsetof"
                && let Some((_, Expr::Ident { name: tname, .. })) = args.first()
                && let Some((_, field_expr)) = args.get(1)
            {
                let fname = show_value(&self.eval_expr(field_expr)?);
                return Ok(Value::Int(self.compute_offsetof(tname, &fname)));
            }
        }
        let mut eval_args = Vec::new();
        let mut arg_idents: Vec<Option<String>> = Vec::new();
        for (spread, a) in args {
            let v = self.eval_expr(a)?;
            if *spread && let Value::List(sub) = v {
                for item in sub {
                    eval_args.push(item);
                    arg_idents.push(None);
                }
            } else {
                arg_idents.push(match a {
                    Expr::Ident { name, .. } => Some(name.clone()),
                    _ => None,
                });
                eval_args.push(v);
            }
        }
        if let Expr::Ident { name, .. } = callee
            && let Some(overloads) = self.functions.get(name).cloned()
            && let Some(fd) = self.select_overload(&overloads, &eval_args)
            && fd.params.iter().any(|p| p.is_mut)
        {
            return self.invoke_fn_with_mut(&fd, &eval_args, &arg_idents, line);
        }
        self.eval_call_values(callee, eval_args, line)
    }

    fn make_closure(
        &self,
        params: &[(Pattern, Option<prpl_syntax::ast::TypeExpr>)],
        body: &LambdaBody,
    ) -> Value {
        let mut env = BTreeMap::new();
        for s in &self.scopes {
            env.extend(s.clone());
        }
        Value::Closure {
            params: params.iter().map(|(p, _)| p.clone()).collect(),
            body: body.clone(),
            env,
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
    ) -> Result<Value, Control> {
        if op == BinOp::And {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(false) {
                Ok(Value::Bool(false))
            } else {
                self.eval_expr(right)
            };
        }
        if op == BinOp::Or {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(true) {
                Ok(Value::Bool(true))
            } else {
                self.eval_expr(right)
            };
        }
        let lv = self.eval_expr(left)?;
        let rv = self.eval_expr(right)?;
        apply_binary(op, &lv, &rv, line)
    }

    fn eval_index(
        &mut self,
        value: &Expr,
        indices: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        let base = self.eval_expr(value)?;
        self.eval_index_axes(base, indices, line)
    }

    fn eval_slice_bounds(
        &mut self,
        start: Option<&Expr>,
        end: Option<&Expr>,
        len: usize,
        inclusive: bool,
    ) -> Result<(usize, usize), Control> {
        let lo = match start {
            Some(e) => match self.eval_expr(e)? {
                Value::Int(i) => resolve_slice_bound(i, len),
                _ => 0,
            },
            None => 0,
        };
        let hi = match end {
            Some(e) => match self.eval_expr(e)? {
                Value::Int(i) => resolve_slice_end(i, len, inclusive),
                _ => len,
            },
            None => len,
        };
        Ok((lo, hi.max(lo)))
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
            (Value::List(xs), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        "F003",
                        line,
                        "index must be int",
                    )));
                };
                let u = resolve_signed_index(i, xs.len()).ok_or_else(|| {
                    Control::Fault(VmFault::new(
                        "F003",
                        line,
                        format!("index {i} out of bounds for length {}", xs.len()),
                    ))
                })?;
                let elem = xs[u].clone();
                self.eval_index_axes(elem, rest, line)
            }
            (Value::Text(s), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        "F003",
                        line,
                        "index must be int",
                    )));
                };
                let chars: Vec<char> = s.chars().collect();
                let u = resolve_signed_index(i, chars.len()).ok_or_else(|| {
                    Control::Fault(VmFault::new(
                        "F003",
                        line,
                        format!("index {i} out of bounds for length {}", chars.len()),
                    ))
                })?;
                Ok(Value::Text(chars[u].to_string()))
            }
            (
                Value::List(xs),
                IndexItem::Slice {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let (lo, hi) =
                    self.eval_slice_bounds(start.as_ref(), end.as_ref(), xs.len(), *inclusive)?;
                let slice = xs[lo..hi].to_vec();
                if rest.is_empty() {
                    Ok(Value::List(slice))
                } else {
                    let mut out = Vec::with_capacity(slice.len());
                    for item in slice {
                        out.push(self.eval_index_axes(item, rest, line)?);
                    }
                    Ok(Value::List(out))
                }
            }
            (
                Value::Text(s),
                IndexItem::Slice {
                    start,
                    end,
                    inclusive,
                },
            ) => {
                let len = unicode_scalar_len(&s);
                let (lo, hi) =
                    self.eval_slice_bounds(start.as_ref(), end.as_ref(), len, *inclusive)?;
                Ok(Value::Text(text::slice_chars(&s, lo, hi)))
            }
            _ => Ok(Value::Null),
        }
    }

    fn eval_or(&mut self, left: &Expr, action: &OrAction) -> Result<Value, Control> {
        let v = self.eval_expr(left)?;
        let is_error_enum =
            matches!(&v, Value::Enum { enum_name, .. } if enum_name.ends_with("Error"));
        if !matches!(v, Value::Err { .. } | Value::Null) && !is_error_enum {
            return Ok(v);
        }
        match action {
            OrAction::Default(def) => self.eval_expr(def),
            OrAction::Return(opt) => {
                let ret = match opt {
                    Some(e) => self.eval_expr(e)?,
                    None => v,
                };
                Err(Control::Return(ret))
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

    #[allow(clippy::too_many_lines)]
    fn eval_for(&mut self, kind: &ForKind, body: &Block, line: usize) -> Result<Value, Control> {
        match kind {
            ForKind::Each { pat, iter, cap } => {
                let raw_iter = self.eval_expr(iter)?;
                if let Value::Stream(op) = raw_iter {
                    return self.eval_for_stream(*op, pat, body, line);
                }
                let seq = match raw_iter {
                    Value::List(xs) => xs,
                    Value::Text(s) => s.chars().map(|c| Value::Text(c.to_string())).collect(),
                    _ => Vec::new(),
                };
                let prev_yield = self.yield_buf.replace(Vec::new());
                let batch_size = match cap {
                    Some(prpl_syntax::ast::CapSpec::Fixed(n)) if *n > 1 => {
                        usize::try_from(*n).unwrap_or(1)
                    }
                    _ => 1,
                };
                let mut worker_clocks = vec![0u64; self.cfg.sched_cores.max(1)];
                let mut round_idx = 0usize;
                let mut first_err: Option<Control> = None;
                for chunk in seq.chunks(batch_size) {
                    let mut stopped = false;
                    // For cap > 1, a wave's rounds share a memory scope until the wave finishes (S-MEM-19).
                    if batch_size > 1 {
                        self.push_mem_scope();
                    }
                    let wave_before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
                    for item in chunk {
                        self.step(line)?;
                        self.scopes.push(BTreeMap::new());
                        if batch_size == 1 {
                            self.push_mem_scope();
                        }
                        let before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
                        self.round_sleep_ms = 0;
                        self.bind_pattern(pat, item.clone());
                        let ctrl = self.exec_block(body);
                        if self.cfg.trace_sched && cap.is_some() {
                            let cores = worker_clocks.len();
                            let w_idx = if self.cfg.sched_mode == "pinned" {
                                round_idx % cores
                            } else {
                                worker_clocks
                                    .iter()
                                    .enumerate()
                                    .min_by_key(|&(_, &t)| t)
                                    .map_or(0, |(idx, _)| idx)
                            };
                            let start_ms = worker_clocks[w_idx];
                            let end_ms = start_ms + self.round_sleep_ms;
                            worker_clocks[w_idx] = end_ms;
                            let _ = writeln!(
                                self.stderr,
                                "round {round_idx} on worker {}, {start_ms} to {end_ms} ms",
                                w_idx + 1
                            );
                        }
                        round_idx += 1;
                        if batch_size == 1 {
                            let kept: u64 = self
                                .yield_buf
                                .as_ref()
                                .map_or(0, |yb| yb[before_y..].iter().map(size_deep_value).sum());
                            self.pop_mem_scope(kept);
                        }
                        self.scopes.pop();
                        match ctrl {
                            Control::Next | Control::Skip => {}
                            Control::Stop => {
                                stopped = true;
                                break;
                            }
                            other => {
                                if first_err.is_none() {
                                    first_err = Some(other);
                                }
                            }
                        }
                    }
                    if batch_size > 1 {
                        let kept: u64 = self.yield_buf.as_ref().map_or(0, |yb| {
                            yb[wave_before_y..].iter().map(size_deep_value).sum()
                        });
                        self.pop_mem_scope(kept);
                    }
                    if let Some(err) = first_err {
                        self.yield_buf = prev_yield;
                        return Err(err);
                    }
                    if stopped {
                        break;
                    }
                }
                let yielded = self.yield_buf.take().unwrap_or_default();
                self.yield_buf = prev_yield;
                if yielded.is_empty() {
                    Ok(Value::Void)
                } else {
                    let val = Value::List(yielded);
                    self.charge_alloc(size_of_value(&val), line)?;
                    Ok(val)
                }
            }
            ForKind::While(cond) => {
                while self.eval_expr(cond)? == Value::Bool(true) {
                    self.step(line)?;
                    match self.exec_block(body) {
                        Control::Next | Control::Skip => {}
                        Control::Stop => break,
                        other => return Err(other),
                    }
                }
                Ok(Value::Void)
            }
            ForKind::Forever => {
                loop {
                    self.step(line)?;
                    match self.exec_block(body) {
                        Control::Next | Control::Skip => {}
                        Control::Stop => break,
                        other => return Err(other),
                    }
                }
                Ok(Value::Void)
            }
        }
    }

    fn eval_mem_limit(&mut self, args: &[(bool, Expr)], line: usize) -> Result<Value, Control> {
        let limit_val = args
            .first()
            .map(|(_, e)| self.eval_expr(e))
            .transpose()?
            .unwrap_or(Value::Int(65_536));
        let limit_bytes = match limit_val {
            Value::Int(n) => u64::try_from(n).unwrap_or(65_536),
            Value::Text(s) => prpl_stdlib::parse_mem_size_str(&s).unwrap_or(65_536),
            _ => 65_536,
        };
        let eff_limit = self
            .cfg
            .global_mem_budget
            .map_or(limit_bytes, |gb| limit_bytes.min(gb));
        let Some((_, body_expr)) = args.get(1) else {
            return Ok(Value::Void);
        };
        let closure = self.eval_expr(body_expr)?;
        self.boundaries.push(MemBoundary::new(eff_limit));
        self.push_mem_scope();
        let res = self.invoke_value(closure, Vec::new(), line);
        let kept = match &res {
            Ok(v) => size_deep_value(v),
            _ => 0,
        };
        self.pop_mem_scope(kept);
        self.boundaries.pop();
        match res {
            Ok(v) | Err(Control::MemFull(v) | Control::Return(v @ Value::Err { .. })) => Ok(v),
            Err(other) => Err(other),
        }
    }

    fn eval_gpu_run(&mut self, args: &[(bool, Expr)], line: usize) -> Result<Value, Control> {
        let Some((
            _,
            Expr::Ident {
                name: kernel_name, ..
            },
        )) = args.first()
        else {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                "gpu.run expects a @gpu kernel function name",
            )));
        };
        let Some(fd) = self
            .functions
            .get(kernel_name)
            .and_then(|v| v.first())
            .cloned()
        else {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                format!("gpu.run unknown kernel '{kernel_name}'"),
            )));
        };
        if !fd.decorators.iter().any(|d| d.name == "gpu") {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                format!("gpu.run needs a function marked @gpu (got '{kernel_name}')"),
            )));
        }
        let Some((_, count_expr)) = args.get(1) else {
            return Err(Control::Fault(VmFault::new(
                "F002",
                line,
                "gpu.run requires a count argument",
            )));
        };
        let n = match self.eval_expr(count_expr)? {
            Value::Int(k) if k >= 0 => k,
            _ => {
                return Err(Control::Fault(VmFault::new(
                    "F002",
                    line,
                    "gpu.run count must be a non-negative int",
                )));
            }
        };
        let mut extra_vals = Vec::new();
        let mut extra_idents = Vec::new();
        for (_, expr) in args.iter().skip(2) {
            extra_vals.push(self.eval_expr(expr)?);
            extra_idents.push(match expr {
                Expr::Ident { name, .. } => Some(name.clone()),
                _ => None,
            });
        }
        for i in 0..n {
            let mut call_args = Vec::with_capacity(1 + extra_vals.len());
            let mut call_idents = Vec::with_capacity(1 + extra_idents.len());
            call_args.push(Value::Int(i));
            call_idents.push(None);
            for (v, id) in extra_vals.iter().zip(extra_idents.iter()) {
                let live_v = id
                    .as_deref()
                    .and_then(|name| self.lookup(name))
                    .unwrap_or_else(|| v.clone());
                call_args.push(live_v);
                call_idents.push(id.clone());
            }
            let _ = self.invoke_fn_with_mut(&fd, &call_args, &call_idents, line)?;
        }
        Ok(Value::Void)
    }

    fn compute_sizeof(&self, tname: &str) -> i64 {
        let Some(td) = self.records.get(tname) else {
            return type_prim_size_align(tname).0;
        };
        let TypeExpr::Record(fields) = &td.ty else {
            return 8;
        };
        let packed = td.decorators.iter().any(|d| d.name == "pack");
        let mut offset = 0i64;
        let mut max_align = 1i64;
        for f in fields {
            let (sz, al) = self.type_expr_size_align(&f.ty);
            let eff_al = if packed { 1 } else { al };
            max_align = max_align.max(eff_al);
            offset = align_up(offset, eff_al) + sz;
        }
        align_up(offset, max_align)
    }

    fn compute_offsetof(&self, tname: &str, fname: &str) -> i64 {
        let Some(td) = self.records.get(tname) else {
            return 0;
        };
        let TypeExpr::Record(fields) = &td.ty else {
            return 0;
        };
        let packed = td.decorators.iter().any(|d| d.name == "pack");
        let mut offset = 0i64;
        for f in fields {
            let (sz, al) = self.type_expr_size_align(&f.ty);
            let eff_al = if packed { 1 } else { al };
            offset = align_up(offset, eff_al);
            if f.name == fname {
                return offset;
            }
            offset += sz;
        }
        0
    }

    fn type_expr_size_align(&self, ty: &TypeExpr) -> (i64, i64) {
        match ty {
            TypeExpr::Named { path, .. } => {
                let name = path.last().map_or("", String::as_str);
                if self.records.contains_key(name) {
                    (self.compute_sizeof(name), 8)
                } else {
                    type_prim_size_align(name)
                }
            }
            _ => (8, 8),
        }
    }

    fn eval_call_values(
        &mut self,
        callee: &Expr,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, Control> {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name: mod_name, .. } = value.as_ref()
        {
            if self.enums.contains_key(mod_name) {
                return Ok(Value::Enum {
                    enum_name: mod_name.clone(),
                    variant: field.clone(),
                    fields: args,
                });
            }
            if let Some(res) = self.eval_std_call(mod_name, field, &args, line)? {
                return Ok(res);
            }
            if let Some(module) = self.modules.get(mod_name).cloned()
                && let Some(overloads) = module.functions.get(field).cloned()
                && let Some(fd) = self.select_overload(&overloads, &args)
            {
                for d in &fd.decorators {
                    if d.name == "memory"
                        && let Some(Expr::Str { parts, .. }) = d.args.first()
                    {
                        let hint: String = parts
                            .iter()
                            .filter_map(|p| match p {
                                StrPart::Literal(s) => Some(s.as_str()),
                                StrPart::Interp(_) => None,
                            })
                            .collect();
                        if !hint.is_empty() {
                            self.pkg_mem_hints.insert(mod_name.clone(), hint);
                        }
                    }
                }
                let bytes_before = self.probe.bytes;
                let saved_fns = std::mem::replace(&mut self.functions, module.functions);
                let saved_recs = std::mem::replace(&mut self.records, module.records);
                let saved_enums = std::mem::replace(&mut self.enums, module.enums);
                let saved_mods = std::mem::replace(&mut self.modules, module.deps);
                self.scopes.push(module.globals);
                let res = self.invoke_fn(&fd, &args, line);
                self.scopes.pop();
                self.functions = saved_fns;
                self.records = saved_recs;
                self.enums = saved_enums;
                self.modules = saved_mods;
                let alloc_delta = self.probe.bytes.saturating_sub(bytes_before);
                *self.pkg_bytes.entry(mod_name.clone()).or_insert(0) += alloc_delta;
                return res;
            }
        }
        if let Expr::Field { value, field, .. } = callee {
            let recv = self.eval_expr(value)?;
            if let Value::Record(ref m) = recv
                && let Some(callable) = m.get(field).cloned()
                && matches!(callable, Value::Closure { .. })
            {
                return self.invoke_value(callable, args, line);
            }
            if let Some(res) = self.eval_value_method(recv, field, &args, line)? {
                return Ok(res);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if let Some(res) = self.eval_builtin(name, &args, line)? {
                return Ok(res);
            }
            if let Some(overloads) = self.functions.get(name).cloned()
                && let Some(fd) = self.select_overload(&overloads, &args)
            {
                return self.invoke_fn(&fd, &args, line);
            }
        }
        let target = self.eval_expr(callee)?;
        self.invoke_value(target, args, line)
    }

    fn select_overload(&self, overloads: &[FnDecl], args: &[Value]) -> Option<FnDecl> {
        if overloads.len() <= 1 {
            return overloads.first().cloned();
        }
        for fd in overloads {
            if fd.params.len() != args.len() {
                continue;
            }
            let all_match = fd
                .params
                .iter()
                .zip(args.iter())
                .all(|(p, a)| self.value_matches_type_expr(a, &p.ty));
            if all_match {
                return Some(fd.clone());
            }
        }
        overloads.first().cloned()
    }

    fn value_matches_type_expr(&self, val: &Value, ty: &prpl_syntax::ast::TypeExpr) -> bool {
        use prpl_syntax::ast::TypeExpr;
        match (val, ty) {
            (Value::Int(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("int") =>
            {
                true
            }
            (Value::Float(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("float") =>
            {
                true
            }
            (Value::Text(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("text") =>
            {
                true
            }
            (Value::Bool(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("bool") =>
            {
                true
            }
            (Value::Record(map), TypeExpr::Named { path, .. }) => {
                if let Some(name) = path.last()
                    && let Some(td) = self.records.get(name)
                    && let TypeExpr::Record(fields) = &td.ty
                {
                    return fields
                        .iter()
                        .all(|f| f.optional || f.default.is_some() || map.contains_key(&f.name));
                }
                false
            }
            (Value::List(_), TypeExpr::List(_)) => true,
            _ => false,
        }
    }

    fn invoke_fn_with_mut(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        arg_idents: &[Option<String>],
        line: usize,
    ) -> Result<Value, Control> {
        self.step(line)?;
        self.scopes.push(BTreeMap::new());
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if param.is_rest {
                Value::List(args.get(idx..).map_or_else(Vec::new, ToOwned::to_owned))
            } else if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                self.eval_expr(def)?
            } else {
                Value::Null
            };
            self.bind_pattern(&param.pat, val);
        }
        let ctrl = self.exec_block(&fd.body);
        let popped = self.scopes.pop().unwrap_or_default();
        for (idx, param) in fd.params.iter().enumerate() {
            if param.is_mut
                && let Pattern::Ident(pname) = &param.pat
                && let Some(Some(caller_name)) = arg_idents.get(idx)
                && let Some(updated) = popped.get(pname)
            {
                self.assign_var(caller_name, updated.clone());
            }
        }
        match ctrl {
            Control::Next => Ok(Value::Void),
            Control::Return(v) => Ok(v),
            other => Err(other),
        }
    }

    fn invoke_fn(&mut self, fd: &FnDecl, args: &[Value], line: usize) -> Result<Value, Control> {
        self.step(line)?;
        self.span_count += 1;
        let bytes_before = self.probe.bytes;
        let entry = self.fn_stats.entry(fd.name.clone()).or_insert((0, 0));
        entry.0 += 1;
        if self.cfg.telemetry_stream {
            use std::fmt::Write as _;
            let _ = writeln!(
                self.stderr,
                "{{\"name\": \"fn {}\", \"kind\": \"span\"}}",
                fd.name
            );
        }
        let _ = bytes_before;
        for dec in &fd.decorators {
            if dec.name == "stage"
                && let Some(Expr::Str { parts, .. }) = dec.args.first()
            {
                let mut stage_name = String::new();
                for p in parts {
                    if let StrPart::Literal(s) = p {
                        stage_name.push_str(s);
                    }
                }
                if self.cfg.failed_stages.contains(&stage_name) {
                    let mut fields = BTreeMap::new();
                    fields.insert("stage".to_owned(), Value::Text(stage_name.clone()));
                    return Ok(Value::Err {
                        kind: "NodeError".to_owned(),
                        message: format!("stage {stage_name} is down"),
                        fields,
                    });
                }
            }
        }
        // Apply user-defined @decorator wrappers bottom-up (S-DEC-4..6)
        let user_decs: Vec<FnDecl> = fd
            .decorators
            .iter()
            .rev()
            .filter_map(|d| {
                self.functions.get(&d.name).and_then(|fs| {
                    fs.iter()
                        .find(|cand| cand.decorators.iter().any(|cd| cd.name == "decorator"))
                        .cloned()
                })
            })
            .collect();
        if !user_decs.is_empty() && args.is_empty() {
            let mut inner_fd = fd.clone();
            inner_fd.decorators.clear();
            let mut wrapped = Value::Closure {
                params: Vec::new(),
                body: LambdaBody::Block(inner_fd.body.clone()),
                env: BTreeMap::new(),
            };
            for dec_fn in user_decs {
                wrapped = self.run_fn_body(&dec_fn, &[wrapped])?;
            }
            return self.invoke_value(wrapped, Vec::new(), line);
        }
        if fd.ret.as_ref().is_some_and(|r| r.is_yield) {
            return Ok(Value::Stream(Box::new(StreamOp::Gen {
                fd: Box::new(fd.clone()),
                args: args.to_vec(),
                line,
            })));
        }
        self.run_fn_body(fd, args)
    }

    pub(crate) fn materialize_stream(&mut self, op: StreamOp) -> Result<Vec<Value>, Control> {
        self.drive_stream(op, None)
    }

    fn eval_for_stream(
        &mut self,
        op: StreamOp,
        pat: &Pattern,
        body: &Block,
        line: usize,
    ) -> Result<Value, Control> {
        let prev_yield = self.yield_buf.replace(Vec::new());
        let res = self.drive_stream(op, Some((pat.clone(), body.clone(), line)));
        let yielded = self.yield_buf.take().unwrap_or_default();
        self.yield_buf = prev_yield;
        res?;
        if yielded.is_empty() {
            Ok(Value::Void)
        } else {
            let val = Value::List(yielded);
            self.charge_alloc(size_of_value(&val), line)?;
            Ok(val)
        }
    }

    fn drive_stream(
        &mut self,
        op: StreamOp,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        let mut stages = Vec::new();
        let mut limit = None;
        let mut cur = op;
        loop {
            match cur {
                StreamOp::Gen { fd, args, .. } => {
                    stages.reverse();
                    if limit == Some(0) {
                        return Ok(Vec::new());
                    }
                    let prev = self.stream_consumer.replace(StreamConsumer {
                        stages,
                        limit,
                        out: Vec::new(),
                        for_loop,
                    });
                    let ctrl = self.run_fn_body(&fd, &args);
                    let consumer = self.stream_consumer.take();
                    self.stream_consumer = prev;
                    return match ctrl {
                        Ok(_) | Err(Control::StopGenerator) => {
                            Ok(consumer.map_or_else(Vec::new, |c| c.out))
                        }
                        Err(other) => Err(other),
                    };
                }
                StreamOp::Filter { inner, pred, line } => {
                    stages.push(StreamStage::Filter { pred, line });
                    cur = *inner;
                }
                StreamOp::Map { inner, func, line } => {
                    stages.push(StreamStage::Map { func, line });
                    cur = *inner;
                }
                StreamOp::Take { inner, limit: lim } => {
                    limit = Some(limit.map_or(lim, |prev: usize| prev.min(lim)));
                    cur = *inner;
                }
                StreamOp::FileLines {
                    path,
                    virtual_content,
                } => {
                    stages.reverse();
                    return self.drive_file_lines_stream(
                        path.as_deref(),
                        virtual_content.as_deref(),
                        stages,
                        limit,
                        for_loop,
                    );
                }
                StreamOp::FileChunks {
                    path,
                    virtual_content,
                    chunk_bytes,
                } => {
                    stages.reverse();
                    return self.drive_file_chunks_stream(
                        path.as_deref(),
                        virtual_content.as_deref(),
                        chunk_bytes,
                        stages,
                        limit,
                        for_loop,
                    );
                }
            }
        }
    }

    fn drive_file_lines_stream(
        &mut self,
        path: Option<&std::path::Path>,
        virtual_content: Option<&str>,
        stages: Vec<StreamStage>,
        limit: Option<usize>,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        use std::io::BufRead;
        if limit == Some(0) {
            return Ok(Vec::new());
        }
        let prev = self.stream_consumer.replace(StreamConsumer {
            stages,
            limit,
            out: Vec::new(),
            for_loop,
        });
        let mut term: Option<Control> = None;
        if let Some(raw) = virtual_content {
            for line in raw.lines() {
                let ctrl = self.feed_stream_consumer(Value::Text(line.to_owned()));
                if !matches!(ctrl, Control::Next) {
                    term = Some(ctrl);
                    break;
                }
            }
        } else if let Some(p) = path
            && let Ok(file) = std::fs::File::open(p)
        {
            let mut reader = std::io::BufReader::with_capacity(65_536, file);
            let mut buf = String::new();
            loop {
                buf.clear();
                match reader.read_line(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = buf.trim_end_matches(['\r', '\n']);
                        let ctrl = self.feed_stream_consumer(Value::Text(trimmed.to_owned()));
                        if !matches!(ctrl, Control::Next) {
                            term = Some(ctrl);
                            break;
                        }
                    }
                }
            }
        }
        let consumer = self.stream_consumer.take();
        self.stream_consumer = prev;
        match term {
            None | Some(Control::StopGenerator) => Ok(consumer.map_or_else(Vec::new, |c| c.out)),
            Some(other) => Err(other),
        }
    }

    fn drive_file_chunks_stream(
        &mut self,
        path: Option<&std::path::Path>,
        virtual_content: Option<&str>,
        chunk_bytes: usize,
        stages: Vec<StreamStage>,
        limit: Option<usize>,
        for_loop: Option<(Pattern, Block, usize)>,
    ) -> Result<Vec<Value>, Control> {
        use std::io::BufRead;
        if limit == Some(0) {
            return Ok(Vec::new());
        }
        let prev = self.stream_consumer.replace(StreamConsumer {
            stages,
            limit,
            out: Vec::new(),
            for_loop,
        });
        let mut term: Option<Control> = None;
        let mut acc = String::with_capacity(chunk_bytes.min(262_144));
        if let Some(raw) = virtual_content {
            for line in raw.split_inclusive('\n') {
                if !acc.is_empty() && acc.len() + line.len() > chunk_bytes {
                    let chunk = std::mem::take(&mut acc);
                    let ctrl = self.feed_stream_consumer(Value::Text(chunk));
                    if !matches!(ctrl, Control::Next) {
                        term = Some(ctrl);
                        break;
                    }
                }
                acc.push_str(line);
            }
            if term.is_none() && !acc.is_empty() {
                let ctrl = self.feed_stream_consumer(Value::Text(std::mem::take(&mut acc)));
                if !matches!(ctrl, Control::Next) {
                    term = Some(ctrl);
                }
            }
        } else if let Some(p) = path
            && let Ok(file) = std::fs::File::open(p)
        {
            let mut reader = std::io::BufReader::with_capacity(65_536, file);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if !acc.is_empty() && acc.len() + line.len() > chunk_bytes {
                            let chunk = std::mem::take(&mut acc);
                            let ctrl = self.feed_stream_consumer(Value::Text(chunk));
                            if !matches!(ctrl, Control::Next) {
                                term = Some(ctrl);
                                break;
                            }
                        }
                        acc.push_str(&line);
                    }
                }
            }
            if term.is_none() && !acc.is_empty() {
                let ctrl = self.feed_stream_consumer(Value::Text(std::mem::take(&mut acc)));
                if !matches!(ctrl, Control::Next) {
                    term = Some(ctrl);
                }
            }
        }
        let consumer = self.stream_consumer.take();
        self.stream_consumer = prev;
        match term {
            None | Some(Control::StopGenerator) => Ok(consumer.map_or_else(Vec::new, |c| c.out)),
            Some(other) => Err(other),
        }
    }

    fn exec_yield(&mut self, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let val = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if self.stream_consumer.is_some() {
            return self.feed_stream_consumer(val);
        }
        if let Some(buf) = &mut self.yield_buf {
            buf.push(val);
        }
        Control::Next
    }

    fn feed_stream_consumer(&mut self, mut val: Value) -> Control {
        let Some(mut consumer) = self.stream_consumer.take() else {
            return Control::Next;
        };
        let mut keep = true;
        for stage in &consumer.stages {
            match stage {
                StreamStage::Filter { pred, line } => {
                    match self.invoke_value(pred.clone(), vec![val.clone()], *line) {
                        Ok(Value::Bool(true)) => {}
                        Ok(_) => {
                            keep = false;
                            break;
                        }
                        Err(c) => {
                            self.stream_consumer = Some(consumer);
                            return c;
                        }
                    }
                }
                StreamStage::Map { func, line } => {
                    match self.invoke_value(func.clone(), vec![val], *line) {
                        Ok(mapped) => val = mapped,
                        Err(c) => {
                            self.stream_consumer = Some(consumer);
                            return c;
                        }
                    }
                }
            }
        }
        let mut done = false;
        if keep {
            if let Some((pat, body, line)) = consumer.for_loop.clone() {
                if let Err(c) = self.step(line) {
                    self.stream_consumer = Some(consumer);
                    return c;
                }
                self.scopes.push(BTreeMap::new());
                self.push_mem_scope();
                self.bind_pattern(&pat, val);
                let ctrl = self.exec_block(&body);
                self.pop_mem_scope(0);
                self.scopes.pop();
                match ctrl {
                    Control::Next | Control::Skip => {}
                    Control::Stop => done = true,
                    other => {
                        self.stream_consumer = Some(consumer);
                        return other;
                    }
                }
            } else {
                // Promote collected stream element bytes into the parent scope so `collect()` accounts for them.
                let elem_bytes = size_deep_value(&val);
                if self.scope_bytes.len() > 1 {
                    let last = self.scope_bytes.len() - 1;
                    let moved = elem_bytes.min(self.scope_bytes[last]);
                    self.scope_bytes[last] -= moved;
                    self.scope_bytes[last - 1] += moved;
                }
                consumer.out.push(val);
            }
            if let Some(lim) = consumer.limit
                && consumer.out.len() >= lim
            {
                done = true;
            }
        }
        self.stream_consumer = Some(consumer);
        if done {
            Control::StopGenerator
        } else {
            Control::Next
        }
    }

    fn run_fn_body(&mut self, fd: &FnDecl, args: &[Value]) -> Result<Value, Control> {
        let is_isolated = fd.decorators.iter().any(|d| d.name == "isolate");
        let is_gen = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let saved_consumer = if is_gen {
            None
        } else {
            self.stream_consumer.take()
        };
        self.scopes.push(BTreeMap::new());
        self.push_mem_scope();
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if param.is_rest {
                Value::List(args.get(idx..).map_or_else(Vec::new, ToOwned::to_owned))
            } else if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                match self.eval_expr(def) {
                    Ok(v) => v,
                    Err(c) => {
                        if !is_gen {
                            self.stream_consumer = saved_consumer;
                        }
                        self.scopes.pop();
                        self.pop_mem_scope(0);
                        return Err(c);
                    }
                }
            } else {
                Value::Null
            };
            self.bind_pattern(&param.pat, val);
        }
        self.in_fn_depth += 1;
        let start_mono = vm_mono_ns();
        let start_unix = vm_unix_ns();
        let custom_span = fn_custom_span_name(fd);
        let span_label = custom_span.as_deref().unwrap_or(fd.name.as_str());
        let span_id = if custom_span.is_some() || self.otel_enabled() {
            self.enter_vm_span(span_label)
        } else {
            String::new()
        };
        let ctrl = self.exec_block(&fd.body);
        let elapsed = vm_mono_ns().saturating_sub(start_mono);
        *self.fn_timings_ns.entry(fd.name.clone()).or_insert(0) += elapsed;
        if !span_id.is_empty() {
            self.exit_vm_span(span_label, &span_id, start_mono, start_unix);
        }
        self.in_fn_depth = self.in_fn_depth.saturating_sub(1);
        self.scopes.pop();
        if !is_gen {
            self.stream_consumer = saved_consumer;
        }
        match ctrl {
            Control::Next => {
                self.pop_mem_scope(0);
                Ok(Value::Void)
            }
            Control::Return(v) => {
                self.pop_mem_scope(size_deep_value(&v));
                Ok(v)
            }
            Control::Fault(f) if is_isolated => {
                self.pop_mem_scope(0);
                let mut fields = BTreeMap::new();
                fields.insert("code".to_owned(), Value::Text(f.code.to_owned()));
                Ok(Value::Err {
                    kind: "Fault".to_owned(),
                    message: f.message,
                    fields,
                })
            }
            other => {
                self.pop_mem_scope(0);
                Err(other)
            }
        }
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn gen_any_for_limits(
        &mut self,
        base: &TypeExpr,
        lo: Option<&prpl_syntax::ast::LimitBound>,
        hi: Option<&prpl_syntax::ast::LimitBound>,
    ) -> Value {
        if let TypeExpr::Named { path, .. } = base
            && path.last().map(String::as_str) == Some("text")
        {
            let min_len = match lo {
                Some(prpl_syntax::ast::LimitBound::Int(v)) => {
                    usize::try_from((*v).max(0)).unwrap_or(0)
                }
                _ => 0,
            };
            let max_len = match hi {
                Some(prpl_syntax::ast::LimitBound::Int(v)) => {
                    usize::try_from((*v).max(0)).unwrap_or(16)
                }
                _ => min_len.max(16),
            };
            let span = max_len.saturating_sub(min_len) + 1;
            let len = min_len + (usize::try_from(self.next_rand()).unwrap_or(0) % span.max(1));
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                let c = b'a' + u8::try_from(self.next_rand() % 26).unwrap_or(0);
                s.push(c as char);
            }
            return Value::Text(s);
        }
        let lo_i = match lo {
            Some(prpl_syntax::ast::LimitBound::Int(v)) => *v,
            _ => -100,
        };
        let hi_i = match hi {
            Some(prpl_syntax::ast::LimitBound::Int(v)) => *v,
            _ => 100,
        };
        if lo_i >= hi_i {
            return Value::Int(lo_i);
        }
        let span = u128::from(lo_i.abs_diff(hi_i)) + 1;
        let off = u64::try_from(u128::from(self.next_rand()) % span).unwrap_or(0);
        Value::Int(lo_i.wrapping_add(off.cast_signed()))
    }

    fn gen_any_for_type(&mut self, te: &TypeExpr) -> Value {
        match te {
            TypeExpr::Limits { base, lo, hi, .. } => {
                self.gen_any_for_limits(base, lo.as_ref(), hi.as_ref())
            }
            TypeExpr::Named { path, .. } => {
                let name = path.last().map_or("", String::as_str);
                match name {
                    "int" | "i64" | "i32" | "u64" | "u32" | "usize" => {
                        let r = self.next_rand() % 201;
                        Value::Int(r.cast_signed() - 100)
                    }
                    "float" | "f64" | "f32" => {
                        let r =
                            f64::from(u32::try_from(self.next_rand() % 1000).unwrap_or(0)) / 10.0;
                        Value::Float(r)
                    }
                    "bool" => Value::Bool(self.next_rand().is_multiple_of(2)),
                    "text" => {
                        let len = usize::try_from(self.next_rand() % 8).unwrap_or(0) + 1;
                        let mut s = String::with_capacity(len);
                        for _ in 0..len {
                            s.push(
                                (b'a' + u8::try_from(self.next_rand() % 26).unwrap_or(0)) as char,
                            );
                        }
                        Value::Text(s)
                    }
                    other => {
                        if let Some(td) = self.records.get(other).cloned() {
                            self.gen_any_for_type(&td.ty)
                        } else {
                            Value::Int(0)
                        }
                    }
                }
            }
            TypeExpr::Record(fields) => {
                let mut map = IndexMap::new();
                for f in fields {
                    let v = self.gen_any_for_type(&f.ty);
                    map.insert(f.name.clone(), v);
                }
                Value::Record(map)
            }
            TypeExpr::Optional(inner) => {
                if self.next_rand().is_multiple_of(4) {
                    Value::Null
                } else {
                    self.gen_any_for_type(inner)
                }
            }
            TypeExpr::List(inner) => {
                let n = usize::try_from(self.next_rand() % 4).unwrap_or(0);
                let mut xs = Vec::with_capacity(n);
                for _ in 0..n {
                    xs.push(self.gen_any_for_type(inner));
                }
                Value::List(xs)
            }
            _ => Value::Int(0),
        }
    }

    fn eval_factory_record(
        &mut self,
        te: &TypeExpr,
        fields: &[RecordFieldInit],
    ) -> Result<Value, Control> {
        let mut map = match self.gen_any_for_type(te) {
            Value::Record(m) => m,
            _ => IndexMap::new(),
        };
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) if is_any_call(e) => {}
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(src) = self.eval_expr(e)? {
                        for (k, v) in src {
                            map.insert(k, v);
                        }
                    }
                }
                RecordFieldInit::Field { name, value } => {
                    let v = self.eval_expr(value)?;
                    map.insert(name.clone(), v);
                }
            }
        }
        Ok(Value::Record(map))
    }

    pub(crate) fn invoke_value(
        &mut self,
        val: Value,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, Control> {
        let Value::Closure { params, body, env } = val else {
            return Ok(Value::Null);
        };
        self.step(line)?;
        self.scopes.push(env);
        for (pat, arg) in params.iter().zip(args) {
            self.bind_pattern(pat, arg);
        }
        let res = match body {
            LambdaBody::Expr(e) => self.eval_expr(&e),
            LambdaBody::Block(b) => match self.exec_block(&b) {
                Control::Next => Ok(Value::Void),
                Control::Return(v) => Ok(v),
                other => Err(other),
            },
        };
        self.scopes.pop();
        res
    }

    fn bind_pattern(&mut self, pat: &Pattern, val: Value) {
        match pat {
            Pattern::Ident(n) if n != "_" => {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(n.clone(), val);
                }
            }
            Pattern::List(items) => {
                let elems = match val {
                    Value::List(xs) => xs,
                    _ => Vec::new(),
                };
                if let Some(rest_pos) = items
                    .iter()
                    .position(|it| matches!(it, ListPatItem::Rest(_)))
                {
                    let suffix_len = items.len() - rest_pos - 1;
                    let rest_end = elems.len().saturating_sub(suffix_len).max(rest_pos);
                    for (i, item) in items[..rest_pos].iter().enumerate() {
                        self.bind_list_item(item, elems.get(i).cloned().unwrap_or(Value::Null));
                    }
                    if let ListPatItem::Rest(name) = &items[rest_pos]
                        && name != "_"
                    {
                        let slice = elems
                            .get(rest_pos..rest_end.min(elems.len()))
                            .map_or_else(Vec::new, ToOwned::to_owned);
                        if let Some(scope) = self.scopes.last_mut() {
                            scope.insert(name.clone(), Value::List(slice));
                        }
                    }
                    for (j, item) in items[rest_pos + 1..].iter().enumerate() {
                        let idx = rest_end + j;
                        self.bind_list_item(item, elems.get(idx).cloned().unwrap_or(Value::Null));
                    }
                } else {
                    for (i, item) in items.iter().enumerate() {
                        self.bind_list_item(item, elems.get(i).cloned().unwrap_or(Value::Null));
                    }
                }
            }
            Pattern::Record(fields) => {
                let mut map = match val {
                    Value::Record(m) => m,
                    _ => IndexMap::new(),
                };
                for f in fields {
                    match f {
                        RecPatField::Field { name, pat, default } => {
                            let mut v = map.shift_remove(name).unwrap_or(Value::Null);
                            if v == Value::Null
                                && let Some(def) = default
                                && let Ok(dv) = self.eval_expr(def)
                            {
                                v = dv;
                            }
                            self.bind_pattern(pat, v);
                        }
                        RecPatField::Rest(name) => {
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(name.clone(), Value::Record(std::mem::take(&mut map)));
                            }
                        }
                    }
                }
            }
            Pattern::Ident(_) => {}
        }
    }

    fn bind_list_item(&mut self, item: &ListPatItem, mut v: Value) {
        if let ListPatItem::Item { pat, default } = item {
            if v == Value::Null
                && let Some(def) = default
                && let Ok(dv) = self.eval_expr(def)
            {
                v = dv;
            }
            self.bind_pattern(pat, v);
        }
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    fn assign_var(&mut self, name: &str, val: Value) {
        let promoted_bytes = size_deep_value(&val);
        let depth = self.scopes.len();
        for (rev_idx, scope) in self.scopes.iter_mut().rev().enumerate() {
            if scope.contains_key(name) {
                scope.insert(name.to_owned(), val);
                // S-MEM-5: assigning into an older scope promotes the value's bytes out of the current scope
                if rev_idx > 0 && self.scope_bytes.len() > 1 {
                    let last = self.scope_bytes.len() - 1;
                    let moved = promoted_bytes.min(self.scope_bytes[last]);
                    self.scope_bytes[last] -= moved;
                    let target_mem = last.saturating_sub(rev_idx.min(depth - 1));
                    if let Some(slot) = self.scope_bytes.get_mut(target_mem) {
                        *slot += moved;
                    }
                }
                return;
            }
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), val);
        }
    }
}

fn match_is_target(val: &Value, target: &IsTarget, bindings: &mut Vec<(Pattern, Value)>) -> bool {
    match target {
        IsTarget::Null => matches!(val, Value::Null),
        IsTarget::Named {
            path,
            bindings: pats,
        } => {
            if path.len() == 2 {
                if let Value::Enum {
                    enum_name,
                    variant,
                    fields,
                } = val
                    && *enum_name == path[0]
                    && *variant == path[1]
                {
                    for (p, f) in pats.iter().zip(fields.iter()) {
                        bindings.push((p.clone(), f.clone()));
                    }
                    return true;
                }
                if let Value::Err { kind, fields, .. } = val
                    && *kind == path[0]
                    && path[1] == "Full"
                {
                    let ordered = [
                        fields.get("needed").cloned().unwrap_or(Value::Int(0)),
                        fields.get("limit").cloned().unwrap_or(Value::Int(0)),
                    ];
                    for (p, f) in pats.iter().zip(ordered) {
                        bindings.push((p.clone(), f));
                    }
                    return true;
                }
                return false;
            }
            match path.first().map(String::as_str) {
                Some("int") => matches!(val, Value::Int(_)),
                Some("float") => matches!(val, Value::Float(_)),
                Some("text") => matches!(val, Value::Text(_)),
                Some("bool") => matches!(val, Value::Bool(_)),
                Some(kind) => matches!(
                    val,
                    Value::Err { kind: k, .. } | Value::Enum { enum_name: k, .. } if k == kind
                ),
                None => false,
            }
        }
    }
}

fn make_float_value(value: f64, unit: Option<&str>) -> Value {
    if let Some(u) = unit {
        let dims = parse_unit_dims(u);
        Value::Quantity(value, dims)
    } else {
        Value::Float(value)
    }
}

fn parse_unit_dims(unit: &str) -> BTreeMap<String, i32> {
    let mut dims = BTreeMap::new();
    let (num, den) = match unit.split_once('/') {
        Some((n, d)) => (n, Some(d)),
        None => (unit, None),
    };
    add_unit_factors(&mut dims, num, 1);
    if let Some(d) = den {
        add_unit_factors(&mut dims, d, -1);
    }
    dims.retain(|_, v| *v != 0);
    dims
}

fn add_unit_factors(dims: &mut BTreeMap<String, i32>, part: &str, sign: i32) {
    for tok in part.split('*').map(str::trim) {
        if tok.is_empty() || tok == "1" {
            continue;
        }
        let (base, pow) = match tok.split_once('^') {
            Some((b, p)) => (b.trim(), p.trim().parse::<i32>().unwrap_or(1)),
            None => (tok, 1),
        };
        *dims.entry(base.to_owned()).or_insert(0) += sign * pow;
    }
}

fn combine_dims(
    a: &BTreeMap<String, i32>,
    b: &BTreeMap<String, i32>,
    sign: i32,
) -> BTreeMap<String, i32> {
    let mut out = a.clone();
    for (k, v) in b {
        *out.entry(k.clone()).or_insert(0) += sign * v;
    }
    out.retain(|_, v| *v != 0);
    out
}

fn apply_binary(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    if let Some(q) = apply_quantity_binary(op, lv, rv) {
        return Ok(q);
    }
    if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
        && (is_float_array(lv) || is_float_array(rv))
        && (is_float_or_array(lv) && is_float_or_array(rv))
    {
        return apply_float_broadcast(op, lv, rv, line);
    }
    match (op, lv, rv) {
        (BinOp::Eq, _, _) => Ok(Value::Bool(lv == rv)),
        (BinOp::Ne, _, _) => Ok(Value::Bool(lv != rv)),
        (BinOp::Add, Value::Int(a), Value::Int(b)) => a
            .checked_add(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Sub, Value::Int(a), Value::Int(b)) => a
            .checked_sub(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Mul, Value::Int(a), Value::Int(b)) => a
            .checked_mul(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Rem, Value::Int(a), Value::Int(b)) => {
            if *b == 0 {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "division by zero",
                )));
            }
            a.checked_rem(*b)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Pow, Value::Int(a), Value::Int(b)) => {
            let exp = u32::try_from(*b)
                .map_err(|_| Control::Fault(VmFault::new("F002", line, "negative exponent")))?;
            a.checked_pow(exp)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Lt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        (BinOp::Sub, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
        (BinOp::Mul, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
        (BinOp::Div, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a / b)),
        (BinOp::Pow, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powf(*b as f64))),
        (BinOp::Lt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
        (BinOp::Add, Value::List(a), Value::List(b)) => {
            let mut out = a.clone();
            out.extend(b.clone());
            Ok(Value::List(out))
        }
        _ => Ok(Value::Null),
    }
}

fn is_float_array(v: &Value) -> bool {
    match v {
        Value::List(xs) => xs
            .first()
            .is_some_and(|e| matches!(e, Value::Float(_)) || is_float_array(e)),
        _ => false,
    }
}

fn is_float_or_array(v: &Value) -> bool {
    matches!(v, Value::Float(_)) || is_float_array(v)
}

fn array_ndim(v: &Value) -> usize {
    match v {
        Value::List(xs) => 1 + xs.first().map_or(0, array_ndim),
        _ => 0,
    }
}

fn apply_float_broadcast(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    match (lv, rv) {
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(match op {
            BinOp::Add => a + b,
            BinOp::Sub => a - b,
            BinOp::Mul => a * b,
            BinOp::Div => a / b,
            _ => unreachable!(),
        })),
        (Value::List(xs), Value::Float(_)) => {
            let mut out = Vec::with_capacity(xs.len());
            for x in xs {
                out.push(apply_float_broadcast(op, x, rv, line)?);
            }
            Ok(Value::List(out))
        }
        (Value::Float(_), Value::List(ys)) => {
            let mut out = Vec::with_capacity(ys.len());
            for y in ys {
                out.push(apply_float_broadcast(op, lv, y, line)?);
            }
            Ok(Value::List(out))
        }
        (Value::List(xs), Value::List(ys)) => {
            let dl = array_ndim(lv);
            let dr = array_ndim(rv);
            if dl > dr {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(apply_float_broadcast(op, x, rv, line)?);
                }
                return Ok(Value::List(out));
            }
            if dr > dl {
                let mut out = Vec::with_capacity(ys.len());
                for y in ys {
                    out.push(apply_float_broadcast(op, lv, y, line)?);
                }
                return Ok(Value::List(out));
            }
            let n = if xs.len() == ys.len() {
                xs.len()
            } else if xs.len() == 1 {
                ys.len()
            } else if ys.len() == 1 {
                xs.len()
            } else {
                return Err(Control::Fault(VmFault::new(
                    "F009",
                    line,
                    format!("array shape mismatch: {} vs {}", xs.len(), ys.len()),
                )));
            };
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let a = if xs.len() == 1 { &xs[0] } else { &xs[i] };
                let b = if ys.len() == 1 { &ys[0] } else { &ys[i] };
                out.push(apply_float_broadcast(op, a, b, line)?);
            }
            Ok(Value::List(out))
        }
        _ => Ok(Value::Null),
    }
}

fn apply_quantity_binary(op: BinOp, lv: &Value, rv: &Value) -> Option<Value> {
    match (op, lv, rv) {
        (BinOp::Add, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a + b, da.clone()))
        }
        (BinOp::Sub, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a - b, da.clone()))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a * b, combine_dims(da, db, 1)))
        }
        (BinOp::Div, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a / b, combine_dims(da, db, -1)))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Float(b))
        | (BinOp::Mul, Value::Float(b), Value::Quantity(a, da)) => {
            Some(Value::Quantity(a * b, da.clone()))
        }
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Quantity(a, da), Value::Int(exp)) => {
            let scale = i32::try_from(*exp).unwrap_or(1);
            let mut dims = BTreeMap::new();
            for (k, v) in da {
                let nv = v * scale;
                if nv != 0 {
                    dims.insert(k.clone(), nv);
                }
            }
            Some(Value::Quantity(a.powf(*exp as f64), dims))
        }
        _ => None,
    }
}

pub(crate) fn validation_err(field: &str, msg: &str) -> Value {
    let mut fields = BTreeMap::new();
    fields.insert("field".to_owned(), Value::Text(field.to_owned()));
    fields.insert("path".to_owned(), Value::Text(field.to_owned()));
    Value::Err {
        kind: "ValidationError".to_owned(),
        message: msg.to_owned(),
        fields,
    }
}

pub(crate) fn json_to_value(v: serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Text(s),
        serde_json::Value::Array(arr) => Value::List(arr.into_iter().map(json_to_value).collect()),
        serde_json::Value::Object(obj) => Value::Record(
            obj.into_iter()
                .map(|(k, val)| (k, json_to_value(val)))
                .collect::<IndexMap<_, _>>(),
        ),
    }
}

const fn align_up(offset: i64, align: i64) -> i64 {
    if align <= 1 {
        offset
    } else {
        let rem = offset % align;
        if rem == 0 {
            offset
        } else {
            offset + (align - rem)
        }
    }
}

fn type_prim_size_align(name: &str) -> (i64, i64) {
    match name {
        "u8" | "i8" | "bool" => (1, 1),
        "u16" | "i16" => (2, 2),
        "u32" | "i32" | "f32" => (4, 4),
        _ => (8, 8),
    }
}

pub(crate) fn as_i64(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

#[allow(clippy::cast_sign_loss)]
pub(crate) fn as_u64(v: Option<&Value>) -> u64 {
    as_i64(v) as u64
}

pub(crate) fn as_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Float(f)) => *f,
        #[allow(clippy::cast_precision_loss)]
        Some(Value::Int(i)) => *i as f64,
        _ => 0.0,
    }
}

pub(crate) fn extract_floats(v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::List(xs)) => xs
            .iter()
            .filter_map(|x| match x {
                Value::Float(f) => Some(*f),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn is_any_call(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, .. }
            if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
    )
}

fn fn_custom_span_name(fd: &FnDecl) -> Option<String> {
    fd.decorators.iter().find_map(|d| {
        if d.name != "span" {
            return None;
        }
        let sname = d
            .args
            .first()
            .and_then(|e| {
                if let Expr::Str { parts, .. } = e {
                    let s: String = parts
                        .iter()
                        .filter_map(|p| match p {
                            StrPart::Literal(t) => Some(t.as_str()),
                            StrPart::Interp(_) => None,
                        })
                        .collect();
                    Some(s)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| fd.name.clone());
        Some(sname)
    })
}

fn vm_mono_ns() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        u64::try_from(START.get_or_init(Instant::now).elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn vm_unix_ns() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| u64::try_from(d.as_nanos()).ok())
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn vm_make_trace_id(cfg: &VmConfig) -> String {
    let tp = cfg
        .env_vars
        .get("TRACEPARENT")
        .cloned()
        .or_else(|| std::env::var("TRACEPARENT").ok());
    if let Some(hdr) = tp {
        let parts: Vec<&str> = hdr.split('-').collect();
        if parts.len() == 4 && parts[1].len() == 32 {
            return parts[1].to_ascii_lowercase();
        }
    }
    let hi = vm_unix_ns() ^ 0x9e37_79b9_7f4a_7c15;
    let lo = cfg.seed.wrapping_mul(0x517c_c1b7_2722_0a95) ^ vm_mono_ns();
    format!("{hi:016x}{lo:016x}")
}
