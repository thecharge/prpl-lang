//! Part 3B of the pure-MIT ISO C11 runtime: built-ins, Day-1 methods, and CRC32.

/// Core Part 3B prefix before Unicode case tables.
pub const PRPL_VAL_RUNTIME_PART3B_HEAD: &str = concat!(
    include_str!("../../c_src/atomic_file.c"),
    include_str!("../../c_src/rt_builtin_dispatch.c"),
);

/// Optional Unicode case-folding table and helpers (`upper`/`lower`).
pub const PRPL_VAL_RUNTIME_UNICODE_CASE: &str = concat!(
    include_str!("../../c_src/case_entry.h"),
    "static const prpl_case_entry prpl_case_table[] = {\n",
    include_str!(concat!(env!("OUT_DIR"), "/case_table.inc")),
    "};\n",
    include_str!("../../c_src/unicode_case.c"),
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
    "static const prpl_case_entry prpl_case_table[] = {\n",
    include_str!(concat!(env!("OUT_DIR"), "/case_table.inc")),
    "};\n",
    include_str!("../../c_src/unicode_case.c"),
    include_str!("../../c_src/std_format.c"),
    include_str!("../../c_src/rt_builtins.c")
);
