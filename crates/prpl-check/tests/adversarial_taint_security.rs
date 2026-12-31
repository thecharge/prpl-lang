#![forbid(unsafe_code)]
//! Adversarial taint-analysis regression tests for `os.run`, `fs.*`, and `db.query_with` (`E016`).

use prpl_check::compliance::check_compliance_with_policy;
use prpl_pkg::ComplianceConfig;

fn e016_lines(snippet: &str) -> Vec<usize> {
    let source = format!("let tainted = env(`USER_INPUT`) or `safe`\n{snippet}");
    let parsed = prpl_syntax::parse(&source, "adv_taint.prpl");
    assert!(parsed.diags.is_empty(), "{source}\n{:?}", parsed.diags);
    let (_, diags) = check_compliance_with_policy(
        &parsed.program,
        &ComplianceConfig::for_level(2),
        2,
        "adv_taint.prpl",
    );
    diags
        .iter()
        .filter(|d| d.code == "E016")
        .map(|d| d.line)
        .collect()
}

#[test]
fn os_run_flags_tainted_command_variable_shell_piped_and_script_interpreters() {
    let cases = [
        "os.run(tainted, [])",
        "os.run(tainted)",
        "os.run_opts(tainted, [], {})",
        "tainted |> os.run([])",
        "tainted |> os.run",
        "`sh` |> os.run([`-c`, tainted])",
        "let sh = `sh`\nos.run(sh, [`-c`, tainted])",
        "os.run(`python`, [`-c`, tainted])",
        "os.run(`python3`, [`-c`, tainted])",
        "os.run(`/usr/bin/python3`, [`-c`, tainted])",
        "os.run(`node`, [`-e`, tainted])",
        "os.run(`node`, [`--eval`, tainted])",
        "os.run(`perl`, [`-e`, tainted])",
        "os.run(`ruby`, [`-e`, tainted])",
        "os.run(`php`, [`-r`, tainted])",
        "os.run(`env`, [`python3`, `-c`, tainted])",
    ];
    for case in cases {
        let hits = e016_lines(case);
        assert!(!hits.is_empty(), "expected E016 for: {case}");
    }
}

#[test]
fn fs_sinks_flag_tainted_paths_and_allow_tainted_write_contents() {
    let tainted_path_cases = [
        "fs.remove(tainted)",
        "fs.remove_all(tainted)",
        "fs.rename(tainted, `dst.txt`)",
        "fs.rename(`src.txt`, tainted)",
        "fs.copy(tainted, `dst.txt`)",
        "fs.copy(`src.txt`, tainted)",
        "fs.mkdir(tainted)",
        "fs.mkdir_all(tainted)",
        "fs.read(tainted)",
        "fs.read_bytes(tainted)",
        "fs.write(tainted, `ok`)",
        "fs.write_bytes(tainted, [1])",
        "fs.append(tainted, `ok`)",
        "fs.symlink(tainted, `link`)",
        "fs.symlink(`target`, tainted)",
        "fs.chmod(tainted, 420)",
        "read(tainted)",
    ];
    for case in tainted_path_cases {
        let hits = e016_lines(case);
        assert!(!hits.is_empty(), "expected E016 for: {case}");
    }

    for safe in [
        "fs.write(`fixed.txt`, tainted)",
        "fs.append(`fixed.txt`, tainted)",
        "fs.read(`fixed.txt`)",
        "read(`fixed.txt`)",
    ] {
        let hits = e016_lines(safe);
        assert!(hits.is_empty(), "unexpected E016 for: {safe} ({hits:?})");
    }
}

#[test]
fn db_query_with_checks_sql_in_both_two_arg_and_three_arg_forms() {
    assert!(!e016_lines("db.query_with(tainted, [1])").is_empty());
    assert!(!e016_lines("db.query_with(`handle`, tainted, [1])").is_empty());
    assert!(e016_lines("db.query_with(`SELECT $1`, [tainted])").is_empty());
    assert!(e016_lines("db.query_with(`handle`, `SELECT $1`, [tainted])").is_empty());
}
