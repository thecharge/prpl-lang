//! Ordered dependency walks shared by source imports, type validation and call analysis.
//! The work stacks live on the heap so a long chain of aliases cannot exhaust the host stack.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A directed graph. A dependency points from its user to the item it uses.
#[derive(Clone, Debug)]
pub struct Graph<V> {
    edges: BTreeMap<V, BTreeSet<V>>,
}

impl<V> Default for Graph<V> {
    fn default() -> Self {
        Self {
            edges: BTreeMap::new(),
        }
    }
}

impl<V: Clone + Ord> Graph<V> {
    /// Include a vertex even when it has no outgoing edges.
    pub fn add(&mut self, vertex: V) {
        self.edges.entry(vertex).or_default();
    }

    /// Insert both vertices and their directed edge.
    pub fn depend(&mut self, user: V, dependency: V) {
        self.add(dependency.clone());
        self.edges.entry(user).or_default().insert(dependency);
    }

    /// Direct dependencies in stable source-key order.
    pub fn uses(&self, user: &V) -> impl DoubleEndedIterator<Item = &V> {
        self.edges.get(user).into_iter().flatten()
    }

    fn finishing_order(&self) -> Vec<&V> {
        let mut order = Vec::new();
        let mut seen = BTreeSet::new();
        let mut work = Vec::new();
        for vertex in self.edges.keys() {
            work.push((vertex, false));
            while let Some((v, exiting)) = work.pop() {
                if exiting {
                    order.push(v);
                } else if seen.insert(v) {
                    work.push((v, true));
                    work.extend(self.uses(v).rev().map(|next| (next, false)));
                }
            }
        }
        order
    }

    /// Strongly connected components in dependency-first order.
    pub fn components(&self) -> Vec<BTreeSet<V>> {
        let mut incoming = BTreeMap::<&V, Vec<&V>>::new();
        for (src, deps) in &self.edges {
            for dep in deps {
                incoming.entry(dep).or_default().push(src);
            }
        }
        let mut groups = Vec::new();
        let mut seen = BTreeSet::new();
        for vertex in self.finishing_order().into_iter().rev() {
            if !seen.insert(vertex) {
                continue;
            }
            let mut work = vec![vertex];
            let mut component = BTreeSet::new();
            while let Some(v) = work.pop() {
                component.insert(v.clone());
                if let Some(users) = incoming.get(v) {
                    work.extend(users.iter().copied().filter(|&p| seen.insert(p)));
                }
            }
            groups.push(component);
        }
        groups.reverse();
        groups
    }

    /// Components with a self reference or a nontrivial loop.
    pub fn cycles(&self) -> impl Iterator<Item = BTreeSet<V>> + '_ {
        self.components().into_iter().filter(|group| {
            group.len() > 1 || group.first().is_some_and(|v| self.edges[v].contains(v))
        })
    }

    /// A concrete path through a requested vertex, including its closing edge.
    pub fn cycle_through(&self, start: &V, group: &BTreeSet<V>) -> Option<Vec<V>> {
        let mut back = BTreeMap::new();
        let mut work = VecDeque::from([start]);
        while let Some(at) = work.pop_front() {
            for next in self.uses(at) {
                if next == start {
                    let mut path = vec![start.clone(), at.clone()];
                    let mut cursor = at;
                    while let Some(&prev) = back.get(cursor) {
                        cursor = prev;
                        path.push(cursor.clone());
                    }
                    path.reverse();
                    return Some(path);
                }
                if group.contains(next) && !back.contains_key(next) {
                    back.insert(next, at);
                    work.push_back(next);
                }
            }
        }
        None
    }

    /// Fewest edges first, with deterministic tie breaking independent of discovery order.
    pub fn shortest_cycle(&self) -> Option<Vec<V>> {
        self.cycles()
            .filter_map(|group| {
                group
                    .iter()
                    .filter_map(|v| self.cycle_through(v, &group))
                    .min_by_key(Vec::len)
            })
            .min_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diamonds_and_nested_components() {
        let mut graph = Graph::default();
        for (from, to) in [(0, 1), (0, 2), (1, 3), (2, 3), (3, 4), (5, 0)] {
            graph.depend(from, to);
        }
        assert_eq!(graph.shortest_cycle(), None);
        assert_eq!(graph.components()[0], BTreeSet::from([4]));
        graph.depend(3, 0);
        graph.depend(4, 3);
        assert_eq!(graph.shortest_cycle(), Some(vec![3, 4, 3]));
        assert_eq!(
            graph.cycle_through(&0, &graph.components()[0]),
            Some(vec![0, 1, 3, 0])
        );
        graph.depend(5, 5);
        assert_eq!(graph.shortest_cycle(), Some(vec![5, 5]));
    }

    #[test]
    fn long_dependency_chain() {
        let mut graph = Graph::default();
        for n in 1..10_000 {
            graph.depend(n, n - 1);
        }
        assert!(graph.cycles().next().is_none());
        graph.depend(0, 9_999);
        let group = graph.cycles().next().unwrap();
        assert_eq!(graph.cycle_through(&0, &group).unwrap().len(), 10_001);
    }
}
