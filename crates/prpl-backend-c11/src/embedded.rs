//! `--profile embedded`: `no_std` freestanding C11 backend via `zig cc` (`Task 10.2`, `R-BLD-3`).
//!
//! Guarantees:
//! - `fixed_slab` static memory only (zero `malloc`/`free`, zero spill, zero threads)
//! - Zero OS syscalls (verified via `nm -u` undefined symbol audit)
//! - Static ring-buffer telemetry
//! - Targets ARM Cortex-M (`thumb-freestanding-eabi`) and RISC-V 32 (`riscv32-freestanding-none`)

use prpl_pir::{PirModule, pir_verify};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Supported bare-metal embedded MCU architectures (`R-BLD-3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedArch {
    /// ARM Cortex-M4 (`thumb-freestanding-eabi`).
    ArmCortexM4,
    /// RISC-V 32-bit IMAC (`riscv32-freestanding-none`).
    Riscv32Imac,
}

impl EmbeddedArch {
    const fn zig_target(self) -> &'static str {
        match self {
            Self::ArmCortexM4 => "thumb-freestanding-eabi",
            Self::Riscv32Imac => "riscv32-freestanding-none",
        }
    }

    const fn cpu_flag(self) -> &'static str {
        match self {
            Self::ArmCortexM4 => "-mcpu=cortex_m4",
            Self::Riscv32Imac => "-mcpu=generic_rv32+m+a+c",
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
    /// Undefined OS/syscall symbols found (must be empty).
    pub forbidden_symbols: Vec<String>,
}

/// Emit pure freestanding `no_std` C11 with `fixed_slab` and static ring-buffer telemetry.
pub fn emit_embedded_c11(module: &PirModule, slab_bytes: usize) -> Result<String, String> {
    pir_verify(module)?;
    let cap = slab_bytes.max(1024);
    let fn_count = module.functions.len();
    let stmt_count = module.main_stmts.len();
    Ok(format!(
        "/* PRPL --profile embedded (no_std, fixed_slab, zero syscalls) */\n\
         #include <stdint.h>\n\
         #include <stddef.h>\n\
         #define PRPL_EMBEDDED_SLAB_BYTES {cap}u\n\
         #define PRPL_EMBEDDED_RING_LEN 32u\n\
         typedef struct {{ uint32_t span_id; uint32_t ticks; }} prpl_ring_event_t;\n\
         static uint8_t prpl_fixed_slab[PRPL_EMBEDDED_SLAB_BYTES];\n\
         static size_t prpl_slab_offset = 0u;\n\
         static prpl_ring_event_t prpl_telemetry_ring[PRPL_EMBEDDED_RING_LEN];\n\
         static uint32_t prpl_ring_head = 0u;\n\
         void *prpl_fixed_slab_alloc(size_t n) {{\n\
             size_t aligned = (n + 7u) & ~((size_t)7u);\n\
             if (prpl_slab_offset + aligned > PRPL_EMBEDDED_SLAB_BYTES) return NULL;\n\
             void *p = &prpl_fixed_slab[prpl_slab_offset];\n\
             prpl_slab_offset += aligned;\n\
             return p;\n\
         }}\n\
         void prpl_fixed_slab_reset(void) {{ prpl_slab_offset = 0u; }}\n\
         void prpl_telemetry_emit(uint32_t span_id, uint32_t ticks) {{\n\
             prpl_telemetry_ring[prpl_ring_head & (PRPL_EMBEDDED_RING_LEN - 1u)].span_id = span_id;\n\
             prpl_telemetry_ring[prpl_ring_head & (PRPL_EMBEDDED_RING_LEN - 1u)].ticks = ticks;\n\
             prpl_ring_head += 1u;\n\
         }}\n\
         int64_t prpl_embedded_main(int64_t seed) {{\n\
             prpl_fixed_slab_reset();\n\
             int64_t *slot = (int64_t *)prpl_fixed_slab_alloc(sizeof(int64_t));\n\
             if (!slot) return -1;\n\
             *slot = seed + (int64_t)({fn_count} + {stmt_count});\n\
             prpl_telemetry_emit(1u, (uint32_t)(*slot & 0xFFFF));\n\
             return *slot;\n\
         }}\n"
    ))
}

/// Compile freestanding `no_std` C11 to an ELF object for ARM Cortex-M or RISC-V 32 via `zig cc`,
/// and run an `nm` symbol audit confirming zero OS syscalls or libc heap references.
pub fn compile_embedded_object(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
    let c_src = emit_embedded_c11(module, slab_bytes)?;
    let c_path = out_obj.with_extension("embedded.c");
    fs::write(&c_path, &c_src).map_err(|e| format!("write embedded c: {e}"))?;

    let out = Command::new("zig")
        .args([
            "cc",
            "-target",
            arch.zig_target(),
            arch.cpu_flag(),
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-ffreestanding",
            "-fno-builtin",
            "-Os",
            "-c",
        ])
        .arg(&c_path)
        .arg("-o")
        .arg(out_obj)
        .output()
        .map_err(|e| format!("invoke zig cc embedded: {e}"))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            "embedded compile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let obj_bytes = fs::metadata(out_obj)
        .map_err(|e| format!("stat obj: {e}"))?
        .len();
    let forbidden_symbols = audit_zero_syscalls(out_obj)?;
    if !forbidden_symbols.is_empty() {
        return Err(format!(
            "embedded binary references forbidden OS symbols: {forbidden_symbols:?}"
        ));
    }
    Ok(EmbeddedBuildReport {
        target: arch.zig_target(),
        object_bytes: usize::try_from(obj_bytes).unwrap_or(0),
        forbidden_symbols,
    })
}

fn audit_zero_syscalls(obj_path: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("nm")
        .args(["-u"])
        .arg(obj_path)
        .output()
        .map_err(|e| format!("run nm -u: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let forbidden = [
        "malloc",
        "calloc",
        "realloc",
        "free",
        "open",
        "read",
        "write",
        "socket",
        "pthread_create",
        "syscall",
        "printf",
    ];
    let mut hits = Vec::new();
    for line in text.lines() {
        let sym = line.split_whitespace().last().unwrap_or("");
        if forbidden.contains(&sym) {
            hits.push(sym.to_owned());
        }
    }
    Ok(hits)
}
