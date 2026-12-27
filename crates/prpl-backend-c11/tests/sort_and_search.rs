//! End-to-end positive, negative, boundary, unboxed-codegen, and VM-vs-C11 parity tests
//! for `std/sort` and `std/search`.

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{BuildOptions, compile_c11_with_options, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn run_vm(src: &str) -> Result<String, String> {
    let parsed = parse(src, "algo_test.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "algo_test.prpl");
    assert!(
        checked.diags.is_empty(),
        "check errors: {:?}",
        checked.diags
    );
    let out = run_program(&parsed.program, &VmConfig::default());
    if let Some(fault) = out.fault {
        Err(format!("{fault:?}"))
    } else {
        Ok(out.stdout)
    }
}

fn run_native_c11(src: &str) -> Result<String, String> {
    let parsed = parse(src, "algo_test.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "algo_test.prpl");
    assert!(
        checked.diags.is_empty(),
        "check errors: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c_src = emit_c11(&pir, None).expect("emit C11");
    let dir = tempdir().unwrap();
    let bin = dir.path().join("algo_test");
    compile_c11_with_options(&c_src, &bin, &BuildOptions::default()).expect("compile C11");
    let out = run_cmd_retry(&mut Command::new(&bin));
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn assert_vm_and_c11_match(src: &str, expected: &str) {
    let vm_out = run_vm(src).expect("VM run failed");
    let c11_out = run_native_c11(src).expect("C11 run failed");
    assert_eq!(vm_out, expected, "VM output mismatch");
    assert_eq!(c11_out, expected, "C11 output mismatch");
    assert_eq!(vm_out, c11_out, "VM vs C11 parity mismatch");
}

#[cfg(target_os = "linux")]
#[test]
fn runtime_resource_failures_and_recovery() {
    let src = "use `std/sort`\nprint(sort.argsort([3.0, 1.0, 1.0]))\n";
    let parsed = parse(src, "failures.prpl");
    let checked = check_program(&parsed.program, "failures.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let emitted = emit_c11(&pir, None).unwrap();
    let (before, after) = include_str!("common/runtime_failures.c")
        .split_once("#include \"runtime.c\"")
        .unwrap();
    let source = format!("{before}{emitted}{after}");
    let dir = tempdir().unwrap();
    let bin = dir.path().join("resource-failures");
    std::fs::write(dir.path().join("data"), "zero\r\nαβ\nthird\nlast").unwrap();
    compile_c11_with_options(&source, &bin, &BuildOptions::default()).unwrap();
    let run = |arg| run_cmd_retry(Command::new(&bin).current_dir(dir.path()).arg(arg));
    for (arg, code) in [("m", "F008"), ("a", "F005"), ("e", "F005"), ("s", "F005")] {
        let out = run(arg);
        assert_eq!(out.status.code(), Some(2), "{arg}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(code),
            "{arg}: {out:?}"
        );
    }
    for (arg, expected) in [
        ("r", ""),
        ("f", "[1, 2, 0]\n"),
        ("i", "zero\nαβ\nthird\nlast\n"),
    ] {
        let out = run(arg);
        assert!(out.status.success(), "{arg}: {out:?}");
        assert_eq!(out.stdout, expected.as_bytes(), "{arg}");
    }
}

#[test]
fn positive_sort_ints_narrow_wide_and_parallel_match_vm_and_c11() {
    let src = r"
use `std/sort`
let a = [42, -7, 100, 0, -7, 15, 999999, -1000000]
print(sort.radix(a))
print(sort.radix_parallel(a))
print(sort.unstable(a))
print(sort.stable(a))
print(sort.argsort(a))
print(sort.nth(a, 0))
print(sort.nth(a, 3))
print(sort.nth(a, 7))
print(sort.topk(a, 3))
print(sort.is_sorted(a))
print(sort.is_sorted(sort.radix(a)))
let wide = [9223372036854775807, -9223372036854775807, 0, 5000000000000, -5000000000000]
print(sort.radix(wide))
";
    let expected = "\
[-1000000, -7, -7, 0, 15, 42, 100, 999999]
[-1000000, -7, -7, 0, 15, 42, 100, 999999]
[-1000000, -7, -7, 0, 15, 42, 100, 999999]
[-1000000, -7, -7, 0, 15, 42, 100, 999999]
[7, 1, 4, 3, 5, 0, 2, 6]
-1000000
0
999999
[999999, 100, 42]
false
true
[-9223372036854775807, -5000000000000, 0, 5000000000000, 9223372036854775807]
";
    assert_vm_and_c11_match(src, expected);
}

#[test]
fn positive_sort_floats_and_texts_match_vm_and_c11() {
    let src = r"
use `std/sort`
let fs = [3.5, -2.25, 0.0, 100.5, -2.25, 1.0]
print(sort.radix(fs))
print(sort.argsort(fs))
print(sort.nth(fs, 2))
print(sort.topk(fs, 2))
print(sort.is_sorted(fs))
print(sort.is_sorted(sort.radix(fs)))
let ts = [`pear`, `apple`, `banana`, `apple`]
print(sort.stable(ts))
print(sort.unstable(ts))
print(sort.argsort(ts))
print(sort.is_sorted(ts))
print(sort.is_sorted(sort.stable(ts)))
";
    let expected = "\
[-2.25, -2.25, 0.0, 1.0, 3.5, 100.5]
[1, 4, 2, 5, 0, 3]
0.0
[100.5, 3.5]
false
true
[\"apple\", \"apple\", \"banana\", \"pear\"]
[\"apple\", \"apple\", \"banana\", \"pear\"]
[1, 3, 2, 0]
false
true
";
    assert_vm_and_c11_match(src, expected);
}

#[test]
fn positive_search_all_algorithms_match_vm_and_c11() {
    let src = r"
use `std/search`
let xs = [10, 20, 20, 30, 40, 50, 60, 70, 80, 90, 100]
print(search.binary(xs, 10))
print(search.binary(xs, 60))
print(search.binary(xs, 100))
print(search.binary(xs, 55))
print(search.lower_bound(xs, 20))
print(search.upper_bound(xs, 20))
print(search.interp(xs, 70))
print(search.interp(xs, 75))
let ey = search.eytzinger_build(xs)
let p1 = search.eytzinger(ey, 60)
let p2 = search.eytzinger(ey, 55)
print(p1 > 0 && ey[p1] == 60)
print(p2 == -1)
let bt = search.btree_build(xs)
let b1 = search.btree(bt, 80)
let b2 = search.btree(bt, 10)
let b3 = search.btree(bt, 100)
let b4 = search.btree(bt, 55)
let b5 = search.btree(bt, 9223372036854775807)
print(b1 > 0 && bt[b1] == 80)
print(b2 > 0 && bt[b2] == 10)
print(b3 > 0 && bt[b3] == 100)
print(b4 == -1)
print(b5 == -1)
let ts = [`alpha`, `beta`, `gamma`, `omega`]
print(search.binary(ts, `gamma`))
print(search.binary(ts, `delta`))
";
    let expected = "\
0
6
10
-1
1
3
7
-1
true
true
true
true
true
true
true
2
-1
";
    assert_vm_and_c11_match(src, expected);
}

fn unboxed_body<'a>(source: &'a str, name: &str) -> &'a str {
    let signature = format!(" prpl_ufn_{name}(");
    let header = source
        .lines()
        .find(|line| {
            line.starts_with("static inline ") && line.contains(&signature) && line.ends_with(" {")
        })
        .unwrap_or_else(|| panic!("missing unboxed definition for {name}"));
    source
        .split_once(header)
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0
}

#[test]
fn positive_unboxed_c11_lowers_sort_and_search_directly() {
    let src = r"
use `std/sort`
use `std/search`
fn pipeline(n: int): int {
    let mut xs = fill(n, 0)
    for i in 0..n {
        xs[i] = (n - i) * 3
    }
    let s = sort.radix(xs)
    let p = sort.radix_parallel(xs)
    let ey = search.eytzinger_build(s)
    let bt = search.btree_build(p)
    let a = search.eytzinger(ey, 30)
    let b = search.btree(bt, 30)
    if a > 0 && b > 0 && ey[a] == 30 && bt[b] == 30 {
        return search.binary(s, 30)
    }
    return -1
}
print(pipeline(128))
";
    let parsed = parse(src, "unboxed_algo.prpl");
    let checked = check_program(&parsed.program, "unboxed_algo.prpl");
    assert!(
        checked.diags.is_empty(),
        "check errors: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit C11");
    let c = unboxed_body(&c, "pipeline");
    let derived = c.find("prpl_uv_xs.data = prpl_ud_xs;").unwrap();
    assert!(derived < c.find("prpl_ud_xs[prpl_uv_i]").unwrap());
    assert!(derived < c.find("prpl_usort_radix_i64(prpl_uv_xs)").unwrap());
    assert!(
        c.contains("prpl_usort_radix_i64("),
        "expected unboxed radix sort"
    );
    assert!(
        c.contains("prpl_usort_radix_parallel_i64("),
        "expected unboxed parallel radix sort"
    );
    assert!(
        c.contains("prpl_usearch_eytzinger_i64("),
        "expected unboxed eytzinger search"
    );
    assert!(
        c.contains("prpl_usearch_btree_i64("),
        "expected unboxed SIMD btree search"
    );
    assert_vm_and_c11_match(src, "9\n");
}

#[test]
fn negative_sort_nth_and_topk_reject_invalid_indices_on_vm_and_c11() {
    let bad_cases = [
        "use `std/sort`\nprint(sort.nth([10, 20, 30], -1))",
        "use `std/sort`\nprint(sort.nth([10, 20, 30], 3))",
        "use `std/sort`\nprint(sort.nth([], 0))",
        "use `std/sort`\nprint(sort.topk([10, 20, 30], -1))",
    ];
    for src in bad_cases {
        assert!(run_vm(src).is_err(), "VM must fault on: {src}");
        assert!(run_native_c11(src).is_err(), "C11 must fault on: {src}");
    }
}

#[test]
fn btree_reads_complete_nodes_only() {
    let src = r"
use `std/search`
let partial = [9, 10, 20, 30, 40, 50, 60, 70, 80, 5, 6, 7, 8, 9, 10, 11, 80]
print(search.btree(partial, 5))
print(search.btree(partial, 10))
print(search.btree([8, 10, 20, 30, 40, 50, 60, 70, 80, 90], 90))
print(search.btree(search.btree_build([5, 6, 7, 8, 9, 10, 11, 12, 13]), 5))
";
    assert_vm_and_c11_match(src, "-1\n1\n-1\n9\n");
}

#[test]
fn negative_search_empty_and_out_of_range_return_minus_one_and_checker_rejects_unknown_members() {
    let empty_src = r"
use `std/search`
print(search.binary([], 42))
print(search.interp([], 42))
print(search.eytzinger([], 42))
print(search.btree([], 42))
print(search.lower_bound([], 42))
print(search.upper_bound([], 42))
";
    assert_vm_and_c11_match(empty_src, "-1\n-1\n-1\n-1\n0\n0\n");

    for bad_member in [
        "use `std/sort`\nlet x = sort.nonexistent([1, 2])",
        "use `std/search`\nlet x = search.nonexistent([1, 2], 1)",
    ] {
        let parsed = parse(bad_member, "bad.prpl");
        let checked = check_program(&parsed.program, "bad.prpl");
        assert!(
            !checked.diags.is_empty(),
            "prpl-check must reject unknown member: {bad_member}"
        );
    }
}

#[test]
fn unboxed_bounds_and_float_search_match_the_mixed_algorithm_path() {
    let src = r"
use `std/bits`
use `std/sort`
use `std/search`

fn fast_loop(): int {
    let mut xs = fill(64, 0)
    let mut total = 0
    for i in 0..64 {
        xs[i] = i + 1
        let r = i % 16
        let q = div(i, 4)
        let m = bits.and(i, 63)
        total += xs[i] + xs[r] + xs[q] + xs[m]
    }
    return total
}

fn direct_float(fs: float[], key: float): int {
    let a = sort.radix(fs)
    let b = search.binary(a, key)
    let l = search.lower_bound(a, key)
    let u = search.upper_bound(a, key)
    let i = search.interp(a, key)
    return 1000 * b + 100 * l + 10 * u + i
}

fn float_algos(fs: float[]): float {
    let a = sort.radix(fs)
    let b = sort.radix_parallel(fs)
    let c = sort.unstable(fs)
    let d = sort.stable(fs)
    let idx = sort.argsort(fs)
    let k = sort.nth(fs, 1)
    let top = sort.topk(fs, 2)
    let ok = sort.is_sorted(a)
    let p1 = search.binary(a, 2.0)
    let p2 = search.lower_bound(a, 2.0)
    let p3 = search.upper_bound(a, 2.0)
    let p4 = search.interp(a, 2.0)
    if ok { return k + top[0] + float(b.len + c.len + d.len + idx.len + p1 + p2 + p3 + p4) }
    return 0.0
}

fn main() {
    print(fast_loop())
    print(float_algos([3.0, 1.0, 2.0]))
    print(direct_float([3.0, 1.0, 2.0, 2.0], 2.0))
    print(direct_float([3.0, 1.0, 2.0, 2.0], 4.0))
}
";
    let parsed = parse(src, "unboxed_all.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "unboxed_all.prpl");
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let c = prpl_backend_c11::emit_c11(&pir, None).expect("emit_c11");
    let fast = unboxed_body(&c, "fast_loop");
    assert!(
        fast.contains("prpl_ud_xs["),
        "expected direct data-ptr bounds-elided access"
    );
    assert!(
        fast.contains("uint64_t"),
        "expected unsigned fast rem/div lowering"
    );
    let direct = unboxed_body(&c, "direct_float");
    assert!(direct.contains("prpl_usort_radix_f64("));
    for method in ["binary", "lower_bound", "upper_bound", "interp"] {
        assert!(
            direct.contains(&format!("prpl_usearch_{method}_f64(")),
            "{method}"
        );
    }
    assert_vm_and_c11_match(src, "5248\n22.0\n1131\n-561\n");
}

#[test]
fn dense_payloads_keep_zero_initialization_and_boundary_writes() {
    let src = r"
fn check(n: int) {
    let mut xs = fill(n, 0)
    xs[0] += 4
    xs[n - 1] += 9
    print(xs[0], xs[1], xs[n - 1])
}
check(524287)
check(524288)
check(524289)
check(524288)";
    assert_vm_and_c11_match(src, &"4 0 9\n".repeat(4));
}

#[test]
fn json_integer_projection_respects_sign_width_and_invalid_tokens() {
    let src = r#"
type Row = { value: int }
for line in [`\{"value":-999999999999999999}`, `\{"value":999999999999999999}`,
             `\{"value":-9223372036854775808}`, `\{"value":9223372036854775807}`,
             `\{"value":-}`, `\{"value":00}`, `\{"value":-0}`, `\{"value":17}`] {
    let row = line as Row or skip
    print(row.value)
}"#;
    assert_vm_and_c11_match(
        src,
        "-999999999999999999\n999999999999999999\n-9223372036854775808\n9223372036854775807\n17\n",
    );
}
