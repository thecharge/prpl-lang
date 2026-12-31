//! GitHub Actions workflow contract indexer for Gate #6 (`gate_ci_workflow_contracts`).
//!
//! Enforces 6 fail-closed CI contracts driven by `tooling/standards/ci_policy.toml`:
//! 1. Trigger lock (`workflow_dispatch` only on release workflows)
//! 2. Expression context scope (`runner.*` / `secrets.*`)
//! 3. Retired runners (e.g. `macos-14` banned via `ci_policy.toml`)
//! 4. 40-char lowercase hex SHA pinning on all external `uses:` actions
//! 5. Zero `${{ inputs.* }}` interpolation inside `run:` shell commands
//! 6. Zero banned CLI flags (`--clobber`)

use crate::graph::HyperGraph;
use prpl_constants::graph::{CI_POLICY_TOML_REL, EDGE_IDX_CI_WORKFLOW};
use serde::Deserialize;
use std::path::Path;

/// Typed CI workflow policy loaded from `tooling/standards/ci_policy.toml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub(super) struct CiPolicy {
    pub(super) release_workflow_globs: Vec<String>,
    pub(super) allowed_release_triggers: Vec<String>,
    pub(super) retired_runners: Vec<String>,
    pub(super) banned_cli_flags: Vec<String>,
    pub(super) require_sha_pin: bool,
    pub(super) ban_inputs_in_run: bool,
}

#[derive(Deserialize)]
struct CiPolicyFile {
    ci_policy: Option<CiPolicy>,
}

impl Default for CiPolicy {
    fn default() -> Self {
        Self {
            release_workflow_globs: vec!["release".to_string()],
            allowed_release_triggers: vec!["workflow_dispatch".to_string()],
            retired_runners: vec![
                "macos-14".to_string(),
                "macos-13".to_string(),
                "macos-12".to_string(),
                "macos-11".to_string(),
                "ubuntu-20.04".to_string(),
                "ubuntu-18.04".to_string(),
                "windows-2019".to_string(),
            ],
            banned_cli_flags: vec!["--clobber".to_string()],
            require_sha_pin: true,
            ban_inputs_in_run: true,
        }
    }
}

impl CiPolicy {
    /// Load `tooling/standards/ci_policy.toml` from `root`, falling back to defaults.
    pub(super) fn load(root: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(root.join(CI_POLICY_TOML_REL)) else {
            return Self::default();
        };
        toml::from_str::<CiPolicyFile>(&raw)
            .ok()
            .and_then(|f| f.ci_policy)
            .unwrap_or_default()
    }

    fn is_release_workflow(&self, rel: &str) -> bool {
        let fname = Path::new(rel)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(rel);
        self.release_workflow_globs
            .iter()
            .any(|g| fname.contains(g.as_str()))
    }
}

struct WorkflowScanState {
    in_on: bool,
    on_indent: usize,
    in_steps: bool,
    steps_indent: usize,
    in_run_block: bool,
    run_indent: usize,
}

/// Index a `.github/workflows/*.{yml,yaml}` file into `idx:ci_workflow` hyperedges.
pub(super) fn index_file(
    graph: &mut HyperGraph,
    policy: &CiPolicy,
    rel: &str,
    file_key: &str,
    bytes: &[u8],
) {
    if !is_workflow_yaml(rel) {
        return;
    }
    let src = String::from_utf8_lossy(bytes);
    let findings = scan_workflow(policy, rel, &src);
    if findings.is_empty() {
        graph.add_edge(&[EDGE_IDX_CI_WORKFLOW, file_key, "ci_ok"], 1, 0);
        return;
    }
    for (rule, line, detail) in findings {
        let tag = format!("ci_violation:{rule}:line:{line}:{detail}");
        graph.add_edge(&[EDGE_IDX_CI_WORKFLOW, file_key, &tag], 1, 0);
    }
}

fn is_workflow_yaml(rel: &str) -> bool {
    rel.starts_with(".github/workflows/")
        && Path::new(rel)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("yml") || e.eq_ignore_ascii_case("yaml"))
}

fn scan_workflow(policy: &CiPolicy, rel: &str, src: &str) -> Vec<(&'static str, usize, String)> {
    let is_release = policy.is_release_workflow(rel);
    let mut findings = Vec::new();
    let mut state = WorkflowScanState {
        in_on: false,
        on_indent: 0,
        in_steps: false,
        steps_indent: 0,
        in_run_block: false,
        run_indent: 0,
    };

    for (idx, raw_line) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start_matches(' ').len();
        update_section_state(&mut state, indent, trimmed);

        if state.in_run_block {
            check_run_line(policy, line_no, trimmed, &mut findings);
            continue;
        }
        if is_release && state.in_on {
            check_trigger_line(policy, &state, indent, line_no, trimmed, &mut findings);
        }
        check_context_scope(&state, line_no, trimmed, &mut findings);
        check_retired_runner(policy, line_no, trimmed, &mut findings);
        if policy.require_sha_pin {
            check_action_sha_pin(line_no, trimmed, &mut findings);
        }
        check_inline_run_and_flags(policy, line_no, trimmed, &mut findings);
    }
    findings
}

fn update_section_state(state: &mut WorkflowScanState, indent: usize, trimmed: &str) {
    if state.in_run_block && indent <= state.run_indent {
        state.in_run_block = false;
    }
    if state.in_on && indent <= state.on_indent {
        state.in_on = false;
    }
    if state.in_steps && indent <= state.steps_indent && !trimmed.starts_with('-') {
        state.in_steps = false;
    }
    if trimmed == "on:" || trimmed.starts_with("on: ") {
        state.in_on = true;
        state.on_indent = indent;
    } else if trimmed == "steps:" {
        state.in_steps = true;
        state.steps_indent = indent;
    }
    let bare = trimmed.trim_start_matches("- ").trim();
    if let Some(rest) = bare.strip_prefix("run:") {
        let val = rest.trim();
        if val.starts_with('|') || val.starts_with('>') {
            state.in_run_block = true;
            state.run_indent = indent;
        }
    }
}

fn check_trigger_line(
    policy: &CiPolicy,
    state: &WorkflowScanState,
    indent: usize,
    line_no: usize,
    trimmed: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    if let Some(rest) = trimmed.strip_prefix("on:") {
        let inline = rest.trim();
        if !inline.is_empty() {
            for trig in extract_inline_triggers(inline) {
                if !policy.allowed_release_triggers.iter().any(|a| a == &trig) {
                    findings.push((
                        "ci_trigger_lock",
                        line_no,
                        format!("disallowed trigger {trig}"),
                    ));
                }
            }
        }
        return;
    }
    if indent == state.on_indent + 2
        && let Some(key) = trimmed.split(':').next().map(str::trim)
        && !key.is_empty()
        && !policy.allowed_release_triggers.iter().any(|a| a == key)
    {
        findings.push((
            "ci_trigger_lock",
            line_no,
            format!("disallowed trigger {key}"),
        ));
    }
}

fn extract_inline_triggers(inline: &str) -> Vec<String> {
    inline
        .trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn check_context_scope(
    state: &WorkflowScanState,
    line_no: usize,
    trimmed: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    let bare = trimmed.trim_start_matches("- ").trim();
    if !state.in_steps && trimmed.contains("runner.") {
        findings.push((
            "ci_context_scope",
            line_no,
            "runner.* context referenced outside steps".to_string(),
        ));
    }
    let disallowed_secret_key = bare.starts_with("if:")
        || bare.starts_with("runs-on:")
        || bare.starts_with("group:")
        || !state.in_steps;
    if disallowed_secret_key && trimmed.contains("secrets.") {
        findings.push((
            "ci_context_scope",
            line_no,
            "secrets.* context referenced in restricted scope".to_string(),
        ));
    }
}

fn check_retired_runner(
    policy: &CiPolicy,
    line_no: usize,
    trimmed: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    for runner in &policy.retired_runners {
        if contains_token(trimmed, runner) {
            findings.push((
                "ci_retired_runner",
                line_no,
                format!("retired runner `{runner}` is banned by ci_policy.toml"),
            ));
        }
    }
}

fn contains_token(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = idx == 0 || !is_runner_char(bytes[idx - 1]);
        let after_ok = end == bytes.len() || !is_runner_char(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_runner_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.'
}

fn check_action_sha_pin(
    line_no: usize,
    trimmed: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    let bare = trimmed.trim_start_matches("- ").trim();
    let Some(rest) = bare.strip_prefix("uses:") else {
        return;
    };
    let val = rest
        .split('#')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    if val.is_empty() || val.starts_with("./") || val.starts_with("docker://") {
        return;
    }
    let valid_sha = val.rsplit_once('@').is_some_and(|(_, rev)| {
        rev.len() == 40 && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    });
    if !valid_sha {
        findings.push((
            "ci_action_sha_pin",
            line_no,
            format!("action `{val}` must be pinned to a 40-char lowercase hex SHA"),
        ));
    }
}

fn check_inline_run_and_flags(
    policy: &CiPolicy,
    line_no: usize,
    trimmed: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    let bare = trimmed.trim_start_matches("- ").trim();
    if let Some(rest) = bare.strip_prefix("run:") {
        check_run_line(policy, line_no, rest.trim(), findings);
        return;
    }
    for flag in &policy.banned_cli_flags {
        if trimmed.contains(flag.as_str()) {
            findings.push(("ci_no_clobber", line_no, format!("banned flag `{flag}`")));
        }
    }
}

fn check_run_line(
    policy: &CiPolicy,
    line_no: usize,
    line: &str,
    findings: &mut Vec<(&'static str, usize, String)>,
) {
    if policy.ban_inputs_in_run && has_inputs_interpolation(line) {
        findings.push((
            "ci_inputs_in_run",
            line_no,
            "direct ${{ inputs.* }} interpolation inside run: is forbidden".to_string(),
        ));
    }
    for flag in &policy.banned_cli_flags {
        if line.contains(flag.as_str()) {
            findings.push(("ci_no_clobber", line_no, format!("banned flag `{flag}`")));
        }
    }
}

fn has_inputs_interpolation(line: &str) -> bool {
    let mut rest = line;
    while let Some(idx) = rest.find("${{") {
        let after = &rest[idx + 3..];
        let expr = after.split("}}").next().unwrap_or(after);
        if expr.contains("inputs.") {
            return true;
        }
        rest = after;
    }
    false
}
