//! Exercise the source distributed by `prpl init` before rendering the quickstart
//! and the live-verified agent authoring skill.

use crate::{TestRunConfig, run_test_source};
use prpl_config::readme::{AGENT_LOOP_SOURCE, AgentLoopOutputs};
use prpl_config::starter;
use prpl_diag::Diagnostic;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn verified_quickstart() -> Result<String, Vec<Diagnostic>> {
    render(starter::GREETING, starter::MAIN, starter::UNIT)
}

fn locate_repo_root() -> PathBuf {
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for _ in 0..6 {
        if dir.join("crates").is_dir() && dir.join("Cargo.toml").is_file() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    PathBuf::from(".")
}

fn count_lines_in_dir(dir: &Path, exts: &[&str], files: &mut usize, lines: &mut usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            count_lines_in_dir(&path, exts, files, lines);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| exts.contains(&e))
            && let Ok(text) = fs::read_to_string(&path)
        {
            *files += 1;
            *lines += text.lines().count();
        }
    }
}

fn format_commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Compute deterministic repository `LoC` and footprint statistics directly from workspace files.
pub(crate) fn compute_repo_footprint_markdown(std_mods: usize) -> String {
    let root = locate_repo_root();
    let (mut rs_f, mut rs_l) = (0, 0);
    count_lines_in_dir(&root.join("crates"), &["rs"], &mut rs_f, &mut rs_l);
    let (mut c_f, mut c_l) = (0, 0);
    count_lines_in_dir(
        &root.join("crates/prpl-backend-c11/c_src"),
        &["c", "h"],
        &mut c_f,
        &mut c_l,
    );
    count_lines_in_dir(&root.join("runtime/c11"), &["c", "h"], &mut c_f, &mut c_l);
    let (mut ex_f, mut ex_l) = (0, 0);
    count_lines_in_dir(&root.join("examples"), &["prpl"], &mut ex_f, &mut ex_l);
    let (mut as_f, mut as_l) = (0, 0);
    count_lines_in_dir(&root.join("assets/prpl"), &["prpl"], &mut as_f, &mut as_l);
    let (mut smt_f, mut smt_l) = (0, 0);
    count_lines_in_dir(&root.join("formal/smt"), &["smt2"], &mut smt_f, &mut smt_l);

    format!(
        "Auto-computed by `prpl doc --readme` from live repository sources:\n\n\
| Component | Files / Count | Lines of Code |\n\
| --- | ---: | ---: |\n\
| Rust compiler & tooling (`crates/**/*.rs`) | {} | {} |\n\
| Pure-MIT ISO C11 runtime (`c_src/`, `runtime/c11/`) | {} | {} |\n\
| Shipped PRPL examples (`examples/**/*.prpl`) | {} | {} |\n\
| Conformance & E2E PRPL assets (`assets/prpl/**/*.prpl`) | {} | {} |\n\
| Standard library modules (`std/*`) | {} modules | — |\n\
| Formal Z3 SMT-LIB proofs (`formal/smt/*.smt2`) | {} | {} |\n",
        format_commas(rs_f),
        format_commas(rs_l),
        format_commas(c_f),
        format_commas(c_l),
        format_commas(ex_f),
        format_commas(ex_l),
        format_commas(as_f),
        format_commas(as_l),
        std_mods,
        format_commas(smt_f),
        format_commas(smt_l),
    )
}

/// Run the closed-loop agent verification commands against a fresh temporary PRPL
/// project and render both `prpl-agent-authoring` and `prpl-agent-verify-loop` skills.
pub(crate) fn verified_agent_loop() -> Result<(String, String), Vec<Diagnostic>> {
    let cli = locate_prpl_cli();
    let workspace = TempWorkspace::new("prpl-agent-loop")?;
    run_cli(&cli, workspace.path(), &["init", "hello"])?;

    let manifest_path = workspace.path().join("hello/pkg.toml");
    let manifest = fs::read_to_string(&manifest_path)
        .map_err(|e| agent_failure("hello/pkg.toml", &e.to_string()))?;
    fs::write(&manifest_path, manifest.replace("level = 1", "level = 2"))
        .map_err(|e| agent_failure("hello/pkg.toml", &e.to_string()))?;

    let verify_path = workspace.path().join("hello/verify.prpl");
    fs::write(&verify_path, AGENT_LOOP_SOURCE)
        .map_err(|e| agent_failure("hello/verify.prpl", &e.to_string()))?;

    let sig = run_cli(&cli, workspace.path(), &["sig", "hello"])?;
    let fmt = run_cli(
        &cli,
        workspace.path(),
        &["fmt", "--check", "hello/verify.prpl"],
    )?;
    let check = run_cli(
        &cli,
        workspace.path(),
        &["check", "--json", "hello/verify.prpl"],
    )?;
    let test = run_cli(
        &cli,
        workspace.path(),
        &["test", "--vm", "--json", "hello/verify.prpl"],
    )?;
    let prove = run_cli(&cli, workspace.path(), &["prove", "hello/verify.prpl"])?;
    let sec = run_cli(
        &cli,
        workspace.path(),
        &["sec", "--json", "hello/verify.prpl"],
    )?;

    let outputs = AgentLoopOutputs {
        sig: &sig,
        fmt: &fmt,
        check: &check,
        test: &test,
        prove: &prove,
        sec: &sec,
    };
    Ok((
        prpl_config::readme::agent_authoring_skill(&outputs),
        prpl_config::readme::agent_verify_loop_skill(&outputs),
    ))
}

fn locate_prpl_cli() -> PathBuf {
    let bin_name = format!("prpl{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe() {
        if exe.file_stem().and_then(|s| s.to_str()) == Some("prpl") {
            return exe;
        }
        let sibling = exe.with_file_name(&bin_name);
        if sibling.is_file() {
            return sibling;
        }
        if let Some(parent_bin) = exe
            .parent()
            .and_then(Path::parent)
            .map(|dir| dir.join(&bin_name))
            .filter(|path| path.is_file())
        {
            return parent_bin;
        }
    }
    PathBuf::from(bin_name)
}

fn run_cli(cli: &Path, cwd: &Path, args: &[&str]) -> Result<String, Vec<Diagnostic>> {
    let label = format!("prpl {}", args.join(" "));
    let output = Command::new(cli)
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| agent_failure(&label, &e.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(agent_failure(&label, detail));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        return Err(agent_failure(&label, stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn agent_failure(step: &str, detail: &str) -> Vec<Diagnostic> {
    vec![prpl_diag::documentation::doc_test_failure(
        "hello/verify.prpl",
        1,
        step,
        detail,
    )]
}

struct TempWorkspace(PathBuf);

impl TempWorkspace {
    fn new(prefix: &str) -> Result<Self, Vec<Diagnostic>> {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).map_err(|e| agent_failure(prefix, &e.to_string()))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn render(implementation: &str, main: &str, unit: &str) -> Result<String, Vec<Diagnostic>> {
    let program = parse(&format!("{implementation}\n{main}"), "main.prpl");
    if !program.diags.is_empty() {
        return Err(program.diags);
    }
    let run = run_program(&program.program, &VmConfig::default());
    if run.exit_code != 0 {
        return Err(vec![prpl_diag::documentation::starter_execution(
            run.exit_code,
        )]);
    }
    let suite = run_test_source(
        "main_test.prpl",
        &format!("{implementation}\n{unit}"),
        &TestRunConfig::default(),
    );
    if !suite.diagnostics.is_empty() {
        return Err(suite.diagnostics);
    }
    if suite.cases.is_empty() {
        return Err(vec![prpl_diag::documentation::missing_starter_test()]);
    }
    let mut results = Vec::new();
    for case in suite.cases {
        if !case.passed {
            return Err(vec![prpl_diag::documentation::doc_test_failure(
                "main_test.prpl",
                1,
                &case.name,
                case.error.as_deref().unwrap_or(&case.name),
            )]);
        }
        results.push(case.status_line());
    }
    Ok(prpl_config::readme::first_project(
        &run.stdout,
        &results.join("\n"),
        implementation,
        unit,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quickstart_requires_a_passing_test_and_reports_the_actual_program_output() {
        let implementation = "fn value(): int { return 7 }";
        let main = "print(value())";
        assert!(render(implementation, main, "").is_err());
        assert!(
            render(
                implementation,
                main,
                "test `value` { assert(false, `wrong`) }"
            )
            .is_err()
        );
        let page = render(
            implementation,
            main,
            "test `value` { assert(value() == 7, `seven`) }",
        )
        .unwrap();
        assert!(page.contains("```text\n7\n```"));
        assert!(page.contains("PASS value"));
    }
}
