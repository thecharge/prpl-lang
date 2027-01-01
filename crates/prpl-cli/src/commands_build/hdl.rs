//! FPGA/ASIC `SystemVerilog` backend driver (`prpl build --backend hdl`, Task 9.8).

#[cfg(feature = "hdl")]
use prpl_backend_hdl::{compile_hdl_module, emit_symbiyosys_sby, lower_prpl_program};
use prpl_diag::cli_message;
use prpl_syntax::ast::Program;
use std::path::{Path, PathBuf};

#[cfg(feature = "hdl")]
const DEFAULT_BMC_DEPTH: u32 = 20;

#[cfg(feature = "hdl")]
fn sanitize_module_name(path: &Path) -> String {
    let raw = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("prpl_top");
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert_str(0, "m_");
    }
    out
}

#[cfg(not(feature = "hdl"))]
pub(super) fn build_hdl_target(
    _prog: &Program,
    _src_path: &Path,
    _out_path: Option<PathBuf>,
) -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "HDL backend is not enabled in this build (rebuild with `--features hdl` or default features)"
    );
    3
}

/// Lower `prog` via `prpl-backend-hdl`, verify all static HDL safety passes (`HDL001`–`HDL006`),
/// write `<out.sv>`, and emit sibling `<out.sby>` when formal `prove` properties are present.
#[cfg(feature = "hdl")]
pub(super) fn build_hdl_target(prog: &Program, src_path: &Path, out_path: Option<PathBuf>) -> u8 {
    let sv_path = out_path.unwrap_or_else(|| src_path.with_extension("sv"));
    let module_name = sanitize_module_name(&sv_path);
    let module = match lower_prpl_program(&module_name, prog) {
        Ok(m) => m,
        Err(diags) => {
            for d in diags {
                eprintln!(cli_message!(hdl_diagnostic), d.code, d.message);
            }
            return 3;
        }
    };
    let bundle = match compile_hdl_module(&module, None, DEFAULT_BMC_DEPTH) {
        Ok(b) => b,
        Err(diags) => {
            for d in diags {
                eprintln!(cli_message!(hdl_diagnostic), d.code, d.message);
            }
            return 3;
        }
    };
    if let Err(err) = std::fs::write(&sv_path, &bundle.sv_source) {
        eprintln!(cli_message!(cannot_write), sv_path.display(), err);
        return 3;
    }
    if !module.sva_properties.is_empty() {
        let sv_filename = sv_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("top.sv");
        let sby_script = emit_symbiyosys_sby(&module, sv_filename, DEFAULT_BMC_DEPTH);
        let sby_path = sv_path.with_extension("sby");
        if let Err(err) = std::fs::write(&sby_path, sby_script) {
            eprintln!(cli_message!(cannot_write), sby_path.display(), err);
            return 3;
        }
    }
    println!(
        "Built {} ({} bytes, backend=hdl, sha256={})",
        sv_path.display(),
        bundle.sv_source.len(),
        &bundle.sv_sha256[..12.min(bundle.sv_sha256.len())]
    );
    0
}
