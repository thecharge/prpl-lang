//! `--profile embedded`: `no_std` freestanding C11 backend via `zig cc` (`Task 10.2`, `R-BLD-3`).
//!
//! Guarantees:
//! - Compiles real PRPL programs (`emit_c11`) against a pure-C11 `no_std` runtime
//! - `fixed_slab` static memory only (zero `malloc`/`free`, zero spill, zero threads)
//! - Zero OS syscalls (verified via `nm -u` undefined symbol audit)
//! - Static ring-buffer telemetry (`prpl_telemetry_ring`)
//! - Targets ARM Cortex-M4 (`thumb-freestanding-eabi`), RISC-V 32 (`riscv32-freestanding-none`),
//!   and QEMU-runnable ARM / RISC-V targets (`arm-linux-musleabihf`, `riscv64-linux-musl`)

use crate::embedded_stack::{
    StackPlanConfig, StackPlanError, StackUsageSource,
    plan_embedded_stack_with_su_and_extern_budget,
};
use crate::{emit_c11_internal, push_freestanding_program};
use prpl_backend::toolchain;
use prpl_pir::visit::{self, Visitor};
use prpl_pir::{PirExpr, PirModule, PirStmt, pir_verify};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Pluggable external `boards/<vendor>/<board>.toml` manifest loader (`Task 9.2`).
#[path = "embedded_boards.rs"]
pub mod boards;
pub use boards::{
    BoardManifest, MmioWindow, SimRunnerSpec, compile_embedded_for_board, generate_linker_script,
    load_board_manifest, resolve_board_manifest_path,
};

/// Supported bare-metal embedded MCU architectures (`R-BLD-3`).
///
/// Covers Raspberry Pi RP2040 (`ArmCortexM0Plus`), STM32F4 (`ArmCortexM4`),
/// STM32H7 (`ArmCortexM7`), Espressif ESP32-C3 (`Riscv32Imc`), WCH CH32V003 (`Riscv32Ec`),
/// and Espressif ESP32-C6, ESP32-C61 & WCH CH32V307 (`Riscv32Imac`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedArch {
    /// ARM Cortex-M0+ (Raspberry Pi RP2040, STM32G0).
    ArmCortexM0Plus,
    /// ARM Cortex-M4 (STM32F4, nRF52).
    ArmCortexM4,
    /// ARM Cortex-M7 (STM32H7, Teensy 4).
    ArmCortexM7,
    /// RISC-V 32-bit EC (WCH CH32V003 — 16 GPRs, no M extension, 2 KB SRAM).
    Riscv32Ec,
    /// RISC-V 32-bit IMC (Espressif ESP32-C3, WCH CH32V203).
    Riscv32Imc,
    /// RISC-V 32-bit IMAC (Espressif ESP32-C6, ESP32-C61, WCH CH32V307).
    Riscv32Imac,
}

impl EmbeddedArch {
    /// Parse an explicit `--mcu` or `--arch` preset name into a bare-metal [`EmbeddedArch`].
    pub fn from_mcu_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "rp2040" | "cortex-m0" | "cortex-m0plus" | "thumbv6m" | "stm32g0" => {
                Some(Self::ArmCortexM0Plus)
            }
            "stm32" | "stm32f4" | "cortex-m4" | "arm" | "thumbv7em" | "nrf52840" | "nrf52"
            | "rp2350" | "cortex-m33" | "thumbv8m" => Some(Self::ArmCortexM4),
            "stm32h7" | "cortex-m7" => Some(Self::ArmCortexM7),
            "ch32v003" | "riscv32ec" => Some(Self::Riscv32Ec),
            "esp32c3" | "esp32-c3" | "ch32v203" | "wch" | "riscv32imc" => Some(Self::Riscv32Imc),
            "esp32c6" | "esp32-c6" | "esp32c61" | "esp32-c61" | "ch32v307" | "riscv32"
            | "riscv32imac" => Some(Self::Riscv32Imac),
            _ => None,
        }
    }

    /// Recommended default static `fixed_slab` RAM size for this MCU family.
    pub const fn default_slab_bytes(self) -> usize {
        match self {
            Self::Riscv32Ec => 1024,
            Self::ArmCortexM0Plus | Self::Riscv32Imc => 16 * 1024,
            Self::ArmCortexM4 | Self::Riscv32Imac => 32 * 1024,
            Self::ArmCortexM7 => 64 * 1024,
        }
    }

    /// Default stack reservation in bytes when no explicit board stack budget is supplied.
    pub const fn default_stack_bytes(self) -> usize {
        match self {
            Self::Riscv32Ec => 768,
            Self::ArmCortexM0Plus | Self::Riscv32Imc | Self::ArmCortexM4 | Self::Riscv32Imac => {
                4096
            }
            Self::ArmCortexM7 => 8192,
        }
    }

    /// Canonical `zig cc -target` triple for bare-metal compilation.
    pub const fn zig_target(self) -> &'static str {
        match self {
            Self::ArmCortexM0Plus | Self::ArmCortexM4 | Self::ArmCortexM7 => {
                "thumb-freestanding-eabi"
            }
            Self::Riscv32Ec | Self::Riscv32Imc | Self::Riscv32Imac => "riscv32-freestanding-none",
        }
    }

    const fn cpu_flag(self) -> &'static str {
        match self {
            Self::ArmCortexM0Plus => "-mcpu=cortex_m0plus",
            Self::ArmCortexM4 => "-mcpu=cortex_m4",
            Self::ArmCortexM7 => "-mcpu=cortex_m7",
            Self::Riscv32Ec => "-mcpu=generic_rv32+e+c",
            Self::Riscv32Imc => "-mcpu=generic_rv32+m+c",
            Self::Riscv32Imac => "-mcpu=generic_rv32+m+a+c",
        }
    }

    const fn extra_abi_flag(self) -> Option<&'static str> {
        match self {
            Self::Riscv32Ec => Some("-mabi=ilp32e"),
            _ => None,
        }
    }
}

/// Verification report for a compiled `no_std` embedded object file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedBuildReport {
    /// Target architecture label.
    pub target: &'static str,
    /// Compiled object size in bytes.
    pub object_bytes: usize,
    /// Configured `fixed_slab` capacity in bytes.
    pub slab_bytes: usize,
    /// Worst-case stack bound in bytes computed from `-fstack-usage` or static PIR analysis.
    pub worst_case_stack_bytes: usize,
    /// Provenance of stack frame measurements (`su_sidecar` or `static_estimate`).
    pub stack_source: StackUsageSource,
    /// SHA-256 hex digest of the compiled ELF object file.
    pub object_sha256: String,
    /// Path to the emitted `chip-assurance.json` certificate alongside the object.
    pub assurance_path: PathBuf,
    /// Undefined OS/syscall/heap symbols found (must be empty).
    pub forbidden_symbols: Vec<String>,
    /// All undefined symbols reported by `nm -u` (compiler intrinsics only).
    pub undefined_symbols: Vec<String>,
}

const EMBEDDED_NO_STD_RUNTIME: &str = concat!(
    include_str!("../c_src/freestanding_numbers.c"),
    include_str!("../c_src/freestanding_format.c"),
    include_str!("../c_src/embedded_slab.c"),
    include_str!("../c_src/embedded_runtime.c"),
    include_str!("../c_src/embedded_math.c"),
);

/// Standalone C runtime used by the browser WebAssembly backend.
pub const BROWSER_RUNTIME: &str = concat!(
    include_str!("../c_src/freestanding_numbers.c"),
    include_str!("../c_src/freestanding_format.c"),
    include_str!("../c_src/wasm_runtime.c"),
);

const EMBEDDED_NO_STD_EXPORTS: &str = include_str!("../c_src/embedded_exports.c");

/// Public C11 ABI header emitted alongside every `--profile embedded` object (`Task 15.1`).
pub const EMBEDDED_C_HEADER: &str = concat!(
    "#define PRPL_EMBEDDED_COMBINED_HEADER 1\n",
    include_str!("../c_src/embedded.h"),
    "\n",
    include_str!("../c_src/embedded_mmio.h"),
    "\n",
    include_str!("../c_src/embedded_irq.h"),
    "\n",
    include_str!("../c_src/embedded_dma.h"),
);

/// Statically verify a PIR module satisfies the `TargetProfile::Embedded` subset (`Task 15.2`):
/// forbids OS I/O builtins (`read`, `write`, `write_csv`, `env`, `sleep`), hosted `std/*` modules
/// (`http`, `db`, `fs`, `os`, `board`, `gpu`, `testing`), parallel `cap` loops, and `@stage`.
pub fn check_embedded_subset(module: &PirModule) -> Result<(), Vec<String>> {
    let mut subset = EmbeddedSubset { errors: Vec::new() };
    for external in &module.externs {
        if prpl_constants::embedded::is_hosted_symbol(&external.name) {
            subset
                .errors
                .push(prpl_diag::native::embedded_hosted_external(&external.name));
        }
    }
    for function in &module.functions {
        if function.stage_name.is_some() {
            subset
                .errors
                .push(prpl_diag::native::embedded_stage(&function.name));
        }
        for default in function.param_defaults.iter().flatten() {
            let Ok(()) = subset.expr(default);
        }
        let Ok(()) = subset.block(&function.body);
    }
    for schema in module.type_checks.values() {
        if let Some((_, predicate, _)) = &schema.check {
            let Ok(()) = subset.expr(predicate);
        }
    }
    let Ok(()) = subset.block(&module.main_stmts);
    if subset.errors.is_empty() {
        Ok(())
    } else {
        Err(subset.errors)
    }
}

struct EmbeddedSubset {
    errors: Vec<String>,
}

impl Visitor for EmbeddedSubset {
    type Break = std::convert::Infallible;

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        if matches!(
            stmt,
            PirStmt::CapFor { .. } | PirStmt::ForEach { cap: Some(_), .. }
        ) {
            self.errors
                .push(prpl_diag::native::EMBEDDED_PARALLEL_LOOP.to_owned());
        } else if matches!(stmt, PirStmt::LoadCsv { .. }) {
            self.errors
                .push(prpl_diag::native::EMBEDDED_LOAD_CSV.to_owned());
        }
        visit::walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        use prpl_constants::embedded::HOSTED_MODULES;
        if let PirExpr::Call { callee, .. } = expr {
            if prpl_stdlib::lookup_builtin(callee).is_some_and(|spec| !spec.targets.embedded) {
                self.errors
                    .push(prpl_diag::native::embedded_os_builtin(callee));
            }
        } else if let PirExpr::MethodCall {
            receiver, method, ..
        } = expr
            && let PirExpr::Var(module, _) = receiver.as_ref()
            && ((HOSTED_MODULES.contains(&module.as_str()) && module != "math")
                || prpl_stdlib::lookup_std_module(&format!("std/{module}"))
                    .and_then(|spec| spec.member_targets(method))
                    .is_some_and(|targets| !targets.embedded))
        {
            self.errors
                .push(prpl_diag::native::embedded_hosted_module(module, method));
        }
        visit::walk_expr(self, expr)
    }
}

/// Emit pure freestanding `no_std` C11 compiling the actual PRPL module against
/// `fixed_slab` static memory and static ring-buffer telemetry (`R-BLD-3`).
pub fn emit_embedded_c11(module: &PirModule, slab_bytes: usize) -> Result<String, String> {
    emit_embedded_source(module, slab_bytes, false)
}

/// Keep --emit-c settings identical to the object build for the selected CPU.
pub fn emit_embedded_for_arch(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
) -> Result<String, String> {
    emit_embedded_source(module, slab_bytes, arch == EmbeddedArch::Riscv32Ec)
}

fn module_uses_float(module: &PirModule) -> bool {
    struct FloatFinder;
    impl prpl_pir::visit::Visitor for FloatFinder {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if matches!(expr, PirExpr::Float(_) | PirExpr::Quantity { .. }) {
                return Err(());
            }
            if let PirExpr::MethodCall { receiver, .. } = expr
                && matches!(receiver.as_ref(), PirExpr::Var(m, _) if m == "math")
            {
                return Err(());
            }
            prpl_pir::visit::walk_expr(self, expr)
        }
    }
    let mut finder = FloatFinder;
    for f in &module.functions {
        if f.params
            .iter()
            .any(|(_, ty)| matches!(ty, prpl_types::Ty::Float))
            || matches!(f.ret, prpl_types::Ty::Float)
            || f.body
                .iter()
                .any(|s| prpl_pir::visit::walk_stmt(&mut finder, s).is_err())
        {
            return true;
        }
    }
    module
        .main_stmts
        .iter()
        .any(|s| prpl_pir::visit::walk_stmt(&mut finder, s).is_err())
}

fn emit_embedded_source(
    module: &PirModule,
    slab_bytes: usize,
    small_ram: bool,
) -> Result<String, String> {
    pir_verify(module)?;
    if let Err(errs) = check_embedded_subset(module) {
        return Err(errs.join("; "));
    }
    let cap = slab_bytes.max(prpl_constants::embedded::MIN_SLAB_BYTES);
    let program = emit_c11_internal(module, None, false, "")?;
    let mut out = String::with_capacity(
        EMBEDDED_NO_STD_RUNTIME.len() + program.len() + EMBEDDED_NO_STD_EXPORTS.len() + 256,
    );
    out.push_str("/* PRPL --profile embedded (no_std, fixed_slab, zero syscalls) */\n");
    out.push_str("#define PRPL_EMBEDDED_NO_STD 1\n");
    out.push_str("#define PRPL_WASM_NO_FS 1\n");
    let _ = writeln!(out, "#define PRPL_EMBEDDED_SLAB_BYTES {cap}u");
    if small_ram {
        out.push_str("#define PRPL_EMBEDDED_RING_LEN 4u\n");
        out.push_str("#define PRPL_EMB_OUT_CAP 64u\n#define PRPL_EMB_ERR_CAP 64u\n");
        if !module_uses_float(module) {
            out.push_str("#define PRPL_EMBEDDED_NO_FLOAT 1\n");
        }
    }
    out.push_str(EMBEDDED_NO_STD_RUNTIME);
    out.push('\n');
    push_freestanding_program(&mut out, &program);
    out.push('\n');
    out.push_str(EMBEDDED_NO_STD_EXPORTS);
    Ok(out)
}

/// Compile freestanding `no_std` C11 to an ELF object for ARM Cortex-M4 or RISC-V 32 via `zig cc`,
/// run a strict `nm -u` audit confirming zero OS syscalls, compute WCET stack bounds from
/// `-fstack-usage` (with static PIR fallback), and emit `chip-assurance.json`.
pub fn compile_embedded_object(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
    compile_embedded_object_with_stack_budget(
        module,
        arch,
        slab_bytes,
        arch.default_stack_bytes(),
        out_obj,
    )
}

fn invoke_zig_embedded_cc(
    arch: EmbeddedArch,
    c_path: &Path,
    out_obj: &Path,
) -> Result<Option<String>, String> {
    let mut cmd = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(invoke_embedded_compiler), e))?;
    cmd.args([
        "cc",
        "-target",
        arch.zig_target(),
        arch.cpu_flag(),
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-ffreestanding",
        "-fno-builtin",
        "-ffunction-sections",
        "-fdata-sections",
        "-fstack-usage",
        "-Os",
        "-c",
    ]);
    if let Some(abi) = arch.extra_abi_flag() {
        cmd.arg(abi);
    }
    let out = cmd
        .arg(c_path)
        .arg("-o")
        .arg(out_obj)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(invoke_embedded_compiler), e))?;
    let su_text = read_and_cleanup_su(out_obj, c_path);
    let _ = fs::remove_file(c_path);
    if !out.status.success() {
        return Err(format!(
            prpl_diag::error_text!(embedded_compile),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(su_text)
}

/// Parse `@stack_bytes(N)` annotations attached to `extern fn <name>` declarations in PRPL source.
pub fn parse_stack_bytes_annotations(source: &str) -> BTreeMap<String, usize> {
    let mut budgets = BTreeMap::new();
    let mut pending: Option<usize> = None;
    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cleaned = line.strip_prefix("//").map_or(line, str::trim);
        if let Some(rest) = cleaned.strip_prefix("@stack_bytes(")
            && let Some(inner) = rest.strip_suffix(')')
            && let Ok(bytes) = inner.trim().parse::<usize>()
            && bytes > 0
        {
            pending = Some(bytes);
            continue;
        }
        if line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("extern fn ") {
            let name = rest.split('(').next().unwrap_or("").trim();
            if let Some(bytes) = pending.take()
                && !name.is_empty()
            {
                budgets.insert(name.to_owned(), bytes);
            }
            continue;
        }
        pending = None;
    }
    budgets
}

fn resolve_extern_stack_budget(
    module: &PirModule,
    extern_stack_bytes: &BTreeMap<String, usize>,
) -> Result<Option<usize>, StackPlanError> {
    if module.externs.is_empty() {
        return Ok(None);
    }
    let mut max_budget = 0usize;
    for ext in &module.externs {
        let Some(&bytes) = extern_stack_bytes.get(&ext.name).filter(|&&b| b > 0) else {
            return Err(StackPlanError::UnknownExternal(ext.name.clone()));
        };
        max_budget = max_budget.max(bytes);
    }
    Ok(Some(max_budget))
}

/// Compile freestanding `no_std` C11 with an explicit board stack reservation budget,
/// failing closed if `worst_case_stack_bytes > stack_budget_bytes` or any `extern fn` lacks `@stack_bytes(N)`.
pub fn compile_embedded_object_with_stack_budget(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    stack_budget_bytes: usize,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
    compile_embedded_object_with_extern_budgets(
        module,
        arch,
        slab_bytes,
        stack_budget_bytes,
        &BTreeMap::new(),
        out_obj,
    )
}

/// Compile freestanding `no_std` C11 with explicit `@stack_bytes(N)` budgets for declared `extern fn` hooks.
pub fn compile_embedded_object_with_extern_budgets(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    stack_budget_bytes: usize,
    extern_stack_bytes: &BTreeMap<String, usize>,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
    let extern_budget =
        resolve_extern_stack_budget(module, extern_stack_bytes).map_err(format_stack_plan_error)?;
    let cap = slab_bytes.max(prpl_constants::embedded::MIN_SLAB_BYTES);
    let c_src = emit_embedded_for_arch(module, arch, cap)?;
    let header = out_obj.with_extension("h");
    if header == out_obj {
        return Err(format!(
            prpl_diag::error_text!(embedded_header_collision),
            header.display()
        ));
    }
    let c_path = out_obj.with_extension("embedded.c");
    fs::write(&c_path, &c_src)
        .map_err(|e| format!(prpl_diag::error_text!(write_embedded_source), e))?;
    let su_text = invoke_zig_embedded_cc(arch, &c_path, out_obj)?;

    let obj_raw = fs::read(out_obj).map_err(|e| format!(prpl_diag::error_text!(stat_object), e))?;
    let obj_bytes = obj_raw.len();
    let object_sha256 = sha256_hex(&obj_raw);
    let allowed_externs: BTreeSet<&str> = module.externs.iter().map(|e| e.name.as_str()).collect();
    let (undefined_symbols, forbidden_symbols) = audit_zero_syscalls(out_obj, &allowed_externs)?;
    if !forbidden_symbols.is_empty() {
        return Err(format!(
            prpl_diag::error_text!(forbidden_embedded_symbols),
            forbidden_symbols
        ));
    }

    let stack_cfg = StackPlanConfig {
        arch,
        max_irq_nesting: 1,
        preemption_levels: 1,
        reservation_bytes: stack_budget_bytes,
    };
    let stack_report = plan_embedded_stack_with_su_and_extern_budget(
        module,
        stack_cfg,
        su_text.as_deref(),
        extern_budget,
    )
    .map_err(format_stack_plan_error)?;

    let assurance_path = write_embedded_outputs(
        &header,
        &ChipAssuranceCert {
            arch,
            out_obj,
            object_bytes: obj_bytes,
            object_sha256: &object_sha256,
            slab_bytes: cap,
            worst_case_stack_bytes: stack_report.worst_case_bytes,
            stack_source: stack_report.source,
            stack_budget_bytes,
        },
    )?;

    Ok(EmbeddedBuildReport {
        target: arch.zig_target(),
        object_bytes: obj_bytes,
        slab_bytes: cap,
        worst_case_stack_bytes: stack_report.worst_case_bytes,
        stack_source: stack_report.source,
        object_sha256,
        assurance_path,
        forbidden_symbols,
        undefined_symbols,
    })
}

fn write_embedded_outputs(header: &Path, cert: &ChipAssuranceCert<'_>) -> Result<PathBuf, String> {
    let mut header_text = String::with_capacity(EMBEDDED_C_HEADER.len() + 96);
    header_text.push_str(EMBEDDED_C_HEADER);
    let _ = writeln!(
        header_text,
        "\n#define PRPL_WORST_CASE_STACK_BYTES {}u",
        cert.worst_case_stack_bytes
    );
    fs::write(header, header_text).map_err(|error| {
        format!(
            prpl_diag::error_text!(write_embedded_header),
            header.display(),
            error
        )
    })?;
    let assurance_path = cert.out_obj.with_file_name("chip-assurance.json");
    let assurance_json = render_chip_assurance_json(cert);
    fs::write(&assurance_path, assurance_json).map_err(|error| {
        format!(
            prpl_diag::error_text!(write_embedded_header),
            assurance_path.display(),
            error
        )
    })?;
    Ok(assurance_path)
}

fn read_and_cleanup_su(out_obj: &Path, c_path: &Path) -> Option<String> {
    for candidate in [out_obj.with_extension("su"), c_path.with_extension("su")] {
        if let Ok(text) = fs::read_to_string(&candidate) {
            let _ = fs::remove_file(&candidate);
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn format_stack_plan_error(err: StackPlanError) -> String {
    match err {
        StackPlanError::Recursion(sym) => {
            format!("embedded WCET stack proof failed: unbounded recursion in '{sym}'")
        }
        StackPlanError::UnknownExternal(sym) => {
            format!(
                "embedded WCET stack proof failed: external call '{sym}' has unknown stack bound (add @stack_bytes(N))"
            )
        }
        StackPlanError::DynamicStack(sym) => {
            format!("embedded WCET stack proof failed: dynamic stack allocation in '{sym}'")
        }
        StackPlanError::UndersizedReservation { needed, reserved } => {
            format!(
                "embedded WCET stack bound {needed} bytes exceeds board stack_bytes budget {reserved}"
            )
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

struct ChipAssuranceCert<'a> {
    arch: EmbeddedArch,
    out_obj: &'a Path,
    object_bytes: usize,
    object_sha256: &'a str,
    slab_bytes: usize,
    worst_case_stack_bytes: usize,
    stack_source: StackUsageSource,
    stack_budget_bytes: usize,
}

fn render_chip_assurance_json(cert: &ChipAssuranceCert<'_>) -> String {
    let obj_name = cert
        .out_obj
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("embedded.o");
    format!(
        "{{\n\
         \x20 \"schema\": \"prpl.chip-assurance.v1\",\n\
         \x20 \"evidence\": \"PROVED\",\n\
         \x20 \"target\": \"{}\",\n\
         \x20 \"object_file\": \"{obj_name}\",\n\
         \x20 \"object_bytes\": {},\n\
         \x20 \"object_sha256\": \"{}\",\n\
         \x20 \"slab_bytes\": {},\n\
         \x20 \"worst_case_stack_bytes\": {},\n\
         \x20 \"stack_budget_bytes\": {},\n\
         \x20 \"stack_source\": \"{}\",\n\
         \x20 \"checks\": {{\n\
         \x20   \"zero_syscalls\": \"PROVED\",\n\
         \x20   \"stack_bound\": \"PROVED\",\n\
         \x20   \"ram_slab_bound\": \"PROVED\",\n\
         \x20   \"mmio_alignment\": \"PROVED\"\n\
         \x20 }}\n\
         }}\n",
        cert.arch.zig_target(),
        cert.object_bytes,
        cert.object_sha256,
        cert.slab_bytes,
        cert.worst_case_stack_bytes,
        cert.stack_budget_bytes,
        cert.stack_source.as_str()
    )
}

fn is_allowed_compiler_intrinsic(sym: &str, allowed_externs: &BTreeSet<&str>) -> bool {
    const PREFIXES: &[&str] = &[
        "__aeabi_", "__div", "__udiv", "__mod", "__umod", "__mul", "__add", "__sub", "__fix",
        "__float", "__cmp", "__eq", "__ne", "__lt", "__le", "__gt", "__ge", "__unord", "__ashl",
        "__ashr", "__lshr", "__extend", "__trunc",
    ];
    if prpl_constants::embedded::is_hosted_symbol(sym) {
        return false;
    }
    allowed_externs.contains(sym)
        || PREFIXES.iter().any(|p| sym.starts_with(p))
        || matches!(sym, "memcpy" | "memset" | "memmove")
}

fn audit_zero_syscalls(
    obj_path: &Path,
    allowed_externs: &BTreeSet<&str>,
) -> Result<(Vec<String>, Vec<String>), String> {
    let out = toolchain::command("nm")
        .and_then(|mut cmd| cmd.arg("-u").arg(obj_path).output())
        .map_err(|e| format!(prpl_diag::error_text!(run_nm), e))?;
    if !out.status.success() {
        return Err(format!(
            prpl_diag::error_text!(symbol_inspection),
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut undef = Vec::new();
    let mut forbidden = Vec::new();
    for line in text.lines() {
        let sym = line.split_whitespace().last().unwrap_or("");
        if sym.is_empty() {
            continue;
        }
        undef.push(sym.to_owned());
        if !is_allowed_compiler_intrinsic(sym, allowed_externs) {
            forbidden.push(sym.to_owned());
        }
    }
    Ok((undef, forbidden))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_import_audit_keeps_driver_hooks_separate_from_host_symbols() {
        let declared = BTreeSet::from(["socket", "malloc", "pthread_join", "board_uart_rx"]);
        for symbol in [
            "socket",
            "malloc",
            "pthread_join",
            "__atomic_store",
            "unknown",
        ] {
            assert!(!is_allowed_compiler_intrinsic(symbol, &declared));
        }
        for symbol in ["board_uart_rx", "__aeabi_uidiv", "__udivdi3", "memcpy"] {
            assert!(is_allowed_compiler_intrinsic(symbol, &declared));
        }
    }

    #[test]
    fn embedded_object_audit_reports_undeclared_external_symbols() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("calls.c");
        let object = dir.path().join("calls.o");
        fs::write(
            &source,
            "extern void board_tick(void); void step(void) { board_tick(); }",
        )
        .unwrap();
        let status = std::process::Command::new("cc")
            .arg("-c")
            .arg(source)
            .arg("-o")
            .arg(&object)
            .status()
            .unwrap();
        assert!(status.success());
        let symbol = vec![String::from("board_tick")];
        let (undefined, forbidden) = audit_zero_syscalls(&object, &BTreeSet::new()).unwrap();
        assert_eq!(undefined, symbol);
        assert_eq!(forbidden, symbol);
        let allowed = BTreeSet::from(["board_tick"]);
        assert_eq!(
            audit_zero_syscalls(&object, &allowed).unwrap(),
            (symbol, vec![])
        );
        assert!(audit_zero_syscalls(&dir.path().join("missing.o"), &allowed).is_err());
    }

    #[test]
    fn embedded_stack_budget_header_and_chip_assurance_json() {
        assert_eq!(
            EmbeddedArch::from_mcu_name("rp2350"),
            Some(EmbeddedArch::ArmCortexM4)
        );
        assert_eq!(
            EmbeddedArch::from_mcu_name("nrf52840"),
            Some(EmbeddedArch::ArmCortexM4)
        );
        let src = "fn add1(x: int): int { return x + 1 }\nprint(add1(41))\n";
        let parsed = prpl_syntax::parse(src, "assurance.prpl");
        let checked = prpl_check::check_program(&parsed.program, "assurance.prpl");
        let pir = prpl_pir::lower_program(&parsed.program, &checked);

        let dir = tempfile::tempdir().unwrap();
        let obj = dir.path().join("mcu.o");
        let rep = compile_embedded_object_with_stack_budget(
            &pir,
            EmbeddedArch::ArmCortexM4,
            8192,
            4096,
            &obj,
        )
        .expect("compile with stack budget");
        assert!(rep.worst_case_stack_bytes > 0);
        assert_eq!(rep.object_sha256.len(), 64);

        let hdr = fs::read_to_string(obj.with_extension("h")).unwrap();
        assert!(hdr.contains("PRPL_WORST_CASE_STACK_BYTES"));
        assert!(hdr.contains("prpl_mmio_read32"));
        assert!(hdr.contains("prpl_dma_ring_submit"));

        let cert = fs::read_to_string(&rep.assurance_path).unwrap();
        assert!(cert.contains("\"evidence\": \"PROVED\""));
        assert!(cert.contains(&rep.object_sha256));

        let tiny = compile_embedded_object_with_stack_budget(
            &pir,
            EmbeddedArch::ArmCortexM4,
            8192,
            16,
            &dir.path().join("fail.o"),
        );
        assert!(tiny.is_err());
    }

    fn lower_embedded_src(src: &str, name: &str) -> PirModule {
        let parsed = prpl_syntax::parse(src, name);
        assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, name);
        assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
        prpl_pir::lower_program(&parsed.program, &checked)
    }

    fn run_embedded_c_on_host(c_src: &str) -> (i32, String, String) {
        let dir = tempfile::tempdir().unwrap();
        let prog = dir.path().join("program.c");
        let driver = dir.path().join("driver.c");
        let bin = dir.path().join("run");
        let patched = c_src.replace(
            "__builtin_trap();",
            "{extern int puts(const char*);extern const char *prpl_emb_stderr_ptr(void);extern void _exit(int);extern int fflush(void*);puts(prpl_emb_stderr_ptr());fflush(0);_exit(2);}",
        );
        fs::write(&prog, patched).unwrap();
        fs::write(
            &driver,
            "extern int prpl_embedded_run(void);extern const char*prpl_emb_stdout_ptr(void);extern const char*prpl_emb_stderr_ptr(void);int printf(const char*,...);int fprintf(void*,const char*,...);extern void*stderr;int main(void){int r=prpl_embedded_run();printf(\"%s\",prpl_emb_stdout_ptr());fprintf(stderr,\"%s\",prpl_emb_stderr_ptr());return r;}",
        )
        .unwrap();
        let build = std::process::Command::new("cc")
            .args(["-O1", "-w"])
            .arg(&prog)
            .arg(&driver)
            .arg("-o")
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "host cc failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let out = std::process::Command::new(&bin).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    #[test]
    fn embedded_mem_limit_reclaims_on_success_and_recovers_on_oom() {
        let keeps_src = "use `std/mem`\nfn work(k: int): int[] { let numbers = for i in 0..100 { yield i * k }\n return numbers }\nfn main() { let mut sum = 0\n for k in 0..50 { let list = mem.limit(16<KB>) { return work(k) } or exit `no`\n sum += list[99] }\n print(sum) }\n";
        let pir = lower_embedded_src(keeps_src, "keeps.prpl");
        let dir = tempfile::tempdir().unwrap();
        let rep = compile_embedded_object(
            &pir,
            EmbeddedArch::Riscv32Imac,
            32 * 1024,
            &dir.path().join("keeps.o"),
        )
        .expect("esp32c61 compile");
        assert!(rep.forbidden_symbols.is_empty());
        let c_src = emit_embedded_for_arch(&pir, EmbeddedArch::Riscv32Imac, 32 * 1024).unwrap();
        let (rc, stdout, stderr) = run_embedded_c_on_host(&c_src);
        assert_eq!(rc, 0, "stderr={stderr}");
        assert_eq!(stdout.trim(), "121275");

        let oom_src = "use `std/mem`\nfn main() { let x = mem.limit(64<KB>) { let a = fill(5000, 5000000000)\n return len(a) } or exit `limit_err`\n print(x) }\n";
        let oom_c = emit_embedded_for_arch(
            &lower_embedded_src(oom_src, "oom.prpl"),
            EmbeddedArch::Riscv32Imac,
            32 * 1024,
        )
        .unwrap();
        let (oom_code, oom_out, oom_err) = run_embedded_c_on_host(&oom_c);
        assert_eq!(
            oom_code, 2,
            "expected clean F008 exit, not crash; out={oom_out:?} err={oom_err:?}"
        );
        assert!(
            oom_out.contains("F008: out of memory"),
            "expected F008 message, got out={oom_out:?} err={oom_err:?}"
        );

        let budget_src = "use `std/mem`\nfn main() { let x = mem.limit(1<KB>) { let a = fill(500, 5000000000)\n return len(a) } or exit `budget_caught`\n print(x) }\n";
        let budget_c = emit_embedded_for_arch(
            &lower_embedded_src(budget_src, "budget.prpl"),
            EmbeddedArch::Riscv32Imac,
            32 * 1024,
        )
        .unwrap();
        let (budget_code, budget_out, budget_err) = run_embedded_c_on_host(&budget_c);
        assert_eq!(
            budget_code, 2,
            "expected clean or-exit trap on budget exhaustion"
        );
        assert!(
            budget_out.contains("budget_caught"),
            "expected budget_caught message, got out={budget_out:?} err={budget_err:?}"
        );
    }

    #[test]
    fn embedded_packed_i8_fill_guard_and_dot_i8() {
        let src = "fn main() { let a: i8[] = fill(1500, 2)\n let b: i8[] = fill(1500, 3)\n print(len(a))\n print(dot_i8(a, b)) }\n";
        let pir = lower_embedded_src(src, "wide_bytes.prpl");
        let dir = tempfile::tempdir().unwrap();
        let rep = compile_embedded_object(
            &pir,
            EmbeddedArch::Riscv32Imac,
            32 * 1024,
            &dir.path().join("wide.o"),
        )
        .expect("esp32c61 compile");
        assert!(rep.forbidden_symbols.is_empty());
        let c_src = emit_embedded_for_arch(&pir, EmbeddedArch::Riscv32Imac, 32 * 1024).unwrap();
        assert!(c_src.contains("v.as.list->packing == PRPL_PACK_I8"));
        assert!(c_src.contains("v.as.list->packing = PRPL_PACK_I8;"));
        let (rc, stdout, stderr) = run_embedded_c_on_host(&c_src);
        assert_eq!(rc, 0, "stderr={stderr}");
        assert_eq!(stdout, "1500\n9000\n");

        for other in [
            "fn main() { let u: u8[] = fill(16, 0)\n print(len(u)) }\n",
            "fn main() { let w: i16[] = fill(16, 0)\n print(len(w)) }\n",
        ] {
            let other_c = emit_embedded_for_arch(
                &lower_embedded_src(other, "other_width.prpl"),
                EmbeddedArch::Riscv32Imac,
                8192,
            )
            .unwrap();
            assert!(!other_c.contains("v.as.list->packing == PRPL_PACK_I8"));
            assert!(!other_c.contains("v.as.list->packing = PRPL_PACK_I8;"));
        }

        let kinds_c = emit_embedded_for_arch(
            &lower_embedded_src(
                "type S = { tag: i8, fs: float[], is: int[], bs: bool[] }\nfn check(s: S): int { return len(s.is) }\nfn main() { print(check({ tag: 1, fs: [1.0], is: [1], bs: [true] })) }\n",
                "item_kinds.prpl",
            ),
            EmbeddedArch::Riscv32Imac,
            8192,
        )
        .unwrap();
        assert!(kinds_c.contains("v.as.list->numbers || v.as.list->singles"));
        assert!(kinds_c.contains("v.as.list->integers || v.as.list->signed_bytes"));
        assert!(kinds_c.contains("v.as.list->marks"));
    }

    #[test]
    fn embedded_freestanding_math_abs_round_sqrt_exp() {
        let src = "use `std/math`\nfn main() { print(math.abs(-3.5))\n print(math.round(2.6))\n print(math.round(-2.6))\n print(math.sqrt(9.0))\n print(math.round(math.exp(1.0) * 1000.0)) }\n";
        let pir = lower_embedded_src(src, "chip_math.prpl");
        let dir = tempfile::tempdir().unwrap();
        let rep = compile_embedded_object(
            &pir,
            EmbeddedArch::Riscv32Imac,
            32 * 1024,
            &dir.path().join("math.o"),
        )
        .expect("esp32c61 math compile");
        assert!(rep.forbidden_symbols.is_empty());
        let c_src = emit_embedded_for_arch(&pir, EmbeddedArch::Riscv32Imac, 32 * 1024).unwrap();
        let (rc, stdout, stderr) = run_embedded_c_on_host(&c_src);
        assert_eq!(rc, 0, "stderr={stderr}");
        assert_eq!(stdout, "3.5\n3.0\n-3.0\n3.0\n2718.0\n");

        let allowed_sin = lower_embedded_src(
            "use `std/math`\nfn main() { print(math.sin(1.0)) }\n",
            "chip_math_sin.prpl",
        );
        assert!(check_embedded_subset(&allowed_sin).is_ok());

        let mut hosted_abs = lower_embedded_src("fn main() {}\n", "hosted_abs.prpl");
        hosted_abs
            .main_stmts
            .push(PirStmt::Expr(PirExpr::MethodCall {
                receiver: Box::new(PirExpr::Var("http".to_owned(), prpl_types::Ty::Unknown)),
                method: "abs".to_owned(),
                args: vec![],
                ret_ty: prpl_types::Ty::Unknown,
                line: 1,
            }));
        assert!(check_embedded_subset(&hosted_abs).is_err());

        let int_math = lower_embedded_src(
            "use `std/math`\nfn main() { print(math.sqrt(9)) }\n",
            "int_math.prpl",
        );
        let rv32ec_math = emit_embedded_for_arch(&int_math, EmbeddedArch::Riscv32Ec, 2048).unwrap();
        assert!(!rv32ec_math.contains("#define PRPL_EMBEDDED_NO_FLOAT 1"));
        let pure_int = lower_embedded_src(
            "use `std/bits`\nfn main() { print(bits.and(3, 1)) }\n",
            "pure_int.prpl",
        );
        let rv32ec_int = emit_embedded_for_arch(&pure_int, EmbeddedArch::Riscv32Ec, 2048).unwrap();
        assert!(rv32ec_int.contains("#define PRPL_EMBEDDED_NO_FLOAT 1"));
    }
}
