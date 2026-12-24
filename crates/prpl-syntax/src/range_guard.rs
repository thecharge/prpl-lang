//! Shared, non-coercing guards for declared ranges. A node index can point
//! back to a named type. Checking a recursive field never expands its type.

mod project;
mod scalar;
mod sequences;
pub use scalar::Scalar;

use crate::ast::{Expr, LimitBound, Param, RecordFieldDecl, TypeArg, TypeDecl, TypeExpr};
use crate::bitwise::IntFormat;
use crate::record_contract::Entry;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Limit data traversal independently of the size of the type graph.
pub const MAX_DEPTH: usize = crate::parser::MAX_PARSE_DEPTH;

/// A resolved, immutable plan. Assignments and captures can share the nodes.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Guard {
    nodes: Arc<[Node]>,
    root: usize,
}

/// The index of each child is relative to the same plan.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Node {
    /// A type without a relevant representation constraint.
    Any,
    /// Never omit checks because a type was too deep to resolve.
    Depth,
    /// A scalar or literal used to distinguish alternatives.
    Kind(Entry),
    /// A fixed-width integer, including a target pointer width.
    Word(IntFormat),
    /// Inclusive numeric or length bounds, applied after checking the base.
    Limits {
        /// Base type.
        base: usize,
        /// Inclusive lower bound.
        lo: Option<LimitBound>,
        /// Inclusive upper bound.
        hi: Option<LimitBound>,
        /// Failure reported at a typed write.
        message: String,
    },
    /// A named edge to a previously compiled node.
    Alias(usize),
    /// A nullable value.
    Optional(usize),
    /// A sequence or one axis of an array.
    Items(usize),
    /// Named fields and an optional index signature.
    Fields(Vec<Field>, Option<usize>),
    /// Any one of the alternatives must match.
    Union(Vec<usize>),
}

/// A field may be absent only when optional or defaulted.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Field {
    /// Source name.
    pub name: String,
    /// Guard for this field.
    pub node: usize,
    /// A missing key is allowed.
    pub may_omit: bool,
}

impl Guard {
    /// Resolve aliases, generic arguments and container shapes once.
    pub fn compile<'a>(
        ty: &TypeExpr,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        if let TypeExpr::Named { path, args } = ty
            && let [name] = path.as_slice()
            && args.is_empty()
            && lookup(name).is_none()
            && IntFormat::named(name).is_none()
        {
            return None;
        }
        let mut builder = Builder {
            lookup,
            nodes: Vec::new(),
            names: BTreeMap::new(),
        };
        let root = builder.lower(ty, &Args::new(), 0);
        builder
            .nodes
            .iter()
            .any(|n| matches!(n, Node::Limits { .. } | Node::Word(_) | Node::Depth))
            .then(|| Self {
                nodes: builder.nodes.into(),
                root,
            })
    }

    /// A rest argument is a list of the annotated type. Optional parameters
    /// admit an omitted value even when their written type is required.
    pub fn parameter<'a>(p: &Param, lookup: impl Fn(&str) -> Option<&'a TypeDecl>) -> Option<Self> {
        if p.is_rest {
            Self::compile(&TypeExpr::List(Box::new(p.ty.clone())), lookup)
        } else if p.optional {
            Self::compile(&TypeExpr::Optional(Box::new(p.ty.clone())), lookup)
        } else {
            Self::compile(&p.ty, lookup)
        }
    }

    /// Keep a declared contract when copying a value or one of its members
    /// into a new inferred binding. An explicit annotation supersedes it.
    pub fn inherited<'a, 'b>(
        expr: &Expr,
        binding: impl Fn(&str) -> Option<&'a Self> + Copy,
        result: impl Fn(&str) -> Option<&'b crate::ast::RetType> + Copy,
        lookup: impl Fn(&str) -> Option<&'b TypeDecl> + Copy,
        builtin: impl Fn(&str) -> bool + Copy,
    ) -> Option<Self> {
        let from = |expr: &Expr| Self::inherited(expr, binding, result, lookup, builtin);
        let call = |callee: &Expr, head: Option<&Expr>, args: &[(bool, Expr)]| {
            Self::call_result(callee, head, args, from, result, lookup, builtin)
        };
        match expr {
            Expr::Ident { name, .. } => binding(name).cloned(),
            Expr::Field { value, field, .. } => from(value)?.field(field),
            Expr::Index { value, indices, .. } => from(value)?.index(indices),
            Expr::Call { callee, args, .. } => call(callee, None, args),
            Expr::Pipe { left, right, .. } => match right.as_ref() {
                Expr::Call { callee, args, .. } => call(callee, Some(left), args),
                callee => call(callee, Some(left), &[]),
            },
            Expr::Or { left, .. } => Self::handled_result(left, result, lookup),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => Self::common(from(then_expr), from(else_expr)),
            Expr::Record { fields, .. } => Self::merged(fields, from),
            Expr::List { items, .. } => Self::list_literal(items, from),
            Expr::For { kind, body, .. } => Self::comprehension(kind, body, from),
            _ => None,
        }
    }

    fn common(left: Option<Self>, right: Option<Self>) -> Option<Self> {
        let (first, second) = left.zip(right)?;
        (first == second).then_some(first)
    }

    fn call_result<'a>(
        callee: &Expr,
        head: Option<&Expr>,
        args: &[(bool, Expr)],
        from: impl Fn(&Expr) -> Option<Self>,
        result: impl Fn(&str) -> Option<&'a crate::ast::RetType>,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
        builtin: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        match callee {
            Expr::Field { value, field, .. } => Self::list_method(field, value, args, from),
            Expr::Ident { name, .. }
                if matches!(name.as_str(), "map" | "filter") && builtin(name) =>
            {
                let (source, tail) = match (head, args) {
                    (Some(xs), args) => (xs, args),
                    (None, [(false, xs), rest @ ..]) => (xs, rest),
                    _ => return None,
                };
                Self::list_method(name, source, tail, from)
            }
            Expr::Ident { name, .. } => {
                let ret = result(name)?;
                if ret.err_ty.is_some() {
                    return None;
                }
                Self::compile(&ret.ok_ty, lookup)
            }
            _ => None,
        }
    }

    /// Contract of the success value when a fallback supplies it.
    pub fn handled_result<'a>(
        left: &Expr,
        result: impl Fn(&str) -> Option<&'a crate::ast::RetType>,
        lookup: impl Fn(&str) -> Option<&'a TypeDecl>,
    ) -> Option<Self> {
        match left {
            Expr::As { ty, .. } => Self::compile(ty, lookup),
            Expr::Call { callee, .. } => {
                let Expr::Ident { name, .. } = callee.as_ref() else {
                    return None;
                };
                Self::compile(&result(name)?.ok_ty, lookup)
            }
            _ => None,
        }
    }

    /// Keep an outer length bound when a list method creates a fresh list.
    #[must_use]
    pub fn sequence(self) -> Option<Self> {
        let mut id = self.root;
        for _ in 0..MAX_DEPTH {
            match self.nodes[id] {
                Node::Alias(next) | Node::Limits { base: next, .. } => id = next,
                Node::Items(_) => return Some(self),
                _ => break,
            }
        }
        None
    }

    fn unaliased(&self) -> &Node {
        let mut id = self.root;
        for _ in 0..MAX_DEPTH {
            match self.nodes[id] {
                Node::Alias(next) => id = next,
                _ => break,
            }
        }
        &self.nodes[id]
    }

    /// A scalar word binding can also be validated by its word conversion.
    #[must_use]
    pub fn is_word(&self) -> bool {
        self.word().is_some()
    }

    /// The scalar integer contract after chasing aliases.
    #[must_use]
    pub fn word(&self) -> Option<IntFormat> {
        match self.unaliased() {
            Node::Word(format) => Some(*format),
            _ => None,
        }
    }

    fn field(&self, key: &str) -> Option<Self> {
        let Node::Fields(fields, other) = self.unaliased() else {
            return None;
        };
        let root = fields
            .iter()
            .find(|f| f.name == key)
            .map(|f| f.node)
            .or(*other)?;
        Some(Self {
            nodes: self.nodes.clone(),
            root,
        })
    }

    /// Bounds on the collection length do not apply to a single loop element.
    #[must_use]
    pub fn iteration_item(&self) -> Option<Self> {
        self.elements()?.item()
    }

    /// The plan of the unwrapped item when a push cannot affect length limits.
    #[must_use]
    pub fn item(&self) -> Option<Self> {
        let &Node::Items(root) = self.unaliased() else {
            return None;
        };
        Some(Self {
            nodes: self.nodes.clone(),
            root,
        })
    }

    /// Index used at the start of validation.
    #[must_use]
    pub const fn root(&self) -> usize {
        self.root
    }

    /// Stable node order for direct validation and native lowering.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Arg {
    Type(usize),
    Bound(LimitBound),
}
type Args = BTreeMap<String, Arg>;
struct Builder<F> {
    lookup: F,
    nodes: Vec<Node>,
    names: BTreeMap<String, Vec<(Args, usize)>>,
}

impl<'a, F: Fn(&str) -> Option<&'a TypeDecl>> Builder<F> {
    fn push(&mut self, node: Node) -> usize {
        let id = self.nodes.len();
        self.nodes.push(node);
        id
    }

    fn lower(&mut self, ty: &TypeExpr, args: &Args, depth: usize) -> usize {
        if depth >= MAX_DEPTH {
            return self.push(Node::Depth);
        }
        let next = depth + 1;
        let node = match ty {
            TypeExpr::Named { path, args: actual } => {
                return self.named(path, actual, args, next);
            }
            TypeExpr::Limits {
                base,
                lo,
                hi,
                message,
            } => {
                let base = self.lower(base, args, next);
                limits(base, lo.as_ref(), hi.as_ref(), message.as_deref(), args)
            }
            TypeExpr::Optional(inner) => Node::Optional(self.lower(inner, args, next)),
            TypeExpr::Check { base, .. } => return self.lower(base, args, next),
            TypeExpr::List(elem) => Node::Items(self.lower(elem, args, next)),
            TypeExpr::Array { elem, dims } => {
                let mut id = self.lower(elem, args, next);
                for _ in dims {
                    id = self.push(Node::Items(id));
                }
                return id;
            }
            TypeExpr::Record(fields) => self.fields(fields, None, args, next),
            TypeExpr::Indexed { fields, index } => {
                self.fields(fields, Some(&index.value), args, next)
            }
            TypeExpr::Union(items) => {
                Node::Union(items.iter().map(|t| self.lower(t, args, next)).collect())
            }
            TypeExpr::Literal(tag, _) => Node::Kind(Entry::Literal(tag.clone())),
            _ => Node::Any,
        };
        self.push(node)
    }

    fn fields(
        &mut self,
        fields: &[RecordFieldDecl],
        index: Option<&TypeExpr>,
        args: &Args,
        depth: usize,
    ) -> Node {
        let entries = fields
            .iter()
            .map(|f| {
                let child = self.lower(&f.ty, args, depth);
                Field {
                    name: f.name.clone(),
                    node: if f.optional {
                        self.push(Node::Optional(child))
                    } else {
                        child
                    },
                    may_omit: f.optional || f.default.is_some(),
                }
            })
            .collect();
        Node::Fields(entries, index.map(|t| self.lower(t, args, depth)))
    }

    fn named(&mut self, path: &[String], actual: &[TypeArg], args: &Args, depth: usize) -> usize {
        let [name] = path else {
            return self.push(Node::Any);
        };
        if let Some(Arg::Type(id)) = args.get(name) {
            return *id;
        }
        if let ("list" | "List", [TypeArg::Type(elem)]) = (name.as_str(), actual) {
            let item = self.lower(elem, args, depth);
            return self.push(Node::Items(item));
        }
        let Some(decl) = (self.lookup)(name) else {
            let node = IntFormat::named(name)
                .map(Node::Word)
                .or_else(|| Entry::primitive(name).map(Node::Kind))
                .unwrap_or(Node::Any);
            return self.push(node);
        };
        let params: Args = decl
            .tparams
            .iter()
            .zip(actual)
            .filter_map(|(p, t)| {
                let param = match t {
                    TypeArg::Type(ty) => Arg::Type(self.lower(ty, args, depth)),
                    TypeArg::Int(n) => Arg::Bound(LimitBound::Int(*n)),
                    TypeArg::Float(n) => Arg::Bound(LimitBound::Float(*n)),
                    _ => return None,
                };
                Some((p.name.clone(), param))
            })
            .collect();
        if let Some(entry) = self
            .names
            .get(name)
            .and_then(|v| v.iter().find(|(a, _)| a == &params))
        {
            return entry.1;
        }
        // Reserve the identity first so the recursive edge can reuse it.
        let id = self.push(Node::Depth);
        self.names
            .entry(name.clone())
            .or_default()
            .push((params.clone(), id));
        let body = self.lower(&decl.ty, &params, depth);
        if id != body {
            self.nodes[id] = Node::Alias(body);
        }
        id
    }
}

fn limits(
    base: usize,
    lo: Option<&LimitBound>,
    hi: Option<&LimitBound>,
    message: Option<&str>,
    args: &Args,
) -> Node {
    let bound = |v: &LimitBound| match v {
        LimitBound::Ident(name) => match args.get(name) {
            Some(Arg::Bound(b)) => Some(b.clone()),
            _ => None,
        },
        b => Some(b.clone()),
    };
    let (lo, hi) = (lo.and_then(bound), hi.and_then(bound));
    let label = |v: &LimitBound| match v {
        LimitBound::Int(n) => n.to_string(),
        LimitBound::Float(n) => n.to_string(),
        LimitBound::Ident(name) => name.clone(),
    };
    let message = message.map_or_else(
        || {
            prpl_diag::range::range_message(
                lo.as_ref().map(label).as_deref(),
                hi.as_ref().map(label).as_deref(),
            )
        },
        str::to_owned,
    );
    Node::Limits {
        base,
        lo,
        hi,
        message,
    }
}
