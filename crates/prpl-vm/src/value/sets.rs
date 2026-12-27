//! Membership keys for ordered sets. Results always iterate in list order.
use super::{Value, show_value};
use std::collections::HashSet;
use std::mem::{Discriminant, discriminant};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Int(i64),
    Unsigned(u64),
    Float(u64),
    Other(Discriminant<Value>, String),
}

impl Key {
    fn of(value: &Value) -> Self {
        match value {
            Value::Int(n) => Self::Int(*n),
            Value::Unsigned(n) => Self::Unsigned(*n),
            Value::Float(x) => Self::Float(super::float_key(*x)),
            _ => Self::Other(discriminant(value), show_value(value)),
        }
    }
}

/// A derived index for the unique items in a list. A hash hit must pass
/// full key equality, including the value kind and the complete text.
#[derive(Clone, Debug, Default)]
pub struct SetIndex(HashSet<Key>);

impl SetIndex {
    pub(crate) fn data_capacity(&self) -> usize {
        let text: usize = self
            .0
            .iter()
            .map(|key| match key {
                Key::Other(_, text) => text.capacity(),
                _ => 0,
            })
            .sum();
        self.0.capacity() * size_of::<Key>() + text
    }

    pub(crate) fn contains(&self, item: &Value) -> bool {
        self.0.contains(&Key::of(item))
    }

    pub(crate) fn insert(&mut self, item: &Value) -> bool {
        self.0.insert(Key::of(item))
    }

    pub(crate) fn add(&mut self, items: &mut Vec<Value>, item: Value) {
        if self.0.is_empty() {
            items.retain(|v| self.insert(v));
        }
        if self.insert(&item) {
            items.push(item);
        }
    }
}

pub(crate) fn contains(items: &[Value], item: &Value) -> bool {
    let key = Key::of(item);
    items.iter().any(|v| Key::of(v) == key)
}

pub(crate) fn unique(mut items: Vec<Value>, skip: Option<&Value>) -> Vec<Value> {
    let mut keys = SetIndex::default();
    if let Some(item) = skip {
        keys.insert(item);
    }
    items.retain(|v| keys.insert(v));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{BuildHasherDefault, Hasher};

    #[derive(Default)]
    struct Collision;

    impl Hasher for Collision {
        fn finish(&self) -> u64 {
            0
        }
        fn write(&mut self, _: &[u8]) {}
    }

    #[test]
    fn collisions_require_the_full_key_and_kind() {
        let mut keys = HashSet::with_hasher(BuildHasherDefault::<Collision>::default());
        let values = [
            Value::Int(1),
            Value::Unsigned(1),
            Value::Float(1.0),
            Value::Text("1".into()),
            Value::Text("1\0more".into()),
            Value::Bool(true),
            Value::Float(-0.0),
            Value::Float(f64::NAN),
        ];
        for v in &values {
            assert!(keys.insert(Key::of(v)));
        }
        for v in &values {
            assert!(!keys.insert(Key::of(v)));
        }
        assert!(!keys.insert(Key::of(&Value::Float(0.0))));
        assert!(!keys.insert(Key::of(&Value::Float(-f64::NAN))));
        assert_eq!(keys.len(), values.len());
    }

    #[test]
    fn numeric_keys_need_no_text_storage() {
        let mut keys = SetIndex::default();
        for value in [Value::Unsigned(u64::MAX), Value::Float(-0.25)] {
            assert!(keys.insert(&value));
            assert!(keys.contains(&value));
            assert_eq!(keys.data_capacity(), keys.0.capacity() * size_of::<Key>());
        }
        let numeric = keys.data_capacity();
        assert!(keys.insert(&Value::Text("abc".into())));
        assert!(keys.data_capacity() >= numeric + 3);
    }

    #[test]
    fn building_the_first_index_retains_first_occurrences() {
        let mut index = SetIndex::default();
        let mut items = vec![Value::Int(4), Value::Int(1), Value::Int(4)];
        index.add(&mut items, Value::Int(1));
        assert_eq!(items, [Value::Int(4), Value::Int(1)]);
        index.add(&mut items, Value::Int(0));
        assert_eq!(items, [Value::Int(4), Value::Int(1), Value::Int(0)]);
        assert!(index.contains(&Value::Int(0)));
        assert!(!index.contains(&Value::Text("0".into())));
    }
}
