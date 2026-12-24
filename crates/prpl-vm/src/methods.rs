//! Core Day-1 type attributes and value methods (`Task 13.3`) across
//! `list`, `text`, `int`, `float`, `bool`, and `record` values in `prpl-vm`.

use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{text, unicode_scalar_len};

/// Resolve a signed Python-style index against `len` (`-1` → `len - 1`).
pub(crate) fn resolve_signed_index(idx: i64, len: usize) -> Option<usize> {
    if idx >= 0 {
        let u = usize::try_from(idx).ok()?;
        (u < len).then_some(u)
    } else {
        let abs = usize::try_from(idx.unsigned_abs()).ok()?;
        len.checked_sub(abs)
    }
}

/// Resolve a signed slice boundary clamped to `0..=len` (`-1` → `len - 1`).
pub(crate) fn resolve_slice_bound(idx: i64, len: usize) -> usize {
    if idx >= 0 {
        usize::try_from(idx).unwrap_or(len).min(len)
    } else {
        let abs = usize::try_from(idx.unsigned_abs()).unwrap_or(len);
        len.saturating_sub(abs)
    }
}

/// Evaluate a Day-1 property/attribute on a runtime value (`xs.len`, `s.upper`, `x.abs`, etc.).
pub(crate) fn eval_value_attr(val: &Value, field: &str) -> Option<Value> {
    match val {
        Value::FloatList(xs) => match field {
            "len" => Some(Value::Int(i64::try_from(xs.len()).unwrap_or(0))),
            "is_empty" => Some(Value::Bool(xs.len() == 0)),
            "first" => Some(xs.iter().next().copied().map_or(Value::Null, Value::Float)),
            "last" => Some(
                xs.iter()
                    .next_back()
                    .copied()
                    .map_or(Value::Null, Value::Float),
            ),
            _ => None,
        },
        Value::InputList(xs) => list_attribute(xs, field),
        Value::List(xs) => list_attribute(xs, field),
        Value::Text(s) | Value::JsonText(s) => text_attribute(s, field),
        Value::Int(n) => int_attribute(*n, field),
        Value::Float(f) => float_attribute(*f, field),
        Value::Record(map) => record_attribute(map, field),
        _ => None,
    }
}

fn list_attribute(xs: &[Value], field: &str) -> Option<Value> {
    match field {
        "len" => Some(Value::Int(i64::try_from(xs.len()).unwrap_or(0))),
        "is_empty" => Some(Value::Bool(xs.is_empty())),
        "first" => Some(xs.first().cloned().unwrap_or(Value::Null)),
        "last" => Some(xs.last().cloned().unwrap_or(Value::Null)),
        _ => None,
    }
}

fn text_attribute(s: &str, field: &str) -> Option<Value> {
    match field {
        "len" => Some(Value::Int(
            i64::try_from(unicode_scalar_len(s)).unwrap_or(0),
        )),
        "byte_len" => Some(Value::Int(i64::try_from(s.len()).unwrap_or(0))),
        "is_empty" => Some(Value::Bool(s.is_empty())),
        "chars" => Some(Value::List(
            s.chars().map(|c| Value::Text(c.to_string())).collect(),
        )),
        "lines" => Some(Value::List(
            s.lines().map(|l| Value::Text(l.to_owned())).collect(),
        )),
        _ => None,
    }
}

fn int_attribute(n: i64, field: &str) -> Option<Value> {
    match field {
        "is_even" => Some(Value::Bool(n % 2 == 0)),
        "is_odd" => Some(Value::Bool(n % 2 != 0)),
        "sign" => Some(Value::Int(n.signum())),
        _ => None,
    }
}

fn float_attribute(f: f64, field: &str) -> Option<Value> {
    match field {
        "abs" => Some(Value::Float(f.abs())),
        #[allow(clippy::cast_possible_truncation)]
        "floor" => Some(Value::Int(f.floor() as i64)),
        #[allow(clippy::cast_possible_truncation)]
        "ceil" => Some(Value::Int(f.ceil() as i64)),
        #[allow(clippy::cast_possible_truncation)]
        "round" => Some(Value::Int(f.round() as i64)),
        "is_finite" => Some(Value::Bool(f.is_finite())),
        "is_nan" => Some(Value::Bool(f.is_nan())),
        _ => None,
    }
}

fn record_attribute(map: &IndexMap<String, Value>, field: &str) -> Option<Value> {
    match field {
        "keys" => Some(Value::List(
            map.keys().map(|k| Value::Text(k.clone())).collect(),
        )),
        "values" => Some(Value::List(map.values().cloned().collect())),
        "len" => Some(Value::Int(i64::try_from(map.len()).unwrap_or(0))),
        _ => None,
    }
}

fn is_truthy_val(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Int(i) => *i != 0,
        _ => true,
    }
}

impl Vm<'_> {
    /// Dispatch Day-1 value methods (`receiver.method(args...)`) for core PRPL types.
    pub(crate) fn eval_value_method(
        &mut self,
        receiver: Value,
        method: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if method == "fmt" {
            let spec = show_value(args.first().unwrap_or(&Value::Void));
            let (iv, fv) = match &receiver {
                Value::Int(n) => (Some(*n), None),
                Value::Float(f) => (None, Some(*f)),
                _ => (None, None),
            };
            let fallback = show_value(&receiver);
            return Ok(Some(Value::Text(prpl_stdlib::text_fmt::format_value(
                iv, fv, &fallback, &spec,
            ))));
        }
        match receiver {
            Value::List(xs) => self.eval_list_method(xs, method, args, line),
            Value::Text(s) | Value::JsonText(s) if method == "repeat" => {
                self.repeat_text(&s, args.first(), line).map(Some)
            }
            Value::Text(s) | Value::JsonText(s) => Ok(eval_text_method(&s, method, args)),
            Value::Int(n) => Ok(eval_int_method(n, method, args)),
            Value::Float(f) => Ok(eval_float_method(f, method, args)),
            Value::Bool(b) => Ok(eval_bool_method(b, method)),
            Value::Record(map) => Ok(eval_record_method(map, method, args)),
            _ => Ok(None),
        }
    }

    fn repeat_text(
        &mut self,
        text: &str,
        count: Option<&Value>,
        line: usize,
    ) -> Result<Value, Control> {
        let Some(Value::Int(n)) = count.filter(|_| !text.is_empty()) else {
            return Ok(Value::Text(String::new()));
        };
        if *n <= 0 {
            return Ok(Value::Text(String::new()));
        }
        let fault = |message| Control::Fault(VmFault::new(prpl_diag::code::F008, line, message));
        // Native text lengths use a 32-bit byte count. Check it before reserving any storage.
        let bytes = usize::try_from(*n)
            .ok()
            .and_then(|n| text.len().checked_mul(n))
            .filter(|&n| u32::try_from(n).is_ok() && isize::try_from(n).is_ok())
            .ok_or_else(|| fault(prpl_diag::native::STRING_BUFFER_OVERFLOW))?;
        self.charge_alloc(bytes as u64, line)?;
        let mut out = String::new();
        out.try_reserve_exact(bytes)
            .map_err(|_| fault(prpl_diag::native::OUT_OF_MEMORY))?;
        out.push_str(text);
        while out.len() < bytes {
            // Both bounds are whole multiples of the original UTF-8 string.
            out.extend_from_within(..out.len().min(bytes - out.len()));
        }
        Ok(Value::Text(out))
    }

    fn eval_list_method(
        &mut self,
        xs: Vec<Value>,
        method: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if method == "sum" {
            return self.eval_builtin(method, &[Value::List(xs)], line);
        }
        if let Some(simple) = eval_list_pure_method(&xs, method, args) {
            return Ok(Some(simple));
        }
        match method {
            "map" | "filter" => {
                let Some(cb) = args.first() else {
                    return Ok(Some(Value::List(Vec::new())));
                };
                let mut out = Vec::new();
                for item in xs {
                    if method == "map" {
                        out.push(self.invoke_value(cb.clone(), vec![item], line)?);
                    } else if is_truthy_val(&self.invoke_value(
                        cb.clone(),
                        vec![item.clone()],
                        line,
                    )?) {
                        out.push(item);
                    }
                }
                Ok(Some(Value::List(out)))
            }
            "reduce" => {
                let Some(mut acc) = args.first().cloned() else {
                    return Ok(Some(Value::Null));
                };
                let Some(cb) = args.get(1).cloned() else {
                    return Ok(Some(acc));
                };
                for item in xs {
                    acc = self.invoke_value(cb.clone(), vec![acc, item], line)?;
                }
                Ok(Some(acc))
            }
            _ => self.eval_list_predicate(xs, method, args, line),
        }
    }

    fn eval_list_predicate(
        &mut self,
        xs: Vec<Value>,
        method: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match method {
            "find" => {
                let Some(cb) = args.first().cloned() else {
                    return Ok(Some(Value::Null));
                };
                for item in xs {
                    let hit = self.invoke_value(cb.clone(), vec![item.clone()], line)?;
                    if is_truthy_val(&hit) {
                        return Ok(Some(item));
                    }
                }
                Ok(Some(Value::Null))
            }
            "some" | "every" => {
                let every = method == "every";
                if let Some(cb) = args.first() {
                    for item in xs {
                        let hit = self.invoke_value(cb.clone(), vec![item], line)?;
                        if is_truthy_val(&hit) != every {
                            return Ok(Some(Value::Bool(!every)));
                        }
                    }
                }
                Ok(Some(Value::Bool(every)))
            }
            _ => Ok(None),
        }
    }
}

fn slice_bounds(args: &[Value], len: usize) -> std::ops::Range<usize> {
    let bound = |arg: Option<&Value>, fallback| match arg {
        Some(Value::Int(index)) => resolve_slice_bound(*index, len),
        _ => fallback,
    };
    let start = bound(args.first(), 0);
    start..bound(args.get(1), len).max(start)
}

fn positive_count(arg: Option<&Value>, fallback: usize) -> usize {
    match arg {
        Some(Value::Int(count)) if *count > 0 => usize::try_from(*count).unwrap_or(fallback),
        _ => fallback,
    }
}

fn eval_list_pure_method(xs: &[Value], method: &str, args: &[Value]) -> Option<Value> {
    match method {
        "chunk" => Some(list_chunk(xs, args.first())),
        "reverse" => Some(Value::List(xs.iter().rev().cloned().collect())),
        "sort" => Some(list_sort(xs)),
        "unique" => Some(list_unique(xs)),
        "flatten" => Some(list_flatten(xs)),
        "push" => {
            let mut out = xs.to_vec();
            if let Some(v) = args.first() {
                out.push(v.clone());
            }
            Some(Value::List(out))
        }
        "concat" => {
            let mut out = xs.to_vec();
            if let Some(Value::List(other)) = args.first() {
                out.extend(other.iter().cloned());
            }
            Some(Value::List(out))
        }
        "join" => {
            let sep = args.first().map_or_else(String::new, show_value);
            let joined = xs.iter().map(show_value).collect::<Vec<_>>().join(&sep);
            Some(Value::Text(joined))
        }
        "enumerate" => Some(list_enumerate(xs)),
        "zip" => Some(list_zip(xs, args.first())),
        "min" | "max" => Some(list_extremum(xs, method == "min")),
        _ => list_selection(xs, method, args),
    }
}

fn list_selection(xs: &[Value], method: &str, args: &[Value]) -> Option<Value> {
    match method {
        "contains" => Some(Value::Bool(args.first().is_some_and(|v| xs.contains(v)))),
        "index_of" => {
            let pos = args
                .first()
                .and_then(|target| xs.iter().position(|x| x == target))
                .and_then(|u| i64::try_from(u).ok())
                .unwrap_or(-1);
            Some(Value::Int(pos))
        }
        "get" => {
            let idx = match args.first() {
                Some(Value::Int(i)) => *i,
                _ => return Some(Value::Null),
            };
            let pos = resolve_signed_index(idx, xs.len());
            Some(pos.and_then(|u| xs.get(u)).cloned().unwrap_or(Value::Null))
        }
        "slice" => Some(Value::List(xs[slice_bounds(args, xs.len())].to_vec())),
        "take" | "drop" => {
            let count = positive_count(args.first(), 0).min(xs.len());
            let (taken, rest) = xs.split_at(count);
            Some(Value::List(
                if method == "take" { taken } else { rest }.to_vec(),
            ))
        }
        _ => None,
    }
}

fn list_chunk(xs: &[Value], size_arg: Option<&Value>) -> Value {
    let sz = positive_count(size_arg, 1);
    Value::List(xs.chunks(sz).map(|c| Value::List(c.to_vec())).collect())
}

pub(crate) fn list_sort(xs: &[Value]) -> Value {
    let mut out = xs.to_vec();
    out.sort_by(cmp_values);
    Value::List(out)
}

fn cmp_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => prpl_stdlib::total_cmp_f64(*x, *y),
        (Value::Text(x) | Value::JsonText(x), Value::Text(y) | Value::JsonText(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => show_value(a).cmp(&show_value(b)),
    }
}

fn list_unique(xs: &[Value]) -> Value {
    let mut out = Vec::new();
    for item in xs {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    Value::List(out)
}

fn list_flatten(xs: &[Value]) -> Value {
    let mut out = Vec::new();
    for item in xs {
        if let Value::List(sub) = item {
            out.extend(sub.iter().cloned());
        } else {
            out.push(item.clone());
        }
    }
    Value::List(out)
}

fn list_enumerate(xs: &[Value]) -> Value {
    Value::List(
        xs.iter()
            .enumerate()
            .map(|(idx, v)| {
                let mut rec = IndexMap::new();
                rec.insert(
                    "index".to_owned(),
                    Value::Int(i64::try_from(idx).unwrap_or(0)),
                );
                rec.insert("value".to_owned(), v.clone());
                Value::Record(rec)
            })
            .collect(),
    )
}

fn list_zip(xs: &[Value], other: Option<&Value>) -> Value {
    let Some(Value::List(ys)) = other else {
        return Value::List(Vec::new());
    };
    Value::List(
        xs.iter()
            .zip(ys.iter())
            .map(|(a, b)| Value::List(vec![a.clone(), b.clone()]))
            .collect(),
    )
}

pub(crate) fn list_extremum(xs: &[Value], find_min: bool) -> Value {
    let mut iter = xs.iter();
    let Some(mut best) = iter.next().cloned() else {
        return Value::Null;
    };
    for v in iter {
        let ord = cmp_values(v, &best);
        if (find_min && ord.is_lt()) || (!find_min && ord.is_gt()) {
            best = v.clone();
        }
    }
    best
}

pub(crate) fn eval_text_method(s: &str, method: &str, args: &[Value]) -> Option<Value> {
    let arg_str = |idx: usize| args.get(idx).map(show_value).unwrap_or_default();
    match method {
        "upper" => Some(Value::Text(s.to_uppercase())),
        "lower" => Some(Value::Text(s.to_lowercase())),
        "trim" => Some(Value::Text(s.trim().to_owned())),
        "split" => {
            let sep = arg_str(0);
            Some(Value::List(
                s.split(&sep).map(|p| Value::Text(p.to_owned())).collect(),
            ))
        }
        "replace" => Some(Value::Text(s.replace(&arg_str(0), &arg_str(1)))),
        "contains" => Some(Value::Bool(s.contains(&arg_str(0)))),
        "starts_with" => Some(Value::Bool(s.starts_with(&arg_str(0)))),
        "ends_with" => Some(Value::Bool(s.ends_with(&arg_str(0)))),
        "slice" => {
            let bounds = slice_bounds(args, unicode_scalar_len(s));
            Some(Value::Text(text::slice_chars(s, bounds.start, bounds.end)))
        }
        "chars" | "lines" => text_attribute(s, method),
        "chunks" => {
            let n = positive_count(args.first(), 1);
            let chars: Vec<char> = s.chars().collect();
            Some(Value::List(
                chars
                    .chunks(n)
                    .map(|c| Value::Text(c.iter().collect()))
                    .collect(),
            ))
        }
        "reverse" => Some(Value::Text(s.chars().rev().collect())),
        _ => None,
    }
}

fn eval_int_method(n: i64, method: &str, args: &[Value]) -> Option<Value> {
    match method {
        "min" => match args.first() {
            Some(Value::Int(o)) => Some(Value::Int(n.min(*o))),
            _ => Some(Value::Int(n)),
        },
        "max" => match args.first() {
            Some(Value::Int(o)) => Some(Value::Int(n.max(*o))),
            _ => Some(Value::Int(n)),
        },
        "clamp" => match (args.first(), args.get(1)) {
            (Some(Value::Int(lo)), Some(Value::Int(hi))) => Some(Value::Int(n.clamp(*lo, *hi))),
            _ => Some(Value::Int(n)),
        },
        #[allow(clippy::cast_precision_loss)]
        "to_float" => Some(Value::Float(n as f64)),
        "to_text" => Some(Value::Text(n.to_string())),
        _ => None,
    }
}

fn eval_float_method(f: f64, method: &str, args: &[Value]) -> Option<Value> {
    match method {
        "sqrt" => Some(Value::Float(f.sqrt())),
        "min" => match args.first() {
            Some(Value::Float(o)) => Some(Value::Float(f.min(*o))),
            _ => Some(Value::Float(f)),
        },
        "max" => match args.first() {
            Some(Value::Float(o)) => Some(Value::Float(f.max(*o))),
            _ => Some(Value::Float(f)),
        },
        "clamp" => match (args.first(), args.get(1)) {
            (Some(Value::Float(lo)), Some(Value::Float(hi))) => {
                Some(Value::Float(f.clamp(*lo, *hi)))
            }
            _ => Some(Value::Float(f)),
        },
        #[allow(clippy::cast_possible_truncation)]
        "to_int" => Some(Value::Int(f as i64)),
        "to_text" => Some(Value::Text(show_value(&Value::Float(f)))),
        _ => None,
    }
}

fn eval_bool_method(b: bool, method: &str) -> Option<Value> {
    match method {
        "to_int" => Some(Value::Int(i64::from(b))),
        "to_text" => Some(Value::Text(if b { "true" } else { "false" }.to_owned())),
        _ => None,
    }
}

fn eval_record_method(map: IndexMap<String, Value>, method: &str, args: &[Value]) -> Option<Value> {
    match method {
        "entries" => Some(Value::List(
            map.into_iter()
                .map(|(k, v)| {
                    let mut entry = IndexMap::new();
                    entry.insert("key".to_owned(), Value::Text(k));
                    entry.insert("value".to_owned(), v);
                    Value::Record(entry)
                })
                .collect(),
        )),
        "has" => {
            let key = args.first().map(show_value).unwrap_or_default();
            Some(Value::Bool(map.contains_key(&key)))
        }
        "get" => {
            let key = args.first().map(show_value).unwrap_or_default();
            let fallback = args.get(1).cloned().unwrap_or(Value::Null);
            Some(map.get(&key).cloned().unwrap_or(fallback))
        }
        "merge" => {
            let mut merged = map;
            if let Some(Value::Record(other)) = args.first() {
                for (k, v) in other {
                    merged.insert(k.clone(), v.clone());
                }
            }
            Some(Value::Record(merged))
        }
        _ => None,
    }
}
