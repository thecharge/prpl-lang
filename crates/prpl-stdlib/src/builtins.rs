//! Runtime numeric helpers for PRPL built-ins; catalog metadata lives in `prpl-stdlib-meta`.

pub use prpl_stdlib_meta::builtins::*;
use std::cmp::Ordering;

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
