//! Stateless standard library functions and document codecs.
use crate::eval::{as_i64, as_u64, extract_floats, json_to_value, validation_err};
use crate::value::sets::{self, SetIndex};
use crate::value::{Value, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{bits, html, json, stats, text};

fn eval_std_json_call(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "parse" => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            if json::parse_json(&raw).is_ok() {
                Some(Value::Data {
                    format: "json".to_owned(),
                    raw,
                })
            } else {
                Some(validation_err("", prpl_diag::native::INVALID_JSON_DOCUMENT))
            }
        }
        "decode" => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            match json::parse_json(&raw) {
                Ok(jv) => Some(json_to_value(jv)),
                Err(_) => Some(validation_err("", prpl_diag::native::INVALID_JSON_DOCUMENT)),
            }
        }
        "format" => {
            let val = args.first().unwrap_or(&Value::Null);
            Some(Value::Text(super::json_output::format(val)))
        }
        _ => None,
    }
}

fn eval_std_collections_call(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    match module {
        "graph" => super::graph_calls::eval_std_graph_call(func, args),
        "map" => eval_std_map_call(func, args),
        "set" => eval_std_set_call(func, args),
        "buf" => super::collections_calls::eval_std_buf_call(func, args),
        "once" => super::collections_calls::eval_std_once_call(func, args),
        "pool" => super::collections_calls::eval_std_pool_call(func, args),
        "bytes" => super::collections_calls::eval_std_bytes_call(func, args),
        "crypto" => super::collections_calls::eval_std_crypto_call(func, args),
        "bpe" => super::collections_calls::eval_std_bpe_call(func, args),
        "encoding" => super::collections_calls::eval_std_encoding_call(func, args),
        _ => None,
    }
}

fn eval_std_wave_b2_module(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    match module {
        "cert" => super::wave_b2_calls::eval_std_cert_call(func, args),
        "compress" => super::wave_b2_calls::eval_std_compress_call(func, args),
        "ui" => super::wave_b2_calls::eval_std_ui_call(func, args),
        _ => None,
    }
}

pub(super) fn eval_std_pure_call(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    if let Some(v) = eval_std_collections_call(module, func, args)
        .or_else(|| eval_std_wave_b2_module(module, func, args))
        .or_else(|| super::wave_c3_calls::eval_std_wave_c3_module(module, func, args))
    {
        return Some(v);
    }
    match (module, func) {
        ("bits", f) => eval_bits_call(f, args),
        ("fixed", f) => eval_std_fixed_call(f, args),
        ("path", f) => eval_std_path_call(f, args),
        ("math", f) => {
            eval_math_call(f, args).or_else(|| super::wave_b2_calls::eval_math_ext_call(f, args))
        }
        ("html", "escape") => Some(Value::Text(html::escape(&show_value(
            args.first().unwrap_or(&Value::Void),
        )))),
        ("text", f) => eval_std_text_call(f, args),
        ("time", f) => eval_std_time_call(f, args),
        ("decimal", f) => eval_std_decimal_call(f, args),
        ("iso", f) => eval_std_iso_call(f, args),
        ("stats", f) => eval_std_stats_call(f, args),
        ("json", f) => eval_std_json_call(f, args),
        ("data", "parse" | "format") => Some(eval_data_call(func, args)),
        ("csv", "parse") => Some(Value::Data {
            format: "csv".to_owned(),
            raw: show_value(args.first().unwrap_or(&Value::Void)),
        }),
        _ => None,
    }
}

fn eval_std_fixed_call(func: &str, args: &[Value]) -> Option<Value> {
    let a = as_i64(args.first());
    let b = as_i64(args.get(1));
    let c = as_i64(args.get(2));
    match func {
        "from_int" => Some(Value::Int(prpl_stdlib::fixed::from_int(a))),
        "from_float" => Some(Value::Int(prpl_stdlib::fixed::from_float(
            crate::eval::as_f64(args.first()),
        ))),
        "to_int" => Some(Value::Int(prpl_stdlib::fixed::to_int(a))),
        "to_float" => Some(Value::Float(prpl_stdlib::fixed::to_float(a))),
        "add" => Some(Value::Int(prpl_stdlib::fixed::add(a, b))),
        "sub" => Some(Value::Int(prpl_stdlib::fixed::sub(a, b))),
        "mul" => Some(Value::Int(prpl_stdlib::fixed::mul(a, b))),
        "div" => Some(Value::Int(prpl_stdlib::fixed::div(a, b))),
        "clamp" => Some(Value::Int(prpl_stdlib::fixed::clamp(a, b, c))),
        "relu_norm_q16" => {
            let xs: Vec<i64> = match args.first() {
                Some(Value::List(items)) => items.iter().map(|v| as_i64(Some(v))).collect(),
                _ => Vec::new(),
            };
            Some(Value::List(
                prpl_stdlib::fixed::relu_norm_q16(&xs)
                    .into_iter()
                    .map(Value::Int)
                    .collect(),
            ))
        }
        _ => None,
    }
}

fn eval_std_path_call(func: &str, args: &[Value]) -> Option<Value> {
    let a = args.first().map_or_else(String::new, show_value);
    let b = args.get(1).map_or_else(String::new, show_value);
    match func {
        "sep" => Some(Value::Text(prpl_stdlib::path::sep().to_owned())),
        "is_abs" => Some(Value::Bool(prpl_stdlib::path::is_abs(&a))),
        "join" => Some(Value::Text(prpl_stdlib::path::join(&a, &b))),
        "dirname" => Some(Value::Text(prpl_stdlib::path::dirname(&a))),
        "basename" => Some(Value::Text(prpl_stdlib::path::basename(&a))),
        "ext" => Some(Value::Text(prpl_stdlib::path::ext(&a))),
        "stem" => Some(Value::Text(prpl_stdlib::path::stem(&a))),
        "normalize" => Some(Value::Text(prpl_stdlib::path::normalize(&a))),
        "relative" => Some(Value::Text(prpl_stdlib::path::relative(&a, &b))),
        "split" => Some(Value::List(
            prpl_stdlib::path::split(&a)
                .into_iter()
                .map(Value::Text)
                .collect(),
        )),
        "with_ext" => Some(Value::Text(prpl_stdlib::path::with_ext(&a, &b))),
        _ => None,
    }
}

fn eval_std_map_call(func: &str, args: &[Value]) -> Option<Value> {
    if func == "new" {
        return Some(Value::Record(IndexMap::new()));
    }
    let map = match args.first() {
        Some(Value::Record(r)) => r.clone(),
        _ => IndexMap::new(),
    };
    let key = show_value(args.get(1).unwrap_or(&Value::Void));
    match func {
        "len" => Some(Value::Int(i64::try_from(map.len()).unwrap_or(0))),
        "has" => Some(Value::Bool(map.contains_key(&key))),
        "get" => Some(map.get(&key).cloned().unwrap_or(Value::Null)),
        "keys" => Some(Value::List(
            map.keys().map(|k| Value::Text(k.clone())).collect(),
        )),
        "values" => Some(Value::List(map.values().cloned().collect())),
        "remove" => {
            let mut out = map;
            out.shift_remove(&key);
            Some(Value::Record(out))
        }
        "set" => {
            let mut out = map;
            out.insert(key, args.get(2).cloned().unwrap_or(Value::Null));
            Some(Value::Record(out))
        }
        "merge" => {
            let mut out = map;
            if let Some(Value::Record(other)) = args.get(1) {
                for (k, v) in other {
                    out.insert(k.clone(), v.clone());
                }
            }
            Some(Value::Record(out))
        }
        _ => None,
    }
}

fn list_items_owned(val: Option<&Value>) -> Vec<Value> {
    match val {
        Some(Value::List(xs)) => xs.clone(),
        Some(Value::FloatList(fs)) => fs.iter().map(|&f| Value::Float(f)).collect(),
        _ => Vec::new(),
    }
}

fn eval_std_set_call(func: &str, args: &[Value]) -> Option<Value> {
    if func == "new" {
        return Some(Value::List(Vec::new()));
    }
    let a = list_items_owned(args.first());
    match func {
        "from_list" => Some(Value::List(sets::unique(a, None))),
        "len" => Some(Value::Int(i64::try_from(a.len()).unwrap_or(0))),
        "has" => {
            let needle = args.get(1).unwrap_or(&Value::Null);
            Some(Value::Bool(sets::contains(&a, needle)))
        }
        "add" => {
            let mut items = a;
            if let Some(item) = args.get(1) {
                items.push(item.clone());
            }
            Some(Value::List(sets::unique(items, None)))
        }
        "remove" => Some(Value::List(sets::unique(a, args.get(1)))),
        "union" => {
            let mut combined = a;
            combined.extend(list_items_owned(args.get(1)));
            Some(Value::List(sets::unique(combined, None)))
        }
        "intersection" | "difference" => {
            let mut b = SetIndex::default();
            for v in list_items_owned(args.get(1)) {
                b.insert(&v);
            }
            let want_in_b = func == "intersection";
            let filtered = a
                .into_iter()
                .filter(|x| b.contains(x) == want_in_b)
                .collect();
            Some(Value::List(sets::unique(filtered, None)))
        }
        _ => None,
    }
}

fn invalid_decimal_operands(func: &str, args: &[Value]) -> bool {
    args.iter()
        .any(|arg| matches!(arg, Value::Float(_) | Value::Quantity(..)))
        || matches!(func, "from_int" | "round" | "div")
            && !matches!(args.last(), Some(Value::Int(_)))
}

fn eval_std_decimal_call(func: &str, args: &[Value]) -> Option<Value> {
    if invalid_decimal_operands(func, args) {
        return Some(validation_err("", prpl_diag::native::INVALID_DECIMAL));
    }
    let a = show_value(args.first().unwrap_or(&Value::Void));
    let b = show_value(args.get(1).unwrap_or(&Value::Void));
    let scale = u8::try_from(as_i64(args.get(2).or_else(|| args.get(1)))).unwrap_or(255);
    let res = match func {
        "from_int" => {
            return Some(Value::Text(prpl_stdlib::decimal::from_int(as_i64(
                args.first(),
            ))));
        }
        "parse" => prpl_stdlib::decimal::parse(&a).map(prpl_stdlib::decimal::format),
        "add" => prpl_stdlib::decimal::add(&a, &b),
        "sub" => prpl_stdlib::decimal::sub(&a, &b),
        "mul" => prpl_stdlib::decimal::mul(&a, &b),
        "div" => prpl_stdlib::decimal::div(&a, &b, scale),
        "round" => prpl_stdlib::decimal::round(&a, scale),
        "cmp" => {
            return Some(match prpl_stdlib::decimal::cmp(&a, &b) {
                Ok(v) => Value::Int(v),
                Err(msg) => validation_err("", msg),
            });
        }
        "to_float" => {
            return Some(match prpl_stdlib::decimal::to_float(&a) {
                Ok(v) => Value::Float(v),
                Err(msg) => validation_err("", msg),
            });
        }
        _ => return None,
    };
    Some(match res {
        Ok(text) => Value::Text(text),
        Err(msg) => validation_err("", msg),
    })
}

fn eval_std_iso_call(func: &str, args: &[Value]) -> Option<Value> {
    let raw = show_value(args.first().unwrap_or(&Value::Void));
    let res = match func {
        "email" => prpl_stdlib::iso::email(&raw),
        "e164" => prpl_stdlib::iso::e164(&raw),
        "country_code" => prpl_stdlib::iso::country_code(&raw),
        "currency" => prpl_stdlib::iso::currency(&raw),
        "iban" => prpl_stdlib::iso::iban(&raw),
        "uuid" => prpl_stdlib::iso::uuid(&raw),
        "uuid_v7" => Ok(prpl_stdlib::iso::uuid_v7()),
        "uuid_v4" => Ok(prpl_stdlib::iso::uuid_v4()),
        "url" => prpl_stdlib::iso::url(&raw),
        "ip_addr" => prpl_stdlib::iso::ip_addr(&raw),
        "semver" => prpl_stdlib::iso::semver(&raw),
        _ => {
            return super::wave_b2_calls::eval_std_iso_ext_call(func, args)
                .or_else(|| super::registry::call(func, &raw, args.get(1)));
        }
    };
    Some(match res {
        Ok(text) => Value::Text(text),
        Err(msg) => validation_err("", msg),
    })
}

fn eval_std_time_duration(func: &str, a: i64, b: i64) -> Option<Value> {
    match func {
        "from_ms" => Some(Value::Int(a)),
        "from_secs" | "from_unix_secs" => Some(Value::Int(a.saturating_mul(1_000))),
        "from_mins" => Some(Value::Int(a.saturating_mul(60_000))),
        "from_hours" => Some(Value::Int(a.saturating_mul(3_600_000))),
        "from_days" => Some(Value::Int(a.saturating_mul(86_400_000))),
        "add_ms" => Some(Value::Int(a.saturating_add(b))),
        "add_days" => Some(
            prpl_stdlib::time::add_days(a, b)
                .map_or_else(|error| validation_err("days", error), Value::Int),
        ),
        "diff_ms" => Some(Value::Int(a.saturating_sub(b))),
        "to_unix_secs" => Some(Value::Int(a.div_euclid(1_000))),
        _ => None,
    }
}

fn eval_std_time_component(func: &str, ms: i64) -> Option<Value> {
    let p = prpl_stdlib::time::parts_from_unix_ms(ms);
    match func {
        "year" => Some(Value::Int(p.year)),
        "month" => Some(Value::Int(i64::from(p.month))),
        "day" => Some(Value::Int(i64::from(p.day))),
        "hour" => Some(Value::Int(i64::from(p.hour))),
        "minute" => Some(Value::Int(i64::from(p.minute))),
        "second" => Some(Value::Int(i64::from(p.second))),
        "weekday" => Some(Value::Int(i64::from(prpl_stdlib::time::weekday(ms)))),
        "day_of_year" => Some(Value::Int(i64::from(prpl_stdlib::time::day_of_year(ms)))),
        "is_leap_year" => Some(Value::Bool(prpl_stdlib::time::is_leap_year(ms))),
        _ => None,
    }
}

fn eval_std_time_calendar_ext(func: &str, a: i64, b: i64) -> Option<Value> {
    match func {
        "days_in_month" => {
            let m = u8::try_from(b).unwrap_or(0);
            Some(Value::Int(i64::from(prpl_stdlib::time::days_in_month(
                a, m,
            ))))
        }
        "add_months" => Some(
            prpl_stdlib::time::add_months(a, b)
                .map_or_else(|e| validation_err("months", e), Value::Int),
        ),
        "add_years" => Some(
            prpl_stdlib::time::add_years(a, b)
                .map_or_else(|e| validation_err("years", e), Value::Int),
        ),
        "sleep_ms" => {
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            if a > 0 {
                std::thread::sleep(std::time::Duration::from_millis(
                    u64::try_from(a).unwrap_or(0),
                ));
            }
            Some(Value::Void)
        }
        _ => None,
    }
}

fn eval_std_time_call(func: &str, args: &[Value]) -> Option<Value> {
    let a = as_i64(args.first());
    let b = as_i64(args.get(1));
    match func {
        "parse_rfc3339" => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            Some(match prpl_stdlib::time::parse_rfc3339(&raw) {
                Ok(ms) => Value::Int(ms),
                Err(msg) => validation_err("", msg),
            })
        }
        "parse_date" => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            Some(match prpl_stdlib::time::parse_date(&raw) {
                Ok(ms) => Value::Int(ms),
                Err(msg) => validation_err("", msg),
            })
        }
        "format_rfc3339" => Some(Value::Text(prpl_stdlib::time::format_rfc3339(a))),
        "format_date" => Some(Value::Text(prpl_stdlib::time::format_date(a))),
        "monotonic_ns" => Some(Value::Int(prpl_stdlib::time::monotonic_ns())),
        _ => eval_std_time_duration(func, a, b)
            .or_else(|| eval_std_time_component(func, a))
            .or_else(|| eval_std_time_calendar_ext(func, a, b))
            .or_else(|| super::temporal::call(func, args)),
    }
}

fn eval_std_text_fmt_call(func: &str, first: &str, args: &[Value]) -> Option<Value> {
    match func {
        "fmt" => {
            let val = args.first().unwrap_or(&Value::Void);
            let spec = show_value(args.get(1).unwrap_or(&Value::Void));
            let (iv, fv) = match val {
                Value::Int(n) => (Some(*n), None),
                Value::Float(f) => (None, Some(*f)),
                _ => (None, None),
            };
            Some(Value::Text(prpl_stdlib::text_fmt::format_value(
                iv, fv, first, &spec,
            )))
        }
        "url_encode" => Some(Value::Text(prpl_stdlib::text_fmt::url_encode(first))),
        "shell_escape" => Some(Value::Text(prpl_stdlib::text_fmt::shell_escape(first))),
        "regex_escape" => Some(Value::Text(prpl_stdlib::text_fmt::regex_escape(first))),
        _ => None,
    }
}

fn eval_std_text_call(func: &str, args: &[Value]) -> Option<Value> {
    let first = show_value(args.first().unwrap_or(&Value::Void));
    if let Some(v) = eval_std_text_fmt_call(func, &first, args) {
        return Some(v);
    }
    match func {
        "contains" | "starts_with" | "ends_with" | "slice" => {
            crate::methods::eval_text_method(&first, func, args.get(1..)?)
        }
        "trim" => Some(Value::Text(text::trim(&first))),
        "upper" => Some(Value::Text(first.to_uppercase())),
        "lower" => Some(Value::Text(first.to_lowercase())),
        "replace" => {
            let from = show_value(args.get(1).unwrap_or(&Value::Void));
            let to = show_value(args.get(2).unwrap_or(&Value::Void));
            Some(Value::Text(text::replace(&first, &from, &to)))
        }
        "join" => {
            let items: Vec<String> = match args.first() {
                Some(Value::List(xs)) => xs.iter().map(show_value).collect(),
                _ => Vec::new(),
            };
            let sep = show_value(args.get(1).unwrap_or(&Value::Void));
            Some(Value::Text(text::join(&items, &sep)))
        }
        "sha256" => {
            use sha2::{Digest, Sha256};
            Some(Value::Text(format!(
                "{:x}",
                Sha256::digest(first.as_bytes())
            )))
        }
        "byte_len" => Some(Value::Int(i64::try_from(first.len()).unwrap_or(0))),
        "byte_at" => {
            let idx = match args.get(1) {
                Some(Value::Int(i)) => *i,
                _ => return Some(Value::Int(0)),
            };
            let bytes = first.as_bytes();
            let b = usize::try_from(idx)
                .ok()
                .and_then(|u| bytes.get(u))
                .copied()
                .unwrap_or(0);
            Some(Value::Int(i64::from(b)))
        }
        "split" => {
            let d = show_value(args.get(1).unwrap_or(&Value::Void));
            Some(Value::List(
                text::split(&first, &d)
                    .into_iter()
                    .map(Value::Text)
                    .collect(),
            ))
        }
        _ => None,
    }
}

fn eval_std_stats_call(func: &str, args: &[Value]) -> Option<Value> {
    let fs = extract_floats(args.first());
    match func {
        "mean" => Some(stats::mean(&fs).map_or(Value::Null, Value::Float)),
        "median" => Some(stats::median(&fs).map_or(Value::Null, Value::Float)),
        "variance" => Some(stats::variance(&fs).map_or(Value::Null, Value::Float)),
        "stddev" => Some(stats::stddev(&fs).map_or(Value::Null, Value::Float)),
        _ => None,
    }
}

pub(super) fn eval_data_call(func: &str, args: &[Value]) -> Value {
    match args {
        [error @ Value::Err { .. }, _] => error.clone(),
        [value, Value::Text(format) | Value::JsonText(format)] if func == "format" => {
            if !is_document_value(value) {
                return validation_err(
                    "",
                    prpl_diag::native::EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST,
                );
            }
            match format.as_str() {
                "json" => return Value::Text(super::json_output::format(value)),
                "jsonl" => {
                    return super::json_output::lines(value)
                        .map_or_else(|message| validation_err("", message), Value::Text);
                }
                _ => {}
            }
            match prpl_stdlib::data::encode(&vm_val_to_raw_json(value), format) {
                Ok(text) => Value::Text(text),
                Err(message) => validation_err("", &message),
            }
        }
        [
            Value::Text(raw) | Value::JsonText(raw) | Value::Data { raw, .. },
            Value::Text(format) | Value::JsonText(format),
        ] => match prpl_stdlib::data::decode(raw, format) {
            Ok(value) => {
                crate::eval::decoded_value(value, matches!(format.as_str(), "json" | "jsonl"))
            }
            Err(message) => validation_err("", &message),
        },
        _ => validation_err("", prpl_diag::native::EXPECTED_A_VALUE_AND_A_FORMAT_NAME),
    }
}

fn is_document_value(value: &Value) -> bool {
    match value {
        Value::Text(_)
        | Value::JsonText(_)
        | Value::Decimal(_)
        | Value::Int(_)
        | Value::Null
        | Value::Bool(_)
        | Value::Wide(_)
        | Value::Unsigned(_) => true,
        Value::FloatList(xs) => xs.iter().all(|x| x.is_finite()),
        Value::Float(number) => number.is_finite(),
        Value::Record(fields) => fields.values().all(is_document_value),
        Value::InputList(items) => items.iter().all(is_document_value),
        Value::List(items) => items.iter().all(is_document_value),
        _ => false,
    }
}

pub(crate) fn vm_val_to_raw_json(v: &Value) -> serde_json::Value {
    match v {
        Value::InputList(xs) => {
            serde_json::Value::Array(xs.iter().map(vm_val_to_raw_json).collect())
        }
        Value::FloatList(xs) => serde_json::json!(xs.as_ref()),
        Value::Unsigned(i) => serde_json::json!(i),
        Value::Wide(i) => serde_json::Value::String(i.to_string()),
        Value::Int(i) => serde_json::json!(i),
        Value::Float(f) => serde_json::json!(f),
        Value::Bool(b) => serde_json::json!(b),
        Value::Null | Value::Void => serde_json::Value::Null,
        Value::Text(s) | Value::JsonText(s) => serde_json::json!(s),
        Value::List(xs) => serde_json::Value::Array(xs.iter().map(vm_val_to_raw_json).collect()),
        Value::Record(m) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in m {
                obj.insert(k.clone(), vm_val_to_raw_json(val));
            }
            serde_json::Value::Object(obj)
        }
        other => serde_json::json!(show_value(other)),
    }
}

fn math_operand(op: &str, value: &Value) -> bool {
    match value {
        Value::Float(_) | Value::Int(_) => true,
        Value::Quantity(_, dims) => {
            dims.is_empty()
                || (matches!(op, "sin" | "cos" | "tan")
                    && dims.len() == 1
                    && dims.get("rad") == Some(&1))
        }
        _ => false,
    }
}

fn eval_math_call(func: &str, args: &[Value]) -> Option<Value> {
    let (op, single) = prpl_stdlib::math::lookup(func)?;
    if args.len() != op.arity() {
        return None;
    }
    let mut operands = [0.0; 3];
    let mut exponent = 0;
    for (i, arg) in args.iter().enumerate() {
        if op.name == "ldexp" && i == 1 {
            let Value::Int(e) = arg else {
                return None;
            };
            exponent = i32::try_from(*e).unwrap_or(if *e < 0 { i32::MIN } else { i32::MAX });
        } else if math_operand(op.name, arg) {
            operands[i] = crate::eval::as_f64(Some(arg));
        } else {
            return None;
        }
    }
    let (number, exp) = op.evaluate(single, operands, exponent);
    if let Some(e) = exp {
        let mut out = IndexMap::new();
        out.insert("fraction".to_owned(), Value::Float(number));
        out.insert("exponent".to_owned(), Value::Int(i64::from(e)));
        return Some(Value::Record(out));
    }
    Some(Value::Float(number))
}

fn eval_bits_call(func: &str, args: &[Value]) -> Option<Value> {
    let word = as_u64(args.first());
    let count = u32::try_from(as_u64(args.get(1)) & 63).unwrap_or(0);
    match func {
        "rotl" => Some(Value::Int(bits::rotl(word, count).cast_signed())),
        "rotr" => Some(Value::Int(bits::rotr(word, count).cast_signed())),
        "popcount" => Some(Value::Int(i64::from(bits::popcount(word)))),
        "clz" => Some(Value::Int(i64::from(bits::clz(word)))),
        "ctz" => Some(Value::Int(i64::from(bits::ctz(word)))),
        "add_carry" | "sub_borrow" if args.len() == 2 => {
            let other = as_u64(args.get(1));
            let (field, (value, flag)) = if func == "add_carry" {
                ("carry", bits::add_carry(word, other))
            } else {
                ("borrow", bits::sub_borrow(word, other))
            };
            Some(Value::Record(IndexMap::from([
                ("value".to_owned(), Value::Int(value.cast_signed())),
                (field.to_owned(), Value::Bool(flag)),
            ])))
        }
        _ => eval_word_arithmetic(func, args, word),
    }
}

fn eval_word_arithmetic(func: &str, args: &[Value], word: u64) -> Option<Value> {
    let other = as_u64(args.get(1));
    match func {
        "and" => Some(Value::Int(bits::and(word, other).cast_signed())),
        "or" => Some(Value::Int(bits::or(word, other).cast_signed())),
        "xor" => Some(Value::Int(bits::xor(word, other).cast_signed())),
        "not" => Some(Value::Int((!word).cast_signed())),
        "shl" | "shr" => {
            let count = u32::try_from(other & 63).unwrap_or(0);
            let shift = if func == "shl" { bits::shl } else { bits::shr };
            Some(Value::Int(shift(word, count).cast_signed()))
        }
        "wrap_add" => Some(Value::Int(bits::wrap_add(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        "wrap_sub" => Some(Value::Int(
            as_i64(args.first()).wrapping_sub(as_i64(args.get(1))),
        )),
        "wrap_mul" => Some(Value::Int(
            as_i64(args.first()).wrapping_mul(as_i64(args.get(1))),
        )),
        "add_carry" => {
            let a = u128::from(as_u64(args.first()));
            let b = u128::from(as_u64(args.get(1)));
            let c = u128::from(as_u64(args.get(2)));
            let total = a + b + c;
            let sum = u64::try_from(total & u128::from(u64::MAX)).unwrap_or(0);
            let carry = u64::try_from(total >> 64).unwrap_or(0);
            let mut rec = IndexMap::new();
            rec.insert("sum".to_owned(), Value::Int(sum.cast_signed()));
            rec.insert("carry".to_owned(), Value::Int(carry.cast_signed()));
            Some(Value::Record(rec))
        }
        _ => None,
    }
}

#[cfg(test)]
mod document_tests {
    use super::{Value, eval_std_pure_call, validation_err};

    fn json_call(method: &str, value: Value) -> Value {
        eval_std_pure_call("data", method, &[value, Value::Text("json".into())])
            .expect("std/data method")
    }

    #[test]
    fn codecs_preserve_nested_document_values_and_propagate_input_errors() {
        let list = Value::List(vec![
            Value::Null,
            Value::Bool(true),
            Value::Int(42),
            Value::Float(1.25),
            Value::Text("001".into()),
        ]);
        let record = Value::Record([("values".into(), list)].into_iter().collect());
        let (Value::Text(raw) | Value::JsonText(raw)) = json_call("format", record.clone()) else {
            panic!("expected encoded JSON")
        };
        assert_eq!(json_call("parse", Value::Text(raw.clone())), record);
        assert_eq!(
            json_call(
                "parse",
                Value::Data {
                    raw,
                    format: "json".into()
                }
            ),
            record
        );
        let original = validation_err("rows[2]", "invalid input at source");
        for method in ["parse", "format"] {
            assert_eq!(json_call(method, original.clone()), original);
        }
    }

    #[test]
    fn formatting_rejects_non_document_values_at_any_depth() {
        for value in [
            Value::Float(f64::INFINITY),
            Value::Void,
            Value::List(vec![Value::Float(f64::NAN)]),
            Value::Record([("value".into(), Value::Void)].into_iter().collect()),
        ] {
            assert_eq!(
                json_call("format", value),
                validation_err("", "expected a finite scalar, record or list")
            );
        }
    }
}

#[test]
fn json_module_decodes_and_formats_unicode_without_loss() {
    let source = Value::Text(r#"{"name":"🌍"}"#.into());
    let record = eval_std_pure_call("json", "decode", std::slice::from_ref(&source)).unwrap();
    assert!(matches!(record, Value::Record(_)));
    let formatted = eval_std_pure_call("json", "format", &[record]).unwrap();
    assert_eq!(show_value(&formatted), show_value(&source));
}
