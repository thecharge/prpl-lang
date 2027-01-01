//! Complete 100% stdlib inventory accounting against `prpl_stdlib::STD_MODULES`.

use super::cases_crypto_proto::CRYPTO_PROTO_CASES;
use super::cases_data::DATA_CASES;
use super::cases_effectful::EFFECTFUL_CASES;
use super::cases_frame_plot::FRAME_PLOT_CASES;
use super::cases_numeric::NUMERIC_CASES;
use super::harness::ParityCase;
use prpl_stdlib::{STD_MODULES, std_module_members};
use std::collections::{BTreeMap, BTreeSet};

/// Small, explicitly justified exclusion list for callable stdlib members that
/// cannot be executed deterministically in a single-process batch test.
pub const EXCLUSIONS: &[(&str, &str, &str)] = &[
    (
        "std/http",
        "serve",
        "blocking HTTP server loop requires multi-process/background client orchestration",
    ),
    (
        "std/http",
        "serve_tls",
        "blocking TLS HTTP server loop requires background TLS client orchestration",
    ),
    (
        "std/http",
        "serve_fixed",
        "blocking fixed-response HTTP server loop",
    ),
    (
        "std/net",
        "tcp_accept",
        "blocking accept call requires concurrent peer connection",
    ),
    (
        "std/net",
        "unix_listen",
        "creates persistent filesystem socket path; accept is blocking",
    ),
    (
        "std/net",
        "unix_accept",
        "blocking Unix domain socket accept call",
    ),
    (
        "std/os",
        "exit",
        "terminates the current process immediately",
    ),
    (
        "std/os",
        "stdin_read_all",
        "blocks waiting for interactive stdin EOF",
    ),
    (
        "std/os",
        "stdin_read_bytes",
        "blocks waiting for interactive stdin bytes",
    ),
    (
        "std/gpu",
        "run",
        "requires GPU kernel syntax and GPU hardware/driver runtime",
    ),
    (
        "std/gpu",
        "dispatch",
        "requires GPU kernel syntax and GPU hardware/driver runtime",
    ),
    (
        "std/testing",
        "run",
        "compiler gate E043 restricts testing.run to @e2e test blocks",
    ),
];

pub fn all_parity_cases() -> Vec<&'static ParityCase> {
    let mut all = Vec::new();
    for slice in [
        NUMERIC_CASES,
        DATA_CASES,
        FRAME_PLOT_CASES,
        CRYPTO_PROTO_CASES,
        EFFECTFUL_CASES,
    ] {
        all.extend(slice.iter());
    }
    all
}

pub fn assert_complete_inventory_accounting() {
    let catalog = collect_catalog();
    let tested = collect_tested_methods();
    let excluded = collect_exclusions();

    verify_no_overlap(&tested, &excluded);
    verify_no_stale_entries(&catalog, &tested, &excluded);
    verify_no_missing_entries(&catalog, &tested, &excluded);
}

fn collect_catalog() -> BTreeSet<(String, String)> {
    let mut catalog = BTreeSet::new();
    for module in STD_MODULES {
        let short = module.path.strip_prefix("std/").expect("std/ prefix");
        for member in std_module_members(short) {
            if member.arity.is_some() {
                catalog.insert((module.path.to_owned(), member.name.to_owned()));
            }
        }
    }
    catalog
}

fn collect_tested_methods() -> BTreeSet<(String, String)> {
    let mut tested = BTreeSet::new();
    for case in all_parity_cases() {
        for &(module, methods) in case.entries {
            let short = module.strip_prefix("std/").expect("std/ prefix");
            for &method in methods {
                let needle = format!("{short}.{method}(");
                assert!(
                    case.source.contains(&needle),
                    "case '{}' claims {module}.{method} is tested, but '{}' not found in source",
                    case.name,
                    needle
                );
                tested.insert((module.to_owned(), method.to_owned()));
            }
        }
    }
    tested
}

fn collect_exclusions() -> BTreeMap<(String, String), &'static str> {
    let mut excluded = BTreeMap::new();
    for &(module, method, reason) in EXCLUSIONS {
        assert!(
            !reason.trim().is_empty(),
            "exclusion {module}.{method} must have a non-empty reason"
        );
        let prev = excluded.insert((module.to_owned(), method.to_owned()), reason);
        assert!(prev.is_none(), "duplicate exclusion {module}.{method}");
    }
    excluded
}

fn verify_no_overlap(
    tested: &BTreeSet<(String, String)>,
    excluded: &BTreeMap<(String, String), &'static str>,
) {
    let overlap: Vec<_> = tested
        .iter()
        .filter(|key| excluded.contains_key(*key))
        .collect();
    assert!(
        overlap.is_empty(),
        "methods listed in both tested and exclusions: {overlap:?}"
    );
}

fn verify_no_stale_entries(
    catalog: &BTreeSet<(String, String)>,
    tested: &BTreeSet<(String, String)>,
    excluded: &BTreeMap<(String, String), &'static str>,
) {
    let stale_tested: Vec<_> = tested.difference(catalog).collect();
    assert!(
        stale_tested.is_empty(),
        "tested methods not in STD_MODULES: {stale_tested:?}"
    );
    let stale_excluded: Vec<_> = excluded
        .keys()
        .filter(|key| !catalog.contains(*key))
        .collect();
    assert!(
        stale_excluded.is_empty(),
        "excluded methods not in STD_MODULES: {stale_excluded:?}"
    );
}

fn verify_no_missing_entries(
    catalog: &BTreeSet<(String, String)>,
    tested: &BTreeSet<(String, String)>,
    excluded: &BTreeMap<(String, String), &'static str>,
) {
    let missing: Vec<_> = catalog
        .iter()
        .filter(|key| !tested.contains(*key) && !excluded.contains_key(*key))
        .collect();
    assert!(
        missing.is_empty(),
        "unaccounted callable stdlib methods ({}): {missing:?}",
        missing.len()
    );
}
