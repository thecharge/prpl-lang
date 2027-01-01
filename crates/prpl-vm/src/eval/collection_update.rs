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
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => false,
        };
        self.0 |= may_write;
        if !self.0 {
            walk_expr(self, expr);
        }
    }
}

pub(super) fn read_only(expr: &Expr) -> bool {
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
            (Some(k), Some(Value::Record(map))) if map.contains_key(k) => {
                let old_size = map.get(k).map_or(0, size_deep_value);
                retained = retained.saturating_sub(old_size);
                0
            }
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

    pub(super) fn local_field_value(&self, value: &Expr, field: &str) -> Option<Value> {
        match self.local_value(value)? {
            Value::Record(fields) => fields.get(field).cloned(),
            Value::List(items) => match field {
                "len" => Some(Value::Int(i64::try_from(items.len()).unwrap_or(i64::MAX))),
                "is_empty" => Some(Value::Bool(items.is_empty())),
                "first" => Some(items.first().cloned().unwrap_or(Value::Null)),
                "last" => Some(items.last().cloned().unwrap_or(Value::Null)),
                _ => None,
            },
            _ => None,
        }
    }

    fn eval_list_len_intrinsic(&self, callee: &Expr, args: &[(bool, Expr)]) -> Option<Value> {
        let Expr::Ident { name, .. } = callee else {
            return None;
        };
        if name != "len" || self.functions.contains_key(name) || self.lexical_value(name).is_some()
        {
            return None;
        }
        let [(false, arg)] = args else {
            return None;
        };
        let n = match self.local_value(arg)? {
            Value::List(items) => items.len(),
            Value::InputList(items) => items.len(),
            Value::FloatList(items) => items.len(),
            _ => return None,
        };
        Some(Value::Int(i64::try_from(n).unwrap_or(i64::MAX)))
    }

    pub(super) fn eval_list_intrinsic(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
    ) -> Result<Option<Value>, Control> {
        if let Some(len) = self.eval_list_len_intrinsic(callee, args) {
            return Ok(Some(len));
        }
        let Expr::Field { value, field, .. } = callee else {
            return Ok(None);
        };
        let Expr::Ident { name, .. } = value.as_ref() else {
            return Ok(None);
        };
        if field != "get" || !matches!(self.lexical_value(name), Some(Value::List(_))) {
            return Ok(None);
        }
        let [(false, idx_expr)] = args else {
            return Ok(None);
        };
        if !read_only(idx_expr) {
            return Ok(None);
        }
        if let Value::Int(i) = self.eval_expr(idx_expr)?
            && let Some(Value::List(items)) = self.lexical_value(name)
        {
            return Ok(Some(
                crate::methods::resolve_signed_index(i, items.len())
                    .map_or(Value::Null, |at| items[at].clone()),
            ));
        }
        Ok(None)
    }

    pub(super) fn eval_readonly_list_index(
        &mut self,
        value: &Expr,
        indices: &[prpl_syntax::ast::IndexItem],
    ) -> Result<Option<Value>, Control> {
        let [prpl_syntax::ast::IndexItem::Single(idx_expr)] = indices else {
            return Ok(None);
        };
        if self.local_value(value).is_none() || !read_only(idx_expr) {
            return Ok(None);
        }
        let Value::Int(i) = self.eval_expr(idx_expr)? else {
            return Ok(None);
        };
        let found = match self.local_value(value) {
            Some(Value::List(items)) => {
                crate::methods::resolve_signed_index(i, items.len()).map(|at| items[at].clone())
            }
            Some(Value::InputList(items)) => {
                crate::methods::resolve_signed_index(i, items.len()).map(|at| items[at].clone())
            }
            Some(Value::FloatList(items)) => crate::methods::resolve_signed_index(i, items.len())
                .map(|at| Value::Float(items[at])),
            _ => None,
        };
        Ok(found)
    }
}

#[cfg(test)]
mod readonly_index_tests {
    use crate::{VmConfig, run_program};
    use prpl_syntax::parse;

    #[test]
    fn readonly_list_and_float_index_handles_in_bounds_negative_and_oob() {
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-vm/collection_update_readonly_list_and_float_index_handles_in_bounds_.prpl"
        ));
        let parsed = parse(src, "ro_idx.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let out = run_program(&parsed.program, &VmConfig::default());
        assert!(out.fault.is_none(), "{:?}", out.fault);
        assert_eq!(out.stdout.trim(), "10 30 20 30 null 1.5 1.5");

        let fast_path = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-vm/collection_update_readonly_list_and_float_index_handles_in_bounds__2.prpl"
        ));
        let pf = parse(fast_path, "fast_path.prpl");
        assert!(pf.diags.is_empty(), "{:?}", pf.diags);
        let of = run_program(&pf.program, &VmConfig::default());
        assert!(of.fault.is_none(), "{:?}", of.fault);
        assert_eq!(of.stdout.trim(), "410800");
    }

    #[test]
    fn direct_local_field_and_len_intrinsics_cover_fast_and_shadowed_paths() {
        use super::Vm;
        use crate::value::Value;
        use indexmap::IndexMap;
        use prpl_syntax::ast::Expr;

        let cfg = VmConfig::default();
        let mut vm = Vm::new(&cfg);
        let mut rec = IndexMap::new();
        rec.insert("a".to_owned(), Value::Int(11));
        vm.scopes[0].insert("rec".to_owned(), Value::Record(rec));
        vm.scopes[0].insert(
            "xs".to_owned(),
            Value::List(vec![Value::Int(10), Value::Int(20), Value::Int(30)]),
        );
        vm.scopes[0].insert("empty".to_owned(), Value::List(vec![]));

        let ident = |name: &str| Expr::Ident {
            name: name.to_owned(),
            line: 1,
            span: None,
            mut_arg: false,
        };
        assert_eq!(
            vm.local_field_value(&ident("rec"), "a"),
            Some(Value::Int(11))
        );
        assert_eq!(
            vm.local_field_value(&ident("xs"), "len"),
            Some(Value::Int(3))
        );
        assert_eq!(
            vm.local_field_value(&ident("xs"), "is_empty"),
            Some(Value::Bool(false))
        );
        assert_eq!(
            vm.local_field_value(&ident("empty"), "is_empty"),
            Some(Value::Bool(true))
        );
        assert_eq!(
            vm.local_field_value(&ident("xs"), "first"),
            Some(Value::Int(10))
        );
        assert_eq!(
            vm.local_field_value(&ident("xs"), "last"),
            Some(Value::Int(30))
        );
        assert_eq!(
            vm.local_field_value(&ident("empty"), "first"),
            Some(Value::Null)
        );
        assert_eq!(
            vm.local_field_value(&ident("empty"), "last"),
            Some(Value::Null)
        );

        let len_args = [(false, ident("xs"))];
        assert_eq!(
            vm.eval_list_intrinsic(&ident("len"), &len_args).unwrap(),
            Some(Value::Int(3))
        );
        assert_eq!(
            vm.eval_list_intrinsic(&ident("other"), &len_args).unwrap(),
            None
        );

        let shadow_fn = parse(
            "fn len(x) { return 99 }\nlet xs = [1, 2, 3]\nprint(len(xs))\n",
            "s.prpl",
        );
        let out_fn = run_program(&shadow_fn.program, &VmConfig::default());
        assert!(out_fn.fault.is_none(), "{:?}", out_fn.fault);
        assert_eq!(out_fn.stdout.trim(), "99");

        vm.scopes[0].insert("len".to_owned(), Value::Int(1));
        assert_eq!(
            vm.eval_list_intrinsic(&ident("len"), &len_args).unwrap(),
            None
        );
    }

    fn ident_expr(name: &str) -> prpl_syntax::ast::Expr {
        prpl_syntax::ast::Expr::Ident {
            name: name.to_owned(),
            line: 1,
            span: None,
            mut_arg: false,
        }
    }

    fn int_expr(value: i64) -> prpl_syntax::ast::Expr {
        prpl_syntax::ast::Expr::Int {
            value,
            unsigned_pattern: false,
            unit: None,
            line: 1,
        }
    }

    #[test]
    fn direct_list_get_intrinsic_covers_all_branches() {
        use super::Vm;
        use crate::value::Value;
        use prpl_syntax::ast::{BinOp, Expr};

        let cfg = VmConfig::default();
        let mut vm = Vm::new(&cfg);
        vm.scopes[0].insert(
            "xs".to_owned(),
            Value::List(vec![Value::Int(10), Value::Int(20), Value::Int(30)]),
        );
        vm.scopes[0].insert("num".to_owned(), Value::Int(5));

        let field_call = |recv: &str, field: &str| Expr::Field {
            value: Box::new(ident_expr(recv)),
            field: field.to_owned(),
            line: 1,
            span: None,
        };
        let impure = Expr::Call {
            callee: Box::new(ident_expr("side_effect")),
            args: vec![],
            line: 1,
        };
        let rem_zero = Expr::Binary {
            op: BinOp::Rem,
            left: Box::new(int_expr(1)),
            right: Box::new(int_expr(0)),
            line: 1,
        };

        assert_eq!(
            vm.eval_list_intrinsic(&field_call("xs", "get"), &[(false, int_expr(1))])
                .unwrap(),
            Some(Value::Int(20))
        );
        assert_eq!(
            vm.eval_list_intrinsic(&field_call("xs", "get"), &[(false, int_expr(-1))])
                .unwrap(),
            Some(Value::Int(30))
        );
        assert_eq!(
            vm.eval_list_intrinsic(&field_call("xs", "get"), &[(false, int_expr(9))])
                .unwrap(),
            Some(Value::Null)
        );
        assert_eq!(
            vm.eval_list_intrinsic(&field_call("xs", "push"), &[(false, int_expr(1))])
                .unwrap(),
            None
        );
        assert_eq!(
            vm.eval_list_intrinsic(&field_call("num", "get"), &[(false, int_expr(0))])
                .unwrap(),
            None
        );
        assert_eq!(
            vm.eval_list_intrinsic(&field_call("xs", "get"), &[(false, impure)])
                .unwrap(),
            None
        );
        assert!(
            vm.eval_list_intrinsic(&field_call("xs", "get"), &[(false, rem_zero)])
                .is_err()
        );
    }

    #[test]
    fn direct_readonly_index_covers_all_branches() {
        use super::Vm;
        use crate::value::Value;
        use prpl_syntax::ast::{BinOp, Expr, IndexItem};

        let cfg = VmConfig::default();
        let mut vm = Vm::new(&cfg);
        vm.scopes[0].insert(
            "xs".to_owned(),
            Value::List(vec![Value::Int(10), Value::Int(20), Value::Int(30)]),
        );
        let impure = Expr::Call {
            callee: Box::new(ident_expr("side_effect")),
            args: vec![],
            line: 1,
        };
        let rem_zero = Expr::Binary {
            op: BinOp::Rem,
            left: Box::new(int_expr(1)),
            right: Box::new(int_expr(0)),
            line: 1,
        };

        assert_eq!(
            vm.eval_readonly_list_index(&ident_expr("xs"), &[IndexItem::Single(int_expr(0))])
                .unwrap(),
            Some(Value::Int(10))
        );
        assert_eq!(
            vm.eval_readonly_list_index(&int_expr(1), &[IndexItem::Single(int_expr(0))])
                .unwrap(),
            None
        );
        assert_eq!(
            vm.eval_readonly_list_index(&ident_expr("xs"), &[IndexItem::Single(impure)])
                .unwrap(),
            None
        );
        assert!(
            vm.eval_readonly_list_index(&ident_expr("xs"), &[IndexItem::Single(rem_zero)])
                .is_err()
        );
    }

    #[test]
    fn map_set_overwrite_reuses_budget_without_double_charging() {
        use super::Vm;
        use crate::value::{Bindings, Value};
        use indexmap::IndexMap;
        use prpl_syntax::ast::Expr;

        let cfg = VmConfig::default();
        let mut vm = Vm::new(&cfg);
        let payload = Value::List(vec![Value::Int(1); 100]);
        let mut map = IndexMap::new();
        map.insert("k".to_owned(), payload.clone());
        vm.scopes[0].insert("m".to_owned(), Value::Record(map));
        vm.scopes[0].insert("p".to_owned(), payload);
        vm.scopes[0].insert("k1".to_owned(), Value::Text("k".to_owned()));
        vm.scopes[0].insert("k2".to_owned(), Value::Text("new_k".to_owned()));
        vm.scopes.push(Bindings::default());
        vm.regions.enter(vm.live_bytes, "tree");
        vm.regions.charge(5000);

        let ident = |name: &str| Expr::Ident {
            name: name.to_owned(),
            line: 1,
            span: None,
            mut_arg: false,
        };
        let val = ident("p");

        let before = vm.live_bytes;
        vm.extend_binding(0, "m", Some(&ident("k1")), &val, 1)
            .unwrap();
        assert_eq!(vm.live_bytes, before);
        assert_eq!(vm.regions.leave(vm.live_bytes, 0), 5000);

        vm.regions.enter(vm.live_bytes, "tree");
        vm.regions.charge(5000);
        vm.extend_binding(0, "m", Some(&ident("k2")), &val, 1)
            .unwrap();
        assert_eq!(vm.live_bytes, before + 8);
        assert!(vm.regions.leave(vm.live_bytes, 0) < 5000);
    }
}
