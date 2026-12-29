//! Direct in-process Cranelift `.o` + precompiled `libprpl_rt.a` + fast linker driver
//! for `prpl build --backend cranelift` (`Target 1, Path B`).

use prpl_diag::cli_message;
use prpl_pir::PirModule;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Build a native host executable directly via Cranelift (`cranelift-object`) and
/// the precompiled `libprpl_rt.a` runtime archive (zero C compiler subprocess on user code).
pub(super) fn build_cranelift_native(
    pir: &PirModule,
    path: &Path,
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

    let rt_archive = match prpl_backend_c11::rt_archive::ensure_rt_archive() {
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
