//! Standard-library and telemetry extensions for the pure-MIT ISO C11 runtime.

mod data;
mod grep_exec;
mod regex_fs;
mod system;

pub use data::PRPL_VAL_RUNTIME_PART4A;
pub use grep_exec::PRPL_VAL_RUNTIME_PART4D;
pub use regex_fs::{
    PRPL_VAL_RUNTIME_FILE_DIGEST, PRPL_VAL_RUNTIME_PART4C, PRPL_VAL_RUNTIME_REGEX_FS,
};
pub use system::{
    PRPL_VAL_RUNTIME_DB, PRPL_VAL_RUNTIME_OTEL_TYPES, PRPL_VAL_RUNTIME_PART4B,
    PRPL_VAL_RUNTIME_PART4B_CORE, PRPL_VAL_RUNTIME_PART4B_HTTP, PRPL_VAL_RUNTIME_STAGE_RPC,
};

/// Bitmask selecting which optional C11 stdlib runtime sections to emit.
#[derive(Clone, Copy, Default)]
pub struct StdRuntimeFeatures(u8);

impl StdRuntimeFeatures {
    /// Include `std/json`, `std/data`, `std/csv`, `std/board`, and units/range helpers.
    pub const DATA: u8 = 1 << 0;
    /// Include `std/http`, TLS, epoll, and RESP server helpers.
    pub const HTTP: u8 = 1 << 1;
    /// Include checkpoint, `@stage` RPC, and `std/log` helpers.
    pub const STAGE_RPC: u8 = 1 << 2;
    /// Include `std/fs` and `std/regex` helpers.
    pub const REGEX_FS: u8 = 1 << 3;
    /// Include `std/grep` and `pv_std_regex` dispatch helpers.
    pub const GREP: u8 = 1 << 4;

    /// Construct a feature mask from raw flags.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    const fn has(self, bit: u8) -> bool {
        (self.0 & bit) != 0
    }
}

/// Append the full standard-library and `OTel` C11 runtime (part 4) to `out`.
pub fn push_c_runtime_std(out: &mut String) {
    out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    out.push_str(PRPL_VAL_RUNTIME_PART4A);
    out.push_str(PRPL_VAL_RUNTIME_PART4B);
    out.push_str(PRPL_VAL_RUNTIME_PART4C);
    out.push_str(PRPL_VAL_RUNTIME_PART4D);
}

/// Append only the standard-library C11 runtime sections required by `features`.
pub fn push_c_runtime_std_for(out: &mut String, features: StdRuntimeFeatures) {
    out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    if features.has(StdRuntimeFeatures::DATA) {
        out.push_str(PRPL_VAL_RUNTIME_PART4A);
    }
    if features.has(StdRuntimeFeatures::HTTP) {
        out.push_str(PRPL_VAL_RUNTIME_PART4B_HTTP);
    }
    if features.has(StdRuntimeFeatures::DATA) {
        out.push_str(PRPL_VAL_RUNTIME_DB);
    }
    out.push_str(PRPL_VAL_RUNTIME_PART4B_CORE);
    if features.has(StdRuntimeFeatures::STAGE_RPC) {
        out.push_str(PRPL_VAL_RUNTIME_STAGE_RPC);
    }
    out.push_str(PRPL_VAL_RUNTIME_FILE_DIGEST);
    if features.has(StdRuntimeFeatures::REGEX_FS) {
        out.push_str(PRPL_VAL_RUNTIME_REGEX_FS);
    }
    if features.has(StdRuntimeFeatures::GREP) {
        out.push_str(PRPL_VAL_RUNTIME_PART4D);
    }
}
