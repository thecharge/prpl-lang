//! Standard-library and telemetry extensions for the pure-MIT ISO C11 runtime.

mod data;
mod system;

pub use data::PRPL_VAL_RUNTIME_PART4A;
pub use system::PRPL_VAL_RUNTIME_PART4B;

/// Append the full standard-library and `OTel` C11 runtime (part 4) to `out`.
pub fn push_c_runtime_std(out: &mut String) {
    out.push_str(PRPL_VAL_RUNTIME_PART4A);
    out.push_str(PRPL_VAL_RUNTIME_PART4B);
}
