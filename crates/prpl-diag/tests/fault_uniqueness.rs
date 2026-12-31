//! Regression checks guaranteeing every `F0xx` runtime fault code has a single meaning.

use prpl_diag::{CATALOG, Severity, code, lookup_code, native};
use std::collections::BTreeSet;

#[test]
fn fault_codes_are_unique_and_non_colliding() {
    let mut seen_codes = BTreeSet::new();
    let mut seen_summaries = BTreeSet::new();
    let mut fault_codes = Vec::new();

    for entry in CATALOG {
        assert!(
            seen_codes.insert(entry.code),
            "duplicate diagnostic code in CATALOG: {}",
            entry.code
        );
        if entry.severity == Severity::Fault {
            assert!(
                entry.code.starts_with('F'),
                "fault entry {} must use F0xx code",
                entry.code
            );
            assert!(
                seen_summaries.insert(entry.summary),
                "duplicate fault meaning for {}: {}",
                entry.code,
                entry.summary
            );
            fault_codes.push(entry.code);
        }
    }

    assert!(fault_codes.contains(&code::F009));
    assert!(fault_codes.contains(&code::F011));
}

#[test]
fn landlock_sandbox_fault_uses_dedicated_f011_not_f009() {
    let f009 = lookup_code(code::F009).expect("F009 must be registered");
    assert_eq!(f009.severity, Severity::Fault);
    assert!(
        f009.summary.to_ascii_lowercase().contains("array"),
        "F009 must remain array-shape mismatch: {}",
        f009.summary
    );

    let f011 = lookup_code(code::F011).expect("F011 must be registered");
    assert_eq!(f011.severity, Severity::Fault);
    assert!(
        f011.summary.to_ascii_lowercase().contains("sandbox")
            || f011.summary.to_ascii_lowercase().contains("landlock"),
        "F011 must describe sandbox/Landlock enforcement: {}",
        f011.summary
    );

    assert!(
        code::C_HEADER.contains("#define PRPL_CODE_F011 \"F011\""),
        "C_HEADER must expose PRPL_CODE_F011"
    );
    assert!(
        native::SANDBOX_HEADER.contains("F011:"),
        "SANDBOX_HEADER must emit F011"
    );
    assert!(
        !native::SANDBOX_HEADER.contains("F009:"),
        "SANDBOX_HEADER must not reuse F009"
    );
}
