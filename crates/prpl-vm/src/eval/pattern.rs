//! Pattern binding, `is` target matching, lexical scope lookup/mutation, and `any()` synthesis.

use super::{Control, Vm};
use crate::value::{Value, size_deep_value};
use indexmap::IndexMap;
use prpl_syntax::ast::{
    Expr, GuardScalar, IsTarget, LimitBound, ListPatItem, Pattern, RecPatField, RecordFieldInit,
    TypeExpr,
};

impl Vm<'_> {
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn gen_any_for_limits(
        &mut self,
        base: &TypeExpr,
        lo: Option<&LimitBound>,
        hi: Option<&LimitBound>,
    ) -> Value {
        if let TypeExpr::Named { path, .. } = base
            && path.last().map(String::as_str) == Some("text")
        {
            let min_len = match lo {
                Some(LimitBound::Int(v)) => usize::try_from((*v).max(0)).unwrap_or(0),
                _ => 0,
            };
            let max_len = match hi {
                Some(LimitBound::Int(v)) => usize::try_from((*v).max(0)).unwrap_or(16),
                _ => min_len.max(16),
            };
            let span = max_len.saturating_sub(min_len) + 1;
            let len = min_len + (usize::try_from(self.next_rand()).unwrap_or(0) % span.max(1));
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                let c = b'a' + u8::try_from(self.next_rand() % 26).unwrap_or(0);
                s.push(c as char);
            }
            return Value::Text(s);
        }
        let lo_i = match lo {
            Some(LimitBound::Int(v)) => *v,
            _ => -100,
        };
        let hi_i = match hi {
            Some(LimitBound::Int(v)) => *v,
            _ => 100,
        };
        if lo_i >= hi_i {
            return Value::Int(lo_i);
        }
        let span = u128::from(lo_i.abs_diff(hi_i)) + 1;
        let off = u64::try_from(u128::from(self.next_rand()) % span).unwrap_or(0);
        Value::Int(lo_i.wrapping_add(off.cast_signed()))
    }

    pub(super) fn gen_any_for_type(&mut self, te: &TypeExpr) -> Value {
        match te {
            TypeExpr::Limits { base, lo, hi, .. } => {
                self.gen_any_for_limits(base, lo.as_ref(), hi.as_ref())
            }
            TypeExpr::Named { path, .. } => {
                let name = path.last().map_or("", String::as_str);
                match name {
                    "int" | "i64" | "i32" | "u64" | "u32" | "usize" => {
                        let r = self.next_rand() % 201;
                        Value::Int(r.cast_signed() - 100)
                    }
                    "float" | "f64" | "f32" => {
                        let r =
                            f64::from(u32::try_from(self.next_rand() % 1000).unwrap_or(0)) / 10.0;
                        Value::Float(r)
                    }
                    "bool" => Value::Bool(self.next_rand().is_multiple_of(2)),
                    "text" => {
                        let len = usize::try_from(self.next_rand() % 8).unwrap_or(0) + 1;
                        let mut s = String::with_capacity(len);
                        for _ in 0..len {
                            s.push(
                                (b'a' + u8::try_from(self.next_rand() % 26).unwrap_or(0)) as char,
                            );
                        }
                        Value::Text(s)
                    }
                    other => {
                        if let Some(td) = self.records.get(other).cloned() {
                            self.gen_any_for_type(&td.ty)
                        } else {
                            Value::Int(0)
                        }
                    }
                }
            }
            TypeExpr::Record(fields) => {
                let mut map = IndexMap::new();
                for f in fields {
                    let v = self.gen_any_for_type(&f.ty);
                    map.insert(f.name.clone(), v);
                }
                Value::Record(map)
            }
            TypeExpr::Optional(inner) => {
                if self.next_rand().is_multiple_of(4) {
                    Value::Null
                } else {
                    self.gen_any_for_type(inner)
                }
            }
            TypeExpr::List(inner) => {
                let n = usize::try_from(self.next_rand() % 4).unwrap_or(0);
                let mut xs = Vec::with_capacity(n);
                for _ in 0..n {
                    xs.push(self.gen_any_for_type(inner));
                }
                Value::List(xs)
            }
            _ => Value::Int(0),
        }
    }

    pub(super) fn eval_factory_record(
        &mut self,
        te: &TypeExpr,
        fields: &[RecordFieldInit],
    ) -> Result<Value, Control> {
        let mut map = match self.gen_any_for_type(te) {
            Value::Record(m) => m,
            _ => IndexMap::new(),
        };
        for f in fields {
            match f {
                RecordFieldInit::Spread(e) if is_any_call(e) => {}
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(src) = self.eval_expr(e)? {
                        for (k, v) in src {
                            map.insert(k, v);
                        }
                    }
                }
                RecordFieldInit::Field { name, value } => {
                    let v = self.eval_expr(value)?;
                    map.insert(name.clone(), v);
                }
            }
        }
        Ok(Value::Record(map))
    }

    pub(super) fn bind_pattern(&mut self, pat: &Pattern, val: Value) {
        match pat {
            Pattern::Ident(n) if n != "_" => {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(n.clone(), val);
                }
            }
            Pattern::List(items) => self.bind_list_pattern(items, val),
            Pattern::Record(fields) => self.bind_record_pattern(fields, val),
            Pattern::Ident(_) => {}
        }
    }

    fn bind_list_pattern(&mut self, items: &[ListPatItem], val: Value) {
        let elems = match val {
            Value::List(xs) => xs,
            _ => Vec::new(),
        };
        let Some(rest_pos) = items
            .iter()
            .position(|it| matches!(it, ListPatItem::Rest(_)))
        else {
            for (i, item) in items.iter().enumerate() {
                self.bind_list_item(item, elems.get(i).cloned().unwrap_or(Value::Null));
            }
            return;
        };
        let suffix_len = items.len() - rest_pos - 1;
        let rest_end = elems.len().saturating_sub(suffix_len).max(rest_pos);
        for (i, item) in items[..rest_pos].iter().enumerate() {
            self.bind_list_item(item, elems.get(i).cloned().unwrap_or(Value::Null));
        }
        if let ListPatItem::Rest(name) = &items[rest_pos]
            && name != "_"
        {
            let slice = elems
                .get(rest_pos..rest_end.min(elems.len()))
                .map_or_else(Vec::new, ToOwned::to_owned);
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(name.clone(), Value::List(slice));
            }
        }
        for (j, item) in items[rest_pos + 1..].iter().enumerate() {
            let idx = rest_end + j;
            self.bind_list_item(item, elems.get(idx).cloned().unwrap_or(Value::Null));
        }
    }

    fn bind_record_pattern(&mut self, fields: &[RecPatField], val: Value) {
        let mut map = match val {
            Value::Record(m) => m,
            _ => IndexMap::new(),
        };
        for f in fields {
            match f {
                RecPatField::Field { name, pat, default } => {
                    let mut v = map.shift_remove(name).unwrap_or(Value::Null);
                    if v == Value::Null
                        && let Some(def) = default
                        && let Ok(dv) = self.eval_expr(def)
                    {
                        v = dv;
                    }
                    self.bind_pattern(pat, v);
                }
                RecPatField::Rest(name) => {
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.insert(name.clone(), Value::Record(std::mem::take(&mut map)));
                    }
                }
            }
        }
    }

    fn bind_list_item(&mut self, item: &ListPatItem, mut v: Value) {
        if let ListPatItem::Item { pat, default } = item {
            if v == Value::Null
                && let Some(def) = default
                && let Ok(dv) = self.eval_expr(def)
            {
                v = dv;
            }
            self.bind_pattern(pat, v);
        }
    }

    pub(super) fn lookup(&self, name: &str) -> Option<Value> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    pub(super) fn assign_var(&mut self, name: &str, val: Value) {
        let promoted_bytes = size_deep_value(&val);
        let depth = self.scopes.len();
        for (rev_idx, scope) in self.scopes.iter_mut().rev().enumerate() {
            if scope.contains_key(name) {
                scope.insert(name.to_owned(), val);
                // S-MEM-5: assigning into an older scope promotes the value's bytes out of the current scope
                if rev_idx > 0 && self.scope_bytes.len() > 1 {
                    let last = self.scope_bytes.len() - 1;
                    let moved = promoted_bytes.min(self.scope_bytes[last]);
                    self.scope_bytes[last] -= moved;
                    let target_mem = last.saturating_sub(rev_idx.min(depth - 1));
                    if let Some(slot) = self.scope_bytes.get_mut(target_mem) {
                        *slot += moved;
                    }
                }
                return;
            }
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), val);
        }
    }
}

impl Vm<'_> {
    pub(super) fn matches_type(
        &self,
        val: &Value,
        target: &IsTarget,
        bindings: &mut Vec<(Pattern, Value)>,
    ) -> bool {
        if let IsTarget::Named { path, .. } = target
            && let [name] = path.as_slice()
            && let Some(td) = self.records.get(name)
            && let TypeExpr::Record(fields) = &td.ty
        {
            let Value::Record(values) = val else {
                return false;
            };
            return fields.iter().all(|field| match values.get(&field.name) {
                None | Some(Value::Null) => field.optional,
                Some(value) => matches!(
                    (field.guard_scalar(), value),
                    (Some(GuardScalar::Text), Value::Text(_))
                        | (Some(GuardScalar::Bool), Value::Bool(_))
                        | (Some(GuardScalar::Int), Value::Int(_))
                        | (Some(GuardScalar::Float), Value::Float(_))
                ),
            });
        }
        match_is_target(val, target, bindings)
    }
}

pub(super) fn match_is_target(
    val: &Value,
    target: &IsTarget,
    bindings: &mut Vec<(Pattern, Value)>,
) -> bool {
    match target {
        IsTarget::Null => matches!(val, Value::Null),
        IsTarget::Named {
            path,
            bindings: pats,
        } => {
            if path.len() == 2 {
                if let Value::Enum {
                    enum_name,
                    variant,
                    fields,
                } = val
                    && *enum_name == path[0]
                    && *variant == path[1]
                {
                    for (p, f) in pats.iter().zip(fields.iter()) {
                        bindings.push((p.clone(), f.clone()));
                    }
                    return true;
                }
                if let Value::Err { kind, fields, .. } = val
                    && *kind == path[0]
                    && path[1] == "Full"
                {
                    let ordered = [
                        fields.get("needed").cloned().unwrap_or(Value::Int(0)),
                        fields.get("limit").cloned().unwrap_or(Value::Int(0)),
                    ];
                    for (p, f) in pats.iter().zip(ordered) {
                        bindings.push((p.clone(), f));
                    }
                    return true;
                }
                return false;
            }
            match path.first().map(String::as_str) {
                Some("int") => matches!(val, Value::Int(_)),
                Some("float") => matches!(val, Value::Float(_)),
                Some("text") => matches!(val, Value::Text(_)),
                Some("bool") => matches!(val, Value::Bool(_)),
                Some(kind) => matches!(
                    val,
                    Value::Err { kind: k, .. } | Value::Enum { enum_name: k, .. } if k == kind
                ),
                None => false,
            }
        }
    }
}

pub(super) fn is_any_call(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, .. }
            if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
    )
}
