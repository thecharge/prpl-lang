//! Standard-library and telemetry extensions for the pure-MIT ISO C11 runtime.

mod bpe;
mod data;
mod grep_exec;
mod integrate;
mod plot;
mod regex_fs;
mod registry;
mod system;
mod zones;

pub use data::PRPL_VAL_RUNTIME_PART4A;
pub use grep_exec::PRPL_VAL_RUNTIME_PART4D;
pub use regex_fs::{
    PRPL_VAL_RUNTIME_FILE_DIGEST, PRPL_VAL_RUNTIME_PART4C, PRPL_VAL_RUNTIME_REGEX_FS,
};
pub use system::{
    PRPL_VAL_RUNTIME_DB, PRPL_VAL_RUNTIME_OTEL_TYPES, PRPL_VAL_RUNTIME_PART4B,
    PRPL_VAL_RUNTIME_PART4B_CORE, PRPL_VAL_RUNTIME_PART4B_HTTP, PRPL_VAL_RUNTIME_PATH,
    PRPL_VAL_RUNTIME_REACTOR, PRPL_VAL_RUNTIME_STAGE_RPC,
};

/// Bitmask selecting which optional C11 stdlib runtime sections to emit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StdRuntimeFeatures(u32);

impl StdRuntimeFeatures {
    /// Include `std/json`, `std/data`, `std/csv`, `std/board`, and units/range helpers.
    pub const DATA: u32 = 1 << 0;
    /// Include `std/http`, TLS, epoll, and RESP server helpers.
    pub const HTTP: u32 = 1 << 1;
    /// Include checkpoint, `@stage` RPC, and `std/log` helpers.
    pub const STAGE_RPC: u32 = 1 << 2;
    /// Include `std/fs` and `std/regex` helpers.
    pub const REGEX_FS: u32 = 1 << 3;
    /// Include `std/grep` and `pv_std_regex` dispatch helpers.
    pub const GREP: u32 = 1 << 4;
    /// Include the reviewed country and currency tables.
    pub const REGISTRY: u32 = 1 << 5;
    /// Include pinned zone transitions for local time conversion.
    pub const ZONES: u32 = 1 << 6;
    /// Include the `PostgreSQL` and Redis clients for `std/db`.
    pub const DB: u32 = 1 << 7;

    /// Include byte-level tokenization and Unicode tables.
    pub const BPE: u32 = 1 << 8;

    /// Include the embedded quadrature and RK45 rules.
    pub const INTEGRATE: u32 = 1 << 9;

    /// Include the numerical optimizers.
    pub const OPTIMIZE: u32 = 1 << 10;

    /// Include scene builders, renderers and the HTML viewer.
    pub const PLOT: u32 = 1 << 11;

    /// Include native `std/sort` and `std/search` SIMD/radix/B-tree kernels.
    pub const SORT_SEARCH: u32 = 1 << 12;

    /// Include structural frames, grouping, file formats and frame profiling.
    pub const FRAME: u32 = 1 << 13;

    /// Include `std/graph` hypergraph and dual-orientation CSR runtime.
    pub const GRAPH: u32 = 1 << 14;

    /// Include `std/math`, `std/num`, `std/fft`, `std/linalg`, `std/array`, and scientific modules.
    pub const SCI: u32 = 1 << 15;

    /// Include `std/gpu` CUDA/HIP/Vulkan stage dispatch runtime.
    pub const GPU: u32 = 1 << 16;

    /// Construct a feature mask from raw flags.
    #[must_use]
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    const fn has(self, bit: u32) -> bool {
        (self.0 & bit) != 0
    }
}

/// Append the full standard-library and `OTel` C11 runtime (part 4) to `out`.
pub fn push_c_runtime_std(out: &mut String) {
    out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    registry::emit(out);
    zones::emit(out);
    out.push_str(PRPL_VAL_RUNTIME_PART4A);
    plot::emit(out);
    out.push_str(include_str!("../../c_src/std_optimize.c"));
    out.push_str(include_str!("../../c_src/std_sort.c"));
    out.push_str(include_str!("../../c_src/std_sort_dispatch.c"));
    out.push_str(include_str!("../../c_src/std_search.c"));
    out.push_str(include_str!("../../c_src/std_graph.c"));
    integrate::emit(out);
    bpe::emit(out);
    out.push_str(PRPL_VAL_RUNTIME_PART4B);
    out.push_str(PRPL_VAL_RUNTIME_PART4C);
    out.push_str(PRPL_VAL_RUNTIME_PART4D);
}

/// Append only the standard-library C11 runtime sections required by `features`.
pub fn push_c_runtime_std_for(out: &mut String, features: StdRuntimeFeatures) {
    out.push_str(PRPL_VAL_RUNTIME_OTEL_TYPES);
    if features.has(StdRuntimeFeatures::REGISTRY) {
        registry::emit(out);
    }
    if features.has(StdRuntimeFeatures::ZONES) {
        zones::emit(out);
    }
    data::emit(out, features);
    if features.has(StdRuntimeFeatures::PLOT) {
        plot::emit(out);
    }
    if features.has(StdRuntimeFeatures::OPTIMIZE) {
        out.push_str(include_str!("../../c_src/std_optimize.c"));
    }
    if features.has(StdRuntimeFeatures::SORT_SEARCH) {
        out.push_str(include_str!("../../c_src/std_sort.c"));
        out.push_str(include_str!("../../c_src/std_sort_dispatch.c"));
        out.push_str(include_str!("../../c_src/std_search.c"));
    }
    if features.has(StdRuntimeFeatures::GRAPH) {
        out.push_str(include_str!("../../c_src/std_graph.c"));
    }
    if features.has(StdRuntimeFeatures::INTEGRATE) {
        integrate::emit(out);
    }
    if features.has(StdRuntimeFeatures::BPE) {
        bpe::emit(out);
    }
    out.push_str(PRPL_VAL_RUNTIME_PATH);
    out.push_str(PRPL_VAL_RUNTIME_REACTOR);
    if features.has(StdRuntimeFeatures::HTTP) {
        out.push_str(PRPL_VAL_RUNTIME_PART4B_HTTP);
    }
    if features.has(StdRuntimeFeatures::DB) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_runtime_preserves_dependencies_and_order_for_each_consumer() {
        use StdRuntimeFeatures as Flags;
        let mut empty = String::new();
        push_c_runtime_std_for(&mut empty, Flags::default());
        assert!(!empty.contains("pv_std_bits("));
        assert!(!empty.contains("pv_std_frame("));
        for mask in [
            Flags::FRAME,
            Flags::PLOT,
            Flags::DATA | Flags::FRAME | Flags::PLOT,
        ] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, Flags::from_bits(mask));
            assert_eq!(selected.matches(PRPL_VAL_RUNTIME_PART4A).count(), 1);
            assert_eq!(
                selected.matches("static prpl_val_t pv_std_frame(").count(),
                1
            );
            assert_eq!(
                selected.matches("static double pv_frame_quartile(").count(),
                1
            );
        }
    }

    #[test]
    fn push_c_runtime_std_emits_full_runtime_sections() {
        let mut full = String::new();
        push_c_runtime_std(&mut full);
        assert!(full.contains("prpl_sort_radix"));
        assert_eq!(full.matches(PRPL_VAL_RUNTIME_PART4A).count(), 1);
        let search = "static inline int64_t prpl_usearch_lower_bound_i64(";
        assert_eq!(full.matches(search).count(), 1);
        for (flags, enabled) in [(0, false), (StdRuntimeFeatures::SORT_SEARCH, true)] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, StdRuntimeFeatures::from_bits(flags));
            assert_eq!(selected.contains(search), enabled);
            assert_eq!(selected.contains("prpl_sort_radix"), enabled);
        }
        for (flags, enabled) in [(0, false), (StdRuntimeFeatures::GRAPH, true)] {
            let mut selected = String::new();
            push_c_runtime_std_for(&mut selected, StdRuntimeFeatures::from_bits(flags));
            assert_eq!(selected.contains("pv_std_graph("), enabled);
        }
        assert!(full.contains("prpl_board_"));
    }
}
