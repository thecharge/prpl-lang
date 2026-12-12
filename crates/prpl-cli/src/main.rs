//! Unified `prpl` command-line binary (`Task 5.8`).
//!
//! Normative exit codes:
//! - `0`: success
//! - `1`: program `exit` or check/test failure
//! - `2`: runtime fault (`F001`–`F009`)
//! - `3`: compile / static / CLI usage error
//! - `4`: internal toolchain error

mod checkpoint;
mod cli_spec;
mod commands_audit;
mod commands_build;
mod commands_core;
mod commands_dev;
mod commands_pkg_ops;
mod commands_test_doc;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        if args.get(1).map(String::as_str) == Some("--man") {
            print!("{}", cli_spec::render_man_page());
        } else {
            print!("{}", cli_spec::render_help());
        }
        return ExitCode::SUCCESS;
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("prpl {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let code = match args[0].as_str() {
        "init" => commands_dev::cmd_init(&args[1..]),
        "run" => commands_core::cmd_run(&args[1..]),
        "build" => commands_core::cmd_build(&args[1..]),
        "check" => commands_core::cmd_check(&args[1..]),
        "fix" => commands_core::cmd_fix(&args[1..]),
        "fmt" => commands_core::cmd_fmt(&args[1..]),
        "ast" => commands_core::cmd_ast(&args[1..]),
        "sec" => commands_core::cmd_sec(&args[1..]),
        "shake" => commands_core::cmd_shake(&args[1..]),
        "test" => commands_test_doc::cmd_test(&args[1..]),
        "prove" => commands_test_doc::cmd_prove(&args[1..]),
        "mutate" => commands_test_doc::cmd_mutate(&args[1..]),
        "doc" => commands_test_doc::cmd_doc(&args[1..]),
        "lock" => commands_pkg_ops::cmd_lock(&args[1..]),
        "version" => commands_pkg_ops::cmd_version(&args[1..]),
        "profile" => commands_pkg_ops::cmd_profile(&args[1..]),
        "completions" => commands_pkg_ops::cmd_completions(&args[1..]),
        "lsp" => commands_dev::cmd_lsp(),
        "dap" => commands_dev::cmd_dap(),
        "repl" => commands_dev::cmd_repl(),
        "resume" => commands_dev::cmd_resume(&args[1..]),
        "sig" => commands_dev::cmd_sig(&args[1..]),
        "learn" => commands_dev::cmd_learn(&args[1..]),
        "publish" => commands_dev::cmd_publish(&args[1..]),
        "audit" => commands_audit::cmd_audit(&args[1..]),
        "spell" => commands_audit::cmd_spell(&args[1..]),
        "config" => commands_audit::cmd_config(&args[1..]),
        "diag" => commands_audit::cmd_diag(&args[1..]),
        "about" => commands_audit::cmd_about(),
        other => {
            eprintln!("Unknown command: {other}");
            print!("{}", cli_spec::render_help());
            3
        }
    };
    ExitCode::from(code)
}
