//! Pure-MIT ISO C11 standard-module runtime (`Task 6.9`):
//! JSON parser, validation limits, physical unit parser, `std/bits`, `std/board`,
//! `std/queue` (`Ring<T>`), `std/http`, `std/db`, and `std/testing` (`-Wall -Wextra -Werror`,
//! ASan/LSan/UBSan/TSan clean).

/// Part 4 of the pure-MIT ISO C11 runtime: units, JSON/limits validation, and `std/*` modules.
pub const PRPL_VAL_RUNTIME_PART4A: &str = concat!(
    include_str!("../../c_src/range_i64.c"),
    "\n",
    include_str!("../../../../runtime/c11/prpl_board_core.h"),
    include_str!("../../c_src/board_values.c"),
    include_str!("../../c_src/board_storage.c"),
    include_str!("../../c_src/board_map.c"),
    include_str!("../../c_src/arena_scope.c"),
    include_str!("../../c_src/promote.c"),
    include_str!("../../c_src/json_decimal.c"),
    "\n",
    include_str!("../../c_src/std_data.c"),
    include_str!("../../c_src/std_time.c"),
    include_str!("../../c_src/std_decimal.c"),
    include_str!("../../c_src/std_iso.c"),
    include_str!("../../c_src/std_collections.c"),
    include_str!("../../c_src/std_bytes_buf.c"),
    include_str!("../../c_src/std_crypto.c"),
    include_str!("../../c_src/std_encoding.c"),
    include_str!("../../c_src/std_bpe.c"),
    include_str!("../../c_src/board_dispatch.c"),
    "\n",
    include_str!("../../c_src/table_encode.c"),
    include_str!("../../c_src/table_decode.c"),
    include_str!("../../c_src/host_files.c"),
    include_str!("../../c_src/record_ranges.c")
);
