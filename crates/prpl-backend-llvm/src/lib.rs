//! LLVM backend targeting WebAssembly (`wasm32-wasip2`, browser `wasm32-unknown-unknown`,
//! `Task 10.1`) and Tier-2 `-O3` + LTO + PGO + SIMD vectorization (`Task 11.3`).
//!
//! Uses `zig cc` (embedded LLVM 19) for portable, zero-system-LLVM-dev compilation
//! alongside direct LLVM IR (`.ll`) emission.

mod artifact;
mod imports;
pub mod ir_emit;
pub mod wasm_freestanding;

pub use imports::parse_wasm_imports;
pub use ir_emit::{
    can_emit_llvm_fn, emit_executable_llvm_ir, emit_typed_llvm_ir, emit_typed_llvm_ir_with_ledger,
    emit_typed_llvm_ir_with_pco,
};

use prpl_backend::toolchain;
use prpl_backend::{BackendAdapter, TargetCap, TargetCapabilities};
use prpl_backend_c11::emit_c11;
use prpl_pir::{PirModule, pir_verify};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

/// WebAssembly target flavor (`R-BLD-2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmTarget {
    /// Server / CLI WASI Preview 1 core module (`wasm32-wasip1` / `wasm32-wasi`).
    WasiP1,
    /// Validated WASI Preview 2 command component containing the audited core module.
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
    /// Audited core imports (`"module::name"`) before any Preview 2 adaptation.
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

/// Emit canonical LLVM IR (`.ll`) with `tree` arena attributes, PCO certificates, and SIMD hints.
pub fn emit_llvm_ir(module: &PirModule, target_triple: &str) -> Result<String, String> {
    Ok(emit_llvm_ir_with_pco(module, target_triple)?.0)
}

/// Emit canonical LLVM IR (`.ll`) together with the verified [`prpl_opt::PcoLedger`].
pub fn emit_llvm_ir_with_pco(
    module: &PirModule,
    target_triple: &str,
) -> Result<(String, prpl_opt::PcoLedger), String> {
    pir_verify(module)?;
    let (mut out, ledger) = ir_emit::emit_typed_llvm_ir_with_pco(module, Some(target_triple));
    out.push_str("; memory-backend = \"tree\"\n");
    out.push_str("!0 = !{!\"llvm.loop.vectorize.enable\", i1 true}\n");
    Ok((out, ledger))
}

/// Emit canonical LLVM IR (`.ll`) strictly gated by an explicit [`prpl_opt::PcoLedger`].
pub fn emit_llvm_ir_with_ledger(
    module: &PirModule,
    target_triple: &str,
    ledger: &prpl_opt::PcoLedger,
) -> Result<String, String> {
    pir_verify(module)?;
    let mut out = ir_emit::emit_typed_llvm_ir_with_ledger(module, Some(target_triple), ledger);
    out.push_str("; memory-backend = \"tree\"\n");
    out.push_str("!0 = !{!\"llvm.loop.vectorize.enable\", i1 true}\n");
    Ok(out)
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
    artifact::build(out_wasm, |c_path, out_wasm| {
        fs::write(c_path, &c_src)
            .map_err(|e| format!(prpl_diag::error_text!(write_c_source), e))?;

        let mut cmd = toolchain::command("zig")
            .map_err(|e| format!(prpl_diag::error_text!(invoke_zig), e))?;
        cmd.arg("cc")
            .arg("-target")
            .arg(target.zig_target())
            .arg("-std=c11")
            .arg("-Os")
            .arg("-ffp-contract=off")
            .arg("-ffunction-sections")
            .arg("-fdata-sections")
            .arg("-Wl,--gc-sections")
            .arg("-Wl,--strip-all")
            .args(reproducible_path_flags(
                c_path.parent().unwrap_or_else(|| Path::new(".")),
            ))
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
        cmd.arg(c_path).arg("-o").arg(out_wasm);
        let out = cmd
            .output()
            .map_err(|e| format!(prpl_diag::error_text!(invoke_zig), e))?;
        if !out.status.success() {
            return Err(format!(
                prpl_diag::error_text!(llvm_wasm_compile),
                String::from_utf8_lossy(&out.stderr)
            ));
        }

        let bytes =
            fs::read(out_wasm).map_err(|e| format!(prpl_diag::error_text!(read_wasm), e))?;
        let imports = parse_wasm_imports(&bytes)?;
        let forbidden_imports = audit_wasi_imports(&imports, target, caps);
        if !forbidden_imports.is_empty() {
            return Err(format!(
                prpl_diag::error_text!(wasi_forbidden_imports),
                forbidden_imports
            ));
        }
        wasm_report(target, out_wasm, bytes, imports, forbidden_imports)
    })
}

fn wasm_report(
    target: WasmTarget,
    out_wasm: &Path,
    bytes: Vec<u8>,
    imports: Vec<String>,
    forbidden_imports: Vec<String>,
) -> Result<WasmBuildReport, String> {
    let bytes = finalize_wasm(target, out_wasm, bytes)?;
    Ok(WasmBuildReport {
        target: target.triple().to_owned(),
        memory_backend: "tree",
        wasm_bytes: bytes.len(),
        sha256: hex_sha256(&bytes),
        imports,
        forbidden_imports,
    })
}

fn finalize_wasm(target: WasmTarget, out_wasm: &Path, core: Vec<u8>) -> Result<Vec<u8>, String> {
    if target != WasmTarget::WasiP2 {
        return Ok(core);
    }
    let component = imports::command_component(&core)?;
    fs::write(out_wasm, &component)
        .map_err(|e| format!(prpl_diag::error_text!(install_llvm_output), e))?;
    Ok(component)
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

impl LlvmOptConfig {
    fn add_release_flags(&self, flags: &mut Vec<String>, host_os: &str) {
        let static_musl = self.simd_isa != SimdIsa::Auto;
        if !self.opt_level_3 || self.pgo_generate.is_some() || !(host_os == "linux" || static_musl)
        {
            return;
        }
        flags.extend([
            "-g0".to_owned(),
            "-ffunction-sections".to_owned(),
            "-fdata-sections".to_owned(),
            "-Wl,--gc-sections".to_owned(),
            "-Wl,-s".to_owned(),
        ]);
        if static_musl && self.pgo_profile.is_none() {
            flags.extend([
                "-fno-asynchronous-unwind-tables".to_owned(),
                "-fno-unwind-tables".to_owned(),
            ]);
        }
    }

    fn add_hardening_flags(&self, flags: &mut Vec<String>, host_os: &str) {
        if host_os != "linux" {
            return;
        }
        flags.extend([
            "-fstack-protector-strong".to_owned(),
            "-ftrivial-auto-var-init=zero".to_owned(),
            "-fstack-clash-protection".to_owned(),
            "-Wl,-z,relro,-z,now".to_owned(),
            "-Wl,-z,noexecstack".to_owned(),
            "-Wl,--build-id=none".to_owned(),
        ]);
        if self.simd_isa == SimdIsa::Auto {
            flags.extend(["-fPIE".to_owned(), "-pie".to_owned()]);
        }
    }

    /// Compiler flags used for the native binary and its isolated benchmark kernels.
    pub fn native_flags(&self) -> Vec<String> {
        self.native_flags_for_units(false)
    }

    /// Compiler flags tuned for single-TU (`multi_tu == false`) or sharded multi-TU builds.
    ///
    /// When `self.lto` is enabled, single-TU builds skip monolithic `-flto` (all code is already
    /// in one translation unit) and multi-TU builds pass parallel `-flto=thin` for cross-TU
    /// inlining without monolithic LTO latency (`Task 5.3`).
    #[must_use]
    pub fn native_flags_for_units(&self, multi_tu: bool) -> Vec<String> {
        let mut flags = vec![
            "-std=c11".to_owned(),
            "-ffp-contract=off".to_owned(),
            "-pthread".to_owned(),
        ];
        match self.mem_engine.as_deref() {
            Some("slab" | "fixed_slab") => flags.push("-DPRPL_MEM_ENGINE_SLAB=1".to_owned()),
            Some("heap") => flags.push("-DPRPL_MEM_ENGINE_HEAP=1".to_owned()),
            _ => flags.push("-DPRPL_MEM_ENGINE_TREE=1".to_owned()),
        }
        if self.spill_forbid {
            flags.push("-DPRPL_SPILL_FORBID=1".to_owned());
        }
        flags.extend(self.simd_isa.compiler_flags());
        if self.simd_isa != SimdIsa::Auto {
            flags.push("-static".to_owned());
        }
        flags.push(if self.opt_level_3 { "-O3" } else { "-O2" }.to_owned());
        self.add_hardening_flags(&mut flags, std::env::consts::OS);
        self.add_release_flags(&mut flags, std::env::consts::OS);
        if self.lto {
            flags.push(if multi_tu { "-flto=thin" } else { "-flto" }.to_owned());
        }
        if self.simd_vectorize {
            flags.push("-fvectorize".to_owned());
            flags.push("-fslp-vectorize".to_owned());
        }
        if let Some(pgo_gen) = &self.pgo_generate {
            flags.push(format!("-fprofile-instr-generate={pgo_gen}"));
        }
        if let Some(pgo) = &self.pgo_profile {
            flags.push(format!("-fprofile-instr-use={pgo}"));
        }
        flags
    }
}

/// Compile a verified [`PirModule`] directly via LLVM IR (`.ll`) linked against
/// precompiled `rt_archive` (`libprpl_rt.a`), eliminating the C11 text round-trip (`Task 5.8`).
pub fn compile_direct_ll_to_binary(
    module: &PirModule,
    rt_archive: &Path,
    out_bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    if !rt_archive.is_file() {
        return Err(format!(
            prpl_diag::error_text!(rt_linker_failed),
            "llvm-direct-ll",
            rt_archive.display()
        ));
    }
    let (opt_pir, _) = prpl_opt::optimize_pir(module)?;
    let ll_ir = ir_emit::emit_executable_llvm_ir(&opt_pir, None)?;
    let parent = prpl_backend_c11::cas_cache::output_directory(out_bin);
    fs::create_dir_all(parent)
        .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;
    let work = artifact::scratch(parent)?;
    let ll_path = work.path().join("module.ll");
    let obj_path = work.path().join("module.o");
    fs::write(&ll_path, &ll_ir)
        .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;

    let opt_flag = if opts.opt_level_3 { "-O3" } else { "-O2" };
    let mut compile_flags = vec![
        "-c".to_owned(),
        opt_flag.to_owned(),
        "-fno-math-errno".to_owned(),
        "-Wno-override-module".to_owned(),
        "-fPIC".to_owned(),
    ];
    if opts.simd_vectorize {
        compile_flags.push("-fvectorize".to_owned());
        compile_flags.push("-fslp-vectorize".to_owned());
    }
    let compile_out = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?
        .arg("cc")
        .args(&compile_flags)
        .args(reproducible_path_flags(work.path()))
        .arg(&ll_path)
        .arg("-o")
        .arg(&obj_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?;
    if !compile_out.status.success() {
        return Err(format!(
            prpl_diag::error_text!(llvm_compile),
            String::from_utf8_lossy(&compile_out.stderr)
        ));
    }

    let _ = prpl_backend_c11::rt_archive::link_cranelift_object(&obj_path, rt_archive, out_bin)?;
    let bytes = fs::read(out_bin).map_err(|e| format!(prpl_diag::error_text!(read_binary), e))?;
    Ok(NativeOptReport {
        binary_bytes: bytes.len(),
        sha256: hex_sha256(&bytes),
        flags: compile_flags,
    })
}

/// Compile a verified [`PirModule`] with PIR optimization + Tier-2 LLVM
/// `-O3` + `ThinLTO` + PGO + AVX-512/NEON/SVE SIMD (`Task 11.3`, `R-BLD-5`).
pub fn compile_native_o3_simd(
    module: &PirModule,
    out_bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    let (opt_pir, _) = prpl_opt::optimize_pir(module)?;
    let ledger = prpl_opt::certify_module(&opt_pir);
    if ledger
        .certificates
        .iter()
        .any(|c| c.selected && c.evidence != prpl_opt::OptEvidence::Proved)
    {
        return Err(prpl_diag::error_text!(pco_soundness_invariant).to_owned());
    }
    let units = prpl_backend_c11::emit_native_units(&opt_pir)?;
    compile_native_units(&units, out_bin, opts)
}

/// Compile sharded native translation units (`entry` + cached `runtime` + `functions`)
/// in parallel with per-TU object caching and `ThinLTO` linking.
pub fn compile_native_units(
    units: &prpl_backend_c11::NativeUnits,
    out_bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    if units.runtime.is_empty() && units.functions.is_empty() {
        return compile_native_source(&units.entry, out_bin, opts);
    }
    let flags = opts.native_flags_for_units(true);
    let cflags: Vec<String> = flags
        .iter()
        .filter(|f| !f.starts_with("-Wl,") && f.as_str() != "-static")
        .cloned()
        .collect();
    let zig_prog = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?
        .get_program()
        .to_owned();
    let target_tag = match opts.simd_isa {
        SimdIsa::Auto => std::env::consts::ARCH,
        SimdIsa::Avx2 => "x86_64-linux-musl-avx2",
        SimdIsa::Avx512 => "x86_64-linux-musl-avx512",
        SimdIsa::ArmNeon => "aarch64-linux-musl-neon",
        SimdIsa::ArmSve => "aarch64-linux-musl-sve",
    };
    let use_cache = opts.pgo_generate.is_none() && opts.pgo_profile.is_none();
    let parent = prpl_backend_c11::cas_cache::output_directory(out_bin);
    fs::create_dir_all(parent)
        .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;
    let work = artifact::scratch(parent)?;

    let all_tus: Vec<(&str, &str)> = std::iter::once(("entry", units.entry.as_str()))
        .chain(units.runtime.iter().map(|(n, b)| (n.as_str(), b.as_str())))
        .chain(
            units
                .functions
                .iter()
                .map(|(n, b)| (n.as_str(), b.as_str())),
        )
        .collect();
    let objects = compile_tu_objects(
        &zig_prog,
        work.path(),
        &cflags,
        target_tag,
        use_cache,
        &all_tus,
    )?;
    link_tu_objects(&zig_prog, &objects, &flags, out_bin, use_cache)
}

fn link_tu_objects(
    zig_prog: &std::ffi::OsStr,
    objects: &[(String, std::path::PathBuf)],
    flags: &[String],
    out_bin: &Path,
    use_cache: bool,
) -> Result<NativeOptReport, String> {
    let mut link_hasher = Sha256::new();
    link_hasher.update(b"prpl-llvm-units-link-v1");
    for flag in flags {
        link_hasher.update(flag.as_bytes());
        link_hasher.update([0]);
    }
    let mut obj_paths = Vec::with_capacity(objects.len());
    for (key, path) in objects {
        link_hasher.update(key.as_bytes());
        obj_paths.push(path);
    }
    let link_key = format!("{:x}", link_hasher.finalize());
    if use_cache
        && prpl_backend_c11::cas_cache::try_restore_cached_binary(&link_key, out_bin)
        && let Ok(bytes) = fs::read(out_bin)
    {
        return Ok(NativeOptReport {
            binary_bytes: bytes.len(),
            sha256: hex_sha256(&bytes),
            flags: flags.to_vec(),
        });
    }

    let report = artifact::build(out_bin, |_, staged_bin| {
        let out = std::process::Command::new(zig_prog)
            .arg("cc")
            .args(flags)
            .args(&obj_paths)
            .arg("-o")
            .arg(staged_bin)
            .arg("-lm")
            .output()
            .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?;
        if !out.status.success() {
            return Err(format!(
                prpl_diag::error_text!(llvm_compile),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let bytes =
            fs::read(staged_bin).map_err(|e| format!(prpl_diag::error_text!(read_binary), e))?;
        Ok(NativeOptReport {
            binary_bytes: bytes.len(),
            sha256: hex_sha256(&bytes),
            flags: flags.to_vec(),
        })
    })?;
    if use_cache {
        prpl_backend_c11::cas_cache::store_cached_binary(&link_key, out_bin);
    }
    Ok(report)
}

fn compile_tu_objects(
    zig_prog: &std::ffi::OsStr,
    work_dir: &Path,
    cflags: &[String],
    target_tag: &str,
    use_cache: bool,
    all_tus: &[(&str, &str)],
) -> Result<Vec<(String, std::path::PathBuf)>, String> {
    let path_flags = reproducible_path_flags(work_dir);
    let compile_one = |idx: usize, body: &str| -> Result<(String, std::path::PathBuf), String> {
        let key = prpl_backend_c11::cas_cache::object::object_key(
            body,
            "",
            cflags,
            target_tag,
            Path::new(zig_prog),
        )
        .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;
        let obj_path = work_dir.join(format!("{idx}.o"));
        let hit = use_cache && prpl_backend_c11::cas_cache::object::restore_object(&key, &obj_path);
        if !hit {
            let c_path = work_dir.join(format!("{idx}.c"));
            fs::write(&c_path, body)
                .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;
            let out = std::process::Command::new(zig_prog)
                .arg("cc")
                .args(cflags)
                .args(&path_flags)
                .arg("-c")
                .arg(&c_path)
                .arg("-o")
                .arg(&obj_path)
                .output()
                .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?;
            if !out.status.success() {
                return Err(format!(
                    prpl_diag::error_text!(llvm_compile),
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            if use_cache {
                let _ = prpl_backend_c11::cas_cache::object::store_object(&key, &obj_path);
            }
        }
        Ok((key, obj_path))
    };

    std::thread::scope(|scope| {
        let handles: Vec<_> = all_tus
            .iter()
            .enumerate()
            .map(|(idx, &(_, body))| {
                std::thread::Builder::new().spawn_scoped(scope, move || compile_one(idx, body))
            })
            .collect();
        let mut results = Vec::with_capacity(handles.len());
        for (idx, handle) in handles.into_iter().enumerate() {
            let res = match handle {
                Ok(t) => t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
                Err(_) => compile_one(idx, all_tus[idx].1),
            };
            results.push(res?);
        }
        Ok(results)
    })
}

/// Compile the already optimized and policy-configured runtime emitted by the CLI.
pub fn compile_native_source(
    c_src: &str,
    out_bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    let flags = opts.native_flags();
    let mut compiler = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?;
    // PGO profiles are external inputs whose contents can change at the same path.
    let cache_key = if opts.pgo_generate.is_none() && opts.pgo_profile.is_none() {
        prpl_backend_c11::cas_cache::llvm_key(c_src, &flags, Path::new(compiler.get_program()))
    } else {
        None
    };
    if let Some(key) = &cache_key
        && prpl_backend_c11::cas_cache::try_restore_cached_binary(key, out_bin)
        && let Ok(bytes) = fs::read(out_bin)
    {
        return Ok(NativeOptReport {
            binary_bytes: bytes.len(),
            sha256: hex_sha256(&bytes),
            flags,
        });
    }
    let report = artifact::build(out_bin, |c_path, out_bin| {
        fs::write(c_path, c_src)
            .map_err(|e| format!(prpl_diag::error_text!(write_optimized_source), e))?;

        let out = compiler
            .arg("cc")
            .args(&flags)
            .args(reproducible_path_flags(
                c_path.parent().unwrap_or_else(|| Path::new(".")),
            ))
            .arg(c_path)
            .arg("-o")
            .arg(out_bin)
            .arg("-lm")
            .output()
            .map_err(|e| format!(prpl_diag::error_text!(invoke_optimizing_compiler), e))?;
        if !out.status.success() {
            return Err(format!(
                prpl_diag::error_text!(llvm_compile),
                String::from_utf8_lossy(&out.stderr)
            ));
        }

        let bytes =
            fs::read(out_bin).map_err(|e| format!(prpl_diag::error_text!(read_binary), e))?;
        Ok(NativeOptReport {
            binary_bytes: bytes.len(),
            sha256: hex_sha256(&bytes),
            flags: flags.clone(),
        })
    })?;
    if let Some(key) = &cache_key {
        prpl_backend_c11::cas_cache::store_cached_binary(key, out_bin);
    }
    Ok(report)
}

/// Emit vectorized assembly for a pure array-math C kernel targeting `isa`
/// to verify AVX-512 / ARM NEON / ARM SVE instruction emission (`Task 11.3`).
pub fn emit_simd_kernel_asm(isa: SimdIsa, tmp_dir: &Path) -> Result<String, String> {
    let scratch = artifact::scratch(tmp_dir)?;
    let tmp_dir = scratch.path();
    let c_path = tmp_dir.join("prpl_simd_kernel.c");
    let s_path = tmp_dir.join("prpl_simd_kernel.s");
    fs::write(
        &c_path,
        "void prpl_vec_fma(int n, const double *restrict a, const double *restrict b, double *restrict out) {\n\
         \x20   for (int i = 0; i < n; ++i) { out[i] = a[i] * 2.5 + b[i]; }\n\
         }\n",
    )
    .map_err(|e| format!(prpl_diag::error_text!(write_simd_kernel), e))?;

    let mut flags = vec![
        "-std=c11".to_owned(),
        "-O3".to_owned(),
        "-fvectorize".to_owned(),
        "-fslp-vectorize".to_owned(),
        "-S".to_owned(),
    ];
    flags.extend(isa.compiler_flags());
    let out = toolchain::command("zig")
        .map_err(|e| format!(prpl_diag::error_text!(emit_simd_assembly), e))?
        .arg("cc")
        .args(&flags)
        .args(reproducible_path_flags(tmp_dir))
        .arg(&c_path)
        .arg("-o")
        .arg(&s_path)
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(emit_simd_assembly), e))?;
    if !out.status.success() {
        return Err(format!(
            prpl_diag::error_text!(simd_emit_failure),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let asm = fs::read_to_string(&s_path)
        .map_err(|e| format!(prpl_diag::error_text!(read_assembly), e))?;
    Ok(asm)
}

fn reproducible_path_flags(work_dir: &Path) -> Vec<String> {
    let mut flags = Vec::with_capacity(5);
    flags.push(format!(
        "-ffile-prefix-map={}=/prpl-build",
        work_dir.display()
    ));
    flags.push(format!(
        "-fdebug-prefix-map={}=/prpl-build",
        work_dir.display()
    ));
    if let Ok(canon) = work_dir.canonicalize()
        && canon != work_dir
    {
        flags.push(format!("-ffile-prefix-map={}=/prpl-build", canon.display()));
        flags.push(format!(
            "-fdebug-prefix-map={}=/prpl-build",
            canon.display()
        ));
    }
    flags.push("-fdebug-compilation-dir=/prpl-build".to_owned());
    flags
}

fn hex_sha256(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[cfg(test)]
#[path = "lib_mutation_tests.rs"]
mod mutation_tests;

#[cfg(test)]
mod tests {
    use super::{LlvmOptConfig, SimdIsa};

    #[test]
    fn release_flags_follow_the_target_even_when_cross_compiling() {
        let cases = [
            ("linux", SimdIsa::Auto, true, false),
            ("macos", SimdIsa::Auto, false, false),
            ("windows", SimdIsa::Auto, false, false),
            ("macos", SimdIsa::ArmNeon, true, true),
            ("windows", SimdIsa::Avx2, true, true),
        ];
        for (host, simd_isa, strip, omit_unwind) in cases {
            let config = LlvmOptConfig {
                simd_isa,
                ..LlvmOptConfig::default()
            };
            let mut flags = Vec::new();
            config.add_release_flags(&mut flags, host);
            for expected in [
                "-g0",
                "-ffunction-sections",
                "-fdata-sections",
                "-Wl,--gc-sections",
                "-Wl,-s",
            ] {
                assert_eq!(
                    flags.iter().any(|flag| flag == expected),
                    strip,
                    "{host} {simd_isa:?} {expected}"
                );
            }
            for expected in ["-fno-asynchronous-unwind-tables", "-fno-unwind-tables"] {
                assert_eq!(
                    flags.iter().any(|flag| flag == expected),
                    omit_unwind,
                    "{host} {simd_isa:?} {expected}"
                );
            }
        }
    }
}
