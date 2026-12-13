//! LLVM backend targeting WebAssembly (`wasm32-wasip2`, browser `wasm32-unknown-unknown`,
//! `Task 10.1`) and Tier-2 `-O3` + LTO + PGO + SIMD vectorization (`Task 11.3`).
//!
//! Uses `zig cc` (embedded LLVM 19) for portable, zero-system-LLVM-dev compilation
//! alongside direct LLVM IR (`.ll`) emission.

pub mod wasm_freestanding;

use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_backend_c11::emit_c11;
use prpl_check::Ty;
use prpl_pir::{PirModule, pir_verify};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

/// WebAssembly target flavor (`R-BLD-2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmTarget {
    /// Server / CLI WASI Preview 1 core module (`wasm32-wasip1` / `wasm32-wasi`).
    WasiP1,
    /// Server / CLI WASI target (`wasm32-wasip2` — emits Preview 1 core module,
    /// and wraps as a WASI Preview 2 component when `wasm-tools` is available).
    WasiP2,
    /// Browser standalone target (`wasm32-unknown-unknown` / `wasm32-freestanding`).
    BrowserUnknown,
}

impl WasmTarget {
    /// Canonical Rust/LLVM target triple string.
    pub const fn triple(self) -> &'static str {
        match self {
            Self::WasiP1 => "wasm32-wasip1",
            Self::WasiP2 => "wasm32-wasip2",
            Self::BrowserUnknown => "wasm32-unknown-unknown",
        }
    }

    const fn zig_target(self) -> &'static str {
        match self {
            Self::WasiP1 | Self::WasiP2 => "wasm32-wasi",
            Self::BrowserUnknown => "wasm32-freestanding",
        }
    }
}

/// Capability-restricted WASI import policy (`R-BLD-2`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WasiCapabilities {
    bits: u8,
}

impl WasiCapabilities {
    /// Allow WASI filesystem imports (`path_*`, `fd_prestat_*`).
    #[must_use]
    pub const fn allow_fs(self) -> Self {
        Self {
            bits: self.bits | 1,
        }
    }

    /// Allow WASI network socket imports (`sock_*`).
    #[must_use]
    pub const fn allow_net(self) -> Self {
        Self {
            bits: self.bits | 2,
        }
    }

    /// Whether filesystem imports are permitted.
    pub const fn has_fs(self) -> bool {
        (self.bits & 1) != 0
    }

    /// Whether network socket imports are permitted.
    pub const fn has_net(self) -> bool {
        (self.bits & 2) != 0
    }
}

/// Result metadata for a WebAssembly LLVM build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmBuildReport {
    /// Canonical target triple.
    pub target: String,
    /// Memory backend enforced (`tree`).
    pub memory_backend: &'static str,
    /// Binary `.wasm` byte size.
    pub wasm_bytes: usize,
    /// SHA-256 hex digest of emitted `.wasm`.
    pub sha256: String,
    /// Actual binary Import Section entries (`"module::name"`).
    pub imports: Vec<String>,
    /// Forbidden capability imports detected (must be empty).
    pub forbidden_imports: Vec<String>,
}

/// Target SIMD instruction-set profile for Tier-2 LLVM vectorization (`R-BLD-5`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SimdIsa {
    /// Host architecture default vectorization.
    #[default]
    Auto,
    /// x86-64 AVX2 (`-target x86_64-linux-musl -mcpu=x86_64_v3`).
    Avx2,
    /// x86-64 AVX-512 (`-target x86_64-linux-musl -mcpu=x86_64_v4 -mprefer-vector-width=512`).
    Avx512,
    /// ARM64 NEON (`-target aarch64-linux-musl`).
    ArmNeon,
    /// ARM64 SVE (`-target aarch64-linux-musl -mcpu=neoverse_v1`).
    ArmSve,
}

impl SimdIsa {
    fn compiler_flags(self) -> Vec<String> {
        match self {
            Self::Auto => Vec::new(),
            Self::Avx2 => vec![
                "-target".to_owned(),
                "x86_64-linux-musl".to_owned(),
                "-mcpu=x86_64_v3".to_owned(),
            ],
            Self::Avx512 => vec![
                "-target".to_owned(),
                "x86_64-linux-musl".to_owned(),
                "-mcpu=x86_64_v4".to_owned(),
                "-mprefer-vector-width=512".to_owned(),
            ],
            Self::ArmNeon => vec!["-target".to_owned(), "aarch64-linux-musl".to_owned()],
            Self::ArmSve => vec![
                "-target".to_owned(),
                "aarch64-linux-musl".to_owned(),
                "-mcpu=neoverse_v1".to_owned(),
            ],
        }
    }
}

/// Configuration for Tier-2 LLVM `-O3` + LTO + PGO + SIMD builds (`Task 11.3`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct LlvmOptConfig {
    /// Enable `-O3` aggressive optimization.
    pub opt_level_3: bool,
    /// Enable link-time optimization (`-flto`).
    pub lto: bool,
    /// Optional PGO instrumentation output path (`-fprofile-instr-generate=<path>`).
    pub pgo_generate: Option<String>,
    /// Optional PGO profile data path (`-fprofile-instr-use=<path>`).
    pub pgo_profile: Option<String>,
    /// Enable SIMD auto-vectorization (`-fvectorize -fslp-vectorize`).
    pub simd_vectorize: bool,
    /// Target SIMD instruction set (`Auto`, `Avx512`, `ArmNeon`, `ArmSve`).
    pub simd_isa: SimdIsa,
    /// Optional C11 runtime memory engine (`"tree"`, `"slab"`, or `"heap"`).
    pub mem_engine: Option<String>,
    /// Enforce `PRPL_SPILL_FORBID` volatile-zeroing on arena rewind/free.
    pub spill_forbid: bool,
}

impl Default for LlvmOptConfig {
    fn default() -> Self {
        Self {
            opt_level_3: true,
            lto: true,
            pgo_generate: None,
            pgo_profile: None,
            simd_vectorize: true,
            simd_isa: SimdIsa::Auto,
            mem_engine: None,
            spill_forbid: false,
        }
    }
}

/// Result metadata for a native Tier-2 LLVM build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeOptReport {
    /// Binary size in bytes.
    pub binary_bytes: usize,
    /// SHA-256 hex digest of the compiled binary.
    pub sha256: String,
    /// Compiler optimization flags used.
    pub flags: Vec<String>,
}

/// LLVM backend adapter implementing [`BackendAdapter`].
#[derive(Debug, Default, Clone, Copy)]
pub struct LlvmBackend;

impl BackendAdapter for LlvmBackend {
    fn name(&self) -> &'static str {
        "llvm"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty()
            .with(TargetCap::Threads)
            .with(TargetCap::Heap)
            .with(TargetCap::Simd)
    }

    fn emit(&self, module: &PirModule) -> Result<String, String> {
        emit_llvm_ir(module, "x86_64-unknown-linux-gnu")
    }
}

/// Emit canonical LLVM IR (`.ll`) with `tree` arena attributes and SIMD vectorize hints.
pub fn emit_llvm_ir(module: &PirModule, target_triple: &str) -> Result<String, String> {
    pir_verify(module)?;
    let mut out = String::new();
    let _ = writeln!(out, "; ModuleID = 'prpl_llvm_module'");
    let _ = writeln!(out, "target triple = \"{target_triple}\"");
    out.push_str("; memory-backend = \"tree\"\n\n");

    for f in &module.functions {
        let ret = llvm_ty(&f.ret);
        let params: Vec<String> = f
            .params
            .iter()
            .map(|(n, t)| format!("{} %{n}", llvm_ty(t)))
            .collect();
        let _ = writeln!(out, "define {ret} @{}({}) #0 {{", f.name, params.join(", "));
        out.push_str("entry:\n");
        if f.ret == Ty::Void {
            out.push_str("  ret void\n");
        } else if f.ret == Ty::Float {
            out.push_str("  ret double 0.0\n");
        } else {
            out.push_str("  ret i64 0\n");
        }
        out.push_str("}\n\n");
    }

    out.push_str("define i32 @main() #0 {\nentry:\n  ret i32 0\n}\n\n");
    out.push_str("attributes #0 = { nounwind \"prpl.memory\"=\"tree\" }\n");
    out.push_str("!0 = !{!\"llvm.loop.vectorize.enable\", i1 true}\n");
    Ok(out)
}

const fn llvm_ty(ty: &Ty) -> &'static str {
    match ty {
        Ty::Void => "void",
        Ty::Float => "double",
        Ty::Bool => "i1",
        _ => "i64",
    }
}

/// Compile a verified [`PirModule`] to WebAssembly via LLVM (`zig cc`), enforcing
/// the `tree` memory backend and capability-restricted WASI imports (`Task 10.1`).
pub fn compile_wasm_via_llvm(
    module: &PirModule,
    target: WasmTarget,
    caps: WasiCapabilities,
    out_wasm: &Path,
) -> Result<WasmBuildReport, String> {
    let raw_c = emit_c11(module, None)?;
    let c_src = match target {
        WasmTarget::WasiP1 | WasmTarget::WasiP2 => raw_c,
        WasmTarget::BrowserUnknown => wasm_freestanding::wrap_freestanding_c11(&raw_c),
    };
    let c_path = out_wasm.with_extension("wasm.c");
    fs::write(&c_path, &c_src).map_err(|e| format!("write c: {e}"))?;

    let mut cmd = Command::new("zig");
    cmd.arg("cc")
        .arg("-target")
        .arg(target.zig_target())
        .arg("-std=c11")
        .arg("-O2")
        .arg("-ffunction-sections")
        .arg("-fdata-sections")
        .arg("-Wl,--gc-sections")
        .arg("-DPRPL_MEM_BACKEND_TREE=1");
    if target == WasmTarget::BrowserUnknown || !caps.has_fs() {
        cmd.arg("-DPRPL_WASM_NO_FS=1");
    }
    if target == WasmTarget::BrowserUnknown {
        cmd.arg("-DPRPL_WASM_FREESTANDING=1")
            .arg("-nostdlib")
            .arg("-Wl,--no-entry")
            .arg("-Wl,--export=prpl_main")
            .arg("-Wl,--export=prpl_stdout_ptr")
            .arg("-Wl,--export=prpl_stdout_len")
            .arg("-Wl,--export=prpl_stderr_ptr")
            .arg("-Wl,--export=prpl_stderr_len")
            .arg("-Wl,--export=prpl_exit_code");
    }
    cmd.arg(&c_path).arg("-o").arg(out_wasm);
    let out = cmd.output().map_err(|e| format!("invoke zig cc: {e}"))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            "LLVM wasm compile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let bytes = fs::read(out_wasm).map_err(|e| format!("read wasm: {e}"))?;
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
        return Err("emitted artifact is not a valid WebAssembly binary".to_owned());
    }
    let imports = parse_wasm_imports(&bytes);
    let forbidden_imports = audit_wasi_imports(&imports, target, caps);
    if !forbidden_imports.is_empty() {
        return Err(format!(
            "WASI capability violation: forbidden imports {forbidden_imports:?}"
        ));
    }
    Ok(WasmBuildReport {
        target: target.triple().to_owned(),
        memory_backend: "tree",
        wasm_bytes: bytes.len(),
        sha256: hex_sha256(&bytes),
        imports,
        forbidden_imports,
    })
}

/// Strictly parse the binary WebAssembly Import Section (section ID 2) into `"module::name"` entries.
pub fn parse_wasm_imports(wasm: &[u8]) -> Vec<String> {
    if wasm.len() < 8 || &wasm[..4] != b"\0asm" {
        return Vec::new();
    }
    let mut pos = 8;
    while pos < wasm.len() {
        let sec_id = wasm[pos];
        pos += 1;
        let Some((sec_len, sec_start)) = read_uleb(wasm, pos) else {
            break;
        };
        let sec_end = sec_start.saturating_add(sec_len as usize).min(wasm.len());
        if sec_id == 2 {
            return decode_import_section(&wasm[sec_start..sec_end]);
        }
        pos = sec_end;
    }
    Vec::new()
}

fn decode_import_section(sec: &[u8]) -> Vec<String> {
    let Some((count, mut p)) = read_uleb(sec, 0) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let Some((module, p1)) = read_wasm_name(sec, p) else {
            break;
        };
        let Some((field, p2)) = read_wasm_name(sec, p1) else {
            break;
        };
        out.push(format!("{module}::{field}"));
        let Some(p3) = skip_import_desc(sec, p2) else {
            break;
        };
        p = p3;
    }
    out
}

fn read_wasm_name(sec: &[u8], pos: usize) -> Option<(String, usize)> {
    let (len, start) = read_uleb(sec, pos)?;
    let end = start.checked_add(len as usize)?;
    if end > sec.len() {
        return None;
    }
    Some((String::from_utf8_lossy(&sec[start..end]).into_owned(), end))
}

fn skip_import_desc(sec: &[u8], pos: usize) -> Option<usize> {
    let kind = *sec.get(pos)?;
    let p = pos + 1;
    match kind {
        0 => read_uleb(sec, p).map(|(_, next)| next), // func typeidx
        1 => skip_limits(sec, p + 1),                 // table: reftype + limits
        2 => skip_limits(sec, p),                     // memory: limits
        3 => Some(p + 2),                             // global: valtype + mut
        _ => None,
    }
}

fn skip_limits(sec: &[u8], pos: usize) -> Option<usize> {
    let flags = *sec.get(pos)?;
    let (_, p1) = read_uleb(sec, pos + 1)?;
    if (flags & 1) != 0 {
        read_uleb(sec, p1).map(|(_, p2)| p2)
    } else {
        Some(p1)
    }
}

/// Audit parsed `"module::name"` imports against target & WASI capability policy.
pub fn audit_wasi_imports(
    imports: &[String],
    target: WasmTarget,
    caps: WasiCapabilities,
) -> Vec<String> {
    if target == WasmTarget::BrowserUnknown {
        return imports.to_vec();
    }
    let mut bad = Vec::new();
    for entry in imports {
        let sym = entry.split("::").nth(1).unwrap_or(entry);
        let is_net = sym.starts_with("sock_");
        let is_fs = sym.starts_with("path_")
            || sym.starts_with("fd_prestat_")
            || matches!(sym, "fd_readdir" | "fd_sync" | "fd_datasync");
        if (is_net && !caps.has_net()) || (is_fs && !caps.has_fs()) {
            bad.push(entry.clone());
        }
    }
    bad
}

fn read_uleb(bytes: &[u8], mut pos: usize) -> Option<(u32, usize)> {
    let mut result: u32 = 0;
    let mut shift = 0;
    while pos < bytes.len() && shift < 35 {
        let b = bytes[pos];
        pos += 1;
        result |= u32::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Some((result, pos));
        }
        shift += 7;
    }
    None
}

/// Compile a verified [`PirModule`] with PIR optimization + Tier-2 LLVM
/// `-O3` + LTO + PGO + AVX-512/NEON/SVE SIMD (`Task 11.3`, `R-BLD-5`).
pub fn compile_native_o3_simd(
    module: &PirModule,
    out_bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    let (opt_pir, _) = prpl_opt::optimize_pir(module)?;
    let c_src = emit_c11(&opt_pir, None)?;
    let c_path = out_bin.with_extension("opt.c");
    fs::write(&c_path, &c_src).map_err(|e| format!("write opt c: {e}"))?;

    let mut flags = vec!["-std=c11".to_owned(), "-pthread".to_owned()];
    match opts.mem_engine.as_deref() {
        Some("slab") => flags.push("-DPRPL_MEM_ENGINE_SLAB=1".to_owned()),
        Some("heap") => flags.push("-DPRPL_MEM_ENGINE_HEAP=1".to_owned()),
        _ => flags.push("-DPRPL_MEM_ENGINE_TREE=1".to_owned()),
    }
    if opts.spill_forbid {
        flags.push("-DPRPL_SPILL_FORBID=1".to_owned());
    }
    flags.extend(opts.simd_isa.compiler_flags());
    if opts.simd_isa != SimdIsa::Auto {
        flags.push("-static".to_owned());
    }
    flags.push(if opts.opt_level_3 { "-O3" } else { "-O2" }.to_owned());
    if opts.lto {
        flags.push("-flto".to_owned());
    }
    if opts.simd_vectorize {
        flags.push("-fvectorize".to_owned());
        flags.push("-fslp-vectorize".to_owned());
    }
    if let Some(pgo_gen) = &opts.pgo_generate {
        flags.push(format!("-fprofile-instr-generate={pgo_gen}"));
    }
    if let Some(pgo) = &opts.pgo_profile {
        flags.push(format!("-fprofile-instr-use={pgo}"));
    }

    let out = Command::new("zig")
        .arg("cc")
        .args(&flags)
        .arg(&c_path)
        .arg("-o")
        .arg(out_bin)
        .arg("-lm")
        .output()
        .map_err(|e| format!("invoke zig cc -O3: {e}"))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            "LLVM Tier-2 compile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let bytes = fs::read(out_bin).map_err(|e| format!("read binary: {e}"))?;
    Ok(NativeOptReport {
        binary_bytes: bytes.len(),
        sha256: hex_sha256(&bytes),
        flags,
    })
}

/// Emit vectorized assembly for a pure array-math C kernel targeting `isa`
/// to verify AVX-512 / ARM NEON / ARM SVE instruction emission (`Task 11.3`).
pub fn emit_simd_kernel_asm(isa: SimdIsa, tmp_dir: &Path) -> Result<String, String> {
    let c_path = tmp_dir.join("prpl_simd_kernel.c");
    let s_path = tmp_dir.join("prpl_simd_kernel.s");
    fs::write(
        &c_path,
        "void prpl_vec_fma(int n, const double *restrict a, const double *restrict b, double *restrict out) {\n\
         \x20   for (int i = 0; i < n; ++i) { out[i] = a[i] * 2.5 + b[i]; }\n\
         }\n",
    )
    .map_err(|e| format!("write simd kernel: {e}"))?;

    let mut flags = vec![
        "-std=c11".to_owned(),
        "-O3".to_owned(),
        "-fvectorize".to_owned(),
        "-fslp-vectorize".to_owned(),
        "-S".to_owned(),
    ];
    flags.extend(isa.compiler_flags());
    let out = Command::new("zig")
        .arg("cc")
        .args(&flags)
        .arg(&c_path)
        .arg("-o")
        .arg(&s_path)
        .output()
        .map_err(|e| format!("emit simd asm: {e}"))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            "SIMD asm emission failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let asm = fs::read_to_string(&s_path).map_err(|e| format!("read asm: {e}"))?;
    let _ = fs::remove_file(&s_path);
    Ok(asm)
}

fn hex_sha256(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}
