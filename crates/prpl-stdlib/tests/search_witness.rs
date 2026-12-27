//! Compare search boundaries with independent linear references.

use prpl_stdlib::search;

#[test]
fn integer_and_tree_searches_match_linear_scans_around_fanout_boundaries() {
    for size in [
        0, 1, 2, 7, 8, 9, 15, 16, 17, 71, 72, 73, 79, 80, 81, 127, 128, 129,
    ] {
        let values = (0_i64..size).map(|i| i / 3 - 10).collect::<Vec<_>>();
        let btree = search::btree_build(&values);
        let eytzinger = search::eytzinger_build(&values);
        for target in -12..=size / 3 {
            let below = values.iter().filter(|&&v| v < target).count();
            let at_most = values.iter().filter(|&&v| v <= target).count();
            assert_eq!(
                search::lower_bound_i64(&values, target),
                i64::try_from(below).unwrap()
            );
            assert_eq!(
                search::upper_bound_i64(&values, target),
                i64::try_from(at_most).unwrap()
            );
            for (tree, hit) in [
                (&btree, search::btree_search(&btree, target)),
                (&eytzinger, search::eytzinger_search(&eytzinger, target)),
            ] {
                if below == at_most {
                    assert_eq!(hit, -1, "{size} / {target}");
                } else {
                    assert!(hit > 0, "{size} / {target}");
                    assert_eq!(tree[usize::try_from(hit).unwrap()], target);
                }
            }
        }
    }
}

#[test]
fn float_searches_follow_total_order_on_every_prefix() {
    let values = [
        f64::NEG_INFINITY,
        -1.0,
        -0.0,
        0.0,
        0.0,
        f64::from_bits(1),
        1.0,
        f64::INFINITY,
        f64::NAN,
    ];
    for size in 0..=values.len() {
        let sorted = &values[..size];
        for target in values {
            let below = sorted
                .iter()
                .filter(|v| v.total_cmp(&target).is_lt())
                .count();
            let at_most = sorted
                .iter()
                .filter(|v| !v.total_cmp(&target).is_gt())
                .count();
            assert_eq!(
                search::lower_bound_f64(sorted, target),
                i64::try_from(below).unwrap()
            );
            assert_eq!(
                search::upper_bound_f64(sorted, target),
                i64::try_from(at_most).unwrap()
            );
        }
    }
}

#[test]
fn text_upper_bound_matches_a_linear_count() {
    for words in [
        vec!["a", "b", "d", "f"],
        vec!["a", "a", "a", "b", "c", "d", "d", "é"],
        vec![],
    ] {
        let values: Vec<String> = words.iter().map(ToString::to_string).collect();
        for target in ["", "a", "b", "c", "d", "e", "f", "g", "é", "я"] {
            let lower = i64::try_from(words.iter().filter(|v| **v < target).count()).unwrap();
            assert_eq!(search::lower_bound_str(&values, target), lower);
            let expected = i64::try_from(words.iter().filter(|v| **v <= target).count()).unwrap();
            assert_eq!(
                prpl_stdlib::search::upper_bound_str(&values, target),
                expected,
                "{target} / {values:?}"
            );
        }
    }
}
