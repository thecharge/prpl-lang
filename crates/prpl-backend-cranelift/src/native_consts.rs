//! Compile-time module-level scalar constants for the Cranelift native `.o` backend.

use prpl_pir::visit::{Visitor, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use prpl_syntax::bitwise::BitOp;
use std::collections::{BTreeMap, BTreeSet};

/// Scalar module-level constant inlined into Cranelift CLIF functions.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NativeConst {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
}

struct MutatedNames {
    local: BTreeSet<String>,
    mutated: BTreeSet<String>,
}

impl Visitor for MutatedNames {
    type Break = std::convert::Infallible;

    fn block(&mut self, stmts: &[PirStmt]) -> Result<(), Self::Break> {
        let saved = self.local.clone();
        for stmt in stmts {
            self.stmt(stmt)?;
            if let PirStmt::Let { name, .. } = stmt {
                self.local.insert(name.clone());
            }
        }
        self.local = saved;
        Ok(())
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        if let PirStmt::Assign { name, .. } = stmt
            && !self.local.contains(name)
        {
            self.mutated.insert(name.clone());
        }
        walk_stmt(self, stmt)
    }
}

fn eval_unary(op: UnaryOp, inner: NativeConst) -> Option<NativeConst> {
    match (op, inner) {
        (UnaryOp::Neg, NativeConst::Int(n)) => n.checked_neg().map(NativeConst::Int),
        (UnaryOp::Complement, NativeConst::Int(n)) => Some(NativeConst::Int(!n)),
        (UnaryOp::Neg, NativeConst::Float(f)) if f.is_finite() => Some(NativeConst::Float(-f)),
        (UnaryOp::Not, NativeConst::Bool(b)) => Some(NativeConst::Bool(!b)),
        _ => None,
    }
}

fn shift_amount(r: i64) -> Option<u32> {
    u32::try_from(r).ok().filter(|&s| s < 64)
}

fn eval_int_bit(op: BitOp, l: i64, r: i64) -> Option<i64> {
    match op {
        BitOp::And => Some(l & r),
        BitOp::Or => Some(l | r),
        BitOp::Xor => Some(l ^ r),
        BitOp::Shl => Some(
            l.cast_unsigned()
                .wrapping_shl(shift_amount(r)?)
                .cast_signed(),
        ),
        BitOp::Shr => Some(l >> shift_amount(r)?),
        BitOp::Ushr => Some(
            l.cast_unsigned()
                .wrapping_shr(shift_amount(r)?)
                .cast_signed(),
        ),
        _ => None,
    }
}

fn eval_int_bin(op: BinOp, l: i64, r: i64) -> Option<NativeConst> {
    let val = match op {
        BinOp::Add => l.checked_add(r)?,
        BinOp::Sub => l.checked_sub(r)?,
        BinOp::Mul => l.checked_mul(r)?,
        BinOp::Rem => l.checked_rem(r)?,
        BinOp::Pow => l.checked_pow(u32::try_from(r).ok()?)?,
        BinOp::Bit(bit) => eval_int_bit(bit, l, r)?,
        _ => return None,
    };
    Some(NativeConst::Int(val))
}

fn eval_binary(op: BinOp, left: NativeConst, right: NativeConst) -> Option<NativeConst> {
    match (left, right) {
        (NativeConst::Int(l), NativeConst::Int(r)) => eval_int_bin(op, l, r),
        (NativeConst::Float(l), NativeConst::Float(r)) => {
            let val = match op {
                BinOp::Add => l + r,
                BinOp::Sub => l - r,
                BinOp::Mul => l * r,
                BinOp::Div => l / r,
                _ => return None,
            };
            val.is_finite().then_some(NativeConst::Float(val))
        }
        (NativeConst::Bool(l), NativeConst::Bool(r)) => match op {
            BinOp::And => Some(NativeConst::Bool(l && r)),
            BinOp::Or => Some(NativeConst::Bool(l || r)),
            _ => None,
        },
        _ => None,
    }
}

fn eval_expr(expr: &PirExpr, consts: &BTreeMap<String, NativeConst>) -> Option<NativeConst> {
    match expr {
        PirExpr::CheckContract {
            expr,
            fallible: false,
            ..
        } => eval_expr(expr, consts),
        PirExpr::Int(n) => Some(NativeConst::Int(*n)),
        PirExpr::Float(f) if f.is_finite() => Some(NativeConst::Float(*f)),
        PirExpr::Bool(b) => Some(NativeConst::Bool(*b)),
        PirExpr::Text(s) => Some(NativeConst::Text(s.clone())),
        PirExpr::Var(name, _) => consts.get(name).cloned(),
        PirExpr::Unary { op, expr, .. } => eval_unary(*op, eval_expr(expr, consts)?),
        PirExpr::Binary {
            op, left, right, ..
        } => eval_binary(*op, eval_expr(left, consts)?, eval_expr(right, consts)?),
        _ => None,
    }
}

/// Extract immutable module-level scalar constants from `module.main_stmts`.
pub(crate) fn collect_native_consts(module: &PirModule) -> BTreeMap<String, NativeConst> {
    let mut visitor = MutatedNames {
        local: BTreeSet::new(),
        mutated: BTreeSet::new(),
    };
    for stmt in &module.main_stmts {
        let Ok(()) = visitor.stmt(stmt);
    }
    for f in &module.functions {
        visitor.local = f.params.iter().map(|(n, _)| n.clone()).collect();
        let Ok(()) = visitor.block(&f.body);
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for stmt in &module.main_stmts {
        if let PirStmt::Let { name, .. } = stmt {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
    }
    let mut consts = BTreeMap::new();
    for stmt in &module.main_stmts {
        let PirStmt::Let { name, value, .. } = stmt else {
            continue;
        };
        if name == "_"
            || visitor.mutated.contains(name)
            || counts.get(name).copied().unwrap_or(0) != 1
        {
            continue;
        }
        if let Some(mc) = eval_expr(value, &consts) {
            consts.insert(name.clone(), mc);
        }
    }
    consts
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_check::Ty;
    use prpl_pir::PirFn;
    use prpl_syntax::ast::AssignOp;

    fn let_stmt(name: &str, value: PirExpr) -> PirStmt {
        PirStmt::Let {
            input: None,
            array: None,
            name: name.to_owned(),
            ty: Ty::Unknown,
            value,
        }
    }

    fn assign_stmt(name: &str, value: PirExpr) -> PirStmt {
        PirStmt::Assign {
            ty: Ty::Int,
            line: 1,
            name: name.to_owned(),
            op: AssignOp::Add,
            value,
        }
    }

    #[test]
    fn eval_unary_and_int_binary_consts() {
        let unary_cases = [
            (
                UnaryOp::Neg,
                NativeConst::Int(5),
                Some(NativeConst::Int(-5)),
            ),
            (UnaryOp::Neg, NativeConst::Int(i64::MIN), None),
            (
                UnaryOp::Complement,
                NativeConst::Int(0),
                Some(NativeConst::Int(-1)),
            ),
            (
                UnaryOp::Neg,
                NativeConst::Float(2.0),
                Some(NativeConst::Float(-2.0)),
            ),
            (UnaryOp::Neg, NativeConst::Float(f64::INFINITY), None),
            (
                UnaryOp::Not,
                NativeConst::Bool(false),
                Some(NativeConst::Bool(true)),
            ),
            (UnaryOp::Not, NativeConst::Int(1), None),
        ];
        for (op, val, expect) in unary_cases {
            assert_eq!(eval_unary(op, val), expect);
        }
        let int_cases = [
            (BinOp::Add, 2, 3, Some(5)),
            (BinOp::Add, i64::MAX, 1, None),
            (BinOp::Sub, 5, 2, Some(3)),
            (BinOp::Sub, i64::MIN, 1, None),
            (BinOp::Mul, 4, 5, Some(20)),
            (BinOp::Mul, i64::MAX, 2, None),
            (BinOp::Rem, 7, 3, Some(1)),
            (BinOp::Rem, 7, 0, None),
            (BinOp::Rem, i64::MIN, -1, None),
            (BinOp::Pow, 2, 5, Some(32)),
            (BinOp::Pow, 2, -1, None),
            (BinOp::Pow, 2, 63, None),
            (BinOp::Bit(BitOp::And), 6, 3, Some(2)),
            (BinOp::Bit(BitOp::Or), 4, 1, Some(5)),
            (BinOp::Bit(BitOp::Xor), 6, 3, Some(5)),
            (BinOp::Bit(BitOp::Shl), 1, 3, Some(8)),
            (BinOp::Bit(BitOp::Shl), 1, 63, Some(i64::MIN)),
            (BinOp::Bit(BitOp::Shl), 1, 64, None),
            (BinOp::Bit(BitOp::Shl), 1, -1, None),
            (BinOp::Bit(BitOp::Shr), -8, 1, Some(-4)),
            (BinOp::Bit(BitOp::Shr), -8, 63, Some(-1)),
            (BinOp::Bit(BitOp::Shr), 8, 64, None),
            (BinOp::Bit(BitOp::Ushr), -1, 60, Some(15)),
            (BinOp::Bit(BitOp::Ushr), -1, 63, Some(1)),
            (BinOp::Bit(BitOp::Ushr), 1, 64, None),
            (BinOp::Div, 4, 2, None),
        ];
        for (op, l, r, expect) in int_cases {
            assert_eq!(eval_int_bin(op, l, r), expect.map(NativeConst::Int));
        }
    }

    #[test]
    fn eval_float_and_bool_consts() {
        let bin_cases = [
            (
                BinOp::Add,
                NativeConst::Float(1.0),
                NativeConst::Float(2.0),
                Some(NativeConst::Float(3.0)),
            ),
            (
                BinOp::Sub,
                NativeConst::Float(5.0),
                NativeConst::Float(2.0),
                Some(NativeConst::Float(3.0)),
            ),
            (
                BinOp::Mul,
                NativeConst::Float(2.0),
                NativeConst::Float(3.0),
                Some(NativeConst::Float(6.0)),
            ),
            (
                BinOp::Div,
                NativeConst::Float(6.0),
                NativeConst::Float(2.0),
                Some(NativeConst::Float(3.0)),
            ),
            (
                BinOp::Div,
                NativeConst::Float(1.0),
                NativeConst::Float(0.0),
                None,
            ),
            (
                BinOp::And,
                NativeConst::Bool(true),
                NativeConst::Bool(false),
                Some(NativeConst::Bool(false)),
            ),
            (
                BinOp::Or,
                NativeConst::Bool(false),
                NativeConst::Bool(true),
                Some(NativeConst::Bool(true)),
            ),
            (
                BinOp::Add,
                NativeConst::Int(1),
                NativeConst::Bool(true),
                None,
            ),
            (
                BinOp::Add,
                NativeConst::Int(1),
                NativeConst::Int(2),
                Some(NativeConst::Int(3)),
            ),
        ];
        for (op, l, r, expect) in bin_cases {
            assert_eq!(eval_binary(op, l, r), expect);
        }
    }

    #[test]
    fn eval_expr_rejection_forms() {
        let empty = BTreeMap::new();
        let missing = PirExpr::Var("MISSING".to_owned(), Ty::Int);
        assert_eq!(eval_expr(&PirExpr::Float(f64::INFINITY), &empty), None);
        assert_eq!(
            eval_expr(
                &PirExpr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(missing.clone()),
                    line: 1,
                },
                &empty,
            ),
            None
        );
        assert_eq!(
            eval_expr(
                &PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(PirExpr::Int(2)),
                    right: Box::new(PirExpr::Int(3)),
                    ty: Ty::Int,
                    line: 1,
                },
                &empty,
            ),
            Some(NativeConst::Int(5))
        );
        assert_eq!(
            eval_expr(
                &PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(missing.clone()),
                    right: Box::new(PirExpr::Int(1)),
                    ty: Ty::Int,
                    line: 1,
                },
                &empty,
            ),
            None
        );
        assert_eq!(
            eval_expr(
                &PirExpr::Binary {
                    op: BinOp::Add,
                    left: Box::new(PirExpr::Int(1)),
                    right: Box::new(missing),
                    ty: Ty::Int,
                    line: 1,
                },
                &empty,
            ),
            None
        );
    }

    #[test]
    fn collect_excludes_mutated_and_rebound_but_keeps_shadowed_locals() {
        let f = PirFn {
            name: "worker".to_owned(),
            params: Vec::new(),
            ret: Ty::Int,
            body: vec![
                let_stmt("SHADOW", PirExpr::Int(0)),
                assign_stmt("SHADOW", PirExpr::Int(1)),
                assign_stmt("FN_MUT", PirExpr::Int(1)),
            ],
            wait_kind: prpl_check::WaitKind::Sync,
            is_generator: false,
            has_quantity_signature: false,
            arrays: prpl_pir::array::ArraySignature::default(),
            is_isolated: false,
            is_gpu: false,
            is_decorator: false,
            is_checkpoint: false,
            has_rest_param: false,
            stage_name: None,
            span_name: None,
            decorators: Vec::new(),
            markers: prpl_pir::CompilerMarkers::default(),
            mut_params: Vec::new(),
            param_defaults: Vec::new(),
            param_setup_ends: Vec::new(),
        };
        let mut module = PirModule {
            records: BTreeMap::new(),
            record_field_c_types: BTreeMap::new(),
            record_field_arrays: BTreeMap::new(),
            type_checks: BTreeMap::new(),
            enums: BTreeMap::new(),
            packed_records: BTreeSet::new(),
            record_aligns: BTreeMap::new(),
            imports: Vec::new(),
            externs: Vec::new(),
            functions: vec![f],
            main_stmts: vec![
                let_stmt("_", PirExpr::Int(0)),
                let_stmt("OK", PirExpr::Int(9)),
                let_stmt("SHADOW", PirExpr::Int(7)),
                let_stmt("MUT", PirExpr::Int(1)),
                let_stmt("FN_MUT", PirExpr::Int(1)),
                let_stmt("DUP", PirExpr::Int(2)),
                let_stmt("DUP", PirExpr::Int(3)),
                let_stmt("DERIVED", PirExpr::Var("OK".to_owned(), Ty::Int)),
                assign_stmt("MUT", PirExpr::Int(1)),
            ],
            tests: Vec::new(),
            proves: Vec::new(),
            build_meta: prpl_pir::PirBuildMeta::default(),
        };
        let consts = collect_native_consts(&module);
        assert_eq!(consts.get("OK"), Some(&NativeConst::Int(9)));
        assert_eq!(consts.get("SHADOW"), Some(&NativeConst::Int(7)));
        assert_eq!(consts.get("DERIVED"), Some(&NativeConst::Int(9)));
        for excluded in ["_", "MUT", "FN_MUT", "DUP"] {
            assert!(
                !consts.contains_key(excluded),
                "{excluded} must be excluded"
            );
        }
        module.main_stmts.clear();
        assert!(collect_native_consts(&module).is_empty());
    }
}
