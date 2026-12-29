//! Part 3B of the pure-MIT ISO C11 runtime: built-ins, Day-1 methods, and CRC32.

/// Core Part 3B prefix before Unicode case tables.
pub const PRPL_VAL_RUNTIME_PART3B_HEAD: &str = concat!(
    include_str!("../../c_src/atomic_file.c"),
    include_str!("../../c_src/rt_builtin_dispatch.c"),
);

/// Optional Unicode case-folding table and helpers (`upper`/`lower`).
pub const PRPL_VAL_RUNTIME_UNICODE_CASE: &str = concat!(
    include_str!("../../c_src/case_entry.h"),
    include_str!(concat!(env!("OUT_DIR"), "/case_table.inc")),
    include_str!("../../c_src/unicode_case.c"),
);

/// External-table declarations and helpers when Unicode case tables live in a cached object.
pub const PRPL_VAL_RUNTIME_UNICODE_CASE_DECL: &str = concat!(
    include_str!("../../c_src/case_entry.h"),
    "extern const prpl_case_range prpl_lower_ranges[];\n",
    "extern const size_t prpl_lower_ranges_len;\n",
    "extern const prpl_case_range prpl_upper_ranges[];\n",
    "extern const size_t prpl_upper_ranges_len;\n",
    "extern const prpl_case_exc prpl_lower_exc[];\n",
    "extern const size_t prpl_lower_exc_len;\n",
    "extern const prpl_case_exc prpl_upper_exc[];\n",
    "extern const size_t prpl_upper_exc_len;\n",
    "extern const prpl_ctx_range prpl_case_ctx[];\n",
    "extern const size_t prpl_case_ctx_len;\n",
    include_str!("../../c_src/unicode_case.c"),
);

/// Standalone translation unit defining the Unicode case tables for cached `.o` linking.
pub const PRPL_VAL_RUNTIME_UNICODE_CASE_UNIT: &str = concat!(
    "#include <stddef.h>\n#include <stdint.h>\n#define PRPL_CASE_STORAGE\n",
    include_str!("../../c_src/case_entry.h"),
    include_str!(concat!(env!("OUT_DIR"), "/case_table.inc")),
);

/// Core Part 3B suffix: format specifiers, Day-1 methods, and CRC32.
pub const PRPL_VAL_RUNTIME_PART3B_TAIL: &str = concat!(
    include_str!("../../c_src/std_format.c"),
    include_str!("../../c_src/rt_builtins.c"),
);

/// Part 3B of the pure-MIT ISO C11 runtime: built-ins, Day-1 methods, and CRC32.
pub const PRPL_VAL_RUNTIME_PART3B: &str = concat!(
    include_str!("../../c_src/atomic_file.c"),
    include_str!("../../c_src/rt_builtin_dispatch.c"),
    include_str!("../../c_src/case_entry.h"),
    include_str!(concat!(env!("OUT_DIR"), "/case_table.inc")),
    include_str!("../../c_src/unicode_case.c"),
    include_str!("../../c_src/std_format.c"),
    include_str!("../../c_src/rt_builtins.c")
);
