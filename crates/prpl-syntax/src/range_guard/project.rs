//! Retain constraints on the parts that survive projection and record spreads.

use super::{Field, Guard, MAX_DEPTH, Node};
use crate::ast::{Expr, ListPatItem, Pattern, RecPatField, RecordFieldInit};
use std::collections::{BTreeMap, BTreeSet};

impl Guard {
    /// Apply the projection of a checked source to each individual binding.
    pub fn bind(&self, pattern: &Pattern, write: &mut impl FnMut(&str, Self)) {
        match pattern {
            Pattern::Ident(name) if name != "_" => write(name, self.clone()),
            Pattern::Ident(_) => {}
            Pattern::Record(fields) => self.bind_record(fields, write),
            Pattern::List(items) => self.bind_list(items, write),
        }
    }

    fn bind_record(&self, fields: &[RecPatField], write: &mut impl FnMut(&str, Self)) {
        let mut removed = BTreeSet::new();
        for entry in fields {
            match entry {
                RecPatField::Field { name, pat, .. } => {
                    removed.insert(name.as_str());
                    if let Some(part) = self.field(name) {
                        part.bind(pat, write);
                    }
                }
                RecPatField::Rest(name) => {
                    let mut rest = self.parts();
                    rest.retain(|key, _| !removed.contains(key.as_str()));
                    if let Some(part) = record(&rest) {
                        write(name, part);
                    }
                }
            }
        }
    }

    fn bind_list(&self, items: &[ListPatItem], write: &mut impl FnMut(&str, Self)) {
        let Some(sequence) = self.elements() else {
            return;
        };
        let Some(item) = sequence.item() else {
            return;
        };
        for part in items {
            match part {
                ListPatItem::Item { pat, .. } => item.bind(pat, write),
                ListPatItem::Rest(name) => write(name, sequence.clone()),
            }
        }
    }

    // Stripping a length bound is valid for indexing or taking the remainder.
    // Append still checks the bound on the entire result.
    pub(super) fn elements(&self) -> Option<Self> {
        let mut view = self.clone();
        for _ in 0..MAX_DEPTH {
            match view.unaliased() {
                Node::Limits { base, .. } => view.root = *base,
                Node::Items(_) => return Some(view),
                _ => break,
            }
        }
        None
    }

    fn parts(&self) -> BTreeMap<String, (Self, bool)> {
        let Node::Fields(fields, _) = self.unaliased() else {
            return BTreeMap::new();
        };
        fields
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    (
                        Self {
                            nodes: self.nodes.clone(),
                            root: f.node,
                        },
                        f.may_omit,
                    ),
                )
            })
            .collect()
    }

    /// The rightmost initializer supplies the value. Overwriting a field
    /// inherited from a spread still has to meet that field's bounds.
    pub fn merged(
        fields: &[RecordFieldInit],
        from: impl Fn(&Expr) -> Option<Self>,
    ) -> Option<Self> {
        let mut parts = BTreeMap::new();
        for field in fields {
            match field {
                RecordFieldInit::Spread(expr) => {
                    if let Some(base) = from(expr) {
                        for (name, field) in base.parts() {
                            parts.entry(name).or_insert(field);
                        }
                    }
                }
                RecordFieldInit::Field { name, value } => {
                    if let Some(guard) = from(value) {
                        parts.entry(name.clone()).or_insert((guard, false));
                    }
                }
            }
        }
        record(&parts)
    }
}

// Intern each reachable source node once. A source may be recursive, or be
// shared by multiple fields. The parts retain their backing graphs throughout.
fn record(parts: &BTreeMap<String, (Guard, bool)>) -> Option<Guard> {
    if parts.is_empty() {
        return None;
    }
    let mut graph = Projection::default();
    let fields = parts
        .iter()
        .map(|(name, (guard, may_omit))| Field {
            name: name.clone(),
            node: graph.copy(&guard.nodes, guard.root, 0),
            may_omit: *may_omit,
        })
        .collect();
    let root = graph.nodes.len();
    graph.nodes.push(Node::Fields(fields, None));
    Some(Guard {
        nodes: graph.nodes.into(),
        root,
    })
}

#[derive(Default)]
struct Projection {
    seen: BTreeMap<*const Node, usize>,
    nodes: Vec<Node>,
}

impl Projection {
    fn copy(&mut self, source: &[Node], i: usize, depth: usize) -> usize {
        let key = std::ptr::from_ref(&source[i]);
        if let Some(id) = self.seen.get(&key) {
            return *id;
        }
        let id = self.nodes.len();
        self.nodes.push(Node::Depth);
        if depth >= MAX_DEPTH {
            return id;
        }
        self.seen.insert(key, id);
        let mut node = source[i].clone();
        let mut link = |child: &mut usize| *child = self.copy(source, *child, depth + 1);
        match &mut node {
            Node::Limits { base, .. }
            | Node::Alias(base)
            | Node::Items(base)
            | Node::Optional(base) => link(base),
            Node::Fields(entries, index) => {
                for field in entries {
                    link(&mut field.node);
                }
                if let Some(child) = index {
                    link(child);
                }
            }
            Node::Union(children) => children.iter_mut().for_each(link),
            Node::Any | Node::Kind(_) | Node::Word(_) | Node::Depth => {}
        }
        self.nodes[id] = node;
        id
    }
}
