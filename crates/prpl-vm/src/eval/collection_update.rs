//! Move evaluated values directly into their lexical binding. A VM list or record
//! owns its buffer, and other bindings, closures and workers retain separate values.
use super::{Control, Vm};
use crate::value::{Value, sets, show_value, size_deep_value};
use prpl_syntax::ast::{AssignOp, Expr, Stmt};
use prpl_syntax::visitor::{AstVisitor, walk_expr};

/// Do not delay a read of the original map past a possible change to its binding.
#[derive(Default)]
struct MayWrite(bool);

impl AstVisitor for MayWrite {
    fn visit_stmt(&mut self, _: &Stmt) {
        self.0 = true;
    }

    fn visit_expr(&mut self, expr: &Expr) {
        let may_write = match expr {
            Expr::Call { callee, .. } => !matches!(callee.as_ref(),
                Expr::Field { value, field, .. }
                    if matches!(value.as_ref(), Expr::Ident { name, .. } if name == "map")
                        && matches!(field.as_str(), "get" | "has" | "len")),
            Expr::Pipe { .. } | Expr::As { .. } => true,
            _ => false,
        };
        self.0 |= may_write;
        if !self.0 {
            walk_expr(self, expr);
        }
    }
}

fn read_only(expr: &Expr) -> bool {
    let mut effects = MayWrite::default();
    effects.visit_expr(expr);
    !effects.0
}

impl Vm<'_> {
    fn set_module(&self) -> bool {
        !self.enums.contains_key("set") && self.lexical_value("set").is_none()
    }

    fn set_argument<'a>(
        &self,
        target: &str,
        callee: &Expr,
        args: &'a [(bool, Expr)],
    ) -> Option<&'a Expr> {
        let Expr::Field { value, field, .. } = callee else {
            return None;
        };
        let [(false, Expr::Ident { name: from, .. }), (false, item)] = args else {
            return None;
        };
        (from == target
            && field == "add"
            && matches!(value.as_ref(), Expr::Ident { name, .. } if name == "set")
            && self.set_module()
            && read_only(item))
        .then_some(item)
    }

    pub(super) fn set_read(
        &mut self,
        method: &str,
        args: &[(bool, Expr)],
    ) -> Result<Option<Value>, Control> {
        let Some((false, Expr::Ident { name, .. })) = args.first() else {
            return Ok(None);
        };
        let Some(index) = self
            .writable_collection(name, false)
            .filter(|_| self.set_module())
        else {
            return Ok(None);
        };
        let needle = match &args[1..] {
            [] if method == "len" => None,
            [(false, needle)] if method == "has" && read_only(needle) => {
                Some(self.eval_expr(needle)?)
            }
            _ => return Ok(None),
        };
        let scope = &self.scopes[index];
        let Some(Value::List(items)) = scope.get(name) else {
            unreachable!("read-only set argument")
        };
        Ok(Some(match needle {
            None => Value::Int(i64::try_from(items.len()).expect("VM list length")),
            Some(item) => Value::Bool(
                scope
                    .index(name)
                    .map_or_else(|| sets::contains(items, &item), |keys| keys.contains(&item)),
            ),
        }))
    }

    fn insert_set(
        &mut self,
        index: usize,
        name: &str,
        item: &Expr,
        line: usize,
    ) -> Result<Control, Control> {
        let value = self.eval_expr(item)?;
        let scope = &self.scopes[index];
        let Some(Value::List(items)) = scope.get(name) else {
            unreachable!("read-only set argument")
        };
        let exists = scope.index(name).map_or_else(
            || sets::contains(items, &value),
            |keys| keys.contains(&value),
        );
        if !exists {
            self.charge_alloc(8, line)?;
            self.regions.promote(
                self.live_bytes,
                self.scopes.len() - index - 1,
                size_deep_value(&value) + 8,
            );
        }
        let Some((Value::List(items), keys)) = self.scopes[index].indexed_mut(name) else {
            unreachable!("checked set binding")
        };
        keys.add(items, value);
        Ok(Control::Next)
    }

    fn map_module(&self) -> bool {
        !self.enums.contains_key("map") && self.lexical_value("map").is_none()
    }

    pub(super) fn map_read(
        &mut self,
        method: &str,
        args: &[(bool, Expr)],
    ) -> Result<Option<Value>, Control> {
        let Some((false, Expr::Ident { name, .. })) = args.first() else {
            return Ok(None);
        };
        if !self.map_module() || !matches!(self.lexical_value(name), Some(Value::Record(_))) {
            return Ok(None);
        }
        let key = match &args[1..] {
            [] if method == "len" => None,
            [(false, key)] if method != "len" && read_only(key) => {
                Some(show_value(&self.eval_expr(key)?))
            }
            _ => return Ok(None),
        };
        let Some(Value::Record(map)) = self.lexical_value(name) else {
            unreachable!("read-only map key")
        };
        Ok(Some(match key {
            None => Value::Int(i64::try_from(map.len()).expect("map fits the VM address space")),
            Some(k) if method == "has" => Value::Bool(map.contains_key(&k)),
            Some(k) => map.get(&k).cloned().unwrap_or(Value::Null),
        }))
    }

    pub(super) fn collection_update(
        &mut self,
        target: &Expr,
        op: AssignOp,
        rhs: &Expr,
        line: usize,
    ) -> Option<Control> {
        let (Expr::Ident { name: target, .. }, AssignOp::Set, Expr::Call { callee, args, .. }) =
            (target, op, rhs)
        else {
            return None;
        };
        if let Some(item) = self.set_argument(target, callee, args) {
            let index = self.writable_collection(target, false)?;
            return Some(
                self.insert_set(index, target, item, line)
                    .unwrap_or_else(|err| err),
            );
        }
        let (key, item) = self.collection_args(target, callee, args)?;
        let index = self.writable_collection(target, key.is_some())?;
        if key.is_none()
            && self.scopes[index]
                .guard(target)
                .is_some_and(|g| g.item().is_none())
        {
            // A length limit needs the length after the append.
            return None;
        }
        Some(
            self.extend_binding(index, target, key, item, line)
                .unwrap_or_else(|error| error),
        )
    }

    fn collection_args<'a>(
        &self,
        target: &str,
        callee: &Expr,
        args: &'a [(bool, Expr)],
    ) -> Option<(Option<&'a Expr>, &'a Expr)> {
        let Expr::Field { value, field, .. } = callee else {
            return None;
        };
        let Expr::Ident { name, .. } = value.as_ref() else {
            return None;
        };
        let (key, item) = match (field.as_str(), args) {
            ("push", [(false, item)]) if name == target && read_only(item) => (None, item),
            (
                "set",
                [
                    (false, Expr::Ident { name: from, .. }),
                    (false, key),
                    (false, item),
                ],
            ) if name == "map"
                && from == target
                && self.map_module()
                && read_only(key)
                && read_only(item) =>
            {
                (Some(key), item)
            }
            _ => return None,
        };
        Some((key, item))
    }

    fn writable_collection(&self, target: &str, map: bool) -> Option<usize> {
        let first = self.call_base.max(self.globals_index);
        let index = (0..self.scopes.len()).rev().find(|&at| {
            (at >= first || at == self.globals_index) && self.scopes[at].contains_key(target)
        })?;
        let scope = &self.scopes[index];
        if scope.limits(target).is_some()
            || scope.record(target).is_some()
            || !matches!(
                (map, scope.get(target)?),
                (false, Value::List(_)) | (true, Value::Record(_))
            )
        {
            return None;
        }
        Some(index)
    }

    fn extend_binding(
        &mut self,
        index: usize,
        name: &str,
        key: Option<&Expr>,
        item: &Expr,
        line: usize,
    ) -> Result<Control, Control> {
        let key = key
            .map(|expr| self.eval_expr(expr).map(|v| show_value(&v)))
            .transpose()?;
        let value = self.eval_expr(item)?;
        if key.is_none()
            && let Some(guard) = self.scopes[index].guard(name)
        {
            crate::validate::guards::check(guard, &value, &[Value::Int(0)], line)?;
        }
        let mut retained = size_deep_value(&value);
        let bytes = match (&key, self.scopes[index].get(name)) {
            (None, Some(Value::List(_))) => 8,
            (Some(k), Some(Value::Record(map))) if map.contains_key(k) => 0,
            (Some(k), Some(Value::Record(_))) => {
                retained += 16 + k.len() as u64;
                8
            }
            _ => {
                return Err(Control::Fault(crate::value::VmFault::new(
                    prpl_diag::code::F003,
                    line,
                    prpl_diag::runtime::COLLECTION_CHANGED,
                )));
            }
        };
        self.charge_alloc(bytes, line)?;
        match (key, self.scopes[index].get_mut(name)) {
            (None, Some(Value::List(items))) => items.push(value),
            (Some(key), Some(Value::Record(map))) => {
                map.insert(key, value);
            }
            _ => unreachable!("checked collection binding"),
        }
        self.regions.promote(
            self.live_bytes,
            self.scopes.len() - index - 1,
            retained + bytes,
        );
        Ok(Control::Next)
    }
}
