//! Runtime values, canonical `show()` formatting matching the P0 oracle,
//! and fault codes (`F001`–`F009`).

use indexmap::IndexMap;
use prpl_stdlib::canonicalize_nan;
use prpl_syntax::ast::{FnDecl, LambdaBody, Pattern};
use std::collections::BTreeMap;

pub mod sets;
pub(crate) type Bindings<T> = prpl_syntax::bindings::IndexedBindings<T, sets::SetIndex>;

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
    /// Live incremental HTTP response line stream (`http.fetch_stream`).
    #[cfg(not(target_arch = "wasm32"))]
    HttpLines {
        /// Live socket-backed HTTP body line reader.
        reader:
            std::sync::Arc<std::sync::Mutex<crate::builtins_rt::http_client_vm::HttpStreamReader>>,
    },
}

/// Runtime PRPL value in the Tier-0 reference VM.
#[derive(Debug, Clone)]
pub enum Value {
    /// 64-bit signed integer (`int`).
    Int(i64),
    /// Unsigned integer above the signed range.
    Unsigned(u64),
    /// A fixed-width integer outside the inline signed and unsigned ranges.
    Wide(Box<crate::eval::words::Word>),
    /// IEEE 754 64-bit float (`float`).
    Float(f64),
    /// Exact base-10 decimal (`decimal`).
    Decimal(String),
    /// Physical quantity (`float<unit>`).
    Quantity(f64, BTreeMap<String, i32>),
    /// Boolean (`bool`).
    Bool(bool),
    /// UTF-8 string (`text`).
    Text(String),
    /// A JSON string remains distinct at an integer validation boundary (S-TYP-25).
    /// Text operations, including an explicit cast to text, produce ordinary text.
    JsonText(String),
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
    /// Immutable input array shared by request records until a consumer needs ownership.
    InputList(std::sync::Arc<[Value]>),
    /// Immutable float lane. Cloning a record or matrix shares its input rows.
    FloatList(std::sync::Arc<crate::float_row::FloatRow>),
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
    /// A named function passed as a value, including its parameter and return types.
    Function(Box<FnDecl>),
    /// First-class closure value.
    Closure {
        /// Parameter patterns, range guards, and optional `check(...)` types.
        params: Vec<(
            Pattern,
            Option<prpl_syntax::range_guard::Guard>,
            Option<prpl_syntax::ast::TypeExpr>,
        )>,
        /// Declaration line for the same diagnostics as a named function.
        declaration: usize,
        /// Lambda expression or block body.
        body: LambdaBody,
        /// Captured lexical environment. Keep its two maps out of every scalar slot.
        env: Box<Bindings<Value>>,
    },
    /// Fixed-capacity `Ring<T>` handle ID in VM table.
    RingHandle(usize),
    /// MVCC `Board<T>` handle ID in VM table.
    BoardHandle(usize),
    /// Opaque file identifier. The VM owns the descriptor.
    FileHandle(usize),
    /// Lazy pull-based generator stream (`yield T`).
    Stream(Box<StreamOp>),
}

// Normalize only the comparison key. Ordering, output and arithmetic keep the stored bits.
fn float_key(x: f64) -> u64 {
    if x == 0.0 {
        0
    } else {
        canonicalize_nan(x).to_bits()
    }
}

impl Value {
    fn equal_list(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::List(a), Self::List(b)) => a == b,
            (Self::InputList(a), Self::InputList(b)) => a == b,
            (Self::FloatList(a), Self::FloatList(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|(x, y)| float_key(*x) == float_key(*y))
            }
            (Self::InputList(_) | Self::FloatList(_), _)
            | (_, Self::InputList(_) | Self::FloatList(_)) => {
                self.clone().materialize() == other.clone().materialize()
            }
            _ => false,
        }
    }

    /// Keep a transformed batch shared when a decoder returns records with packed columns.
    pub(crate) fn share_batch(self) -> Self {
        match self {
            Self::List(rows) if rows.len() > 8 && rows.iter().all(|row| matches!(row,
                Self::Record(fields) if fields.values().any(|v| matches!(v, Self::FloatList(_) | Self::InputList(_)))
            )) => Self::InputList(rows.into()),
            other => other,
        }
    }

    /// Materialize only a list being operated on. Nested lists stay shared.
    #[must_use]
    pub fn materialize(self) -> Self {
        match self {
            Self::InputList(values) => Self::List(values.to_vec()),
            Self::FloatList(values) => {
                Self::List(values.iter().copied().map(Self::Float).collect())
            }
            other => other,
        }
    }

    fn primitive_name(&self) -> Option<&'static str> {
        use prpl_constants::types;
        match self {
            Self::Int(_) => Some(types::INT),
            Self::Unsigned(_) => Some(types::UINT64),
            Self::Wide(word) => Some(word.type_name()),
            Self::Float(_) => Some(types::FLOAT),
            Self::Decimal(_) => Some("decimal"),
            Self::Text(_) | Self::JsonText(_) => Some(types::TEXT),
            Self::Bool(_) => Some(types::BOOL),
            _ => None,
        }
    }

    pub(crate) fn matches_primitive(&self, name: &str) -> Option<bool> {
        use prpl_constants::types;
        if name == types::LIST {
            return Some(matches!(
                self,
                Self::List(_) | Self::InputList(_) | Self::FloatList(_)
            ));
        }
        if name == types::RECORD {
            return Some(matches!(self, Self::Record(_)));
        }
        if name == types::UINT64 {
            return Some(matches!(self, Self::Unsigned(_) | Self::Int(0..)));
        }
        if name == "decimal" || name == "Decimal" {
            return Some(matches!(self, Self::Decimal(_)));
        }
        matches!(name, types::INT | types::FLOAT | types::TEXT | types::BOOL)
            .then(|| self.primitive_name() == Some(name))
    }

    /// Return the runtime type label shown by the debugger.
    pub fn debugger_type(&self) -> &str {
        match self {
            Self::Quantity(_, _) => "quantity",
            Self::Null => prpl_constants::types::NULL,
            Self::Void => prpl_constants::types::VOID,
            Self::Data { .. } => "data",
            Self::List(_) | Self::InputList(_) | Self::FloatList(_) => "list",
            Self::Record(_) => "record",
            Self::Enum { enum_name, .. } if enum_name.is_empty() => "enum",
            Self::Enum { enum_name, .. } => enum_name,
            Self::Err { kind, .. } => kind,
            Self::Unsigned(_)
            | Self::Wide(_)
            | Self::Int(_)
            | Self::Float(_)
            | Self::Decimal(_)
            | Self::Bool(_)
            | Self::Text(_)
            | Self::JsonText(_) => self.primitive_name().expect("primitive type"),
            resource => resource.resource_type(),
        }
    }

    fn resource_type(&self) -> &'static str {
        match self {
            Self::Closure { .. } | Self::Function(_) => "fn",
            Self::RingHandle(_) => "Ring",
            Self::FileHandle(_) => "File",
            Self::BoardHandle(_) => "Board",
            Self::Stream(_) => "stream",
            _ => unreachable!(),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Unsigned(a), Self::Unsigned(b)) => a == b,
            (Self::Wide(a), Self::Wide(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => float_key(*a) == float_key(*b),
            (Self::Decimal(a), Self::Decimal(b)) => prpl_stdlib::decimal::cmp(a, b) == Ok(0),
            (Self::Quantity(a, ua), Self::Quantity(b, ub)) => {
                float_key(*a) == float_key(*b) && ua == ub
            }
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Text(a) | Self::JsonText(a), Self::Text(b) | Self::JsonText(b)) => a == b,
            (Self::Null, Self::Null) | (Self::Void, Self::Void) => true,
            (Self::List(_) | Self::FloatList(_) | Self::InputList(_), _) => self.equal_list(other),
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
            ) => (e1, v1, f1) == (e2, v2, f2),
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
            ) => (k1, m1) == (k2, m2),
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
        Value::Text(s) | Value::JsonText(s) => 16 + u64::try_from(s.len()).unwrap_or(0),
        Value::Record(m) => 16 + 8 * u64::try_from(m.len()).unwrap_or(0),
        Value::List(xs) => 16 + 8 * u64::try_from(xs.len()).unwrap_or(0),
        Value::InputList(xs) => 16 + 8 * u64::try_from(xs.len()).unwrap_or(0),
        Value::FloatList(xs) => 16 + 8 * u64::try_from(xs.len()).unwrap_or(0),
        Value::Data { raw, .. } => 16 + u64::try_from(raw.len()).unwrap_or(0),
        _ => 0,
    }
}

/// Deep estimated bytes of a value and all nested lists/records.
pub fn size_deep_value(val: &Value) -> u64 {
    let mut n = size_of_value(val);
    match val {
        Value::InputList(xs) => n += xs.iter().map(size_deep_value).sum::<u64>(),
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

/// Format a PRPL runtime value for display.
pub fn show_value(val: &Value) -> String {
    match val {
        Value::Unsigned(v) => v.to_string(),
        Value::Wide(v) => v.to_string(),
        Value::Int(v) => v.to_string(),
        Value::Float(v) => format_float(*v),
        Value::Quantity(v, dims) => format_quantity(*v, dims),
        Value::Bool(b) => b.to_string(),
        Value::Decimal(s) | Value::Text(s) | Value::JsonText(s) | Value::Data { raw: s, .. } => {
            s.clone()
        }
        Value::Null => "null".to_owned(),
        Value::Void => String::new(),
        Value::InputList(_) | Value::FloatList(_) => show_value(&val.clone().materialize()),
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
        } => format_enum(enum_name, variant, fields),
        Value::Err { kind, message, .. } => format!("{kind}({message})"),
        resource => format_resource(resource),
    }
}

fn format_resource(val: &Value) -> String {
    match val {
        Value::Closure { .. } | Value::Function(_) => "<fn>".to_owned(),
        Value::RingHandle(id) => format!("Ring#{id}"),
        Value::FileHandle(_) => "<file>".to_owned(),
        Value::BoardHandle(id) => format!("Board#{id}"),
        Value::Stream(_) => "<stream>".to_owned(),
        _ => unreachable!(),
    }
}

fn format_enum(enum_name: &str, variant: &str, fields: &[Value]) -> String {
    if fields.is_empty() {
        format!("{enum_name}.{variant}")
    } else {
        let fs: Vec<String> = fields.iter().map(show_quoted).collect();
        format!("{enum_name}.{variant}({})", fs.join(", "))
    }
}

fn format_quantity(value: f64, dimensions: &BTreeMap<String, i32>) -> String {
    let number = format_float(value);
    match quantity_unit(dimensions) {
        Some(unit) => format!("{number} {unit}"),
        None => number,
    }
}

/// Unit spelling shared by printing and table row literals.
#[must_use]
pub fn quantity_unit(dimensions: &BTreeMap<String, i32>) -> Option<String> {
    let mut numerator = Vec::new();
    let mut denominator = Vec::new();
    for (name, power) in dimensions {
        let terms = match power.cmp(&0) {
            std::cmp::Ordering::Equal => continue,
            std::cmp::Ordering::Greater => &mut numerator,
            std::cmp::Ordering::Less => &mut denominator,
        };
        let magnitude = power.unsigned_abs();
        terms.push(if magnitude == 1 {
            name.clone()
        } else {
            format!("{name}^{magnitude}")
        });
    }
    match (numerator.is_empty(), denominator.is_empty()) {
        (true, true) => None,
        (false, true) => Some(numerator.join("*")),
        (true, false) => Some(format!("1/{}", denominator.join("*"))),
        (false, false) => Some(format!("{}/{}", numerator.join("*"), denominator.join("*"))),
    }
}

fn show_quoted(v: &Value) -> String {
    match v {
        Value::Text(s) | Value::JsonText(s) => format!("\"{s}\""),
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

#[test]
fn debugger_distinguishes_named_enums_handles_and_callable_values() {
    assert_eq!(show_value(&Value::FileHandle(3)), "<file>");
    assert_eq!(show_value(&Value::BoardHandle(9)), "Board#9");
    assert_eq!(show_value(&Value::RingHandle(5)), "Ring#5");
    let enumeration = |name: &str| Value::Enum {
        enum_name: name.to_owned(),
        variant: "Ready".into(),
        fields: vec![],
    };
    assert_eq!(enumeration("").debugger_type(), "enum");
    assert_eq!(enumeration("State").debugger_type(), "State");
    assert_eq!(Value::RingHandle(1).debugger_type(), "Ring");
    assert_eq!(Value::BoardHandle(2).debugger_type(), "Board");
    assert_eq!(Value::FileHandle(3).debugger_type(), "File");
    let parsed = prpl_syntax::parse("fn numbers(): yield int { yield 1 }", "debug.prpl");
    let prpl_syntax::ast::Item::FnDecl(fd) = &parsed.program.items[0] else {
        panic!("expected generator")
    };
    assert_eq!(Value::Function(Box::new(fd.clone())).debugger_type(), "fn");
    assert_eq!(show_value(&Value::Function(Box::new(fd.clone()))), "<fn>");
    let stream = StreamOp::Gen {
        fd: Box::new(fd.clone()),
        args: vec![],
        line: 1,
    };
    assert_eq!(Value::Stream(Box::new(stream)).debugger_type(), "stream");
}

#[test]
fn float_equality_matches_set_membership_without_changing_sort_order() {
    use crate::float_row::FloatRow;
    let packed = |x| Value::FloatList(FloatRow::plain(vec![x]).into());
    let amount = |x, unit: &str| Value::Quantity(x, BTreeMap::from([(unit.into(), 1)]));
    for (x, y, equal) in [
        (0.0, -0.0, true),
        (-0.0, f64::from_bits(1), false),
        (f64::NAN, -f64::NAN, true),
        (1.0, 1.0, true),
        (0.0, 1.0, false),
        (1.0, -1.0, false),
    ] {
        let a = Value::Float(x);
        let b = Value::Float(y);
        assert_eq!(a == b, equal);
        assert_eq!(sets::contains(std::slice::from_ref(&a), &b), equal);
        assert_eq!(packed(x) == packed(y), equal);
        assert_eq!(packed(x) == Value::List(vec![b]), equal);
        assert_eq!(amount(x, "m") == amount(y, "m"), equal);
        assert_ne!(amount(x, "m"), amount(y, "s"));
    }
    assert!(prpl_stdlib::total_cmp_f64(-0.0, 0.0).is_lt());
}
