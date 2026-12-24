//! Tests for Tasks 13.1, 13.2, and 13.3:
//! - Multiline backtick template literals with `{expr}`, unescaped quotes, and `\` escapes
//! - Nested record/array destructuring (`...rest` in any position, defaults, mixed nesting)
//! - Comprehensive array/text indexing (`arr[-1]`, `arr[1:3]`, `arr[0..3]`, `arr[1...2]`, `arr[-2:]`)
//! - Day-1 attributes and methods across `list`, `text`, `int`, `float`, `bool`, and `record`.

use prpl_check::check_program;
use prpl_syntax::{format_source, parse};
use prpl_vm::{VmConfig, run_program};

fn run_checked(src: &str) -> String {
    let parsed = parse(src, "ergonomics.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "ergonomics.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(
        out.exit_code, 0,
        "vm failed: stdout={} stderr={} fault={:?}",
        out.stdout, out.stderr, out.fault
    );
    out.stdout
}

#[test]
fn nested_consumers_resume_their_lexical_scope() {
    let src = r"fn rows(): yield int {
    let total = 99
    yield 2
    yield total
}
fn sum(): int {
    let mut total = 1
    for x in rows() {
        for y in rows() {
            total = total + x + y
        }
    }
    return total
}
print(sum())
";
    assert_eq!(run_checked(src), "405\n");
}

#[test]
fn task_13_1_backtick_template_literals_multiline_quotes_and_escapes() {
    let src = r#"let name = `Ada`
let raw = `C:\\Users\\\{name}\\n"raw" & 'PRPL'`
let msg = `Hello "{name}" & 'PRPL'
Line 2 with \{literal\}`
print(raw)
print(msg)
"#;
    let formatted = format_source(src);
    assert_eq!(format_source(&formatted), formatted);
    let stdout = run_checked(src);
    assert_eq!(
        stdout,
        "C:\\Users\\{name}\\n\"raw\" & 'PRPL'\nHello \"Ada\" & 'PRPL'\nLine 2 with {literal}\n"
    );
}

#[test]
fn task_13_2_nested_record_and_array_destructuring() {
    let src = r"
let some_obj = {
    key: `val`,
    another_key: { some_sub_key: 42 },
    some_key: [1, 2, 3, 4, 5],
}
let { key, another_key: { some_sub_key: some_other_name } } = some_obj
let { some_key: [_, ...tail] } = some_obj
let [head, ...mid, last] = [10, 20, 30, 40, 50]
let [a, b = 99] = [7]
print(`{key}:{some_other_name}`)
print(tail)
print(`{head}:{mid}:{last}:{a}:{b}`)
";
    let stdout = run_checked(src);
    assert_eq!(stdout, "val:42\n[2, 3, 4, 5]\n10:[20, 30, 40]:50:7:99\n");
}

#[test]
fn task_13_3_comprehensive_array_indexing_slicing_and_core_type_methods() {
    let src = r"
let arr = [10, 20, 30, 40, 50]
print(arr[1], arr[-1], arr[1:3], arr[0..3], arr[1..=2], arr[0..=3], arr[-2..], arr[..-1])
print(arr.len, arr.is_empty, arr.first, arr.last)
print(arr.map((x) => x * 2).filter((x) => x >= 60))
print(arr.reduce(0, (a, b) => a + b), arr.contains(30), arr.index_of(40), arr.reverse().take(2))
print([3, 1, 2, 1].sort().unique().join(`-`))

let s = `  Hello PRPL  `
print(s.trim().upper(), s.trim().lower(), s.trim().split(` `).len, `PRPL`[-1], `PRPL`[1..=2])

let n = -7
print(n.abs, n.is_odd, n.sign, n.clamp(-5, 5), 5.to_text())

let f = -3.7
print(f.abs, f.floor, f.ceil, f.round, 9.0.sqrt())

let rec = { a: 1, b: 2 }
print(rec.keys, rec.has(`a`), rec.get(`c`, 99), rec.merge({ c: 3 }).len)
";
    let stdout = run_checked(src);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        lines[0],
        "20 50 [20, 30] [10, 20, 30] [20, 30] [10, 20, 30, 40] [40, 50] [10, 20, 30, 40]"
    );
    assert_eq!(lines[1], "5 false 10 50");
    assert_eq!(lines[2], "[60, 80, 100]");
    assert_eq!(lines[3], "150 true 3 [50, 40]");
    assert_eq!(lines[4], "1-2-3");
    assert_eq!(lines[5], "HELLO PRPL hello prpl 2 L RP");
    assert_eq!(lines[6], "7 true -1 -5 5");
    assert_eq!(lines[7], "3.7 -4 -3 -4 3.0");
    assert_eq!(lines[8], "[\"a\", \"b\"] true 99 3");
}

#[test]
fn task_13_3_negative_out_of_bounds_still_traps_f003() {
    let parsed = parse("let xs = [1, 2]\nprint(xs[-3])\n", "oob.prpl");
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 2);
    assert_eq!(out.fault.as_ref().map(|f| f.code), Some("F003"));
}

#[test]
fn task_17_1_iterable_streamable_text_level1_enum_and_mem_limit_units() {
    // Level 1 gate MUST allow enum + if ... is cleanly
    let l1_src = r"
enum Status { Ready, Failed(text) }
let st = Status.Failed(`disk`)
let mut label = ``
if st is Status.Failed(msg) {
    label = msg
}
print(label)
";
    let l1_parsed = parse(l1_src, "l1_enum.prpl");
    assert!(
        l1_parsed.diags.is_empty(),
        "parse diags: {:?}",
        l1_parsed.diags
    );
    let l1_gate = prpl_check::check_level_gates(&l1_parsed.program, 1, "l1_enum.prpl");
    assert!(l1_gate.is_empty(), "Level 1 enum gate failed: {l1_gate:?}");

    let src = r"
use `std/mem`

enum Status { Ready, Failed(text) }
let st = Status.Failed(`disk`)
let mut label = ``
if st is Status.Failed(msg) {
    label = msg
}

let letters = for ch in `PRPL` {
    yield `{ch}.`
}

let piped = `a b c d` |> filter(c => c != ` `) |> map(c => c.upper()) |> take(3)
let chunked = `abcdefg`.chunks(3)
let inc_range = 1..=4
let mut sum_inc = 0
for i in 1..=4 {
    sum_inc += i
}
let xs = [10, 20, 30, 40]
let budget_res = mem.limit(1<MB>) {
    return xs[1..=-1]
}
print(label, letters.join(``), piped, chunked, inc_range, sum_inc, budget_res)
";
    let parsed = parse(src, "t17_1.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "t17_1.prpl");
    let errs: Vec<_> = checked
        .diags
        .iter()
        .filter(|d| d.severity == prpl_diag::Severity::Error)
        .collect();
    assert!(errs.is_empty(), "check errors: {errs:?}");
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 0, "vm failed: {:?}", out.fault);
    assert_eq!(
        out.stdout,
        "disk P.R.P.L. [\"A\", \"B\", \"C\"] [\"abc\", \"def\", \"g\"] [1, 2, 3, 4] 10 [20, 30, 40]\n"
    );

    // Negative static tests for mem.limit invalid budget string / invalid physical unit / negative size
    for (bad, expect_code) in [
        (
            "use `std/mem`\nlet _ = mem.limit(`bogus`, () => 1)\n",
            "E045",
        ),
        (
            "use `std/mem`\nlet _ = mem.limit(14<m>) { return 1 }\n",
            "E012",
        ),
        (
            "use `std/mem`\nlet _ = mem.limit(-1<MB>) { return 1 }\n",
            "E045",
        ),
    ] {
        let p = parse(bad, "bad_mem.prpl");
        assert!(p.diags.is_empty(), "parse diags: {:?}", p.diags);
        let diags = prpl_check::check_soundness_passes(&p.program, "bad_mem.prpl");
        assert!(
            diags.iter().any(|d| d.code == expect_code),
            "expected {expect_code} for `{bad}`, got: {diags:?}"
        );
    }
}
