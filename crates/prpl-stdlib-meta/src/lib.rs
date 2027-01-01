//! Thin PRPL standard library metadata crate (`crates/prpl-stdlib-meta`).
//!
//! Contains the pure built-in catalog, `std/*` module registry, capability/taint/target
//! annotations, decorator & core-type member specs, and pure scalar/memory-size helpers
//! with zero heavy runtime dependencies.

pub mod array;
#[cfg(test)]
mod array_tests;
pub mod builtins;
pub mod catalog;
mod catalog_decorators;
pub mod catalog_sys;
mod catalog_time;
mod catalog_types;
pub mod catalog_wave_b2;
pub mod catalog_wave_c3;
pub mod math;
pub mod modules;
mod sci_a;
mod sci_b;
mod sci_c;

pub use builtins::{
    BUILTINS, BuiltinSpec, Parameter, TREE_REDUCE_BLOCK, TaintRole, TargetProfile, TargetSupport,
    checked_div_i64, checked_pow_i64, lookup_builtin, unicode_scalar_len, utf8_byte_len,
};
pub use catalog::{
    CANONICAL_DECORATORS, DecoratorSpec, StdMemberSpec, TypeMemberSpec, core_type_members,
    std_module_has_member, std_module_members,
};
pub use catalog_types::GRAPH_NAMES;
pub use modules::{
    STD_MODULES, StdModuleSpec, check_module_target_support, lookup_std_module, parse_mem_size_str,
    parse_mem_unit_multiplier,
};
pub use sci_a::{fft, fixed, frame, inference, integrate};
pub use sci_b::{interpolate, linalg, ndimage, optimize, path, plot};
pub use sci_c::{search, signal, sort, sparse, spatial};

/// Canonical PRPL toolchain version string (`std/meta`).
pub const PRPL_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Canonical PRPL author attribution (`std/meta`).
pub const PRPL_AUTHOR: &str = "Radoslav Sandov";
/// Canonical PRPL website URL (`std/meta`).
pub const PRPL_WEBSITE: &str = "https://sndv.xyz";
/// Canonical PRPL about banner (`std/meta`).
pub const PRPL_ABOUT: &str =
    "PRPL by Radoslav Sandov (https://sndv.xyz) — compiled zero-GC systems language";
/// Canonical PRPL SPDX license (`std/meta`).
pub const PRPL_LICENSE: &str = "MIT";
