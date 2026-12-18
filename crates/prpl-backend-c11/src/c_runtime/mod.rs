//! Pure-MIT ISO C11 runtime for tagged PRPL values, arenas, unwinding,
//! collections, streams, built-ins, and Day-1 methods.

mod builtins;
mod collections;
mod core;
mod ops;

pub use builtins::{
    PRPL_VAL_RUNTIME_PART3B, PRPL_VAL_RUNTIME_PART3B_HEAD, PRPL_VAL_RUNTIME_PART3B_TAIL,
    PRPL_VAL_RUNTIME_UNICODE_CASE,
};
pub use collections::PRPL_VAL_RUNTIME_PART2;
pub use core::PRPL_VAL_RUNTIME_PART1;
pub use ops::PRPL_VAL_RUNTIME_PART3A;

/// Append the full core C11 runtime preamble (parts 1 through 3) to `out`.
pub fn push_c_runtime(out: &mut String) {
    push_c_runtime_for(out, true);
}

/// Append the core C11 runtime preamble, optionally omitting the 162 KiB Unicode case table.
pub fn push_c_runtime_for(out: &mut String, unicode_case: bool) {
    out.push_str(PRPL_VAL_RUNTIME_PART1);
    out.push_str(PRPL_VAL_RUNTIME_PART2);
    out.push_str(PRPL_VAL_RUNTIME_PART3A);
    out.push_str(PRPL_VAL_RUNTIME_PART3B_HEAD);
    if unicode_case {
        out.push_str(PRPL_VAL_RUNTIME_UNICODE_CASE);
    } else {
        out.push_str(
            "static prpl_val_t pv_change_case(const char *t, bool u) { (void)u; return pv_text(t); }\n",
        );
    }
    out.push_str(PRPL_VAL_RUNTIME_PART3B_TAIL);
}
