//! CLI handler for `prpl mcp [--root <dir>] [--timeout-ms <n>]` (`Task 8.1`).

use crate::commands_core::find_flag_value;
use prpl_diag::cli_message;
use prpl_mcp::{DEFAULT_TIMEOUT_MS, McpConfig, run_stdio_server};
use std::path::PathBuf;

pub(crate) fn cmd_mcp(args: &[String]) -> u8 {
    let root = find_flag_value(args, "--root").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let timeout_ms = match find_flag_value(args, "--timeout-ms") {
        Some(raw) => {
            if let Some(ms) = raw.parse::<u64>().ok().filter(|&ms| ms > 0) {
                ms
            } else {
                eprintln!(cli_message!(option_value), "--timeout-ms");
                return 3;
            }
        }
        None => DEFAULT_TIMEOUT_MS,
    };
    let config = match McpConfig::new(&root, timeout_ms) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!(cli_message!(file_read_error), root.display(), err);
            return 3;
        }
    };
    match run_stdio_server(config) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!(cli_message!(lsp_error), err);
            4
        }
    }
}
