//! Branchless `FastRange` reduction (`((u128(x) * u128(N)) >> 64)`) in safe Rust (`Task 6.3`).
//!
//! Implements Daniel Lemire's division-free range reduction (2019), verified by Z3 Proof 23
//! for boundary safety (`0`, `u64::MAX`, `N = 1`, `N = 2^k`, and non-power-of-2 bucket tables),
//! monotonicity, and strict upper-bound preservation (`fast_range64(x, N) < N` for `N > 0`).

/// Map a 64-bit hash `x` into `[0, n)` without integer division (`((u128(x) * u128(n)) >> 64)`).
///
/// Returns `0` when `n == 0` so callers never trap on division by zero.
#[inline]
#[must_use]
pub const fn fast_range64(x: u64, n: u64) -> u64 {
    #[allow(clippy::cast_possible_truncation)]
    {
        (((x as u128).wrapping_mul(n as u128)) >> 64) as u64
    }
}

/// Map a 32-bit hash `x` into `[0, n)` without integer division (`((u64(x) * u64(n)) >> 32)`).
///
/// Returns `0` when `n == 0`.
#[inline]
#[must_use]
pub const fn fast_range32(x: u32, n: u32) -> u32 {
    #[allow(clippy::cast_possible_truncation)]
    {
        (((x as u64).wrapping_mul(n as u64)) >> 32) as u32
    }
}

/// Map a 64-bit hash `x` into `[0, n)` for `usize` table/bucket indices without division.
///
/// Returns `0` when `n == 0`.
#[inline]
#[must_use]
pub const fn fast_range_usize(x: u64, n: usize) -> usize {
    #[allow(clippy::cast_possible_truncation)]
    {
        fast_range64(x, n as u64) as usize
    }
}

/// Branchless shard routing over `shard_count` shards (arbitrary non-power-of-2 supported).
#[inline]
#[must_use]
pub const fn fast_range_shard(key_hash: u64, shard_count: usize) -> usize {
    fast_range_usize(key_hash, shard_count)
}

/// Branchless LSH bucket routing over `bucket_count` buckets (arbitrary non-power-of-2 supported).
#[inline]
#[must_use]
pub const fn fast_range_lsh_bucket(signature_hash: u64, bucket_count: usize) -> usize {
    fast_range_usize(signature_hash, bucket_count)
}

/// Deterministic `SplitMix64` avalanche mixer for turning small integers into uniform 64-bit hashes.
#[inline]
#[must_use]
pub const fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Compact Bloom filter backed by `FastRange` bit indexing over any non-power-of-2 bit capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastRangeBloom {
    bits: Vec<u64>,
    bit_len: usize,
    hashes: u32,
}

impl FastRangeBloom {
    /// Construct a new Bloom filter with `bit_len` bits (clamped to `>= 1`) and `hashes` probes.
    #[must_use]
    pub fn new(bit_len: usize, hashes: u32) -> Self {
        let len = bit_len.max(1);
        let words = len.div_ceil(64);
        Self {
            bits: vec![0u64; words],
            bit_len: len,
            hashes: hashes.max(1),
        }
    }

    /// Return the configured bit capacity (may be any non-power-of-2 positive integer).
    #[must_use]
    pub const fn bit_len(&self) -> usize {
        self.bit_len
    }

    /// Insert a key represented by two independent 64-bit hashes `(h1, h2)`.
    pub fn insert(&mut self, h1: u64, h2: u64) {
        for i in 0..self.hashes {
            let probe = h1.wrapping_add(u64::from(i).wrapping_mul(h2));
            let bit = fast_range_usize(probe, self.bit_len);
            self.bits[bit >> 6] |= 1u64 << (bit & 63);
        }
    }

    /// Return `false` if the key is definitely absent, or `true` if it may be present.
    #[must_use]
    pub fn might_contain(&self, h1: u64, h2: u64) -> bool {
        for i in 0..self.hashes {
            let probe = h1.wrapping_add(u64::from(i).wrapping_mul(h2));
            let bit = fast_range_usize(probe, self.bit_len);
            if (self.bits[bit >> 6] & (1u64 << (bit & 63))) == 0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "fastrange_tests.rs"]
mod tests;
