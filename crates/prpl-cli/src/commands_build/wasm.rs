//! WebAssembly (`wasm32-wasip1`, `wasm32-wasip2`, `wasm32-unknown-unknown`, `wasm-lite`) build helpers.

#[cfg(feature = "llvm")]
use super::llvm;
use crate::commands_core::print_diags;
#[cfg(feature = "llvm")]
use prpl_backend_llvm::{WasiCapabilities, WasmTarget, compile_wasm_via_llvm};
use prpl_diag::cli_message;
use prpl_pir::PirModule;
use std::path::{Path, PathBuf};

pub(super) fn check_wasm_cli_gate(
    prog: &prpl_syntax::ast::Program,
    path: &Path,
    triple: &str,
) -> Result<(), u8> {
    let file_str = path.display().to_string();
    let mut diags = if triple == "wasm32-unknown-unknown" {
        prpl_pkg::permissions::check(prog, None, &file_str)
    } else {
        Vec::new()
    };
    for item in &prog.items {
        if let prpl_syntax::ast::Item::Use {
            path: mod_path,
            line,
            ..
        } = item
            && mod_path.starts_with("std/")
            && let Err(d) = prpl_stdlib_meta::check_module_target_support(
                mod_path,
                prpl_stdlib_meta::TargetProfile::Wasm,
                &file_str,
                *line,
            )
        {
            diags.push(*d);
        }
    }
    if !diags.is_empty() {
        print_diags(&diags, false);
        return Err(3);
    }
    Ok(())
}

#[cfg(feature = "wasm-lite")]
pub(super) fn build_wasm_lite_target(
    pir: &PirModule,
    path: &Path,
    out_path: Option<PathBuf>,
) -> u8 {
    let out_wasm = out_path.unwrap_or_else(|| path.with_extension("wasm"));
    let bytes = match prpl_backend_wasm_lite::emit_wasm_bytes(pir) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(cli_message!(backend_error), e);
            return 3;
        }
    };
    if let Err(e) = std::fs::write(&out_wasm, &bytes) {
        eprintln!(cli_message!(cannot_write), out_wasm.display(), e);
        return 3;
    }
    let sha = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&bytes));
    println!(
        "Built {} ({} bytes, backend=wasm-lite, sha256={})",
        out_wasm.display(),
        bytes.len(),
        &sha[..12]
    );
    0
}

#[cfg(not(feature = "wasm-lite"))]
pub(super) fn build_wasm_lite_target(
    _pir: &PirModule,
    _path: &Path,
    _out_path: Option<PathBuf>,
) -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "wasm-lite backend is not enabled in this build (rebuild with `--features wasm-lite` or default features)"
    );
    3
}

#[cfg(not(feature = "llvm"))]
pub(super) fn build_wasm_target(
    _pir: &PirModule,
    _path: &Path,
    _triple: &str,
    _args: &[String],
    _out_path: Option<PathBuf>,
) -> u8 {
    eprintln!(
        cli_message!(backend_error),
        "LLVM WebAssembly backend is not enabled in this build (rebuild with `--features llvm` or default features)"
    );
    3
}

#[cfg(feature = "llvm")]
pub(super) fn build_wasm_target(
    pir: &PirModule,
    path: &Path,
    triple: &str,
    args: &[String],
    out_path: Option<PathBuf>,
) -> u8 {
    let wasm_target = match triple {
        "wasm32-wasip1" | "wasm32-wasi" => WasmTarget::WasiP1,
        "wasm32-wasip2" => WasmTarget::WasiP2,
        "wasm32-unknown-unknown" => WasmTarget::BrowserUnknown,
        other => {
            eprintln!(cli_message!(unsupported_wasm), other);
            return 3;
        }
    };
    let mut caps = WasiCapabilities::default();
    if args.iter().any(|a| a == "--allow-fs") {
        caps = caps.allow_fs();
    }
    if args.iter().any(|a| a == "--allow-net") {
        caps = caps.allow_net();
    }
    let out_wasm = out_path.unwrap_or_else(|| path.with_extension("wasm"));
    if let Err(err) = llvm::ensure_zig_available(&format!("--target {triple}")) {
        eprintln!("{err}");
        return 3;
    }
    match compile_wasm_via_llvm(pir, wasm_target, caps, &out_wasm) {
        Ok(rep) => {
            println!(
                "Built {} ({} bytes, memory={}, imports={}, sha256={})",
                out_wasm.display(),
                rep.wasm_bytes,
                rep.memory_backend,
                rep.imports.len(),
                &rep.sha256[..12]
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}
