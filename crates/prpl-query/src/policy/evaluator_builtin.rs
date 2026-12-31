//! Generic `PatternEvaluator` (`evaluator = "pattern"`) and fail-closed
//! `ExternalPluginEvaluator` (`evaluator = "external_plugin"`).
//!
//! Zero hardcoded domain check names: every pattern, path, exclusion, guard, and
//! requirement is authored purely in off-codebase TOML policy packs.
//! All paths are canonicalized and jailed inside `workspace_root`; `external_plugin`
//! requires explicit `ctx.allow_external_plugins == true` opt-in.

use super::evaluator::{
    PolicyContext, PolicyEvalResult, PolicyEvaluator, param_bool, param_str, param_str_list,
    param_u64,
};
use super::evaluator_prpl::parse_prpl_verdict_json;
use super::schema::{EvaluatorKind, PolicyRule};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Maximum file size (4 MiB) scanned by `PatternEvaluator` to prevent OOM `DoS`.
const MAX_PATTERN_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Shell executables forbidden as `external_plugin` commands.
const FORBIDDEN_PLUGIN_SHELLS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "csh",
    "tcsh",
    "cmd",
    "cmd.exe",
    "powershell",
    "pwsh",
];

/// Sensitive environment variables stripped before spawning any `external_plugin`.
const STRIPPED_PLUGIN_ENV_VARS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "AWS_SECRET_ACCESS_KEY",
    "GITHUB_TOKEN",
    "GH_TOKEN",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "PRPL_REGISTRY_TOKEN",
];

/// Generic pure-TOML file/code pattern scanner (`forbid`/`require`/`require_guard`).
#[derive(Debug, Default)]
pub struct PatternEvaluator;

impl PolicyEvaluator for PatternEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::Pattern
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Ok(canon_root) = fs::canonicalize(ctx.workspace_root) else {
            return PolicyEvalResult::error("failed to canonicalize workspace_root");
        };
        let (files, missing_paths) =
            match resolve_pattern_files(rule, ctx.workspace_root, &canon_root) {
                Ok(pair) => pair,
                Err(err) => return PolicyEvalResult::error(err),
            };
        if !missing_paths.is_empty() {
            return PolicyEvalResult::fail(
                format!("{} required path(s) missing", missing_paths.len()),
                missing_paths,
            );
        }
        let require_exists = param_bool(rule, "require_exists").unwrap_or(false);
        let forbids = collect_needles(rule, "forbid", "forbid_any");
        let requires = collect_needles(rule, "require", "require_all");
        if forbids.is_empty() && requires.is_empty() && !require_exists {
            return PolicyEvalResult::error(format!(
                "pattern rule '{}' must specify forbid/forbid_any, require/require_all, or require_exists",
                rule.id
            ));
        }

        let mut findings = Vec::new();
        if !forbids.is_empty() {
            scan_forbid_patterns(rule, &canon_root, &files, &forbids, &mut findings);
        }
        if !requires.is_empty() {
            scan_require_patterns(rule, &canon_root, &files, &requires, &mut findings);
        }

        if findings.is_empty() {
            PolicyEvalResult::pass(format!("scanned {} file(s); 0 violations", files.len()))
        } else {
            PolicyEvalResult::fail(
                format!(
                    "{} pattern violation(s) across {} file(s)",
                    findings.len(),
                    files.len()
                ),
                findings,
            )
        }
    }
}

fn resolve_pattern_files(
    rule: &PolicyRule,
    workspace_root: &Path,
    canon_root: &Path,
) -> Result<(BTreeSet<PathBuf>, Vec<String>), String> {
    let rel_paths = param_str_list(rule, "paths");
    if rel_paths.is_empty() {
        let msg = format!(
            "pattern rule '{}' missing required non-empty array param 'paths'",
            rule.id
        );
        return Err(msg);
    }
    let exts = param_str_list(rule, "extensions");
    let excludes = param_str_list(rule, "exclude_paths");
    let require_exists = param_bool(rule, "require_exists").unwrap_or(false);

    let mut missing_paths = Vec::new();
    let mut files = BTreeSet::new();
    for rel in &rel_paths {
        let raw = Path::new(rel);
        if raw.is_absolute()
            || raw
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        {
            let msg = format!("pattern rule '{}' rejected unsafe path '{rel}'", rule.id);
            return Err(msg);
        }
        let full = workspace_root.join(raw);
        if !full.exists() {
            if require_exists {
                missing_paths.push(format!("missing required path '{rel}'"));
            }
            continue;
        }
        let Ok(canon_entry) = fs::canonicalize(&full) else {
            let msg = format!("pattern rule '{}' failed to canonicalize '{rel}'", rule.id);
            return Err(msg);
        };
        if !canon_entry.starts_with(canon_root) {
            let msg = format!("pattern rule '{}' rejected symlink escape '{rel}'", rule.id);
            return Err(msg);
        }
        collect_matching_files(&canon_entry, canon_root, &exts, &excludes, &mut files);
    }
    Ok((files, missing_paths))
}

fn collect_needles(rule: &PolicyRule, single_key: &str, list_key: &str) -> Vec<String> {
    let mut out = param_str_list(rule, list_key);
    if let Some(single) = param_str(rule, single_key) {
        out.push(single.to_owned());
    }
    out
}

fn read_bounded_file(file: &Path) -> Option<String> {
    let meta = fs::metadata(file).ok()?;
    if meta.len() > MAX_PATTERN_FILE_BYTES {
        return None;
    }
    fs::read_to_string(file).ok()
}

fn scan_forbid_patterns(
    rule: &PolicyRule,
    root: &Path,
    files: &BTreeSet<PathBuf>,
    forbids: &[String],
    findings: &mut Vec<String>,
) {
    let allow_lines = param_str_list(rule, "allow_lines_matching");
    let ignore_comments = param_bool(rule, "ignore_comments").unwrap_or(false);
    let word_boundary = param_bool(rule, "word_boundary").unwrap_or(false);
    let require_guard = param_str(rule, "require_guard");

    for file in files {
        let Some(content) = read_bounded_file(file) else {
            continue;
        };
        let label = rel_label(file, root);
        scan_file_forbids(
            &label,
            &content,
            forbids,
            &allow_lines,
            ignore_comments,
            word_boundary,
            require_guard,
            findings,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn scan_file_forbids(
    label: &str,
    content: &str,
    forbids: &[String],
    allow_lines: &[String],
    ignore_comments: bool,
    word_boundary: bool,
    require_guard: Option<&str>,
    findings: &mut Vec<String>,
) {
    let mut guard_stack: Vec<bool> = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in content.lines().enumerate() {
        let trimmed = raw_line.trim();
        if ignore_comments && update_block_comment(trimmed, &mut in_block_comment) {
            continue;
        }
        if let Some(guard) = require_guard
            && trimmed.starts_with('#')
        {
            update_guard_stack(trimmed, guard, &mut guard_stack);
            continue;
        }
        if ignore_comments && (trimmed.starts_with("//") || trimmed.starts_with('#')) {
            continue;
        }
        if allow_lines.iter().any(|ok| raw_line.contains(ok.as_str())) {
            continue;
        }
        let code = if ignore_comments {
            strip_inline_comment(raw_line)
        } else {
            raw_line
        };
        if require_guard.is_some() && guard_stack.iter().any(|&g| g) {
            continue;
        }
        for needle in forbids {
            if matches_needle(code, needle.as_str(), word_boundary) {
                findings.push(format!("{label}:{}: forbidden '{needle}'", idx + 1));
            }
        }
    }
}

fn matches_needle(haystack: &str, needle: &str, word_boundary: bool) -> bool {
    if !word_boundary {
        return haystack.contains(needle);
    }
    let bytes = haystack.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let prev_is_ident = abs > 0 && is_ident_byte(bytes[abs - 1]);
        if !prev_is_ident {
            return true;
        }
        start = abs + 1;
    }
    false
}

const fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn update_block_comment(trimmed: &str, in_block: &mut bool) -> bool {
    if *in_block {
        if trimmed.contains("*/") {
            *in_block = false;
        }
        return true;
    }
    if trimmed.starts_with("/*") {
        if !trimmed.contains("*/") {
            *in_block = true;
        }
        return true;
    }
    false
}

fn strip_inline_comment(line: &str) -> &str {
    let no_sl = line.split("//").next().unwrap_or(line);
    no_sl.split("/*").next().unwrap_or(no_sl)
}

fn update_guard_stack(trimmed: &str, guard: &str, stack: &mut Vec<bool>) {
    if trimmed.starts_with("#if") {
        stack.push(trimmed.contains(guard));
    } else if trimmed.starts_with("#elif") {
        let _ = stack.pop();
        stack.push(trimmed.contains(guard));
    } else if trimmed.starts_with("#else") {
        if let Some(last) = stack.last_mut() {
            *last = false;
        }
    } else if trimmed.starts_with("#endif") {
        let _ = stack.pop();
    }
}

fn scan_require_patterns(
    rule: &PolicyRule,
    root: &Path,
    files: &BTreeSet<PathBuf>,
    requires: &[String],
    findings: &mut Vec<String>,
) {
    let scope = param_str(rule, "require_scope").unwrap_or("each_file");
    if files.is_empty() {
        findings.push("no matching files found for required pattern check".to_owned());
        return;
    }
    if scope == "any_file" {
        let mut found = vec![false; requires.len()];
        for file in files {
            if let Some(content) = read_bounded_file(file) {
                for (i, needle) in requires.iter().enumerate() {
                    if !found[i] && content.contains(needle.as_str()) {
                        found[i] = true;
                    }
                }
            }
        }
        for (i, needle) in requires.iter().enumerate() {
            if !found[i] {
                findings.push(format!("required pattern '{needle}' not found in any file"));
            }
        }
        return;
    }
    for file in files {
        let Some(content) = read_bounded_file(file) else {
            continue;
        };
        let label = rel_label(file, root);
        for needle in requires {
            if !content.contains(needle.as_str()) {
                findings.push(format!("{label}: missing required pattern '{needle}'"));
            }
        }
    }
}

fn rel_label(file: &Path, root: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn collect_matching_files(
    path: &Path,
    canon_root: &Path,
    exts: &[String],
    excludes: &[String],
    out: &mut BTreeSet<PathBuf>,
) {
    let Ok(canon) = fs::canonicalize(path) else {
        return;
    };
    if !canon.starts_with(canon_root) {
        return;
    }
    let label = rel_label(&canon, canon_root);
    if excludes.iter().any(|ex| label.contains(ex.as_str())) {
        return;
    }
    if canon.is_file() {
        if exts.is_empty()
            || canon
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| exts.iter().any(|want| want == ext))
        {
            out.insert(canon);
        }
        return;
    }
    let Ok(entries) = fs::read_dir(&canon) else {
        return;
    };
    for entry in entries.flatten() {
        collect_matching_files(&entry.path(), canon_root, exts, excludes, out);
    }
}

/// Built-in fail-closed evaluator for `evaluator = "external_plugin"` rules.
///
/// Disabled by default (`ctx.allow_external_plugins == false`); rejects shell
/// interpreters, path-traversal commands, and strips sensitive env vars.
#[derive(Debug, Default)]
pub struct ExternalPluginEvaluator;

impl PolicyEvaluator for ExternalPluginEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::ExternalPlugin
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        if !ctx.allow_external_plugins {
            return PolicyEvalResult::error(format!(
                "external_plugin rule '{}' blocked: pass --allow-plugins to opt in",
                rule.id
            ));
        }
        let Some(cmd_name) = param_str(rule, "command") else {
            return PolicyEvalResult::error(format!(
                "external_plugin rule '{}' missing string param 'command'",
                rule.id
            ));
        };
        if let Err(msg) = validate_plugin_command(cmd_name) {
            return PolicyEvalResult::error(msg);
        }
        let args = param_str_list(rule, "args");
        let timeout_ms = param_u64(rule, "timeout_ms").unwrap_or(5_000).max(1);
        let mut cmd = Command::new(cmd_name);
        cmd.args(&args)
            .current_dir(ctx.workspace_root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for var in STRIPPED_PLUGIN_ENV_VARS {
            cmd.env_remove(var);
        }
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                return PolicyEvalResult::error(format!(
                    "failed to spawn plugin '{cmd_name}': {err}"
                ));
            }
        };
        wait_plugin_child(child, cmd_name, timeout_ms)
    }
}

fn validate_plugin_command(cmd_name: &str) -> Result<(), String> {
    let trimmed = cmd_name.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        let msg =
            format!("external_plugin command '{cmd_name}' rejected: path traversal forbidden");
        return Err(msg);
    }
    let lower = trimmed.to_ascii_lowercase();
    if FORBIDDEN_PLUGIN_SHELLS.contains(&lower.as_str()) {
        let msg =
            format!("external_plugin command '{cmd_name}' rejected: shell interpreters forbidden");
        return Err(msg);
    }
    Ok(())
}

fn wait_plugin_child(
    mut child: std::process::Child,
    cmd_name: &str,
    timeout_ms: u64,
) -> PolicyEvalResult {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child.wait_with_output().ok();
                let stdout = output
                    .as_ref()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                    .unwrap_or_default();
                if status.success() {
                    if stdout.starts_with('{') {
                        return parse_prpl_verdict_json(&stdout, cmd_name);
                    }
                    return PolicyEvalResult::pass(format!("plugin '{cmd_name}' succeeded"));
                }
                let stderr = output
                    .as_ref()
                    .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_owned())
                    .unwrap_or_default();
                return PolicyEvalResult::error(format!(
                    "plugin '{cmd_name}' exited with status {status}: {stderr}"
                ));
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return PolicyEvalResult::error(format!(
                    "plugin '{cmd_name}' timed out after {timeout_ms}ms"
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(err) => {
                let _ = child.kill();
                return PolicyEvalResult::error(format!(
                    "failed waiting on plugin '{cmd_name}': {err}"
                ));
            }
        }
    }
}
