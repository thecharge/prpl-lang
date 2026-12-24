//! Read-only checks on complete values or the leaf about to be written.
//! No coercion, projection allocation or publication happens during a check.
use super::{limits, matches_entry};
use crate::eval::{Control, words};
use crate::value::{Value, VmFault};
use prpl_diag::{code, native};
use prpl_syntax::range_guard::{Field, Guard, MAX_DEPTH, Node};

pub(crate) fn check(
    guard: &Guard,
    value: &Value,
    path: &[Value],
    line: usize,
) -> Result<(), Control> {
    visit(guard.nodes(), guard.root(), value, path, 0)
        .map_err(|why| Control::Fault(VmFault::new(code::F005, line, why)))
}

fn visit<'a>(
    nodes: &'a [Node],
    id: usize,
    value: &Value,
    path: &[Value],
    depth: usize,
) -> Result<(), &'a str> {
    if depth >= MAX_DEPTH {
        return Err(native::RANGE_DEPTH);
    }
    let next = |node| visit(nodes, node, value, path, depth + 1);
    match &nodes[id] {
        Node::Any => Ok(()),
        Node::Depth => Err(native::RANGE_DEPTH),
        Node::Kind(_) | Node::Word(_) => scalar(&nodes[id], value, path),
        Node::Limits {
            base,
            lo,
            hi,
            message,
        } => {
            next(*base)?;
            // Replacing an existing item cannot change the length of its parent.
            if path.is_empty() && !limits::contains(value, lo.as_ref(), hi.as_ref()) {
                return Err(message);
            }
            Ok(())
        }
        Node::Optional(_) if path.is_empty() && matches!(value, Value::Null) => Ok(()),
        Node::Optional(child) | Node::Alias(child) => next(*child),
        Node::Items(item) => items(nodes, *item, value, path, depth + 1),
        Node::Fields(entries, index) => fields(nodes, entries, *index, value, path, depth + 1),
        Node::Union(branches) => branches
            .iter()
            .any(|branch| next(*branch).is_ok())
            .then_some(())
            .ok_or(native::NO_MATCHING_UNION_MEMBER),
    }
}

fn scalar(node: &Node, value: &Value, path: &[Value]) -> Result<(), &'static str> {
    match node {
        Node::Kind(k) if path.is_empty() && matches_entry(value, k) => Ok(()),
        Node::Word(format) if path.is_empty() && words::fits(value, *format) => Ok(()),
        Node::Word(_) => Err(native::INT_OUT_OF_RANGE),
        _ => Err(native::TYPED_VALUE),
    }
}

fn items<'a>(
    nodes: &'a [Node],
    child: usize,
    value: &Value,
    path: &[Value],
    depth: usize,
) -> Result<(), &'a str> {
    if let Some((key, rest)) = path.split_first() {
        if !matches!(key, Value::Int(_)) {
            return Err(native::INDEX_MUST_BE_INT);
        }
        return visit(nodes, child, value, rest, depth);
    }
    let check = |v: &Value| visit(nodes, child, v, &[], depth);
    match value {
        Value::List(xs) => xs.iter().try_for_each(check),
        Value::InputList(xs) => xs.iter().try_for_each(check),
        Value::FloatList(xs) => xs.iter().try_for_each(|&n| check(&Value::Float(n))),
        _ => Err(native::EXPECTED_LIST),
    }
}

fn fields<'a>(
    nodes: &'a [Node],
    entries: &[Field],
    index: Option<usize>,
    value: &Value,
    path: &[Value],
    depth: usize,
) -> Result<(), &'a str> {
    if let Some((key, rest)) = path.split_first() {
        let (Value::Text(name) | Value::JsonText(name)) = key else {
            return Err(native::INDEX_MUST_BE_TEXT);
        };
        let node = entries
            .iter()
            .find(|f| f.name == *name)
            .map(|f| f.node)
            .or(index);
        return node.map_or(Ok(()), |child| visit(nodes, child, value, rest, depth));
    }
    let Value::Record(map) = value else {
        return Err(native::EXPECTED_RECORD);
    };
    for field in entries {
        if let Some(v) = map.get(&field.name) {
            visit(nodes, field.node, v, &[], depth)?;
        } else if !field.may_omit {
            return Err(native::MISSING_REQUIRED_FIELD);
        }
    }
    if let Some(other) = index {
        for (key, v) in map {
            if !entries.iter().any(|f| f.name == *key) {
                visit(nodes, other, v, &[], depth)?;
            }
        }
    }
    Ok(())
}
