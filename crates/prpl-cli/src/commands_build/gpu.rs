//! File selection and output for GPU builds.

#[cfg(feature = "gpu")]
use crate::commands_core::find_flag_value;
#[cfg(feature = "gpu")]
use prpl_backend_gpu::PtxTarget;
use prpl_diag::cli_message;
use std::path::Path;
#[cfg(feature = "gpu")]
use std::path::PathBuf;

#[cfg(not(feature = "gpu"))]
pub(super) fn build_gpu_target(
    _program: &prpl_syntax::Program,
    _pir: &prpl_pir::PirModule,
    _path: &Path,
    _args: &[String],
    _out_path: Option<&Path>,
) -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "GPU backend is not enabled in this build (rebuild with `--features gpu` or default features)"
    );
    3
}

#[cfg(feature = "gpu")]
pub(super) fn build_gpu_target(
    program: &prpl_syntax::Program,
    pir: &prpl_pir::PirModule,
    path: &Path,
    args: &[String],
    out_path: Option<&Path>,
) -> u8 {
    let fmt = find_flag_value(args, "--gpu-format").unwrap_or_else(|| {
        match out_path.and_then(Path::extension).and_then(|e| e.to_str()) {
            Some("ptx") => "ptx",
            Some("hip") => "hip",
            Some("wgsl") => "wgsl",
            _ => "spirv",
        }
    });
    let arch = find_flag_value(args, "--arch");
    if fmt != "ptx" && arch.is_some() {
        eprintln!(cli_message!(gpu_arch_format));
        return 3;
    }
    let target = match PtxTarget::select(arch) {
        Ok(target) => target,
        Err(message) => {
            eprintln!(cli_message!(ptx_error), message);
            return 3;
        }
    };
    let kernels = match prpl_backend_gpu::extract_gpu_kernels(pir) {
        Ok(k) => k,
        Err(e) => {
            if let Some(name) = prpl_backend_gpu::unsupported_kernel(pir)
                && let Some(line) = declaration_line(program, name)
            {
                eprintln!(
                    "{}",
                    prpl_diag::driver::gpu_kernel(&path.display().to_string(), line, e)
                );
                return 3;
            }
            eprintln!(cli_message!(gpu_error), e);
            return 3;
        }
    };
    if fmt != "wgsl"
        && let Some(kernel) = kernels
            .iter()
            .find(|k| matches!(k.kind, prpl_backend_gpu::GpuKernelKind::WebMath(_)))
    {
        let line = declaration_line(program, &kernel.name).unwrap_or(1);
        eprintln!(
            "{}",
            prpl_diag::driver::gpu_kernel(
                &path.display().to_string(),
                line,
                prpl_diag::error_text!(gpu_math_wgsl).to_owned()
            )
        );
        return 3;
    }
    let multi = kernels.len() > 1;
    for kernel in &kernels {
        let code = emit_single_gpu_kernel(kernel, fmt, path, out_path, multi, target);
        if code != 0 {
            return code;
        }
    }
    0
}

#[cfg(feature = "gpu")]
fn declaration_line(program: &prpl_syntax::Program, name: &str) -> Option<usize> {
    use prpl_syntax::ast::Item;
    program.items.iter().find_map(|item| {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::FnDecl(function) if function.name == name => Some(function.line),
            _ => None,
        }
    })
}

#[cfg(feature = "gpu")]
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

#[cfg(feature = "gpu")]
fn emit_single_gpu_kernel(
    kernel: &prpl_backend_gpu::GpuKernelSpec,
    fmt: &str,
    path: &Path,
    out_path: Option<&Path>,
    multi: bool,
    target: PtxTarget,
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
            let ptx = match target.emit(std::slice::from_ref(kernel)) {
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
                    target.version(),
                    out.display(),
                    target.arch(),
                    kernel.safe_entry_name(),
                    ptx.len(),
                    kernel.local_size_x
                ),
            )
        }
        "hip" => emit_hip_source(kernel, path, out_path, multi),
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
                    kernel.safe_entry_name(),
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

#[cfg(feature = "gpu")]
fn emit_hip_source(
    kernel: &prpl_backend_gpu::GpuKernelSpec,
    path: &Path,
    out_path: Option<&Path>,
    multi: bool,
) -> u8 {
    let text = match prpl_backend_gpu::emit_hip(kernel) {
        Ok(text) => text,
        Err(e) => {
            eprintln!(cli_message!(gpu_error), e);
            return 3;
        }
    };
    let out = gpu_kernel_out_path(path, out_path, &kernel.name, "hip", multi);
    write_shader(
        &out,
        &text,
        format_args!(
            cli_message!(built_gpu_hip),
            out.display(),
            prpl_backend_gpu::hip_entry(kernel),
            text.len(),
            kernel.local_size_x
        ),
    )
}

#[cfg(feature = "gpu")]
fn write_shader(path: &Path, contents: impl AsRef<[u8]>, report: std::fmt::Arguments<'_>) -> u8 {
    if let Err(error) = std::fs::write(path, contents) {
        eprintln!(cli_message!(cannot_write), path.display(), error);
        return 3;
    }
    println!("{report}");
    0
}
