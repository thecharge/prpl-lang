//! Share native target selection, memory policy and LLVM flags between build and run.
#[cfg(feature = "llvm")]
use super::resolve_mem_engine;
use super::{compiler_flag, find_flag_value, load_manifest};
#[cfg(feature = "llvm")]
pub(super) use prpl_backend_llvm::LlvmOptConfig;
#[cfg(feature = "llvm")]
use prpl_backend_llvm::SimdIsa;
use prpl_diag::cli_message;
use std::path::Path;

#[cfg(not(feature = "llvm"))]
pub(super) struct LlvmOptConfig;

#[cfg(not(feature = "llvm"))]
pub(super) struct NativeOptReport {
    pub(super) binary_bytes: u64,
    pub(super) sha256: String,
    pub(super) flags: Vec<String>,
}

#[cfg(not(feature = "llvm"))]
const LLVM_DISABLED_MSG: &str = "LLVM backend is not enabled in this build (rebuild with `--features llvm` or default features).";

/// Verify `zig` is available on `PATH` before invoking LLVM/WASI compilation,
/// returning an actionable prerequisite diagnostic instead of a raw OS error.
pub(super) fn ensure_zig_available(context: &str) -> Result<(), String> {
    if prpl_backend::toolchain::command("zig").is_ok() {
        return Ok(());
    }
    let detail = [
        "missing prerequisite `zig` for ",
        context,
        ": `zig` was not found in PATH. ",
        "Install Zig (0.14+) from https://ziglang.org/download/ and ensure `zig` is on PATH, ",
        "or use `--backend c11` or `--vm`.",
    ]
    .concat();
    Err(format!(prpl_diag::error_text!(invoke_zig), detail))
}

/// Return `true` when the module can attempt direct LLVM IR (`.ll`) linking against
/// `libprpl_rt_<engine>.a` instead of the C11 text round-trip (`Task 5.8`).
#[cfg(feature = "llvm")]
fn can_use_direct_ll(
    pir: &prpl_pir::PirModule,
    work_dir: &Path,
    args: &[String],
    opts: &LlvmOptConfig,
) -> bool {
    opts.simd_isa == SimdIsa::Auto
        && opts.pgo_generate.is_none()
        && opts.pgo_profile.is_none()
        && !opts.spill_forbid
        && pir.build_meta.memory.is_none()
        && !args.iter().any(|a| a.starts_with("--profile-graph"))
        && !super::policy::has_c11_only_hardening(work_dir, args)
        && super::policy::resolve_rt_engine(work_dir, args).is_some()
}

/// Apply package policy before hashing the native source, just as the C11 driver does.
///
/// Attempts direct LLVM IR (`.ll`) compilation linked against precompiled
/// `libprpl_rt_<engine>.a` first when eligible, falling back cleanly and transparently
/// to C11 `NativeUnits` (`entry` + cached `runtime` + `functions`) whenever direct `.ll`
/// does not support a construct.
#[cfg(feature = "llvm")]
pub(super) fn compile_package(
    pir: &prpl_pir::PirModule,
    bin: &Path,
    work_dir: &Path,
    args: &[String],
    opts: &LlvmOptConfig,
) -> Result<prpl_backend_llvm::NativeOptReport, String> {
    ensure_zig_available("--backend llvm")?;
    if can_use_direct_ll(pir, work_dir, args, opts)
        && let Ok(rt_archive) = super::policy::resolve_precompiled_rt_archive(work_dir, args)
        && let Ok(report) =
            prpl_backend_llvm::compile_direct_ll_to_binary(pir, &rt_archive, bin, opts)
    {
        return Ok(report);
    }
    let mut units = prpl_backend_c11::emit_native_units(pir)?;
    units.entry = super::apply_manifest_c11_hardening(units.entry, work_dir, args, true);
    prpl_backend_llvm::compile_native_units(&units, bin, opts)
}

#[cfg(not(feature = "llvm"))]
pub(super) fn compile_package(
    _pir: &prpl_pir::PirModule,
    _bin: &Path,
    _work_dir: &Path,
    _args: &[String],
    _opts: &LlvmOptConfig,
) -> Result<NativeOptReport, String> {
    Err(LLVM_DISABLED_MSG.to_owned())
}

#[cfg(feature = "llvm")]
pub(super) fn compile_native_source(
    c_src: &str,
    bin: &Path,
    opts: &LlvmOptConfig,
) -> Result<(), String> {
    prpl_backend_llvm::compile_native_source(c_src, bin, opts).map(|_| ())
}

#[cfg(not(feature = "llvm"))]
pub(super) fn compile_native_source(
    _c_src: &str,
    _bin: &Path,
    _opts: &LlvmOptConfig,
) -> Result<(), String> {
    Err(LLVM_DISABLED_MSG.to_owned())
}

pub(super) fn selection(args: &[String], work_dir: &Path) -> prpl_backend::BackendSelection {
    prpl_backend::BackendSelection {
        cli_backend: find_flag_value(args, "--backend").map(str::to_owned),
        stage_backend: None,
        build_backend: load_manifest(work_dir).ok().and_then(|m| m.build.backend),
    }
}

pub(super) fn run_options(args: &[String], work_dir: &Path) -> Result<Option<LlvmOptConfig>, u8> {
    let count = args
        .iter()
        .filter(|arg| arg.as_str() == "--backend")
        .count();
    let vm = compiler_flag(args, "--vm");
    if count > 1 || (count == 1 && (vm || find_flag_value(args, "--backend").is_none())) {
        eprintln!(cli_message!(run_backend));
        return Err(3);
    }
    if vm {
        return Ok(None);
    }
    match selection(args, work_dir).resolve() {
        "c11" => Ok(None),
        "llvm" => options(args, work_dir).map(Some),
        _ => {
            eprintln!(cli_message!(run_backend));
            Err(3)
        }
    }
}

#[cfg(not(feature = "llvm"))]
pub(super) fn options(_args: &[String], _work_dir: &Path) -> Result<LlvmOptConfig, u8> {
    eprintln!("{LLVM_DISABLED_MSG}");
    Err(3)
}

#[cfg(feature = "llvm")]
pub(super) fn options(args: &[String], work_dir: &Path) -> Result<LlvmOptConfig, u8> {
    let simd_isa = match find_flag_value(args, "--simd").unwrap_or("auto") {
        "auto" => SimdIsa::Auto,
        "avx2" => SimdIsa::Avx2,
        "avx512" => SimdIsa::Avx512,
        "neon" => SimdIsa::ArmNeon,
        "sve" => SimdIsa::ArmSve,
        other => {
            eprintln!(cli_message!(unsupported_simd), other);
            return Err(3);
        }
    };
    let spill_forbid = load_manifest(work_dir).is_ok_and(|m| m.memory.spill_policy == "forbid");
    Ok(LlvmOptConfig {
        opt_level_3: true,
        lto: !args.iter().any(|a| a == "--no-lto"),
        pgo_generate: find_flag_value(args, "--pgo-generate").map(ToOwned::to_owned),
        pgo_profile: find_flag_value(args, "--pgo-use").map(ToOwned::to_owned),
        simd_vectorize: true,
        simd_isa,
        mem_engine: Some(resolve_mem_engine(work_dir, args)),
        spill_forbid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llvm_reports_verifier_and_emission_errors_before_writing_output() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("app");
        std::fs::write(&output, "previous build").unwrap();
        let options = options(&[], dir.path()).unwrap();
        let defers = "defer print(1)\n".repeat(65);
        let excessive = format!("fn release(): int {{\n{defers}return 1\n}}\nprint(release())\n");
        let unsupported = "use `std/html`\nprint(html.nonexistent_fn(`x`))\n";
        for (src, reason) in [
            (excessive.as_str(), "exceeds 64 defer slots"),
            (unsupported, "unsupported native C11 call"),
        ] {
            let parsed = prpl_syntax::parse(src, "bad.prpl");
            assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
            let checked = prpl_check::check_program(&parsed.program, "bad.prpl");
            let module = prpl_pir::lower_program(&parsed.program, &checked);
            let error = compile_package(&module, &output, dir.path(), &[], &options).unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(std::fs::read(&output).unwrap(), b"previous build");
        }
    }
}
