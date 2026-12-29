//! Fail-closed target/backend precedence and WASI Preview 2 guards for `prpl build`.

use crate::commands_core::find_flag_value;
use prpl_diag::cli_message;

pub(crate) fn cmd_build_guarded(args: &[String]) -> u8 {
    let target = find_flag_value(args, "--target");
    let backend = find_flag_value(args, "--backend");
    let embedded = find_flag_value(args, "--mcu").is_some()
        || find_flag_value(args, "--profile") == Some("embedded");

    if let Some(triple) = target {
        if embedded {
            eprintln!(cli_message!(unsupported_wasm), triple);
            return 3;
        }
        if let Some(b) = backend {
            let compatible = if prpl_backend_c11::CrossTarget::parse_native_target(triple).is_some()
            {
                b == "c11"
            } else if matches!(triple, "wasm32-wasip1" | "wasm32-wasi") {
                matches!(b, "llvm" | "wasm-lite")
            } else {
                b == "llvm"
            };
            if !compatible {
                eprintln!(cli_message!(unsupported_backend), b);
                return 3;
            }
        } else if triple == "wasm32-wasip2" {
            let mut pinned = Vec::with_capacity(args.len() + 2);
            pinned.push("--backend".to_owned());
            pinned.push("llvm".to_owned());
            pinned.extend_from_slice(args);
            return crate::commands_build::cmd_build(&pinned);
        }
    } else if embedded
        && let Some(b) = backend
        && b != "c11"
    {
        eprintln!(cli_message!(unsupported_backend), b);
        return 3;
    }

    crate::commands_build::cmd_build(args)
}
