//! Runtime `as` validation helpers for CSV, JSON, records, `limits`, and `check` (`Task 5.4`).

use crate::eval::{Vm, json_to_value, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{data, json, unicode_scalar_len};
use prpl_syntax::ast::{LimitBound, TypeArg, TypeExpr};
use prpl_syntax::bindings::Bindings;

impl Vm<'_> {
    pub(crate) fn validate_as(&mut self, val: Value, ty: &TypeExpr, field_path: &str) -> Value {
        match (val, ty) {
            (err @ Value::Err { .. }, _) => err,
            (Value::Data { format, raw }, target) if data::supports_format(&format) => {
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
            (value, target) => self.validate_value(value, target, field_path),
        }
    }

    fn validate_value(&mut self, val: Value, ty: &TypeExpr, field_path: &str) -> Value {
        match (val, ty) {
            (row @ Value::InputList(_), _) => {
                self.validate_value(row.materialize(), ty, field_path)
            }
            (row @ Value::FloatList(_), TypeExpr::List(elem)) => {
                if plain_float(elem) {
                    return row;
                }
                self.validate_value(row.materialize(), ty, field_path)
            }
            (Value::List(items), TypeExpr::List(elem)) => {
                self.validate_items(items, elem, field_path)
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
            (value, TypeExpr::Union(types)) => self.validate_union(&value, types, field_path),
            (_, TypeExpr::Record(_)) => {
                validation_err(field_path, prpl_diag::native::EXPECTED_RECORD)
            }
            (_, TypeExpr::List(_)) => validation_err(field_path, prpl_diag::native::EXPECTED_LIST),
            (v, _) => v,
        }
    }

    fn validate_items(&mut self, items: Vec<Value>, elem: &TypeExpr, field_path: &str) -> Value {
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

    fn validate_union(&mut self, value: &Value, types: &[TypeExpr], field_path: &str) -> Value {
        for candidate in types {
            let result = self.validate_as(value.clone(), candidate, field_path);
            if !matches!(result, Value::Err { .. }) {
                return result;
            }
        }
        validation_err(field_path, prpl_diag::native::NO_MATCHING_UNION_MEMBER)
    }

    fn validate_named(
        &mut self,
        val: Value,
        name: &str,
        args: &[TypeArg],
        field_path: &str,
    ) -> Value {
        if let Some(td) = self.records.get(name).cloned() {
            let mut type_env = Bindings::default();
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
        let mut scope = Bindings::default();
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
            let empty_str = raw_field.as_ref().is_some_and(|v| missing_text_field(v, f));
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
                        return validation_err(&fpath, prpl_diag::native::MISSING_REQUIRED_FIELD);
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
        let reject = || match custom_msg {
            Some(message) => validation_err(field_path, message),
            None => validation_err(
                field_path,
                &prpl_diag::range::range_message(
                    lo.map(format_bound).as_deref(),
                    hi.map(format_bound).as_deref(),
                ),
            ),
        };
        match &coerced {
            Value::Int(n) => {
                if let Some(LimitBound::Int(min)) = lo
                    && *n < *min
                {
                    return reject();
                }
                if let Some(LimitBound::Int(max)) = hi
                    && *n > *max
                {
                    return reject();
                }
            }
            Value::Text(s) => {
                let len = i64::try_from(unicode_scalar_len(s)).unwrap_or(0);
                if let Some(LimitBound::Int(min)) = lo
                    && len < *min
                {
                    return reject();
                }
                if let Some(LimitBound::Int(max)) = hi
                    && len > *max
                {
                    return reject();
                }
            }
            _ => {}
        }
        coerced
    }
}

fn missing_text_field(value: &Value, field: &prpl_syntax::ast::RecordFieldDecl) -> bool {
    if !matches!(value, Value::Text(s) if s.trim().is_empty()) {
        return false;
    }
    field.optional
        || field.default.is_some()
        || !matches!(&field.ty, TypeExpr::Named { path, .. } if path.last().is_some_and(|name| name == "text"))
}

fn looks_like_json_target(raw: &str, target: &TypeExpr) -> bool {
    let trimmed = raw.trim_start();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return false;
    }
    !matches!(target, TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("text"))
}

fn format_bound(b: &LimitBound) -> String {
    match b {
        LimitBound::Int(n) => n.to_string(),
        LimitBound::Float(f) => f.to_string(),
        LimitBound::Ident(s) => s.clone(),
    }
}

fn plain_float(elem: &TypeExpr) -> bool {
    matches!(elem, TypeExpr::Named { path, args }
        if path.as_slice() == [prpl_constants::types::FLOAT] && args.is_empty())
}

fn validate_int(v: Value, field_path: &str) -> Value {
    match v {
        Value::Int(i) => Value::Int(i),
        Value::Text(s) | Value::Data { raw: s, .. } => s.trim().parse::<i64>().map_or_else(
            |_| validation_err(field_path, prpl_diag::native::EXPECTED_INT),
            Value::Int,
        ),
        _ => validation_err(field_path, prpl_diag::native::EXPECTED_INT),
    }
}

fn validate_decimal(v: Value, field_path: &str) -> Value {
    let raw = match v {
        Value::Decimal(s) => return Value::Decimal(s),
        Value::Int(i) => return Value::Decimal(prpl_stdlib::decimal::from_int(i)),
        Value::Float(f) => format!("{f}"),
        Value::Text(s) | Value::Data { raw: s, .. } => s.trim().to_owned(),
        _ => return validation_err(field_path, prpl_diag::native::INVALID_DECIMAL),
    };
    if prpl_stdlib::decimal::cmp(&raw, "0").is_ok() {
        Value::Decimal(raw)
    } else {
        validation_err(field_path, prpl_diag::native::INVALID_DECIMAL)
    }
}

fn validate_primitive(v: Value, name: Option<&str>, field_path: &str) -> Value {
    match name {
        Some("null") if !matches!(v, Value::Null) => {
            validation_err(field_path, prpl_diag::native::EXPECTED_NULL)
        }
        Some(prpl_constants::types::UINT64) => match v {
            Value::Unsigned(_) | Value::Int(0..) => v,
            _ => validation_err(field_path, prpl_diag::native::EXPECTED_UINT64),
        },
        Some("int") => validate_int(v, field_path),
        Some("float") => match v {
            Value::Float(f) => Value::Float(f),
            #[allow(clippy::cast_precision_loss)]
            Value::Int(i) => Value::Float(i as f64),
            Value::Text(s) | Value::Data { raw: s, .. } => s.trim().parse::<f64>().map_or_else(
                |_| validation_err(field_path, prpl_diag::native::EXPECTED_FLOAT),
                Value::Float,
            ),
            _ => validation_err(field_path, prpl_diag::native::EXPECTED_FLOAT),
        },
        Some("decimal" | "Decimal") => validate_decimal(v, field_path),
        Some("text") => Value::Text(show_value(&v)),
        Some("bool") => match v {
            Value::Bool(_) => v,
            Value::Text(s) => s.parse::<bool>().map_or_else(
                |_| validation_err(field_path, prpl_diag::native::EXPECTED_BOOL),
                Value::Bool,
            ),
            _ => validation_err(field_path, prpl_diag::native::EXPECTED_BOOL),
        },
        _ => v,
    }
}

#[test]
fn blank_cells_distinguish_required_text_optional_defaults_and_numbers() {
    let mut field = prpl_syntax::ast::RecordFieldDecl {
        name: "cell".into(),
        optional: false,
        ty: TypeExpr::Named {
            path: vec!["text".into()],
            args: vec![],
        },
        default: None,
    };
    let blank = Value::Text(" ".into());
    assert!(!missing_text_field(&blank, &field));
    field.optional = true;
    assert!(missing_text_field(&blank, &field));
    field.optional = false;
    field.default = Some(prpl_syntax::ast::Expr::Int {
        value: 1,
        line: 1,
        unit: None,
    });
    assert!(missing_text_field(&blank, &field));
    field.default = None;
    field.ty = TypeExpr::Named {
        path: vec!["int".into()],
        args: vec![],
    };
    assert!(missing_text_field(&blank, &field));
    assert!(!missing_text_field(&Value::Text("0".into()), &field));
    assert_eq!(format_bound(&LimitBound::Int(-3)), "-3");
    assert_eq!(format_bound(&LimitBound::Float(1.5)), "1.5");
    assert_eq!(format_bound(&LimitBound::Ident("max".into())), "max");
}

#[test]
fn decimal_fields_preserve_scale_and_identify_bad_inputs() {
    for name in ["decimal", "Decimal"] {
        let validate = |v| validate_primitive(v, Some(name), "price");
        for (v, expected) in [
            (Value::Decimal("42.00".into()), "42.00"),
            (Value::Int(-5), "-5"),
            (Value::Float(0.25), "0.25"),
            (Value::Text(" 3.40 ".into()), "3.40"),
            (
                Value::Data {
                    raw: " 0.079 ".into(),
                    format: "text".into(),
                },
                "0.079",
            ),
        ] {
            assert!(matches!(validate(v), Value::Decimal(raw) if raw == expected));
        }
        for bad in [
            Value::Bool(true),
            Value::Text("one".into()),
            Value::Float(f64::NAN),
            Value::Float(f64::INFINITY),
        ] {
            assert!(matches!(validate(bad), Value::Err {kind, message, fields}
                if kind == "ValidationError" && message == prpl_diag::native::INVALID_DECIMAL
                && fields["path"] == Value::Text("price".into())));
        }
    }
}
