//! Mutation-killing unit tests for `std/sort`, `std/search`, and scientific dispatch in `prpl-vm`.

use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};

fn run_ok(src: &str) -> String {
    let parsed = parse(src, "vm_algo.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    out.stdout
}

fn run_fault(src: &str) {
    let parsed = parse(src, "vm_algo_err.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert_ne!(
        out.exit_code, 0,
        "expected VM fault, stdout={:?}",
        out.stdout
    );
}

#[test]
fn vm_sort_and_search_cover_int_float_text_and_mixed_lists() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_algo_mutants_vm_sort_and_search_cover_int_float_text_and_mixe.prpl"
    ));
    assert_eq!(run_ok(src).trim(), "algo_ok");
}

#[test]
fn vm_sort_and_search_error_paths_fault_cleanly() {
    run_fault("use `std/sort`\nlet _ = sort.radix()\n");
    run_fault("use `std/sort`\nlet _ = sort.nth([1, 2], 5)\n");
    run_fault("use `std/sort`\nlet _ = sort.nth([1, 2], `bad`)\n");
    run_fault("use `std/sort`\nlet _ = sort.nth(42, 0)\n");
    run_fault("use `std/sort`\nlet _ = sort.topk([1, 2], -1)\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([`a`, `b`])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([1, `a`])\n");
    run_fault("use `std/sort`\nlet _ = sort.unstable([`a`, 1])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix([true, false])\n");
    run_fault("use `std/sort`\nlet _ = sort.radix(42)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build()\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build([1.5, 2.5])\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build([`a`])\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger_build(42)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.eytzinger(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.btree_build([`a`])\n");
    run_fault("use `std/search`\nlet _ = search.btree([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.btree(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.binary()\n");
    run_fault("use `std/search`\nlet _ = search.binary([1, 2])\n");
    run_fault("use `std/search`\nlet _ = search.binary(42, 1)\n");
    run_fault("use `std/search`\nlet _ = search.binary([1, 2], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.binary([1.0, 2.0], `bad`)\n");
    run_fault("use `std/search`\nlet _ = search.binary([`a`, `b`], 1)\n");
    run_fault("use `std/search`\nlet _ = search.interp([`a`, `b`], `a`)\n");
    run_fault("use `std/fft`\nlet _ = fft.rfft(42)\n");
}

#[test]
fn vm_scientific_module_dispatch_covers_all_arms() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_algo_mutants_vm_scientific_module_dispatch_covers_all_arms.prpl"
    ));
    assert_eq!(run_ok(src).trim(), "sci_ok");
}

#[test]
fn vm_algo_and_validate_kill_remaining_mutants() {
    let dir = std::env::temp_dir().join(format!("prpl_vm_mut_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let json_str_path = dir.join("str.json");
    let json_obj_path = dir.join("obj.json");
    let yaml_str_path = dir.join("str.yaml");
    let floats_path = dir.join("floats.json");
    std::fs::write(&json_str_path, r#""hello""#).unwrap();
    std::fs::write(&json_obj_path, r#"{"a":1}"#).unwrap();
    std::fs::write(&yaml_str_path, r#""hello""#).unwrap();
    std::fs::write(&floats_path, "[3.5, 1.5, 2.5]").unwrap();

    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-vm/vm_algo_mutants_vm_algo_and_validate_kill_remaining_mutants.prpl"
    ));
    let parsed = parse(src, "vm_mut.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = VmConfig {
        base_dir: dir.clone(),
        ..VmConfig::default()
    };
    let out = run_program(&parsed.program, &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.exit_code, 0, "fault={:?}", out.fault);
    assert_eq!(out.stdout.trim(), "mut_ok");
}
