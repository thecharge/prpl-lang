//! Runtime `as` validation helpers for CSV, JSON, records, `limits`, and `check` (`Task 5.4`).

use crate::eval::{Vm, json_to_value, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{data, json, unicode_scalar_len};
use prpl_syntax::ast::{LimitBound, TypeArg, TypeExpr};
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(crate) fn validate_as(&mut self, val: Value, ty: &TypeExpr, field_path: &str) -> Value {
        match (val, ty) {
            (err @ Value::Err { .. }, _) => err,
            (Value::Data { format, raw }, target)
                if matches!(
                    format.as_str(),
                    "csv" | "psv" | "tsv" | "json" | "jsonl" | "yaml" | "yml"
                ) =>
            {
                match data::decode(&raw, &format) {
                    Ok(value) => self.validate_as(json_to_value(value), target, field_path),
                    Err(error) => validation_err(field_path, &error),
                }
            }
            (Value::Text(raw), target) if looks_like_json_target(&raw, target) => {
                match json::parse_json(&raw) {
                    Ok(jv) => self.validate_as(json_to_value(jv), target, field_path),
                    Err(e) => validation_err(field_path, &e),
                }
            }
            (Value::List(items), TypeExpr::List(elem)) => {
                let mut out = Vec::with_capacity(items.len());
                for (idx, item) in items.into_iter().enumerate() {
                    let item_path = format!("{field_path}[{idx}]");
                    let checked = self.validate_as(item, elem, &item_path);
                    if matches!(checked, Value::Err { .. }) {
                        return checked;
                    }
                    out.push(checked);
                }
                Value::List(out)
            }
            (
                v,
                TypeExpr::Check {
                    base,
                    param,
                    cond,
                    message,
                },
            ) => self.validate_check(v, base, param, cond, message, field_path),
            (
                v,
                TypeExpr::Limits {
                    base,
                    lo,
                    hi,
                    message,
                },
            ) => self.validate_limits(
                v,
                base,
                lo.as_ref(),
                hi.as_ref(),
                message.as_deref(),
                field_path,
            ),
            (v, TypeExpr::Named { path, args }) => {
                let name = path.last().map_or("", String::as_str);
                self.validate_named(v, name, args, field_path)
            }
            (Value::Record(map), TypeExpr::Record(fields)) => {
                self.validate_record_fields(map, fields, field_path)
            }
            (Value::Null, TypeExpr::Optional(_)) => Value::Null,
            (value, TypeExpr::Optional(inner)) => self.validate_as(value, inner, field_path),
            (value, TypeExpr::Union(types)) => {
                for candidate in types {
                    let result = self.validate_as(value.clone(), candidate, field_path);
                    if !matches!(result, Value::Err { .. }) {
                        return result;
                    }
                }
                validation_err(field_path, "no matching union member")
            }
            (_, TypeExpr::Record(_)) => validation_err(field_path, "expected record"),
            (_, TypeExpr::List(_)) => validation_err(field_path, "expected list"),
            (v, _) => v,
        }
    }

    fn validate_named(
        &mut self,
        val: Value,
        name: &str,
        args: &[TypeArg],
        field_path: &str,
    ) -> Value {
        if let Some(td) = self.records.get(name).cloned() {
            let mut type_env = BTreeMap::new();
            for (tp, arg) in td.tparams.iter().zip(args.iter()) {
                match arg {
                    TypeArg::Text(s) => {
                        type_env.insert(tp.name.clone(), Value::Text(s.clone()));
                    }
                    TypeArg::Int(n) => {
                        type_env.insert(tp.name.clone(), Value::Int(*n));
                    }
                    TypeArg::Float(f) => {
                        type_env.insert(tp.name.clone(), Value::Float(*f));
                    }
                    _ => {}
                }
            }
            let pushed = !type_env.is_empty();
            if pushed {
                self.scopes.push(type_env);
            }
            let out = self.validate_as(val, &td.ty, field_path);
            if pushed {
                self.scopes.pop();
            }
            return out;
        }
        validate_primitive(val, Some(name), field_path)
    }

    fn validate_check(
        &mut self,
        val: Value,
        base: &TypeExpr,
        param: &str,
        cond: &prpl_syntax::ast::Expr,
        message: &str,
        field_path: &str,
    ) -> Value {
        let coerced = self.validate_as(val, base, field_path);
        if matches!(coerced, Value::Err { .. }) {
            return coerced;
        }
        let mut scope = BTreeMap::new();
        scope.insert(param.to_owned(), coerced.clone());
        self.scopes.push(scope);
        let ok = matches!(self.eval_expr(cond), Ok(Value::Bool(true)));
        self.scopes.pop();
        if ok {
            coerced
        } else {
            validation_err(field_path, message)
        }
    }

    pub(crate) fn apply_record_defaults(
        &mut self,
        mut map: IndexMap<String, Value>,
        type_name: &str,
    ) -> Value {
        let Some(td) = self.records.get(type_name).cloned() else {
            return Value::Record(map);
        };
        let TypeExpr::Record(fields) = td.ty else {
            return Value::Record(map);
        };
        for f in fields {
            if !map.contains_key(&f.name) {
                if let Some(def) = &f.default
                    && let Ok(dv) = self.eval_expr(def)
                {
                    map.insert(f.name, dv);
                } else if f.optional {
                    map.insert(f.name, Value::Null);
                }
            }
        }
        Value::Record(map)
    }

    fn validate_record_fields(
        &mut self,
        mut map: IndexMap<String, Value>,
        fields: &[prpl_syntax::ast::RecordFieldDecl],
        field_path: &str,
    ) -> Value {
        let mut out = IndexMap::new();
        for f in fields {
            let fpath = if field_path.is_empty() {
                f.name.clone()
            } else {
                format!("{field_path}.{}", f.name)
            };
            let raw_field = map.shift_remove(&f.name);
            let empty_str = matches!(&raw_field, Some(Value::Text(s)) if s.trim().is_empty())
                && !matches!(&f.ty, TypeExpr::Named { path, .. } if path.last().is_some_and(|name| name == "text") && f.default.is_none() && !f.optional);
            let val_to_check = match raw_field {
                Some(v) if !empty_str => v,
                _ => {
                    if let Some(def) = &f.default
                        && let Ok(dv) = self.eval_expr(def)
                    {
                        dv
                    } else if f.optional {
                        Value::Null
                    } else {
                        return validation_err(&fpath, "missing required field");
                    }
                }
            };
            if f.optional && matches!(val_to_check, Value::Null) {
                out.insert(f.name.clone(), Value::Null);
                continue;
            }
            let checked = self.validate_as(val_to_check, &f.ty, &fpath);
            if matches!(checked, Value::Err { .. }) {
                return checked;
            }
            out.insert(f.name.clone(), checked);
        }
        Value::Record(out)
    }

    fn validate_limits(
        &mut self,
        val: Value,
        base: &TypeExpr,
        lo: Option<&LimitBound>,
        hi: Option<&LimitBound>,
        custom_msg: Option<&str>,
        field_path: &str,
    ) -> Value {
        let coerced = self.validate_as(val, base, field_path);
        if matches!(coerced, Value::Err { .. }) {
            return coerced;
        }
        let lo_str = format_bound(lo);
        let hi_str = format_bound(hi);
        let default_range_msg = || format!("must be from {lo_str} to {hi_str}");
        match &coerced {
            Value::Int(n) => {
                if let Some(LimitBound::Int(min)) = lo
                    && *n < *min
                {
                    return validation_err(field_path, custom_msg.unwrap_or(&default_range_msg()));
                }
                if let Some(LimitBound::Int(max)) = hi
                    && *n > *max
                {
                    return validation_err(field_path, custom_msg.unwrap_or(&default_range_msg()));
                }
            }
            Value::Text(s) => {
                let len = i64::try_from(unicode_scalar_len(s)).unwrap_or(0);
                if let Some(LimitBound::Int(min)) = lo
                    && len < *min
                {
                    return validation_err(field_path, custom_msg.unwrap_or(&default_range_msg()));
                }
                if let Some(LimitBound::Int(max)) = hi
                    && len > *max
                {
                    return validation_err(field_path, custom_msg.unwrap_or(&default_range_msg()));
                }
            }
            _ => {}
        }
        coerced
    }
}

fn looks_like_json_target(raw: &str, target: &TypeExpr) -> bool {
    let trimmed = raw.trim_start();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return false;
    }
    !matches!(target, TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("text"))
}

fn format_bound(b: Option<&LimitBound>) -> String {
    match b {
        Some(LimitBound::Int(n)) => n.to_string(),
        Some(LimitBound::Float(f)) => f.to_string(),
        Some(LimitBound::Ident(s)) => s.clone(),
        None => "any".to_owned(),
    }
}

fn validate_primitive(v: Value, name: Option<&str>, field_path: &str) -> Value {
    match name {
        Some("null") if !matches!(v, Value::Null) => validation_err(field_path, "expected null"),
        Some("int") => match v {
            Value::Int(i) => Value::Int(i),
            Value::Text(s) | Value::Data { raw: s, .. } => s
                .trim()
                .parse::<i64>()
                .map_or_else(|_| validation_err(field_path, "expected int"), Value::Int),
            _ => validation_err(field_path, "expected int"),
        },
        Some("float") => match v {
            Value::Float(f) => Value::Float(f),
            #[allow(clippy::cast_precision_loss)]
            Value::Int(i) => Value::Float(i as f64),
            Value::Text(s) | Value::Data { raw: s, .. } => s.trim().parse::<f64>().map_or_else(
                |_| validation_err(field_path, "expected float"),
                Value::Float,
            ),
            _ => validation_err(field_path, "expected float"),
        },
        Some("text") => Value::Text(show_value(&v)),
        Some("bool") => match v {
            Value::Bool(b) => Value::Bool(b),
            Value::Text(s) if s == "true" => Value::Bool(true),
            Value::Text(s) if s == "false" => Value::Bool(false),
            _ => validation_err(field_path, "expected bool"),
        },
        _ => v,
    }
}
