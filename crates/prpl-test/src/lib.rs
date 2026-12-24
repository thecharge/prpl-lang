//! PRPL test execution engine, mutation tester, type-driven fuzzer, and
//! deterministic E2E documentation generator (`prpl-test`, Tasks 5.6 & 5.7).

mod curriculum;
mod doc_recipe;
mod doc_render;
pub mod docgen;
pub mod kb_doc;
mod kb_render;
pub mod mutate;
pub mod runner;
mod sources;
mod starter_doc;

pub use docgen::{
    DocBundle, DocEntry, DriftReport, KbEntry, check_doc_drift, doc_fingerprint,
    generate_docs_from_source, write_doc_bundle,
};
pub use kb_doc::{KbDocOutcome, run_kb_doc};
pub use mutate::{
    ExcludedMutant, FuzzCrash, MutantRecord, MutationReport, run_mutation_suite, run_type_fuzzer,
};
pub use runner::{
    CoverageReport, MockRegistry, SeededRng, SnapshotMode, TestCaseResult, TestRunConfig,
    TestSuiteReport, TestTier, check_snapshot, run_package_tests, run_property_factory,
    run_test_source, test_tier, testing_run,
};
