//! Single-source CLI command specification (`Task 17.4`):
//! drives `prpl --help` (grouped by workflow), `prpl completions`, and `prpl help --man` / `man/prpl.1`.

use prpl_constants::{PRPL_AUTHOR, PRPL_LICENSE, PRPL_WEBSITE};
use std::fmt::Write as _;

/// Check documented value options before dispatching to commands with side effects.
pub fn invalid_option<'a>(command: &str, args: &'a [String]) -> Option<&'a str> {
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        if flag == "--" {
            break;
        }
        if let Some((option, _)) = flag.split_once('=')
            && option.starts_with('-')
            && documented_option(command, option)
        {
            return Some(option);
        }
        if !requires_value(command, flag) {
            continue;
        }
        let Some(value) = args.next().filter(|v| !v.is_empty() && !v.starts_with('-')) else {
            return Some(flag);
        };
        if !valid_value(flag, value) {
            return Some(flag);
        }
    }
    None
}

fn documented_option(command: &str, option: &str) -> bool {
    CLI_COMMANDS.iter().any(|spec| {
        spec.name == command
            && spec
                .usage
                .split([' ', '[', ']', '|'])
                .any(|token| token == option)
    })
}

fn requires_value(command: &str, flag: &str) -> bool {
    matches!(
        (command, flag),
        ("check" | "run" | "build" | "profile", "--level")
            | ("run" | "profile" | "build", "--otel" | "--otel-out")
            | ("run", "--backend")
            | (
                "build",
                "-o" | "--backend"
                    | "--target"
                    | "--tls"
                    | "--mcu"
                    | "--arch"
                    | "--slab-bytes"
                    | "--gpu-format"
                    | "--profile"
            )
            | ("check", "--profile")
            | ("sec" | "audit", "--profile" | "--cbom")
            | (
                "update",
                "--verify"
                    | "--host"
                    | "--trust-key"
                    | "--payload"
                    | "--provenance"
                    | "--health-cmd",
            )
            | ("test", "--tier" | "--filter" | "--seed" | "--timeout-ms")
            | ("mcp", "--root" | "--timeout-ms")
            | ("config", "--board")
            | ("profile", "--flamegraph")
            | ("publish", "--registry" | "--branch")
            | ("version", "--set" | "--pre" | "--baseline")
            | ("spell", "--dict" | "--exclude")
            | (
                "quality",
                "--format" | "--semver-baseline" | "--profile" | "--output"
            )
            | ("graph", "--db" | "--base" | "--jobs" | "--min-score")
    )
}

fn valid_value(flag: &str, value: &str) -> bool {
    match flag {
        "--level" => value.parse().is_ok_and(crate::manifest::valid_level),
        "--otel" => crate::cluster::valid_otel_mode(value),
        "--tier" => matches!(value, "unit" | "integration" | "e2e"),
        "--seed" => value.parse::<u64>().is_ok(),
        "--timeout-ms" => value.parse::<u32>().is_ok_and(|ms| ms > 0),
        "--filter" => !value.is_empty(),
        _ => true,
    }
}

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
        usage: "prpl run [--vm | --backend c11|llvm] [--optimize] [--tree-shake] [--otel <mode>] [--otel-out <path>] [--level N] <file.prpl>",
        summary: "Run with C11, LLVM or the reference VM",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "build",
        usage: "prpl build <file.prpl> [--level N] [--tree-shake] [--optimize] [--target T] [--mcu M] [--backend B] [--gpu-format F] [--profile P] [--fips] [--container] [-o <out>]",
        summary: "Compile native, LLVM SIMD, HDL, WASM, embedded, GPU, or OCI targets",
        group: CommandGroup::Develop,
    },
    CliCommandSpec {
        name: "fmt",
        usage: "prpl fmt [--check|--stdout] [--max-depth N] <path>",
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
        name: "mcp",
        usage: "prpl mcp [--root <dir>] [--timeout-ms <n>]",
        summary: "Start read-only stdio NDJSON Model Context Protocol (MCP) server",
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
        usage: "prpl check [--json] [--level N] [--profile P] <file|directory>",
        summary: "Run static type, soundness, level, and security checks",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "test",
        usage: "prpl test [--vm] [--json] [--tier unit|integration|e2e] [--filter name] [--seed n] [--timeout-ms n] [--fuzz] [--coverage] [--ci|--update] <file|directory>",
        summary: "Run @unit, @integration, and @e2e test suites",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "config",
        usage: "prpl config [--json|--markdown] [--board <file.toml>]",
        summary: "Show compiler defaults or inspect a board's peripheral declarations",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "diag",
        usage: "prpl diag [code|--json|--markdown]",
        summary: "Look up a diagnostic or show the catalog",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "prove",
        usage: "prpl prove <file.prpl> [--accept-bounded]",
        summary: "Check proof blocks with Z3",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "graph",
        usage: "prpl graph <index|gates|policy|fix|mutate|release-plan|clones|supply-chain|triage|propagate|fuzz-targets|fuzz-ingest|snapshot|drift|impact|affected|closure|compact-check|export-gbdt-smt|debt|ingest-receipt|cache-check|cache-record|gc|status> [--db <path>] [--json]",
        summary: "Query, index, gate, policy-check, fix, mutate, and cache via the embedded SQLite hypergraph",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "mutate",
        usage: "prpl mutate <file.prpl>",
        summary: "Run mutation testing with E044 exclusion audit",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "quality",
        usage: "prpl quality [--gate] [--format text|json|sarif|html] [--profile standard|strict|enterprise|safety] [--semver-baseline <surface.json>] [--output <file>] [dir]",
        summary: "Compute complexity, SQALE debt, duplication, architecture, supply-chain, and quality gate scorecards",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "sec",
        usage: "prpl sec [--json] [--profile P] [--cbom <out>] <file.prpl>",
        summary: "Run AppSec taint, secret, crypto, CBOM, freeze, and license audit",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "otlp",
        usage: "prpl otlp <port>",
        summary: "Send JSON lines from stdin to a local OTLP HTTP trace receiver",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "profile",
        usage: "prpl profile [--native] [--flamegraph <out>] [--slots] [--otel <mode>] [--otel-out <path>] [--json] <file>",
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
        usage: "prpl audit [--json|--sbom|--licenses|--strict] [--profile P] [--cbom <out>]",
        summary: "Review packages, licenses, SBOM/CBOM, escape hatches, and security",
        group: CommandGroup::Verify,
    },
    CliCommandSpec {
        name: "spell",
        usage: "prpl spell [--check|--fix|--json] [--dict <file>] [--exclude <pattern>] [path]",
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
        usage: "prpl version [--explain] [--auto] [--pre <channel>] [--set <bump>] [--json]",
        summary: "Plan the next package version from public API changes",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "publish",
        usage: "prpl publish [--registry dir] [--branch b]",
        summary: "Check package rules and tests before writing to a local registry",
        group: CommandGroup::Package,
    },
    CliCommandSpec {
        name: "update",
        usage: "prpl update <inspect|verify|install> <manifest.json> [--trust-key <key>] [--payload <file>] [--provenance <file>] [--host <host.json>] [--health-cmd <cmd>] [--json]",
        summary: "Inspect or verify signed Ed25519+SLSA OTA update bundles against a pinned trust key",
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

const GROUPS: [(&str, CommandGroup); 3] = [
    ("Develop", CommandGroup::Develop),
    ("Verify", CommandGroup::Verify),
    ("Package & Tooling", CommandGroup::Package),
];

/// Render the option reference from the same command inventory used by the manual.
pub fn command_guide() -> String {
    let mut commands = String::new();
    for (name, group) in GROUPS {
        let _ = writeln!(commands, "## {name} Commands\n");
        for spec in CLI_COMMANDS.iter().filter(|spec| spec.group == group) {
            let _ = writeln!(commands, "- `{}` — {}.", spec.usage, spec.summary);
        }
        commands.push('\n');
    }
    format!(
        include_str!("../templates/cli-guide.md.in"),
        commands = commands.trim_end(),
    )
}

/// Render grouped workflow help text.
pub fn render_help() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let mut out = format!(
        "prpl {ver} — PRPL by {PRPL_AUTHOR} ({PRPL_WEBSITE}, {PRPL_LICENSE} License)\n\
         Compiled zero-GC systems language\n"
    );
    for (label, group) in GROUPS {
        let _ = writeln!(out, "\n{label}:");
        for cmd in CLI_COMMANDS.iter().filter(|c| c.group == group) {
            let _ = writeln!(out, "  {:<46} {}", cmd.usage, cmd.summary);
        }
    }
    out
}

/// Render the developer reference using the same tested starter as the README.
pub fn developer_reference(quickstart: &str) -> String {
    developer_reference_with_stdlib(
        quickstart,
        "See `docs/skills/prpl-stdlib/SKILL.md` for the full `std/*` catalog.",
    )
}

/// Render the developer reference with the live `std/*` module catalog.
pub fn developer_reference_with_stdlib(quickstart: &str, stdlib_modules: &str) -> String {
    let mut commands = String::new();
    for cmd in CLI_COMMANDS {
        let _ = writeln!(commands, "- `{}` — {}.", cmd.usage, cmd.summary);
    }
    format!(
        include_str!("../templates/readme/llms.md.in"),
        version = env!("CARGO_PKG_VERSION"),
        author = PRPL_AUTHOR,
        license = PRPL_LICENSE,
        stdlib_modules = stdlib_modules.trim_end(),
        quickstart = quickstart.trim_end(),
        commands = commands.trim_end(),
    )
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
    let _ = write!(
        out,
        ".SH EXIT STATUS\n\
         0 success, 1 check/test failure, 2 runtime fault, 3 compile/usage error, 4 internal error.\n\
         .SH AUTHOR\n\
         PRPL by {PRPL_AUTHOR} ({PRPL_WEBSITE}).\n\
         .SH COPYRIGHT\n\
         Copyright (c) 2026 {PRPL_AUTHOR}. Licensed under the {PRPL_LICENSE} License.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn values_are_scoped_to_the_command_and_stop_before_program_arguments() {
        for (command, option, bad, good) in [
            ("check", "--level", "4", "3"),
            ("test", "--tier", "integrationx", "integration"),
            ("run", "--otel", "files", "file"),
        ] {
            let invalid = [option.to_owned(), bad.to_owned()];
            assert_eq!(invalid_option(command, &invalid), Some(option));
            assert_eq!(invalid_option(command, &invalid[..1]), Some(option));
            assert_eq!(invalid_option(command, &[option.into(), good.into()]), None);
            assert_eq!(
                invalid_option("run", &["--".into(), option.into(), bad.into()]),
                None
            );
        }
    }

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

#[test]
fn options_require_the_right_command_and_a_separate_nonempty_value() {
    for value in ["", "--vm", "-1"] {
        assert_eq!(
            invalid_option("run", &["--otel-out".into(), value.into()]),
            Some("--otel-out")
        );
    }
    assert_eq!(
        invalid_option("run", &["--level=2".into()]),
        Some("--level")
    );
    for (command, arg) in [
        ("init", "--level=2"),
        ("run", "--unknown=2"),
        ("run", "main.prpl"),
    ] {
        assert_eq!(invalid_option(command, &[arg.into()]), None);
    }
}

#[test]
fn guides_place_each_command_under_its_own_heading() {
    let guide = command_guide();
    let help = render_help();
    let reference = developer_reference("prpl init sample\n");
    assert!(reference.contains("prpl init sample"));
    for (name, group) in GROUPS {
        let section = guide
            .split_once(&format!("## {name} Commands\n"))
            .unwrap()
            .1
            .split("\n## ")
            .next()
            .unwrap();
        let usage = help
            .split_once(&format!("\n{name}:\n"))
            .unwrap()
            .1
            .split("\n\n")
            .next()
            .unwrap();
        for spec in CLI_COMMANDS {
            let item = format!("- `{}` — {}.", spec.usage, spec.summary);
            assert_eq!(
                section.lines().any(|line| line == item),
                spec.group == group,
                "{item}"
            );
            let entry = format!("  {:<46} {}", spec.usage, spec.summary);
            assert_eq!(
                usage.lines().any(|line| line == entry),
                spec.group == group,
                "{entry}"
            );
            assert!(reference.contains(&item));
        }
    }
}
