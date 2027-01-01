//! Core Tier-0 PRPL AST evaluator (`Task 5.4`):
//! lexical scopes, `defer` LIFO unwind, `or`, `is`, `for`/`cap`, generators,
//! `as` validation, `Ring<T>`, `Board<T>`, `mem.limit`, `std/probe`, and `F001`–`F009`.

mod accounting;
mod arrays;
pub(crate) use arrays::matches_array_shape;
mod bits;
pub mod words;
mod words_u512;
pub use accounting::{MemoryPlan, SlotCounts};
mod call;
mod collection_update;
mod environment;
mod expr;
mod generate;
pub use generate::PropertyInputs;
mod iteration;
mod ops;
mod otel;
mod pattern;
#[cfg(test)]
mod record_keys;
mod regions;
mod stack;
mod stmt;
mod stream;
mod transactions;

use crate::value::Bindings;
pub(crate) use ops::{
    as_f64, as_i64, as_u64, decoded_value, extract_floats, json_to_value, validation_err,
};

use crate::pkg_loader::LoadedModule;
use crate::value::{Value, VmFault};
use prpl_stdlib::{MemBoundary, ProbeCounter, RingBuf};
use prpl_syntax::ast::{Block, FnDecl, Item, Pattern, Program, Stmt, TypeDecl};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Host entry for testing.run. The CLI loads, checks and links the child
/// with the same package rules as a regular invocation.
pub type TestProgram = fn(&std::path::Path, VmConfig) -> Result<VmOutcome, String>;

/// Execution configuration for the Tier-0 reference VM.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct VmConfig {
    /// Sample collection capacity on exit when producing a storage profile.
    pub profile_storage: bool,
    /// Base directory used to resolve relative `read("...")` paths.
    pub base_dir: PathBuf,
    /// Optional explicit registry root (overrides `PRPL_REGISTRY` env var).
    pub registry_dir: Option<PathBuf>,
    /// Maximum VM evaluation steps before faulting with `F006`.
    /// Unbounded listeners exclude completed requests. Probe totals remain cumulative.
    pub max_steps: u64,
    /// Monotonic deadline and configured milliseconds for a CLI test trial.
    pub test_deadline: Option<(std::time::Instant, u64)>,
    /// A package-aware host for end-to-end trials.
    pub test_program: Option<TestProgram>,
    /// Optional global memory budget in bytes (`F008` outside `mem.limit`).
    pub global_mem_budget: Option<u64>,
    /// Per-package storage choices for a linked program.
    pub memory: Option<MemoryPlan>,
    /// Explicit input lines for a sandboxed invocation.
    pub stdin_lines: Option<Vec<String>>,
    /// Optional host monotonic clock for virtual runtimes.
    pub clock_ns: Option<fn() -> i64>,
    /// Host epoch nanoseconds, independent of the monotonic timer.
    pub wall_ns: Option<fn() -> i64>,
    /// Optional endpoint and package network grant. Defaults to host-only time.
    pub ntp: Option<(prpl_config::ntp::Endpoint, bool)>,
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
    /// Generated inputs, selected by position after property test expansion.
    pub test_inputs: Vec<Value>,
    /// Record explicit statement ordinals instead of inferring hits from lines.
    pub statement_coverage: bool,
    /// Discard trials that violate a proof assumption.
    pub proof_trial: bool,
    /// Optional active mutant index passed into child `testing.run` runs.
    pub active_mutant: Option<usize>,
    /// Optional mutated child source override `(file_basename, mutated_source)` for E2E mutation testing.
    pub mutated_files: BTreeMap<String, String>,
    /// Optional in-memory virtual filesystem (`filename -> content`) for browser WASM execution.
    pub virtual_files: BTreeMap<String, String>,
    /// Keep a virtual session isolated even when it starts with no files.
    pub virtual_only: bool,
    /// Confine `read`/`write`/`write_csv` to `base_dir` and block host `env()` access (`Task 14.10`).
    pub sandbox_fs: bool,
}

impl VmConfig {
    pub(crate) fn uses_virtual_files(&self) -> bool {
        self.virtual_only || !self.virtual_files.is_empty()
    }
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            profile_storage: false,
            base_dir: PathBuf::from("."),
            registry_dir: None,
            max_steps: 1_000_000,
            test_deadline: None,
            test_program: None,
            global_mem_budget: None,
            memory: None,
            stdin_lines: None,
            clock_ns: None,
            wall_ns: None,
            ntp: None,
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
            test_inputs: Vec::new(),
            statement_coverage: false,
            proof_trial: false,
            active_mutant: None,
            mutated_files: BTreeMap::new(),
            virtual_files: BTreeMap::new(),
            virtual_only: cfg!(target_arch = "wasm32"),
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
    /// A bounded proof trial did not satisfy its assumptions.
    pub excluded: bool,
    /// Peak live bytes observed during execution (tree backend).
    pub peak_bytes: u64,
    /// Storage strategy selected for the entry package.
    pub memory_backend: String,
    /// Actual storage policy for each owner that allocated a value.
    pub package_backends: BTreeMap<String, String>,
    /// Observed occupied 16-byte VM units.
    pub slots: SlotCounts,
    /// Usable data capacity retained by top-level collections after execution.
    pub collection_capacity_bytes: Option<usize>,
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
    Return(Value, usize),
    MemFull(Value),
    Skip,
    Stop,
    // Identify the consumer that requested the stop, including across nested yields.
    StopGenerator(usize),
    Exit(Option<String>),
    Fault(VmFault),
    TailCall {
        name: String,
        args: Vec<Value>,
        line: usize,
    },
}

pub(crate) enum StreamStage {
    Take { remaining: usize },
    Filter { pred: Value, line: usize },
    Map { func: Value, line: usize },
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) enum StreamHttpSink {
    Chunked(std::net::TcpStream),
    Sse(std::net::TcpStream),
}

pub(crate) struct StreamConsumer {
    parent: Option<Box<StreamConsumer>>,
    yield_guard: Option<prpl_syntax::range_guard::Guard>,
    yield_check_ty: Option<prpl_syntax::ast::TypeExpr>,
    // A return in the consuming loop belongs to its caller, outside the generator.
    returned: Option<Control>,
    level: usize,
    caller_base: usize,
    caller_depth: usize,
    suspended: Vec<Bindings<Value>>,
    pub(crate) stages: Vec<StreamStage>,
    pub(crate) out: Vec<Value>,
    pub(crate) for_loop: Option<(Pattern, Block, usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) http_sink: Option<StreamHttpSink>,
}

pub(crate) struct Vm<'a> {
    pub(crate) cfg: &'a VmConfig,
    pub(crate) functions: BTreeMap<String, Vec<std::sync::Arc<FnDecl>>>,
    pub(crate) records: BTreeMap<String, TypeDecl>,
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    pub(crate) modules: BTreeMap<String, LoadedModule>,
    pub(crate) standard_receivers: BTreeMap<String, std::collections::BTreeSet<prpl_syntax::Span>>,
    pub(crate) scopes: Vec<Bindings<Value>>,
    pub(crate) check_types: Vec<BTreeMap<String, crate::validate::checks::CheckBinding>>,
    // The first local scope of this call. Callers' parameters are not lexical bindings.
    pub(crate) call_base: usize,
    call_depth: usize,
    pub(crate) globals_index: usize,
    pub(crate) yield_buf: Option<Vec<Value>>,
    yield_line: usize,
    pub(crate) stream_consumer: Option<Box<StreamConsumer>>,
    pub(crate) rings: Vec<RingBuf<Value>>,
    pub(crate) boards: Vec<crate::board::Board>,
    savepoints: Vec<transactions::Savepoint>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) directory_lock: Option<std::fs::File>,
    pub(crate) files: BTreeMap<usize, Box<dyn std::io::BufRead + Send + Sync>>,
    pub(crate) stdin_cursor: usize,
    pub(crate) next_handle: usize,
    pub(crate) stdout: String,
    output: Option<&'a mut dyn std::io::Write>,
    pub(crate) stderr: String,
    pub(crate) round_sleep_ms: u64,
    pub(crate) probe: ProbeCounter,
    completed_request_steps: u64,
    #[cfg(not(target_arch = "wasm32"))]
    started_at: std::time::Instant,
    pub(crate) excluded: bool,
    pub(crate) boundaries: Vec<MemBoundary>,
    regions: regions::Regions,
    owner: Cow<'a, str>,
    slots: SlotCounts,
    pub(crate) live_bytes: u64,
    pub(crate) peak_bytes: u64,
    pub(crate) fn_stats: BTreeMap<String, (usize, u64)>,
    pub(crate) fn_timings_ns: BTreeMap<String, u64>,
    pub(crate) pkg_bytes: BTreeMap<String, u64>,
    package_backends: BTreeMap<String, String>,
    pub(crate) pkg_mem_hints: BTreeMap<String, String>,
    pub(crate) span_count: usize,
    pub(crate) otel_trace_id: String,
    otel_root_parent: String,
    pub(crate) otel_span_seq: u64,
    pub(crate) otel_stack: Vec<String>,
    pub(crate) otel_spans: Vec<VmOtelSpan>,
    pub(crate) rng_state: u64,
    pub(crate) http_routers: Vec<prpl_stdlib::router::Router>,
    pub(crate) http_mocks: BTreeMap<String, HttpMockEntry>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) http_pool: crate::builtins_rt::http_pool::Pool,
    pub(crate) snap_count: usize,
    pub(crate) snapshot_writes: BTreeMap<String, String>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) temp_dirs: Vec<tempfile::TempDir>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) temp_dirs: Vec<PathBuf>,
    pub(crate) current_file: String,
    pub(crate) in_fn_depth: usize,
    pub(crate) covered_lines: BTreeSet<(String, usize)>,
    pub(crate) virtual_fs: BTreeMap<String, String>,
    pub(crate) written_files: BTreeMap<String, String>,
    pub(crate) log_level: u8,
    pub(crate) tail_call_eligible: bool,
    pub(crate) env_overrides: BTreeMap<String, Option<String>>,
    pub(crate) net_state: crate::builtins_rt::net_calls::NetState,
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
    stack::execute(Cow::Borrowed(program), cfg, None)
}

/// Run the already linked package. Do not reopen sibling files after checking them.
pub fn run_bundle(program: Program, cfg: &VmConfig) -> VmOutcome {
    run_bundle_with_globals(program, cfg).0
}

/// Evaluate a checked, linked package while retaining its top-level bindings.
pub fn run_bundle_with_globals(
    program: Program,
    cfg: &VmConfig,
) -> (VmOutcome, BTreeMap<String, Value>) {
    stack::execute(Cow::Owned(program), cfg, None)
}

/// Write each output line to the caller's sink. The returned stdout stays empty.
/// The caller owns buffering and flushing. A rejected write stops execution.
/// The interpreter borrows the sink for the lifetime of its scoped worker.
pub fn run_bundle_to(
    program: Program,
    cfg: &VmConfig,
    output: &mut (dyn std::io::Write + Send),
) -> VmOutcome {
    stack::execute(Cow::Owned(program), cfg, Some(output)).0
}

#[allow(clippy::too_many_lines)]
fn execute_program<'a>(
    program: Cow<'_, Program>,
    cfg: &'a VmConfig,
    output: Option<&'a mut dyn std::io::Write>,
) -> (VmOutcome, BTreeMap<String, Value>) {
    let was_borrowed = matches!(&program, Cow::Borrowed(_));
    let program = match prpl_check::soundness::words::resolve(&program, "") {
        Cow::Borrowed(_) => program,
        Cow::Owned(p) => Cow::Owned(p),
    };
    let lowered = prpl_expand::decorators::lower_http_routes(&program);
    let program: Cow<'_, Program> = match lowered {
        Cow::Borrowed(_) => program,
        Cow::Owned(p) => Cow::Owned(p),
    };
    let mut vm = Vm::new(cfg);
    vm.output = output;
    let root_span_id = vm.enter_vm_span("program");
    let prog_start_mono = vm_mono_ns();
    let prog_start_unix = vm_unix_ns();
    vm.standard_receivers = prpl_syntax::aliases::standard_receivers(&program)
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let program = vm.prepare_entry(program, was_borrowed);

    let statements = program.items.iter().filter_map(Vm::entry_statement);
    let ctrl = vm.exec_statements(statements);
    let returned = matches!(ctrl, Control::Return(..));
    if matches!(ctrl, Control::Exit(_) | Control::Fault(_)) {
        vm.exit_vm_span("program", &root_span_id, prog_start_mono, prog_start_unix);
        vm.flush_otel_outputs();
        if let Some(outcome) = vm.finish_if_terminated(ctrl) {
            return (outcome, BTreeMap::new());
        }
    }

    drop(program);
    let mut exit_code: i32 = 0;
    // Resolving package siblings may register an application entry point during a test.
    if !returned
        && cfg.test_name.is_none()
        && let Some(mains) = vm.functions.get("main").cloned()
        && let Some(main_fn) = mains.first()
    {
        let main_args = entry_arguments(cfg, main_fn.params.is_empty());
        match vm.invoke_fn(main_fn, &main_args, main_fn.line) {
            Err(Control::Exit(msg)) => {
                vm.exit_vm_span("program", &root_span_id, prog_start_mono, prog_start_unix);
                vm.flush_otel_outputs();
                return (vm.exit_outcome(msg), BTreeMap::new());
            }
            Err(Control::Fault(f)) => {
                vm.exit_vm_span("program", &root_span_id, prog_start_mono, prog_start_unix);
                vm.flush_otel_outputs();
                return (vm.fault_outcome(f), BTreeMap::new());
            }
            Ok(Value::Int(code)) => {
                exit_code = i32::try_from(code).unwrap_or(1);
            }
            Ok(_) | Err(_) => {}
        }
    }

    vm.span_count += 1;
    vm.exit_vm_span("program", &root_span_id, prog_start_mono, prog_start_unix);
    vm.flush_otel_outputs();
    let collection_capacity_bytes = cfg
        .profile_storage
        .then(|| vm.scopes.first().map_or(0, accounting::collection_capacity));
    let globals = vm
        .scopes
        .into_iter()
        .next()
        .unwrap_or_default()
        .into_values();
    let outcome = VmOutcome {
        stdout: vm.stdout,
        stderr: vm.stderr,
        exit_code,
        exit_message: None,
        fault: None,
        probe: vm.probe,
        excluded: vm.excluded,
        peak_bytes: vm.peak_bytes,
        slots: vm.slots,
        collection_capacity_bytes,
        memory_backend: cfg.backend(cfg.root()).to_owned(),
        package_backends: vm.package_backends,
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

fn entry_arguments(cfg: &VmConfig, no_parameters: bool) -> Vec<Value> {
    if no_parameters {
        return Vec::new();
    }
    vec![Value::List(
        cfg.cli_args.iter().cloned().map(Value::Text).collect(),
    )]
}

impl<'a> Vm<'a> {
    pub(crate) fn write_raw(&mut self, text: &str) {
        if let Some(output) = self.output.as_mut() {
            let _ = output.write_all(text.as_bytes());
        } else {
            self.stdout.push_str(text);
        }
    }

    pub(crate) fn write_line(&mut self, text: &str, line: usize) -> Result<(), Control> {
        if let Some(output) = self.output.as_mut() {
            writeln!(output, "{text}").map_err(|error| {
                Control::Fault(VmFault::new(
                    prpl_diag::code::F001,
                    line,
                    prpl_diag::runtime::output_error(&error),
                ))
            })?;
        } else {
            self.stdout.push_str(text);
            self.stdout.push('\n');
        }
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn new(cfg: &'a VmConfig) -> Self {
        let (otel_trace_id, otel_root_parent) = cfg.trace_context();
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
            standard_receivers: BTreeMap::new(),
            scopes: vec![Bindings::default()],
            check_types: vec![BTreeMap::new()],
            call_base: 0,
            call_depth: 0,
            globals_index: 0,
            yield_buf: None,
            yield_line: 0,
            stream_consumer: None,
            rings: Vec::new(),
            boards: Vec::new(),
            savepoints: Vec::new(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            directory_lock: None,
            files: BTreeMap::new(),
            stdin_cursor: 0,
            next_handle: 0,
            stdout: String::new(),
            output: None,
            stderr: String::new(),
            round_sleep_ms: 0,
            probe: ProbeCounter::default(),
            completed_request_steps: 0,
            #[cfg(not(target_arch = "wasm32"))]
            started_at: std::time::Instant::now(),
            excluded: false,
            boundaries: Vec::new(),
            regions: regions::Regions::new(cfg.backend(cfg.root())),
            owner: Cow::Borrowed(cfg.root()),
            slots: SlotCounts::default(),
            live_bytes: 0,
            peak_bytes: 0,
            fn_stats: BTreeMap::new(),
            fn_timings_ns: BTreeMap::new(),
            pkg_bytes: BTreeMap::new(),
            package_backends: BTreeMap::new(),
            pkg_mem_hints: BTreeMap::new(),
            span_count: 0,
            otel_trace_id,
            otel_root_parent,
            otel_span_seq: 1,
            otel_stack: Vec::new(),
            otel_spans: Vec::new(),
            // Xorshift cannot escape zero when the seed equals the mixing constant.
            rng_state: (cfg.seed.max(1) ^ 0x9E37_79B9_7F4A_7C15).max(1),
            http_routers: Vec::new(),
            http_mocks: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            http_pool: crate::builtins_rt::http_pool::Pool::new(cfg),
            snap_count: 0,
            snapshot_writes: BTreeMap::new(),
            temp_dirs: Vec::new(),
            current_file,
            in_fn_depth: 0,
            covered_lines: BTreeSet::new(),
            virtual_fs: cfg.virtual_files.clone(),
            written_files: BTreeMap::new(),
            log_level: {
                match cfg.environment(prpl_constants::env::LOG_LEVEL) {
                    Some(raw) if !raw.trim().is_empty() => {
                        if let Some(level) = parse_strict_log_level(&raw) {
                            level
                        } else {
                            let msg = prpl_diag::runtime::invalid_log_level_env(&raw);
                            if !cfg.test_mode {
                                eprintln!("{msg}");
                            }
                            30
                        }
                    }
                    _ => 30,
                }
            },
            tail_call_eligible: false,
            env_overrides: BTreeMap::new(),
            net_state: crate::builtins_rt::net_calls::NetState::default(),
        }
    }

    fn exit_outcome(&self, msg: Option<String>) -> VmOutcome {
        VmOutcome {
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            exit_code: i32::from(msg.is_some()),
            exit_message: msg,
            fault: None,
            probe: self.probe.clone(),
            excluded: self.excluded,
            peak_bytes: self.peak_bytes,
            slots: self.slots,
            collection_capacity_bytes: None,
            memory_backend: self.cfg.backend(self.cfg.root()).to_owned(),
            fn_stats: self.fn_stats.clone(),
            fn_timings_ns: self.fn_timings_ns.clone(),
            pkg_bytes: self.pkg_bytes.clone(),
            package_backends: self.package_backends.clone(),
            pkg_mem_hints: self.pkg_mem_hints.clone(),
            span_count: self.span_count,
            otel_spans: self.otel_spans.clone(),
            covered_lines: self.covered_lines.clone(),
            snapshot_writes: self.snapshot_writes.clone(),
            written_files: self.written_files.clone(),
        }
    }

    fn fault_outcome(&self, f: VmFault) -> VmOutcome {
        VmOutcome {
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            exit_code: 2,
            exit_message: None,
            fault: Some(f),
            probe: self.probe.clone(),
            excluded: self.excluded,
            peak_bytes: self.peak_bytes,
            slots: self.slots,
            collection_capacity_bytes: None,
            memory_backend: self.cfg.backend(self.cfg.root()).to_owned(),
            fn_stats: self.fn_stats.clone(),
            fn_timings_ns: self.fn_timings_ns.clone(),
            pkg_bytes: self.pkg_bytes.clone(),
            package_backends: self.package_backends.clone(),
            pkg_mem_hints: self.pkg_mem_hints.clone(),
            span_count: self.span_count,
            otel_spans: self.otel_spans.clone(),
            covered_lines: self.covered_lines.clone(),
            snapshot_writes: self.snapshot_writes.clone(),
            written_files: self.written_files.clone(),
        }
    }

    fn entry_statement(item: &Item) -> Option<&Stmt> {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::Stmt(statement) => Some(statement),
            _ => None,
        }
    }

    fn finish_if_terminated(&self, ctrl: Control) -> Option<VmOutcome> {
        match ctrl {
            Control::Exit(msg) => Some(self.exit_outcome(msg)),
            Control::Fault(f) => Some(self.fault_outcome(f)),
            _ => None,
        }
    }

    fn prepare_entry<'p>(&mut self, program: Cow<'p, Program>, siblings: bool) -> Cow<'p, Program> {
        if siblings {
            self.register_decls(&program);
            self.load_package_context(&program, &self.cfg.base_dir);
            program
        } else {
            Cow::Owned(self.take_declarations(program.into_owned()))
        }
    }

    pub(crate) fn register_decls(&mut self, program: &Program) {
        let program = prpl_expand::decorators::lower_retries(program);
        for item in &program.items {
            let (outer_decs, inner) = match item {
                Item::Export {
                    decorators, item, ..
                } => (decorators.as_slice(), item.as_ref()),
                other => (&[][..], other),
            };
            if matches!(
                inner,
                Item::FnDecl(_) | Item::TypeDecl(_) | Item::EnumDecl(_)
            ) {
                self.register_item(inner.clone(), outer_decs.to_vec());
            }
        }
    }

    // An owned bundle already contains all imported declarations. Move their
    // bodies into the VM and retain only statements for the entry pass.
    fn take_declarations(&mut self, mut program: Program) -> Program {
        if let Cow::Owned(lowered) = prpl_expand::decorators::lower_retries(&program) {
            program = lowered;
        }
        let mut items = Vec::new();
        for item in program.items {
            let (inner, outer) = match item {
                Item::Export {
                    decorators, item, ..
                } => (*item, decorators),
                item => (item, Vec::new()),
            };
            if matches!(inner, Item::Stmt(_)) {
                items.push(inner);
            } else {
                self.register_item(inner, outer);
            }
        }
        Program { items }
    }

    fn register_item(&mut self, item: Item, mut outer: Vec<prpl_syntax::ast::Decorator>) {
        match item {
            Item::FnDecl(mut decl) => {
                if !outer.is_empty() {
                    outer.append(&mut decl.decorators);
                    decl.decorators = outer;
                }
                self.functions
                    .entry(decl.name.clone())
                    .or_default()
                    .push(decl.into());
            }
            Item::TypeDecl(td) => {
                self.records.insert(td.name.clone(), td);
            }
            Item::EnumDecl(ed) => {
                self.enums
                    .insert(ed.name, ed.variants.into_iter().map(|v| v.name).collect());
            }
            _ => {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn complete_request(&mut self, start: u64, max_requests: i64) {
        if max_requests <= 0 {
            self.completed_request_steps = self.probe.steps.saturating_sub(start);
        }
    }

    pub(crate) fn active_steps(&self) -> u64 {
        self.probe
            .steps
            .saturating_sub(self.completed_request_steps)
    }

    fn elapsed_ms(&self) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        return u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        #[cfg(target_arch = "wasm32")]
        0
    }

    pub(super) fn step(&mut self, line: usize) -> Result<(), Control> {
        self.probe.add_steps(1);
        if let Some((deadline, limit)) = self.cfg.test_deadline
            && self.probe.steps.is_multiple_of(256)
            && std::time::Instant::now() >= deadline
        {
            let msg = format!(
                "{} (elapsed_ms={}, steps={})",
                prpl_diag::testing::timeout(limit),
                self.elapsed_ms(),
                self.active_steps()
            );
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F006,
                line,
                msg,
            )));
        }
        let steps = self.active_steps();
        if steps > self.cfg.max_steps {
            let msg = format!(
                "{} (steps={steps}, limit={}, elapsed_ms={})",
                prpl_diag::runtime::STEP_LIMIT,
                self.cfg.max_steps,
                self.elapsed_ms()
            );
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F006,
                line,
                msg,
            )));
        }
        Ok(())
    }

    pub(super) fn push_mem_scope(&mut self) {
        self.regions
            .enter(self.live_bytes, self.cfg.backend(&self.owner));
    }

    pub(super) fn pop_mem_scope(&mut self, keep_bytes: u64) {
        let freed = self.regions.leave(self.live_bytes, keep_bytes);
        self.live_bytes = self.live_bytes.saturating_sub(freed);
        self.slots.observe(self.live_bytes);
        for b in &mut self.boundaries {
            b.release(freed);
        }
    }

    pub(super) fn charge_alloc(&mut self, bytes: u64, line: usize) -> Result<(), Control> {
        if bytes == 0 {
            return Ok(());
        }
        self.check_alloc(bytes, line)?;
        for boundary in &mut self.boundaries {
            boundary.used_bytes += bytes;
        }
        self.probe.add_bytes(bytes);
        self.live_bytes += bytes;
        self.peak_bytes = self.live_bytes.max(self.peak_bytes);
        self.slots.observe(self.live_bytes);
        self.regions.charge(bytes);
        if let Some(total) = self.pkg_bytes.get_mut(self.owner.as_ref()) {
            *total = total.saturating_add(bytes);
        } else {
            self.pkg_bytes.insert(self.owner.to_string(), bytes);
            self.package_backends.insert(
                self.owner.to_string(),
                self.cfg.backend(&self.owner).to_owned(),
            );
        }
        Ok(())
    }

    fn check_collection(&self, count: usize, line: usize) -> Result<(), Control> {
        let bytes = u64::try_from(count)
            .unwrap_or(u64::MAX)
            .saturating_mul(8)
            .saturating_add(16);
        self.check_alloc(bytes, line)
    }

    fn check_alloc(&self, bytes: u64, line: usize) -> Result<(), Control> {
        for boundary in self.boundaries.iter().rev() {
            if bytes > boundary.limit_bytes.saturating_sub(boundary.used_bytes) {
                return Err(Control::MemFull(make_memory_error(
                    bytes,
                    boundary.limit_bytes,
                )));
            }
        }
        if self.live_bytes.checked_add(bytes).is_none() {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F008,
                line,
                prpl_diag::native::ALLOCATION_SIZE_OVERFLOW,
            )));
        }
        if let Some(budget) = self.cfg.global_mem_budget
            && bytes > budget.saturating_sub(self.live_bytes)
        {
            if let Some(boundary) = self.boundaries.last() {
                return Err(Control::MemFull(make_memory_error(
                    bytes,
                    boundary.limit_bytes,
                )));
            }
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F008,
                line,
                prpl_diag::native::MEMORY_BUDGET_EXCEEDED_OUTSIDE_MEM_LIMIT,
            )));
        }
        Ok(())
    }
}

fn make_memory_error(needed: u64, limit: u64) -> Value {
    let mut fields = BTreeMap::new();
    fields.insert(
        "needed".to_owned(),
        Value::Int(i64::try_from(needed).unwrap_or(i64::MAX)),
    );
    fields.insert(
        "limit".to_owned(),
        Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
    );
    Value::Err {
        kind: "MemoryError".to_owned(),
        message: prpl_diag::runtime::memory_full(needed, limit),
        fields,
    }
}

pub(super) fn vm_mono_ns() -> u64 {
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

pub(super) fn vm_unix_ns() -> u64 {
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

pub(crate) fn parse_strict_log_level(raw: &str) -> Option<u8> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "debug" | "trace" | "20" => Some(20),
        "info" | "30" => Some(30),
        "warn" | "warning" | "40" => Some(40),
        "error" | "50" => Some(50),
        "silent" | "off" | "100" => Some(100),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
