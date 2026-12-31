//! PRPL Language Server Protocol (`prpl lsp`, Task 9.1, `B-TOOL-1`).

pub mod advisory;
mod advisory_actions;
mod board_lsp;
pub mod complete;
pub mod dap;
pub mod features;
mod imports;
mod project;
mod rename;
pub mod server;
mod spelling;

pub use dap::run_dap_stdio_server;
pub use features::{KbHoverDoc, parse_kb_json};
pub use server::{LspServer, read_lsp_frame, run_stdio_server, write_lsp_frame};
