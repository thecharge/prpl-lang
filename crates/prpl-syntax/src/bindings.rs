//! Lexical bindings with the range declared on each storage location.

use crate::ast::TypeExpr;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

/// Values and their declared ranges for one lexical environment.
#[derive(Clone, Debug)]
pub struct Bindings<T> {
    values: BTreeMap<String, T>,
    limits: BTreeMap<String, Arc<TypeExpr>>,
}

impl<T> Default for Bindings<T> {
    fn default() -> Self {
        Self {
            values: BTreeMap::new(),
            limits: BTreeMap::new(),
        }
    }
}

impl<T> Deref for Bindings<T> {
    type Target = BTreeMap<String, T>;
    fn deref(&self) -> &Self::Target {
        &self.values
    }
}

impl<T> Bindings<T> {
    /// Bind a new name. Shadowing also replaces its declared range.
    pub fn insert(&mut self, name: String, value: T) {
        self.limits.remove(&name);
        self.values.insert(name, value);
    }

    /// Bind a value with the resolved annotation used to check later writes.
    pub fn insert_bounded(&mut self, name: String, value: T, limits: &TypeExpr) {
        self.limits.insert(name.clone(), Arc::new(limits.clone()));
        self.values.insert(name, value);
    }

    /// Read the range attached to this binding.
    pub fn limits(&self, name: &str) -> Option<&TypeExpr> {
        self.limits.get(name).map(AsRef::as_ref)
    }

    /// Update an existing value while keeping its declared range.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut T> {
        self.values.get_mut(name)
    }

    /// Capture an inner scope. Its bindings shadow names from outer scopes.
    pub fn overlay(&mut self, inner: Self) {
        for name in inner.values.keys() {
            self.limits.remove(name);
        }
        self.values.extend(inner.values);
        self.limits.extend(inner.limits);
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
