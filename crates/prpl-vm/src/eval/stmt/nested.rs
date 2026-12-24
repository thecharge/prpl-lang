//! Resolve each address expression once, then publish the updated root after validation.
use super::{AssignOp, Control, Expr, IndexItem, Value, Vm, VmFault, apply_binary};
use crate::methods::resolve_signed_index;
use prpl_diag::{code, native};

fn invalid(line: usize) -> Control {
    Control::Fault(VmFault::new(code::F003, line, native::INDEX_OUT_OF_BOUNDS))
}

fn slot<'a>(base: &'a mut Value, key: &Value, line: usize) -> Result<&'a mut Value, Control> {
    if matches!(base, Value::InputList(_) | Value::FloatList(_)) {
        *base = std::mem::replace(base, Value::Null).materialize();
    }
    match (base, key) {
        (Value::List(items), Value::Int(i)) => {
            let pos = resolve_signed_index(*i, items.len()).ok_or_else(|| {
                Control::Fault(VmFault::new(
                    code::F003,
                    line,
                    prpl_diag::runtime::index_bounds(*i, items.len()),
                ))
            })?;
            Ok(&mut items[pos])
        }
        (Value::Record(fields), Value::Text(field) | Value::JsonText(field)) => {
            fields.get_mut(field).ok_or_else(|| invalid(line))
        }
        (Value::Record(_), _) => Err(Control::Fault(VmFault::new(
            code::F003,
            line,
            native::INDEX_MUST_BE_TEXT,
        ))),
        (Value::List(_), _) => Err(Control::Fault(VmFault::new(
            code::F003,
            line,
            native::INDEX_MUST_BE_INT,
        ))),
        _ => Err(invalid(line)),
    }
}
impl Vm<'_> {
    fn store_keys<'a>(
        &mut self,
        target: &'a Expr,
        keys: &mut Vec<Value>,
        line: usize,
    ) -> Result<&'a str, Control> {
        match target {
            Expr::Ident { name, .. } => Ok(name),
            Expr::Field { field, value, .. } => {
                let name = self.store_keys(value, keys, line)?;
                keys.push(Value::Text(field.clone()));
                Ok(name)
            }
            Expr::Index { value, indices, .. } => {
                let name = self.store_keys(value, keys, line)?;
                let [IndexItem::Single(key)] = indices.as_slice() else {
                    return Err(invalid(line));
                };
                keys.push(self.eval_expr(key)?);
                Ok(name)
            }
            _ => Err(invalid(line)),
        }
    }

    pub(super) fn store_nested(
        &mut self,
        target: &Expr,
        op: AssignOp,
        rhs: Value,
        line: usize,
    ) -> Result<Control, Control> {
        let mut keys = Vec::new();
        let name = self.store_keys(target, &mut keys, line)?;
        let mut root = self.lookup(name).ok_or_else(|| invalid(line))?;
        let mut leaf = &mut root;
        for key in &keys {
            leaf = slot(leaf, key, line)?;
        }
        *leaf = if let Some(bin) = op.binary() {
            apply_binary(bin, leaf, &rhs, line)?
        } else {
            rhs
        };
        self.check_store(name, &keys, leaf, line)?;
        if let (Value::Record(fields), Some(Value::Text(key) | Value::JsonText(key))) =
            (&mut root, keys.first())
        {
            let updated = fields.shift_remove(key).ok_or_else(|| invalid(line))?;
            return Ok(self.exec_record_assign(name, key.clone(), AssignOp::Set, updated, line));
        }
        self.assign_var(name, root);
        Ok(Control::Next)
    }
}
