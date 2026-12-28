//! Keep integer width attached to a lexical binding, including captured locals.
use super::{Control, Vm, ops::apply_binary};
use crate::value::{Value, VmFault};
use prpl_syntax::ast::{BinOp, Expr, Pattern, TypeExpr};
use prpl_syntax::bitwise::{BitOp, IntFormat};

impl Vm<'_> {
    pub(super) fn operand_bits(&self, expr: &Expr) -> Option<IntFormat> {
        IntFormat::operand(
            expr,
            |name, place| {
                self.lexical_scopes()
                    .find(|scope| scope.contains_key(name))?
                    .narrow(name, place)
            },
            |name| {
                let mut results = self
                    .functions
                    .get(name)?
                    .iter()
                    .map(|f| IntFormat::result(f, |key| self.records.get(key)));
                let first = results.next()??;
                results.all(|r| r == Some(first)).then_some(first)
            },
            |name| self.records.get(name),
        )
    }

    pub(super) fn integer_literal(&self, expr: &Expr, ty: &TypeExpr) -> Option<Value> {
        let format = IntFormat::declared(ty, |name| self.records.get(name))?;
        if let Some((limbs, negative, _)) = IntFormat::wide_literal(expr) {
            return super::words::from_wide(limbs, negative, format);
        }
        format.magnitude(expr).map(Value::Unsigned)
    }

    pub(super) fn typed_value(
        &mut self,
        expr: &Expr,
        ty: &TypeExpr,
        line: usize,
    ) -> Result<Value, Control> {
        let Some(format) = IntFormat::declared(ty, |name| self.records.get(name)) else {
            return self.eval_expr(expr);
        };
        if let Some((limbs, negative, _)) = IntFormat::wide_literal(expr) {
            return super::words::from_wide(limbs, negative, format).ok_or_else(|| {
                Control::Fault(VmFault::new(
                    prpl_diag::code::F005,
                    line,
                    prpl_diag::native::INT_OUT_OF_RANGE,
                ))
            });
        }
        let value = match format.magnitude(expr) {
            Some(n) => Value::Unsigned(n),
            None => self.eval_expr(expr)?,
        };
        if !super::words::fits(&value, format) {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                prpl_diag::native::INT_OUT_OF_RANGE,
            )));
        }
        Ok(value)
    }

    pub(super) fn bind_bits(&mut self, pat: &Pattern, v: &Value, bits: Option<IntFormat>) -> bool {
        if let (Pattern::Ident(name), Some(width)) = (pat, bits)
            && name != "_"
            && matches!(v, Value::Int(_) | Value::Wide(_) | Value::Unsigned(_))
            && let Some(scope) = self.scopes.last_mut()
        {
            scope.insert_narrow(name.clone(), v.clone(), width);
            return true;
        }
        false
    }
}

pub(super) fn binary(
    op: BitOp,
    narrow: IntFormat,
    left: &Value,
    right: &Value,
    line: usize,
) -> Result<Value, Control> {
    if narrow.needs_word() || matches!(right, Value::Unsigned(_) | Value::Wide(_)) {
        return super::words::binary(BinOp::Bit(op), Some(narrow), left, right, line);
    }
    let Value::Int(a) = left else {
        return apply_binary(BinOp::Bit(op), left, right, line);
    };
    let source = IntFormat {
        signed: narrow.signed && op != BitOp::Ushr,
        ..narrow
    };
    let input = Value::Int(source.normalize(*a));
    let out = apply_binary(BinOp::Bit(narrow.operator(op)), &input, right, line)?;
    Ok(match out {
        Value::Int(n) => Value::Int(narrow.normalize(n)),
        other => other,
    })
}
