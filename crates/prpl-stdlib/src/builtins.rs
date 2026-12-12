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

/// Unified typed signature & metadata for one PRPL built-in function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinSpec {
    /// Canonical function identifier.
    pub name: &'static str,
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
        signature: "fn(...args: any): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "read",
        signature: "fn(path: text): Data or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_line",
        signature: "fn(): text or IoError",
        taint: TaintRole::Source,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_lines",
        signature: "fn(path: text): stream<text> or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "read_chunks",
        signature: "fn(path: text, chunk_bytes: int): stream<text> or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write",
        signature: "fn(path: text, content: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "write_csv",
        signature: "fn(rows: T[], path: text): void or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "open",
        signature: "fn(path: text): File or IoError",
        taint: TaintRole::Source,
        capability: Some("fs:read"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "create",
        signature: "fn(path: text): File or IoError",
        taint: TaintRole::Sink,
        capability: Some("fs:write"),
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "close",
        signature: "fn(file: File): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "abs",
        signature: "fn(x: int | float): int | float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sqrt",
        signature: "fn(x: float): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "round",
        signature: "fn(x: float): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "floor",
        signature: "fn(x: float): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "min",
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "max",
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "div",
        signature: "fn(a: int, b: int): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "float",
        signature: "fn(x: int | float): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "int",
        signature: "fn(x: float | text | bool): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "len",
        signature: "fn(x: text | T[]): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "byte_len",
        signature: "fn(s: text): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sum",
        signature: "fn(xs: int[] | float[]): int | float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "mean",
        signature: "fn(xs: float[]): float",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "map",
        signature: "fn(xs: T[], f: fn(T): U): U[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "filter",
        signature: "fn(xs: T[], f: fn(T): bool): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "take",
        signature: "fn(xs: T[], n: int): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "collect",
        signature: "fn(xs: yield T): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "first",
        signature: "fn(xs: T[]): T?",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sort",
        signature: "fn(xs: T[]): T[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "upper",
        signature: "fn(s: text): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "lower",
        signature: "fn(s: text): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "range",
        signature: "fn(start: int, end: int): int[]",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "is_ok",
        signature: "fn(r: T or E): bool",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "is_err",
        signature: "fn(r: T or E): bool",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "text",
        signature: "fn(v: T): text",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "assert",
        signature: "fn(cond: bool, msg?: text): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "any",
        signature: "fn(): T",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "assume",
        signature: "fn(cond: bool): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "env",
        signature: "fn(key: text): text?",
        taint: TaintRole::Source,
        capability: Some("env"),
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now",
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now_ms",
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "now_ns",
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: false,
    },
    BuiltinSpec {
        name: "sleep",
        signature: "fn(ms: int): void",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::HOSTED,
        may_wait: true,
    },
    BuiltinSpec {
        name: "sizeof",
        signature: "fn(T): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "offsetof",
        signature: "fn(T, field): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "alloc_bytes",
        signature: "fn(): int",
        taint: TaintRole::Neutral,
        capability: None,
        targets: TargetSupport::ALL,
        may_wait: false,
    },
    BuiltinSpec {
        name: "matmul",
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
    if values.is_empty() {
        return 0.0;
    }
    let mut blocks: Vec<f64> = values
        .chunks(TREE_REDUCE_BLOCK)
        .map(|chunk| chunk.iter().copied().fold(0.0_f64, |acc, x| acc + x))
        .collect();
    while blocks.len() > 1 {
        let mut next = Vec::with_capacity(blocks.len().div_ceil(2));
        let mut i = 0;
        while i + 1 < blocks.len() {
            next.push(blocks[i] + blocks[i + 1]);
            i += 2;
        }
        if i < blocks.len() {
            next.push(blocks[i]);
        }
        blocks = next;
    }
    canonicalize_nan(blocks[0])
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
        return Err("F004");
    }
    a.checked_div(b).ok_or("F002")
}

/// Checked `float -> int` conversion returning `"F005"` on `NaN`, `Inf`, or out-of-range.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn checked_float_to_i64(v: f64) -> Result<i64, &'static str> {
    if !v.is_finite() {
        return Err("F005");
    }
    let trunc = v.trunc();
    if trunc < (i64::MIN as f64) || trunc >= (i64::MAX as f64) {
        return Err("F005");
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
    if lhs.is_empty() || rhs.is_empty() || lhs[0].len() != rhs.len() {
        return Err("E005");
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
