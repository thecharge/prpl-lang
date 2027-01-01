//! Direct in-process Cranelift `.o` + precompiled `libprpl_rt_<engine>.a` + fast linker driver
//! for `prpl build --backend cranelift` and the dev unoptimized fast-path (`Task 5.5`).

use prpl_diag::cli_message;
use prpl_pir::PirModule;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Return `true` when an unoptimized host-native dev build is eligible for the zero-CC
/// Cranelift `.o` + `libprpl_rt_<engine>.a` + `ld.lld`/`mold` fast-path (`Task 5.5`).
fn is_dev_fast_path_eligible(pir: &PirModule, work_dir: &Path, args: &[String]) -> bool {
    if !cfg!(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        return false;
    }
    if !super::compiler_flag(args, "--no-optimize") {
        return false;
    }
    let sel = super::llvm::selection(args, work_dir);
    if sel.cli_backend.is_some() || sel.build_backend.is_some() {
        return false;
    }
    if pir.build_meta.memory.is_some()
        || super::policy::has_c11_only_hardening(work_dir, args)
        || super::policy::resolve_rt_engine(work_dir, args).is_none()
    {
        return false;
    }
    prpl_backend_cranelift::check_native_eligibility(pir).is_ok()
}

/// Attempt to compile an eligible unoptimized dev build via Cranelift `.o` + precompiled
/// `libprpl_rt_<engine>.a` + fast linker. Returns `true` on success, or `false` to fall
/// back cleanly and silently to the standard C11 pipeline.
pub(super) fn try_build_dev_fast_path(
    pir: &PirModule,
    work_dir: &Path,
    args: &[String],
    bin: &Path,
) -> bool {
    if !is_dev_fast_path_eligible(pir, work_dir, args) {
        return false;
    }
    let Ok(artifact) = prpl_backend_cranelift::compile_native_object(pir) else {
        return false;
    };
    let Ok(tmp) = tempfile::tempdir() else {
        return false;
    };
    let obj_path = tmp.path().join("user.o");
    if std::fs::write(&obj_path, &artifact.object_bytes).is_err() {
        return false;
    }
    let Ok(rt_archive) = super::policy::resolve_precompiled_rt_archive(work_dir, args) else {
        return false;
    };
    prpl_backend_c11::rt_archive::link_cranelift_object(&obj_path, &rt_archive, bin).is_ok()
}

/// Build a native host executable directly via Cranelift (`cranelift-object`) and
/// the precompiled `libprpl_rt_<engine>.a` runtime archive (zero C compiler subprocess on user code).
pub(super) fn build_cranelift_native(
    pir: &PirModule,
    path: &Path,
    work_dir: &Path,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let total_start = Instant::now();
    let bin = out_path.unwrap_or_else(|| path.with_extension(""));

    let artifact = match prpl_backend_cranelift::compile_native_object(pir) {
        Ok(art) => art,
        Err(err) => {
            eprintln!(cli_message!(cranelift_error), err);
            return 3;
        }
    };

    let tmp = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!(cli_message!(cranelift_tempdir), err);
            return 3;
        }
    };
    let obj_path = tmp.path().join("user.o");
    if let Err(err) = std::fs::write(&obj_path, &artifact.object_bytes) {
        eprintln!(
            cli_message!(cranelift_write_object),
            obj_path.display(),
            err
        );
        return 3;
    }

    let rt_archive = match super::policy::resolve_precompiled_rt_archive(work_dir, args) {
        Ok(p) => p,
        Err(err) => {
            eprintln!(cli_message!(cranelift_rt_archive), err);
            return 3;
        }
    };

    let link_start = Instant::now();
    let report =
        match prpl_backend_c11::rt_archive::link_cranelift_object(&obj_path, &rt_archive, &bin) {
            Ok(rep) => rep,
            Err(err) => {
                eprintln!(cli_message!(cranelift_error), err);
                return 3;
            }
        };
    let link_us = link_start.elapsed().as_micros();
    let total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "Built Cranelift native binary {} ({} bytes, obj={}B, clif={}us, link={}us, total={total_ms:.1}ms, linker={})",
        bin.display(),
        report.binary_bytes,
        artifact.object_bytes.len(),
        artifact.compile_us,
        link_us,
        report.linker
    );
    0
}
