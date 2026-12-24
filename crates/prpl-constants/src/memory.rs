//! Memory-budget defaults and binary unit names, shared with the native runtime.

/// Region tree allocator.
pub const TREE: &str = "tree";
/// Rewindable slab allocator.
pub const SLAB: &str = "slab";
/// Both concrete memory backends required by S-TST-3.
pub const TEST_BACKENDS: [&str; 2] = [TREE, SLAB];

/// Maximum active interpreter calls before returning a stack fault.
pub const VM_CALL_LIMIT: usize = if cfg!(target_arch = "wasm32") {
    64
} else {
    512
};
/// Host worker stack reservation. Debug interpreter frames are larger than optimized ones.
pub const VM_STACK_BYTES: usize = if cfg!(debug_assertions) {
    128 << 20
} else {
    32 << 20
};

macro_rules! memory_units {
    ($default:literal, $record_mib:literal; $($unit:literal => $shift:literal),+ $(,)?) => {
        /// Maximum bytes in one `read_chunks` record, including its line terminator.
        pub const MAX_RECORD_BYTES: usize = $record_mib * 1024 * 1024;
        /// Runtime budget when the supplied value cannot be decoded.
        pub const DEFAULT_BUDGET: u64 = $default;
        /// Supported suffixes and their byte multipliers.
        pub const UNITS: &[(&str, u64)] = &[$(($unit, 1_u64 << $shift)),+];
        /// Native definitions generated from the same unit table.
        pub const C_HEADER: &str = concat!(
            "#define PRPL_DEFAULT_BUDGET ", stringify!($default), "\n",
            "#define PRPL_MAX_RECORD_BYTES (", stringify!($record_mib), "u * 1024u * 1024u)\n",
            "#define PRPL_BUDGET_UNITS ", $("{\"", $unit, "\", (UINT64_C(1) << ", stringify!($shift), ")},",)+ "\n",
        );
    };
}

memory_units! {
    65536, 4;
    "B" => 0,
    "KB" => 10, "KiB" => 10,
    "MB" => 20, "MiB" => 20,
    "GB" => 30, "GiB" => 30,
    "TB" => 40, "TiB" => 40,
}

/// Default HTTP request body ceiling, independent of header bytes.
pub const MAX_BODY_BYTES: usize = 1_048_576;
/// Maximum streaming read window.
pub const STREAM_CHUNK_BYTES: usize = 262_144;
/// Maximum request line and headers together.
pub const MAX_HEADER_BYTES: usize = 16_384;

macro_rules! storage_names {
    ($($name:ident => $text:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Board storage policy for ", $text, " values.")]
            pub const $name: &str = $text;
        )+
        /// Shared storage policy spellings for generated C11.
        pub const STORAGE_HEADER: &str = concat!($( "#define PRPL_STORAGE_", stringify!($name), " ", stringify!($text), "\n", )+);
    };
}
storage_names! { FIELD => "storage", EXCLUSIVE => "exclusive", COW => "cow", DEDUP => "dedup" }
