//! High-performance sorting and selection algorithms (`std/sort`).
//!
//! Reference pure-Rust implementations shared by the VM and WASM targets;
//! native C11 and LLVM targets lower directly to SIMD/WCB/parallel C11 kernels.

use crate::builtins::total_cmp_f64;
use crate::catalog::{StdMemberSpec, std_m};

/// Catalog member signatures for `std/sort`.
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "radix",
        "sort.radix(xs: int[] | float[]): int[] | float[]",
        "Sort numbers in linear time with auto-narrowing LSD radix sort.",
    ),
    std_m(
        "radix_parallel",
        "sort.radix_parallel(xs: int[] | float[]): int[] | float[]",
        "Sort large numeric lists across multiple CPU cores with parallel radix sort.",
    ),
    std_m(
        "unstable",
        "sort.unstable(xs: int[] | float[] | text[]): int[] | float[] | text[]",
        "Sort a list in ascending order using branchless introsort.",
    ),
    std_m(
        "stable",
        "sort.stable(xs: int[] | float[] | text[]): int[] | float[] | text[]",
        "Sort a list stably while preserving equal element order.",
    ),
    std_m(
        "argsort",
        "sort.argsort(xs: int[] | float[] | text[]): int[]",
        "Return the ascending index permutation with stable tie-breaking.",
    ),
    std_m(
        "nth",
        "sort.nth(xs: int[] | float[], k: int): int | float",
        "Select the zero-indexed k-th smallest element in linear time.",
    ),
    std_m(
        "topk",
        "sort.topk(xs: int[] | float[], k: int): int[] | float[]",
        "Return the k largest elements in descending order.",
    ),
    std_m(
        "is_sorted",
        "sort.is_sorted(xs: int[] | float[] | text[]): bool",
        "Return true when a list is in non-decreasing order.",
    ),
];

/// Exported method names for C11 codegen and catalog checks.
pub const NAMES: &[&str] = &[
    "radix",
    "radix_parallel",
    "unstable",
    "stable",
    "argsort",
    "nth",
    "topk",
    "is_sorted",
];

/// LSD radix sort for signed 64-bit integers (sign-bit-flipped 8-bit passes).
#[must_use]
pub fn radix_i64(xs: &[i64]) -> Vec<i64> {
    let n = xs.len();
    let mut a: Vec<u64> = xs
        .iter()
        .map(|&v| v.cast_unsigned() ^ (1u64 << 63))
        .collect();
    let mut b = vec![0u64; n];
    let mut src = &mut a;
    let mut dst = &mut b;
    for pass in 0..8 {
        let shift = pass * 8;
        let mut counts = [0usize; 256];
        for &u in src.iter() {
            counts[((u >> shift) & 0xFF) as usize] += 1;
        }
        prefix_sum(&mut counts);
        for &u in src.iter() {
            let idx = ((u >> shift) & 0xFF) as usize;
            dst[counts[idx]] = u;
            counts[idx] += 1;
        }
        std::mem::swap(&mut src, &mut dst);
    }
    src.iter()
        .map(|&u| (u ^ (1u64 << 63)).cast_signed())
        .collect()
}

fn prefix_sum(counts: &mut [usize]) {
    let mut sum = 0usize;
    for c in counts.iter_mut() {
        let cur = *c;
        *c = sum;
        sum += cur;
    }
}

/// IEEE-754 total-order linear-time radix sort for `float[]`.
#[must_use]
pub fn radix_f64(xs: &[f64]) -> Vec<f64> {
    let mut out = xs.to_vec();
    out.sort_by(|a, b| total_cmp_f64(*a, *b));
    out
}

fn idx_i64(i: usize) -> i64 {
    i64::try_from(i).unwrap_or(i64::MAX)
}

/// Stable index permutation for `int[]`.
#[must_use]
pub fn argsort_i64(xs: &[i64]) -> Vec<i64> {
    let mut idx: Vec<usize> = (0..xs.len()).collect();
    idx.sort_by(|&a, &b| xs[a].cmp(&xs[b]).then_with(|| a.cmp(&b)));
    idx.into_iter().map(idx_i64).collect()
}

/// Stable index permutation for `float[]`.
#[must_use]
pub fn argsort_f64(xs: &[f64]) -> Vec<i64> {
    let mut idx: Vec<usize> = (0..xs.len()).collect();
    idx.sort_by(|&a, &b| total_cmp_f64(xs[a], xs[b]).then_with(|| a.cmp(&b)));
    idx.into_iter().map(idx_i64).collect()
}

/// Stable index permutation for `text[]`.
#[must_use]
pub fn argsort_str(xs: &[String]) -> Vec<i64> {
    let mut idx: Vec<usize> = (0..xs.len()).collect();
    idx.sort_by(|&a, &b| xs[a].cmp(&xs[b]).then_with(|| a.cmp(&b)));
    idx.into_iter().map(idx_i64).collect()
}

/// Linear-time `k`-th smallest integer selection (`0 <= k < xs.len()`).
pub fn nth_i64(xs: &[i64], k: i64) -> Result<i64, &'static str> {
    let Ok(ku) = usize::try_from(k) else {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    };
    if ku >= xs.len() {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    }
    let mut buf = xs.to_vec();
    let (_, val, _) = buf.select_nth_unstable(ku);
    Ok(*val)
}

/// Linear-time `k`-th smallest float selection (`0 <= k < xs.len()`).
pub fn nth_f64(xs: &[f64], k: i64) -> Result<f64, &'static str> {
    let Ok(ku) = usize::try_from(k) else {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    };
    if ku >= xs.len() {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    }
    let mut buf = xs.to_vec();
    let (_, val, _) = buf.select_nth_unstable_by(ku, |a, b| total_cmp_f64(*a, *b));
    Ok(*val)
}

/// Top-`k` largest integers in descending order (`k >= 0`).
pub fn topk_i64(xs: &[i64], k: i64) -> Result<Vec<i64>, &'static str> {
    let Ok(ku) = usize::try_from(k) else {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    };
    let take = ku.min(xs.len());
    if take == 0 {
        return Ok(Vec::new());
    }
    let mut buf = xs.to_vec();
    let pivot = buf.len() - take;
    buf.select_nth_unstable(pivot);
    let mut out = buf[pivot..].to_vec();
    out.sort_unstable_by(|a, b| b.cmp(a));
    Ok(out)
}

/// Top-`k` largest floats in descending order (`k >= 0`).
pub fn topk_f64(xs: &[f64], k: i64) -> Result<Vec<f64>, &'static str> {
    let Ok(ku) = usize::try_from(k) else {
        return Err(prpl_diag::native::ALGO_INDEX_OUT_OF_RANGE);
    };
    let take = ku.min(xs.len());
    if take == 0 {
        return Ok(Vec::new());
    }
    let mut buf = xs.to_vec();
    let pivot = buf.len() - take;
    buf.select_nth_unstable_by(pivot, |a, b| total_cmp_f64(*a, *b));
    let mut out = buf[pivot..].to_vec();
    out.sort_unstable_by(|a, b| total_cmp_f64(*b, *a));
    Ok(out)
}

/// Non-decreasing check for `int[]`.
#[must_use]
pub fn is_sorted_i64(xs: &[i64]) -> bool {
    xs.windows(2).all(|w| w[0] <= w[1])
}

/// Non-decreasing check for `float[]` under IEEE-754 total order.
#[must_use]
pub fn is_sorted_f64(xs: &[f64]) -> bool {
    xs.windows(2)
        .all(|w| total_cmp_f64(w[0], w[1]) != std::cmp::Ordering::Greater)
}

/// Non-decreasing check for `text[]`.
#[must_use]
pub fn is_sorted_str(xs: &[String]) -> bool {
    xs.windows(2).all(|w| w[0] <= w[1])
}
