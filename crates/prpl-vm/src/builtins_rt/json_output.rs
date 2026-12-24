//! Encode directly into the response buffer. Fixed-width integers can
//! exceed the range of a `serde_json::Number`. Only the decimal digits of a
//! PRPL integer bypass the JSON serializer, never caller-provided strings.

use crate::value::{Value, show_value};
use indexmap::IndexMap;
use std::io::Write;

struct Output {
    bytes: Vec<u8>,
    redact: bool,
}

impl Output {
    fn new(redact: bool) -> Self {
        Self {
            bytes: Vec::new(),
            redact,
        }
    }

    fn scalar(&mut self, value: impl serde::Serialize) {
        serde_json::to_writer(&mut self.bytes, &value)
            .expect("serializing a JSON scalar to memory");
    }

    fn array(&mut self, items: &[Value]) {
        self.bytes.push(b'[');
        for (index, item) in items.iter().enumerate() {
            if index != 0 {
                self.bytes.push(b',');
            }
            self.value(item);
        }
        self.bytes.push(b']');
    }

    fn object<'a>(&mut self, fields: impl Iterator<Item = (&'a String, &'a Value)>) {
        self.bytes.push(b'{');
        for (index, (key, value)) in fields.enumerate() {
            if index != 0 {
                self.bytes.push(b',');
            }
            self.scalar(key);
            self.bytes.push(b':');
            if self.redact && prpl_constants::is_secret_log_key(key) {
                self.scalar(prpl_constants::REDACTED_LOG_VALUE);
            } else {
                self.value(value);
            }
        }
        self.bytes.push(b'}');
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::FloatList(items) => self.scalar(items.as_ref()),
            Value::InputList(items) => self.array(items),
            Value::List(items) => self.array(items),
            Value::Record(fields) => self.object(fields.iter()),
            Value::Wide(n) => write!(self.bytes, "{n}").expect("writing integer to memory"),
            Value::Int(n) => self.scalar(n),
            Value::Unsigned(n) => self.scalar(n),
            Value::Float(n) => self.scalar(n),
            Value::Bool(b) => self.scalar(b),
            Value::Text(s) | Value::JsonText(s) => self.scalar(s),
            Value::Null | Value::Void => self.bytes.extend_from_slice(b"null"),
            other => self.scalar(show_value(other)),
        }
    }

    fn text(self) -> String {
        String::from_utf8(self.bytes).expect("the JSON serializer only emits UTF-8")
    }
}

pub(super) fn format(value: &Value) -> String {
    let mut output = Output::new(false);
    output.value(value);
    output.text()
}

pub(crate) fn array(values: &[Value]) -> String {
    let mut output = Output::new(false);
    output.array(values);
    output.text()
}

pub(super) fn lines(value: &Value) -> Result<String, &'static str> {
    let mut output = Output::new(false);
    let rows: &[Value] = match value {
        Value::InputList(xs) => xs,
        Value::List(xs) => xs,
        Value::FloatList(xs) => {
            for number in xs.iter() {
                output.scalar(number);
                output.bytes.push(b'\n');
            }
            return Ok(output.text());
        }
        _ => return Err(prpl_diag::native::JSONL_REQUIRES_A_LIST),
    };
    for row in rows {
        output.value(row);
        output.bytes.push(b'\n');
    }
    Ok(output.text())
}

fn is_reserved_log_key(key: &str) -> bool {
    matches!(key, "level" | "time" | "msg" | "trace_id" | "span_id")
}

pub(super) fn log(base: &IndexMap<String, Value>, user: Option<&Value>) -> String {
    let mut owned: Vec<(String, &Value)> = Vec::new();
    for (k, v) in base {
        owned.push((k.clone(), v));
    }
    if let Some(Value::Record(extra)) = user {
        for (k, v) in extra {
            let key = if is_reserved_log_key(k) {
                format!("field_{k}")
            } else {
                k.clone()
            };
            owned.push((key, v));
        }
    }
    let mut output = Output::new(true);
    output.object(owned.iter().map(|(k, v)| (k, *v)));
    output.text()
}
