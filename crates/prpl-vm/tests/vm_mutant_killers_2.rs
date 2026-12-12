//! Comprehensive mutation-killing test suite for `prpl-vm` (`Task 5.9`):
//! kills mutants across `methods.rs`, `builtins_rt.rs`, `pkg_loader.rs`,
//! `sim.rs`, `validate.rs`, `value.rs`, and `eval.rs`.

use indexmap::IndexMap;
use prpl_syntax::parse;
use prpl_vm::value::{size_deep_value, size_of_value};
use prpl_vm::{
    ClusterSimulator, NodeError, SimulatedAllocator, Value, VmConfig, run_program, show_value,
};
use std::collections::BTreeMap;
use std::fs;
use tempfile::tempdir;

fn run_ok(src: &str) -> String {
    let parsed = parse(src, "killer.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(
        out.exit_code, 0,
        "exit={} fault={:?} stderr={}",
        out.exit_code, out.fault, out.stderr
    );
    out.stdout
}

#[test]
fn methods_all_list_text_int_float_bool_record_attrs_and_methods() {
    let out = run_ok(
        r#"
let xs = [3, 1, 2, 1]
assert(xs.len() == 4 && !xs.is_empty() && xs.first() == 3 && xs.last() == 1, "basic")
assert(xs.get(0) == 3 && xs.get(-1) == 1 && xs.get(4) == null && xs.get("x") == null, "get")
assert(xs.slice(1, 3) == [1, 2] && xs.slice(2) == [2, 1] && xs.slice() == xs, "slice")
assert(xs.take(2) == [3, 1] && xs.take(0) == [] && xs.take(-1) == [], "take")
assert(xs.drop(2) == [2, 1] && xs.drop(0) == xs && xs.drop(-1) == xs, "drop")
assert(xs.chunk(2) == [[3, 1], [2, 1]] && xs.chunk(0) == [[3], [1], [2], [1]], "chunk")
assert(xs.reverse() == [1, 2, 1, 3] && xs.sort() == [1, 1, 2, 3], "rev_sort")
assert(xs.unique() == [3, 1, 2] && [[1, 2], 3].flatten() == [1, 2, 3], "uniq_flat")
assert(xs.contains(2) && !xs.contains(9) && xs.index_of(2) == 2 && xs.index_of(9) == -1, "find_idx")
assert([1, 2].push(3) == [1, 2, 3] && [1].concat([2, 3]) == [1, 2, 3], "push_concat")
assert([1, 2].join("-") == "1-2" && [1, 2].sum() == 3 && [1.5, 2].sum() == 3.5, "join_sum")
assert([3, 1, 2].min() == 1 && [3, 1, 2].max() == 3 && [].min() == null, "minmax")
assert([1.5, 0.5].sort() == [0.5, 1.5] && ["b", "a"].sort() == ["a", "b"] && [true, false].sort() == [false, true], "sort_types")
let en = ["a", "b"].enumerate()
assert(en[0].index == 0 && en[1].value == "b", "enum")
assert([1, 2].zip(["x", "y"]) == [[1, "x"], [2, "y"]] && [1].zip(9) == [], "zip")
assert(xs.find((v) => v == 2) == 2 && xs.find((v) => v == 99) == null, "find")
assert([0, 1].some((v) => v) && ![0, null].some((v) => v), "some_truthy")
assert([1, 2].every((v) => v > 0) && ![1, 0].every((v) => v > 0), "every")

let s = "hé\nlo"
assert(s.len == 5 && s.byte_len == 6 && !s.is_empty && "".is_empty, "text_attrs")
assert(len(s.chars) == 5 && len(s.lines) == 2, "chars_lines")
assert(s.len() == 5 && s.byte_len() == 6 && !s.is_empty(), "text_m1")
assert("ab".upper() == "AB" && "AB".lower() == "ab" && " a ".trim() == "a", "text_m2")
assert("a,b".split(",") == ["a", "b"] && "aba".replace("a", "x") == "xbx", "text_m3")
assert("hello".contains("ell") && "hello".starts_with("he") && "hello".ends_with("lo"), "text_m4")
assert("abcdef".slice(1, 4) == "bcd" && "abcdef".slice(2) == "cdef" && "ab".repeat(3) == "ababab" && "ab".repeat(0) == "", "text_m5")
assert("abc".reverse() == "cba" && len("ab".chars()) == 2 && len("a\nb".lines()) == 2, "text_m6")

let n = -4
assert(n.abs == 4 && n.is_even && !n.is_odd && (3).is_odd && n.sign == -1, "int_attrs")
assert(n.abs() == 4 && (5).min(2) == 2 && (5).min() == 5 && (5).max(9) == 9 && (5).max() == 5, "int_m1")
assert((15).clamp(0, 10) == 10 && (5).clamp() == 5 && (3).to_float() == 3.0 && (3).to_text() == "3", "int_m2")

let f = -2.75
assert(f.abs == 2.75 && f.floor == -3 && f.ceil == -2 && f.round == -3 && f.is_finite && !f.is_nan, "flt_attrs")
assert(f.abs() == 2.75 && f.floor() == -3 && f.ceil() == -2 && f.round() == -3 && (9.0).sqrt() == 3.0, "flt_m1")
assert((1.5).min(0.5) == 0.5 && (1.5).min() == 1.5 && (1.5).max(2.5) == 2.5 && (1.5).max() == 1.5, "flt_m2")
assert((5.5).clamp(0.0, 3.0) == 3.0 && (5.5).clamp() == 5.5 && (3.9).to_int() == 3 && (1.5).to_text() == "1.5", "flt_m3")

assert(true.to_int() == 1 && false.to_int() == 0 && true.to_text() == "true" && false.to_text() == "false", "bool_m")

let r = { a: 1, b: 2 }
assert(r.keys == ["a", "b"] && r.values == [1, 2] && r.len == 2, "rec_attrs")
assert(r.keys() == ["a", "b"] && r.values() == [1, 2] && len(r.entries()) == 2, "rec_m1")
assert(r.has("a") && !r.has("z") && r.get("a", 0) == 1 && r.get("z", 9) == 9 && r.get("z") == null, "rec_m2")
assert(r.merge({ b: 20, c: 30 }).c == 30 && r.merge(1).a == 1, "rec_m3")
print("ok")
"#,
    );
    assert_eq!(out, "ok\n");
}

#[test]
fn builtins_queue_board_io_testing_math_text_stats_killers() {
    let dir = tempdir().unwrap();
    let sub_prpl = dir.path().join("child.prpl");
    fs::write(&sub_prpl, "print(env(\"MY_VAR\") or \"none\")\n").unwrap();
    let snap_file = dir.path().join("t.prpl");

    fs::write(dir.path().join("data.json"), r#"{"a":1}"#).unwrap();
    let src = r#"
use "std/queue"
use "std/board"
use "std/http"
use "std/db"
use "std/testing"
use "std/text"
use "std/stats"

let q = queue.ring(2)
queue.push(q, 10)
queue.push(q, 20)
queue.push(q, 30)
assert(queue.len(q) == 2 && queue.items(q) == [20, 30], "queue")

let b = board.open()
let v1 = board.get_or_make(b, "k", () => 42)
let v2 = board.get_or_make(b, "k", () => 99)
assert(v1 == 42 && v2 == 42, "board_get_or_make")

testing.mock("https://api.example/x", "payload")
let ok_http = http.get("https://api.example/x") or { status: 0, body: "err" }
assert(ok_http.body == "payload", "http_mock")
testing.mock_down("https://api.example/down")
let down_http = http.get("https://api.example/down") or { status: 0, body: "down" }
assert(down_http.body == "down", "http_down")

let td = testing.tempdir()
assert(len(td) > 0, "tempdir")
let db_res = db.query("SELECT 1", ["ok"])
assert(len(db_res) == 1, "db")

let w_ok = write("note.txt", "hello")
assert(is_ok(w_ok), "write_txt")
assert(is_ok(read("data.json")), "read_json")
let csv_ok = write_csv([{ name: "Ada", age: 36 }], "rows.csv")
assert(is_ok(csv_ok), "write_csv")
assert(is_ok(read("rows.csv")), "read_csv")
sleep(0)

let mm = matmul([[1.0, 2.0], [3.0, 4.0]], [[5.0, 6.0], [7.0, 8.0]])
assert(mm[0][0] == 19.0 && mm[1][1] == 50.0, "matmul")
assert(crc32(0, [104, 101, 108, 108, 111], 5) == 907060870, "crc32")
assert(text.trim(" hi ") == "hi" && text.upper("ab") == "AB" && text.lower("AB") == "ab", "std_text1")
assert(text.replace("aba", "a", "z") == "zbz" && text.join(["a", "b"], ":") == "a:b", "std_text2")
assert(text.split("a,b", ",") == ["a", "b"], "std_text3")
assert(stats.mean([2.0, 4.0, 6.0]) == 4.0 && stats.median([1.0, 9.0, 3.0]) == 3.0, "stats1")
assert(stats.variance([2.0, 4.0]) == 1.0 && stats.stddev([2.0, 4.0]) == 1.0, "stats2")

let sub = testing.run("child.prpl", { args: ["x"], env: { MY_VAR: "from_env" } })
assert(sub.exit == 0 && text.trim(sub.stdout) == "from_env", "testing_run")
testing.snapshot("v1", "snap1")
print("all_builtins_ok")
"#;
    let parsed = parse(src, "builtins.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = VmConfig {
        base_dir: dir.path().to_path_buf(),
        test_mode: true,
        test_name: Some("bt".to_owned()),
        test_tier: "e2e".to_owned(),
        source_file: Some(snap_file),
        ..VmConfig::default()
    };
    let out = run_program(&parsed.program, &cfg);
    assert_eq!(
        out.exit_code, 0,
        "fault={:?} stderr={}",
        out.fault, out.stderr
    );
    assert_eq!(out.stdout, "all_builtins_ok\n");
    assert!(out.snapshot_writes.contains_key("bt / snap1"));
}

#[test]
fn pkg_loader_local_workspace_and_mvs_registry_killers() {
    let dir = tempdir().unwrap();
    let root = dir.path();

    // Workspace root `pkg.toml` with sibling member `wslib`, local path dep `localdep`, and registry `reglib`
    fs::write(
        root.join("pkg.toml"),
        "[workspace]\nmembers = [\"app\", \"wslib\"]\n",
    )
    .unwrap();
    let wslib = root.join("wslib");
    fs::create_dir_all(&wslib).unwrap();
    fs::write(
        wslib.join("pkg.toml"),
        "[package]\nname = \"wslib\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        wslib.join("lib.prpl"),
        "export fn ws_add(a: int, b: int): int {\n    return a + b\n}\n",
    )
    .unwrap();

    let localdep = root.join("localdep");
    fs::create_dir_all(&localdep).unwrap();
    fs::write(
        localdep.join("pkg.toml"),
        "[package]\nname = \"localdep\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        localdep.join("mod.prpl"),
        "type Boxed = { v: int }\nenum Mode { On, Off }\nlet BASE = 10\nexport fn calc(x: int): int {\n    return x + BASE\n}\n",
    )
    .unwrap();

    let reg = root.join("reg");
    let reg_v1 = reg.join("reglib").join("1.0.0");
    let reg_v2 = reg.join("reglib").join("1.2.0");
    fs::create_dir_all(&reg_v1).unwrap();
    fs::create_dir_all(&reg_v2).unwrap();
    fs::write(
        reg_v1.join("pkg.toml"),
        "[package]\nname = \"reglib\"\nversion = \"1.0.0\"\n",
    )
    .unwrap();
    fs::write(
        reg_v1.join("lib.prpl"),
        "export fn ver(): int {\n    return 1\n}\n",
    )
    .unwrap();
    fs::write(
        reg_v2.join("pkg.toml"),
        "[package]\nname = \"reglib\"\nversion = \"1.2.0\"\n",
    )
    .unwrap();
    fs::write(
        reg_v2.join("lib.prpl"),
        "export fn ver(): int {\n    return 2\n}\n",
    )
    .unwrap();

    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("pkg.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlocaldep = { path = \"../localdep\" }\nwslib = { workspace = true }\nreglib = \"^1.2.0\"\n",
    )
    .unwrap();

    let src = "use \"localdep\"\nuse \"wslib\"\nuse \"reglib\"\nprint(\"{localdep.calc(5)} {wslib.ws_add(2, 3)} {reglib.ver()}\")\n";
    let parsed = parse(src, "main.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: app,
            registry_dir: Some(reg),
            ..VmConfig::default()
        },
    );
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    assert_eq!(out.stdout, "15 5 2\n");
}

#[test]
fn sim_allocator_cluster_validate_and_value_exact_killers() {
    // 1. SimulatedAllocator exact clock eviction, spill, reload, slot_profile, and p99
    let mut alloc = SimulatedAllocator::new(8, 256, true);
    let r1 = alloc.open_region("pkg_a", false);
    let r2 = alloc.open_region("pkg_b", false);
    let s0 = alloc.alloc_slot(r1, 100, false).unwrap();
    let s1 = alloc.alloc_slot(r1, 100, false).unwrap();
    alloc.touch_slot(s0).unwrap(); // mark ref_bit = true so CLOCK skips once then evicts
    alloc.pause_region(r1);
    let _s2 = alloc.alloc_slot(r2, 128, true).unwrap(); // triggers CLOCK eviction of r1
    let prof_spilled = alloc.slot_profile();
    assert_eq!(prof_spilled.spilled, 2);
    assert_eq!(prof_spilled.pinned, 1);
    assert_eq!(prof_spilled.empty, 5);
    assert_eq!(prof_spilled.spill_events, 1);
    assert!(prof_spilled.p99_pause_us > 0);
    alloc.touch_slot(s1).unwrap(); // triggers reload of r1
    let prof_after = alloc.slot_profile();
    assert_eq!(prof_after.reload_events, 1);
    assert_eq!(prof_after.live, 2);
    alloc.free_region(r1);
    alloc.free_region(r2);

    // 2. ClusterSimulator deterministic latency, drop, partition, and heal
    let mut c1 = ClusterSimulator::new(42, 10, 0);
    let mut c2 = ClusterSimulator::new(42, 10, 0);
    let l1 = c1.send_stage("s", "n1").unwrap();
    let l2 = c2.send_stage("s", "n1").unwrap();
    assert_eq!(l1, l2);
    assert!((10..20).contains(&l1));
    let l3 = c1.send_stage("s", "n1").unwrap();
    assert_ne!(l1, l3);
    c1.partition_node("n1");
    assert!(matches!(
        c1.send_stage("s", "n1"),
        Err(NodeError::Partitioned(_))
    ));
    c1.heal_node("n1");
    assert!(c1.send_stage("s", "n1").is_ok());
    let mut drop_sim = ClusterSimulator::new(7, 5, 100);
    assert!(matches!(
        drop_sim.send_stage("s", "n1"),
        Err(NodeError::Timeout(_))
    ));

    // 3. Value size_of_value, size_deep_value, show_value, and float formatting
    let data_v = Value::Data {
        format: "json".to_owned(),
        raw: "hello".to_owned(),
    };
    assert_eq!(size_of_value(&data_v), 21);
    let mut rec = IndexMap::new();
    rec.insert("k".to_owned(), Value::Text("abcd".to_owned()));
    let list_v = Value::List(vec![Value::Int(1), Value::Record(rec)]);
    assert!(size_deep_value(&list_v) > size_of_value(&list_v));
    assert_eq!(show_value(&Value::Float(f64::NAN)), "NaN");
    assert_eq!(
        show_value(&Value::Float(1_000_000_000_000_000.0)),
        "1000000000000000.0"
    );
}

#[test]
fn validate_as_boundaries_and_defaults_killers() {
    // 4. validate_as CSV/JSON/limits/defaults/bool/float/text exact boundaries
    let val_dir = tempdir().unwrap();
    fs::write(
        val_dir.path().join("ok1.json"),
        r#"{"name":"Ada","age":0,"score":1,"active":"false"}"#,
    )
    .unwrap();
    fs::write(
        val_dir.path().join("ok2.json"),
        r#"{"name":"Abcd","age":10,"score":2.5,"active":true}"#,
    )
    .unwrap();
    fs::write(
        val_dir.path().join("bad_hi.json"),
        r#"{"name":"Ada","age":11,"score":1.0,"active":true}"#,
    )
    .unwrap();
    fs::write(
        val_dir.path().join("bad_lo.json"),
        r#"{"name":"A","age":5,"score":1.0,"active":true}"#,
    )
    .unwrap();
    fs::write(
        val_dir.path().join("bad_long.json"),
        r#"{"name":"Abcde","age":5,"score":1.0,"active":true}"#,
    )
    .unwrap();
    let val_parsed = parse(
        r#"
type Profile = {
    name: text(2, 4)
    age: int(0, 10)
    score: float
    active: bool
    note: text = "def"
}
let ok1 = (read("ok1.json") or "") as Profile or { name: "x", age: 1, score: 0.0, active: true, note: "bad" }
assert(ok1.age == 0 && !ok1.active && ok1.note == "def", "exact_min_and_default")
let ok2 = (read("ok2.json") or "") as Profile or { name: "x", age: 1, score: 0.0, active: false, note: "bad" }
assert(ok2.age == 10 && ok2.active, "exact_max")
let bad_hi = (read("bad_hi.json") or "") as Profile
assert(!is_ok(bad_hi), "over_max")
let bad_lo = (read("bad_lo.json") or "") as Profile
assert(!is_ok(bad_lo), "under_min_len")
let bad_long = (read("bad_long.json") or "") as Profile
assert(!is_ok(bad_long), "over_max_len")
print("val_ok")
"#,
        "val.prpl",
    );
    assert!(val_parsed.diags.is_empty(), "{:?}", val_parsed.diags);
    let val_out = run_program(
        &val_parsed.program,
        &VmConfig {
            base_dir: val_dir.path().to_path_buf(),
            ..VmConfig::default()
        },
    );
    assert_eq!(val_out.exit_code, 0, "fault={:?}", val_out.fault);
    assert_eq!(val_out.stdout, "val_ok\n");
}

#[test]
fn eval_broadcast_any_factories_is_matching_assign_and_layout_killers() {
    let out = run_ok(
        r#"
// Float broadcasting (+ - * / scalar & list)
let a = [2.0, 4.0]
let b = [1.0, 2.0]
assert(a + b == [3.0, 6.0] && a - b == [1.0, 2.0] && a * b == [2.0, 8.0] && a / b == [2.0, 2.0], "vec_vec")
assert(a + 1.0 == [3.0, 5.0] && 10.0 - a == [8.0, 6.0] && a * 2.0 == [4.0, 8.0] && 8.0 / a == [4.0, 2.0], "vec_scalar")

// Type `is` narrowing checks across every primitive/composite type
let iv: int = 5
let fv: float = 1.5
let tv: text = "hi"
let bv: bool = true
let nv: int? = null
assert(iv is int && !(iv is text) && fv is float && tv is text && bv is bool && nv is null, "is_prims")

// Compound assignment operators (+=, -=, *=, /=) and index/field mutation
let mut acc = 10
acc += 5
acc -= 3
acc *= 2
assert(acc == 24, "compound_assign")
let mut flt_acc = 24.0
flt_acc /= 4.0
assert(flt_acc == 6.0, "compound_div")
let mut arr = [1, 2, 3]
arr[1] = 20
let mut rec = { x: 1 }
rec.x = 9
assert(arr[1] == 20 && rec.x == 9, "idx_field_assign")

// Layout `@align` / `@pack` `sizeof` / `offsetof`
@align(16)
type Aligned = {
    a: bool
    b: int
}
@pack
type Packed = {
    a: bool
    b: int
}
assert(sizeof(Aligned) == 16 && offsetof(Aligned, "b") == 8, "aligned_layout")
assert(sizeof(Packed) == 9 && offsetof(Packed, "b") == 1, "packed_layout")

// Factory `{ ...any() }` with limits & primitive fields
type Sample = {
    x: int(10, 20)
    f: float
    b: bool
    t: text(2, 6)
}
let s1: Sample = { ...any() }
let s2: Sample = { ...any(), x: 15 }
assert(s1.x >= 10 && s1.x <= 20 && s2.x == 15 && len(s1.t) >= 2 && len(s1.t) <= 6, "any_factory")

// Loop forms: while, range, skip, stop, value loop
let mut w = 0
for w < 4 {
    w += 1
}
let vals = for i in 0..5 {
    if i == 1 { skip }
    if i == 4 { stop }
    yield i * 10
}
assert(w == 4 && vals == [0, 20, 30], "loops")
print("eval_ok")
"#,
    );
    assert_eq!(out, "eval_ok\n");
    let _unused: BTreeMap<String, String> = BTreeMap::new();
}
