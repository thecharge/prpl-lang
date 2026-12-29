//! Pure-MIT ISO C11 `std/fs` (nested `.gitignore`/`.ignore`/`.rgignore` with `!` negation,
//! multi-glob, file-type filters, cycle-safe `-L` symlinks, `--max-depth`, binary skip, TTY/pipe)
//! and `std/regex` (SIMD literal/case-fold prefilter + linear-time Thompson NFA with `{m,n}`,
//! `\b`/`\B`, word/line modes, and exact leftmost-longest span extraction).

/// Core file/text SHA-256 digest helpers (always included).
pub const PRPL_VAL_RUNTIME_FILE_DIGEST: &str = include_str!("../../c_src/file_digest.c");

/// Optional `std/fs` and `std/regex` C11 runtime (emitted when fs/regex/grep/http is imported).
pub const PRPL_VAL_RUNTIME_REGEX_FS: &str = concat!(
    include_str!("../../c_src/std_fs_entries.c"),
    "\n",
    include_str!("../../c_src/std_fs_ops.c"),
    "\n",
    include_str!("../../c_src/std_regex_fs.c"),
    "\n",
    include_str!(concat!(env!("OUT_DIR"), "/regex_alphabet.inc")),
    include_str!("../../c_src/std_regex_engine.c"),
    include_str!("../../c_src/regex_match.c")
);

/// C11 runtime implementation for `std/fs` and `std/regex` compiler/matcher (part 4C).
pub const PRPL_VAL_RUNTIME_PART4C: &str = concat!(
    include_str!("../../c_src/file_digest.c"),
    include_str!("../../c_src/std_fs_entries.c"),
    "\n",
    include_str!("../../c_src/std_fs_ops.c"),
    "\n",
    include_str!("../../c_src/std_regex_fs.c"),
    "\n",
    include_str!(concat!(env!("OUT_DIR"), "/regex_alphabet.inc")),
    include_str!("../../c_src/std_regex_engine.c"),
    include_str!("../../c_src/regex_match.c")
);
