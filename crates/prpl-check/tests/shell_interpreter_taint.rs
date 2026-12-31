#![forbid(unsafe_code)]
//! Regression tests for Security C (Task 15.3): `os.run` shell-interpreter taint detection (`E016`)
//! while preserving plain non-shell `os.run` invocations as safe.

use prpl_check::compliance::check_compliance_with_policy;
use prpl_pkg::ComplianceConfig;

fn check_e016_lines(snippet: &str) -> Vec<usize> {
    let source = format!("let user = env(`USER_INPUT`) or `safe`\n{snippet}");
    let parsed = prpl_syntax::parse(&source, "shell_taint.prpl");
    assert!(parsed.diags.is_empty(), "{source}\n{:?}", parsed.diags);
    let (_, diags) = check_compliance_with_policy(
        &parsed.program,
        &ComplianceConfig::for_level(2),
        2,
        "shell_taint.prpl",
    );
    diags
        .iter()
        .filter(|d| d.code == "E016")
        .map(|d| d.line)
        .collect()
}

#[test]
fn shell_interpreter_taint_flags_all_shell_exec_variants_with_e016() {
    let dangerous_cases = [
        "os.run(`sh`, [`-c`, user])",
        "os.run(`/bin/sh`, [`-c`, user])",
        "os.run(`bash`, [`-c`, user])",
        "os.run(`/usr/bin/bash`, [`-lc`, user])",
        "os.run(`dash`, [`-c`, user])",
        "os.run(`zsh`, [`-c`, user])",
        "os.run(`ksh`, [`-c`, user])",
        "os.run(`fish`, [`-c`, user])",
        "os.run(`/usr/bin/env`, [`sh`, `-c`, user])",
        "os.run(`env`, [`bash`, `-c`, user])",
        "os.run(`cmd`, [`/c`, user])",
        "os.run(`cmd.exe`, [`/C`, user])",
        "os.run(`cmd.exe`, [`/k`, user])",
        "os.run(`powershell`, [`-Command`, user])",
        "os.run(`powershell.exe`, [`-c`, user])",
        "os.run(`pwsh`, [`-EncodedCommand`, user])",
        "let argv = [`-c`, user]\nos.run(`sh`, argv)",
    ];

    for case in dangerous_cases {
        let hits = check_e016_lines(case);
        assert!(
            !hits.is_empty(),
            "expected E016 for tainted shell invocation: {case}"
        );
    }
}

#[test]
fn shell_interpreter_taint_allows_plain_non_shell_and_untainted_os_run() {
    let safe_cases = [
        "os.run(`echo`, [user])",
        "os.run(`/bin/echo`, [user])",
        "os.run(`ls`, [`-la`, user])",
        "os.run(`git`, [`status`, user])",
        "os.run(`sh`, [`-c`, `echo hello`])",
        "os.run(`bash`, [`-c`, `pwd`])",
        "os.run(`cmd`, [`/c`, `dir`])",
        "os.run(`powershell`, [`-Command`, `Get-Date`])",
        "os.run(`/usr/bin/env`, [`echo`, user])",
    ];

    for case in safe_cases {
        let hits = check_e016_lines(case);
        assert!(
            hits.is_empty(),
            "unexpected E016 for safe os.run call: {case} (lines: {hits:?})"
        );
    }
}
