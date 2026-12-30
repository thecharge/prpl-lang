//! Bundled-only mutation testing engine driven by the embedded `SQLite` hypergraph.
//!
//! Eliminates legacy per-mutant `cargo-mutants` rebuilds, 4x sequential Python replay,
//! and hardcoded release waivers. Uses `cargo-mutastic` single-build schemata scoped to
//! changed crates and tracks every mutant and crate closure directly in `SQLite`.

mod discover;
pub mod incremental;
mod report;
mod runner;

pub use discover::{changed_crates_since, resolve_base_rev};
pub use incremental::{
    CoverageSelection, FunctionMutantCacheKey, MutantExecOutcome, MutantVerdict,
    SchemataCampaignReport, SchemataMutant, discover_schemata_mutants, order_mutants_fail_fast,
    run_repo_schemata_campaign, run_schemata_campaign, select_covering_tests,
};
pub use report::{CrateMutationResult, MutationCampaignReport, parse_mutastic_report};
pub use runner::{run_bundled_mutations, run_bundled_mutations_with_options};
