//! Shared engine assertions for the candidate compiler.

use prpl_test_support::TempWorkspace;

pub(super) fn check_execution(
    workspace: &TempWorkspace,
    source: &str,
    code: i32,
    stdout: &str,
    stderr: &str,
) {
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    prpl_test_support::check_execution(&cli, workspace, source, code, stdout, stderr);
}
