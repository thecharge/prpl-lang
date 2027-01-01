use super::{cmd_graph, graph_help_text};
use prpl_constants::graph::EXIT_OK;

#[test]
fn graph_help_flags_exit_zero() {
    for flag in ["--help", "-h", "help"] {
        assert_eq!(
            cmd_graph(&[flag.to_string()]),
            EXIT_OK,
            "expected EXIT_OK for `prpl graph {flag}`"
        );
    }
}

#[test]
fn graph_help_text_lists_core_subcommands() {
    let text = graph_help_text();
    for required in [
        "index",
        "status",
        "gates [--strict]",
        "policy [list|check|test|explain|enable|disable]",
        "affected",
        "test-crates",
        "mutate",
        "release-plan",
        "snapshot",
    ] {
        assert!(
            text.contains(required),
            "graph help text missing `{required}`:\n{text}"
        );
    }
}
