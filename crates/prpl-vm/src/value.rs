//! Runtime values, canonical `show()` formatting matching the P0 oracle,
//! and fault codes (`F001`–`F009`).

use indexmap::IndexMap;
use prpl_stdlib::canonicalize_nan;
use prpl_syntax::ast::{FnDecl, LambdaBody, Pattern};
use std::collections::BTreeMap;

/// Lazy pull-based generator stream node (`04_streams.prpl`, `05_science.prpl`).
#[derive(Debug, Clone)]
pub enum StreamOp {
    /// Source generator function invocation.
    Gen {
        /// Generator function declaration.
        fd: Box<FnDecl>,
        /// Evaluated arguments.
        args: Vec<Value>,
        /// Call-site line number.
        line: usize,
    },
    /// Lazy filter stage.
    Filter {
        /// Upstream stream.
        inner: Box<Self>,
        /// Predicate closure.
        pred: Value,
        /// Call-site line number.
        line: usize,
    },
    /// Lazy map stage.
    Map {
        /// Upstream stream.
        inner: Box<Self>,
        /// Transform closure.
        func: Value,
        /// Call-site line number.
        line: usize,
    },
    /// Bounded prefix stage.
    Take {
        /// Upstream stream.
        inner: Box<Self>,
        /// Maximum items to pull.
        limit: usize,
    },
    /// Lazy streaming file-lines source (`read_lines(path)`).
    FileLines {
        /// Filesystem path (when not reading from `virtual_fs`).
        path: Option<std::path::PathBuf>,
        /// In-memory content when backed by `virtual_fs`.
        virtual_content: Option<String>,
    },
    /// Lazy line-aligned streaming file-chunks source (`read_chunks(path, chunk_bytes)`).
    FileChunks {
        /// Filesystem path (when not reading from `virtual_fs`).
        path: Option<std::path::PathBuf>,
        /// In-memory content when backed by `virtual_fs`.
        virtual_content: Option<String>,
        /// Maximum chunk byte target.
        chunk_bytes: usize,
    },
}

/// Runtime PRPL value in the Tier-0 reference VM.
#[derive(Debug, Clone)]
pub enum Value {
    /// 64-bit signed integer (`int`).
    Int(i64),
    /// IEEE 754 64-bit float (`float`).
    Float(f64),
    /// Physical quantity (`float<unit>`).
    Quantity(f64, BTreeMap<String, i32>),
    /// Boolean (`bool`).
    Bool(bool),
    /// UTF-8 string (`text`).
    Text(String),
    /// Null optional (`null`).
    Null,
    /// Unit/empty value (`void`).
    Void,
    /// Opaque external data (`read(...)`) awaiting `as T` validation.
    Data {
        /// Format hint (`"csv"`, `"json"`, `"text"`).
        format: String,
        /// Raw payload string.
        raw: String,
    },
    /// Homogeneous list (`T[]`).
    List(Vec<Value>),
    /// Structural or nominal record (preserves insertion order matching P0 oracle).
    Record(IndexMap<String, Value>),
    /// Enum variant value (`Enum.Variant(fields...)`).
    Enum {
        /// Enum type name.
        enum_name: String,
        /// Variant name.
        variant: String,
        /// Positional payload fields.
        fields: Vec<Value>,
    },
    /// Typed error value (`T or E`).
    Err {
        /// Error kind (`"ValidationError"`, `"IoError"`, `"MemoryError"`, `"NodeError"`).
        kind: String,
        /// Human-readable message.
        message: String,
        /// Structured fields (e.g. `field`, `needed`, `limit`).
        fields: BTreeMap<String, Value>,
    },
    /// First-class closure value.
    Closure {
        /// Parameter patterns.
        params: Vec<Pattern>,
        /// Lambda expression or block body.
        body: LambdaBody,
        /// Captured lexical environment.
        env: BTreeMap<String, Value>,
    },
    /// Fixed-capacity `Ring<T>` handle ID in VM table.
    RingHandle(usize),
    /// MVCC `Board<T>` handle ID in VM table.
    BoardHandle(usize),
    /// Lazy pull-based generator stream (`yield T`).
    Stream(Box<StreamOp>),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => {
                canonicalize_nan(*a).to_bits() == canonicalize_nan(*b).to_bits()
            }
            (Self::Quantity(a, ua), Self::Quantity(b, ub)) => {
                canonicalize_nan(*a).to_bits() == canonicalize_nan(*b).to_bits() && ua == ub
            }
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Null, Self::Null) | (Self::Void, Self::Void) => true,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Record(a), Self::Record(b)) => a == b,
            (
                Self::Enum {
                    enum_name: e1,
                    variant: v1,
                    fields: f1,
                },
                Self::Enum {
                    enum_name: e2,
                    variant: v2,
                    fields: f2,
                },
            ) => e1 == e2 && v1 == v2 && f1 == f2,
            (
                Self::Err {
                    kind: k1,
                    message: m1,
                    ..
                },
                Self::Err {
                    kind: k2,
                    message: m2,
                    ..
                },
            ) => k1 == k2 && m1 == m2,
            _ => false,
        }
    }
}

/// Runtime fault exiting with code `2` (`F001`–`F009`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmFault {
    /// Normative fault code (`"F001"`–`"F009"`).
    pub code: &'static str,
    /// 1-based source line number.
    pub line: usize,
    /// Plain-English fault description.
    pub message: String,
}

impl VmFault {
    /// Create a runtime fault.
    pub fn new(code: &'static str, line: usize, message: impl Into<String>) -> Self {
        Self {
            code,
            line,
            message: message.into(),
        }
    }
}

/// Estimated bytes for the memory simulation (`S-MEM-3`), matching P0 `size_of`.
pub fn size_of_value(val: &Value) -> u64 {
    match val {
        Value::Text(s) => 16 + u64::try_from(s.len()).unwrap_or(0),
        Value::Record(m) => 16 + 8 * u64::try_from(m.len()).unwrap_or(0),
        Value::List(xs) => 16 + 8 * u64::try_from(xs.len()).unwrap_or(0),
        Value::Data { raw, .. } => 16 + u64::try_from(raw.len()).unwrap_or(0),
        _ => 0,
    }
}

/// Deep estimated bytes of a value and all nested lists/records.
pub fn size_deep_value(val: &Value) -> u64 {
    let mut n = size_of_value(val);
    match val {
        Value::List(xs) => {
            for x in xs {
                n += size_deep_value(x);
            }
        }
        Value::Record(m) => {
            for v in m.values() {
                n += size_deep_value(v);
            }
        }
        _ => {}
    }
    n
}

/// Format a PRPL runtime value canonically, matching the frozen P0 VM `show()`.
pub fn show_value(val: &Value) -> String {
    match val {
        Value::Int(v) => v.to_string(),
        Value::Float(v) => format_float(*v),
        Value::Quantity(v, dims) => {
            let num = format_float(*v);
            if dims.is_empty() {
                num
            } else {
                let mut pos = Vec::new();
                let mut neg = Vec::new();
                for (k, p) in dims {
                    if *p > 0 {
                        pos.push(if *p == 1 {
                            k.clone()
                        } else {
                            format!("{k}^{p}")
                        });
                    } else if *p < 0 {
                        let ap = -*p;
                        neg.push(if ap == 1 {
                            k.clone()
                        } else {
                            format!("{k}^{ap}")
                        });
                    }
                }
                let unit_str = match (pos.is_empty(), neg.is_empty()) {
                    (false, true) => pos.join("*"),
                    (false, false) => format!("{}/{}", pos.join("*"), neg.join("*")),
                    (true, false) => format!("1/{}", neg.join("*")),
                    (true, true) => String::new(),
                };
                if unit_str.is_empty() {
                    num
                } else {
                    format!("{num} {unit_str}")
                }
            }
        }
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Value::Text(s) => s.clone(),
        Value::Null => "null".to_owned(),
        Value::Void => String::new(),
        Value::Data { raw, .. } => raw.clone(),
        Value::List(items) => {
            let inner: Vec<String> = items.iter().map(show_quoted).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Record(fields) => {
            let inner: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{k}: {}", show_quoted(v)))
                .collect();
            format!("{{ {} }}", inner.join(", "))
        }
        Value::Enum {
            enum_name,
            variant,
            fields,
        } => {
            if fields.is_empty() {
                format!("{enum_name}.{variant}")
            } else {
                let fs: Vec<String> = fields.iter().map(show_quoted).collect();
                format!("{enum_name}.{variant}({})", fs.join(", "))
            }
        }
        Value::Err { kind, message, .. } => format!("{kind}({message})"),
        Value::Closure { .. } => "<fn>".to_owned(),
        Value::RingHandle(id) => format!("Ring#{id}"),
        Value::BoardHandle(id) => format!("Board#{id}"),
        Value::Stream(_) => "<stream>".to_owned(),
    }
}

fn show_quoted(v: &Value) -> String {
    match v {
        Value::Text(s) => format!("\"{s}\""),
        other => show_value(other),
    }
}

fn format_float(v: f64) -> String {
    let c = canonicalize_nan(v);
    if c.is_nan() {
        return "NaN".to_owned();
    }
    if c.is_infinite() {
        return if c.is_sign_positive() { "inf" } else { "-inf" }.to_owned();
    }
    if c == 0.0 {
        return "0.0".to_owned();
    }
    let s = format!("{c}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}
