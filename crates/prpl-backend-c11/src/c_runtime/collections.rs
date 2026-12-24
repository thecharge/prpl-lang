//! Part 2 of the pure-MIT ISO C11 runtime: string builder, arithmetic, comparisons, and formatting.

/// Part 2 of the pure-MIT ISO C11 runtime: arithmetic, comparisons, formatting, indexing, slicing, built-ins, and methods.
pub const PRPL_VAL_RUNTIME_PART2: &str = concat!(
    include_str!("../../c_src/rt_utf8.c"),
    include_str!("../../c_src/wasm_digits.c"),
    include_str!("../../c_src/rt_collections.c"),
    "\n",
    include_str!("../../c_src/std_decimal.c"),
);
