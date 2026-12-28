//! Operand checks shared by plain expressions and compound assignments.
use super::{SoundTy, SoundnessCtx, methods::core_name, types::describe_sound_ty};
use prpl_syntax::ast::BinOp;

impl SoundnessCtx<'_> {
    pub(super) fn check_invalid_binary_operands(
        &mut self,
        op: BinOp,
        lt: &SoundTy,
        rt: &SoundTy,
        line: usize,
    ) -> bool {
        if op == BinOp::Div && matches!((lt, rt), (SoundTy::Int(..), SoundTy::Int(..))) {
            self.diags
                .push(prpl_diag::checking::integer_division(self.file, line));
            return true;
        }
        let is_null_cmp = compares_null(op, lt, rt);
        if !is_null_cmp
            && (matches!(lt, SoundTy::Optional(_)) || matches!(rt, SoundTy::Optional(_)))
        {
            self.diags
                .push(prpl_diag::expressions::unchecked_optional(self.file, line));
            return true;
        }
        if matches!(lt, SoundTy::Result(_, _)) || matches!(rt, SoundTy::Result(_, _)) {
            self.diags
                .push(prpl_diag::expressions::unhandled_result(self.file, line));
            return true;
        }
        if matches!(lt, SoundTy::Data) || matches!(rt, SoundTy::Data) {
            self.diags
                .push(prpl_diag::expressions::opaque_data(self.file, line));
            return true;
        }
        if super::words::invalid_logic(op, lt, rt) {
            self.diags
                .push(prpl_diag::expressions::logic_type(self.file, line));
            return true;
        }
        self.check_known_operands(op, lt, rt, line)
    }

    fn check_known_operands(&mut self, op: BinOp, lt: &SoundTy, rt: &SoundTy, line: usize) -> bool {
        if matches!(op, BinOp::Eq | BinOp::Ne) && disjoint(lt, rt) {
            self.diags.push(prpl_diag::expressions::disjoint_comparison(
                self.file,
                line,
                &describe_sound_ty(lt),
                &describe_sound_ty(rt),
            ));
            return true;
        }
        if matches!(op, BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
            && (!is_orderable(lt) || !is_orderable(rt) || disjoint(lt, rt))
        {
            self.diags.push(prpl_diag::expressions::disjoint_comparison(
                self.file,
                line,
                &describe_sound_ty(lt),
                &describe_sound_ty(rt),
            ));
            return true;
        }
        if invalid_text_operation(op, lt, rt) {
            self.diags
                .push(prpl_diag::expressions::text_operands(self.file, line));
            return true;
        }
        if op.is_arithmetic()
            && [lt, rt]
                .iter()
                .any(|operand| matches!(operand, SoundTy::Bool | SoundTy::BoolValue(_)))
        {
            self.diags
                .push(prpl_diag::expressions::incompatible_operands(
                    self.file, line,
                ));
            return true;
        }
        false
    }
}

fn is_orderable(ty: &SoundTy) -> bool {
    match ty {
        SoundTy::Int(_, _)
        | SoundTy::UInt64
        | SoundTy::Float(_)
        | SoundTy::Decimal
        | SoundTy::Text
        | SoundTy::TextValue(_)
        | SoundTy::Generic(_)
        | SoundTy::Any
        | SoundTy::Unknown => true,
        SoundTy::Union(parts) => parts.iter().any(is_orderable),
        _ => false,
    }
}

fn disjoint(left: &SoundTy, right: &SoundTy) -> bool {
    use SoundTy::{AppliedRecord, Array, Enum, List, Union};
    match (left, right) {
        (Union(parts), other) | (other, Union(parts)) => parts.iter().all(|t| disjoint(t, other)),
        (Enum(a), Enum(b)) => a != b,
        (Enum(_), other) | (other, Enum(_)) => core_name(other).is_some(),
        (AppliedRecord(record, _), other) | (other, AppliedRecord(record, _)) => {
            disjoint(record, other)
        }
        (List(a) | Array(a, _), List(b) | Array(b, _)) => disjoint(a, b),
        _ => match (core_name(left), core_name(right)) {
            // Numeric promotion and units have their own diagnostics.
            (Some("int" | "decimal" | "float"), Some("int" | "decimal" | "float")) => false,
            (Some(a), Some(b)) => a != b,
            _ => false,
        },
    }
}

fn invalid_text_operation(op: BinOp, lt: &SoundTy, rt: &SoundTy) -> bool {
    let text = |ty: &SoundTy| matches!(ty, SoundTy::Text | SoundTy::TextValue(_));
    if !(text(lt) || text(rt)) {
        return false;
    }
    if !matches!(
        op,
        BinOp::Add | BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    ) {
        return true;
    }
    [lt, rt].iter().any(|ty| {
        matches!(
            ty,
            SoundTy::Int(..)
                | SoundTy::UInt64
                | SoundTy::Float(_)
                | SoundTy::Decimal
                | SoundTy::Bool
                | SoundTy::BoolValue(_)
        )
    })
}

fn compares_null(op: BinOp, left: &SoundTy, right: &SoundTy) -> bool {
    matches!(op, BinOp::Eq | BinOp::Ne)
        && (matches!(left, SoundTy::Null) || matches!(right, SoundTy::Null))
}
