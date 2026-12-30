use super::{AssignOp, Control, Expr, Pattern, Value, Vm, VmFault, apply_binary};
use crate::validate::guards;
use prpl_syntax::range_guard::Guard;

impl Vm<'_> {
    pub(in crate::eval) fn inferred_guard(&self, expr: &Expr) -> Option<Guard> {
        Guard::inherited(
            expr,
            |n| self.write_guard(n),
            |n| self.result_type(n),
            |n| self.records.get(n),
            |n| !self.functions.contains_key(n) && self.lexical_value(n).is_none(),
        )
    }

    pub(crate) fn result_type(&self, n: &str) -> Option<&prpl_syntax::ast::RetType> {
        if self.lexical_value(n).is_some() {
            return None;
        }
        let mut types = self
            .functions
            .get(n)?
            .iter()
            .map(|f| f.ret.as_ref().filter(|r| !r.is_yield));
        let ty = types.next()??;
        types.all(|t| t == Some(ty)).then_some(ty)
    }

    pub(in crate::eval) fn list_change_guard(&self, callee: &Expr) -> Option<Guard> {
        let Expr::Field { value, field, .. } = callee else {
            return None;
        };
        if !matches!(field.as_str(), "push" | "concat") {
            return None;
        }
        self.inferred_guard(value)?.sequence()
    }

    pub(in crate::eval) fn write_guard(&self, name: &str) -> Option<&Guard> {
        self.lexical_scopes()
            .find(|scope| scope.contains_key(name))?
            .guard(name)
    }

    pub(in crate::eval) fn retain_guard(&mut self, pat: &Pattern, guard: Option<Guard>) {
        if let (Some(guard), Some(scope)) = (guard, self.scopes.last_mut()) {
            guard.bind(pat, &mut |name, part| scope.set_guard(name, part));
        }
    }

    pub(super) fn check_store(
        &self,
        name: &str,
        path: &[Value],
        value: &Value,
        line: usize,
    ) -> Result<(), Control> {
        if let Some(guard) = self.write_guard(name) {
            guards::check(guard, value, path, line)?;
        }
        Ok(())
    }

    pub(super) fn exec_record_assign(
        &mut self,
        name: &str,
        key: String,
        op: AssignOp,
        rhs: Value,
        line: usize,
    ) -> Control {
        let Some(Value::Record(mut fields)) = self.lookup(name) else {
            return Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                prpl_diag::native::INDEX_MUST_BE_INT,
            ));
        };
        let next = if let Some(bin) = op.binary() {
            let current = fields.get(&key).unwrap_or(&Value::Null);
            match apply_binary(bin, current, &rhs, line) {
                Ok(value) => value,
                Err(fault) => return fault,
            }
        } else {
            rhs
        };
        let invalid = self
            .lexical_scopes()
            .find(|scope| scope.contains_key(name))
            .and_then(|scope| scope.record(name))
            .is_some_and(|contract| {
                !contract
                    .for_key(&key)
                    .iter()
                    .any(|entry| crate::validate::matches_entry(&next, entry))
            });
        if invalid {
            return Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                prpl_diag::runtime::invalid_record_field(&key),
            ));
        }
        if let Some(guard) = self.write_guard(name)
            && let Err(fault) = guards::check(guard, &next, &[Value::Text(key.clone())], line)
        {
            return fault;
        }
        fields.insert(key, next);
        let updated = Value::Record(fields);
        if let Err(fault) = self.check_assign_contract(name, &updated, line) {
            return fault;
        }
        self.assign_var(name, updated);
        Control::Next
    }

    pub(super) fn exec_index_assign(
        &mut self,
        name: &str,
        idx_expr: &Expr,
        op: AssignOp,
        rhs: Value,
        line: usize,
    ) -> Control {
        let idx_val = match self.eval_expr(idx_expr) {
            Ok(Value::Text(key) | Value::JsonText(key)) => {
                return self.exec_record_assign(name, key, op, rhs, line);
            }
            Ok(Value::Int(i)) => i,
            Ok(_) => {
                return Control::Fault(VmFault::new(
                    prpl_diag::code::F003,
                    line,
                    prpl_diag::native::INDEX_MUST_BE_INT,
                ));
            }
            Err(c) => return c,
        };
        let Some(Value::List(mut xs)) = self.lookup(name).map(Value::materialize) else {
            return Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                if matches!(self.lexical_value(name), Some(Value::Record(_))) {
                    prpl_diag::native::INDEX_MUST_BE_TEXT
                } else {
                    prpl_diag::native::INDEX_OUT_OF_BOUNDS
                },
            ));
        };
        let Some(u_idx) = crate::methods::resolve_signed_index(idx_val, xs.len()) else {
            return Control::Fault(VmFault::new(
                prpl_diag::code::F003,
                line,
                prpl_diag::runtime::index_bounds(idx_val, xs.len()),
            ));
        };
        xs[u_idx] = if let Some(bin) = op.binary() {
            match apply_binary(bin, &xs[u_idx], &rhs, line) {
                Ok(value) => value,
                Err(fault) => return fault,
            }
        } else {
            rhs
        };
        if let Err(fault) = self.check_store(name, &[Value::Int(idx_val)], &xs[u_idx], line) {
            return fault;
        }
        let updated = Value::List(xs);
        if let Err(fault) = self.check_assign_contract(name, &updated, line) {
            return fault;
        }
        self.assign_var(name, updated);
        Control::Next
    }
}
