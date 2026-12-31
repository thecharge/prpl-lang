//! Generate small valid programs and predict their effects without either PRPL engine.
use crate::TempWorkspace;
use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, Output};

/// One program and the exact output from the independent model.
#[derive(Debug)]
pub struct Case {
    /// Source to print alongside a failing seed.
    pub source: String,
    /// Expected stdout, including spaces and final newline.
    pub expected: String,
    /// Expected runtime diagnostic and location, including the final newline.
    pub fault: Option<String>,
}

fn cast(a: i64, b: i64) -> Case {
    let high = a + 1;
    let bad = high + b;
    let prefix = vec![a.to_string(); usize::try_from(b).unwrap()].join(",");
    Case {
        fault: None,
        source: format!(
            r"let bad = [{prefix},{bad}] as int(0,{high})[]
if bad is ValidationError {{ print(bad.path) }} else {{ print(`accepted`) }}
let good = [{prefix},{high}] as int(0,{high})[] or exit `bad limit`
print(good[{b}])
"
        ),
        expected: format!("[{b}]\n{high}\n"),
    }
}

fn record(a: i64, b: i64) -> Case {
    Case {
        fault: None,
        source: format!(
            r"type Entry = {{ value: int, inner: {{ n: int }}, data: int[] }}
let mut row: Entry = {{ value: {a}, inner: {{ n: {a} }}, data: [{a}, {b}] }}
let saved = row
row.value += {b}
row.inner.n = {b}
row.data[0] = {b}
print(row.value, row.inner.n, row.data[0], saved.value, saved.inner.n, saved.data[0])
"
        ),
        expected: format!("{} {b} {b} {a} {a} {a}\n", a + b),
    }
}

fn text(a: i64, b: i64, join: bool) -> Case {
    let parts = ["a", "az", "zebra", "apple", "é", "Я", "水", "🌿"];
    let left = parts[usize::try_from(a).unwrap() % parts.len()];
    let right = parts[usize::try_from(b).unwrap() % parts.len()];
    let (body, expected) = if join {
        ("return x + y", format!("{left}{right} {right}{left}\n"))
    } else {
        let best = left.max(right);
        (
            "if x > y { return x }\n    return y",
            format!("{best} {best}\n"),
        )
    };
    Case {
        fault: None,
        source: format!(
            "fn combine(x: text, y: text): text {{\n    {body}\n}}\nprint(combine(`{left}`, `{right}`), combine(`{right}`, `{left}`))\n"
        ),
        expected,
    }
}

fn decimal(a: i64, b: i64, op: u8) -> Case {
    let mut total = a;
    let symbol = ["+", "-", "*"][usize::from(op % 3)];
    for _ in 0..b {
        total = match symbol {
            "+" => total + b,
            "-" => total - b,
            _ => total * b,
        };
    }
    Case {
        fault: None,
        source: format!(
            "let mut x = {a}d\nfor i in 0..{b} {{ x {symbol}= {b} }}\nprint(`{{x}}`)\n"
        ),
        expected: format!("{total}\n"),
    }
}

fn cleanup(a: i64, b: i64, stop: bool) -> Case {
    let op = if stop { "stop" } else { "skip" };
    let pivot = a % b;
    let mut expected = String::new();
    for i in 0..b {
        if i != pivot {
            writeln!(expected, "work{i}").unwrap();
        }
        writeln!(expected, "d{i}").unwrap();
        if stop && i == pivot {
            break;
        }
    }
    writeln!(expected, "closing res{a}\n{a}").unwrap();
    Case {
        fault: None,
        source: format!(
            r"fn task(k: int): int {{
    let name = `res{{k}}`
    defer print(`closing {{name}}`)
    for i in 0..{b} {{
        defer print(`d{{i}}`)
        if i == {pivot} {{ {op} }}
        print(`work{{i}}`)
    }}
    return k
}}
print(task({a}))
"
        ),
        expected,
    }
}

fn list(a: i64, b: i64) -> Case {
    let mut values = vec![a, b];
    for i in 0..b {
        values.push(a - i);
    }
    let at = usize::try_from(a).unwrap() % values.len();
    values[at] += b;
    Case {
        fault: None,
        source: format!(
            r"let mut values = [{a}, {b}]
let saved = values
for i in 0..{b} {{ values = values.push({a} - i) }}
values[{at}] += {b}
print(saved, values)
"
        ),
        expected: format!("[{a}, {b}] {values:?}\n"),
    }
}

fn union(a: i64, b: i64) -> Case {
    Case {
        fault: None,
        source: format!(
            r"type M = int | text
let bad = {a}.5 as M
if bad is ValidationError {{ print(`rejected`) }} else {{ print(`accepted`) }}
let good = {b} as M or exit `expected integer`
print(good)
"
        ),
        expected: format!("rejected\n{b}\n"),
    }
}

fn failure(kind: u8, k: i64) -> (String, String) {
    match kind {
        8 => (
            "return 9223372036854775807 + k".into(),
            "F002: whole-number overflow".into(),
        ),
        9 => (
            "return div(k, k - k)".into(),
            "F004: division by zero".into(),
        ),
        10 => (
            "return [8, 77][k]".into(),
            format!("F003: index {k} out of bounds for length 2"),
        ),
        11 => ("return k % (k - k)".into(), "F004: division by zero".into()),
        12 => (
            "assert(false, `bad {k}`)\n    return k".into(),
            format!("F001: bad {k}"),
        ),
        _ => (
            "let z = [1.0, float(k)] + (for i in 0..3 { yield float(i) })\n    return z.len".into(),
            "F009: array shape mismatch: 2 vs 3".into(),
        ),
    }
}

fn fault(kind: u8, a: i64, lines: usize) -> Case {
    let k = a + 2;
    let (stmt, message) = failure(kind, k);
    let prefix = "\n".repeat(lines);
    Case {
        source: format!(
            r"{prefix}fn task(k: int): int {{
    defer print(`first {{k}}`)
    defer print(`last {{k}}`)
    print(`start {{k}}`)
    {stmt}
}}
print(task({k}))
print(`unreachable`)
"
        ),
        expected: format!("start {k}\nlast {k}\nfirst {k}\n"),
        fault: Some(format!("{message} (line {})\n", lines + 5)),
    }
}

/// Number of independent grammar families. All are replayed in the fixed gate.
pub const FAMILIES: u8 = 14;

/// Only bounded numbers and known language fragments reach the compiler.
pub fn program(data: &[u8]) -> Case {
    let byte = |index: usize| data.get(index).copied().unwrap_or_default();
    let a = i64::from(byte(1) % 31) + 1;
    let b = i64::from(byte(2) % 7) + 1;
    match byte(0) % FAMILIES {
        0 => cast(a, b),
        1 => record(a, b),
        2 => text(a, b, false),
        3 => text(a, b, true),
        4 => decimal(a, b, byte(3)),
        5 => cleanup(a, b, byte(3) & 1 == 1),
        6 => list(a, b),
        7 => union(a, b),
        kind => fault(kind, a, usize::from(byte(2) % 7)),
    }
}

fn matches(output: &Output, expected: &[u8]) -> bool {
    output.status.success() && output.stderr.is_empty() && output.stdout == expected
}

/// Resolve the compiler before either subprocess changes its working directory.
pub fn candidate() -> std::path::PathBuf {
    let compiler = std::env::var_os(prpl_constants::env::BIN).expect("select a candidate CLI");
    Path::new(&compiler)
        .canonicalize()
        .expect("resolve the selected CLI")
}

fn launch(dir: &Path, exe: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("timeout");
    command
        .current_dir(dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env(prpl_constants::env::TMPDIR, dir)
        .args(["--kill-after=2s", "30s"])
        .arg(exe)
        .args(args);
    command
}

// Select a fold which our C generator leaves intact unless PIR optimization ran.
// Require the exact operands in one statement, even for programs which abort later.
fn matches_mode(c: &str, optimize: bool) -> bool {
    let unfolded = c
        .lines()
        .any(|line| line.contains("4117") && line.contains("2603"));
    let folded = c.contains("INT64_C(6720)") || c.contains("pv_int(6720)");
    (unfolded, folded) == (!optimize, optimize)
}

fn compile(cli: &Path, dir: &Path, optimize: bool, seed: &[u8], case: &Case) {
    let mut flags = vec!["build", "--level", "2"];
    if optimize {
        flags.push("--optimize");
    } else {
        flags.push("--no-optimize");
    }
    let mut emit = flags.clone();
    emit.extend(["--emit-c", "case.prpl", "-o", "case.c"]);
    let generated = launch(dir, cli, &emit).output().expect("emit C");
    assert!(
        matches(&generated, b""),
        "seed={seed:?} {emit:?} {generated:?}\n{case:?}"
    );
    let c = std::fs::read_to_string(dir.join("case.c")).expect("read emitted C");
    assert!(
        matches_mode(&c, optimize),
        "wrong PIR mode: seed={seed:?} {emit:?}\n{case:?}"
    );
    flags.extend(["case.prpl", "-o", "out"]);
    let build = launch(dir, cli, &flags).output().expect("build");
    assert!(
        matches(&build, b""),
        "seed={seed:?} {flags:?} {build:?}\n{case:?}"
    );
}

fn check_execution(dir: &Path, exe: &Path, args: &[&str], case: &Case, info: &str) {
    let output = launch(dir, exe, args)
        .output()
        .expect("execute parity program");
    let label = exe.display();
    let expected = case.expected.as_bytes();
    let Some(fault) = &case.fault else {
        assert!(
            matches(&output, expected),
            "{info} {label} {output:?}\n{case:?}"
        );
        return;
    };
    assert!(
        output.status.code() == Some(2)
            && output.stdout == expected
            && output.stderr == fault.as_bytes(),
        "{info} {label} {output:?}\n{case:?}"
    );
    // Separate pipes cannot establish whether a fault was printed ahead of cleanup.
    let path = dir.join("ordered.log");
    let log = std::fs::File::create(&path).expect("create combined log");
    let status = launch(dir, exe, args)
        .stdout(log.try_clone().expect("share log offset"))
        .stderr(log)
        .status()
        .expect("capture effect order");
    assert_eq!(status.code(), Some(2), "{info} {label}\n{case:?}");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        format!("{}{fault}", case.expected),
        "{info} {label}\n{case:?}"
    );
}

/// Check the *built executable* separately from the VM. Include the input on every failure.
pub fn compare(cli: &Path, data: &[u8], optimize: bool) {
    let mut case = program(data);
    // Keep source locations from the generated program. Append the marker
    // after all user statements so it can also detect execution past a fault.
    case.source.push_str("print(4117 + 2603)\n");
    if case.fault.is_none() {
        case.expected.push_str("6720\n");
    }
    let work = TempWorkspace::new("engine-parity");
    work.write_prpl("case.prpl", &case.source);
    let dir = work.path();
    let info = format!("seed={data:?} optimize={optimize}");
    check_execution(
        dir,
        cli,
        &["run", "--vm", "--level", "2", "case.prpl"],
        &case,
        &info,
    );
    compile(cli, dir, optimize, data, &case);
    check_execution(dir, &dir.join("out"), &[], &case, &info);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_extra_and_swapped_pir_modes() {
        for (code, mode) in [("pv_add(4117, 2603)", false), ("pv_int(6720)", true)] {
            assert!(matches_mode(code, mode));
            assert!(!matches_mode(code, !mode));
            assert!(!matches_mode("", mode));
            assert!(!matches_mode("pv_add(4117, 2603); pv_int(6720)", mode));
        }
    }

    #[test]
    fn generator_has_bounded_sources_and_reproducible_oracles() {
        for kind in 0..FAMILIES {
            for byte in 0..=u8::MAX {
                let seed = [kind, byte, byte, byte];
                let case = program(&seed);
                assert!(case.source.len() < 1024 && case.expected.ends_with('\n'));
                assert_eq!(case.expected, program(&seed).expected);
                assert_eq!(case.fault, program(&seed).fault);
                assert_eq!(case.fault.is_some(), kind >= 8);
            }
        }
        assert_eq!(program(&[0, 3, 1]).expected, "[2]\n5\n");
        assert_eq!(program(&[4, 1, 2, 2]).expected, "54\n");
        assert_eq!(
            program(&[5, 0, 2, 1]).expected,
            "work0\nd0\nd1\nclosing res1\n1\n"
        );
    }
}
