//! Additional targeted mutation killers for `prpl-vm` (`Task 5.9`):
//! overloaded dispatch (`value_matches_type_expr`), `cap` scheduler tracing (`eval_for`),
//! `mem.limit` mutation accounting (`assign_var`), `bits.add_carry` + snapshots + `write_csv`,
//! `virtual_files` + MVS diamond deps (`pkg_loader`), exact `methods`/`sim`/`value` edges.

use indexmap::IndexMap;
use prpl_syntax::parse;
use prpl_vm::value::{size_deep_value, size_of_value};
use prpl_vm::{ClusterSimulator, SimulatedAllocator, Value, VmConfig, run_program};
use std::collections::BTreeMap;
use std::fs;
use tempfile::tempdir;

#[test]
fn overloaded_fn_dispatch_kills_value_matches_type_expr_mutants() {
    let src = r#"
type Box = { v: int }
fn tag(x: int): text { return "int" }
fn tag(x: float): text { return "float" }
fn tag(x: text): text { return "text" }
fn tag(x: bool): text { return "bool" }
fn tag(x: Box): text { return "box" }
fn tag(x: int[]): text { return "list" }
assert(tag(1) == "int", "int")
assert(tag(1.5) == "float", "float")
assert(tag("hi") == "text", "text")
assert(tag(true) == "bool", "bool")
assert(tag({ v: 9 }) == "box", "box")
assert(tag([1, 2]) == "list", "list")
print("overload_ok")
"#;
    let parsed = parse(src, "ov.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    assert_eq!(out.stdout, "overload_ok\n");
}

#[test]
fn cap_scheduler_tracing_pinned_and_stealing_and_mem_limit_assign() {
    let src = r#"
let res = for i in 0..4 cap 2 {
    sleep(10)
    yield i * 2
}
assert(res == [0, 2, 4, 6], "cap_vals")
print("cap_ok")
"#;
    let parsed = parse(src, "cap.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let pinned = run_program(
        &parsed.program,
        &VmConfig {
            trace_sched: true,
            sched_cores: 2,
            sched_mode: "pinned".to_owned(),
            ..VmConfig::default()
        },
    );
    assert_eq!(pinned.exit_code, 0);
    assert!(pinned.stderr.contains("round 0 on worker 1, 0 to 10 ms"));
    assert!(pinned.stderr.contains("round 1 on worker 2, 0 to 10 ms"));
    assert!(pinned.stderr.contains("round 2 on worker 1, 10 to 20 ms"));
    assert!(pinned.stderr.contains("round 3 on worker 2, 10 to 20 ms"));

    let steal = run_program(
        &parsed.program,
        &VmConfig {
            trace_sched: true,
            sched_cores: 2,
            sched_mode: "work_stealing".to_owned(),
            ..VmConfig::default()
        },
    );
    assert_eq!(steal.exit_code, 0);
    assert!(steal.stderr.contains("round 0 on worker 1, 0 to 10 ms"));
    assert!(steal.stderr.contains("round 3 on worker 2, 10 to 20 ms"));

    // mem.limit accounting when reassigning a variable (`assign_var`)
    let mem_src = r#"
use "std/mem"
let r = mem.limit("200B", () => {
    let mut s = "abcdefghij"
    s = "012345678901234567890123456789"
    s = "xy"
    return s
}) or "full"
assert(r == "xy", "mem_ok")
print("mem_done")
"#;
    let mp = parse(mem_src, "mem.prpl");
    assert!(mp.diags.is_empty(), "{:?}", mp.diags);
    let mo = run_program(&mp.program, &VmConfig::default());
    assert_eq!(mo.exit_code, 0, "fault={:?}", mo.fault);
    assert_eq!(mo.stdout, "mem_done\n");
}

const BUILTINS_EDGE_SRC: &str = r#"
use "std/bits"
use "std/testing"

let ac = bits.add_carry(9223372036854775807, 9223372036854775807, 3)
assert(ac.sum == 1 && ac.carry == 1, "add_carry_overflow")
let ac2 = bits.add_carry(10, 20, 1)
assert(ac2.sum == 31 && ac2.carry == 0, "add_carry_no_overflow")

let _ = write("out.txt", "disk-bytes")
let _ = write_csv([{ name: "Ada", age: 36 }], "people.csv")
type P = {
    name: text
    age: int
}
let rows = read("people.csv") as P[] or []
assert(len(rows) == 1 && rows[0].name == "Ada" && rows[0].age == 36, "csv_roundtrip")

let run_res = testing.run("arg_echo.prpl", { args: ["hello-arg"] })
assert(run_res.exit == 0 && run_res.stdout == "1 hello-arg\n", "cli_args_fwd")

testing.snapshot("line1\n\nline2", "k1")

// Exact methods edge killers: numeric sort (10 vs 2), negative take/drop/repeat, false attrs
assert([10, 2, 1].sort() == [1, 2, 10], "int_sort_numeric")
assert([10.0, 2.0, 1.0].sort() == [1.0, 2.0, 10.0], "flt_sort_numeric")
assert([1, 2].take(-3) == [] && [1, 2].drop(-3) == [1, 2], "neg_take_drop")
assert("ab".repeat(-3) == "" && [].is_empty, "neg_repeat_empty")
assert(!"hello".contains("zzz") && !"hello".starts_with("zzz"), "false_text_pred")
assert(!(3).is_even && [1, 2].get(2) == null, "odd_and_oob")
print("b_ok")
"#;

#[test]
fn builtins_bits_add_carry_snapshots_disk_io_and_methods_edge_killers() {
    let dir = tempdir().unwrap();
    let snap_dir = dir.path().join("__snapshots__");
    fs::create_dir_all(&snap_dir).unwrap();
    fs::write(
        snap_dir.join("sn.prpl.snap"),
        "# header\n\n== t1 / k1\n| line1\n|\n| line2\n",
    )
    .unwrap();
    let child_file = dir.path().join("arg_echo.prpl");
    fs::write(
        &child_file,
        "fn main(args: text[]) {\n    print(\"{len(args)} {args[0]}\")\n}\n",
    )
    .unwrap();

    let parsed = parse(BUILTINS_EDGE_SRC, "sn.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: dir.path().to_path_buf(),
            test_mode: true,
            test_name: Some("t1".to_owned()),
            test_tier: "e2e".to_owned(),
            source_file: Some(dir.path().join("sn.prpl")),
            ..VmConfig::default()
        },
    );
    assert_eq!(
        out.exit_code, 0,
        "fault={:?} stderr={}",
        out.fault, out.stderr
    );
    assert_eq!(out.stdout, "b_ok\n");
    assert_eq!(
        fs::read_to_string(dir.path().join("out.txt")).unwrap(),
        "disk-bytes"
    );
    assert!(
        fs::read_to_string(dir.path().join("people.csv"))
            .unwrap()
            .contains("Ada,36")
    );

    // Mismatched snapshot must fail with F001
    let bad_snap = parse(
        "use \"std/testing\"\ntesting.snapshot(\"wrong\", \"k1\")\n",
        "sn.prpl",
    );
    let bad_out = run_program(
        &bad_snap.program,
        &VmConfig {
            base_dir: dir.path().to_path_buf(),
            test_mode: true,
            test_name: Some("t1".to_owned()),
            source_file: Some(dir.path().join("sn.prpl")),
            ..VmConfig::default()
        },
    );
    assert_eq!(bad_out.exit_code, 2);
}

#[test]
fn pkg_virtual_files_mvs_diamond_sim_and_value_exact_killers() {
    // 1. Virtual package context (`virtual_files`) without disk pkg.toml
    let mut vfiles = BTreeMap::new();
    vfiles.insert(
        "pkg.toml".to_owned(),
        prpl_test_support::minimal_manifest("vpkg", "0.1.0"),
    );
    vfiles.insert(
        "helper.prpl".to_owned(),
        "fn vmul(a: int, b: int): int {\n    return a * b\n}\n".to_owned(),
    );
    vfiles.insert(
        "skip_test.prpl".to_owned(),
        "fn vmul(a: int, b: int): int {\n    return 999\n}\n".to_owned(),
    );
    let vp = parse("print(vmul(6, 7))\n", "main.prpl");
    let vo = run_program(
        &vp.program,
        &VmConfig {
            virtual_files: vfiles,
            source_file: Some(std::path::PathBuf::from("main.prpl")),
            ..VmConfig::default()
        },
    );
    assert_eq!(vo.exit_code, 0, "fault={:?}", vo.fault);
    assert_eq!(vo.stdout, "42\n");

    // 2. MVS diamond resolution: app asks `reg = "1.0"`, dep asks `reg = "1.2"` -> MVS picks 1.2.0
    let dir = tempdir().unwrap();
    let root = dir.path();
    let reg = root.join("reg");
    for (v, ret) in [("1.0.0", 10), ("1.2.0", 12)] {
        let p = reg.join("core").join(v);
        fs::create_dir_all(&p).unwrap();
        fs::write(
            p.join("pkg.toml"),
            prpl_test_support::minimal_manifest("core", v),
        )
        .unwrap();
        fs::write(
            p.join("lib.prpl"),
            format!("export fn id(): int {{\n    return {ret}\n}}\n"),
        )
        .unwrap();
    }
    let dep = root.join("mid");
    fs::create_dir_all(&dep).unwrap();
    fs::write(
        dep.join("pkg.toml"),
        include_str!("fixtures/manifests/registry-dependency.toml"),
    )
    .unwrap();
    fs::write(
        dep.join("lib.prpl"),
        "use \"core\"\nexport fn mid_id(): int {\n    return core.id()\n}\n",
    )
    .unwrap();
    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("pkg.toml"),
        include_str!("fixtures/manifests/multiversion-app.toml"),
    )
    .unwrap();
    let mp = parse(
        "use \"core\"\nuse \"mid\"\nprint(\"{core.id()} {mid.mid_id()}\")\n",
        "m.prpl",
    );
    let mo = run_program(
        &mp.program,
        &VmConfig {
            base_dir: app,
            registry_dir: Some(reg),
            ..VmConfig::default()
        },
    );
    assert_eq!(mo.stdout, "12 12\n");
}

#[test]
fn sim_and_value_exact_killers() {
    // 3. Exact `ClusterSimulator` sequence + `SimulatedAllocator` 2-event spill/reload + `size_of_value`/`size_deep_value`
    let mut c = ClusterSimulator::new(42, 10, 0);
    let seq = [
        c.send_stage("s", "n").unwrap(),
        c.send_stage("s", "n").unwrap(),
        c.send_stage("s", "n").unwrap(),
        c.send_stage("s", "n").unwrap(),
    ];
    let mut c_check = ClusterSimulator::new(42, 10, 0);
    let seq2 = [
        c_check.send_stage("s", "n").unwrap(),
        c_check.send_stage("s", "n").unwrap(),
        c_check.send_stage("s", "n").unwrap(),
        c_check.send_stage("s", "n").unwrap(),
    ];
    assert_eq!(seq, seq2);
    assert!(seq.iter().any(|&v| v != seq[0]));

    let mut alloc = SimulatedAllocator::new(8, 128, true);
    let r1 = alloc.open_region("a", false);
    let r2 = alloc.open_region("b", false);
    let s1 = alloc.alloc_slot(r1, 100, false).unwrap();
    alloc.pause_region(r1);
    let s2 = alloc.alloc_slot(r2, 100, false).unwrap();
    alloc.pause_region(r2);
    let _s3 = alloc.alloc_slot(r1, 100, false).unwrap();
    let _ = alloc.touch_slot(s1);
    let _ = alloc.touch_slot(s2);
    let p = alloc.slot_profile();
    assert!(p.spill_events >= 2 && p.reload_events >= 1);

    assert_eq!(size_of_value(&Value::Text("abcd".to_owned())), 20);
    let mut rec = IndexMap::new();
    rec.insert("k".to_owned(), Value::Text("abcdefgh".to_owned()));
    let rv = Value::Record(rec);
    assert_eq!(size_deep_value(&rv), size_of_value(&rv) + 24);
}

#[test]
fn exact_sim_pause_rng_neg_index_assign_coverage_and_cleanup_killers() {
    // 1. Exact ClusterSimulator xorshift64* sequence for seed 42 (kills all 5 next_u64 mutants)
    let mut c = ClusterSimulator::new(42, 10, 0);
    let got: Vec<u64> = (0..5).map(|_| c.send_stage("s", "n").unwrap()).collect();
    assert_eq!(got, vec![13, 10, 10, 13, 13]);

    // 2. Exact SimulatedAllocator pause_us arithmetic (`50 + bytes/4096`, reload `80 + bytes/4096`)
    let mut alloc = SimulatedAllocator::new(8, 8192, true);
    let r1 = alloc.open_region("a", false);
    let r2 = alloc.open_region("b", false);
    let s1 = alloc.alloc_slot(r1, 8192, false).unwrap();
    alloc.pause_region(r1);
    let _s2 = alloc.alloc_slot(r2, 8192, false).unwrap(); // spills r1 (8192B -> 50 + 2 = 52us)
    let p1 = alloc.slot_profile();
    assert_eq!(p1.p99_pause_us, 52);
    assert_eq!(p1.p999_pause_us, 52);
    alloc.touch_slot(s1).unwrap(); // reloads r1 (8192B -> 40 + 2 = 42us)
    let p2 = alloc.slot_profile();
    assert_eq!(p2.p99_pause_us, 42);

    // 3. Negative index assignment (`arr[-1] = 99`), `covered_lines` strictly inside fn, tempdir cleanup
    let src = r#"
use "std/testing"
fn bump(x: int): int {
    return x + 1
}
let mut arr = [10, 20, 30]
arr[-1] = 99
assert(arr[2] == 99 && bump(4) == 5, "neg_idx_and_fn")
let td = testing.tempdir()
print(td)
"#;
    let parsed = parse(src, "cov_clean.prpl");
    let out = run_program(
        &parsed.program,
        &VmConfig {
            source_file: Some(std::path::PathBuf::from("cov_clean.prpl")),
            test_mode: true,
            ..VmConfig::default()
        },
    );
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    let td_path = out.stdout.trim();
    assert!(!td_path.is_empty() && !std::path::Path::new(td_path).exists());
    assert!(
        out.covered_lines
            .contains(&("cov_clean.prpl".to_owned(), 4))
    );
    assert!(
        !out.covered_lines
            .contains(&("cov_clean.prpl".to_owned(), 6))
    );

    // 4. `validate_as` on `.txt` JSON text, `as text`, and bound-message formatting
    let vdir = tempdir().unwrap();
    fs::write(vdir.path().join("raw.txt"), r#"{"n": 42}"#).unwrap();
    let vsrc = r#"
type Box = {
    n: int(1, 50)
}
type Tiny = {
    n: int(1, 10)
}
let raw_t = read("raw.txt") as text or ""
let ok_b = raw_t as Box or { n: 0 }
let as_t = raw_t as text or ""
assert(ok_b.n == 42 && len(as_t) > 0, "val_txt_json")
let err_r = raw_t as Tiny
assert(!is_ok(err_r), "tiny_err")
print("extra_ok")
"#;
    let vp = parse(vsrc, "v.prpl");
    let vo = run_program(
        &vp.program,
        &VmConfig {
            base_dir: vdir.path().to_path_buf(),
            ..VmConfig::default()
        },
    );
    assert_eq!(vo.exit_code, 0, "fault={:?}", vo.fault);
    assert_eq!(vo.stdout, "extra_ok\n");
}

#[test]
fn fill_bits_and_text_byte_ops_mutant_killers() {
    let src = r#"
use "std/bits"
use "std/text"
let a = fill(3, 7)
let b = fill(0, 7)
let c = fill(-2, 7)
let d = fill(1, 9)
assert(len(a) == 3 && a[0] == 7 && a[2] == 7, "fill_pos")
assert(len(b) == 0 && len(c) == 0, "fill_zero_neg")
assert(len(d) == 1 && d[0] == 9, "fill_one")
assert(bits.not(0) == -1 && bits.not(5) == -6, "bits_not")
assert(bits.shl(1, 3) == 8 && bits.shl(1, 65) == 2, "bits_shl_mask")
assert(bits.shr(16, 2) == 4 && bits.shr(16, 65) == 8, "bits_shr_mask")
assert(bits.wrap_sub(0, 1) == -1 && bits.wrap_sub(10, 3) == 7, "bits_wrap_sub")
assert(bits.wrap_mul(6, 7) == 42 && bits.wrap_mul(-3, 5) == -15, "bits_wrap_mul")
assert(text.byte_len("abc") == 3 && text.byte_at("abc", 1) == 98, "text_bytes")
print("vm_bits_fill_ok")
"#;
    let parsed = parse(src, "bits_fill.prpl");
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    assert_eq!(out.stdout, "vm_bits_fill_ok\n");
}

#[test]
fn first_proof_seed_produces_distinct_replayable_values() {
    let source = "let a: int = any()\nlet b: int = any()\nprint(a, b)";
    let parsed = parse(source, "trial.prpl");
    assert!(parsed.diags.is_empty());
    let config = VmConfig {
        seed: 0x9E37_79B9_7F4A_7C15,
        proof_trial: true,
        ..VmConfig::default()
    };
    let run = || run_program(&parsed.program, &config);
    let first = run();
    assert_eq!(first.exit_code, 0);
    assert_eq!(first.stdout, run().stdout);
    let values: Vec<_> = first.stdout.split_whitespace().collect();
    assert_eq!(values.len(), 2);
    assert_ne!(values[0], values[1]);
}

#[test]
fn virtual_sessions_never_read_or_change_the_underlying_workspace() {
    let dir = tempdir().unwrap();
    let host = dir.path().join("host.txt");
    fs::write(&host, "host").unwrap();
    let source = r#"use "std/fs"
print(fs.exists("host.txt"), fs.is_file("host.txt"), fs.file_size("host.txt"))
print(is_err(read("host.txt")), is_err(open("host.txt")), is_err(read_lines("host.txt")))
write("local.txt", "here") or exit "cannot write"
let handle = create("empty.txt") or exit "cannot create"
close(handle)
print(fs.exists("local.txt"), fs.is_file("empty.txt"), fs.file_size("local.txt"))
print(len(fs.walk(".", "*.txt")))"#;
    let parsed = parse(source, "files.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut cfg = VmConfig {
        base_dir: dir.path().into(),
        virtual_only: true,
        ..VmConfig::default()
    };
    let isolated = run_program(&parsed.program, &cfg);
    assert_eq!(
        isolated.stdout,
        "false false -1\ntrue true true\ntrue true 4\n2\n"
    );
    assert_eq!(isolated.written_files.len(), 2);
    assert!(!dir.path().join("local.txt").exists());
    cfg.virtual_only = false;
    cfg.virtual_files
        .insert("other/file.txt".into(), "virtual".into());
    let nested = parse(
        r#"use "std/fs"
print(fs.is_dir("other"), fs.exists("other"), fs.is_dir("other/file.txt"))
print(fs.is_dir("."), fs.is_file("host.txt"), fs.file_size("host.txt"))"#,
        "files.prpl",
    );
    assert_eq!(
        run_program(&nested.program, &cfg).stdout,
        "true true false\ntrue false -1\n"
    );
    cfg.virtual_files.clear();
    let real = run_program(&parsed.program, &cfg);
    assert_eq!(
        real.stdout,
        "true true 4\nfalse false false\ntrue true 4\n3\n"
    );
    assert_eq!(fs::read_to_string(host).unwrap(), "host");
}
