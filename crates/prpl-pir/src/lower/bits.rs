//! Express sign extension and truncation in ordinary PIR. Each source operand
//! occurs once, so a count expression with side effects cannot run twice.
use super::LowerCtx;
use crate::PirExpr;
use prpl_check::Ty;
use prpl_syntax::ast::{BinOp, Expr, Item, Program, TypeExpr};
use prpl_syntax::bitwise::{BitOp, IntFormat};
use std::collections::BTreeMap;

pub(super) fn results(program: &Program) -> BTreeMap<&str, Option<IntFormat>> {
    let declarations = prpl_syntax::aliases::declarations(program);
    let mut results = BTreeMap::new();
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Item::FnDecl(function) = inner {
            let width = IntFormat::result(function, |name| declarations.get(name).copied());
            let old = results.entry(function.name.as_str()).or_insert(width);
            if *old != width {
                *old = None;
            }
        }
    }
    results
}

/// Keep a return annotation only if every overload agrees. The individual
/// return expressions are still checked when this summary is ambiguous.
pub(super) fn function_results(
    program: &Program,
) -> BTreeMap<&str, Option<&prpl_syntax::ast::RetType>> {
    let mut results = BTreeMap::new();
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            item => item,
        };
        if let Item::FnDecl(function) = inner {
            let ty = function.ret.as_ref().filter(|ret| !ret.is_yield);
            let old = results.entry(function.name.as_str()).or_insert(ty);
            if *old != ty {
                *old = None;
            }
        }
    }
    results
}

impl LowerCtx<'_> {
    pub(super) fn inferred_guard(&self, expr: &Expr) -> Option<prpl_syntax::range_guard::Guard> {
        prpl_syntax::range_guard::Guard::inherited(
            expr,
            |n| self.vars.guard(n),
            |n| self.result_type(n),
            |n| self.declarations.get(n).copied(),
            |n| !self.checked.functions.contains_key(n) && !self.vars.contains_key(n),
        )
    }

    pub(super) fn result_type(&self, n: &str) -> Option<&prpl_syntax::ast::RetType> {
        if self.vars.contains_key(n) {
            None
        } else {
            self.function_results.get(n).copied().flatten()
        }
    }

    pub(super) fn word_format(&self, expr: &Expr) -> Option<IntFormat> {
        self.operand_bits(expr).filter(|format| format.needs_word())
    }

    pub(super) fn declared_bits(&self, ty: &TypeExpr) -> Option<IntFormat> {
        IntFormat::declared(ty, |name| self.declarations.get(name).copied())
    }

    pub(super) fn operand_bits(&self, expr: &Expr) -> Option<IntFormat> {
        IntFormat::operand(
            expr,
            |name, place| self.vars.narrow(name, place),
            |name| self.bit_results.get(name).copied().flatten(),
            |name| self.declarations.get(name).copied(),
        )
    }
}

fn binary(op: BitOp, left: PirExpr, right: PirExpr, line: usize) -> PirExpr {
    PirExpr::Binary {
        op: BinOp::Bit(op),
        left: Box::new(left),
        right: Box::new(right),
        ty: Ty::Int,
        line,
    }
}

pub(super) fn normalize(value: PirExpr, narrow: IntFormat) -> PirExpr {
    if !narrow.signed {
        return binary(BitOp::And, value, PirExpr::Int(narrow.normalize(-1)), 0);
    }
    let distance = PirExpr::Int(63 - narrow.width.limit());
    let high = binary(BitOp::Shl, value, distance.clone(), 0);
    binary(BitOp::Shr, high, distance, 0)
}

pub(super) fn lower(op: BitOp, narrow: IntFormat, l: PirExpr, r: PirExpr, line: usize) -> PirExpr {
    let source = IntFormat {
        signed: narrow.signed && op != BitOp::Ushr,
        ..narrow
    };
    let value = binary(narrow.operator(op), normalize(l, source), r, line);
    normalize(value, narrow)
}
