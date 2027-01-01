//! Rust `compiletest`-style `ui`/`compile-fail` diagnostic snapshot suite (`Task 14.1`).
//!
//! Runs every `.prpl` fixture under `tests/ui/` and compares normalized `.stderr` and
//! `--json` outputs against checked-in snapshots. Set `PRPL_BLESS=1` to update snapshots.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

#[derive(Debug, Clone)]
struct UiDirective {
    mode: String,
    level: Option<String>,
    expected_exit: i32,
}

fn parse_directives(src: &str) -> UiDirective {
    let mut mode = "check".to_owned();
    let mut level = None;
    let mut expected_exit = 1;
    for line in src.lines() {
        let Some(rest) = line.strip_prefix("//@") else {
            continue;
        };
        let rest = rest.trim();
        if let Some(val) = rest.strip_prefix("mode:") {
            val.trim().clone_into(&mut mode);
        } else if let Some(val) = rest.strip_prefix("level:") {
            level = Some(val.trim().to_owned());
        } else if let Some(val) = rest.strip_prefix("exit:") {
            expected_exit = val.trim().parse().unwrap_or(1);
        }
    }
    UiDirective {
        mode,
        level,
        expected_exit,
    }
}

fn normalize_output(raw: &str, ui_dir: &Path, root: &Path) -> String {
    let ui_str = ui_dir.display().to_string();
    let root_str = root.display().to_string();
    raw.replace("\r\n", "\n")
        .replace(&ui_str, "$UI_DIR")
        .replace(&root_str, "$ROOT")
}

fn unified_diff(expected: &str, actual: &str, label: &str) -> String {
    let exp_lines: Vec<&str> = expected.lines().collect();
    let act_lines: Vec<&str> = actual.lines().collect();
    let mut out = format!("--- expected ({label})\n+++ actual ({label})\n");
    let max_len = exp_lines.len().max(act_lines.len());
    for i in 0..max_len {
        let e = exp_lines.get(i).copied();
        let a = act_lines.get(i).copied();
        if e != a {
            if let Some(el) = e {
                let _ = writeln!(out, "-{}: {el}", i + 1);
            }
            if let Some(al) = a {
                let _ = writeln!(out, "+{}: {al}", i + 1);
            }
        }
    }
    out
}

fn compare_or_bless(snap_path: &Path, actual: &str, bless: bool) -> Result<(), String> {
    if bless {
        fs::write(snap_path, actual)
            .map_err(|e| format!("failed to bless {}: {e}", snap_path.display()))?;
        return Ok(());
    }
    let expected = fs::read_to_string(snap_path).map_err(|e| {
        format!(
            "missing snapshot {} (run with PRPL_BLESS=1 to create): {e}",
            snap_path.display()
        )
    })?;
    if expected != actual {
        return Err(format!(
            "UI diagnostic snapshot mismatch for {}:\n{}",
            snap_path.display(),
            unified_diff(&expected, actual, &snap_path.display().to_string())
        ));
    }
    Ok(())
}

fn run_ui_case(path: &Path, ui_dir: &Path, root: &Path, bless: bool) {
    let src = fs::read_to_string(path).expect("read ui fixture");
    let dir = parse_directives(&src);

    let mut cmd = Command::new(prpl_bin());
    cmd.current_dir(root);
    if dir.mode == "run-vm" {
        cmd.args(["run", "--vm"]);
        if let Some(ref lvl) = dir.level {
            cmd.args(["--level", lvl]);
        }
        cmd.arg(path);
    } else {
        cmd.arg("check");
        if let Some(ref lvl) = dir.level {
            cmd.args(["--level", lvl]);
        }
        cmd.arg(path);
    }
    let out = cmd.output().expect("execute prpl ui case");
    let code = out.status.code().unwrap_or(-1);
    assert_eq!(
        code,
        dir.expected_exit,
        "unexpected exit code for {} (stdout={}, stderr={})",
        path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr_norm = normalize_output(&String::from_utf8_lossy(&out.stderr), ui_dir, root);
    let stderr_snap = path.with_extension("stderr");
    compare_or_bless(&stderr_snap, &stderr_norm, bless).unwrap_or_else(|e| panic!("{e}"));

    if dir.mode == "check" {
        let mut jcmd = Command::new(prpl_bin());
        jcmd.current_dir(root).args(["check", "--json"]);
        if let Some(ref lvl) = dir.level {
            jcmd.args(["--level", lvl]);
        }
        jcmd.arg(path);
        let jout = jcmd.output().expect("execute prpl check --json");
        let combined = if jout.stdout.is_empty() {
            String::from_utf8_lossy(&jout.stderr).to_string()
        } else {
            String::from_utf8_lossy(&jout.stdout).to_string()
        };
        let json_norm = normalize_output(&combined, ui_dir, root);
        let parsed: serde_json::Value =
            serde_json::from_str(json_norm.trim()).unwrap_or_else(|e| {
                panic!(
                    "invalid JSON diagnostic for {}: {e}\n{json_norm}",
                    path.display()
                )
            });
        assert!(
            parsed.is_object() || parsed.is_array(),
            "expected structured JSON diagnostic for {}",
            path.display()
        );
        let json_snap = path.with_extension("json");
        compare_or_bless(&json_snap, &json_norm, bless).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn ui_diagnostic_snapshots_match() {
    let root = repo_root();
    let ui_dir = root.join("tests/ui");
    let bless = std::env::var(prpl_constants::env::BLESS).ok().as_deref() == Some("1");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&ui_dir)
        .expect("read tests/ui")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("prpl"))
        .collect();
    fixtures.sort();
    assert!(
        fixtures.len() >= 8,
        "expected at least 8 UI diagnostic fixtures in {}",
        ui_dir.display()
    );
    for fixture in fixtures {
        run_ui_case(&fixture, &ui_dir, &root, bless);
    }
}

#[test]
fn mutated_snapshot_fails_closed_with_unified_diff() {
    let ws = prpl_test_support::TempWorkspace::new("ui_diff_neg");
    let snap = ws.write_file("sample.stderr", "error[E005]: expected int, got text\n");
    let err = compare_or_bless(&snap, "error[E005]: expected int, got bool\n", false)
        .expect_err("mutated snapshot must fail closed");
    assert!(err.contains("--- expected"), "missing diff header: {err}");
    assert!(err.contains("+++ actual"), "missing diff header: {err}");
    assert!(
        err.contains("-1: error[E005]: expected int, got text"),
        "{err}"
    );
    assert!(
        err.contains("+1: error[E005]: expected int, got bool"),
        "{err}"
    );
}
