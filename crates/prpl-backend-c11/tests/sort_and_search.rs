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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_positive_sort_ints_narrow_wide_and_parallel_matc.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_positive_sort_floats_and_texts_match_vm_and_c11.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_positive_search_all_algorithms_match_vm_and_c11.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_positive_unboxed_c11_lowers_sort_and_search_dire.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_btree_reads_complete_nodes_only.prpl"
    ));
    assert_vm_and_c11_match(src, "-1\n1\n-1\n9\n");
}

#[test]
fn negative_search_empty_and_out_of_range_return_minus_one_and_checker_rejects_unknown_members() {
    let empty_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_negative_search_empty_and_out_of_range_return_mi.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_unboxed_bounds_and_float_search_match_the_mixed_.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_dense_payloads_keep_zero_initialization_and_boun.prpl"
    ));
    assert_vm_and_c11_match(src, &"4 0 9\n".repeat(4));
}

#[test]
fn json_integer_projection_respects_sign_width_and_invalid_tokens() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/sort_and_search_json_integer_projection_respects_sign_width_and_.prpl"
    ));
    assert_vm_and_c11_match(
        src,
        "-999999999999999999\n999999999999999999\n-9223372036854775808\n9223372036854775807\n17\n",
    );
}
