//! Compare complete row pairs. Hash partitions never determine the output order.
use super::{Keys, Pair, Plan, V, ranges};
use std::collections::HashMap;
use std::time::Instant;

fn key(v: &V) -> i64 {
    let V::Int(n) = v else {
        panic!("integer fixture")
    };
    *n
}
fn bucket(n: i64) -> usize {
    usize::from(n.to_le_bytes()[0] & 15)
}
fn hash_join(left: &[V], right: &[V], mode: &str) -> Vec<Pair> {
    let reverse = mode == "right";
    let (outer, lookup) = if reverse {
        (right, left)
    } else {
        (left, right)
    };
    let mut partitions: [HashMap<i64, Vec<usize>>; 16] = std::array::from_fn(|_| HashMap::new());
    for (j, v) in lookup.iter().map(key).enumerate() {
        partitions[bucket(v)].entry(v).or_default().push(j);
    }
    let mut hit = vec![false; lookup.len()];
    let mut rows = Vec::new();
    for (i, v) in outer.iter().map(key).enumerate() {
        if let Some(matches) = partitions[bucket(v)].get(&v) {
            for &j in matches {
                hit[j] = true;
                rows.push(if reverse {
                    (Some(j), Some(i))
                } else {
                    (Some(i), Some(j))
                });
            }
        } else if mode != "inner" {
            rows.push(if reverse {
                (None, Some(i))
            } else {
                (Some(i), None)
            });
        }
    }
    if mode == "outer" {
        for (i, found) in hit.into_iter().enumerate() {
            if !found {
                rows.push((None, Some(i)));
            }
        }
    }
    rows
}

fn nested(a: &[V], b: &[V], mode: &str) -> Vec<Pair> {
    if mode == "right" {
        return nested(b, a, "left")
            .into_iter()
            .map(|(i, j)| (j, i))
            .collect();
    }
    let mut result = Vec::new();
    for (i, x) in a.iter().enumerate() {
        let before = result.len();
        for (j, y) in b.iter().enumerate() {
            if x == y {
                result.push((Some(i), Some(j)));
            }
        }
        if before == result.len() && mode != "inner" {
            result.push((Some(i), None));
        }
    }
    if mode == "outer" {
        for (j, y) in b.iter().enumerate() {
            if !a.contains(y) {
                result.push((None, Some(j)));
            }
        }
    }
    result
}

fn keys(labels: &[V]) -> Keys<'_> {
    Keys {
        labels,
        cols: Vec::new(),
    }
}
fn compare_plans(left: &[V], right: &[V]) {
    for mode in ["inner", "left", "right", "outer"] {
        let expected = nested(left, right, mode);
        let plan = Plan::new(&keys(left), &keys(right), mode).unwrap();
        assert_eq!(plan.count, expected.len());
        assert_eq!(plan.pairs().unwrap(), expected);
        assert_eq!(hash_join(left, right, mode), expected);
    }
}

#[test]
fn match_all_directions() {
    for n in 0..=23 {
        let mut a: Vec<_> = (0..n).map(|i| V::Int(i / 4 - 3)).collect();
        for m in 0..=20 {
            let mut b: Vec<_> = (0..m).map(|i| V::Int(i / 3 - 2)).collect();
            compare_plans(&a, &b);
            b.reverse();
            compare_plans(&a, &b);
            a.reverse();
            compare_plans(&a, &b);
            a.reverse();
        }
    }
}

fn skewed(n: i64, heavy: i64) -> Vec<V> {
    (0..n).map(|i| V::Int((i - heavy + 1).max(0))).collect()
}

fn run(name: &str, a: &[V], b: &[V]) -> Vec<Pair> {
    let (left, right) = (keys(a), keys(b));
    let plan = match name {
        "hash" => return hash_join(a, b, "outer"),
        "range" => {
            let (order, spans) = ranges(&left, &right, false);
            Plan::from_ranges(order, spans, false, false, true).unwrap()
        }
        "merge" => Plan::new(&left, &right, "outer").unwrap(),
        _ => unreachable!(),
    };
    plan.pairs().unwrap()
}

#[test]
fn compare_skewed_pairs() {
    let a = skewed(32768, 16384);
    let b = skewed(16384, 16);
    let expected = run("range", &a, &b);
    assert_eq!(expected.len(), 16384 * 16 + 16384);
    for name in ["merge", "hash"] {
        assert_eq!(run(name, &a, &b), expected);
    }
    if cfg!(debug_assertions) {
        return;
    }
    let mut seed = 0x5eed_u32;
    println!("trial,position,plan,elapsed_ns,pairs");
    for trial in 1..=10 {
        let mut plans = ["merge", "hash", "range"];
        for i in [2, 1] {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            plans.swap(i, usize::try_from(seed >> 8).unwrap() % (i + 1));
        }
        for (i, name) in plans.into_iter().enumerate() {
            let start = Instant::now();
            let pairs = run(name, &a, &b);
            let ns = start.elapsed().as_nanos();
            assert_eq!(pairs, expected);
            println!("{trial},{i},{name},{ns},{}", pairs.len());
        }
    }
}
