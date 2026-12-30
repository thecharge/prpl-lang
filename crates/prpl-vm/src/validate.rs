//! Runtime `as` validation helpers for CSV, JSON, records, `limits`, and `check` (`Task 5.4`).

use crate::eval::{Vm, json_to_value, validation_err};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{data, json};

pub(crate) mod checks;
pub(crate) mod guards;
mod limits;
use crate::value::Bindings;
use prpl_syntax::ast::LiteralType;
use prpl_syntax::ast::{LimitBound, TypeArg, TypeExpr};
use prpl_syntax::record_contract::Entry;

pub(crate) fn matches_entry(value: &Value, entry: &Entry) -> bool {
    match (entry, value) {
        (Entry::Literal(LiteralType::Text(a)), Value::Text(b) | Value::JsonText(b)) => a == b,
        (Entry::Literal(LiteralType::Int(a)), Value::Int(b)) => a == b,
        (Entry::Literal(LiteralType::Bool(a)), Value::Bool(b)) => a == b,
        (Entry::Int, Value::Int(_))
        | (Entry::Float, Value::Float(_))
        | (Entry::Text, Value::Text(_) | Value::JsonText(_))
        | (Entry::Bool, Value::Bool(_))
        | (Entry::Null, Value::Null) => true,
        _ => false,
    }
}

// A union member must already have the requested kind. Carry this through
// aliases, predicates, list elements and record fields without affecting other casts.
#[derive(Clone, Copy)]
struct Input<'a> {
    path: &'a str,
    member: bool,
}

impl Input<'_> {
    fn child(self, path: &str) -> Input<'_> {
        Input {
            path,
            member: self.member,
        }
    }
}

fn member_matches(v: &Value, name: &str) -> bool {
    if let Some(entry) = Entry::primitive(name) {
        return matches_entry(v, &entry);
    }
    match name {
        prpl_constants::types::UINT64 => matches!(v, Value::Unsigned(_) | Value::Int(0..)),
        "decimal" | "Decimal" => matches!(v, Value::Decimal(_)),
        "record" => matches!(v, Value::Record(_)),
        _ => matches!(v, Value::Enum { enum_name, .. } if enum_name == name),
    }
}

impl Vm<'_> {
    pub(crate) fn validate_as(&mut self, val: Value, ty: &TypeExpr, field_path: &str) -> Value {
        self.validate(
            val,
            ty,
            Input {
                path: field_path,
                member: false,
            },
        )
    }

    fn validate(&mut self, val: Value, ty: &TypeExpr, input: Input<'_>) -> Value {
        let field_path = input.path;
        match (val, ty) {
            (err @ Value::Err { .. }, _) => err,
            (Value::Data { format, raw }, target)
                if data::supports_format(&format)
                    && ((format == "json" && raw.trim_start().starts_with('"'))
                        || !matches!(
                            target,
                            TypeExpr::Named { path, .. } if path.last().is_some_and(|name| name == "text")
                        )) =>
            {
                match data::decode(&raw, &format) {
                    Ok(value) => self.validate(
                        crate::eval::decoded_value(
                            value,
                            matches!(format.as_str(), "json" | "jsonl"),
                        ),
                        target,
                        input,
                    ),
                    Err(error) => validation_err(field_path, &error),
                }
            }
            (Value::Text(raw), target) if !input.member && looks_like_json_target(&raw, target) => {
                match json::parse_json(&raw) {
                    Ok(jv) => self.validate(json_to_value(jv), target, input),
                    Err(e) => validation_err(field_path, &e),
                }
            }
            (value, target) => self.validate_value(value, target, input),
        }
    }

    fn validate_value(&mut self, val: Value, ty: &TypeExpr, input: Input<'_>) -> Value {
        let field_path = input.path;
        match (val, ty) {
            (row @ Value::InputList(_), _) => self.validate_value(row.materialize(), ty, input),
            (value, TypeExpr::List(elem)) => self.validate_axis(value, elem, 1, input),
            (value, TypeExpr::Array { elem, dims }) => {
                if !crate::eval::matches_array_shape(&value, dims) {
                    return validation_err(field_path, prpl_diag::native::SHAPE_MISMATCH);
                }
                self.validate_axis(value, elem, dims.len(), input)
            }
            (
                v,
                TypeExpr::Check {
                    base,
                    param,
                    cond,
                    message,
                },
            ) => self.validate_check(v, base, param, cond, message, input),
            (
                v,
                TypeExpr::Limits {
                    base,
                    lo,
                    hi,
                    message,
                },
            ) => self.validate_limits(v, base, lo.as_ref(), hi.as_ref(), message.as_deref(), input),
            (v, TypeExpr::Named { path, args }) => {
                let name = path.last().map_or("", String::as_str);
                self.validate_named(v, name, args, input)
            }
            (v, TypeExpr::Literal(tag, _)) => validate_literal(v, tag, field_path),
            (Value::Record(map), ty @ (TypeExpr::Record(_) | TypeExpr::Indexed { .. })) => {
                self.validate_record_fields(map, ty, input)
            }
            (Value::Null, TypeExpr::Optional(_)) => Value::Null,
            (value, TypeExpr::Optional(inner)) => self.validate(value, inner, input),
            (value, TypeExpr::Union(types)) => self.validate_union(&value, types, field_path),
            (_, TypeExpr::Record(_) | TypeExpr::Indexed { .. }) => {
                validation_err(field_path, prpl_diag::native::EXPECTED_RECORD)
            }
            (v, _) => v,
        }
    }

    fn validate_axis(
        &mut self,
        value: Value,
        elem: &TypeExpr,
        rank: usize,
        input: Input<'_>,
    ) -> Value {
        if rank == 0 {
            return self.validate(value, elem, input);
        }
        if rank == 1 && matches!(value, Value::FloatList(_)) && plain_float(elem) {
            return value;
        }
        match value.materialize() {
            Value::List(items) => self.validate_items(items, elem, rank, input),
            _ => validation_err(input.path, prpl_diag::native::EXPECTED_LIST),
        }
    }

    fn validate_items(
        &mut self,
        items: Vec<Value>,
        elem: &TypeExpr,
        rank: usize,
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
        let mut out = Vec::with_capacity(items.len());
        for (idx, item) in items.into_iter().enumerate() {
            let item_path = format!("{field_path}[{idx}]");
            let checked = self.validate_axis(item, elem, rank - 1, input.child(&item_path));
            if matches!(checked, Value::Err { .. }) {
                return checked;
            }
            out.push(checked);
        }
        Value::List(out)
    }

    fn validate_union(&mut self, value: &Value, types: &[TypeExpr], field_path: &str) -> Value {
        let member = Input {
            path: field_path,
            member: true,
        };
        if let Value::Record(fields) = value
            && let Some(tag) = prpl_syntax::record_contract::Discriminator::resolve(types, |name| {
                self.records.get(name)
            })
        {
            let selected = fields.get(&tag.name).and_then(|v| {
                tag.tags
                    .into_iter()
                    .position(|t| matches_entry(v, &Entry::Literal(t)))
            });
            if let Some(position) = selected {
                return self.validate(value.clone(), &types[position], member);
            }
            let path = if field_path.is_empty() {
                tag.name
            } else {
                format!("{field_path}.{}", tag.name)
            };
            return validation_err(&path, prpl_diag::native::EXPECTED_LITERAL);
        }
        for candidate in types {
            let result = self.validate(value.clone(), candidate, member);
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
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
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
                self.push_scope(type_env);
            }
            let out = self.validate(val, &td.ty, input);
            if pushed {
                self.pop_scope();
            }
            return out;
        }
        if let Some(format) = prpl_syntax::bitwise::IntFormat::named(name) {
            return validate_word(val, format, input);
        }
        if input.member {
            return if member_matches(&val, name) {
                val
            } else {
                validation_err(field_path, prpl_diag::native::NO_MATCHING_UNION_MEMBER)
            };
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
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
        let coerced = self.validate(val, base, input);
        if matches!(coerced, Value::Err { .. }) {
            return coerced;
        }
        let mut scope = Bindings::default();
        scope.insert(param.to_owned(), coerced.clone());
        self.push_scope(scope);
        let ok = matches!(self.eval_expr(cond), Ok(Value::Bool(true)));
        self.pop_scope();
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
        ty: &TypeExpr,
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
        let (fields, index) = match ty {
            TypeExpr::Record(fields) => (fields, None),
            TypeExpr::Indexed { fields, index } => (fields, Some(&index.value)),
            _ => return validation_err(field_path, prpl_diag::native::EXPECTED_RECORD),
        };
        let mut out = IndexMap::new();
        for f in fields {
            let fpath = if field_path.is_empty() {
                f.name.clone()
            } else {
                format!("{field_path}.{}", f.name)
            };
            let raw_field = map.shift_remove(&f.name);
            let exact = index.is_some() || f.projected.is_some();
            if exact && raw_field.is_none() && f.optional && f.default.is_none() {
                continue;
            }
            let Some(val_to_check) = self.record_input(raw_field, f) else {
                return validation_err(&fpath, prpl_diag::native::MISSING_REQUIRED_FIELD);
            };
            if !exact && f.optional && matches!(val_to_check, Value::Null) {
                out.insert(f.name.clone(), Value::Null);
                continue;
            }
            let checked = self.validate(val_to_check, &f.ty, input.child(&fpath));
            if matches!(checked, Value::Err { .. }) {
                return checked;
            }
            out.insert(f.name.clone(), checked);
        }
        self.validate_extra(map, out, index, input)
    }

    fn record_input(
        &mut self,
        raw: Option<Value>,
        field: &prpl_syntax::ast::RecordFieldDecl,
    ) -> Option<Value> {
        raw.filter(|v| !missing_text_field(v, field))
            .or_else(|| {
                field
                    .default
                    .as_ref()
                    .and_then(|expr| self.eval_expr(expr).ok())
            })
            .or_else(|| field.optional.then_some(Value::Null))
    }

    fn validate_extra(
        &mut self,
        map: IndexMap<String, Value>,
        mut out: IndexMap<String, Value>,
        index: Option<&TypeExpr>,
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
        if let Some(ty) = index {
            for (key, value) in map {
                let path = if field_path.is_empty() {
                    key.clone()
                } else {
                    format!("{field_path}.{key}")
                };
                let checked = self.validate(value, ty, input.child(&path));
                if matches!(checked, Value::Err { .. }) {
                    return checked;
                }
                out.insert(key, checked);
            }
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
        input: Input<'_>,
    ) -> Value {
        let field_path = input.path;
        let coerced = self.validate(val, base, input);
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
        if limits::contains(&coerced, lo, hi) {
            coerced
        } else {
            reject()
        }
    }
}

fn missing_text_field(value: &Value, field: &prpl_syntax::ast::RecordFieldDecl) -> bool {
    if !matches!(value, Value::Text(s) | Value::JsonText(s) if s.trim().is_empty()) {
        return false;
    }
    // A present, required text field must reach its validator even if empty.
    let mut ty = &field.ty;
    while let TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } = ty {
        ty = base;
    }
    field.optional
        || field.default.is_some()
        || !matches!(ty, TypeExpr::Named { path, .. } if path.last().is_some_and(|name| name == "text"))
}

fn looks_like_json_target(raw: &str, target: &TypeExpr) -> bool {
    if matches!(target, TypeExpr::Literal(..)) {
        return false;
    }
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

fn validate_word(val: Value, format: prpl_syntax::bitwise::IntFormat, input: Input<'_>) -> Value {
    let number = match val {
        Value::Int(_) | Value::Wide(_) | Value::Unsigned(_) => val,
        _ if input.member => {
            return validation_err(input.path, prpl_diag::native::NO_MATCHING_UNION_MEMBER);
        }
        Value::Text(s) | Value::Data { raw: s, .. } => {
            return parse_word_text(&s, format, input.path);
        }
        _ => validate_int(val, input.path),
    };
    if matches!(number, Value::Err { .. }) || crate::eval::words::fits(&number, format) {
        number
    } else {
        validation_err(input.path, prpl_diag::native::INT_OUT_OF_RANGE)
    }
}

fn parse_word_text(text: &str, format: prpl_syntax::bitwise::IntFormat, field_path: &str) -> Value {
    let trimmed = text.trim();
    let (negative, digits) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return validation_err(field_path, prpl_diag::native::EXPECTED_INT);
    }
    let Some(limbs) = prpl_constants::integer::wide_literal(digits) else {
        return validation_err(field_path, prpl_diag::native::INT_OUT_OF_RANGE);
    };
    crate::eval::words::from_wide(limbs, negative, format)
        .unwrap_or_else(|| validation_err(field_path, prpl_diag::native::INT_OUT_OF_RANGE))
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
        Value::Text(s) | Value::JsonText(s) | Value::Data { raw: s, .. } => s.trim().to_owned(),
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
            Value::Text(s) | Value::JsonText(s) | Value::Data { raw: s, .. } => {
                s.trim().parse::<f64>().map_or_else(
                    |_| validation_err(field_path, prpl_diag::native::NOT_A_VALID_FLOAT),
                    Value::Float,
                )
            }
            _ => validation_err(field_path, prpl_diag::native::EXPECTED_FLOAT),
        },
        Some("decimal" | "Decimal") => validate_decimal(v, field_path),
        Some("text") => Value::Text(show_value(&v)),
        Some("bool") => match v {
            Value::Bool(_) => v,
            Value::Text(s) | Value::JsonText(s) => s.parse::<bool>().map_or_else(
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
        projected: None,
        key_span: prpl_diag::Span::default(),
        key_line: 1,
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
        unsigned_pattern: false,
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

fn validate_literal(v: Value, tag: &LiteralType, field_path: &str) -> Value {
    if matches_entry(&v, &Entry::Literal(tag.clone())) {
        v
    } else {
        validation_err(field_path, prpl_diag::native::EXPECTED_LITERAL)
    }
}
