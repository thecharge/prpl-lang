//! Pure-MIT ISO C11 standard-module runtime (`Task 6.9`):
//! JSON parser, validation limits, physical unit parser, `std/bits`, `std/board`,
//! `std/queue` (`Ring<T>`), `std/http`, `std/db`, and `std/testing` (`-Wall -Wextra -Werror`,
//! ASan/LSan/UBSan/TSan clean).

/// Part 4 of the pure-MIT ISO C11 runtime: units, JSON/limits validation, and `std/*` modules.
pub const PRPL_VAL_RUNTIME_PART4A: &str = include_str!("../../c_src/std_data.c");
