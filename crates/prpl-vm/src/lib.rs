//! PRPL Tier-0 Reference VM (`prpl-vm`, Tasks 5.4 & 5.5).
//!
//! Provides the pure-Rust AST evaluator, fault model (`F001`–`F009`),
//! `std/probe` exact counters, simulated slab control bytes & CLOCK spill
//! (`T-R`/`S-R`), and deterministic multi-node `@stage` simulator (`B-DST-2`).

mod board;
mod builtins_rt;
pub mod eval;
pub mod float_row;
mod methods;
mod pkg_loader;
pub mod sim;
pub mod snapshots;
mod validate;
pub mod value;

pub use eval::{
    VmConfig, VmOtelSpan, VmOutcome, run_bundle, run_bundle_to, run_program,
    run_program_with_globals,
};
pub use indexmap::IndexMap;
pub use prpl_stdlib::catalog::std_module_names;
pub use sim::{
    ClusterSimulator, NodeError, RegionMeta, RegionStatus, SimulatedAllocator, SlabSlot,
    SlotProfile, SlotState,
};
pub use value::{Value, VmFault, show_value};
