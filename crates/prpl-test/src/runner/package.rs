use super::{
    SuiteAccum, TestRunConfig, TestSuiteReport, TestTier, compute_statement_coverage,
    enforce_tier_and_coverage, run_single_test, run_table_test, split_decls_and_tests, test_tier,
    write_p0_snapshots,
};
use prpl_syntax::ast::{Item, Program};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Run package tests with their original file paths and a single coverage policy.
pub fn run_package_tests(
    file: &str,
    program: &Program,
    siblings: &[(PathBuf, Program)],
    cfg: &TestRunConfig,
) -> TestSuiteReport {
    let mut report = TestSuiteReport::default();
    let mut covered_set = BTreeSet::new();
    for (path, sibling) in siblings {
        let local = TestRunConfig {
            source_file: Some(path.clone()),
            ..cfg.clone()
        };
        run_file_tests(
            &path.to_string_lossy(),
            sibling,
            &local,
            &mut report,
            &mut covered_set,
        );
    }
    let decls = run_file_tests(file, program, cfg, &mut report, &mut covered_set);
    let (cov_count, total_count, missed_by_file) =
        compute_statement_coverage(file, &decls, cfg, &covered_set);
    enforce_tier_and_coverage(
        file,
        cfg,
        total_count,
        cov_count,
        missed_by_file,
        &mut report,
    );
    report
}

fn run_file_tests(
    file: &str,
    program: &Program,
    cfg: &TestRunConfig,
    report: &mut TestSuiteReport,
    covered_set: &mut BTreeSet<(String, usize)>,
) -> Vec<Item> {
    let (decls, tests) = split_decls_and_tests(program);
    let mut pending_snaps: BTreeMap<String, String> = BTreeMap::new();

    for t in &tests {
        let tier = test_tier(&t.decorators);
        if let Some(wanted) = cfg.tier_filter
            && tier != wanted
        {
            continue;
        }
        match tier {
            TestTier::Unit => report.unit_count += 1,
            TestTier::Integration => report.integration_count += 1,
            TestTier::E2e => report.e2e_count += 1,
        }
        if let Some((pat, iter_expr)) = &t.for_each {
            let mut acc = SuiteAccum {
                report,
                covered_set,
                pending_snaps: &mut pending_snaps,
            };
            run_table_test(file, &decls, t, (pat, iter_expr), tier, cfg, &mut acc);
        } else {
            let (res, cov, snaps) =
                run_single_test(file, &decls, &t.name, &t.body, tier, cfg, None);
            covered_set.extend(cov);
            if res.passed {
                pending_snaps.extend(snaps);
            }
            report.cases.push(res);
        }
    }

    if !pending_snaps.is_empty()
        && let Some(src_path) = cfg.source_file.as_deref()
    {
        write_p0_snapshots(src_path, &pending_snaps);
    }

    decls
}
