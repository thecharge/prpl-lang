//! Runtime built-in and `std/*` execution helpers for `prpl-vm`.

use crate::eval::{Control, Vm, as_f64, as_i64, as_u64, extract_floats, validation_err};
use crate::value::{StreamOp, Value, VmFault, show_value};
use prpl_stdlib::{
    MvccBoard, RingBuf, bits, checked_div_i64, checked_float_to_i64, floor_f64, html, json,
    round_f64, sort_f64, stats, text, tree_sum_f64, unicode_scalar_len, utf8_byte_len,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

impl Vm<'_> {
    pub(crate) fn eval_std_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
    ) -> Option<Value> {
        eval_std_pure_call(module, func, args)
            .or_else(|| self.eval_std_state_call(module, func, args))
    }

    fn eval_std_state_call(&mut self, module: &str, func: &str, args: &[Value]) -> Option<Value> {
        match (module, func) {
            ("queue", "ring") => {
                let cap = usize::try_from(as_i64(args.first())).unwrap_or(16);
                let id = self.rings.len();
                self.rings.push(RingBuf::new(cap));
                Some(Value::RingHandle(id))
            }
            ("queue", "push") => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get_mut(*id)
                    && let Some(val) = args.get(1)
                {
                    ring.push(val.clone());
                }
                Some(Value::Void)
            }
            ("queue", "pop") => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get_mut(*id)
                {
                    return Some(ring.pop().unwrap_or(Value::Null));
                }
                Some(Value::Null)
            }
            ("board", "open") => {
                let id = self.boards.len();
                self.boards.push(MvccBoard::open());
                Some(Value::BoardHandle(id))
            }
            ("board", "set") => {
                if let Some(Value::BoardHandle(id)) = args.first()
                    && let Some(board) = self.boards.get_mut(*id)
                    && let Some(k) = args.get(1)
                    && let Some(v) = args.get(2)
                {
                    board.put(show_value(k), v.clone());
                }
                Some(Value::Void)
            }
            ("board", "get") => {
                if let Some(Value::BoardHandle(id)) = args.first()
                    && let Some(board) = self.boards.get(*id)
                    && let Some(k) = args.get(1)
                {
                    return Some(
                        board
                            .get_at(board.version(), &show_value(k))
                            .unwrap_or(Value::Null),
                    );
                }
                Some(Value::Null)
            }
            ("probe", "steps") => Some(Value::Int(
                i64::try_from(self.probe.steps).unwrap_or(i64::MAX),
            )),
            ("probe", "bytes") => Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            )),
            _ => None,
        }
    }

    pub(crate) fn eval_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = self.eval_io_and_core_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = eval_math_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        self.eval_collection_builtin(name, args, line)
    }

    fn eval_io_and_core_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "print" => {
                let rendered: Vec<String> = args.iter().map(show_value).collect();
                self.stdout.push_str(&rendered.join(" "));
                self.stdout.push('\n');
                Ok(Some(Value::Void))
            }
            "assert" => {
                if !matches!(args.first(), Some(Value::Bool(true))) {
                    let msg = args
                        .get(1)
                        .map_or_else(|| "assertion failed".to_owned(), show_value);
                    return Err(Control::Fault(VmFault::new("F001", line, msg)));
                }
                Ok(Some(Value::Void))
            }
            "len" => {
                let n = match args.first() {
                    Some(Value::List(xs)) => xs.len(),
                    Some(Value::Text(s)) => unicode_scalar_len(s),
                    Some(Value::Record(m)) => m.len(),
                    Some(Value::RingHandle(id)) => self.rings.get(*id).map_or(0, RingBuf::len),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "byte_len" => {
                let n = match args.first() {
                    Some(Value::Text(s)) => utf8_byte_len(s),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "is_ok" => Ok(Some(Value::Bool(!matches!(
                args.first(),
                Some(Value::Err { .. })
            )))),
            "read" => self.eval_read_builtin(args, line).map(Some),
            "write_csv" => self.eval_write_csv_builtin(args, line).map(Some),
            "sleep" => Ok(Some(Value::Void)),
            "env" => {
                let key = show_value(args.first().unwrap_or(&Value::Void));
                let val = self
                    .cfg
                    .env_vars
                    .get(&key)
                    .cloned()
                    .or_else(|| std::env::var(&key).ok());
                Ok(Some(val.map_or(Value::Null, Value::Text)))
            }
            "alloc_bytes" => Ok(Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            ))),
            _ => Ok(None),
        }
    }

    fn eval_read_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                "IO forbidden in @unit test",
            )));
        }
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let full = self.cfg.base_dir.join(&rel);
        match fs::read_to_string(&full) {
            Ok(raw) => {
                let ext = Path::new(&rel).extension().and_then(|s| s.to_str());
                let format = match ext {
                    Some("csv") => "csv",
                    Some("json") => "json",
                    _ => "text",
                };
                Ok(Value::Data {
                    format: format.to_owned(),
                    raw,
                })
            }
            Err(e) => Ok(Value::Err {
                kind: "IoError".to_owned(),
                message: e.to_string(),
                fields: BTreeMap::new(),
            }),
        }
    }

    fn eval_collection_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "upper" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_uppercase(),
            ))),
            "lower" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_lowercase(),
            ))),
            "first" => match args.first() {
                Some(Value::List(xs)) => Ok(Some(xs.first().cloned().unwrap_or(Value::Null))),
                _ => Ok(Some(Value::Null)),
            },
            "take" => {
                let n = usize::try_from(as_i64(args.get(1))).unwrap_or(0);
                match args.first().cloned() {
                    Some(Value::Stream(inner)) => {
                        Ok(Some(Value::Stream(Box::new(StreamOp::Take {
                            inner,
                            limit: n,
                        }))))
                    }
                    Some(Value::List(xs)) => {
                        Ok(Some(Value::List(xs.into_iter().take(n).collect())))
                    }
                    _ => Ok(Some(Value::List(Vec::new()))),
                }
            }
            "collect" => match args.first().cloned() {
                Some(Value::Stream(op)) => Ok(Some(Value::List(self.materialize_stream(*op)?))),
                Some(other) => Ok(Some(other)),
                None => Ok(Some(Value::List(Vec::new()))),
            },
            "sort" => {
                let Value::List(mut xs) = args.first().cloned().unwrap_or(Value::List(Vec::new()))
                else {
                    return Ok(Some(Value::List(Vec::new())));
                };
                if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
                    let fs = extract_floats(args.first());
                    return Ok(Some(Value::List(
                        sort_f64(&fs).into_iter().map(Value::Float).collect(),
                    )));
                }
                xs.sort_by_key(show_value);
                Ok(Some(Value::List(xs)))
            }
            "map" => self.eval_map_builtin(args, line).map(Some),
            "filter" => self.eval_filter_builtin(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn eval_map_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => {
                Ok(Value::Stream(Box::new(StreamOp::Map { inner, func, line })))
            }
            Some(Value::List(xs)) => {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(self.invoke_value(func.clone(), vec![x], line)?);
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }

    fn eval_filter_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => Ok(Value::Stream(Box::new(StreamOp::Filter {
                inner,
                pred: func,
                line,
            }))),
            Some(Value::List(xs)) => {
                let mut out = Vec::new();
                for x in xs {
                    if self.invoke_value(func.clone(), vec![x.clone()], line)? == Value::Bool(true)
                    {
                        out.push(x);
                    }
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }

    fn eval_write_csv_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                "IO forbidden in @unit test",
            )));
        }
        let rows = match args.first().cloned() {
            Some(Value::Stream(op)) => self.materialize_stream(*op)?,
            Some(Value::List(xs)) => xs,
            _ => Vec::new(),
        };
        let rel = show_value(args.get(1).unwrap_or(&Value::Void));
        let full = self.cfg.base_dir.join(&rel);
        let mut csv_out = String::new();
        if let Some(Value::Record(first)) = rows.first() {
            let headers: Vec<String> = first.keys().cloned().collect();
            csv_out.push_str(&headers.join(","));
            csv_out.push('\n');
            for row in &rows {
                if let Value::Record(rec) = row {
                    let cols: Vec<String> = headers
                        .iter()
                        .map(|h| {
                            rec.get(h).map_or_else(String::new, |v| match v {
                                Value::Quantity(f, _) => show_value(&Value::Float(*f)),
                                other => show_value(other),
                            })
                        })
                        .collect();
                    csv_out.push_str(&cols.join(","));
                    csv_out.push('\n');
                }
            }
        }
        match fs::write(&full, csv_out) {
            Ok(()) => Ok(Value::Void),
            Err(e) => Ok(Value::Err {
                kind: "IoError".to_owned(),
                message: e.to_string(),
                fields: BTreeMap::new(),
            }),
        }
    }
}

fn eval_std_pure_call(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    match (module, func) {
        ("bits", "and") => Some(Value::Int(
            bits::and(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "or") => Some(Value::Int(
            bits::or(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "xor") => Some(Value::Int(
            bits::xor(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "wrap_add") => Some(Value::Int(bits::wrap_add(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        ("html", "escape") => Some(Value::Text(html::escape(&show_value(
            args.first().unwrap_or(&Value::Void),
        )))),
        ("text", "trim") => Some(Value::Text(text::trim(&show_value(
            args.first().unwrap_or(&Value::Void),
        )))),
        ("text", "split") => {
            let s = show_value(args.first().unwrap_or(&Value::Void));
            let d = show_value(args.get(1).unwrap_or(&Value::Void));
            Some(Value::List(
                text::split(&s, &d).into_iter().map(Value::Text).collect(),
            ))
        }
        ("stats", "median") => {
            let fs = extract_floats(args.first());
            Some(stats::median(&fs).map_or(Value::Null, Value::Float))
        }
        ("json", "parse") => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            if json::parse_json(&raw).is_ok() {
                Some(Value::Data {
                    format: "json".to_owned(),
                    raw,
                })
            } else {
                Some(validation_err("", "invalid JSON"))
            }
        }
        ("csv", "parse") => Some(Value::Data {
            format: "csv".to_owned(),
            raw: show_value(args.first().unwrap_or(&Value::Void)),
        }),
        _ => None,
    }
}

fn eval_math_builtin(name: &str, args: &[Value], line: usize) -> Result<Option<Value>, Control> {
    match name {
        "div" => {
            let q = checked_div_i64(as_i64(args.first()), as_i64(args.get(1)))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "division error")))?;
            Ok(Some(Value::Int(q)))
        }
        "abs" => match args.first() {
            Some(Value::Int(v)) => v
                .checked_abs()
                .map(|x| Some(Value::Int(x)))
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(f.abs()))),
            _ => Ok(Some(Value::Int(0))),
        },
        "sqrt" => Ok(Some(Value::Float(as_f64(args.first()).sqrt()))),
        "round" => {
            let r = round_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "floor" => {
            let r = floor_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "int" => eval_int_cast(args.first(), line).map(Some),
        "float" => match args.first() {
            #[allow(clippy::cast_precision_loss)]
            Some(Value::Int(i)) => Ok(Some(Value::Float(*i as f64))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(*f))),
            _ => Ok(Some(Value::Float(0.0))),
        },
        "sum" => eval_sum(args.first(), line).map(Some),
        "mean" => {
            let fs = extract_floats(args.first());
            if fs.is_empty() {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "mean of empty list",
                )));
            }
            #[allow(clippy::cast_precision_loss)]
            Ok(Some(Value::Float(tree_sum_f64(&fs) / (fs.len() as f64))))
        }
        _ => Ok(None),
    }
}

fn eval_int_cast(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    match arg {
        Some(Value::Float(f)) => checked_float_to_i64(*f)
            .map(Value::Int)
            .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float"))),
        Some(Value::Int(i)) => Ok(Value::Int(*i)),
        Some(Value::Bool(b)) => Ok(Value::Int(i64::from(*b))),
        Some(Value::Text(s)) => Ok(Value::Int(s.trim().parse::<i64>().unwrap_or(0))),
        _ => Ok(Value::Int(0)),
    }
}

fn eval_sum(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    let Value::List(xs) = arg.cloned().unwrap_or(Value::List(Vec::new())) else {
        return Ok(Value::Int(0));
    };
    if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
        let fs = extract_floats(Some(&Value::List(xs)));
        return Ok(Value::Float(tree_sum_f64(&fs)));
    }
    let mut total = 0i64;
    for v in xs {
        if let Value::Int(n) = v {
            total = total
                .checked_add(n)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))?;
        }
    }
    Ok(Value::Int(total))
}
