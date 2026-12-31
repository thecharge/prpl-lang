//! Unified `prpl` command-line binary (`Task 5.8`).
//!
//! Normative exit codes:
//! - `0`: success
//! - `1`: program `exit` or check/test failure
//! - `2`: runtime fault (`F001`–`F010`)
//! - `3`: compile / static / CLI usage error
//! - `4`: internal toolchain error

mod build_guard;
mod checkpoint;
mod package_check;
mod source_directory;
mod test_runner;
use prpl_config::cli as cli_spec;
mod commands_audit;
mod commands_build;
mod commands_build_shared;
mod commands_core;
mod commands_dev;
mod commands_graph;
mod commands_graph_analyze;
mod commands_graph_migrate;
mod commands_mcp;
mod commands_otlp;
mod commands_pkg_ops;
mod commands_quality;
mod commands_spell;
mod commands_test_doc;
mod commands_update;

use prpl_diag::cli_message;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((command, options)) = args.split_first()
        && let Some(flag) = cli_spec::invalid_option(command, options)
    {
        eprintln!(cli_message!(option_value), flag);
        return ExitCode::from(3);
    }
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        if args.get(1).map(String::as_str) == Some("--man") {
            print!("{}", cli_spec::render_man_page());
        } else {
            print!("{}", cli_spec::render_help());
        }
        return ExitCode::SUCCESS;
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!(
            "prpl {} ({})",
            env!("CARGO_PKG_VERSION"),
            env!("PRPL_GIT_SHORT_SHA")
        );
        return ExitCode::SUCCESS;
    }
    let Some((_, handler)) = HANDLERS.iter().find(|(name, _)| *name == args[0]) else {
        eprintln!(cli_message!(unknown_command), args[0]);
        print!("{}", cli_spec::render_help());
        return ExitCode::from(3);
    };
    ExitCode::from(handler(&args[1..]))
}

type Handler = fn(&[String]) -> u8;

const HANDLERS: &[(&str, Handler)] = &[
    ("about", |_| commands_audit::cmd_about()),
    ("ast", commands_core::cmd_ast),
    ("audit", commands_audit::cmd_audit),
    ("build", build_guard::cmd_build_guarded),
    ("check", commands_core::cmd_check),
    ("completions", commands_pkg_ops::cmd_completions),
    ("config", commands_audit::cmd_config),
    ("dap", |_| commands_dev::cmd_dap()),
    ("diag", commands_audit::cmd_diag),
    ("doc", commands_test_doc::cmd_doc),
    ("fix", commands_core::cmd_fix),
    ("fmt", commands_core::cmd_fmt),
    ("graph", commands_graph::cmd_graph),
    ("init", commands_dev::cmd_init),
    ("learn", commands_dev::cmd_learn),
    ("lock", commands_pkg_ops::cmd_lock),
    ("lsp", |_| commands_dev::cmd_lsp()),
    ("mcp", commands_mcp::cmd_mcp),
    ("mutate", commands_test_doc::cmd_mutate),
    ("otlp", commands_otlp::cmd_otlp),
    ("profile", commands_pkg_ops::cmd_profile),
    ("prove", commands_test_doc::cmd_prove),
    ("publish", commands_dev::cmd_publish),
    ("quality", commands_quality::cmd_quality),
    ("repl", |_| commands_dev::cmd_repl()),
    ("resume", commands_dev::cmd_resume),
    ("run", commands_core::cmd_run),
    ("sec", commands_core::cmd_sec),
    ("shake", commands_core::cmd_shake),
    ("sig", commands_dev::cmd_sig),
    ("spell", commands_spell::cmd_spell),
    ("test", commands_test_doc::cmd_test),
    ("update", commands_update::cmd_update),
    ("version", commands_pkg_ops::cmd_version),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn each_documented_command_has_one_handler() {
        let expected = cli_spec::CLI_COMMANDS
            .iter()
            .map(|cmd| cmd.name)
            .filter(|&name| name != "help")
            .collect::<BTreeSet<_>>();
        let names = HANDLERS
            .iter()
            .map(|(name, _)| *name)
            .collect::<BTreeSet<_>>();
        assert_eq!(names.len(), HANDLERS.len());
        assert_eq!(names, expected);
    }
}
