//! Regression tests for alpha.8.8 Tasks 2.1, 2.2, 2.3, 2.4, and 2.8.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;

fn emit_source(src: &str, name: &str) -> String {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "{name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    emit_c11(&pir, None).expect("emit_c11")
}

fn run_native(src: &str, name: &str) -> String {
    let c = emit_source(src, name);
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    compile_c11_to_binary(&c, &bin).expect("compile_c11_to_binary");
    let out = Command::new(&bin).output().expect("run native");
    assert!(
        out.status.success(),
        "{name} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn task_2_1_and_2_3_mem_limit_scopes_closure_env_and_only_captures_free_vars() {
    let push_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/alpha88_push_beside_limit.prpl"
    ));
    let push_c = emit_source(push_src, "alpha88_push_beside_limit.prpl");
    assert!(push_c.contains("prpl_limit_enter("), "missing limit_enter");
    assert!(
        push_c.contains("prpl_limit_finish("),
        "missing limit_finish"
    );
    assert!(
        !push_c.contains("\"sums\", prpl_v_sums"),
        "outer `sums` must not be captured by mem.limit closure"
    );
    assert_eq!(
        run_native(push_src, "alpha88_push_beside_limit.prpl"),
        "4000 7998"
    );

    let leak_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/alpha88_limit_leaks.prpl"
    ));
    assert_eq!(run_native(leak_src, "alpha88_limit_leaks.prpl"), "15996000");
}

#[test]
fn task_2_2_yield_comprehension_uses_scoped_per_iteration_rewind() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/alpha88_yield_keeps_scratch.prpl"
    ));
    let c = emit_source(src, "alpha88_yield_keeps_scratch.prpl");
    assert!(
        c.contains("pv_self_push_in_parent("),
        "comprehension calling work() should promote yielded element into parent"
    );
    assert!(
        c.contains("prpl_scope_begin("),
        "comprehension calling work() should rewind per-iteration scratch scope"
    );
    assert_eq!(
        run_native(src, "alpha88_yield_keeps_scratch.prpl"),
        "40 1099511627776 1099512017737"
    );
}

#[test]
fn task_2_4_record_list_field_read_uses_direct_columnar_access() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/alpha88_record_list_calls.prpl"
    ));
    let c = emit_source(src, "alpha88_record_list_calls.prpl");
    assert!(
        c.contains("pv_index_field("),
        "cells[who].x should use zero-alloc pv_index_field"
    );
    assert_eq!(run_native(src, "alpha88_record_list_calls.prpl"), "4000");
}

#[test]
fn task_2_8_u256_mask_checks_use_zero_alloc_bitwise_helpers() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/alpha88_u256_mask_ops.prpl"
    ));
    let c = emit_source(src, "alpha88_u256_mask_ops.prpl");
    assert!(
        c.contains("pv_word_and_nonzero("),
        "missing pv_word_and_nonzero"
    );
    assert!(
        c.contains("pv_word_and_shl_nonzero("),
        "missing pv_word_and_shl_nonzero"
    );
    assert!(c.contains("pv_word_test_bit("), "missing pv_word_test_bit");
    assert_eq!(run_native(src, "alpha88_u256_mask_ops.prpl"), "256 4 4");
}
