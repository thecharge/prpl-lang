//! Derived indexes must follow a single lexical binding through a capture.

use prpl_syntax::bindings::IndexedBindings;

type Env = IndexedBindings<i32, Vec<i32>>;

fn indexed(value: i32) -> Env {
    let mut env = Env::default();
    env.insert("s".into(), value);
    let (item, index) = env.indexed_mut("s").unwrap();
    index.push(*item);
    env
}

#[test]
fn ordinary_writes_and_shadowing_drop_the_old_index() {
    let mut env = indexed(1);
    let captured = env.clone();
    *env.get_mut("s").unwrap() = 2;
    assert_eq!(env.index("s"), None);
    assert_eq!(captured.index("s").unwrap(), &[1]);
    let (item, index) = env.indexed_mut("s").unwrap();
    assert!(index.is_empty());
    index.push(*item);
    assert_eq!(env.index("s").unwrap(), &[2]);
    env.insert_array("s".into(), 3, 1);
    assert_eq!(env.index("s"), None);
    assert_eq!(env.array_rank("s"), Some(1));
    env.indexed_mut("s").unwrap().1.push(3);
    env.insert("s".into(), 4);
    assert_eq!(env.index("s"), None);
    assert_eq!(env.array_rank("s"), None);
    assert!(env.indexed_mut("absent").is_none());
    assert!(env.index("absent").is_none());
}

#[test]
fn captured_indexes_are_replaced_only_for_names_in_the_inner_scope() {
    let mut outer = indexed(1);
    outer.insert("other".into(), 9);
    outer.indexed_mut("other").unwrap().1.push(9);
    outer.overlay(indexed(2));
    assert_eq!(outer["s"], 2);
    assert_eq!(outer.index("s").unwrap(), &[2]);
    let mut inner = Env::default();
    inner.insert("s".into(), 3);
    outer.overlay(inner);
    assert_eq!(outer["s"], 3);
    assert!(outer.index("s").is_none());
    assert_eq!(outer.index("other").unwrap(), &[9]);
}
