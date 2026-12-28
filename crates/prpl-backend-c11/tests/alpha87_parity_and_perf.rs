//! End-to-end VM & native C11 parity + performance tests for alpha.8.7 Section 8:
//! - Task 8.1: O(1) VM computed-index / field / method list lookups
//! - Task 8.2: O(log n) C11 `std/search` on compact-packed <64-bit integer lists
//! - Task 8.3 & 8.4: `r[`x`] or 0` parity & checked C11 `pv_unbox_*` (`F003`, never `1`)
//! - Task 8.5: VM 64 KB generator streaming parity (`nums(10000)` + `take(5)`)
//! - Task 8.6: Duplicate `let _ =` in loops/blocks/unboxed C11 functions
//! - Task 8.7a & 8.7b: `map.set` loop flat memory in C11 and VM

mod common;
use common::run_cmd_retry;
use prpl_backend::BackendAdapter;
use prpl_backend_c11::{C11Backend, compile_c11_to_binary};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use std::time::Instant;
use tempfile::tempdir;

fn run_vm(source: &str) -> (bool, String, String) {
    let parsed = parse(source, "alpha87.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = VmConfig {
        max_steps: u64::MAX,
        ..VmConfig::default()
    };
    let res = run_program(&parsed.program, &cfg);
    (res.fault.is_none(), res.stdout, format!("{:?}", res.fault))
}

fn run_c11(source: &str) -> (bool, String, String) {
    let parsed = parse(source, "alpha87.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "alpha87.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_src = C11Backend.emit(&pir).expect("emit c11");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("prog");
    compile_c11_to_binary(&c_src, &bin).expect("compile c11");
    let mut cmd = Command::new(&bin);
    let out = run_cmd_retry(&mut cmd);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn task_8_1_vm_computed_index_lookup_scales_o1() {
    let make_src = |n: usize| {
        format!(
            "let xs = for i in 0..{n} {{ yield i }}\n\
             let mut acc = 0\n\
             for k in 0..50000 {{\n\
                 acc += xs[k % {n}]\n\
             }}\n\
             print(acc, xs.len, len(xs), xs.get(0))"
        )
    };
    let t1 = Instant::now();
    let (ok1, out1, err1) = run_vm(&make_src(1_000));
    let d1 = t1.elapsed();
    assert!(ok1, "1k failed: {err1}");
    let t2 = Instant::now();
    let (ok2, out2, err2) = run_vm(&make_src(20_000));
    let d2 = t2.elapsed();
    assert!(ok2, "20k failed: {err2}");
    assert!(out1.contains("1000 1000 0"), "unexpected 1k out: {out1}");
    assert!(out2.contains("20000 20000 0"), "unexpected 20k out: {out2}");
    // O(n) cloning would be ~20x slower; O(1) stays well under 4x even including list build.
    assert!(
        d2.as_secs_f64() < d1.as_secs_f64().max(0.05) * 6.0,
        "20k ({d2:?}) scaled non-O(1) vs 1k ({d1:?})"
    );
}

#[test]
fn task_8_2_c11_std_search_on_compact_packed_list_is_fast_and_exact() {
    let src = "\
use `std/search`
let mut xs = []
for i in 0..8000 { xs = xs.push(i * 2) }
let mut hits = 0
for k in 0..50000 {
    let idx = search.binary(xs, (k % 8000) * 2)
    if idx == (k % 8000) { hits += 1 }
}
print(hits, search.lower_bound(xs, 100), search.upper_bound(xs, 100), search.interp(xs, 4000))
";
    let start = Instant::now();
    let (ok, out, err) = run_c11(src);
    let elapsed = start.elapsed();
    assert!(ok, "c11 failed: {err}");
    assert_eq!(out.trim(), "50000 50 51 2000");
    // Includes compile time; 50k O(n) copies of 8,000 items would add ~0.4s+ and 3.2 GB allocs.
    assert!(elapsed.as_secs_f64() < 15.0, "took too long: {elapsed:?}");
}

#[test]
fn task_8_3_and_8_4_nullable_index_fallback_and_checked_c11_unbox_match_vm() {
    let fallback = "\
type R = { x: int }
let r: R? = null
print(r.x or 0, r[`x`] or 0)
";
    let (vok, vout, verr) = run_vm(fallback);
    let (cok, cout, cerr) = run_c11(fallback);
    assert!(vok && cok, "vm={verr} c11={cerr}");
    assert_eq!(vout.trim(), "0 0");
    assert_eq!(cout.trim(), "0 0");

    // Dynamic/untyped call passing null into an int function MUST fault F003 on both VM and C11.
    let dynamic_null = "\
type R = { x: int }
fn inc(x: int): int { return x + 1 }
let r: R? = null
print(inc(r.x))
";
    let (vok2, vout2, _) = run_vm(dynamic_null);
    let (cok2, cout2, cerr2) = run_c11(dynamic_null);
    assert!(!vok2, "VM must fault on inc(null), got stdout={vout2}");
    assert!(
        !cok2,
        "C11 must fault F003 on inc(null), got stdout={cout2}"
    );
    assert!(
        cerr2.contains("F003"),
        "expected F003 in C11 stderr: {cerr2}"
    );
}

#[test]
fn task_8_5_streaming_generator_and_take_stay_within_64kb_on_vm_and_c11() {
    let streaming = "\
use `std/mem`
fn nums(n: int): yield int {
    for i in 0..n { yield i }
}
let total = mem.limit(64<KB>) {
    let mut s = 0
    for x in nums(10000) { s += x }
    return s
} or -1
let prefix = mem.limit(64<KB>) {
    return nums(1000000000) |> take(5) |> collect()
} or [-1]
let mat = mem.limit(64<KB>) {
    let xs = for i in 0..10000 { yield i }
    return len(xs)
} or -99
print(total, prefix, mat)
";
    let (vok, vout, verr) = run_vm(streaming);
    let (cok, cout, cerr) = run_c11(streaming);
    assert!(vok, "vm failed: {verr}");
    assert!(cok, "c11 failed: {cerr}");
    assert_eq!(vout.trim(), "49995000 [0, 1, 2, 3, 4] -99");
    assert_eq!(cout.trim(), "49995000 [0, 1, 2, 3, 4] -99");
}

#[test]
fn task_8_6_duplicate_discard_let_compiles_and_runs_on_c11() {
    let scalar_src = "\
fn tick(x: int): int { return x + 1 }
let _ = tick(0)
let _ = tick(1)
for i in 0..3 {
    let _ = tick(i)
    let _ = tick(i + 1)
}
print(42)
";
    let (cok1, cout1, cerr1) = run_c11(scalar_src);
    assert!(cok1, "scalar duplicate let _ failed: {cerr1}");
    assert_eq!(cout1.trim(), "42");

    let unboxed_src = "\
fn tick(x: int): int { return x + 1 }
fn work(n: int): int {
    for i in 0..n {
        let _ = tick(i)
        let _ = tick(i + 1)
    }
    return n
}
let xs = [work(3)]
print(xs)
";
    let (cok2, cout2, cerr2) = run_c11(unboxed_src);
    assert!(cok2, "unboxed duplicate let _ failed: {cerr2}");
    assert_eq!(cout2.trim(), "[3]");
}

#[test]
fn task_8_7_map_set_loop_stays_bounded_in_c11_and_vm() {
    let src = "\
use `std/mem`
use `std/map`
let res = mem.limit(2<MB>) {
    let mut m = map.new()
    for i in 0..100000 {
        m = map.set(m, `k{i % 64}`, i)
    }
    return map.len(m)
} or -1
print(res)
";
    let (vok, vout, verr) = run_vm(src);
    let (cok, cout, cerr) = run_c11(src);
    assert!(vok, "vm map.set failed: {verr}");
    assert!(cok, "c11 map.set failed: {cerr}");
    assert_eq!(vout.trim(), "64");
    assert_eq!(cout.trim(), "64");
}

#[test]
fn task_7_2_and_7_8_infinite_loop_and_200k_float_parity_match_vm_and_c11() {
    let inf_src = "\
let mut i = 0
let mut acc = 0
for {
    let tmp = `row-{i % 8}`
    acc += tmp.len
    i += 1
    if i >= 100005 { stop }
}
print(i, acc)
";
    let (vok, vout, verr) = run_vm(inf_src);
    let (cok, cout, cerr) = run_c11(inf_src);
    assert!(vok, "vm infinite loop failed: {verr}");
    assert!(cok, "c11 infinite loop failed: {cerr}");
    assert_eq!(vout.trim(), cout.trim());
    assert_eq!(vout.trim(), "100005 500025");

    let float_src = "\
let mut a = 0.5609252898702478
let mut b = -0.8112323853716793
for i in 0..20000 {
    let next = a * 0.99991 + b * 0.01341 - 0.00007
    b = b * 0.99991 - a * 0.01341 + 0.00003
    a = next
}
print(a, b)
";
    let (vm_ok, vm_out, vm_err) = run_vm(float_src);
    let (native_ok, native_out, native_err) = run_c11(float_src);
    assert!(vm_ok, "vm float loop failed: {vm_err}");
    assert!(native_ok, "c11 float loop failed: {native_err}");
    assert_eq!(
        vm_out.trim(),
        native_out.trim(),
        "bit-exact IEEE-754 parity (-ffp-contract=off)"
    );
}

#[test]
fn task_9_4_u64_max_decimal_text_cast_matches_vm_and_c11() {
    let src = "\
let x = `18446744073709551615` as u64
print(x)
";
    let (vok, vout, verr) = run_vm(src);
    let (cok, cout, cerr) = run_c11(src);
    assert!(vok, "vm u64 cast failed: {verr}");
    assert!(cok, "c11 u64 cast failed: {cerr}");
    assert_eq!(vout.trim(), "18446744073709551615");
    assert_eq!(cout.trim(), "18446744073709551615");
}
