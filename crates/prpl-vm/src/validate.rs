//! Runtime `as` validation helpers for CSV, JSON, records, and `limits` (`Task 5.4`).

use crate::eval::{Vm, json_to_value, validation_err};
use crate::value::{Value, show_value};
use prpl_stdlib::{csv, json, unicode_scalar_len};
use prpl_syntax::ast::{LimitBound, TypeExpr};
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(crate) fn validate_as(&mut self, val: Value, ty: &TypeExpr, field_path: &str) -> Value {
        match (val, ty) {
            (Value::Data { format, raw }, TypeExpr::List(elem)) if format == "csv" => {
                self.validate_csv_list(&raw, elem)
            }
            (Value::Data { format, raw }, target) if format == "json" => {
                match json::parse_json(&raw) {
                    Ok(jv) => self.validate_as(json_to_value(jv), target, field_path),
                    Err(e) => validation_err(field_path, &e),
                }
            }
            (Value::List(items), TypeExpr::List(elem)) => {
                let mut out = Vec::with_capacity(items.len());
                for (idx, item) in items.into_iter().enumerate() {
                    let item_path = if field_path.is_empty() {
                        format!("[{idx}]")
                    } else {
                        format!("{field_path}[{idx}]")
                    };
                    let checked = self.validate_as(item, elem, &item_path);
                    if matches!(checked, Value::Err { .. }) {
                        return checked;
                    }
                    out.push(checked);
                }
                Value::List(out)
            }
            (Value::Record(map), TypeExpr::Named { path, .. }) => {
                let name = path.last().map_or("", String::as_str);
                self.validate_named_record(map, name, field_path)
            }
            (v, TypeExpr::Limits { base, lo, hi, .. }) => {
                self.validate_limits(v, base, lo.as_ref(), hi.as_ref(), field_path)
            }
            (v, TypeExpr::Named { path, .. }) => {
                validate_primitive(v, path.last().map(String::as_str), field_path)
            }
            (v, _) => v,
        }
    }

    fn validate_csv_list(&mut self, raw: &str, elem: &TypeExpr) -> Value {
        let rows = csv::parse_csv(raw);
        let mut out = Vec::with_capacity(rows.len());
        for (idx, row) in rows.into_iter().enumerate() {
            let rec_val =
                Value::Record(row.into_iter().map(|(k, v)| (k, Value::Text(v))).collect());
            let validated = self.validate_as(rec_val, elem, &format!("[{idx}]"));
            if matches!(validated, Value::Err { .. }) {
                return validated;
            }
            out.push(validated);
        }
        Value::List(out)
    }

    fn validate_named_record(
        &mut self,
        mut map: BTreeMap<String, Value>,
        name: &str,
        field_path: &str,
    ) -> Value {
        let Some(td) = self.records.get(name).cloned() else {
            return Value::Record(map);
        };
        let TypeExpr::Record(fields) = td.ty else {
            return Value::Record(map);
        };
        let mut out = BTreeMap::new();
        for f in fields {
            let fpath = if field_path.is_empty() {
                f.name.clone()
            } else {
                format!("{field_path}.{}", f.name)
            };
            let raw_field = map.remove(&f.name);
            let empty_str = matches!(&raw_field, Some(Value::Text(s)) if s.trim().is_empty());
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
            let checked = self.validate_as(val_to_check, &f.ty, &fpath);
            if matches!(checked, Value::Err { .. }) {
                return checked;
            }
            out.insert(f.name, checked);
        }
        Value::Record(out)
    }

    fn validate_limits(
        &mut self,
        val: Value,
        base: &TypeExpr,
        lo: Option<&LimitBound>,
        hi: Option<&LimitBound>,
        field_path: &str,
    ) -> Value {
        let coerced = self.validate_as(val, base, field_path);
        if matches!(coerced, Value::Err { .. }) {
            return coerced;
        }
        match &coerced {
            Value::Int(n) => {
                if let Some(LimitBound::Int(min)) = lo
                    && *n < *min
                {
                    return validation_err(field_path, "below lower limit");
                }
                if let Some(LimitBound::Int(max)) = hi
                    && *n > *max
                {
                    return validation_err(field_path, "above upper limit");
                }
            }
            Value::Text(s) => {
                let len = i64::try_from(unicode_scalar_len(s)).unwrap_or(0);
                if let Some(LimitBound::Int(min)) = lo
                    && len < *min
                {
                    return validation_err(field_path, "text too short");
                }
                if let Some(LimitBound::Int(max)) = hi
                    && len > *max
                {
                    return validation_err(field_path, "text too long");
                }
            }
            _ => {}
        }
        coerced
    }
}

fn validate_primitive(v: Value, name: Option<&str>, field_path: &str) -> Value {
    match name {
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
