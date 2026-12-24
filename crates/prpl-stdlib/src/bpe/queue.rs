//! Adjacent symbols stay in input order. Stale candidates lose their rank or neighbor.
use super::BpeModel;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

type Candidate = Reverse<(usize, usize, usize)>;

fn propose(
    model: &BpeModel,
    ids: &[i64],
    next: &[usize],
    heap: &mut BinaryHeap<Candidate>,
    i: usize,
) {
    if let Some(&j) = next.get(i)
        && let Some(&right) = ids.get(j)
        && let Some(&(rank, _)) = model.merges.get(&(ids[i], right))
    {
        heap.push(Reverse((rank, i, j)));
    }
}

pub(super) fn merge(model: &BpeModel, mut ids: Vec<i64>) -> Vec<i64> {
    let n = ids.len();
    let mut next: Vec<_> = (1..=n).collect();
    let mut prev: Vec<_> = (0..n).map(|i| i.checked_sub(1).unwrap_or(n)).collect();
    let mut heap = BinaryHeap::new();
    for i in 0..n {
        propose(model, &ids, &next, &mut heap, i);
    }
    while let Some(Reverse((rank, i, j))) = heap.pop() {
        if next[i] != j {
            continue;
        }
        let Some(&(current, merged)) = model.merges.get(&(ids[i], ids[j])) else {
            continue;
        };
        if current != rank {
            continue;
        }
        ids[i] = merged;
        ids[j] = -1;
        next[i] = next[j];
        next[j] = n;
        if next[i] < n {
            prev[next[i]] = i;
        }
        propose(model, &ids, &next, &mut heap, prev[i]);
        propose(model, &ids, &next, &mut heap, i);
    }
    ids.retain(|id| *id >= 0);
    ids
}
