#![no_main]

use libfuzzer_sys::fuzz_target;
use prpl_check::{
    ClusterConfig, check_compliance_and_security_at_level, check_memory_boundaries, check_program,
    check_soundness_passes,
};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::{format_source, parse};
use std::collections::BTreeMap;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let parsed = parse(src, "fuzz.prpl");
        let _ = check_program(&parsed.program, "fuzz.prpl");
        let _ = check_soundness_passes(&parsed.program, "fuzz.prpl");
        let _ = check_compliance_and_security_at_level(
            &parsed.program,
            &ComplianceConfig::default(),
            3,
            "fuzz.prpl",
        );
        let _ = check_memory_boundaries(
            &parsed.program,
            &ClusterConfig::default(),
            &BTreeMap::new(),
            "fuzz.prpl",
        );
        let fmt1 = format_source(src);
        let fmt2 = format_source(&fmt1);
        debug_assert_eq!(fmt1, fmt2);
    }
});
