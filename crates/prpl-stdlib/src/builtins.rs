//! Core PRPL built-in function catalog (all Appendix A functions + `byte_len`),
//! taint & target availability metadata, and deterministic pure helpers (`S-CON-9`).

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Fixed chunk size for deterministic binary-tree float reductions (`S-CON-9`).
pub const TREE_REDUCE_BLOCK: usize = 4_096;

/// Target profile availability bitmask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSupport {
    /// Available on native OS targets (`x86_64`, `aarch64`, `riscv64`).
    pub native: bool,
    /// Available on WebAssembly (`wasm32-wasip2` / browser).
    pub wasm: bool,
    /// Available on `no_std` embedded profile.
    pub embedded: bool,
}

impl TargetSupport {
    /// Available on all targets (Native, WASM, Embedded).
    pub const ALL: Self = Self {
        native: true,
        wasm: true,
        embedded: true,
    };
    /// Available on Native and WASM, excluded on `no_std` Embedded.
    pub const HOSTED: Self = Self {
        native: true,
        wasm: true,
        embedded: false,
    };
    /// Available only on Native OS targets.
    pub const NATIVE_ONLY: Self = Self {
        native: true,
        wasm: false,
        embedded: false,
    };
}

/// Target profile selector used for static availability checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetProfile {
    /// Native Linux/macOS/Windows binary or Tier-0 VM.
    Native,
    /// WebAssembly target.
    Wasm,
    /// Bare-metal `no_std` embedded profile.
    Embedded,
}

impl TargetSupport {
    /// True if supported on `profile`.
    pub const fn supports(self, profile: TargetProfile) -> bool {
        match profile {
            TargetProfile::Native => self.native,
            TargetProfile::Wasm => self.wasm,
            TargetProfile::Embedded => self.embedded,
        }
    }
}

/// Taint tracking role for a built-in or standard library function (`S-SEC-1..4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaintRole {
    /// Neither introduces, sanitizes, nor sinks taint.
    Neutral,
    /// Returns untrusted tainted data (`read`, `read_line`, `env`, `http.get`).
    Source,
    /// Sensitive sink rejecting tainted arguments (`write`, `db.query`, `os.exec`).
    Sink,
    /// Explicitly clears taint (`db.query_with`, `os.run`, `fs.safe_path`, `html.escape`).
    Sanitizer,
}

/// Parameter categories checked before lowering a builtin call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parameter {
    /// Boolean argument.
    Boolean,
    /// Callback argument.
    Callback,
    /// Convertible argument.
    Convertible,
    /// Handle argument.
    Handle,
    /// A file handle, or standard input when omitted.
    OptionalHandle,
    /// Integer argument.
    Integer,
    /// Optional integer argument.
    OptionalInteger,
    /// An integer list or integer array.
    Integers,
    /// List argument.
    List,
    /// Number argument.
    Number,
    /// Numbers argument.
    Numbers,
    /// Optional text argument.
    OptionalText,
    /// Result argument.
    Result,
    /// Sequence argument.
    Sequence,
    /// Text argument.
    Text,
    /// Type argument.
    Type,
    /// Value argument.
    Value,
    /// Variadic argument.
    Variadic,
}

/// Unified typed signature & metadata for one PRPL built-in function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinSpec {
    /// Canonical function identifier.
    pub name: &'static str,
    /// Ordered argument constraints, including optional and variadic positions.
    pub parameters: &'static [Parameter],
    /// Canonical PRPL signature string.
    pub signature: &'static str,
    /// Taint role (`S-SEC-1..4`).
    pub taint: TaintRole,
    /// Required capability from `pkg.toml` (None if pure).
    pub capability: Option<&'static str>,
    /// Target profile availability.
    pub targets: TargetSupport,
    /// True if function may suspend (`S-EXE-3`).
    pub may_wait: bool,
}

/// Complete catalog of PRPL core built-ins (Appendix A + `byte_len`).
pub const BUILTINS: &[BuiltinSpec] = &[
    BuiltinSpec {
        name: "print",
        parameters: &[Parameter::Variadic],
        signature: "fn(...args: any): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "read",
        parameters: &[Parameter::Text],
        signature: "fn(path: text): Data or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_line",
        parameters: &[Parameter::OptionalHandle],
        signature: "fn(file?: File): text or IoError",
        taint: TaintRole::Source,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_lines",
        parameters: &[
            Parameter::Text,
            Parameter::OptionalInteger,
            Parameter::OptionalInteger,
        ],
        signature: "fn(path: text, shard?: int, total_shards?: int): stream<text> or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_chunks",
        parameters: &[Parameter::Text, Parameter::Integer],
        signature: "fn(path: text, chunk_bytes: int): stream<text> or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write",
        parameters: &[Parameter::Text, Parameter::Text, Parameter::OptionalText],
        signature: "fn(path: text, content: text | text[], mode?: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_csv",
        parameters: &[Parameter::Value, Parameter::Text],
        signature: "fn(rows: T[] | stream<T>, path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_psv",
        parameters: &[Parameter::Value, Parameter::Text],
        signature: "fn(rows: T[] | stream<T>, path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_tsv",
        parameters: &[Parameter::Value, Parameter::Text],
        signature: "fn(rows: T[] | stream<T>, path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_json",
        parameters: &[Parameter::Value, Parameter::Text],
        signature: "fn(value: T | T[] | stream<T>, path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_jsonl",
        parameters: &[Parameter::Value, Parameter::Text],
        signature: "fn(rows: T[] | stream<T>, path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "open",
        parameters: &[Parameter::Text],
        signature: "fn(path: text): File or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "create",
        parameters: &[Parameter::Text],
        signature: "fn(path: text): File or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "close",
        parameters: &[Parameter::Handle],
        signature: "fn(file: File): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "abs",
        parameters: &[Parameter::Number],
        signature: "fn(x: int | float): int | float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "dot_i8",
        parameters: &[Parameter::Integers, Parameter::Integers],
        signature: "fn(a: int[], b: int[]): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "norm2_i8",
        parameters: &[Parameter::Integers],
        signature: "fn(a: int[]): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sqrt",
        parameters: &[Parameter::Number],
        signature: "fn(x: float): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "round",
        parameters: &[Parameter::Number],
        signature: "fn(x: float): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "floor",
        parameters: &[Parameter::Number],
        signature: "fn(x: float): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "min",
        parameters: &[Parameter::List],
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "max",
        parameters: &[Parameter::List],
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "div",
        parameters: &[Parameter::Integer, Parameter::Integer],
        signature: "fn(a: int, b: int): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "decimal",
        parameters: &[Parameter::Convertible],
        signature: "fn(x: int | float | text | decimal): decimal",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "float",
        parameters: &[Parameter::Number],
        signature: "fn(x: int | float): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "int",
        parameters: &[Parameter::Convertible],
        signature: "fn(x: float | text | bool): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "len",
        parameters: &[Parameter::Sequence],
        signature: "fn(x: text | T[]): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "byte_len",
        parameters: &[Parameter::Text],
        signature: "fn(s: text): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sum",
        parameters: &[Parameter::Numbers],
        signature: "fn(xs: int[] | float[]): int | float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "mean",
        parameters: &[Parameter::Numbers],
        signature: "fn(xs: int[] | float[]): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "map",
        parameters: &[Parameter::Sequence, Parameter::Callback],
        signature: "fn(xs: T[], f: fn(T): U): U[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "filter",
        parameters: &[Parameter::Sequence, Parameter::Callback],
        signature: "fn(xs: T[], f: fn(T): bool): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "take",
        parameters: &[Parameter::Sequence, Parameter::Integer],
        signature: "fn(xs: T[], n: int): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "collect",
        parameters: &[Parameter::Sequence],
        signature: "fn(xs: yield T): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "first",
        parameters: &[Parameter::Sequence],
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sort",
        parameters: &[Parameter::List],
        signature: "fn(xs: T[]): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "upper",
        parameters: &[Parameter::Text],
        signature: "fn(s: text): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "lower",
        parameters: &[Parameter::Text],
        signature: "fn(s: text): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "range",
        parameters: &[Parameter::Integer, Parameter::Integer],
        signature: "fn(start: int, end: int): int[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "is_ok",
        parameters: &[Parameter::Result],
        signature: "fn(r: T or E): bool",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "is_err",
        parameters: &[Parameter::Result],
        signature: "fn(r: T or E): bool",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "text",
        parameters: &[Parameter::Value],
        signature: "fn(v: T): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "assert",
        parameters: &[Parameter::Boolean, Parameter::OptionalText],
        signature: "fn(cond: bool, msg?: text): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "any",
        parameters: &[],
        signature: "fn(): T",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "assume",
        parameters: &[Parameter::Boolean],
        signature: "fn(cond: bool): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "env",
        parameters: &[Parameter::Text],
        signature: "fn(key: text): text?",
        taint: TaintRole::Source,
        capability: Some("env"),
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now",
        parameters: &[],
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now_ms",
        parameters: &[],
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now_ns",
        parameters: &[],
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sleep",
        parameters: &[Parameter::Integer],
        signature: "fn(ms: int): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "sizeof",
        parameters: &[Parameter::Type],
        signature: "fn(T): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "offsetof",
        parameters: &[Parameter::Type, Parameter::Text],
        signature: "fn(T, field): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "crc32",
        parameters: &[Parameter::Integer, Parameter::List, Parameter::Integer],
        signature: "fn(seed: int, bytes: int[], size: int): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "fill",
        parameters: &[Parameter::Integer, Parameter::Value],
        signature: "fn(count: int, value: T): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "alloc_bytes",
        parameters: &[],
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "matmul",
        parameters: &[Parameter::List, Parameter::List],
        signature: "fn(a: float[M, K], b: float[K, N]): float[M, N]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
];

/// Look up a built-in specification by name.
pub fn lookup_builtin(name: &str) -> Option<&'static BuiltinSpec> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// Deterministic 4,096-element fixed binary-tree IEEE 754 float sum (`S-CON-9`).
pub fn tree_sum_f64(values: &[f64]) -> f64 {
    tree_sum_indexed(values.len(), |i| values[i])
}

/// Reduce a logical sequence in the same fixed block order without copying it.
pub fn tree_sum_indexed(len: usize, mut value: impl FnMut(usize) -> f64) -> f64 {
    sum_blocks(len.div_ceil(TREE_REDUCE_BLOCK), |block| {
        let start = block * TREE_REDUCE_BLOCK;
        let end = start + (len - start).min(TREE_REDUCE_BLOCK);
        (start..end).fold(0.0, |acc, i| acc + value(i))
    })
}

/// Merge consecutive sums of fixed-size blocks in the original reduction tree.
/// Only the last block may be short. Callers must restore logical block order.
pub fn merge_tree_leaves(leaves: &[f64]) -> f64 {
    sum_blocks(leaves.len(), |index| leaves[index])
}

fn sum_blocks(count: usize, mut leaf: impl FnMut(usize) -> f64) -> f64 {
    fn visit(start: usize, count: usize, leaf: &mut impl FnMut(usize) -> f64) -> f64 {
        if count == 1 {
            return leaf(start);
        }
        let left = 1_usize << (count - 1).ilog2();
        let first = visit(start, left, leaf);
        first + visit(start + left, count - left, leaf)
    }
    if count == 0 {
        0.0
    } else {
        canonicalize_nan(visit(0, count, &mut leaf))
    }
}

/// Canonicalize quiet `NaN` bit patterns for cross-OS determinism (`S-PER-3`).
pub const fn canonicalize_nan(v: f64) -> f64 {
    if v.is_nan() {
        f64::from_bits(0x7ff8_0000_0000_0000)
    } else {
        v
    }
}

/// Total-order float comparison (`-0.0 < +0.0`, canonical `NaN` last).
pub fn total_cmp_f64(a: f64, b: f64) -> Ordering {
    canonicalize_nan(a).total_cmp(&canonicalize_nan(b))
}

/// Sort floats deterministically using IEEE 754 total ordering.
pub fn sort_f64(values: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = values.iter().copied().map(canonicalize_nan).collect();
    out.sort_by(|&a, &b| total_cmp_f64(a, b));
    out
}

/// PRPL truncated whole-number division (`div(a, b)`), returning fault code `"F004"` or `"F002"`.
pub fn checked_div_i64(a: i64, b: i64) -> Result<i64, &'static str> {
    if b == 0 {
        return Err(prpl_diag::code::F004);
    }
    a.checked_div(b).ok_or(prpl_diag::code::F002)
}

/// Raise a signed integer to a nonnegative exponent, checking every product.
pub fn checked_pow_i64(base: i64, exponent: u64) -> Option<i64> {
    if let Ok(exp) = u32::try_from(exponent) {
        return base.checked_pow(exp);
    }
    match base {
        -1 => Some(if exponent.is_multiple_of(2) { 1 } else { -1 }),
        0 | 1 => Some(base),
        _ => None,
    }
}

/// Checked `float -> int` conversion returning `"F005"` on `NaN`, `Inf`, or out-of-range.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn checked_float_to_i64(v: f64) -> Result<i64, &'static str> {
    if !v.is_finite() {
        return Err(prpl_diag::code::F005);
    }
    let trunc = v.trunc();
    if trunc < (i64::MIN as f64) || trunc >= (i64::MAX as f64) {
        return Err(prpl_diag::code::F005);
    }
    Ok(trunc as i64)
}

/// PRPL `round(x)` matching Python oracle (`floor(x + 0.5)`).
pub fn round_f64(v: f64) -> Result<i64, &'static str> {
    checked_float_to_i64((v + 0.5).floor())
}

/// PRPL `floor(x)`.
pub fn floor_f64(v: f64) -> Result<i64, &'static str> {
    checked_float_to_i64(v.floor())
}

/// Unicode scalar count matching `len(text)` (`S-TYP-24`).
pub fn unicode_scalar_len(s: &str) -> usize {
    s.chars().count()
}

/// UTF-8 byte count matching `byte_len(text)`.
pub const fn utf8_byte_len(s: &str) -> usize {
    s.len()
}

/// Deterministic 2D matrix multiplication (`matmul`).
pub fn matmul_f64(lhs: &[Vec<f64>], rhs: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, &'static str> {
    if lhs.is_empty()
        || rhs.is_empty()
        || lhs.iter().any(|row| row.len() != rhs.len())
        || rhs.iter().any(|row| row.len() != rhs[0].len())
    {
        return Err(prpl_diag::code::E005);
    }
    let rows = lhs.len();
    let inner = rhs.len();
    let cols = rhs[0].len();
    let mut out = vec![vec![0.0_f64; cols]; rows];
    for row in 0..rows {
        for col in 0..cols {
            let terms: Vec<f64> = (0..inner)
                .map(|idx| lhs[row][idx] * rhs[idx][col])
                .collect();
            out[row][col] = tree_sum_f64(&terms);
        }
    }
    Ok(out)
}
