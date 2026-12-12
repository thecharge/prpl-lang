//! Unified `prpl` command-line binary (`Task 5.8`).
//!
//! Normative exit codes:
//! - `0`: success
//! - `1`: program `exit` or check/test failure
//! - `2`: runtime fault (`F001`–`F009`)
//! - `3`: compile / static / CLI usage error
//! - `4`: internal toolchain error

mod checkpoint;
mod commands_core;
mod commands_dev;
mod commands_pkg_ops;
mod commands_test_doc;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        if args.get(1).map(String::as_str) == Some("--man") {
            print_man_page();
        } else {
            print_help();
        }
        return ExitCode::SUCCESS;
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("prpl 0.1.0");
        return ExitCode::SUCCESS;
    }
    let code = match args[0].as_str() {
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
        "repl" => commands_dev::cmd_repl(),
        "resume" => commands_dev::cmd_resume(&args[1..]),
        "sig" => commands_dev::cmd_sig(&args[1..]),
        "learn" => commands_dev::cmd_learn(&args[1..]),
        "publish" => commands_dev::cmd_publish(&args[1..]),
        other => {
            eprintln!("Unknown command: {other}");
            print_help();
            3
        }
    };
    ExitCode::from(code)
}

fn print_help() {
    println!(
        "prpl 0.1.0 — compiled zero-GC systems language\n\
         \n\
         Commands:\n\
         \x20 prpl run [--vm] <file.prpl>                Run natively (C11) or on Tier-0 VM\n\
         \x20 prpl build <file.prpl> [-o <out>]          Build native, LLVM SIMD, WASM, embedded, or OCI\n\
         \x20 prpl check [--json] [--level N] <file>     Run static checks without executing code\n\
         \x20 prpl fix <file.prpl>                       Apply automated diagnostic patches\n\
         \x20 prpl fmt [--check] <file.prpl>             Format PRPL to canonical prpl.gbnf form\n\
         \x20 prpl ast [--json] <file.prpl>              Inspect AST and compliance metrics\n\
         \x20 prpl sec <file.prpl>                       Run AppSec taint, secret & crypto checks\n\
         \x20 prpl shake <file.prpl>                     Report reachable/pruned symbols\n\
         \x20 prpl test [--vm|--fuzz|--coverage|--update] <file>\n\
         \x20 prpl prove <file.prpl>                     Run SMT formal proofs (Z3/cvc5)\n\
         \x20 prpl mutate <file.prpl>                    Run mutation testing with E044 audit\n\
         \x20 prpl doc [--readme] [--check] [file]       Generate or drift-check E2E docs\n\
         \x20 prpl lock [--check|--frozen|--upgrade]     Verify or manage prpl.lock\n\
         \x20 prpl version [--explain|--auto|--pre|--set|--json]\n\
         \x20 prpl profile [--slots] <file.prpl>         Profile steps, bytes, and slab slots\n\
         \x20 prpl sig [dir]                             Emit <2,000-token API & memory signature\n\
         \x20 prpl learn [topic]                         Interactive PRPL quick lessons\n\
         \x20 prpl publish [--registry dir] [--branch b] Verify and publish package release\n\
         \x20 prpl lsp                                   Start stdio JSON-RPC Language Server\n\
         \x20 prpl repl                                  Start interactive Tier-1 Cranelift JIT REPL\n\
         \x20 prpl resume <checkpoint.json>              Resume a serialized PRPL checkpoint\n\
         \x20 prpl completions <bash|zsh|fish|powershell>\n\
         \x20 prpl help [--man]                          Show help or roff man(1) page"
    );
}

fn print_man_page() {
    println!(
        ".TH PRPL 1 \"2026-12-11\" \"prpl 0.1.0\" \"PRPL Manual\"\n\
         .SH NAME\n\
         prpl \\- compiled zero-GC systems language toolchain\n\
         .SH SYNOPSIS\n\
         .B prpl\n\
         \\fICOMMAND\\fR [\\fIOPTIONS\\fR] [\\fIFILE\\fR]\n\
         .SH DESCRIPTION\n\
         PRPL compiles readable code to fast native binaries without garbage collection.\n\
         .SH COMMANDS\n\
         .TP\n\
         .B run [--vm] <file.prpl>\n\
         Run a program natively or on the Tier-0 reference VM.\n\
         .TP\n\
         .B build <file.prpl> [-o out]\n\
         Compile a standalone native binary.\n\
         .TP\n\
         .B check | fix | fmt | ast | sec | shake | test | prove | mutate | doc\n\
         Verify, format, prove, test, and document PRPL code.\n\
         .TP\n\
         .B sig | learn | publish | lsp | repl | resume | lock | version | profile | completions\n\
         Inspect package APIs, learn PRPL, publish packages, run the LSP/REPL, and resume checkpoints.\n\
         .SH EXIT STATUS\n\
         0 success, 1 check/test failure, 2 runtime fault, 3 compile/usage error, 4 internal error."
    );
}
