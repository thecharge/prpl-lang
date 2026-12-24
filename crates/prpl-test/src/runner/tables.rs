//! Evaluate a table once under the discovery budget. Neither row counts nor
//! names are recovered from program output. Each executor gets the same row.
use super::{TestRunConfig, TestTier, build_test_vm_config};
use prpl_syntax::ast::{
    Block, Expr, ForKind, Item, Pattern, Program, RecordFieldInit, Stmt, StrPart, TestDecl,
};
use prpl_vm::Value;

const ROW: &str = "$row";
const TABLE: &str = "$table";

fn binding(pat: Pattern, value: Expr, line: usize) -> Stmt {
    Stmt::Let {
        decorators: vec![],
        is_mut: false,
        pat,
        ty: None,
        value,
        line,
    }
}

fn ident(name: &str, line: usize) -> Expr {
    Expr::Ident {
        mut_arg: false,
        span: None,
        name: name.to_owned(),
        line,
    }
}

fn title(template: &str, line: usize) -> Option<Expr> {
    if !template.contains('{') {
        return Some(text(template.to_owned(), line));
    }
    let escaped = template.replace('\\', "\\\\").replace('`', "\\`");
    let parsed = prpl_syntax::parse(&format!("let name = `{escaped}`\n"), "<case name>");
    match parsed.program.items.as_slice() {
        [
            Item::Stmt(Stmt::Let {
                value: value @ Expr::Str { .. },
                ..
            }),
        ] if parsed.diags.is_empty() => Some(value.clone()),
        _ => None,
    }
}

fn rows(test: &TestDecl, pat: &Pattern, iter: &Expr) -> Option<Item> {
    let line = test.line;
    let value = Expr::Record {
        fields: vec![
            RecordFieldInit::Field {
                name: "name".into(),
                value: title(&test.name, line)?,
            },
            RecordFieldInit::Field {
                name: "row".into(),
                value: ident(ROW, line),
            },
        ],
        line,
    };
    let table = Expr::For {
        kind: ForKind::Each {
            pat: Pattern::Ident(ROW.into()),
            iter: Box::new(iter.clone()),
            cap: None,
        },
        body: Block {
            stmts: vec![
                binding(pat.clone(), ident(ROW, line), line),
                Stmt::Yield { value, line },
            ],
            line,
            end_line: line,
        },
        line,
    };
    Some(Item::Stmt(binding(
        Pattern::Ident(TABLE.into()),
        table,
        line,
    )))
}

pub(super) fn expand(
    decls: &[Item],
    test: &TestDecl,
    pat: &Pattern,
    iter: &Expr,
    cfg: &TestRunConfig,
    linked: bool,
) -> Result<Vec<(String, Expr)>, String> {
    let mut discovery = build_test_vm_config(
        cfg,
        TestTier::Unit,
        "unit",
        &test.name,
        cfg.source_file.as_ref(),
        0,
    );
    discovery.sandbox_fs = true;
    let mut items = decls.to_vec();
    items.push(rows(test, pat, iter).ok_or(prpl_diag::testing::TABLE_TITLE)?);
    let program = Program { items };
    let (result, mut globals) = if linked {
        prpl_vm::eval::run_bundle_with_globals(program, &discovery)
    } else {
        prpl_vm::run_program_with_globals(&program, &discovery)
    };
    if let Some(fault) = result.fault {
        return Err(prpl_diag::testing::fault(fault.code, &fault.message));
    }
    let Some(Value::List(values)) = globals.remove(TABLE) else {
        return Err(result
            .exit_message
            .unwrap_or_else(|| prpl_diag::testing::TABLE_VALUES.to_string()));
    };
    values
        .into_iter()
        .map(|value| {
            unpack(value, test.line).ok_or_else(|| prpl_diag::testing::TABLE_VALUES.to_owned())
        })
        .collect()
}

fn unpack(value: Value, line: usize) -> Option<(String, Expr)> {
    let Value::Record(mut fields) = value else {
        return None;
    };
    let (Value::Text(name) | Value::JsonText(name)) = fields.swap_remove("name")? else {
        return None;
    };
    Some((name, literal(fields.swap_remove("row")?, line)?))
}

fn text(value: String, line: usize) -> Expr {
    Expr::Str {
        parts: vec![StrPart::Literal(value)],
        multiline: false,
        line,
    }
}

fn args(values: Vec<Value>, line: usize) -> Option<Vec<(bool, Expr)>> {
    values
        .into_iter()
        .map(|v| Some((false, literal(v, line)?)))
        .collect()
}

fn literal(value: Value, line: usize) -> Option<Expr> {
    Some(match value.materialize() {
        Value::Int(value) => Expr::Int {
            unsigned_pattern: false,
            value,
            unit: None,
            line,
        },
        Value::Float(value) => Expr::Float {
            value,
            unit: None,
            line,
        },
        Value::Quantity(value, dimensions) => Expr::Float {
            value,
            unit: prpl_vm::value::quantity_unit(&dimensions),
            line,
        },
        Value::Decimal(raw) => Expr::Decimal { raw, line },
        Value::Text(value) | Value::JsonText(value) => text(value, line),
        Value::Bool(value) => Expr::Bool { value, line },
        Value::Null => Expr::Null { line },
        Value::List(items) => Expr::List {
            items: args(items, line)?,
            line,
        },
        Value::Record(map) => Expr::Record {
            fields: map
                .into_iter()
                .map(|(name, v)| {
                    Some(RecordFieldInit::Field {
                        name,
                        value: literal(v, line)?,
                    })
                })
                .collect::<Option<_>>()?,
            line,
        },
        Value::Enum {
            enum_name,
            variant,
            fields,
        } => enum_literal(&enum_name, variant, fields, line)?,
        // Handles, closures and live streams cannot cross the discovery boundary.
        _ => return None,
    })
}

fn enum_literal(name: &str, variant: String, fields: Vec<Value>, line: usize) -> Option<Expr> {
    let field = Expr::Field {
        span: None,
        value: Box::new(ident(name, line)),
        field: variant,
        line,
    };
    Some(if fields.is_empty() {
        field
    } else {
        Expr::Call {
            callee: Box::new(field),
            args: args(fields, line)?,
            line,
        }
    })
}
