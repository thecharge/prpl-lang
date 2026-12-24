//! `--profile embedded`: `no_std` freestanding C11 backend via `zig cc` (`Task 10.2`, `R-BLD-3`).
//!
//! Guarantees:
//! - Compiles real PRPL programs (`emit_c11`) against a pure-C11 `no_std` runtime
//! - `fixed_slab` static memory only (zero `malloc`/`free`, zero spill, zero threads)
//! - Zero OS syscalls (verified via `nm -u` undefined symbol audit)
//! - Static ring-buffer telemetry (`prpl_telemetry_ring`)
//! - Targets ARM Cortex-M4 (`thumb-freestanding-eabi`), RISC-V 32 (`riscv32-freestanding-none`),
//!   and QEMU-runnable ARM / RISC-V targets (`arm-linux-musleabihf`, `riscv64-linux-musl`)

use crate::{emit_c11_internal, push_freestanding_program};
use prpl_backend::toolchain;
use prpl_pir::visit::{self, Visitor};
use prpl_pir::{PirExpr, PirModule, PirStmt, pir_verify};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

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
            "stm32" | "stm32f4" | "cortex-m4" | "arm" | "thumbv7em" => Some(Self::ArmCortexM4),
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
    include_str!("../c_src/embedded.h"),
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
        match stmt {
            PirStmt::CapFor { .. } | PirStmt::ForEach { cap: Some(_), .. } => {
                self.errors
                    .push(prpl_diag::native::EMBEDDED_PARALLEL_LOOP.to_owned());
            }
            PirStmt::LoadCsv { .. } => self
                .errors
                .push(prpl_diag::native::EMBEDDED_LOAD_CSV.to_owned()),
            _ => {}
        }
        visit::walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        use prpl_constants::embedded::HOSTED_MODULES;
        match expr {
            PirExpr::Call { callee, .. }
                if prpl_stdlib::lookup_builtin(callee)
                    .is_some_and(|spec| !spec.targets.embedded) =>
            {
                self.errors
                    .push(prpl_diag::native::embedded_os_builtin(callee));
            }
            PirExpr::MethodCall {
                receiver, method, ..
            } if let PirExpr::Var(module, _) = receiver.as_ref()
                && (HOSTED_MODULES.contains(&module.as_str())
                    || (module == "stats" && prpl_stdlib::inference::arity(method).is_some())) =>
            {
                self.errors
                    .push(prpl_diag::native::embedded_hosted_module(module, method));
            }
            _ => {}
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
            prpl_pir::visit::walk_expr(self, expr)
        }
    }
    let mut finder = FloatFinder;
    for f in &module.functions {
        if f.params
            .iter()
            .any(|(_, ty)| matches!(ty, prpl_check::Ty::Float))
            || matches!(f.ret, prpl_check::Ty::Float)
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
/// and run a strict `nm -u` audit confirming zero OS syscalls, libc heap, or thread references.
pub fn compile_embedded_object(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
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
        "-Os",
        "-c",
    ]);
    if let Some(abi) = arch.extra_abi_flag() {
        cmd.arg(abi);
    }
    let out = cmd
        .arg(&c_path)
        .arg("-o")
        .arg(out_obj)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(invoke_embedded_compiler), e))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            prpl_diag::error_text!(embedded_compile),
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let obj_bytes = fs::metadata(out_obj)
        .map_err(|e| format!(prpl_diag::error_text!(stat_object), e))?
        .len();
    let allowed_externs: BTreeSet<&str> = module.externs.iter().map(|e| e.name.as_str()).collect();
    let (undefined_symbols, forbidden_symbols) = audit_zero_syscalls(out_obj, &allowed_externs)?;
    if !forbidden_symbols.is_empty() {
        return Err(format!(
            prpl_diag::error_text!(forbidden_embedded_symbols),
            forbidden_symbols
        ));
    }
    fs::write(&header, EMBEDDED_C_HEADER).map_err(|error| {
        format!(
            prpl_diag::error_text!(write_embedded_header),
            header.display(),
            error
        )
    })?;
    Ok(EmbeddedBuildReport {
        target: arch.zig_target(),
        object_bytes: usize::try_from(obj_bytes).unwrap_or(0),
        slab_bytes: cap,
        forbidden_symbols,
        undefined_symbols,
    })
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
}
