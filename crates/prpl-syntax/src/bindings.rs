//! Lexical bindings with the range declared on each storage location.

use crate::ast::{FnDecl, ListPatItem, Pattern, RecPatField, TypeDecl, TypeExpr};
use crate::bitwise::{IntFormat, Projection};
use crate::range_guard::Guard;
use crate::record_contract::RecordContract;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

/// Collect bound names in source order, preserving duplicates and skipping discards.
pub fn collect_pattern_names(pat: &Pattern, out: &mut Vec<String>) {
    match pat {
        Pattern::Ident(n) if n != "_" => out.push(n.clone()),
        Pattern::Ident(_) => {}
        Pattern::List(items) => {
            for item in items {
                match item {
                    ListPatItem::Rest(name) if name != "_" => out.push(name.clone()),
                    ListPatItem::Rest(_) => {}
                    ListPatItem::Item { pat, .. } => collect_pattern_names(pat, out),
                }
            }
        }
        Pattern::Record(fields) => {
            for field in fields {
                match field {
                    RecPatField::Rest(name) if name != "_" => out.push(name.clone()),
                    RecPatField::Rest(_) => {}
                    RecPatField::Field { pat, .. } => collect_pattern_names(pat, out),
                }
            }
        }
    }
}

impl FnDecl {
    /// Whether this declaration can bind this number of positional arguments.
    #[must_use]
    pub fn accepts_count(&self, count: usize) -> bool {
        let required = self
            .params
            .iter()
            .filter(|p| p.default.is_none() && !p.optional && !p.is_rest)
            .count();
        count >= required
            && (count <= self.params.len() || self.params.last().is_some_and(|p| p.is_rest))
    }
}

#[derive(Clone, Debug)]
enum Constraint {
    Bits(IntFormat),
    Fields(Arc<BTreeMap<String, IntFormat>>),
    Elements(Option<usize>, IntFormat),
    Array(usize),
    Bounds(Arc<TypeExpr>),
    Record(Arc<RecordContract>),
}

/// Values and declared constraints without an optional index.
pub type Bindings<T> = IndexedBindings<T, ()>;

/// Lexical bindings with an optional derived index per name. The index lives
/// exactly as long as that binding and is invalidated on every ordinary write.
#[derive(Clone, Debug)]
pub struct IndexedBindings<T, I> {
    indexes: BTreeMap<String, I>,
    values: BTreeMap<String, T>,
    constraints: BTreeMap<String, Constraint>,
    guards: BTreeMap<String, Guard>,
}

impl<T, I> Default for IndexedBindings<T, I> {
    fn default() -> Self {
        Self {
            indexes: BTreeMap::new(),
            values: BTreeMap::new(),
            constraints: BTreeMap::new(),
            guards: BTreeMap::new(),
        }
    }
}

impl<T, I> Deref for IndexedBindings<T, I> {
    type Target = BTreeMap<String, T>;
    fn deref(&self) -> &Self::Target {
        &self.values
    }
}

impl<T, I> IndexedBindings<T, I> {
    /// Bind a new name. Shadowing also replaces its declared range.
    pub fn insert(&mut self, name: String, value: T) {
        self.constraints.remove(&name);
        self.guards.remove(&name);
        self.indexes.remove(&name);
        self.values.insert(name, value);
    }

    /// Attach the write contract after inserting a new lexical binding.
    pub fn set_guard(&mut self, name: &str, guard: Guard) {
        if self.values.contains_key(name) {
            self.guards.insert(name.to_owned(), guard);
        }
    }

    /// The contract remains in force when the stored value changes.
    #[must_use]
    pub fn guard(&self, name: &str) -> Option<&Guard> {
        self.guards.get(name)
    }

    /// Copy the visible binding with its declared contract. Mutable indexes
    /// are rebuilt lazily on the captured value.
    pub fn capture(&mut self, from: &Self, name: &str) -> bool
    where
        T: Clone,
    {
        let Some(value) = from.get(name) else {
            return false;
        };
        self.insert(name.to_owned(), value.clone());
        if let Some(constraint) = from.constraints.get(name) {
            self.constraints.insert(name.to_owned(), constraint.clone());
        }
        if let Some(guard) = from.guard(name) {
            self.set_guard(name, guard.clone());
        }
        true
    }

    /// Retain the resolved record constraints across updates and captures.
    pub fn insert_record(&mut self, name: String, value: T, contract: Arc<RecordContract>) {
        self.constraints
            .insert(name.clone(), Constraint::Record(contract));
        self.guards.remove(&name);
        self.indexes.remove(&name);
        self.values.insert(name, value);
    }

    /// Get the declaration associated with the current storage location.
    pub fn record(&self, name: &str) -> Option<&Arc<RecordContract>> {
        match self.constraints.get(name)? {
            Constraint::Record(contract) => Some(contract),
            _ => None,
        }
    }

    /// Bind a value with the resolved annotation used to check later writes.
    pub fn insert_bounded(&mut self, name: String, value: T, limits: &TypeExpr) {
        self.constraints
            .insert(name.clone(), Constraint::Bounds(Arc::new(limits.clone())));
        self.guards.remove(&name);
        self.indexes.remove(&name);
        self.values.insert(name, value);
    }

    /// Read the range attached to this binding.
    pub fn limits(&self, name: &str) -> Option<&TypeExpr> {
        match self.constraints.get(name)? {
            Constraint::Bounds(ty) => Some(ty),
            _ => None,
        }
    }

    /// Retain the rank even when a leading zero extent hides inner axes.
    pub fn insert_array(&mut self, name: String, value: T, rank: usize) {
        self.constraints
            .insert(name.clone(), Constraint::Array(rank));
        self.guards.remove(&name);
        self.indexes.remove(&name);
        self.values.insert(name, value);
    }

    /// Explicit array axes, independent of the list used for storage.
    pub fn array_rank(&self, name: &str) -> Option<usize> {
        match self.constraints.get(name)? {
            Constraint::Array(rank) => Some(*rank),
            Constraint::Elements(rank, _) => *rank,
            _ => None,
        }
    }

    /// Keep a declared integer width on this binding through captures and assignments.
    pub fn insert_narrow(&mut self, name: String, value: T, bits: IntFormat) {
        self.constraints
            .insert(name.clone(), Constraint::Bits(bits));
        self.guards.remove(&name);
        self.indexes.remove(&name);
        self.values.insert(name, value);
    }

    /// Remember only fields and elements with a fixed-width scalar annotation.
    pub fn container_bits<'a>(
        &mut self,
        name: &str,
        annotation: &'a TypeExpr,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) {
        if !matches!(
            self.constraints.get(name),
            None | Some(Constraint::Array(_))
        ) {
            return;
        }
        let Some(ty) = crate::aliases::resolve_simple(annotation, &lookup) else {
            return;
        };
        let bits = match ty {
            TypeExpr::List(elem) => {
                IntFormat::declared(elem, lookup).map(|w| Constraint::Elements(None, w))
            }
            TypeExpr::Array { elem, dims } => {
                IntFormat::declared(elem, lookup).map(|w| Constraint::Elements(Some(dims.len()), w))
            }
            TypeExpr::Record(fields) => {
                let widths: BTreeMap<_, _> = fields
                    .iter()
                    .filter_map(|field| {
                        let width = IntFormat::declared(&field.ty, &lookup)?;
                        Some((field.name.clone(), width))
                    })
                    .collect();
                (!widths.is_empty()).then(|| Constraint::Fields(Arc::new(widths)))
            }
            _ => None,
        };
        if let Some(bits) = bits {
            self.constraints.insert(name.to_owned(), bits);
        }
    }

    /// Return the fixed-width pattern at the selected location.
    pub fn narrow(&self, name: &str, place: Projection<'_>) -> Option<IntFormat> {
        match (self.constraints.get(name)?, place) {
            (Constraint::Bits(bits), Projection::Value) => Some(*bits),
            (Constraint::Bounds(ty), Projection::Value) => IntFormat::declared(ty, |_| None),
            (Constraint::Fields(widths), Projection::Field(key)) => widths.get(key).copied(),
            (Constraint::Elements(rank, bits), Projection::Element(n))
                if n == rank.unwrap_or(1) =>
            {
                Some(*bits)
            }
            _ => None,
        }
    }

    /// Update an existing value while keeping its declared range.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut T> {
        self.indexes.remove(name);
        self.values.get_mut(name)
    }

    /// Borrow an existing derived index without constructing one.
    #[must_use]
    pub fn index(&self, name: &str) -> Option<&I> {
        self.indexes.get(name)
    }

    /// Mutate a value and its index together. A fresh index starts empty.
    pub fn indexed_mut(&mut self, name: &str) -> Option<(&mut T, &mut I)>
    where
        I: Default,
    {
        let value = self.values.get_mut(name)?;
        let index = self.indexes.entry(name.to_owned()).or_default();
        Some((value, index))
    }

    /// Capture an inner scope. Its bindings shadow names from outer scopes.
    pub fn overlay(&mut self, inner: Self) {
        for name in inner.values.keys() {
            self.indexes.remove(name);
            self.constraints.remove(name);
            self.guards.remove(name);
        }
        self.guards.extend(inner.guards);
        self.indexes.extend(inner.indexes);
        self.values.extend(inner.values);
        self.constraints.extend(inner.constraints);
    }

    /// Export the final values for debugger inspection.
    pub fn into_values(self) -> BTreeMap<String, T> {
        self.values
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Item;

    #[test]
    fn updating_and_capturing_bindings_preserves_only_visible_limits() {
        let parsed = crate::parse("type Port = int(1, 65535)", "bindings.prpl");
        let Item::TypeDecl(decl) = &parsed.program.items[0] else {
            panic!("expected Port");
        };
        let mut outer = Bindings::default();
        outer.insert_bounded("port".into(), 1, &decl.ty);
        outer.insert_bounded("other".into(), 2, &decl.ty);
        *outer.get_mut("port").unwrap() = 3;
        assert_eq!(outer.limits("port"), Some(&decl.ty));
        let mut inner = Bindings::default();
        inner.insert("port".into(), 0);
        inner.insert_bounded("local".into(), 4, &decl.ty);
        let mut captured = outer.clone();
        captured.overlay(inner);
        assert!(captured.limits("port").is_none());
        assert_eq!(captured.limits("other"), Some(&decl.ty));
        assert_eq!(captured.limits("local"), Some(&decl.ty));
        assert_eq!(captured.into_values()["port"], 0);
        assert_eq!(outer["port"], 3);
    }
}
