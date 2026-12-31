//! Cache-optimal, branchless, and SIMD-accelerated search algorithms (`std/search`).
//!
//! Implements Khuong & Morin (`arXiv:1509.05053`) Eytzinger BFS layout,
//! 64-byte cache-line 8-way static B-trees (S-Trees), guarded interpolation search,
//! and branchless binary / `lower_bound` / `upper_bound` search.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use crate::builtins::total_cmp_f64;
use crate::catalog::{StdMemberSpec, std_m};
use std::cmp::Ordering;

/// Keys per cache-line node in the static 8-way B-tree (`8 * 8 = 64` bytes).
pub const BTREE_FANOUT: usize = 8;

/// Catalog member signatures for `std/search`.
pub(crate) const MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "binary",
        "search.binary(xs: int[] | float[] | text[], target: int | float | text): int",
        "Run branchless binary search on a sorted list and return index or -1.",
    ),
    std_m(
        "lower_bound",
        "search.lower_bound(xs: int[] | float[] | text[], target: int | float | text): int",
        "Return the first index where an element is at least target.",
    ),
    std_m(
        "upper_bound",
        "search.upper_bound(xs: int[] | float[] | text[], target: int | float | text): int",
        "Return the first index where an element is greater than target.",
    ),
    std_m(
        "interp",
        "search.interp(xs: int[] | float[], target: int | float): int",
        "Run guarded interpolation search with binary fallback and return index or -1.",
    ),
    std_m(
        "eytzinger_build",
        "search.eytzinger_build(xs: int[]): int[]",
        "Rearrange a sorted int list into a prefetched Eytzinger BFS search tree.",
    ),
    std_m(
        "eytzinger",
        "search.eytzinger(tree: int[], target: int): int",
        "Search an Eytzinger tree with software prefetching and return slot index or -1.",
    ),
    std_m(
        "btree_build",
        "search.btree_build(xs: int[]): int[]",
        "Pack a sorted int list into a 64-byte cache-line 8-way static B-tree.",
    ),
    std_m(
        "btree",
        "search.btree(tree: int[], target: int): int",
        "Search an 8-way static B-tree using SIMD block compares and return slot index or -1.",
    ),
    std_m(
        "min_heap_push",
        "search.min_heap_push(heap: int[], val: int): int[]",
        "Push an integer onto a binary min-heap and return the updated heap.",
    ),
    std_m(
        "min_heap_pop",
        "search.min_heap_pop(heap: int[]): { value: int, heap: int[] }",
        "Pop the minimum integer from a binary min-heap (returns value 0 and empty heap if empty).",
    ),
    std_m(
        "topk",
        "search.topk(xs: int[], k: int): int[]",
        "Return the k largest integers in descending order using a bounded min-heap.",
    ),
];

/// Exported method names for C11 codegen and catalog checks.
pub const NAMES: &[&str] = &[
    "binary",
    "lower_bound",
    "upper_bound",
    "interp",
    "eytzinger_build",
    "eytzinger",
    "btree_build",
    "btree",
    "min_heap_push",
    "min_heap_pop",
    "topk",
];

/// Branchless lower bound on sorted `int[]`.
#[must_use]
pub fn lower_bound_i64(xs: &[i64], target: i64) -> i64 {
    xs.partition_point(|&v| v < target) as i64
}

/// Push `val` onto a binary min-heap (`int[]`).
#[must_use]
pub fn min_heap_push_i64(heap: &[i64], val: i64) -> Vec<i64> {
    let mut out = Vec::with_capacity(heap.len() + 1);
    out.extend_from_slice(heap);
    out.push(val);
    let mut i = out.len() - 1;
    while i > 0 {
        let p = (i - 1) / 2;
        if out[p] <= out[i] {
            break;
        }
        out.swap(p, i);
        i = p;
    }
    out
}

/// Pop the minimum element from a binary min-heap (`int[]`).
#[must_use]
pub fn min_heap_pop_i64(heap: &[i64]) -> (i64, Vec<i64>) {
    if heap.is_empty() {
        return (0, Vec::new());
    }
    let min_val = heap[0];
    let mut out = heap.to_vec();
    let last = out.pop().unwrap_or(0);
    if !out.is_empty() {
        out[0] = last;
        let n = out.len();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut sm = i;
            if l < n && out[l] < out[sm] {
                sm = l;
            }
            if r < n && out[r] < out[sm] {
                sm = r;
            }
            if sm == i {
                break;
            }
            out.swap(i, sm);
            i = sm;
        }
    }
    (min_val, out)
}

/// Return the `k` largest integers in descending order using a bounded min-heap.
#[must_use]
pub fn topk_i64(xs: &[i64], k: i64) -> Vec<i64> {
    if k <= 0 || xs.is_empty() {
        return Vec::new();
    }
    let cap = (k as usize).min(xs.len());
    let mut heap: Vec<i64> = Vec::with_capacity(cap + 1);
    for &x in xs {
        if heap.len() < cap {
            heap = min_heap_push_i64(&heap, x);
        } else if x > heap[0] {
            let (_, rest) = min_heap_pop_i64(&heap);
            heap = min_heap_push_i64(&rest, x);
        }
    }
    let mut out = Vec::with_capacity(heap.len());
    while !heap.is_empty() {
        let (v, rest) = min_heap_pop_i64(&heap);
        out.push(v);
        heap = rest;
    }
    out.reverse();
    out
}

/// Branchless upper bound on sorted `int[]`.
#[must_use]
pub fn upper_bound_i64(xs: &[i64], target: i64) -> i64 {
    xs.partition_point(|&v| v <= target) as i64
}

/// Branchless binary search returning index or `-1`.
#[must_use]
pub fn binary_i64(xs: &[i64], target: i64) -> i64 {
    let idx = lower_bound_i64(xs, target) as usize;
    if idx < xs.len() && xs[idx] == target {
        idx as i64
    } else {
        -1
    }
}

/// Lower bound on sorted `float[]` under IEEE-754 total order.
#[must_use]
pub fn lower_bound_f64(xs: &[f64], target: f64) -> i64 {
    xs.partition_point(|&v| total_cmp_f64(v, target) == Ordering::Less) as i64
}

/// Upper bound on sorted `float[]` under IEEE-754 total order.
#[must_use]
pub fn upper_bound_f64(xs: &[f64], target: f64) -> i64 {
    xs.partition_point(|&v| total_cmp_f64(v, target) != Ordering::Greater) as i64
}

/// Binary search on sorted `float[]` returning index or `-1`.
#[must_use]
pub fn binary_f64(xs: &[f64], target: f64) -> i64 {
    let idx = lower_bound_f64(xs, target) as usize;
    if idx < xs.len() && total_cmp_f64(xs[idx], target) == Ordering::Equal {
        idx as i64
    } else {
        -1
    }
}

/// Lower bound on sorted `text[]`.
#[must_use]
pub fn lower_bound_str(xs: &[String], target: &str) -> i64 {
    xs.partition_point(|v| v.as_str() < target) as i64
}

/// Upper bound on sorted `text[]`.
#[must_use]
pub fn upper_bound_str(xs: &[String], target: &str) -> i64 {
    xs.partition_point(|v| v.as_str() <= target) as i64
}

/// Binary search on sorted `text[]` returning index or `-1`.
#[must_use]
pub fn binary_str(xs: &[String], target: &str) -> i64 {
    let idx = lower_bound_str(xs, target) as usize;
    if idx < xs.len() && xs[idx].as_str() == target {
        idx as i64
    } else {
        -1
    }
}

/// Exact search on sorted `int[]` (native C11/LLVM uses guarded smooth interpolation search).
#[must_use]
pub fn interp_i64(xs: &[i64], target: i64) -> i64 {
    binary_i64(xs, target)
}

/// Exact search on sorted `float[]` (native C11/LLVM uses guarded smooth interpolation search).
#[must_use]
pub fn interp_f64(xs: &[f64], target: f64) -> i64 {
    binary_f64(xs, target)
}

fn fill_eytzinger(sorted: &[i64], tree: &mut [i64], k: usize, i: &mut usize) {
    if k < tree.len() {
        fill_eytzinger(sorted, tree, 2 * k, i);
        tree[k] = sorted[*i];
        *i += 1;
        fill_eytzinger(sorted, tree, 2 * k + 1, i);
    }
}

/// Build a 1-indexed Khuong & Morin (arXiv:1509.05053) BFS Eytzinger tree from sorted `int[]`.
#[must_use]
pub fn eytzinger_build(xs: &[i64]) -> Vec<i64> {
    let mut tree = vec![0i64; xs.len() + 1];
    tree[0] = xs.len() as i64;
    let mut i = 0usize;
    fill_eytzinger(xs, &mut tree, 1, &mut i);
    tree
}

/// Zero-based levels of a complete binary tree. Every descent at least
/// doubles the one-based node index, including in the wider static B-tree.
/// Use the physical node count to bound both traversals, never a stored header.
fn tree_levels(nodes: usize) -> std::ops::Range<u32> {
    0..(usize::BITS - nodes.leading_zeros())
}

/// Branchless Eytzinger search returning the 1-based tree slot index if found, else `-1`.
#[must_use]
pub fn eytzinger_search(tree: &[i64], target: i64) -> i64 {
    let n = tree.len().saturating_sub(1);
    let mut k = 1usize;
    for _ in tree_levels(n) {
        if k > n {
            break;
        }
        k = 2 * k + usize::from(tree[k] < target);
    }
    k >>= (!k).trailing_zeros() + 1;
    if k > 0 && tree[k] == target {
        k as i64
    } else {
        -1
    }
}

fn fill_btree(sorted: &[i64], tree: &mut [i64], node: usize, n_blocks: usize, i: &mut usize) {
    if node >= n_blocks {
        return;
    }
    let base = 1 + node * BTREE_FANOUT;
    for slot in 0..BTREE_FANOUT {
        let child = node * (BTREE_FANOUT + 1) + 1 + slot;
        debug_assert!(child > node, "B-tree descent must advance to a child");
        fill_btree(sorted, tree, child, n_blocks, i);
        if *i < sorted.len() {
            tree[base + slot] = sorted[*i];
            *i += 1;
        } else {
            tree[base + slot] = i64::MAX;
        }
    }
    let last_child = node * (BTREE_FANOUT + 1) + 1 + BTREE_FANOUT;
    fill_btree(sorted, tree, last_child, n_blocks, i);
}

/// Build a 64-byte cache-line 8-way Static B-Tree (S-Tree) from sorted `int[]`.
#[must_use]
pub fn btree_build(xs: &[i64]) -> Vec<i64> {
    let n = xs.len();
    if n == 0 {
        return vec![0i64];
    }
    let n_blocks = n.div_ceil(BTREE_FANOUT);
    let mut tree = vec![i64::MAX; 2 + n_blocks * BTREE_FANOUT];
    tree[0] = n as i64;
    let mut i = 0usize;
    fill_btree(xs, &mut tree, 0, n_blocks, &mut i);
    tree[1 + n_blocks * BTREE_FANOUT] = xs[n - 1];
    tree
}

/// Search an 8-way Static B-Tree returning the slot index (`>= 1`) if found, else `-1`.
#[must_use]
pub fn btree_search(tree: &[i64], target: i64) -> i64 {
    if tree.len() < 2 + BTREE_FANOUT || tree[0] <= 0 || target > tree[tree.len() - 1] {
        return -1;
    }
    // Exclude the count and maximum key, as in the native search.
    let n_blocks = (tree.len() - 2) / BTREE_FANOUT;
    let mut node = 0usize;
    for _ in tree_levels(n_blocks) {
        if node >= n_blocks {
            break;
        }
        let base = 1 + node * BTREE_FANOUT;
        let block = &tree[base..base + BTREE_FANOUT];
        let mut child_idx = BTREE_FANOUT;
        for (slot, &key) in block.iter().enumerate() {
            if key >= target {
                if key == target {
                    return (base + slot) as i64;
                }
                child_idx = slot;
                break;
            }
        }
        node = node * (BTREE_FANOUT + 1) + 1 + child_idx;
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::{BTREE_FANOUT, fill_btree, fill_eytzinger, tree_levels};

    #[test]
    fn tree_depth_changes_only_when_a_new_level_starts() {
        for (nodes, depth) in [(0, 0), (1, 1), (2, 2), (3, 2), (4, 3), (7, 3), (8, 4)] {
            assert_eq!(tree_levels(nodes).len(), depth);
        }
        assert_eq!(tree_levels(usize::MAX).len(), usize::BITS as usize);
    }

    #[test]
    fn eytzinger_right_subtree_consumes_the_remaining_two_keys() {
        let sorted = [2, 4, 6, 8, 10, 12];
        // The left subtree and root have consumed the first four values.
        let mut tree = [6, 8, 4, 0, 2, 6, 0];
        let mut next = 4;
        fill_eytzinger(&sorted, &mut tree, 3, &mut next);
        assert_eq!(next, sorted.len());
        assert_eq!(tree, [6, 8, 4, 12, 2, 6, 10]);
    }

    #[test]
    fn first_btree_leaf_leaves_its_siblings_untouched() {
        // Four blocks give the root three children. Ten give it all nine.
        for blocks in [4, 10] {
            let count = blocks * BTREE_FANOUT;
            let sorted: Vec<_> = (0..i64::try_from(count).unwrap()).collect();
            let mut tree = vec![i64::MAX; count + 2];
            tree[0] = i64::try_from(count).unwrap();
            let mut expected = tree.clone();
            expected[9..17].copy_from_slice(&sorted[..8]);
            let mut next = 0;
            fill_btree(&sorted, &mut tree, 1, blocks, &mut next);
            assert_eq!(next, 8);
            assert_eq!(tree, expected);
        }
    }
}
