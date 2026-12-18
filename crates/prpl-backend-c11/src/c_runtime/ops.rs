//! Part 3A of the pure-MIT ISO C11 runtime: indexing, slicing, attributes, streams, and file I/O.

/// Part 3 of the pure-MIT ISO C11 runtime: indexing, slicing, destructuring, built-ins, Day-1 methods, and CRC32.
pub const PRPL_VAL_RUNTIME_PART3A: &str = concat!(
    include_str!("../../c_src/rt_ops.c"),
    include_str!("../../c_src/file_window.c"),
    include_str!("../../c_src/stream_ops.c"),
    include_str!("../../c_src/generator_cursor.c"),
    include_str!("../../c_src/compare_fields.c")
);
