//! Pure-MIT strict ISO C11 value runtime (`Task 6.6`):
//! arena-tracked `prpl_val_t`, checked `F001`–`F008` faults, value-copy lists/records,
//! byte-for-byte `prpl-vm` formatting, closures, destructuring, spread, negative indexing,
//! slicing, built-ins, and Day-1 type methods — `-Wall -Wextra -Werror` and ASan/LSan/UBSan clean.

/// Self-contained strict ISO C11 runtime header for full PRPL values and built-ins.
pub const PRPL_VAL_RUNTIME_PART1: &str = concat!(
    include_str!("../../c_src/unboxed_views.h"),
    include_str!("../../c_src/file_registry.c"),
    include_str!("../../c_src/arena_prelude.c"),
    include_str!("../../c_src/owned.c"),
    include_str!("../../c_src/shared_budget.c"),
    include_str!("../../c_src/rt_core.c"),
    "\n",
    include_str!("../../c_src/packed_product.c"),
    include_str!("../../c_src/rt_values.c"),
);
