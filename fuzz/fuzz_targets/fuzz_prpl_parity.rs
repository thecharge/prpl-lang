#![no_main]
//! Mutate bounded program choices, then check both processes against an independent oracle.
use libfuzzer_sys::fuzz_target;
use prpl_test_support::engine_parity::{candidate, compare};

fuzz_target!(|data: &[u8]| {
    let cli = candidate();
    compare(&cli, data, false);
    compare(&cli, data, true);
});
