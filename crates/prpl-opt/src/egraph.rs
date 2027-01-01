//! Content-addressed E-Graph equality saturation engine (`46.9`).
#![allow(
    clippy::cast_possible_truncation,
    clippy::needless_pass_by_value,
    clippy::useless_conversion
)]
//!
//! Eliminates optimizer phase-ordering problems by saturating algebraic, bitwise,
//! and strength-reduction rewrite rules simultaneously in a hash-consed e-graph
//! and extracting the minimum hardware-cycle expression.

use prpl_pir::PirExpr;
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};

/// Compact 32-bit e-class identifier.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct EClassId(pub u32);

/// Canonical e-node stored in the hash-consed e-graph.
#[derive(Debug, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum ENode {
    /// 64-bit integer constant.
    Int(i64),
    /// Named integer variable.
    Var(String),
    /// Unary negation (`-a`).
    Neg(EClassId),
    /// Addition (`a + b`).
    Add(EClassId, EClassId),
    /// Subtraction (`a - b`).
    Sub(EClassId, EClassId),
    /// Multiplication (`a * b`).
    Mul(EClassId, EClassId),
    /// Signed remainder (`a % b`).
    Rem(EClassId, EClassId),
    /// Bitwise XOR (`a ^ b`).
    BitXor(EClassId, EClassId),
    /// Bitwise AND (`a & b`).
    BitAnd(EClassId, EClassId),
    /// Bitwise OR (`a | b`).
    BitOr(EClassId, EClassId),
    /// Left shift (`a << b`).
    Shl(EClassId, EClassId),
}

impl ENode {
    fn map_children(&self, mut f: impl FnMut(EClassId) -> EClassId) -> Self {
        match self {
            Self::Int(n) => Self::Int(*n),
            Self::Var(s) => Self::Var(s.clone()),
            Self::Neg(a) => Self::Neg(f(*a)),
            Self::Add(a, b) => Self::Add(f(*a), f(*b)),
            Self::Sub(a, b) => Self::Sub(f(*a), f(*b)),
            Self::Mul(a, b) => Self::Mul(f(*a), f(*b)),
            Self::Rem(a, b) => Self::Rem(f(*a), f(*b)),
            Self::BitXor(a, b) => Self::BitXor(f(*a), f(*b)),
            Self::BitAnd(a, b) => Self::BitAnd(f(*a), f(*b)),
            Self::BitOr(a, b) => Self::BitOr(f(*a), f(*b)),
            Self::Shl(a, b) => Self::Shl(f(*a), f(*b)),
        }
    }

    /// Estimated bare-metal hardware cycle latency for cost-model extraction.
    #[must_use]
    pub const fn cycle_cost(&self) -> u32 {
        match self {
            Self::Int(_) | Self::Var(_) => 0,
            Self::Neg(_)
            | Self::Add(_, _)
            | Self::Sub(_, _)
            | Self::BitXor(_, _)
            | Self::BitAnd(_, _)
            | Self::BitOr(_, _)
            | Self::Shl(_, _) => 1,
            Self::Mul(_, _) => 3,
            Self::Rem(_, _) => 4,
        }
    }
}

/// Hash-consed E-Graph with union-find, congruence closure, and checked-arithmetic guards.
#[derive(Default)]
pub struct EGraph {
    parents: Vec<EClassId>,
    classes: BTreeMap<EClassId, Vec<ENode>>,
    memo: BTreeMap<ENode, EClassId>,
    worklist: Vec<EClassId>,
    /// Proven inclusive integer ranges `(min, max)` per variable for checked-arithmetic guards.
    var_ranges: BTreeMap<String, (i64, i64)>,
}

impl EGraph {
    /// Create an empty e-graph with no proven variable bounds (fail-closed).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an empty e-graph seeded with proven inclusive `(min, max)` ranges per variable.
    #[must_use]
    pub fn with_var_ranges(var_ranges: BTreeMap<String, (i64, i64)>) -> Self {
        Self {
            var_ranges,
            ..Self::default()
        }
    }

    /// Find the canonical representative of `id` with path compression.
    pub fn find(&mut self, mut id: EClassId) -> EClassId {
        while self.parents[id.0 as usize] != id {
            let parent = self.parents[id.0 as usize];
            let grand = self.parents[parent.0 as usize];
            self.parents[id.0 as usize] = grand;
            id = grand;
        }
        id
    }

    /// Insert a canonicalized e-node into the hash-cons table.
    pub fn add(&mut self, node: ENode) -> EClassId {
        let canon = node.map_children(|c| self.find(c));
        if let Some(&existing) = self.memo.get(&canon) {
            return self.find(existing);
        }
        let id = EClassId(self.parents.len() as u32);
        self.parents.push(id);
        self.memo.insert(canon.clone(), id);
        self.classes.insert(id, vec![canon]);
        id
    }

    /// Merge two e-classes and record for congruence closure.
    pub fn union(&mut self, a: EClassId, b: EClassId) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return false;
        }
        let (keep, drop_id) = if ra.0 < rb.0 { (ra, rb) } else { (rb, ra) };
        self.parents[drop_id.0 as usize] = keep;
        if let Some(nodes) = self.classes.remove(&drop_id) {
            self.classes.entry(keep).or_default().extend(nodes);
        }
        self.worklist.push(keep);
        true
    }

    /// Restore hash-consing and congruence invariants after unions.
    pub fn rebuild(&mut self) {
        while !self.worklist.is_empty() {
            self.worklist.clear();
            let mut new_memo: BTreeMap<ENode, EClassId> = BTreeMap::new();
            let mut pending_unions = Vec::new();
            let class_ids: Vec<EClassId> = self.classes.keys().copied().collect();
            for cid in class_ids {
                let root = self.find(cid);
                let Some(nodes) = self.classes.remove(&cid) else {
                    continue;
                };
                let mut dedup = BTreeSet::new();
                for n in nodes {
                    let cn = n.map_children(|c| self.find(c));
                    if let Some(&prev) = new_memo.get(&cn) {
                        if self.find(prev) != root {
                            pending_unions.push((prev, root));
                        }
                    } else {
                        new_memo.insert(cn.clone(), root);
                    }
                    dedup.insert(cn);
                }
                self.classes
                    .entry(root)
                    .or_default()
                    .extend(dedup.into_iter());
            }
            self.memo = new_memo;
            for (a, b) in pending_unions {
                self.union(a, b);
            }
        }
    }

    /// Run equality saturation up to `max_iters` rounds or until fixed point.
    pub fn saturate(&mut self, max_iters: usize) -> usize {
        for iter in 0..max_iters {
            let rewrites = self.collect_rewrites();
            if rewrites.is_empty() {
                return iter;
            }
            let mut changed = false;
            for (class_id, new_node) in rewrites {
                let added = self.add(new_node);
                if self.union(class_id, added) {
                    changed = true;
                }
            }
            self.rebuild();
            if !changed {
                return iter + 1;
            }
        }
        max_iters
    }

    fn class_const(&self, id: EClassId) -> Option<i64> {
        self.classes.get(&id)?.iter().find_map(|n| match n {
            ENode::Int(v) => Some(*v),
            _ => None,
        })
    }

    fn collect_rewrites(&self) -> Vec<(EClassId, ENode)> {
        let mut out = Vec::new();
        for (&cid, nodes) in &self.classes {
            for node in nodes {
                self.rewrite_node(cid, node, &mut out);
            }
        }
        out
    }

    fn rewrite_node(&self, cid: EClassId, node: &ENode, out: &mut Vec<(EClassId, ENode)>) {
        match *node {
            ENode::Add(a, b) => self.rewrite_add(cid, a, b, out),
            ENode::Sub(a, b) => self.rewrite_sub(cid, a, b, out),
            ENode::Mul(a, b) => self.rewrite_mul(cid, a, b, out),
            ENode::Rem(a, b) => self.rewrite_rem(cid, a, b, out),
            ENode::BitXor(a, b) => self.rewrite_xor(cid, a, b, out),
            ENode::BitAnd(a, b) | ENode::BitOr(a, b) if a == b => {
                self.copy_class_into(cid, a, out);
            }
            ENode::Neg(a) => self.rewrite_neg(cid, a, out),
            ENode::Int(_)
            | ENode::Var(_)
            | ENode::BitAnd(_, _)
            | ENode::BitOr(_, _)
            | ENode::Shl(_, _) => {}
        }
    }

    fn rewrite_add(
        &self,
        cid: EClassId,
        a: EClassId,
        b: EClassId,
        out: &mut Vec<(EClassId, ENode)>,
    ) {
        if self.class_const(b) == Some(0) {
            self.copy_class_into(cid, a, out);
        } else if self.class_const(a) == Some(0) {
            self.copy_class_into(cid, b, out);
        } else if let (Some(x), Some(y)) = (self.class_const(a), self.class_const(b))
            && let Some(sum) = x.checked_add(y)
        {
            out.push((cid, ENode::Int(sum)));
        } else if a != b {
            out.push((cid, ENode::Add(b, a)));
        }
    }

    fn rewrite_sub(
        &self,
        cid: EClassId,
        a: EClassId,
        b: EClassId,
        out: &mut Vec<(EClassId, ENode)>,
    ) {
        // S10 guard: `(e) - (e) -> 0` is only sound when `e` cannot trap on overflow.
        if a == b && self.is_proven_trap_free(a) {
            out.push((cid, ENode::Int(0)));
        } else if self.class_const(b) == Some(0) {
            self.copy_class_into(cid, a, out);
        } else if let (Some(x), Some(y)) = (self.class_const(a), self.class_const(b))
            && let Some(diff) = x.checked_sub(y)
        {
            out.push((cid, ENode::Int(diff)));
        }
    }

    fn rewrite_xor(
        &self,
        cid: EClassId,
        a: EClassId,
        b: EClassId,
        out: &mut Vec<(EClassId, ENode)>,
    ) {
        if a == b && self.is_proven_trap_free(a) {
            out.push((cid, ENode::Int(0)));
        } else if self.class_const(b) == Some(0) {
            self.copy_class_into(cid, a, out);
        }
    }

    fn rewrite_neg(&self, cid: EClassId, a: EClassId, out: &mut Vec<(EClassId, ENode)>) {
        if let Some(v) = self.class_const(a)
            && let Some(neg) = v.checked_neg()
        {
            out.push((cid, ENode::Int(neg)));
        }
        if let Some(nodes) = self.classes.get(&a) {
            for inner in nodes {
                // S08 guard: `-(-x) -> x` is only sound when `x != i64::MIN`.
                if let ENode::Neg(x) = *inner
                    && self.is_proven_not_min(x)
                {
                    self.copy_class_into(cid, x, out);
                }
            }
        }
    }

    fn rewrite_rem(
        &self,
        cid: EClassId,
        a: EClassId,
        b: EClassId,
        out: &mut Vec<(EClassId, ENode)>,
    ) {
        if let (Some(x), Some(y)) = (self.class_const(a), self.class_const(b))
            && y != 0
            && let Some(rem) = x.checked_rem(y)
        {
            out.push((cid, ENode::Int(rem)));
            return;
        }
        // S07 guard: `a % 2^k -> bits.and(a, 2^k - 1)` is only sound when `a >= 0`.
        if let Some(m) = self.class_const(b)
            && m > 0
            && (m & (m - 1)) == 0
            && self.is_proven_nonnegative(a)
            && let Some(&mask_id) = self.memo.get(&ENode::Int(m - 1))
        {
            out.push((cid, ENode::BitAnd(a, mask_id)));
        }
    }

    fn is_proven_not_min(&self, id: EClassId) -> bool {
        let mut visited = BTreeSet::new();
        self.class_range(id, &mut visited)
            .is_some_and(|(lo, _)| lo > i64::MIN)
    }

    fn is_proven_nonnegative(&self, id: EClassId) -> bool {
        let mut visited = BTreeSet::new();
        self.class_range(id, &mut visited)
            .is_some_and(|(lo, _)| lo >= 0)
    }

    fn is_proven_trap_free(&self, id: EClassId) -> bool {
        let mut visited = BTreeSet::new();
        self.class_trap_free(id, &mut visited)
    }

    fn class_range(&self, id: EClassId, visited: &mut BTreeSet<EClassId>) -> Option<(i64, i64)> {
        if !visited.insert(id) {
            return None;
        }
        let mut best: Option<(i64, i64)> = None;
        for node in self.classes.get(&id)? {
            if let Some((lo, hi)) = self.node_range(node, visited) {
                best = Some(match best {
                    None => (lo, hi),
                    Some((blo, bhi)) => (blo.max(lo), bhi.min(hi)),
                });
            }
        }
        visited.remove(&id);
        best.filter(|(lo, hi)| lo <= hi)
    }

    fn node_range(&self, node: &ENode, visited: &mut BTreeSet<EClassId>) -> Option<(i64, i64)> {
        match *node {
            ENode::Int(v) => Some((v, v)),
            ENode::Var(ref name) => self.var_ranges.get(name).copied(),
            ENode::Neg(x) => {
                let (lo, hi) = self.class_range(x, visited)?;
                Some((hi.checked_neg()?, lo.checked_neg()?))
            }
            ENode::Add(a, b) => self.add_range(a, b, visited),
            ENode::Sub(a, b) => self.sub_range(a, b, visited),
            ENode::BitAnd(_, b) => self.class_const(b).filter(|&m| m >= 0).map(|m| (0, m)),
            ENode::Mul(_, _)
            | ENode::Rem(_, _)
            | ENode::BitXor(_, _)
            | ENode::BitOr(_, _)
            | ENode::Shl(_, _) => None,
        }
    }

    fn add_range(
        &self,
        a: EClassId,
        b: EClassId,
        visited: &mut BTreeSet<EClassId>,
    ) -> Option<(i64, i64)> {
        let (alo, ahi) = self.class_range(a, visited)?;
        let (blo, bhi) = self.class_range(b, visited)?;
        Some((alo.checked_add(blo)?, ahi.checked_add(bhi)?))
    }

    fn sub_range(
        &self,
        a: EClassId,
        b: EClassId,
        visited: &mut BTreeSet<EClassId>,
    ) -> Option<(i64, i64)> {
        let (alo, ahi) = self.class_range(a, visited)?;
        let (blo, bhi) = self.class_range(b, visited)?;
        Some((alo.checked_sub(bhi)?, ahi.checked_sub(blo)?))
    }

    fn class_trap_free(&self, id: EClassId, visited: &mut BTreeSet<EClassId>) -> bool {
        if !visited.insert(id) {
            return false;
        }
        let ok = self
            .classes
            .get(&id)
            .is_some_and(|nodes| nodes.iter().any(|n| self.node_trap_free(n, visited)));
        visited.remove(&id);
        ok
    }

    fn node_trap_free(&self, node: &ENode, visited: &mut BTreeSet<EClassId>) -> bool {
        match *node {
            ENode::Int(_) | ENode::Var(_) => true,
            ENode::BitXor(a, b) | ENode::BitAnd(a, b) | ENode::BitOr(a, b) => {
                self.both_trap_free(a, b, visited)
            }
            ENode::Neg(x) => self.class_trap_free(x, visited) && self.is_proven_not_min(x),
            ENode::Add(a, b) => self.both_trap_free(a, b, visited) && self.add_safe(a, b),
            ENode::Sub(a, b) => self.both_trap_free(a, b, visited) && self.sub_safe(a, b),
            ENode::Mul(a, b) => self.both_trap_free(a, b, visited) && self.mul_safe(a, b),
            ENode::Rem(_, _) | ENode::Shl(_, _) => false,
        }
    }

    fn both_trap_free(&self, a: EClassId, b: EClassId, visited: &mut BTreeSet<EClassId>) -> bool {
        self.class_trap_free(a, visited) && self.class_trap_free(b, visited)
    }

    fn add_safe(&self, a: EClassId, b: EClassId) -> bool {
        self.class_const(a) == Some(0)
            || self.class_const(b) == Some(0)
            || self.add_no_overflow(a, b)
    }

    fn sub_safe(&self, a: EClassId, b: EClassId) -> bool {
        a == b || self.class_const(b) == Some(0) || self.sub_no_overflow(a, b)
    }

    fn mul_safe(&self, a: EClassId, b: EClassId) -> bool {
        matches!(self.class_const(a), Some(0 | 1)) || matches!(self.class_const(b), Some(0 | 1))
    }

    fn add_no_overflow(&self, a: EClassId, b: EClassId) -> bool {
        let mut va = BTreeSet::new();
        let mut vb = BTreeSet::new();
        let (Some((alo, ahi)), Some((blo, bhi))) =
            (self.class_range(a, &mut va), self.class_range(b, &mut vb))
        else {
            return false;
        };
        alo.checked_add(blo).is_some() && ahi.checked_add(bhi).is_some()
    }

    fn sub_no_overflow(&self, a: EClassId, b: EClassId) -> bool {
        let mut va = BTreeSet::new();
        let mut vb = BTreeSet::new();
        let (Some((alo, ahi)), Some((blo, bhi))) =
            (self.class_range(a, &mut va), self.class_range(b, &mut vb))
        else {
            return false;
        };
        alo.checked_sub(bhi).is_some() && ahi.checked_sub(blo).is_some()
    }

    fn rewrite_mul(
        &self,
        cid: EClassId,
        a: EClassId,
        b: EClassId,
        out: &mut Vec<(EClassId, ENode)>,
    ) {
        if self.class_const(b) == Some(1) {
            self.copy_class_into(cid, a, out);
            return;
        }
        if self.class_const(a) == Some(1) {
            self.copy_class_into(cid, b, out);
            return;
        }
        if let (Some(x), Some(y)) = (self.class_const(a), self.class_const(b))
            && let Some(prod) = x.checked_mul(y)
        {
            out.push((cid, ENode::Int(prod)));
            return;
        }
        if a != b {
            out.push((cid, ENode::Mul(b, a)));
        }
    }

    fn copy_class_into(&self, dst: EClassId, src: EClassId, out: &mut Vec<(EClassId, ENode)>) {
        if let Some(nodes) = self.classes.get(&src)
            && let Some(first) = nodes.first()
        {
            out.push((dst, first.clone()));
        }
    }

    /// Extract the minimum-cycle-cost [`PirExpr`] for `root`.
    pub fn extract(&mut self, root: EClassId, line: usize) -> PirExpr {
        let root = self.find(root);
        let mut best: BTreeMap<EClassId, (u32, ENode)> = BTreeMap::new();
        loop {
            let mut changed = false;
            for (&cid, nodes) in &self.classes {
                for node in nodes {
                    if let Some(cost) = node_total_cost(node, &best) {
                        let better = best.get(&cid).is_none_or(|(prev, _)| cost < *prev);
                        if better {
                            best.insert(cid, (cost, node.clone()));
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        reconstruct(root, &best, line)
    }
}

fn node_total_cost(node: &ENode, best: &BTreeMap<EClassId, (u32, ENode)>) -> Option<u32> {
    let base = node.cycle_cost();
    match node {
        ENode::Int(_) | ENode::Var(_) => Some(base),
        ENode::Neg(a) => Some(base.saturating_add(best.get(a)?.0)),
        ENode::Add(a, b)
        | ENode::Sub(a, b)
        | ENode::Mul(a, b)
        | ENode::Rem(a, b)
        | ENode::BitXor(a, b)
        | ENode::BitAnd(a, b)
        | ENode::BitOr(a, b)
        | ENode::Shl(a, b) => Some(
            base.saturating_add(best.get(a)?.0)
                .saturating_add(best.get(b)?.0),
        ),
    }
}

fn reconstruct(id: EClassId, best: &BTreeMap<EClassId, (u32, ENode)>, line: usize) -> PirExpr {
    let (_, node) = &best[&id];
    match node {
        ENode::Int(n) => PirExpr::Int(*n),
        ENode::Var(s) => PirExpr::Var(s.clone(), Ty::Int),
        ENode::Neg(a) => PirExpr::Unary {
            op: UnaryOp::Neg,
            expr: Box::new(reconstruct(*a, best, line)),
            line,
        },
        ENode::Add(a, b) => bin_pir(BinOp::Add, *a, *b, best, line),
        ENode::Sub(a, b) => bin_pir(BinOp::Sub, *a, *b, best, line),
        ENode::Mul(a, b) => bin_pir(BinOp::Mul, *a, *b, best, line),
        ENode::Rem(a, b) => bin_pir(BinOp::Rem, *a, *b, best, line),
        ENode::BitXor(a, b) => call_bits("bits.xor", *a, *b, best, line),
        ENode::BitAnd(a, b) => call_bits("bits.and", *a, *b, best, line),
        ENode::BitOr(a, b) => call_bits("bits.or", *a, *b, best, line),
        ENode::Shl(a, b) => call_bits("bits.shl", *a, *b, best, line),
    }
}

fn bin_pir(
    op: BinOp,
    a: EClassId,
    b: EClassId,
    best: &BTreeMap<EClassId, (u32, ENode)>,
    line: usize,
) -> PirExpr {
    PirExpr::Binary {
        op,
        left: Box::new(reconstruct(a, best, line)),
        right: Box::new(reconstruct(b, best, line)),
        ty: Ty::Int,
        line,
    }
}

fn call_bits(
    callee: &str,
    a: EClassId,
    b: EClassId,
    best: &BTreeMap<EClassId, (u32, ENode)>,
    line: usize,
) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_owned(),
        args: vec![reconstruct(a, best, line), reconstruct(b, best, line)],
        ret_ty: Ty::Int,
        line,
    }
}

/// Try to saturate a pure integer [`PirExpr`] through an E-Graph and return a cheaper form.
#[must_use]
pub fn saturate_int_expr(expr: &PirExpr) -> Option<PirExpr> {
    saturate_int_expr_with_ranges(expr, &BTreeMap::new())
}

/// Saturate a pure integer [`PirExpr`] using proven inclusive variable ranges `(min, max)`.
#[must_use]
pub fn saturate_int_expr_with_ranges(
    expr: &PirExpr,
    var_ranges: &BTreeMap<String, (i64, i64)>,
) -> Option<PirExpr> {
    let mut eg = EGraph::with_var_ranges(var_ranges.clone());
    let root = lower_to_egraph(expr, &mut eg)?;
    let line = expr_line(expr);
    eg.saturate(8);
    Some(eg.extract(root, line))
}

fn lower_to_egraph(expr: &PirExpr, eg: &mut EGraph) -> Option<EClassId> {
    match expr {
        PirExpr::Int(n) => Some(eg.add(ENode::Int(*n))),
        PirExpr::Var(s, Ty::Int) => Some(eg.add(ENode::Var(s.clone()))),
        PirExpr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
            ..
        } => {
            let a = lower_to_egraph(inner, eg)?;
            Some(eg.add(ENode::Neg(a)))
        }
        PirExpr::Binary {
            op,
            left,
            right,
            ty: Ty::Int,
            ..
        } => lower_binary_egraph(*op, left, right, eg),
        PirExpr::Call {
            callee,
            args,
            ret_ty: Ty::Int,
            ..
        } if args.len() == 2 => lower_bits_egraph(callee, &args[0], &args[1], eg),
        _ => None,
    }
}

fn lower_binary_egraph(
    op: BinOp,
    left: &PirExpr,
    right: &PirExpr,
    eg: &mut EGraph,
) -> Option<EClassId> {
    let a = lower_to_egraph(left, eg)?;
    let b = lower_to_egraph(right, eg)?;
    let node = match op {
        BinOp::Add => ENode::Add(a, b),
        BinOp::Sub => ENode::Sub(a, b),
        BinOp::Mul => ENode::Mul(a, b),
        BinOp::Rem => {
            if let Some(m) = eg.class_const(b)
                && m > 0
                && (m & (m - 1)) == 0
            {
                // Intern `m - 1` so guarded remainder-to-mask can emit `BitAnd(a, m - 1)`.
                let _ = eg.add(ENode::Int(m - 1));
            }
            ENode::Rem(a, b)
        }
        _ => return None,
    };
    Some(eg.add(node))
}

fn lower_bits_egraph(
    callee: &str,
    left: &PirExpr,
    right: &PirExpr,
    eg: &mut EGraph,
) -> Option<EClassId> {
    let a = lower_to_egraph(left, eg)?;
    let b = lower_to_egraph(right, eg)?;
    let node = match callee {
        "bits.xor" => ENode::BitXor(a, b),
        "bits.and" => ENode::BitAnd(a, b),
        "bits.or" => ENode::BitOr(a, b),
        "bits.shl" => ENode::Shl(a, b),
        _ => return None,
    };
    Some(eg.add(node))
}

fn expr_line(expr: &PirExpr) -> usize {
    match expr {
        PirExpr::Binary { line, .. } | PirExpr::Unary { line, .. } => *line,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egraph_saturates_redundant_arithmetic_to_zero_cost() {
        let x = PirExpr::Var("x".into(), Ty::Int);
        // (x + 0) * 1 - x  ==>  0
        let expr = PirExpr::Binary {
            op: BinOp::Sub,
            left: Box::new(PirExpr::Binary {
                op: BinOp::Mul,
                left: Box::new(PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(x.clone()),
                    right: Box::new(PirExpr::Int(0)),
                    ty: Ty::Int,
                    line: 1,
                }),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Int,
                line: 1,
            }),
            right: Box::new(x),
            ty: Ty::Int,
            line: 1,
        };
        let opt = saturate_int_expr(&expr).expect("saturated");
        assert!(matches!(opt, PirExpr::Int(0)), "expected 0, got {opt:?}");
    }
}
