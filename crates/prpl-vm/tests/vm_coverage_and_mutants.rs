//! Comprehensive unit & edge-case tests for `prpl-vm` covering `value.rs`,
//! `builtins_rt.rs`, `eval.rs`, `validate.rs`, and `sim.rs`.

use prpl_syntax::parse;
use prpl_vm::{SimulatedAllocator, Value, VmConfig, VmFault, run_program, show_value};
use std::collections::BTreeMap;

fn run_with_cfg(src: &str, cfg: &VmConfig) -> prpl_vm::VmOutcome {
    let parsed = parse(src, "cov.prpl");
    assert!(parsed.diags.is_empty(), "parse failed: {:?}", parsed.diags);
    run_program(&parsed.program, cfg)
}

fn run(src: &str) -> prpl_vm::VmOutcome {
    run_with_cfg(src, &VmConfig::default())
}

#[test]
fn all_std_and_core_builtins_behave_accurately() {
    let src = r"
print(bits.and(12, 10))
print(bits.or(12, 10))
print(bits.xor(12, 10))
print(bits.wrap_add(10, 5))
print(html.escape(`<b>a&b</b>`))
print(text.trim(`  hi  `))
print(text.split(`a,b,c`, `,`))
print(stats.median([3.0, 1.0, 2.0]))
print(byte_len(`é`))
print(len(`é`))
print(abs(-7))
print(abs(-2.5))
print(sqrt(9.0))
print(round(2.6))
print(floor(2.9))
print(int(3.9))
print(int(true))
print(int(`42`))
print(float(4))
print(sum([1, 2, 3]))
print(sum([1.5, 2.5]))
print(mean([2.0, 4.0]))
print(sort([3.0, 1.0, 2.0]))
print(sort([3, 1, 2]))
print(upper(`ab`))
print(lower(`AB`))
print(first([9, 8]))
print(take([1, 2, 3, 4], 2))
print(collect([5, 6]))
print(map([1, 2], x => x + 10))
print(filter([1, 2, 3, 4], x => x > 2))
print(alloc_bytes() >= 0)
";
    let out = run(src);
    assert_eq!(out.exit_code, 0, "fault: {:?}", out.fault);
    let lines: Vec<&str> = out.stdout.lines().collect();
    let expected = [
        "8",
        "14",
        "6",
        "15",
        "&lt;b&gt;a&amp;b&lt;/b&gt;",
        "hi",
        "[\"a\", \"b\", \"c\"]",
        "2.0",
        "2",
        "1",
        "7",
        "2.5",
        "3.0",
        "3",
        "2",
        "3",
        "1",
        "42",
        "4.0",
        "6",
        "4.0",
        "3.0",
        "[1.0, 2.0, 3.0]",
        "[1, 2, 3]",
        "AB",
        "ab",
        "9",
        "[1, 2]",
        "[5, 6]",
        "[11, 12]",
        "[3, 4]",
        "true",
    ];
    assert_eq!(lines, expected);
}

#[test]
fn env_override_and_math_fault_edges() {
    let mut env_vars = BTreeMap::new();
    env_vars.insert("PRPL_TEST_KEY".to_owned(), "secret".to_owned());
    let out = run_with_cfg(
        "print(env(`PRPL_TEST_KEY`))\nprint(env(`PRPL_NO_SUCH_KEY_XYZ`) == null)\n",
        &VmConfig {
            env_vars,
            ..VmConfig::default()
        },
    );
    assert_eq!(out.stdout, "secret\ntrue\n");

    // mean([]) -> F004
    let m = run("let x = mean([])");
    assert_eq!(m.fault.as_ref().map(|f| f.code), Some("F004"));

    // 10 % 0 -> F004
    let rem0 = run("let x = 10 % 0");
    assert_eq!(rem0.fault.as_ref().map(|f| f.code), Some("F004"));

    // negative exponent -> F002
    let negp = run("let x = 2 ^ -1");
    assert_eq!(negp.fault.as_ref().map(|f| f.code), Some("F002"));

    // abs(i64::MIN) overflow -> F002
    let abso = run("let m = -9223372036854775807 - 1\nlet x = abs(m)");
    assert_eq!(abso.fault.as_ref().map(|f| f.code), Some("F002"));
}

#[test]
fn operators_control_flow_patterns_slices_and_spreads() {
    let src = r"
let mut x = 10
x -= 3
x *= 4
print(x)
print(!false && true)
print(false || true)
print(false && true)
print(true || false)
print(3 != 4)
print(2 <= 2)
print(5 > 3)
print(5 >= 5)
print(2 ^ 3)
print(1.5 + 2.5 - 1.0)
print(2.0 * 3.0 / 2.0)
print(2.0 ^ 3.0)
print(1.0 < 2.0)
print(1.0 <= 1.0)
print(2.0 > 1.0)
print(2.0 >= 2.0)
print(`a` + `b`)
print([1, 2] + [3])
print([...[1, 2], ...[3]])
let base = [10, 20, 30, 40]
print(base[1:3])
print(`héllo`[1:4])
let [head, ...tail] = base
print(head)
print(tail)
let r1 = { a: 1, b: 2 }
let r2 = { ...r1, c: 3 }
let { a, ...rest } = r2
print(a)
print(len(rest))
let spread_list = [0, ...[1, 2]]
print(spread_list)
let q1 = 10.0<m> + 5.0<m> - 3.0<m>
let q2 = q1 / 2.0<s>
let q3 = q2 * 2.0
print(-q3)
";
    let out = run(src);
    assert_eq!(out.exit_code, 0, "fault: {:?}", out.fault);
    let lines: Vec<&str> = out.stdout.lines().collect();
    let expected = [
        "28",
        "true",
        "true",
        "false",
        "true",
        "true",
        "true",
        "true",
        "true",
        "8",
        "3.0",
        "3.0",
        "8.0",
        "true",
        "true",
        "true",
        "true",
        "ab",
        "[4, 5]",
        "[1, 2, 3]",
        "[20, 30]",
        "éll",
        "10",
        "[20, 30, 40]",
        "1",
        "2",
        "[0, 1, 2]",
        "-12.0 m/s",
    ];
    assert_eq!(lines, expected);
}

#[test]
fn or_skip_stop_exit_and_is_type_narrowing_and_as_validation_branches() {
    let src = r"
let mut hits = 0
for item in [null, 1, null, 2] {
    let v = item or skip
    hits += v
}
print(hits)

let mut stops = 0
for item in [1, null, 2] {
    let v = item or stop
    stops += v
}
print(stops)

if 5 is int { print(`is_int`) }
if 1.5 is float { print(`is_float`) }
if `hi` is text { print(`is_text`) }
if true is bool { print(`is_bool`) }
if null is null { print(`is_null`) }

type Rec = {
    flag: bool
    ratio: float
    note?: text
    code: text(2, 4)
}
let ok = { flag: `true`, ratio: `2.5`, code: `ab` } as Rec or exit `bad`
print(`{ok.flag}:{ok.ratio}:{ok.note}:{ok.code}`)
let bad_bool = { flag: `maybe`, ratio: 1.0, code: `ab` } as Rec
let bad_short = { flag: `false`, ratio: 1, code: `x` } as Rec
let bad_long = { flag: false, ratio: 1.0, code: `abcdef` } as Rec
let bad_int = `nope` as int
let bad_float = `nope` as float
let bad_json = json.parse(`broken`)
print(`{is_ok(bad_bool)}:{is_ok(bad_short)}:{is_ok(bad_long)}:{is_ok(bad_int)}:{is_ok(bad_float)}:{is_ok(bad_json)}`)
let nums = [`1`, `2`] as int[] or exit `nums`
print(nums)
";
    let out = run(src);
    assert_eq!(out.exit_code, 0, "fault: {:?}", out.fault);
    assert_eq!(
        out.stdout,
        "3\n1\nis_int\nis_float\nis_text\nis_bool\nis_null\ntrue:2.5:null:ab\nfalse:false:false:false:false:false\n[1, 2]\n"
    );

    let ex = run("let x = null or exit `stopped`");
    assert_eq!(ex.exit_code, 1);
    assert_eq!(ex.exit_message.as_deref(), Some("stopped"));
}

#[test]
fn value_equality_show_and_allocator_edge_cases() {
    assert_eq!(Value::Float(f64::NAN), Value::Float(f64::NAN));
    assert_eq!(
        Value::Quantity(1.0, BTreeMap::new()),
        Value::Quantity(1.0, BTreeMap::new())
    );
    assert_eq!(Value::Null, Value::Null);
    assert_eq!(Value::Void, Value::Void);
    assert_ne!(Value::Int(1), Value::Text("1".to_owned()));

    let mut rec = indexmap::IndexMap::new();
    rec.insert("k".to_owned(), Value::Text("v".to_owned()));
    let e1 = Value::Enum {
        enum_name: "Color".to_owned(),
        variant: "Red".to_owned(),
        fields: Vec::new(),
    };
    let e2 = Value::Enum {
        enum_name: "Color".to_owned(),
        variant: "Rgb".to_owned(),
        fields: vec![Value::Int(1)],
    };
    assert_eq!(e1, e1.clone());

    let err = Value::Err {
        kind: "IoError".to_owned(),
        message: "missing".to_owned(),
        fields: BTreeMap::new(),
    };
    assert_eq!(err, err.clone());

    let shown = [
        (Value::Record(rec), "{ k: \"v\" }"),
        (e1, "Color.Red"),
        (e2, "Color.Rgb(1)"),
        (err, "IoError(missing)"),
        (Value::RingHandle(0), "Ring#0"),
        (Value::BoardHandle(1), "Board#1"),
        (Value::Float(f64::NAN), "NaN"),
        (Value::Float(f64::INFINITY), "inf"),
        (Value::Float(f64::NEG_INFINITY), "-inf"),
    ];
    for (val, expected) in shown {
        assert_eq!(show_value(&val), expected);
    }
    assert_eq!(VmFault::new("F009", 1, "x").code, "F009");
}

#[test]
fn simulated_allocator_out_of_budget_and_slot_edges() {
    let mut no_spill = SimulatedAllocator::new(2, 100, false);
    let r = no_spill.open_region("a", false);
    let r2 = no_spill.open_region("b", false);
    assert_eq!(no_spill.alloc_slot(r, 200, false), Err("F008"));
    assert_eq!(no_spill.alloc_slot(r, 50, false), Ok(0));
    assert_eq!(no_spill.alloc_slot(r2, 50, false), Ok(1));
    assert_eq!(no_spill.alloc_slot(r, 10, false), Err("F008"));
    no_spill.free_region(r);
    assert_eq!(no_spill.slots[0].state, prpl_vm::SlotState::Empty);
    assert_eq!(no_spill.slots[1].state, prpl_vm::SlotState::Live);
    assert_eq!(no_spill.touch_slot(99), Err("F003"));
}

#[test]
fn value_partial_eq_variants() {
    assert_eq!(Value::Text("a".to_owned()), Value::Text("a".to_owned()));
    assert_ne!(Value::Text("a".to_owned()), Value::Text("b".to_owned()));
    assert_eq!(
        Value::List(vec![Value::Int(1)]),
        Value::List(vec![Value::Int(1)])
    );
    assert_ne!(
        Value::List(vec![Value::Int(1)]),
        Value::List(vec![Value::Int(2)])
    );
    let mut m1 = indexmap::IndexMap::new();
    m1.insert("a".to_owned(), Value::Int(1));
    let mut m2 = indexmap::IndexMap::new();
    m2.insert("a".to_owned(), Value::Int(2));
    assert_eq!(Value::Record(m1.clone()), Value::Record(m1));
    assert_ne!(Value::Record(indexmap::IndexMap::new()), Value::Record(m2));
    let mut dm = BTreeMap::new();
    dm.insert("m".to_owned(), 1);
    assert_ne!(
        Value::Quantity(1.0, BTreeMap::new()),
        Value::Quantity(1.0, dm)
    );
    let e1 = Value::Enum {
        enum_name: "Color".to_owned(),
        variant: "Red".to_owned(),
        fields: Vec::new(),
    };
    let e2 = Value::Enum {
        enum_name: "Color".to_owned(),
        variant: "Rgb".to_owned(),
        fields: vec![Value::Int(1)],
    };
    assert_ne!(e1, e2);
    let e2_diff = Value::Enum {
        enum_name: "Color".to_owned(),
        variant: "Rgb".to_owned(),
        fields: vec![Value::Int(2)],
    };
    assert_ne!(e2, e2_diff);
    let err = Value::Err {
        kind: "IoError".to_owned(),
        message: "missing".to_owned(),
        fields: BTreeMap::new(),
    };
    let err2 = Value::Err {
        kind: "IoError".to_owned(),
        message: "other".to_owned(),
        fields: BTreeMap::new(),
    };
    assert_ne!(err, err2);
}

#[test]
fn vm_eval_edge_killers() {
    let src = r"
print(1 < 2)
print(2 < 2)
print(3 < 2)
print(1.0 < 1.0)
print(1.0 > 1.0)
print(-2.5)
print(2.0<m> * 3.0<m>)
print(int(7))
print(float(2.5))
print(sqrt(9))
let xs = [1, 2, 3]
print(probe.bytes())
let r = { a: 1, b: 2 }
print(probe.bytes())
let ok_int_lim = mem.limit(64, () => 99)
print(ok_int_lim)
let ok_kb_lim = mem.limit(`1KB`, () => `hi`)
print(ok_kb_lim)
let ok_mb_lim = mem.limit(`1MB`, () => `ok`)
print(ok_mb_lim)
fn gen(): yield int {
    yield 10
    yield 20
}
let mut s = 0
for v in gen() {
    s += v
}
print(s)
";
    let out = run(src);
    assert_eq!(out.exit_code, 0, "fault: {:?}", out.fault);
    let lines: Vec<&str> = out.stdout.lines().collect();
    let expected = [
        "true", "false", "false", "false", "false", "-2.5", "6.0 m^2", "7", "2.5", "3.0", "40",
        "72", "99", "hi", "ok", "30",
    ];
    assert_eq!(lines, expected);
}

#[test]
fn range_storage_tracks_empty_singleton_and_increasing_ranges() {
    for (expr, bytes) in [("4..2", 16), ("4..=4", 24), ("2..5", 40)] {
        let result = run(&format!("let values = {expr}\n"));
        assert_eq!(result.exit_code, 0, "{expr}");
        assert_eq!(result.probe.bytes, bytes, "{expr}");
    }
}

#[test]
fn text_and_number_properties_preserve_their_values_and_root_span() {
    let source = "let n = 42\nlet f = 2.5\nprint(text(n), n.is_even, f.is_finite)\n";
    let cfg = VmConfig {
        telemetry_stream: true,
        ..VmConfig::default()
    };
    let outcome = run_with_cfg(source, &cfg);
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.stdout, "42 true true\n");
    assert_eq!(outcome.span_count, 1);
    assert_eq!(outcome.otel_spans.len(), 1);
    assert_eq!(outcome.otel_spans[0].name, "program");
}

#[test]
fn disk_package_reads_sibling_definitions_without_loading_test_sources() {
    let workspace = prpl_test_support::TempWorkspace::new("vm-siblings");
    workspace.write_manifest(&prpl_test_support::ManifestBuilder::new("demo", "0.1.0"));
    workspace.write_prpl("answer.prpl", "fn answer(): int { return 42 }\n");
    workspace.write_prpl("z_test.prpl", "fn answer(): int { return 99 }\n");
    let cfg = VmConfig {
        base_dir: workspace.path().to_path_buf(),
        ..VmConfig::default()
    };
    let result = run_with_cfg("print(answer())", &cfg);
    assert_eq!(result.stdout, "42\n");
}

#[test]
fn extrema_and_range_use_list_values_and_exclude_the_end() {
    let outcome = run("let xs = range(-2, 4)\nprint(min(xs), max(xs), len(xs))\n");
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.stdout, "-2 3 6\n");
}

#[test]
fn injected_host_inputs_preserve_units_order_and_unicode() {
    let cfg = VmConfig {
        clock_ns: Some(|| 2_345_678_912),
        stdin_lines: Some(vec!["first".into(), "second".into()]),
        sandbox_fs: true,
        virtual_files: BTreeMap::from([("data.txt".into(), "hello".into())]),
        ..VmConfig::default()
    };
    let result = run_with_cfg(
        r"
print(now(), now_ms(), now_ns())
print(read_line(), read_line())
print(first(`🌍ab`), len(take(`🌍ab`, 2)), text(17))
print(first(collect(read_chunks(`data.txt`, 1024))))
",
        &cfg,
    );
    assert_eq!(
        result.stdout,
        "2 2345 2345678912\nfirst second\n🌍 2 17\nhello\n"
    );
    assert_eq!(result.exit_code, 0);
}
