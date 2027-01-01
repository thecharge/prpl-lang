#![forbid(unsafe_code)]

//! Exhaustive standard-library execution & cross-backend parity test suite.

mod stdlib_parity;

use stdlib_parity::cases_crypto_proto::CRYPTO_PROTO_CASES;
use stdlib_parity::cases_data::DATA_CASES;
use stdlib_parity::cases_effectful::EFFECTFUL_CASES;
use stdlib_parity::cases_frame_plot::FRAME_PLOT_CASES;
use stdlib_parity::cases_numeric::NUMERIC_CASES;
use stdlib_parity::cases_targets_and_special::{
    verify_cranelift_stdlib_parity, verify_embedded_object_and_wasm_lite,
    verify_error_semantics_parity, verify_memory_limit_and_engines,
    verify_unsupported_target_rejections,
};
use stdlib_parity::harness::{ParityCase, verify_case};
use stdlib_parity::inventory::assert_complete_inventory_accounting;

fn run_cases(cases: &'static [ParityCase]) {
    prpl_test_support::case_pool::collect(cases.len(), |idx| {
        verify_case(&cases[idx]);
    });
}

#[test]
fn inventory_accounting_covers_every_stdlib_callable_member() {
    assert_complete_inventory_accounting();
}

#[test]
fn pure_numeric_and_scientific_parity() {
    run_cases(NUMERIC_CASES);
}

#[test]
fn collections_encoding_time_iso_and_frame_plot_parity() {
    run_cases(DATA_CASES);
    run_cases(FRAME_PLOT_CASES);
}

#[test]
fn crypto_pqc_cert_bpe_and_hw_proto_ui_parity() {
    run_cases(CRYPTO_PROTO_CASES);
}

#[test]
fn effectful_host_modules_parity() {
    run_cases(EFFECTFUL_CASES);
}

#[test]
fn cranelift_supported_stdlib_parity() {
    verify_cranelift_stdlib_parity();
}

#[test]
fn error_semantics_parity_across_backends() {
    verify_error_semantics_parity();
}

#[test]
fn memory_limit_and_engine_behavior() {
    verify_memory_limit_and_engines();
}

#[test]
fn embedded_object_and_wasm_lite_compilation() {
    verify_embedded_object_and_wasm_lite();
}

#[test]
fn unsupported_target_rejection_wasm_and_embedded() {
    verify_unsupported_target_rejections();
}
