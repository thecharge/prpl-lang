//! Direct range loops consume one wave at a time, even under a small allocation budget.
use super::{Control, Vm};
use crate::value::{StreamOp, Value};
use prpl_syntax::ast::Expr;

pub(super) enum LoopInput {
    Items(Box<dyn Iterator<Item = Value>>),
    Stream(Box<StreamOp>),
}

impl Vm<'_> {
    pub(super) fn loop_items(&mut self, iter: &Expr, line: usize) -> Result<LoopInput, Control> {
        if let Expr::Range {
            start,
            end,
            inclusive,
            ..
        } = iter
        {
            let Value::Int(lo) = self.eval_expr(start)? else {
                return Ok(LoopInput::Items(Box::new(std::iter::empty())));
            };
            let Value::Int(hi) = self.eval_expr(end)? else {
                return Ok(LoopInput::Items(Box::new(std::iter::empty())));
            };
            return Ok(LoopInput::Items(if *inclusive {
                Box::new((lo..=hi).map(Value::Int))
            } else {
                Box::new((lo..hi).map(Value::Int))
            }));
        }
        Ok(match self.eval_expression_value(iter)? {
            Value::InputList(values) => {
                LoopInput::Items(Box::new((0..values.len()).map(move |i| values[i].clone())))
            }
            Value::FloatList(values) => LoopInput::Items(Box::new(
                (0..values.len()).map(move |i| Value::Float(values[i])),
            )),
            Value::Stream(op) => LoopInput::Stream(op),
            Value::List(items) => LoopInput::Items(Box::new(items.into_iter())),
            Value::Text(text) | Value::JsonText(text) => {
                let items: Vec<_> = text.chars().map(|c| Value::Text(c.to_string())).collect();
                LoopInput::Items(Box::new(items.into_iter()))
            }
            Value::Err { message, .. } => {
                return Err(Control::Fault(crate::VmFault::new(
                    prpl_diag::code::F003,
                    line,
                    message,
                )));
            }
            _ => LoopInput::Items(Box::new(std::iter::empty())),
        })
    }
}
