//! Schema graph for checking surviving integer fields after a record spread.
use crate::aliases::{integer_endpoints, resolve_simple};
use crate::ast::{Expr, RecordFieldInit, TypeDecl, TypeExpr};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One edge between record and field rules. Its target indexes the same graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RangeField {
    /// Source field name.
    pub name: String,
    /// Optional and defaulted fields may be absent.
    pub allow_absent: bool,
    /// A present null satisfies an optional field.
    pub optional: bool,
    /// Index of the field's validation rule.
    pub target: usize,
}

/// One rule in an indexed graph. Shared and recursive declarations reuse one node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MergedRange {
    /// Fields whose reachable declarations contain integer refinements.
    Record(Vec<RangeField>),
    /// Inclusive endpoints and the unqualified source diagnostic.
    Integer {
        /// Lower endpoint.
        lo: i64,
        /// Upper endpoint.
        hi: i64,
        /// Diagnostic detail. Consumers attach the actual field path.
        detail: String,
    },
}

/// Return the root at index zero when a spread requires validation.
pub fn merged_ranges<'a>(
    value: &Expr,
    annotation: Option<&'a TypeExpr>,
    lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
) -> Vec<MergedRange> {
    let mut nodes = Vec::new();
    if contains_spread(value)
        && let Some(root @ TypeExpr::Record(_)) =
            annotation.and_then(|ty| resolve_simple(ty, &lookup))
    {
        intern(root, &lookup, &mut BTreeMap::new(), &mut nodes);
        prune(&mut nodes);
    }
    nodes
}

fn contains_spread(value: &Expr) -> bool {
    matches!(value, Expr::Record { fields, .. } if fields.iter().any(|field| match field {
        RecordFieldInit::Spread(_) => true,
        RecordFieldInit::Field { value, .. } => contains_spread(value),
    }))
}

fn intern<'a>(
    ty: &'a TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    indices: &mut BTreeMap<*const TypeExpr, usize>,
    nodes: &mut Vec<MergedRange>,
) -> Option<usize> {
    let ty = resolve_simple(ty, lookup)?;
    let key = std::ptr::from_ref(ty);
    if let Some(id) = indices.get(&key) {
        return Some(*id);
    }
    let id = nodes.len();
    if let Some((lo, hi)) = integer_endpoints(ty) {
        let detail = super::range_detail(ty)?;
        nodes.push(MergedRange::Integer { lo, hi, detail });
        indices.insert(key, id);
        return Some(id);
    }
    let TypeExpr::Record(fields) = ty else {
        return None;
    };
    indices.insert(key, id);
    nodes.push(MergedRange::Record(Vec::new()));
    let edges = fields
        .iter()
        .filter_map(|field| {
            Some(RangeField {
                name: field.name.clone(),
                allow_absent: field.optional || field.default.is_some(),
                optional: field.optional && field.projected.is_none(),
                target: intern(&field.ty, lookup, indices, nodes)?,
            })
        })
        .collect();
    nodes[id] = MergedRange::Record(edges);
    Some(id)
}

// Keep only edges that can reach an integer, including through recursive declarations.
fn prune(nodes: &mut Vec<MergedRange>) {
    let mut parents = vec![Vec::new(); nodes.len()];
    let mut live = vec![false; nodes.len()];
    let mut pending = Vec::new();
    for (id, node) in nodes.iter().enumerate() {
        match node {
            MergedRange::Integer { .. } => {
                live[id] = true;
                pending.push(id);
            }
            MergedRange::Record(fields) => {
                for field in fields {
                    parents[field.target].push(id);
                }
            }
        }
    }
    while let Some(id) = pending.pop() {
        for &parent in &parents[id] {
            if !std::mem::replace(&mut live[parent], true) {
                pending.push(parent);
            }
        }
    }
    if !live[0] {
        nodes.clear();
        return;
    }
    for node in nodes {
        if let MergedRange::Record(fields) = node {
            fields.retain(|field| live[field.target]);
        }
    }
}
