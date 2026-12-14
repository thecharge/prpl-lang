//! Single-source CLI command specification (`Task 17.4`):
//! drives `prpl --help` (grouped by workflow), `prpl completions`, and `prpl help --man` / `man/prpl.1`.

use std::fmt::Write as _;

/// Workflow grouping displayed in `prpl --help`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandGroup {
    /// Day-to-day coding, running, formatting, and interactive exploration.
    Develop,
    /// Static verification, testing, formal proofs, security, and profiling.
    Verify,
    /// Dependency locking, semantic versioning, publishing, and docs.
    Package,
}

/// Metadata for one `prpl` subcommand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliCommandSpec {
    /// Subcommand name (e.g. `"run"`, `"init"`).
    pub name: &'static str,
    /// Usage synopsis shown in help and man page.
    pub usage: &'static str,
    /// Short plain-English description.
    pub summary: &'static str,
    /// Workflow group.
    pub group: CommandGroup,
}

/// Complete canonical table of all `prpl` subcommands (single source of truth).
pub const CLI_COMMANDS: &[CliCommandSpec] = &[
    // Develop
    CliCommandSpec {
        name: "init",
        usage: "prpl init [--force] [dir]",
        summary: "Scaffold a new runnable PRPL project with pkg.toml and tests",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "run",
        usage: "prpl run [--vm | --optimize] [--tree-shake] [--otel <mode>] <file.prpl>",
        summary: "Run natively (C11) or on the Tier-0 reference VM",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "build",
        usage: "prpl build <file.prpl> [--tree-shake] [--optimize] [-o <out>]",
        summary: "Compile native, LLVM SIMD, WASM, embedded, GPU, or OCI targets",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "fmt",
        usage: "prpl fmt [--check|--stdout] <file.prpl>",
        summary: "Format PRPL source in-place to canonical prpl.gbnf form",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "fix",
        usage: "prpl fix <file.prpl>",
        summary: "Apply automated diagnostic fix patches",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "repl",
        usage: "prpl repl",
        summary: "Start interactive stateful PRPL REPL",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "lsp",
        usage: "prpl lsp",
        summary: "Start stdio JSON-RPC Language Server",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "dap",
        usage: "prpl dap",
        summary: "Start stdio Debug Adapter Protocol (DAP) debugger",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "learn",
        usage: "prpl learn [topic]",
        summary: "Interactive PRPL quick lessons with verified snippets",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "resume",
        usage: "prpl resume <checkpoint.json>",
        summary: "Resume an authenticated serialized PRPL checkpoint",
        group: CommandGroup::Develop,
    },
    // Verify
    CliCommandSpec {
        name: "check",
        usage: "prpl check [--json] [--level N] <file>",
        summary: "Run static type, soundness, level, and security checks",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "test",
        usage: "prpl test [--vm|--fuzz|--coverage|--update] <file>",
        summary: "Run @unit, @integration, and @e2e test suites",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "prove",
        usage: "prpl prove <file.prpl>",
        summary: "Run SMT formal proofs with vendored Z3 / cvc5",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "mutate",
        usage: "prpl mutate <file.prpl>",
        summary: "Run mutation testing with E044 exclusion audit",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "sec",
        usage: "prpl sec <file.prpl>",
        summary: "Run AppSec taint, secret, crypto, freeze, and license audit",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "profile",
        usage: "prpl profile [--slots] [--otel-out <path>] <file>",
        summary: "Profile wall timings, allocations, slab slots, and OTel spans",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "ast",
        usage: "prpl ast [--json] <file.prpl>",
        summary: "Inspect AST structure and compliance metrics",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "shake",
        usage: "prpl shake <file.prpl>",
        summary: "Report reachable and pruned symbols",
        group: CommandGroup::Verify,
    },
    // Package
    CliCommandSpec {
        name: "doc",
        usage: "prpl doc [--readme] [--check] [file]",
        summary: "Generate or drift-check E2E-verified documentation",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "sig",
        usage: "prpl sig [dir]",
        summary: "Emit compact <2,000-token API and memory signature",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "lock",
        usage: "prpl lock [--check|--frozen|--upgrade|--offline]",
        summary: "Resolve, verify, or upgrade prpl.lock",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "audit",
        usage: "prpl audit [--json|--sbom|--licenses|--strict]",
        summary: "Review packages, licenses, SBOM, escape hatches, and security",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "spell",
        usage: "prpl spell [--check|--fix|--json] [path]",
        summary: "Built-in offline spell check for code, docs, and Markdown",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "about",
        usage: "prpl about",
        summary: "Show PRPL version, author attribution, and license",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "version",
        usage: "prpl version [--explain|--auto|--pre|--set|--json]",
        summary: "Compute compiler-verified SemVer bump and changelog",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "publish",
        usage: "prpl publish [--registry dir] [--branch b]",
        summary: "Verify policies, run backend tests, and publish a release",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "completions",
        usage: "prpl completions <bash|zsh|fish|powershell>",
        summary: "Generate shell tab-completion scripts",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "help",
        usage: "prpl help [--man]",
        summary: "Show grouped help or roff man(1) page",
        group: CommandGroup::Package,
    },
];

/// Render grouped workflow help text.
pub fn render_help() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let mut out = format!(
        "prpl {ver} — PRPL by Radoslav Sandov (https://sndv.xyz, MIT License)\n\
         Compiled zero-GC systems language\n"
    );
    for (label, group) in [
        ("Develop", CommandGroup::Develop),
        ("Verify", CommandGroup::Verify),
        ("Package & Tooling", CommandGroup::Package),
    ] {
        let _ = writeln!(out, "\n{label}:");
        for cmd in CLI_COMMANDS.iter().filter(|c| c.group == group) {
            let _ = writeln!(out, "  {:<46} {}", cmd.usage, cmd.summary);
        }
    }
    out
}

/// Space-separated list of every subcommand name for shell completions.
pub fn completion_command_list() -> String {
    CLI_COMMANDS
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Render complete `man(1)` roff page generated directly from `CLI_COMMANDS`.
pub fn render_man_page() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let mut out = format!(
        ".TH PRPL 1 \"2026-12-12\" \"prpl {ver}\" \"PRPL Manual\"\n\
         .SH NAME\n\
         prpl \\- compiled zero-GC systems language toolchain\n\
         .SH SYNOPSIS\n\
         .B prpl\n\
         \\fICOMMAND\\fR [\\fIOPTIONS\\fR] [\\fIFILE\\fR]\n\
         .SH DESCRIPTION\n\
         PRPL compiles readable code to fast native binaries without garbage collection.\n\
         .SH COMMANDS\n"
    );
    for cmd in CLI_COMMANDS {
        let _ = writeln!(out, ".TP\n.B {}\n{}", cmd.usage, cmd.summary);
    }
    out.push_str(
        ".SH EXIT STATUS\n\
         0 success, 1 check/test failure, 2 runtime fault, 3 compile/usage error, 4 internal error.\n\
         .SH AUTHOR\n\
         PRPL by Radoslav Sandov (https://sndv.xyz).\n\
         .SH COPYRIGHT\n\
         Copyright (c) 2026 Radoslav Sandov. Licensed under the MIT License.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn cli_command_table_has_unique_names_and_all_groups() {
        let mut names = BTreeSet::new();
        for cmd in CLI_COMMANDS {
            assert!(names.insert(cmd.name), "duplicate CLI command {}", cmd.name);
            assert!(!cmd.usage.is_empty());
            assert!(!cmd.summary.is_empty());
        }
        assert!(names.len() >= 22);
        assert!(names.contains("init"));
        assert!(names.contains("prove"));
        assert!(names.contains("resume"));
    }

    #[test]
    fn help_completions_and_man_page_derive_from_single_table() {
        let help = render_help();
        assert!(help.contains(env!("CARGO_PKG_VERSION")));
        assert!(help.contains("Develop:"));
        assert!(help.contains("Verify:"));
        assert!(help.contains("Package & Tooling:"));

        let comps = completion_command_list();
        let man = render_man_page();
        assert!(man.contains(env!("CARGO_PKG_VERSION")));
        for cmd in CLI_COMMANDS {
            assert!(comps.split_whitespace().any(|n| n == cmd.name));
            assert!(man.contains(cmd.usage));
        }
    }
}
