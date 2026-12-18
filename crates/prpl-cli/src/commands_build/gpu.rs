//! File selection and output for GPU builds.

use crate::commands_core::find_flag_value;
use prpl_diag::cli_message;
use std::path::{Path, PathBuf};

pub(super) fn build_gpu_target(
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    out_path: Option<&Path>,
) -> u8 {
    let fmt = find_flag_value(args, "--gpu-format").unwrap_or_else(|| {
        match out_path.and_then(Path::extension).and_then(|e| e.to_str()) {
            Some("ptx") => "ptx",
            Some("wgsl") => "wgsl",
            _ => "spirv",
        }
    });
    let kernels = match prpl_backend_gpu::extract_gpu_kernels(pir) {
        Ok(k) => k,
        Err(e) => {
            eprintln!(cli_message!(gpu_error), e);
            return 3;
        }
    };
    let multi = kernels.len() > 1;
    for kernel in &kernels {
        let code = emit_single_gpu_kernel(kernel, fmt, path, out_path, multi);
        if code != 0 {
            return code;
        }
    }
    0
}

fn gpu_kernel_out_path(
    path: &Path,
    out_path: Option<&Path>,
    kernel_name: &str,
    ext: &str,
    multi: bool,
) -> PathBuf {
    if !multi {
        return out_path.map_or_else(|| path.with_extension(ext), Path::to_path_buf);
    }
    let base = out_path.unwrap_or(path);
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("kernel");
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}_{kernel_name}.{ext}"))
}

fn emit_single_gpu_kernel(
    kernel: &prpl_backend_gpu::GpuKernelSpec,
    fmt: &str,
    path: &Path,
    out_path: Option<&Path>,
    multi: bool,
) -> u8 {
    match fmt {
        "spirv" => {
            let bytes = match prpl_backend_gpu::emit_spirv_bytes(kernel) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!(cli_message!(spirv_error), e);
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "spv", multi);
            write_shader(
                &out,
                &bytes,
                format_args!(
                    cli_message!(built_gpu_spirv),
                    out.display(),
                    kernel.name,
                    bytes.len(),
                    kernel.local_size_x
                ),
            )
        }
        "ptx" => {
            let ptx = match prpl_backend_gpu::emit_ptx(kernel) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!(cli_message!(ptx_error), e);
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "ptx", multi);
            write_shader(
                &out,
                &ptx,
                format_args!(
                    cli_message!(built_gpu_ptx),
                    out.display(),
                    kernel.name,
                    ptx.len(),
                    kernel.local_size_x
                ),
            )
        }
        "wgsl" => {
            let wgsl = match prpl_backend_gpu::emit_wgsl(kernel) {
                Ok(w) => w,
                Err(e) => {
                    eprintln!(cli_message!(wgsl_error), e);
                    return 3;
                }
            };
            let out = gpu_kernel_out_path(path, out_path, &kernel.name, "wgsl", multi);
            write_shader(
                &out,
                &wgsl,
                format_args!(
                    cli_message!(built_gpu_wgsl),
                    out.display(),
                    kernel.name,
                    wgsl.len(),
                    kernel.local_size_x
                ),
            )
        }
        other => {
            eprintln!(cli_message!(unsupported_gpu_format), other);
            3
        }
    }
}

fn write_shader(path: &Path, contents: impl AsRef<[u8]>, report: std::fmt::Arguments<'_>) -> u8 {
    if let Err(error) = std::fs::write(path, contents) {
        eprintln!(cli_message!(cannot_write), path.display(), error);
        return 3;
    }
    println!("{report}");
    0
}
