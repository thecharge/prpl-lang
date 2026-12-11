//! Context-aware LSP completion provider (`Task 13.4`):
//! dot-triggered member/method/record-field completions, `@` decorators,
//! `std/*` module members, local variables, types, keywords, and built-ins.

use crate::features::build_completions;
use prpl_check::{CheckResult, RecordSchema, Ty, check_program};
use prpl_syntax::ast::{Expr, ForKind, Item, Pattern, Program, Stmt, TypeExpr};
use prpl_syntax::parse;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Build context-aware completion items at `(uri, line, character)`.
pub fn build_completions_at(
    docs: &BTreeMap<String, String>,
    uri: &str,
    line: usize,
    character: usize,
) -> Vec<Value> {
    if let Some(text) = docs.get(uri)
        && let Some(line_str) = text.lines().nth(line)
    {
        let prefix = utf8_prefix(line_str, character);
        if let Some(dot_items) = try_dot_completions(uri, text, prefix) {
            return dot_items;
        }
        if prefix.trim_end().ends_with('@')
            || prefix
                .rsplit(|c: char| c.is_whitespace() || c == '(' || c == '{')
                .next()
                .is_some_and(|w| w.starts_with('@'))
        {
            return decorator_completions();
        }
    }
    let mut items = build_completions(docs);
    for ty in [
        "int", "float", "text", "bool", "void", "Data", "Ring", "Board",
    ] {
        items.push(json!({ "label": ty, "kind": 7, "detail": "PRPL core type" }));
    }
    if let Some(text) = docs.get(uri) {
        append_local_var_completions(uri, text, &mut items);
    }
    items
}

fn utf8_prefix(line: &str, character: usize) -> &str {
    match line.char_indices().nth(character) {
        Some((byte_idx, _)) => &line[..byte_idx],
        None => line,
    }
}

fn try_dot_completions(uri: &str, text: &str, prefix: &str) -> Option<Vec<Value>> {
    let before_word = prefix.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let receiver_part = before_word.strip_suffix('.')?;
    let recv: String = receiver_part
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if recv.is_empty() {
        return Some(common_member_completions());
    }
    if let Some(mod_items) = std_module_member_completions(&recv) {
        return Some(mod_items);
    }
    let parsed = parse(text, uri);
    let checked = check_program(&parsed.program, uri);
    if let Some(schema) = checked.records.get(&recv) {
        return Some(record_field_completions(schema));
    }
    if let Some(ty) = infer_var_type_in_program(&parsed.program, &checked, &recv) {
        return Some(member_completions_for_ty(&ty, &checked));
    }
    Some(common_member_completions())
}

fn infer_var_type_in_program(program: &Program, checked: &CheckResult, name: &str) -> Option<Ty> {
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Some(ty) = infer_var_in_item(inner, checked, name) {
            return Some(ty);
        }
    }
    None
}

fn infer_var_in_item(item: &Item, checked: &CheckResult, name: &str) -> Option<Ty> {
    match item {
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(v),
            ty,
            value,
            ..
        }) if v == name => Some(
            ty.as_ref()
                .map_or_else(|| guess_expr_ty(value, checked), type_expr_hint),
        ),
        Item::FnDecl(fd) => {
            for p in &fd.params {
                if let Pattern::Ident(pn) = &p.pat
                    && pn == name
                {
                    return Some(type_expr_hint(&p.ty));
                }
            }
            for stmt in &fd.body.stmts {
                if let Stmt::Let {
                    pat: Pattern::Ident(v),
                    ty,
                    value,
                    ..
                } = stmt
                    && v == name
                {
                    return Some(
                        ty.as_ref()
                            .map_or_else(|| guess_expr_ty(value, checked), type_expr_hint),
                    );
                }
            }
            None
        }
        Item::Stmt(Stmt::Expr {
            expr:
                Expr::For {
                    kind:
                        ForKind::Each {
                            pat: Pattern::Ident(v),
                            ..
                        },
                    ..
                },
            ..
        }) if v == name => checked.records.keys().next().map(|r| Ty::Record(r.clone())),
        _ => None,
    }
}

fn guess_expr_ty(expr: &Expr, checked: &CheckResult) -> Ty {
    match expr {
        Expr::List { .. } | Expr::Range { .. } => Ty::List(Box::new(Ty::Unknown)),
        Expr::Str { .. } => Ty::Text,
        Expr::Int { .. } => Ty::Int,
        Expr::Float { .. } => Ty::Float,
        Expr::Bool { .. } => Ty::Bool,
        Expr::Record { .. } => checked
            .records
            .keys()
            .next()
            .map_or(Ty::Unknown, |k| Ty::Record(k.clone())),
        Expr::Or { left, .. } => guess_expr_ty(left, checked),
        Expr::As { ty, .. } => type_expr_hint(ty),
        _ => Ty::Unknown,
    }
}

fn type_expr_hint(ty: &TypeExpr) -> Ty {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("int") => Ty::Int,
            Some("float") => Ty::Float,
            Some("text") => Ty::Text,
            Some("bool") => Ty::Bool,
            Some(other) => Ty::Record(other.to_owned()),
            None => Ty::Unknown,
        },
        TypeExpr::List(inner) | TypeExpr::Array { elem: inner, .. } => {
            Ty::List(Box::new(type_expr_hint(inner)))
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } | TypeExpr::Optional(base) => {
            type_expr_hint(base)
        }
        _ => Ty::Unknown,
    }
}

fn record_field_completions(schema: &RecordSchema) -> Vec<Value> {
    let mut out: Vec<Value> = schema
        .fields
        .iter()
        .map(|f| {
            json!({
                "label": f.name,
                "kind": 5,
                "detail": format!("{}.{}: {:?}", schema.name, f.name, f.ty),
                "documentation": format!("Field `{}` on record `{}`.", f.name, schema.name),
            })
        })
        .collect();
    out.extend(record_method_completions());
    out
}

fn member_completions_for_ty(ty: &Ty, checked: &CheckResult) -> Vec<Value> {
    match ty {
        Ty::Record(name) => checked
            .records
            .get(name)
            .map_or_else(record_method_completions, record_field_completions),
        Ty::List(_) => list_member_completions(),
        Ty::Text => text_member_completions(),
        Ty::Int => int_member_completions(),
        Ty::Float => float_member_completions(),
        _ => common_member_completions(),
    }
}

fn to_items(entries: &[(&str, u32, &str, &str)]) -> Vec<Value> {
    entries
        .iter()
        .map(|(l, k, d, doc)| json!({ "label": l, "kind": k, "detail": d, "documentation": doc }))
        .collect()
}

const LIST_MEMBERS: &[(&str, u32, &str, &str)] = &[
    ("len", 5, "int", "Number of elements in the list."),
    (
        "is_empty",
        5,
        "bool",
        "True when the list has zero elements.",
    ),
    ("first", 5, "T?", "First element or null if empty."),
    ("last", 5, "T?", "Last element or null if empty."),
    (
        "map",
        2,
        "fn(fn(T): U): U[]",
        "Transform every element with a closure.",
    ),
    (
        "filter",
        2,
        "fn(fn(T): bool): T[]",
        "Keep elements where predicate is true.",
    ),
    (
        "reduce",
        2,
        "fn(init, fn(acc, x): U): U",
        "Fold elements into a single value.",
    ),
    (
        "find",
        2,
        "fn(fn(T): bool): T?",
        "First matching element or null.",
    ),
    (
        "some",
        2,
        "fn(fn(T): bool): bool",
        "True if any element matches.",
    ),
    (
        "every",
        2,
        "fn(fn(T): bool): bool",
        "True if all elements match.",
    ),
    (
        "slice",
        2,
        "fn(start, end?): T[]",
        "Extract sub-list (supports negative indices).",
    ),
    ("take", 2, "fn(n): T[]", "First n elements."),
    ("drop", 2, "fn(n): T[]", "Skip first n elements."),
    (
        "chunk",
        2,
        "fn(size): T[][]",
        "Split into chunks of given size.",
    ),
    ("reverse", 2, "fn(): T[]", "Return reversed copy."),
    ("sort", 2, "fn(): T[]", "Return sorted copy (total order)."),
    (
        "unique",
        2,
        "fn(): T[]",
        "Remove duplicates preserving order.",
    ),
    (
        "flatten",
        2,
        "fn(): T[]",
        "Flatten one level of nested lists.",
    ),
    ("contains", 2, "fn(x): bool", "True when list contains x."),
    ("index_of", 2, "fn(x): int", "Index of x or -1 if absent."),
    ("push", 2, "fn(x): T[]", "Return new list with x appended."),
    ("concat", 2, "fn(other): T[]", "Concatenate two lists."),
    ("join", 2, "fn(sep): text", "Join elements into text."),
    (
        "enumerate",
        2,
        "fn(): { index, value }[]",
        "Pair each element with its index.",
    ),
    ("zip", 2, "fn(other): [T, U][]", "Zip elements pairwise."),
    ("sum", 2, "fn(): int | float", "Sum all numeric elements."),
    ("min", 2, "fn(): T?", "Smallest element or null."),
    ("max", 2, "fn(): T?", "Largest element or null."),
];

fn list_member_completions() -> Vec<Value> {
    to_items(LIST_MEMBERS)
}

fn text_member_completions() -> Vec<Value> {
    to_items(&[
        ("len", 5, "int", "Unicode scalar character count."),
        ("byte_len", 5, "int", "UTF-8 byte length."),
        ("is_empty", 5, "bool", "True when text is empty."),
        ("chars", 5, "text[]", "List of Unicode scalar characters."),
        ("lines", 5, "text[]", "List of lines."),
        ("upper", 2, "fn(): text", "Uppercase text."),
        ("lower", 2, "fn(): text", "Lowercase text."),
        (
            "trim",
            2,
            "fn(): text",
            "Strip leading and trailing whitespace.",
        ),
        ("split", 2, "fn(sep): text[]", "Split text on separator."),
        (
            "replace",
            2,
            "fn(from, to): text",
            "Replace all occurrences.",
        ),
        (
            "contains",
            2,
            "fn(sub): bool",
            "True when text contains substring.",
        ),
        (
            "starts_with",
            2,
            "fn(pre): bool",
            "True when text starts with prefix.",
        ),
        (
            "ends_with",
            2,
            "fn(suf): bool",
            "True when text ends with suffix.",
        ),
        (
            "slice",
            2,
            "fn(start, end?): text",
            "Slice by Unicode scalar index.",
        ),
        ("repeat", 2, "fn(n): text", "Repeat text n times."),
        ("reverse", 2, "fn(): text", "Reverse Unicode characters."),
    ])
}

fn int_member_completions() -> Vec<Value> {
    to_items(&[
        ("abs", 5, "int", "Absolute value."),
        ("is_even", 5, "bool", "True when divisible by 2."),
        ("is_odd", 5, "bool", "True when not divisible by 2."),
        ("sign", 5, "int", "Sign (-1, 0, or 1)."),
        ("min", 2, "fn(other): int", "Minimum of two integers."),
        ("max", 2, "fn(other): int", "Maximum of two integers."),
        (
            "clamp",
            2,
            "fn(lo, hi): int",
            "Clamp integer into [lo, hi].",
        ),
        ("to_float", 2, "fn(): float", "Convert explicitly to float."),
        ("to_text", 2, "fn(): text", "Format integer as text."),
    ])
}

fn float_member_completions() -> Vec<Value> {
    to_items(&[
        ("abs", 5, "float", "Absolute value."),
        ("floor", 5, "int", "Largest integer <= value."),
        ("ceil", 5, "int", "Smallest integer >= value."),
        ("round", 5, "int", "Nearest integer."),
        (
            "is_finite",
            5,
            "bool",
            "True when neither NaN nor infinite.",
        ),
        ("is_nan", 5, "bool", "True when NaN."),
        ("sqrt", 2, "fn(): float", "Square root."),
        (
            "clamp",
            2,
            "fn(lo, hi): float",
            "Clamp float into [lo, hi].",
        ),
        ("to_int", 2, "fn(): int", "Truncate explicitly to int."),
        ("to_text", 2, "fn(): text", "Format float as text."),
    ])
}

fn record_method_completions() -> Vec<Value> {
    to_items(&[
        ("keys", 5, "text[]", "Ordered list of record field names."),
        ("values", 5, "any[]", "Ordered list of record field values."),
        ("len", 5, "int", "Number of fields in the record."),
        (
            "entries",
            2,
            "fn(): { key, value }[]",
            "List of { key, value } entries.",
        ),
        ("has", 2, "fn(key): bool", "True when field exists."),
        (
            "get",
            2,
            "fn(key, default?): any",
            "Field value or default.",
        ),
        (
            "merge",
            2,
            "fn(other): record",
            "Return merged copy with overrides.",
        ),
    ])
}

fn common_member_completions() -> Vec<Value> {
    let mut items = list_member_completions();
    items.extend(text_member_completions());
    items.extend(record_method_completions());
    items
}

fn std_module_member_completions(module: &str) -> Option<Vec<Value>> {
    let members: &[(&str, &str)] = match module {
        "mem" => &[
            ("limit", "mem.limit(bytes, () => { ... })"),
            ("ring", "mem.ring(cap)"),
            ("push", "mem.push(ring, val)"),
            ("items", "mem.items(ring)"),
        ],
        "board" => &[
            ("new", "board.new()"),
            ("set", "board.set(b, key, val)"),
            ("get", "board.get(b, key)"),
            ("get_or_make", "board.get_or_make(b, key, fn)"),
        ],
        "json" => &[
            ("parse", "json.parse(text)"),
            ("stringify", "json.stringify(val)"),
        ],
        "csv" => &[("parse", "csv.parse(text)"), ("write", "csv.write(rows)")],
        "text" => &[
            ("upper", "text.upper(s)"),
            ("lower", "text.lower(s)"),
            ("trim", "text.trim(s)"),
            ("split", "text.split(s, sep)"),
            ("replace", "text.replace(s, from, to)"),
            ("contains", "text.contains(s, sub)"),
        ],
        "stats" => &[
            ("mean", "stats.mean(xs)"),
            ("median", "stats.median(xs)"),
            ("stdev", "stats.stdev(xs)"),
        ],
        "bits" => &[
            ("and", "bits.and(a, b)"),
            ("or", "bits.or(a, b)"),
            ("xor", "bits.xor(a, b)"),
            ("shl", "bits.shl(a, n)"),
            ("shr", "bits.shr(a, n)"),
            ("popcount", "bits.popcount(a)"),
        ],
        "testing" => &[
            ("snapshot", "testing.snapshot(name, val)"),
            ("tempdir", "testing.tempdir()"),
            ("run", "testing.run(fn)"),
        ],
        "probe" => &[("steps", "probe.steps()"), ("bytes", "probe.bytes()")],
        _ => return None,
    };
    Some(
        members
            .iter()
            .map(|(name, sig)| {
                json!({
                    "label": name,
                    "kind": 3,
                    "detail": format!("std/{module}.{sig}"),
                })
            })
            .collect(),
    )
}

fn decorator_completions() -> Vec<Value> {
    [
        (
            "doc",
            "@doc(\"language/chapter\") — bind test to documentation",
        ),
        ("unit", "@unit — unit test tier"),
        ("integration", "@integration — integration test tier"),
        ("e2e", "@e2e — end-to-end test tier"),
        ("pack", "@pack — forbid record field reordering/padding"),
        ("align", "@align(N) — explicit byte alignment"),
        ("pin", "@pin — pin value in memory"),
        ("span", "@span(\"name\") — OpenTelemetry trace span"),
        ("gpu", "@gpu — GPU kernel function"),
        ("stage", "@stage(\"name\") — distributed execution stage"),
        ("checkpoint", "@checkpoint — resumable stage checkpoint"),
        ("idempotent", "@idempotent — retry-safe function"),
        ("bound", "@bound(N) — SMT loop unroll bound"),
        (
            "allow_unsafe",
            "@allow_unsafe(\"reason\") — FFI escape hatch",
        ),
    ]
    .into_iter()
    .map(|(name, detail)| json!({ "label": name, "kind": 14, "detail": detail }))
    .collect()
}

fn append_local_var_completions(uri: &str, text: &str, items: &mut Vec<Value>) {
    let parsed = parse(text, uri);
    let mut seen = BTreeSet::new();
    let mut push_pat = |pat: &Pattern, out: &mut Vec<Value>| {
        if let Pattern::Ident(name) = pat
            && name != "_"
            && seen.insert(name.clone())
        {
            out.push(json!({ "label": name, "kind": 6, "detail": "local variable" }));
        }
    };
    for item in &parsed.program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::Stmt(Stmt::Let { pat, .. }) => push_pat(pat, items),
            Item::FnDecl(fd) => {
                for p in &fd.params {
                    push_pat(&p.pat, items);
                }
                for stmt in &fd.body.stmts {
                    if let Stmt::Let { pat, .. } = stmt {
                        push_pat(pat, items);
                    }
                }
            }
            _ => {}
        }
    }
}
