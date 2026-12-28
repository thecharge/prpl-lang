//! A decoded JSON field must have its declared shape before validation casts can coerce it.
use super::{call_expr, field_access, ident, str_lit};
use prpl_syntax::ast::{
    BinOp, Block, Expr, IsTarget, Item, LimitBound, Program, RecordFieldInit, Stmt, TypeExpr,
};
use serde_json::{Value, json};

fn declaration<'a>(program: &'a Program, name: &str) -> Option<&'a TypeExpr> {
    program.items.iter().find_map(|item| {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            item => item,
        };
        match inner {
            Item::TypeDecl(decl) if decl.name == name => Some(&decl.ty),
            _ => None,
        }
    })
}

fn scalar<'a>(program: &'a Program, mut ty: &'a TypeExpr) -> Option<&'a str> {
    for _ in 0..=program.items.len() {
        match ty {
            TypeExpr::Optional(base)
            | TypeExpr::Limits { base, .. }
            | TypeExpr::Check { base, .. } => ty = base,
            TypeExpr::Named { path, args } if path.len() == 1 && args.is_empty() => {
                match path[0].as_str() {
                    name @ ("int" | "bool" | "text" | "float") => return Some(name),
                    alias => ty = declaration(program, alias)?,
                }
            }
            _ => return None,
        }
    }
    None
}

fn number(bound: &LimitBound) -> Option<Value> {
    match bound {
        LimitBound::Int(n) => Some(json!(n)),
        LimitBound::Float(n) if n.is_finite() => Some(json!(n)),
        _ => None,
    }
}

fn field_schema(program: &Program, ty: &TypeExpr) -> Value {
    let kind = match scalar(program, ty) {
        Some("int") => "integer",
        Some("float") => "number",
        Some("text") => "string",
        Some("bool") => "boolean",
        _ => return json!({}),
    };
    let mut field = json!({"type":kind});
    let inner = match ty {
        TypeExpr::Optional(inner) => inner.as_ref(),
        other => other,
    };
    if let TypeExpr::Limits { lo, hi, .. } = inner {
        if matches!(kind, "integer" | "number") {
            if let Some(value) = lo.as_ref().and_then(number) {
                field["minimum"] = value;
            }
            if let Some(value) = hi.as_ref().and_then(number) {
                field["maximum"] = value;
            }
        } else if kind == "string" {
            if let Some(value) = lo.as_ref().and_then(number) {
                field["minLength"] = value;
            }
            if let Some(value) = hi.as_ref().and_then(number) {
                field["maxLength"] = value;
            }
        }
    }
    if matches!(ty, TypeExpr::Optional(_)) {
        field["type"] = json!([kind, "null"]);
    }
    field
}

/// Expose the record checked by the handler. Leave unknown field shapes unconstrained.
pub(super) fn schema(program: &Program, name: &str) -> Value {
    let mut result = json!({"type":"object","title":name});
    let Some(TypeExpr::Record(fields)) = declaration(program, name) else {
        return result;
    };
    let mut required = Vec::new();
    let mut properties = serde_json::Map::new();
    for field in fields {
        properties.insert(field.name.clone(), field_schema(program, &field.ty));
        if !field.optional && field.default.is_none() && !matches!(field.ty, TypeExpr::Optional(_))
        {
            required.push(&field.name);
        }
    }
    result["properties"] = Value::Object(properties);
    result["required"] = json!(required);
    result
}

fn is(value: Expr, name: &str, line: usize) -> Expr {
    Expr::Is {
        expr: Box::new(value),
        target: IsTarget::Named {
            path: vec![name.into()],
            bindings: Vec::new(),
        },
        line,
    }
}

fn binary(left: Expr, op: BinOp, right: Expr, line: usize) -> Expr {
    Expr::Binary {
        left: Box::new(left),
        op,
        right: Box::new(right),
        line,
    }
}

fn reject(line: usize) -> Block {
    let payload = Expr::Record {
        fields: vec![RecordFieldInit::Field {
            name: "error".into(),
            value: str_lit(prpl_diag::runtime::INVALID_HTTP_BODY, line),
        }],
        line,
    };
    let status = Expr::Int {
        unsigned_pattern: false,
        value: 400,
        unit: None,
        line,
    };
    let response = call_expr(
        field_access(ident("http", line), "json", line),
        vec![status, payload],
        line,
    );
    Block {
        stmts: vec![Stmt::Return {
            value: Some(response),
            line,
        }],
        line,
        end_line: line,
    }
}

pub(super) fn guard_fields(program: &Program, name: &str, line: usize, stmts: &mut Vec<Stmt>) {
    let Some(TypeExpr::Record(fields)) = declaration(program, name) else {
        return;
    };
    let body = field_access(ident("__arg", line), "body", line);
    for field in fields {
        let Some(kind) = scalar(program, &field.ty) else {
            continue;
        };
        let value = field_access(body.clone(), &field.name, line);
        let mut valid = is(value.clone(), kind, line);
        if kind == "float" {
            valid = binary(valid, BinOp::Or, is(value.clone(), "int", line), line);
        }
        // Keep default values and missing fields under the existing record validator.
        let present = binary(value, BinOp::Ne, Expr::Null { line }, line);
        let wrong = binary(valid, BinOp::Eq, Expr::Bool { value: false, line }, line);
        let invalid = binary(present, BinOp::And, wrong, line);
        stmts.push(Stmt::If {
            cond: binary(is(body.clone(), "record", line), BinOp::And, invalid, line),
            then_block: reject(line),
            else_branch: None,
            line,
        });
    }
}
