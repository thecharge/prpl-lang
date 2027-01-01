//! Capture-avoiding expression alpha-renaming helpers for [`super::hygienic_rename_expr`].

use super::HygieneError;
use super::stmt::{rename_stmt, rename_stmts};
use prpl_pir::{
    PirExpr, PirIndexItem, PirOrAction, PirPrintPart, PirRecordField, PirStmt, PirWord,
};

pub(super) fn rename_expr(expr: &PirExpr, from: &str, to: &str) -> Result<PirExpr, HygieneError> {
    match expr {
        PirExpr::Var(name, ty) if name == from => Ok(PirExpr::Var(to.to_owned(), ty.clone())),
        PirExpr::Field {
            base,
            record_name,
            field,
            ty,
        } if base == from => Ok(PirExpr::Field {
            base: to.to_owned(),
            record_name: record_name.clone(),
            field: field.clone(),
            ty: ty.clone(),
        }),
        PirExpr::FieldExpr {
            line,
            base,
            field,
            ty,
        } => Ok(PirExpr::FieldExpr {
            line: *line,
            base: Box::new(rename_expr(base, from, to)?),
            field: field.clone(),
            ty: ty.clone(),
        }),
        PirExpr::ListLen(name) if name == from => Ok(PirExpr::ListLen(to.to_owned())),
        PirExpr::Lambda {
            params,
            body,
            ret_ty,
        } => rename_lambda(params, body, ret_ty, from, to),
        PirExpr::ForExpr(stmt, line) => Ok(PirExpr::ForExpr(
            Box::new(rename_stmt(stmt, from, to)?),
            *line,
        )),
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Quantity { .. }
        | PirExpr::Var(..)
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_) => Ok(expr.clone()),
        _ => rename_op_or_call_expr(expr, from, to),
    }
}

fn rename_lambda(
    params: &[(String, prpl_types::Ty)],
    body: &[PirStmt],
    ret_ty: &prpl_types::Ty,
    from: &str,
    to: &str,
) -> Result<PirExpr, HygieneError> {
    if params.iter().any(|(p, _)| p == from) {
        return Ok(PirExpr::Lambda {
            params: params.to_vec(),
            body: body.to_vec(),
            ret_ty: ret_ty.clone(),
        });
    }
    if params.iter().any(|(p, _)| p == to) {
        return Err(HygieneError::BinderCollision);
    }
    Ok(PirExpr::Lambda {
        params: params.to_vec(),
        body: rename_stmts(body, from, to)?,
        ret_ty: ret_ty.clone(),
    })
}

fn rename_op_or_call_expr(expr: &PirExpr, from: &str, to: &str) -> Result<PirExpr, HygieneError> {
    match expr {
        PirExpr::Unary { line, op, expr } => Ok(PirExpr::Unary {
            line: *line,
            op: *op,
            expr: Box::new(rename_expr(expr, from, to)?),
        }),
        PirExpr::Binary {
            line,
            op,
            left,
            right,
            ty,
        } => Ok(PirExpr::Binary {
            line: *line,
            op: *op,
            left: Box::new(rename_expr(left, from, to)?),
            right: Box::new(rename_expr(right, from, to)?),
            ty: ty.clone(),
        }),
        PirExpr::Call {
            line,
            callee,
            args,
            ret_ty,
        } => Ok(PirExpr::Call {
            line: *line,
            callee: callee.clone(),
            args: rename_expr_vec(args, from, to)?,
            ret_ty: ret_ty.clone(),
        }),
        PirExpr::MethodCall {
            line,
            receiver,
            method,
            args,
            ret_ty,
        } => Ok(PirExpr::MethodCall {
            line: *line,
            receiver: Box::new(rename_expr(receiver, from, to)?),
            method: method.clone(),
            args: rename_expr_vec(args, from, to)?,
            ret_ty: ret_ty.clone(),
        }),
        PirExpr::IndirectCall {
            callee,
            args,
            ret_ty,
        } => Ok(PirExpr::IndirectCall {
            callee: Box::new(rename_expr(callee, from, to)?),
            args: rename_expr_vec(args, from, to)?,
            ret_ty: ret_ty.clone(),
        }),
        _ => rename_access_expr(expr, from, to),
    }
}

fn rename_access_expr(expr: &PirExpr, from: &str, to: &str) -> Result<PirExpr, HygieneError> {
    match expr {
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ty,
        } => Ok(PirExpr::Ternary {
            cond: Box::new(rename_expr(cond, from, to)?),
            then_expr: Box::new(rename_expr(then_expr, from, to)?),
            else_expr: Box::new(rename_expr(else_expr, from, to)?),
            ty: ty.clone(),
        }),
        PirExpr::Index {
            line,
            base,
            index,
            ty,
        } => Ok(PirExpr::Index {
            line: *line,
            base: Box::new(rename_expr(base, from, to)?),
            index: Box::new(rename_expr(index, from, to)?),
            ty: ty.clone(),
        }),
        PirExpr::Range {
            line,
            start,
            end,
            inclusive,
        } => Ok(PirExpr::Range {
            line: *line,
            start: Box::new(rename_expr(start, from, to)?),
            end: Box::new(rename_expr(end, from, to)?),
            inclusive: *inclusive,
        }),
        PirExpr::Slice {
            line,
            base,
            items,
            ty,
        } => Ok(PirExpr::Slice {
            line: *line,
            base: Box::new(rename_expr(base, from, to)?),
            items: items
                .iter()
                .map(|it| rename_index_item(it, from, to))
                .collect::<Result<Vec<_>, _>>()?,
            ty: ty.clone(),
        }),
        _ => rename_collection_expr(expr, from, to),
    }
}

fn rename_collection_expr(expr: &PirExpr, from: &str, to: &str) -> Result<PirExpr, HygieneError> {
    match expr {
        PirExpr::List { items, elem_ty } => Ok(PirExpr::List {
            items: items
                .iter()
                .map(|(spread, e)| Ok((*spread, rename_expr(e, from, to)?)))
                .collect::<Result<Vec<_>, _>>()?,
            elem_ty: elem_ty.clone(),
        }),
        PirExpr::RecordLit { fields, ty } => Ok(PirExpr::RecordLit {
            fields: fields
                .iter()
                .map(|f| rename_record_field(f, from, to))
                .collect::<Result<Vec<_>, _>>()?,
            ty: ty.clone(),
        }),
        PirExpr::Format(parts) => Ok(PirExpr::Format(rename_print_parts(parts, from, to)?)),
        PirExpr::Word {
            format,
            operation,
            line,
        } => Ok(PirExpr::Word {
            format: *format,
            operation: rename_word(operation, from, to)?,
            line: *line,
        }),
        PirExpr::Spread(inner) => Ok(PirExpr::Spread(Box::new(rename_expr(inner, from, to)?))),
        _ => rename_guard_expr(expr, from, to),
    }
}

fn rename_guard_expr(expr: &PirExpr, from: &str, to: &str) -> Result<PirExpr, HygieneError> {
    match expr {
        PirExpr::As {
            expr,
            target_ty,
            target_name,
            type_args,
            limits,
        } => Ok(PirExpr::As {
            expr: Box::new(rename_expr(expr, from, to)?),
            target_ty: target_ty.clone(),
            target_name: target_name.clone(),
            type_args: type_args.clone(),
            limits: limits.clone(),
        }),
        PirExpr::Is { expr, target } => Ok(PirExpr::Is {
            expr: Box::new(rename_expr(expr, from, to)?),
            target: target.clone(),
        }),
        PirExpr::OrElse {
            left,
            fallback,
            action,
            ty,
        } => Ok(PirExpr::OrElse {
            left: Box::new(rename_expr(left, from, to)?),
            fallback: Box::new(rename_expr(fallback, from, to)?),
            action: rename_or_action(action, from, to)?,
            ty: ty.clone(),
        }),
        PirExpr::CheckContract {
            expr,
            guard,
            fallible,
            line,
        } => Ok(PirExpr::CheckContract {
            expr: Box::new(rename_expr(expr, from, to)?),
            guard: guard.clone(),
            fallible: *fallible,
            line: *line,
        }),
        PirExpr::CheckRecord { expr, ranges, line } => Ok(PirExpr::CheckRecord {
            expr: Box::new(rename_expr(expr, from, to)?),
            ranges: ranges.clone(),
            line: *line,
        }),
        PirExpr::CheckRange {
            scalar,
            expr,
            lo,
            hi,
            message,
            line,
        } => Ok(PirExpr::CheckRange {
            scalar: *scalar,
            expr: Box::new(rename_expr(expr, from, to)?),
            lo: *lo,
            hi: *hi,
            message: message.clone(),
            line: *line,
        }),
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_expr_vec(args: &[PirExpr], from: &str, to: &str) -> Result<Vec<PirExpr>, HygieneError> {
    args.iter().map(|a| rename_expr(a, from, to)).collect()
}

fn rename_record_field(
    field: &PirRecordField,
    from: &str,
    to: &str,
) -> Result<PirRecordField, HygieneError> {
    match field {
        PirRecordField::Spread(e) => Ok(PirRecordField::Spread(rename_expr(e, from, to)?)),
        PirRecordField::Field { name, value } => Ok(PirRecordField::Field {
            name: name.clone(),
            value: rename_expr(value, from, to)?,
        }),
    }
}

pub(super) fn rename_print_parts(
    parts: &[PirPrintPart],
    from: &str,
    to: &str,
) -> Result<Vec<PirPrintPart>, HygieneError> {
    parts
        .iter()
        .map(|p| match p {
            PirPrintPart::Lit(s) => Ok(PirPrintPart::Lit(s.clone())),
            PirPrintPart::Expr(e, ty) => {
                Ok(PirPrintPart::Expr(rename_expr(e, from, to)?, ty.clone()))
            }
        })
        .collect()
}

fn rename_index_item(
    item: &PirIndexItem,
    from: &str,
    to: &str,
) -> Result<PirIndexItem, HygieneError> {
    match item {
        PirIndexItem::Single(e) => Ok(PirIndexItem::Single(rename_expr(e, from, to)?)),
        PirIndexItem::Slice {
            start,
            end,
            step,
            inclusive,
        } => Ok(PirIndexItem::Slice {
            start: start
                .as_deref()
                .map(|e| rename_expr(e, from, to).map(Box::new))
                .transpose()?,
            end: end
                .as_deref()
                .map(|e| rename_expr(e, from, to).map(Box::new))
                .transpose()?,
            step: step
                .as_deref()
                .map(|e| rename_expr(e, from, to).map(Box::new))
                .transpose()?,
            inclusive: *inclusive,
        }),
    }
}

fn rename_word(word: &PirWord, from: &str, to: &str) -> Result<PirWord, HygieneError> {
    match word {
        PirWord::Magnitude(v) => Ok(PirWord::Magnitude(*v)),
        PirWord::Wide(limbs, neg) => Ok(PirWord::Wide(*limbs, *neg)),
        PirWord::Bind(e) => Ok(PirWord::Bind(Box::new(rename_expr(e, from, to)?))),
        PirWord::Unary(op, e) => Ok(PirWord::Unary(*op, Box::new(rename_expr(e, from, to)?))),
        PirWord::Binary(op, l, r) => Ok(PirWord::Binary(
            *op,
            Box::new(rename_expr(l, from, to)?),
            Box::new(rename_expr(r, from, to)?),
        )),
    }
}

fn rename_or_action(
    action: &PirOrAction,
    from: &str,
    to: &str,
) -> Result<PirOrAction, HygieneError> {
    match action {
        PirOrAction::Default => Ok(PirOrAction::Default),
        PirOrAction::Skip => Ok(PirOrAction::Skip),
        PirOrAction::Stop => Ok(PirOrAction::Stop),
        PirOrAction::Return(opt) => Ok(PirOrAction::Return(
            opt.as_deref()
                .map(|e| rename_expr(e, from, to).map(Box::new))
                .transpose()?,
        )),
        PirOrAction::Exit(opt) => Ok(PirOrAction::Exit(
            opt.as_deref()
                .map(|e| rename_expr(e, from, to).map(Box::new))
                .transpose()?,
        )),
    }
}
