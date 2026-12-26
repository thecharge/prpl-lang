//! Check the codes, locations and repair instructions used by package and test tools.
use prpl_diag::{Diagnostic, Severity, dependencies as dep, testing as test};

const FILE: &str = "pkg.toml";

fn report(d: &Diagnostic, line: usize, code: &str, message: &str, repair: &str) {
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.file, FILE);
    assert_eq!(d.line, line);
    assert_eq!(d.code, code);
    assert!(d.message.contains(message), "{}", d.message);
    assert!(!d.why.is_empty());
    assert!(d.fix.contains(repair), "{}", d.fix);
}

#[test]
fn empty_inputs_failed_baselines_and_low_scores_have_distinct_repairs() {
    report(
        &test::no_sources(FILE),
        1,
        "E001",
        "no PRPL source",
        ".prpl",
    );
    report(
        &test::no_coverage(FILE),
        1,
        "E040",
        "no statements",
        "sources",
    );
    report(
        &test::coverage(FILE, 6, 74, 91),
        6,
        "E040",
        "74% is below minimum 91%",
        "branches",
    );
    let baseline = test::mutation_baseline(FILE);
    report(&baseline, 1, "E041", "before mutation", "prpl test");
    assert!(
        baseline
            .why
            .contains("at least one passing test and no failures")
    );
    let missing = test::missing_tier(FILE, 9);
    report(&missing, 9, "E043", "test tier", "each missing tier");
    assert!(missing.why.contains("@unit, @integration, @e2e"));
}

#[test]
fn exclusion_diagnostics_preserve_both_manifest_and_affected_source_lines() {
    let source = "work.prpl";
    for (diagnostic, suggestion) in [
        (
            test::mutation_comment(FILE, 4, source, 17),
            "// mutate: skip",
        ),
        (test::mutation_reason(FILE, 4, source, 17), "@mutate_skip("),
        (
            test::manifest_exclusion_reason(FILE, 4, source, 17),
            "reason =",
        ),
    ] {
        report(&diagnostic, 4, "E044", "work.prpl:17", suggestion);
        assert!(diagnostic.message.contains("reason"));
    }
    report(
        &test::exclusion_reason(FILE, 8),
        8,
        "E044",
        "non-empty reason",
        "@mutate(",
    );
}

#[test]
fn case_discovery_and_snapshot_failures_preserve_the_cause() {
    let row = test::duplicate_case("sort", "empty", "work.prpl", 9, 2, 8);
    assert!(row.starts_with("E042:"));
    assert!(row.contains("work.prpl:9 (rows 2 and 8)"));
    report(
        &test::empty_table(FILE, 7, "sort"),
        7,
        "E042",
        "'sort' has no cases",
        "case list",
    );
    report(
        &test::table_error(FILE, 7, "sort", "bad row"),
        7,
        "E042",
        "'sort': bad row",
        "fields",
    );
    let error = std::io::Error::other("disk full");
    let save = test::save_snapshot(FILE, &error);
    report(&save, 1, "E042", "save test snapshots", "write access");
    assert_eq!(save.why, "disk full");
    assert_eq!(
        test::read_snapshot("sort", &error),
        "cannot read snapshot 'sort': disk full"
    );
}

#[test]
fn test_reports_keep_one_fault_code_and_the_reproduction_seed() {
    for action in [test::unit_database("fetch"), test::unit_process("run")] {
        let d = test::unit_operation(FILE, 5, &action);
        report(&d, 5, "E043", "unit test", "integration test");
        assert_eq!(format!("E043: {}", d.message), action);
        assert_eq!(test::fault("F001", &action), action);
    }
    assert_eq!(test::fault("F001", "failed"), "F001: failed");
    assert_eq!(
        test::property_failure("bad sum", 51, "x=3"),
        "bad sum (seed 51, x=3)"
    );
    assert!(test::generation_failure("count", 87).ends_with("for 'count' (seed 87)"));
}

#[test]
fn archive_diagnostics_distinguish_listing_extraction_and_rejected_entries() {
    let (name, version) = ("math", "1.2.3");
    let inspect = dep::archive_inspection(FILE, 12, name, version);
    report(
        &inspect,
        12,
        "E033",
        "inspect registry archive for 'math@1.2.3'",
        "tar",
    );
    for (failure, reason) in [
        (
            dep::archive_listing(FILE, 12, name, version),
            "listed safely",
        ),
        (
            dep::archive_extraction(FILE, 12, name, version),
            "extracted safely",
        ),
    ] {
        report(
            &failure,
            12,
            "E033",
            "corrupt registry archive for 'math@1.2.3'",
            "archive",
        );
        assert!(failure.why.contains(reason));
    }
    let entry = dep::unsafe_archive_entry(FILE, 12, name, version, "../lib");
    report(&entry, 12, "E035", "'math@1.2.3': ../lib", "path traversal");
}

#[test]
fn registry_failures_identify_the_package_and_the_failed_step() {
    for (failure, problem, repair) in [
        (
            dep::missing_hash_directory(FILE, 3),
            "directory not found",
            "prpl lock",
        ),
        (
            dep::unreadable_hash_file(FILE, 3),
            "read package file",
            "permissions",
        ),
        (
            dep::cache_directory(FILE, 3),
            "registry cache directory",
            "write permissions",
        ),
        (
            dep::curl_invocation(FILE, 3, "local"),
            "curl for registry 'local'",
            "mirror",
        ),
        (
            dep::fetch_aborted(FILE, 3, "math", "1.0.0"),
            "aborted for 'math@1.0.0'",
            "network",
        ),
        (
            dep::offline_registry(FILE, 3, "math", "1.0.0"),
            "miss for 'math@1.0.0'",
            "prpl lock",
        ),
    ] {
        report(&failure, 3, "E033", problem, repair);
    }
    let private = dep::private_fetch(FILE, 7, "math", "1.0.0", "unavailable");
    report(
        &private,
        7,
        "E033",
        "failed for 'math@1.0.0'",
        "registry URL",
    );
    assert_eq!(private.why, "Registry download failed: unavailable");
}

#[test]
fn repository_failures_distinguish_missing_tools_cache_and_release() {
    for (failure, problem, repair) in [
        (
            dep::dependency_cache(FILE, 8),
            "dependency cache directory",
            "write permissions",
        ),
        (
            dep::git_invocation(FILE, 8, "math"),
            "invoke git for 'math'",
            "Install git",
        ),
        (
            dep::git_failure(FILE, 8, "clone", "math", "unavailable"),
            "git clone failed for 'math'",
            "repository URL",
        ),
        (
            dep::offline_git(FILE, 8, "math"),
            "offline cache miss",
            "prpl lock",
        ),
    ] {
        report(&failure, 8, "E033", problem, repair);
    }
    let tag = dep::missing_release(FILE, 8, "1.2.3", "math");
    report(&tag, 8, "E050", "release '1.2.3' for 'math'", "pin tag/rev");
    report(
        &dep::dependency_collision(FILE, 8, "math"),
        8,
        "E014",
        "local folder 'math/'",
        "Rename",
    );
}

#[test]
fn vm_reports_both_limits_in_their_original_units() {
    assert_eq!(
        test::vm_budget(17, 430),
        "test exceeded its 17 ms or 430 step limit"
    );
    assert_eq!(test::timeout(17), "test exceeded its time limit of 17 ms");
}
