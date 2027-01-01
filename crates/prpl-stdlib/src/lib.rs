//! PRPL Standard Library (`crates/prpl-stdlib`):
//! all Appendix A built-ins + `byte_len`, the registered `std/*` modules,
//! target profile availability gating, taint annotations, and deterministic primitives.

pub mod array;
pub mod bpe;
pub mod builtins;
pub use prpl_stdlib_meta::{catalog, catalog_sys, catalog_wave_b2, catalog_wave_c3};
pub mod crypto;
pub mod data;
pub mod decimal;
pub mod effect_modules;
pub mod encoding;
pub mod fft;
pub mod fixed;
pub mod frame;
pub mod grid;
pub mod http_utils;
#[cfg(test)]
mod http_utils_tests;
pub mod inference;
pub mod integrate;
pub mod interpolate;
pub mod iso;
pub mod linalg;
pub mod math;
pub mod ndimage;
pub mod optimize;
pub mod path;
#[cfg(test)]
mod path_tests;
pub mod plot;
pub mod pure_modules;
pub mod regex_engine;
pub mod router;
pub mod search;
pub mod signal;
pub mod sort;
pub mod sparse;
pub mod spatial;
pub mod text_fmt;
pub mod time;

pub use builtins::{
    BUILTINS, BuiltinSpec, TREE_REDUCE_BLOCK, TaintRole, TargetProfile, TargetSupport,
    canonicalize_nan, checked_div_i64, checked_float_to_i64, floor_f64, lookup_builtin, matmul_f64,
    round_f64, sort_f64, total_cmp_f64, tree_sum_f64, unicode_scalar_len, utf8_byte_len,
};
pub use effect_modules::{MemBoundary, MvccBoard, ProbeCounter, safe_path};
pub use prpl_stdlib_meta::{
    CANONICAL_DECORATORS, DecoratorSpec, GRAPH_NAMES, PRPL_ABOUT, PRPL_AUTHOR, PRPL_LICENSE,
    PRPL_VERSION, PRPL_WEBSITE, STD_MODULES, StdMemberSpec, StdModuleSpec, TypeMemberSpec,
    check_module_target_support, core_type_members, lookup_std_module, parse_mem_size_str,
    parse_mem_unit_multiplier, std_module_has_member, std_module_members,
};
pub use pure_modules::{
    Buf, BuildMeta, ByteBuf, OnceCell, OrderedMap, OrderedSet, RingBuf, bits, csv, html, json,
    kv_row, stats, text,
};
pub use regex_engine::{Regex, contains_bytes};
