//! Evaluate keys once and modify an isolated copy before updating the binding.
use super::{AssignOp, PirExpr, ValEmitter, assignment_operator};
use prpl_syntax::record_contract::RecordContract;
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub(super) struct StoreCheck<'a> {
    pub(super) contract: Option<&'a RecordContract>,
    pub(super) plan: Option<&'a prpl_syntax::range_guard::Guard>,
    pub(super) line: usize,
}

impl<'a> StoreCheck<'a> {
    pub(super) fn new(
        contract: Option<&'a RecordContract>,
        plan: Option<&'a prpl_syntax::range_guard::Guard>,
        line: usize,
    ) -> Self {
        Self {
            contract,
            plan,
            line,
        }
    }
}

impl ValEmitter<'_> {
    pub(super) fn emit_nested_store(
        &mut self,
        out: &mut String,
        pad: &str,
        target: &PirExpr,
        op: AssignOp,
        value: &PirExpr,
        guard: StoreCheck<'_>,
    ) {
        let StoreCheck {
            contract,
            plan,
            line,
        } = guard;
        let mut path = Vec::new();
        let mut node = target;
        while let PirExpr::Index { base, index, .. } = node {
            path.push(index);
            node = base;
        }
        let PirExpr::Var(name, _) = node else {
            return Self::invalid_store(out, pad, line);
        };
        let rv = self.emit_expr(out, value, pad);
        let rhs = self.fresh("rhs");
        let _ = writeln!(out, "{pad}prpl_val_t {rhs} = {rv};");
        let mut keys = Vec::new();
        for index in path.iter().rev() {
            let v = self.emit_expr(out, index, pad);
            let key = self.fresh("key");
            let _ = writeln!(out, "{pad}prpl_val_t {key} = {v};");
            keys.push(key);
        }
        let lhs = self.var_ref(name);
        let copy = self.fresh("copy");
        let _ = writeln!(out, "{pad}prpl_val_t {copy} = pv_clone({lhs});");
        let mut base = copy.clone();
        let Some((last, parents)) = keys.split_last() else {
            return Self::invalid_store(out, pad, line);
        };
        for key in parents {
            let next = self.fresh("parent");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {next} = pv_index({base}, {key}, {line});"
            );
            base = next;
        }
        if let Some(func) = assignment_operator(op) {
            let _ = writeln!(
                out,
                "{pad}{rhs} = {func}(pv_index({base}, {last}, {line}), {rhs}, {line});"
            );
        }
        if let Some(plan) = plan {
            if op == AssignOp::Set {
                let _ = writeln!(out, "{pad}(void)pv_index({base}, {last}, {line});");
            }
            self.check_store(out, pad, plan, &rhs, &keys, line);
        }
        let _ = writeln!(
            out,
            "{pad}if (!g_prpl_in_fault) pv_store_cloned({base}, {last}, {rhs}, {line});"
        );
        if let Some(contract) = contract {
            let key = &keys[0];
            let checked = self.fresh("checked");
            let _ = writeln!(
                out,
                "{pad}prpl_val_t {checked} = pv_index({copy}, {key}, {line});"
            );
            super::super::record_store::emit(out, pad, key, &checked, contract, line);
        }
        let _ = writeln!(out, "{pad}if (!g_prpl_in_fault) {lhs} = {copy};");
    }
}
