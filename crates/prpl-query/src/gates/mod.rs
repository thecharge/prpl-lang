//! Gate #10: Permanent Anti-Regression & Security Invariants (`prpl graph gates --strict`).
//!
//! Statically scans repository invariants to prevent previously caught release-blocking
//! regressions from ever re-entering the tree:
//! 1. Unguarded `(__int128)` or AArch64-only `vmaxvq_u8` in `crates/prpl-backend-c11/c_src/`
//! 2. Vacuous `1'b1` SVA fallback in `crates/prpl-backend-hdl/src/`
//! 3. Silent `except ValueError:` benchmark fallbacks in `scripts/build_pages.py`
//! 4. `trusted_pubkeys` enforcement across all signature algorithms in `crates/prpl-pkg/src/fetch/signature.rs`
//! 5. Presence and JSON validity of `security/release_baseline.json`

use crate::repo_index::GateViolation;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Run Gate #10 anti-regression & security invariant checks over `root`.
pub fn gate_anti_regression_invariants(root: &Path, violations: &mut Vec<GateViolation>) {
    check_c11_portable_guards(root, violations);
    check_hdl_no_vacuous_sva_fallback(root, violations);
    check_pages_no_silent_value_error(root, violations);
    check_signature_trusted_pubkeys_coverage(root, violations);
    check_release_baseline_json(root, violations);
}

fn collect_files_with_ext(dir: &Path, exts: &[&str], out: &mut BTreeSet<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_with_ext(&path, exts, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| exts.contains(&e))
        {
            out.insert(path);
        }
    }
}

fn strip_c_line_comment(line: &str) -> &str {
    let no_sl = line.split("//").next().unwrap_or(line);
    no_sl.split("/*").next().unwrap_or(no_sl)
}

fn update_pp_guard_stack(trimmed: &str, stack: &mut Vec<u8>) {
    if trimmed.starts_with("#if") {
        let mut mask = 0u8;
        if trimmed.contains("__SIZEOF_INT128__") {
            mask |= 1;
        }
        if trimmed.contains("__aarch64__") {
            mask |= 2;
        }
        stack.push(mask);
    } else if trimmed.starts_with("#elif") {
        let _ = stack.pop();
        let mut mask = 0u8;
        if trimmed.contains("__SIZEOF_INT128__") {
            mask |= 1;
        }
        if trimmed.contains("__aarch64__") {
            mask |= 2;
        }
        stack.push(mask);
    } else if trimmed.starts_with("#else") {
        if let Some(last) = stack.last_mut() {
            *last = 0;
        }
    } else if trimmed.starts_with("#endif") {
        let _ = stack.pop();
    }
}

fn scan_c_file_for_unguarded_extensions(
    rel: &str,
    content: &str,
    violations: &mut Vec<GateViolation>,
) {
    let mut stack: Vec<u8> = Vec::new();
    let mut in_block_comment = false;
    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") && !trimmed.contains("*/") {
            in_block_comment = true;
            continue;
        }
        if trimmed.starts_with('#') {
            update_pp_guard_stack(trimmed, &mut stack);
            continue;
        }
        let code = strip_c_line_comment(raw_line);
        let active_mask = stack.iter().fold(0u8, |acc, &m| acc | m);
        if (code.contains("(__int128)") || code.contains("__int128 ")) && (active_mask & 1) == 0 {
            violations.push(GateViolation {
                rule: "c11_unguarded_int128".to_owned(),
                subject: format!("{rel}:{line_no}"),
                detail: "unguarded `__int128` in C11 runtime (must be guarded by `defined(__SIZEOF_INT128__)`)".to_owned(),
            });
        }
        if code.contains("vmaxvq_u8") && (active_mask & 2) == 0 {
            violations.push(GateViolation {
                rule: "c11_unguarded_aarch64_intrinsic".to_owned(),
                subject: format!("{rel}:{line_no}"),
                detail: "AArch64-only `vmaxvq_u8` intrinsic not guarded by `defined(__aarch64__)`"
                    .to_owned(),
            });
        }
    }
}

fn check_c11_portable_guards(root: &Path, violations: &mut Vec<GateViolation>) {
    let c_src = root.join("crates/prpl-backend-c11/c_src");
    if !c_src.is_dir() {
        return;
    }
    let mut files = BTreeSet::new();
    collect_files_with_ext(&c_src, &["c", "h"], &mut files);
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        scan_c_file_for_unguarded_extensions(&rel, &content, violations);
    }
}

fn check_hdl_no_vacuous_sva_fallback(root: &Path, violations: &mut Vec<GateViolation>) {
    let hdl_src = root.join("crates/prpl-backend-hdl/src");
    if !hdl_src.is_dir() {
        return;
    }
    let mut files = BTreeSet::new();
    collect_files_with_ext(&hdl_src, &["rs"], &mut files);
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            if trimmed.contains("unwrap_or_else(|| \"1'b1\"")
                || trimmed.contains("unwrap_or(\"1'b1\")")
            {
                violations.push(GateViolation {
                    rule: "hdl_vacuous_sva_fallback".to_owned(),
                    subject: format!("{rel}:{}", idx + 1),
                    detail: "vacuous `1'b1` SVA fallback forbidden; fail closed on unsupported prove expressions".to_owned(),
                });
            }
        }
    }
}

fn check_pages_no_silent_value_error(root: &Path, violations: &mut Vec<GateViolation>) {
    let rel = "scripts/build_pages.py";
    let path = root.join(rel);
    let Ok(content) = fs::read_to_string(&path) else {
        return;
    };
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("except ValueError:") {
            violations.push(GateViolation {
                rule: "pages_silent_value_error".to_owned(),
                subject: format!("{rel}:{}", idx + 1),
                detail:
                    "silent `except ValueError:` benchmark fallback forbidden in build_pages.py"
                        .to_owned(),
            });
        }
    }
}

fn check_signature_trusted_pubkeys_coverage(root: &Path, violations: &mut Vec<GateViolation>) {
    let rel = "crates/prpl-pkg/src/fetch/signature.rs";
    let path = root.join(rel);
    let Ok(content) = fs::read_to_string(&path) else {
        return;
    };
    for algo in ["\"ed25519\"", "\"ml-dsa-87\"", "\"ed25519+ml-dsa-87\""] {
        let Some(pos) = content.find(algo) else {
            continue;
        };
        let window_end = (pos + 400).min(content.len());
        let window = &content[pos..window_end];
        if !window.contains("trusted_pubkeys") {
            violations.push(GateViolation {
                rule: "signature_missing_trusted_pubkeys".to_owned(),
                subject: rel.to_owned(),
                detail: format!(
                    "signature algorithm arm {algo} does not enforce `trusted_pubkeys`"
                ),
            });
        }
    }
}

fn check_release_baseline_json(root: &Path, violations: &mut Vec<GateViolation>) {
    let rel = "security/release_baseline.json";
    let path = root.join(rel);
    let Ok(raw) = fs::read_to_string(&path) else {
        violations.push(GateViolation {
            rule: "release_baseline_missing".to_owned(),
            subject: rel.to_owned(),
            detail: "missing permanent release baseline file `security/release_baseline.json`"
                .to_owned(),
        });
        return;
    };
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
        violations.push(GateViolation {
            rule: "release_baseline_invalid_json".to_owned(),
            subject: rel.to_owned(),
            detail: "invalid JSON in `security/release_baseline.json`".to_owned(),
        });
        return;
    };
    if !doc
        .get("baseline_version")
        .is_some_and(serde_json::Value::is_string)
        || !doc.get("metrics").is_some_and(serde_json::Value::is_object)
        || !doc
            .get("tolerances")
            .is_some_and(serde_json::Value::is_object)
    {
        violations.push(GateViolation {
            rule: "release_baseline_schema".to_owned(),
            subject: rel.to_owned(),
            detail: "`security/release_baseline.json` must contain `baseline_version`, `tolerances`, and `metrics`".to_owned(),
        });
    }
}
