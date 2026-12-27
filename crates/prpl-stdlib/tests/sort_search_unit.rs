//! Comprehensive unit & mutation-killing tests for `prpl_stdlib::sort` and `prpl_stdlib::search`.

use prpl_stdlib::{search, sort};

#[test]
fn radix_i64_covers_small_large_negative_and_all_byte_lanes() {
    assert_eq!(sort::radix_i64(&[]), Vec::<i64>::new());
    assert_eq!(sort::radix_i64(&[42]), vec![42]);
    assert_eq!(
        sort::radix_i64(&[5, -3, 0, 5, -3, 1]),
        vec![-3, -3, 0, 1, 5, 5]
    );

    let mut xs: Vec<i64> = (0..200_i64)
        .map(|i| {
            i.wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407)
                ^ (i << 52)
        })
        .collect();
    xs.extend([
        i64::MIN,
        i64::MIN + 1,
        -1,
        0,
        1,
        255,
        256,
        65536,
        i64::MAX - 1,
        i64::MAX,
    ]);
    let mut expected = xs.clone();
    expected.sort_unstable();
    assert_eq!(sort::radix_i64(&xs), expected);

    let uniform = vec![777_i64; 128];
    assert_eq!(sort::radix_i64(&uniform), uniform);

    let rev: Vec<i64> = (0..150_i64).rev().collect();
    let asc: Vec<i64> = (0..150_i64).collect();
    assert_eq!(sort::radix_i64(&rev), asc);
}

#[test]
fn radix_f64_covers_signed_zeros_infinities_and_large_arrays() {
    assert_eq!(sort::radix_f64(&[]), Vec::<f64>::new());
    assert_eq!(sort::radix_f64(&[1.5]), vec![1.5]);

    let mut fs: Vec<f64> = (0..180_i32)
        .map(|i| (f64::from((i * 37) % 180) - 90.0) * 1.25)
        .collect();
    fs.extend([
        f64::NEG_INFINITY,
        -1e100,
        -0.0,
        0.0,
        1e-100,
        1e100,
        f64::INFINITY,
        f64::NAN,
    ]);
    let got = sort::radix_f64(&fs);
    let mut expected = fs.clone();
    expected.sort_by(f64::total_cmp);
    assert_eq!(got.len(), expected.len());
    for (a, b) in got.iter().zip(expected.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn argsort_and_is_sorted_cover_all_types() {
    assert_eq!(sort::argsort_i64(&[30, 10, 20, 10]), vec![1, 3, 2, 0]);
    assert_eq!(sort::argsort_f64(&[3.0, 1.0, 2.0, 1.0]), vec![1, 3, 2, 0]);
    let strs: Vec<String> = ["c", "a", "b", "a"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(sort::argsort_str(&strs), vec![1, 3, 2, 0]);

    assert!(sort::is_sorted_i64(&[]));
    assert!(sort::is_sorted_i64(&[1]));
    assert!(sort::is_sorted_i64(&[1, 2, 2, 5]));
    assert!(!sort::is_sorted_i64(&[2, 1, 3]));
    assert!(!sort::is_sorted_i64(&[1, 3, 2]));

    assert!(sort::is_sorted_f64(&[]));
    assert!(sort::is_sorted_f64(&[1.0, 2.0, 2.0, 3.5]));
    assert!(!sort::is_sorted_f64(&[1.0, 3.0, 2.0]));

    let sorted_s: Vec<String> = ["a", "b", "b", "c"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let unsorted_s: Vec<String> = ["a", "c", "b"].into_iter().map(str::to_owned).collect();
    assert!(sort::is_sorted_str(&[]));
    assert!(sort::is_sorted_str(&sorted_s));
    assert!(!sort::is_sorted_str(&unsorted_s));
}

#[test]
fn nth_covers_bounds_and_errors() {
    let xs = [40, 10, 50, 20, 30];
    for (k, exp) in [(0, 10), (1, 20), (2, 30), (3, 40), (4, 50)] {
        assert_eq!(sort::nth_i64(&xs, k), Ok(exp));
    }
    assert!(sort::nth_i64(&xs, -1).is_err());
    assert!(sort::nth_i64(&xs, 5).is_err());
    assert!(sort::nth_i64(&[], 0).is_err());

    let fs = [4.5, 1.5, 5.5, 2.5, 3.5];
    assert_eq!(sort::nth_f64(&fs, 0), Ok(1.5));
    assert_eq!(sort::nth_f64(&fs, 2), Ok(3.5));
    assert_eq!(sort::nth_f64(&fs, 4), Ok(5.5));
    assert!(sort::nth_f64(&fs, -1).is_err());
    assert!(sort::nth_f64(&fs, 5).is_err());
    assert!(sort::nth_f64(&[], 0).is_err());
}

#[test]
fn topk_covers_bounds_and_errors() {
    let xs = [40, 10, 50, 20, 30];
    assert_eq!(sort::topk_i64(&xs, 0), Ok(vec![]));
    assert_eq!(sort::topk_i64(&xs, 3), Ok(vec![50, 40, 30]));
    assert_eq!(sort::topk_i64(&xs, 10), Ok(vec![50, 40, 30, 20, 10]));
    assert!(sort::topk_i64(&xs, -1).is_err());
    assert_eq!(sort::topk_i64(&[], 0), Ok(vec![]));
    assert_eq!(sort::topk_i64(&[], 3), Ok(vec![]));

    let fs = [4.5, 1.5, 5.5, 2.5, 3.5];
    assert_eq!(sort::topk_f64(&fs, 0), Ok(vec![]));
    assert_eq!(sort::topk_f64(&fs, 2), Ok(vec![5.5, 4.5]));
    assert_eq!(sort::topk_f64(&fs, 9), Ok(vec![5.5, 4.5, 3.5, 2.5, 1.5]));
    assert!(sort::topk_f64(&fs, -1).is_err());
}

#[test]
fn binary_and_bounds_cover_i64_edges() {
    let xs = [10, 20, 20, 20, 30, 40, 50];
    assert_eq!(search::lower_bound_i64(&[], 10), 0);
    assert_eq!(search::upper_bound_i64(&[], 10), 0);
    assert_eq!(search::binary_i64(&[], 10), -1);

    for (q, lb, ub, bin) in [
        (5, 0, 0, -1),
        (10, 0, 1, 0),
        (20, 1, 4, 1),
        (25, 4, 4, -1),
        (50, 6, 7, 6),
        (99, 7, 7, -1),
    ] {
        assert_eq!(search::lower_bound_i64(&xs, q), lb);
        assert_eq!(search::upper_bound_i64(&xs, q), ub);
        assert_eq!(search::binary_i64(&xs, q), bin);
    }
}

#[test]
fn binary_and_bounds_cover_f64_and_str_edges() {
    let fs = [1.0, 2.0, 2.0, 3.0, 5.0];
    assert_eq!(search::lower_bound_f64(&[], 1.0), 0);
    assert_eq!(search::upper_bound_f64(&[], 1.0), 0);
    assert_eq!(search::binary_f64(&[], 1.0), -1);
    for (q, lb, ub, bin) in [
        (0.5, 0, 0, -1),
        (2.0, 1, 3, 1),
        (4.0, 4, 4, -1),
        (5.0, 4, 5, 4),
        (9.0, 5, 5, -1),
    ] {
        assert_eq!(search::lower_bound_f64(&fs, q), lb);
        assert_eq!(search::upper_bound_f64(&fs, q), ub);
        assert_eq!(search::binary_f64(&fs, q), bin);
    }

    let ss: Vec<String> = ["alpha", "beta", "beta", "delta"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(search::lower_bound_str(&[], "a"), 0);
    assert_eq!(search::upper_bound_str(&[], "a"), 0);
    assert_eq!(search::binary_str(&[], "a"), -1);
    for (q, lb, ub, bin) in [
        ("a", 0, 0, -1),
        ("beta", 1, 3, 1),
        ("charlie", 3, 3, -1),
        ("delta", 3, 4, 3),
        ("zeta", 4, 4, -1),
    ] {
        assert_eq!(search::lower_bound_str(&ss, q), lb);
        assert_eq!(search::upper_bound_str(&ss, q), ub);
        assert_eq!(search::binary_str(&ss, q), bin);
    }
}

#[test]
fn interpolation_search_covers_i64_uniform_and_skewed() {
    assert_eq!(search::interp_i64(&[], 5), -1);
    assert_eq!(search::interp_i64(&[5], 5), 0);
    assert_eq!(search::interp_i64(&[5], 4), -1);
    assert_eq!(search::interp_i64(&[5, 5, 5, 5], 5), 0);
    assert_eq!(search::interp_i64(&[5, 5, 5, 5], 6), -1);

    let uniform: Vec<i64> = (0..100_i64).map(|i| i * 10).collect();
    for i in 0..100_i64 {
        assert_eq!(search::interp_i64(&uniform, i * 10), i);
        assert_eq!(search::interp_i64(&uniform, i * 10 + 5), -1);
    }
    assert_eq!(search::interp_i64(&uniform, -10), -1);
    assert_eq!(search::interp_i64(&uniform, 10_000), -1);

    let skewed: Vec<i64> = (0..40_i32).map(|i| 1_i64 << i).collect();
    for (idx, &v) in skewed.iter().enumerate() {
        assert_eq!(search::interp_i64(&skewed, v), i64::try_from(idx).unwrap());
    }
    assert_eq!(search::interp_i64(&skewed, 3), -1);
    assert_eq!(search::interp_i64(&skewed, (1_i64 << 30) + 1), -1);
}

#[test]
fn interpolation_search_covers_f64_edges() {
    assert_eq!(search::interp_f64(&[], 1.0), -1);
    assert_eq!(search::interp_f64(&[2.0], 2.0), 0);
    assert_eq!(search::interp_f64(&[2.0], 3.0), -1);
    assert_eq!(search::interp_f64(&[2.0, 2.0, 2.0], 2.0), 0);

    let funi: Vec<f64> = (0..50_i32).map(|i| f64::from(i) * 2.5).collect();
    for i in 0..50_i32 {
        assert_eq!(search::interp_f64(&funi, f64::from(i) * 2.5), i64::from(i));
        assert_eq!(search::interp_f64(&funi, f64::from(i) * 2.5 + 1.0), -1);
    }
    assert_eq!(search::interp_f64(&funi, -1.0), -1);
    assert_eq!(search::interp_f64(&funi, 999.0), -1);
    assert_eq!(search::interp_f64(&funi, f64::NAN), -1);
}

#[test]
fn eytzinger_matches_exact_hits_and_misses_across_sizes() {
    assert_eq!(search::eytzinger_build(&[]), vec![0_i64]);
    assert_eq!(search::eytzinger_search(&[10], 10), -1);
    assert_eq!(search::eytzinger_search(&[10, 20], 10), -1);
    assert_eq!(search::eytzinger_search(&[], 10), -1);

    for n in [1_i64, 2, 7, 8, 9, 15, 16, 63, 64, 65, 130, 200] {
        let sorted: Vec<i64> = (0..n).map(|i| i * 3 + 10).collect();
        let eyt = search::eytzinger_build(&sorted);
        assert_eq!(eyt.len(), usize::try_from(n + 1).unwrap());
        for &v in &sorted {
            let pos = usize::try_from(search::eytzinger_search(&eyt, v)).unwrap();
            assert_eq!(eyt[pos], v);
        }
        let mid = sorted.len() / 2;
        for miss in [
            sorted[0] - 5,
            sorted[0] + 1,
            sorted[mid] + 1,
            sorted[sorted.len() - 1] + 5,
        ] {
            assert_eq!(search::eytzinger_search(&eyt, miss), -1);
        }
    }
}

#[test]
fn btree_skips_partial_nodes_and_the_maximum_trailer() {
    let partial = [9, 10, 20, 30, 40, 50, 60, 70, 80, 5, 6, 7, 8, 9, 10, 11, 80];
    assert_eq!(search::btree_search(&partial, 5), -1);
    assert_eq!(search::btree_search(&partial, 10), 1);
    let trailer = [8, 10, 20, 30, 40, 50, 60, 70, 80, 90];
    assert_eq!(search::btree_search(&trailer, 90), -1);
    let full = search::btree_build(&[5, 6, 7, 8, 9, 10, 11, 12, 13]);
    assert_eq!(search::btree_search(&full, 5), 9);
}

#[test]
fn btree_matches_exact_hits_and_misses_across_sizes() {
    assert_eq!(search::btree_build(&[]), vec![0_i64]);
    assert_eq!(search::btree_search(&[0], 10), -1);
    assert_eq!(
        search::btree_search(&[0, 10, 20, 30, 40, 50, 60, 70, 80, 90], 10),
        -1
    );
    assert_eq!(
        search::btree_search(&[-1, 10, 20, 30, 40, 50, 60, 70, 80, 90], 10),
        -1
    );
    assert_eq!(search::btree_search(&[], 10), -1);

    for n in [1_i64, 2, 7, 8, 9, 15, 16, 63, 64, 65, 130, 200] {
        let sorted: Vec<i64> = (0..n).map(|i| i * 3 + 10).collect();
        let bt = search::btree_build(&sorted);
        assert!(!bt.is_empty());
        for &v in &sorted {
            let pos = usize::try_from(search::btree_search(&bt, v)).unwrap();
            assert_eq!(bt[pos], v);
        }
        let mid = sorted.len() / 2;
        for miss in [
            sorted[0] - 5,
            sorted[0] + 1,
            sorted[mid] + 1,
            sorted[sorted.len() - 1] + 5,
            i64::MAX,
        ] {
            assert_eq!(search::btree_search(&bt, miss), -1);
        }
    }
}
