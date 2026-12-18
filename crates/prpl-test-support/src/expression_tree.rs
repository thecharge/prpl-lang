//! Bounded integer AST generation, structural mutations and independent evaluation.

#[derive(Clone, Debug)]
enum Node {
    Literal(i64),
    Add(Box<Self>, Box<Self>),
    Subtract(Box<Self>, Box<Self>),
    Minimum(Box<Self>, Box<Self>),
    Magnitude(Box<Self>),
}

impl Node {
    fn grow(bytes: &mut impl Iterator<Item = u8>, depth: u8) -> Self {
        let tag = bytes.next().unwrap_or_default();
        if depth == 0 || tag.is_multiple_of(5) {
            return Self::Literal(i64::from(tag));
        }
        let mut child = || Box::new(Self::grow(bytes, depth - 1));
        match tag % 5 {
            1 => Self::Add(child(), child()),
            2 => Self::Subtract(child(), child()),
            3 => Self::Minimum(child(), child()),
            _ => Self::Magnitude(child()),
        }
    }

    fn mutate(&mut self, path: u8, replacement: Self) {
        if path == 0 {
            *self = replacement;
            return;
        }
        match self {
            Self::Literal(_) => *self = replacement,
            Self::Magnitude(inner) => inner.mutate(path >> 1, replacement),
            Self::Add(a, b) | Self::Subtract(a, b) | Self::Minimum(a, b) => {
                let child = if path & 1 == 0 { a } else { b };
                child.mutate(path >> 1, replacement);
            }
        }
    }

    fn evaluate(&self) -> i64 {
        match self {
            Self::Literal(n) => *n,
            Self::Add(a, b) => a.evaluate() + b.evaluate(),
            Self::Subtract(a, b) => a.evaluate() - b.evaluate(),
            Self::Minimum(a, b) => a.evaluate().min(b.evaluate()),
            Self::Magnitude(a) => a.evaluate().abs(),
        }
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Literal(n) => write!(f, "{n}"),
            Self::Add(a, b) => write!(f, "({a} + {b})"),
            Self::Subtract(a, b) => write!(f, "({a} - {b})"),
            Self::Minimum(a, b) => write!(f, "min([{a}, {b}])"),
            Self::Magnitude(a) => write!(f, "abs({a})"),
        }
    }
}

/// Replace one integer subtree while preserving type and bounded evaluation.
pub fn program(data: &[u8]) -> (String, String) {
    let mut bytes = data.iter().copied();
    let path = bytes.next().unwrap_or_default();
    let mut tree = Node::grow(&mut bytes, 4);
    tree.mutate(path, Node::grow(&mut bytes, 3));
    (format!("print({tree})\n"), format!("{}\n", tree.evaluate()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_preserves_sibling_and_operand_order() {
        let input = [1, 2, 10, 5, 1, 5, 20];
        let expected = ("print((10 - (5 + 20)))\n".to_owned(), "-15\n".to_owned());
        assert_eq!(program(&input), expected);
        assert_eq!(program(&input), expected);
    }
}

#[test]
fn depth_and_path_bits_select_only_the_requested_operand() {
    let bounded = Node::grow(&mut [3, 1, 2, 5, 10].into_iter(), 1);
    assert_eq!(bounded.to_string(), "min([1, 2])");
    let mut node = Node::grow(&mut [4, 1, 5, 10].into_iter(), 3);
    node.mutate(2, Node::Literal(7));
    assert_eq!(node.to_string(), "abs((5 + 7))");
    node.mutate(1, Node::Literal(9));
    assert_eq!(node.to_string(), "abs(9)");
}

#[test]
fn nested_left_branch_uses_the_second_path_bit() {
    let mut node = Node::grow(&mut [1, 2, 10, 5, 20].into_iter(), 3);
    node.mutate(2, Node::Literal(15));
    assert_eq!(node.to_string(), "((10 - 15) + 20)");
}
