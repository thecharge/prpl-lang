//! Unit tests for `FastRange` boundary semantics matching Z3 Proof 23 (`Task 6.3`).

use super::{
    FastRangeBloom, fast_range_lsh_bucket, fast_range_shard, fast_range_usize, fast_range32,
    fast_range64, mix64,
};

#[test]
fn fast_range64_boundary_values_match_proof_23() {
    // N = 0 fails safe to 0 without panic.
    assert_eq!(fast_range64(0, 0), 0);
    assert_eq!(fast_range64(u64::MAX, 0), 0);

    // N = 1 always maps to 0 across [0, u64::MAX].
    assert_eq!(fast_range64(0, 1), 0);
    assert_eq!(fast_range64(1, 1), 0);
    assert_eq!(fast_range64(u64::MAX / 2, 1), 0);
    assert_eq!(fast_range64(u64::MAX, 1), 0);

    // x = 0 always maps to 0; x = u64::MAX always maps to N - 1 for N >= 1.
    for n in [1u64, 2, 3, 7, 13, 16, 32, 64, 100, 1000, 1 << 20, u64::MAX] {
        assert_eq!(fast_range64(0, n), 0, "x=0 must map to 0 for N={n}");
        assert_eq!(
            fast_range64(u64::MAX, n),
            n - 1,
            "x=u64::MAX must map to N-1 for N={n}"
        );
    }

    // Power-of-2 N = 2^k equals top k bits: x >> (64 - k).
    for k in 1u32..=32 {
        let n = 1u64 << k;
        for &x in &[
            0u64,
            1,
            0x1234_5678_9abc_def0,
            0x8000_0000_0000_0000,
            u64::MAX,
        ] {
            assert_eq!(fast_range64(x, n), x >> (64 - k));
        }
    }
}

#[test]
fn fast_range32_and_monotonicity() {
    assert_eq!(fast_range32(0, 0), 0);
    assert_eq!(fast_range32(u32::MAX, 1), 0);
    for n in [1u32, 3, 16, 32, 99, 1024, u32::MAX] {
        assert_eq!(fast_range32(0, n), 0);
        assert_eq!(fast_range32(u32::MAX, n), n - 1);
    }
    // Monotonicity: x <= y => fast_range64(x, n) <= fast_range64(y, n).
    let n = 37u64;
    let mut prev = 0u64;
    for step in 0u64..=1024 {
        let x = step.wrapping_mul(u64::MAX / 1024);
        let mapped = fast_range64(x, n);
        assert!(mapped < n);
        assert!(mapped >= prev);
        prev = mapped;
    }
}

#[test]
fn lsh_shard_and_non_power_of_two_bloom_routing() {
    // Non-power-of-2 shard and LSH bucket counts.
    for count in [1usize, 3, 7, 13, 31, 100] {
        for i in 0u64..256 {
            let h = mix64(i);
            assert!(fast_range_shard(h, count) < count);
            assert!(fast_range_lsh_bucket(h, count) < count);
            assert!(fast_range_usize(h, count) < count);
        }
    }

    // Non-power-of-2 Bloom filter bit capacity (e.g., 1000 bits, 4 probes).
    let mut bloom = FastRangeBloom::new(1000, 4);
    assert_eq!(bloom.bit_len(), 1000);
    for i in 0u64..50 {
        let h1 = mix64(i);
        let h2 = mix64(i ^ 0x55aa_55aa_55aa_55aa);
        bloom.insert(h1, h2);
    }
    for i in 0u64..50 {
        let h1 = mix64(i);
        let h2 = mix64(i ^ 0x55aa_55aa_55aa_55aa);
        assert!(bloom.might_contain(h1, h2), "inserted key {i} must hit");
    }
    // Unseen keys should mostly report negative.
    let mut misses = 0usize;
    for i in 10_000u64..10_100 {
        let h1 = mix64(i);
        let h2 = mix64(i ^ 0x55aa_55aa_55aa_55aa);
        if !bloom.might_contain(h1, h2) {
            misses += 1;
        }
    }
    assert!(misses >= 90, "expected >=90% true negatives, got {misses}");
}
