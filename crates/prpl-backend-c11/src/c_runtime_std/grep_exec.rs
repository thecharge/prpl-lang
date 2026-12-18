//! Full `ripgrep`-compatible streaming C11 search executor (`Part 4D`):
//! - Fast SIMD bulk path (preserving >5 GB/s literal & case-folded throughput at 0.5 MB RSS)
//! - Stdin streaming (`path == "-"`)
//! - Context ring buffer (`-A`, `-B`, `-C`) with `--` hunk separators
//! - `-o` only-matching, `-r` replace (`$0`/`$&`), `-w` word, `-x` line, `-U` multiline
//! - `--column`, `-b` byte-offset, `--vimgrep`, `--color`, `--json`, `--count-matches`, `-q` quiet
//! - Multi-pattern (`-e`/`-f`) disjunction set
//! - Real bounded POSIX `pthread` worker pool (`-j N`) with deterministic ordered output flush.

/// C11 runtime implementation for streaming grep execution and parallel file search (part 4D).
pub const PRPL_VAL_RUNTIME_PART4D: &str = concat!(
    include_str!("../../c_src/std_grep_output.c"),
    include_str!("../../c_src/std_grep_scan.c"),
    include_str!("../../c_src/std_grep_exec.c"),
);
