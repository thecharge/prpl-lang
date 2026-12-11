#![no_main]

use libfuzzer_sys::fuzz_target;
use prpl_check::check_program;
use prpl_syntax::{format_source, parse};

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let parsed = parse(src, "fuzz.prpl");
        let _ = check_program(&parsed.program, "fuzz.prpl");
        let fmt1 = format_source(src);
        let fmt2 = format_source(&fmt1);
        debug_assert_eq!(fmt1, fmt2);
    }
});
