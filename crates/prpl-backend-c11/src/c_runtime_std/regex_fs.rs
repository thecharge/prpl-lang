//! Pure-MIT ISO C11 `std/fs` (nested `.gitignore`/`.ignore`/`.rgignore` with `!` negation,
//! multi-glob, file-type filters, cycle-safe `-L` symlinks, `--max-depth`, binary skip, TTY/pipe)
//! and `std/regex` (SIMD literal/case-fold prefilter + linear-time Thompson NFA with `{m,n}`,
//! `\b`/`\B`, word/line modes, and exact leftmost-longest span extraction).

/// C11 runtime implementation for `std/fs` and `std/regex` compiler/matcher (part 4C).
pub const PRPL_VAL_RUNTIME_PART4C: &str = include_str!("../../c_src/std_regex_fs.c");
