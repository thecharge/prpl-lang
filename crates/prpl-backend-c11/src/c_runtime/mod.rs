//! Pure-MIT ISO C11 runtime for tagged PRPL values, arenas, unwinding,
//! collections, streams, built-ins, and Day-1 methods.

mod builtins;
mod collections;
mod core;
mod ops;

pub use builtins::PRPL_VAL_RUNTIME_PART3B;
pub use collections::PRPL_VAL_RUNTIME_PART2;
pub use core::PRPL_VAL_RUNTIME_PART1;
pub use ops::PRPL_VAL_RUNTIME_PART3A;

/// Append the full core C11 runtime preamble (parts 1 through 3) to `out`.
pub fn push_c_runtime(out: &mut String) {
    out.push_str(PRPL_VAL_RUNTIME_PART1);
    out.push_str(PRPL_VAL_RUNTIME_PART2);
    out.push_str(PRPL_VAL_RUNTIME_PART3A);
    out.push_str(PRPL_VAL_RUNTIME_PART3B);
}
