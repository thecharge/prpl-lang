//! Project constrained items through value-preserving list operations.
//! A transformed item only retains contracts on the parts it actually copies.

use super::{Guard, Node};
use crate::ast::{Block, Expr, ForKind, IndexItem, LambdaBody, Pattern, Stmt};

impl Guard {
    pub(super) fn index(&self, indices: &[IndexItem]) -> Option<Self> {
        match indices {
            [IndexItem::Single(Expr::Str { parts, .. })] => match parts.as_slice() {
                [crate::ast::StrPart::Literal(name)] => self.field(name),
                [] => self.field(""),
                _ => None,
            },
            [IndexItem::Single(_)] => self.iteration_item(),
            [IndexItem::Slice { .. }] => self.elements(),
            _ => None,
        }
    }

    /// Resolve a direct callback's item parameter. The element is the second
    /// argument in a reduction. Its first argument is the accumulator.
    pub fn callback_item(
        callee: &Expr,
        head: Option<&Expr>,
        args: &[(bool, Expr)],
        builtin: bool,
        from: impl Fn(&Expr) -> Option<Self>,
    ) -> Option<(usize, Self)> {
        let (source, f, input) = match (callee, head, args) {
            (Expr::Field { value, field, .. }, None, [(false, f)])
                if matches!(field.as_str(), "map" | "filter" | "some" | "every" | "find") =>
            {
                (value.as_ref(), f, 0)
            }
            (Expr::Field { value, field, .. }, None, [(false, _), (false, f)])
                if field == "reduce" =>
            {
                (value.as_ref(), f, 1)
            }
            (Expr::Ident { name, .. }, None, [(false, xs), (false, f)])
            | (Expr::Ident { name, .. }, Some(xs), [(false, f)])
                if builtin && matches!(name.as_str(), "map" | "filter") =>
            {
                (xs, f, 0)
            }
            _ => return None,
        };
        let Expr::Lambda { params, .. } = f else {
            return None;
        };
        if params.get(input)?.1.is_some() {
            return None;
        }
        Some((input, from(source)?.iteration_item()?))
    }

    pub(super) fn list_literal(
        items: &[(bool, Expr)],
        from: impl Fn(&Expr) -> Option<Self>,
    ) -> Option<Self> {
        let mut guards = items.iter().map(|(spread, value)| {
            let item = from(value)?;
            if *spread {
                item.iteration_item()
            } else {
                Some(item)
            }
        });
        let item = guards.next()??;
        if !guards.all(|g| g.as_ref() == Some(&item)) {
            return None;
        }
        item.list_of_copies()
    }

    pub(super) fn comprehension(
        kind: &ForKind,
        body: &Block,
        from: impl Fn(&Expr) -> Option<Self>,
    ) -> Option<Self> {
        let ForKind::Each {
            pat: Pattern::Ident(name),
            iter,
            ..
        } = kind
        else {
            return None;
        };
        let [Stmt::Yield { value, .. }] = body.stmts.as_slice() else {
            return None;
        };
        let item = from(iter)?.iteration_item()?;
        item.projection(name, value)?.list_of_copies()
    }

    pub(super) fn list_method(
        name: &str,
        source: &Expr,
        args: &[(bool, Expr)],
        from: impl Fn(&Expr) -> Option<Self>,
    ) -> Option<Self> {
        match name {
            "push" | "concat" => from(source)?.sequence(),
            "filter" => from(source)?.elements(),
            "map" => from(source)?.mapped(args),
            _ => None,
        }
    }

    fn mapped(&self, args: &[(bool, Expr)]) -> Option<Self> {
        let [
            (
                false,
                Expr::Lambda {
                    params,
                    body: LambdaBody::Expr(value),
                    ..
                },
            ),
        ] = args
        else {
            return None;
        };
        let [(Pattern::Ident(name), None)] = params.as_slice() else {
            return None;
        };
        self.iteration_item()?
            .projection(name, value)?
            .list_of_copies()
    }

    fn projection(&self, name: &str, value: &Expr) -> Option<Self> {
        match value {
            Expr::Ident { name: key, .. } if key == name => Some(self.clone()),
            Expr::Field { value, field, .. } => self.projection(name, value)?.field(field),
            Expr::Index { value, indices, .. } => self.projection(name, value)?.index(indices),
            _ => None,
        }
    }

    // List inference widens scalar literals. A copied record or nested
    // collection still carries the declarations of its fields or items.
    fn list_of_copies(&self) -> Option<Self> {
        if !matches!(self.unaliased(), Node::Fields(..) | Node::Items(_))
            && self.elements().is_none()
        {
            return None;
        }
        let mut nodes = self.nodes.to_vec();
        let root = nodes.len();
        nodes.push(Node::Items(self.root));
        Some(Self {
            nodes: nodes.into(),
            root,
        })
    }
}
