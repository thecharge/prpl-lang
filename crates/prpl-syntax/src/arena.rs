//! Contiguous Structure-of-Arrays (`SoA`) flat-arena AST with 32-bit handles (`46.4`).
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
//!
//! Eliminates pointer-chasing trees during traversal and enables content-addressed
//! structural hashing backed by [`ArtInterner`].

use crate::art::{ArtInterner, SymId};
use crate::ast::{BinOp, ElseBranch, Expr, Item, Pattern, Program, Stmt, StrPart, UnaryOp};

/// Compact 32-bit index into [`AstArena`].
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct NodeId(pub u32);

/// Compact 1-byte node discriminant for high L1 cache density.
#[repr(u8)]
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
#[allow(missing_docs)]
pub enum SoaNodeKind {
    IntLit = 0,
    FloatLit = 1,
    BoolLit = 2,
    NullLit = 3,
    TextLit = 4,
    Ident = 5,
    Unary = 6,
    Binary = 7,
    Call = 8,
    Index = 9,
    Field = 10,
    List = 11,
    Let = 12,
    Return = 13,
    If = 14,
    FnDecl = 15,
    Other = 16,
}

/// Structure-of-Arrays flat arena storing AST nodes in contiguous `Vec`s.
#[derive(Default)]
pub struct AstArena {
    /// Node discriminants (1 byte each).
    pub kinds: Vec<SoaNodeKind>,
    /// Left operand, [`SymId`], or start index in `extra`.
    pub lhs: Vec<u32>,
    /// Right operand, operator tag, or child count in `extra`.
    pub rhs: Vec<u32>,
    /// Packed `(line: u32, aux: u32)` source metadata.
    pub spans: Vec<u64>,
    /// Variable-arity child handle pool.
    pub extra: Vec<u32>,
    /// Interned identifier/literal table.
    pub symbols: ArtInterner,
    /// Top-level item roots.
    pub roots: Vec<NodeId>,
}

impl AstArena {
    /// Lower a parsed [`Program`] into a contiguous `SoA` arena.
    #[must_use]
    pub fn from_program(program: &Program) -> Self {
        let mut arena = Self::default();
        for item in &program.items {
            let id = arena.lower_item(item);
            arena.roots.push(id);
        }
        arena
    }

    /// Number of nodes stored in the arena.
    #[must_use]
    pub fn len(&self) -> usize {
        self.kinds.len()
    }

    /// True when the arena holds no nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// Push one flat node and return its 32-bit [`NodeId`].
    pub fn push(&mut self, kind: SoaNodeKind, lhs: u32, rhs: u32, line: u32) -> NodeId {
        let id = NodeId(self.kinds.len() as u32);
        self.kinds.push(kind);
        self.lhs.push(lhs);
        self.rhs.push(rhs);
        self.spans.push(u64::from(line) << 32);
        id
    }

    /// Intern a symbol into the arena's ART table.
    pub fn intern(&mut self, name: &str) -> SymId {
        self.symbols.intern(name)
    }

    /// Compute a deterministic 64-bit FNV-1a content hash for a node.
    #[must_use]
    pub fn node_hash(&self, id: NodeId) -> u64 {
        let idx = id.0 as usize;
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for byte in [
            self.kinds[idx] as u8,
            (self.lhs[idx] & 0xFF) as u8,
            ((self.lhs[idx] >> 8) & 0xFF) as u8,
            (self.rhs[idx] & 0xFF) as u8,
            ((self.rhs[idx] >> 8) & 0xFF) as u8,
        ] {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        h
    }

    fn push_extra(&mut self, children: &[NodeId]) -> (u32, u32) {
        let start = self.extra.len() as u32;
        for &c in children {
            self.extra.push(c.0);
        }
        (start, children.len() as u32)
    }

    fn lower_item(&mut self, item: &Item) -> NodeId {
        match item {
            Item::FnDecl(fd) => {
                let sym = self.symbols.intern(&fd.name);
                let stmts: Vec<NodeId> = fd.body.stmts.iter().map(|s| self.lower_stmt(s)).collect();
                let (start, _) = self.push_extra(&stmts);
                self.push(SoaNodeKind::FnDecl, sym.0, start, fd.line as u32)
            }
            Item::Export { item: inner, .. } => self.lower_item(inner),
            Item::Stmt(stmt) => self.lower_stmt(stmt),
            _ => self.push(SoaNodeKind::Other, 0, 0, 0),
        }
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> NodeId {
        match stmt {
            Stmt::Let {
                pat, value, line, ..
            } => {
                let sym = match pat {
                    Pattern::Ident(name) => self.symbols.intern(name),
                    _ => self.symbols.intern("_"),
                };
                let val = self.lower_expr(value);
                self.push(SoaNodeKind::Let, sym.0, val.0, *line as u32)
            }
            Stmt::Return { value, line } => {
                let val = value.as_ref().map_or(u32::MAX, |e| self.lower_expr(e).0);
                self.push(SoaNodeKind::Return, val, 0, *line as u32)
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                line,
            } => {
                let c = self.lower_expr(cond);
                let mut kids = vec![c];
                kids.extend(then_block.stmts.iter().map(|s| self.lower_stmt(s)));
                if let Some(eb) = else_branch {
                    self.lower_else(eb, &mut kids);
                }
                let (start, count) = self.push_extra(&kids);
                self.push(SoaNodeKind::If, start, count, *line as u32)
            }
            Stmt::Expr { expr, .. } => self.lower_expr(expr),
            _ => self.push(SoaNodeKind::Other, 0, 0, 0),
        }
    }

    fn lower_else(&mut self, eb: &ElseBranch, kids: &mut Vec<NodeId>) {
        match eb {
            ElseBranch::Block(block) => {
                kids.extend(block.stmts.iter().map(|s| self.lower_stmt(s)));
            }
            ElseBranch::ElseIf(stmt) => {
                kids.push(self.lower_stmt(stmt));
            }
        }
    }

    fn lower_expr(&mut self, expr: &Expr) -> NodeId {
        match expr {
            Expr::Int { value, .. } => {
                self.push(SoaNodeKind::IntLit, *value as u32, (*value >> 32) as u32, 0)
            }
            Expr::WideInt { limbs, .. } => self.push(
                SoaNodeKind::IntLit,
                limbs[0] as u32,
                (limbs[0] >> 32) as u32,
                0,
            ),
            Expr::Float { value, .. } => {
                let bits = value.to_bits();
                self.push(SoaNodeKind::FloatLit, bits as u32, (bits >> 32) as u32, 0)
            }
            Expr::Bool { value, .. } => self.push(SoaNodeKind::BoolLit, u32::from(*value), 0, 0),
            Expr::Null { .. } => self.push(SoaNodeKind::NullLit, 0, 0, 0),
            Expr::Str { parts, .. } => {
                let text = match parts.as_slice() {
                    [StrPart::Literal(s)] => s.as_str(),
                    _ => "",
                };
                let sym = self.symbols.intern(text);
                self.push(SoaNodeKind::TextLit, sym.0, 0, 0)
            }
            Expr::Ident { name, .. } => {
                let sym = self.symbols.intern(name);
                self.push(SoaNodeKind::Ident, sym.0, 0, 0)
            }
            Expr::Unary { op, expr, .. } => {
                let inner = self.lower_expr(expr);
                self.push(SoaNodeKind::Unary, inner.0, unary_tag(*op), 0)
            }
            Expr::Binary {
                op, left, right, ..
            } => {
                let l = self.lower_expr(left);
                let r = self.lower_expr(right);
                let (start, _) = self.push_extra(&[l, r]);
                self.push(SoaNodeKind::Binary, start, binop_tag(*op), 0)
            }
            Expr::Call { callee, args, .. } => {
                let c = self.lower_expr(callee);
                let mut kids = Vec::with_capacity(args.len() + 1);
                kids.push(c);
                kids.extend(args.iter().map(|(_, a)| self.lower_expr(a)));
                let (start, count) = self.push_extra(&kids);
                self.push(SoaNodeKind::Call, start, count, 0)
            }
            Expr::List { items, .. } => {
                let kids: Vec<NodeId> = items.iter().map(|(_, e)| self.lower_expr(e)).collect();
                let (start, count) = self.push_extra(&kids);
                self.push(SoaNodeKind::List, start, count, 0)
            }
            _ => self.push(SoaNodeKind::Other, 0, 0, 0),
        }
    }
}

const fn unary_tag(op: UnaryOp) -> u32 {
    match op {
        UnaryOp::Neg => 0,
        UnaryOp::Not => 1,
        UnaryOp::Complement => 2,
    }
}

const fn binop_tag(op: BinOp) -> u32 {
    match op {
        BinOp::Add => 0,
        BinOp::Sub => 1,
        BinOp::Mul => 2,
        BinOp::Div => 3,
        BinOp::Rem => 4,
        BinOp::Eq => 5,
        BinOp::Ne => 6,
        BinOp::Lt => 7,
        BinOp::Le => 8,
        BinOp::Gt => 9,
        BinOp::Ge => 10,
        BinOp::And => 11,
        BinOp::Or => 12,
        _ => 13,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn soa_arena_lowers_and_interns_prpl_program() {
        let src = "fn square(x: int): int {\n    return x * x\n}\nlet y = square(7)\n";
        let out = parse(src, "arena.prpl");
        assert!(out.diags.is_empty());
        let arena = AstArena::from_program(&out.program);
        assert_eq!(arena.roots.len(), 2);
        assert!(arena.len() >= 6);
        assert_eq!(
            arena
                .symbols
                .get("square")
                .map(|s| arena.symbols.resolve(s)),
            Some("square")
        );
        assert_eq!(
            arena.symbols.get("x").map(|s| arena.symbols.resolve(s)),
            Some("x")
        );
        assert_ne!(arena.node_hash(arena.roots[0]), 0);
    }
}
