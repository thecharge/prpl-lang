//! Capture-avoiding statement and pattern alpha-renaming helpers for [`super::hygienic_rename_expr`].

use super::expr::{rename_expr, rename_print_parts};
use super::{HygieneError, stmt_shadows_name};
use prpl_pir::{PirListPatItem, PirPattern, PirRecPatField, PirStmt};

pub(super) fn rename_stmts(
    stmts: &[PirStmt],
    from: &str,
    to: &str,
) -> Result<Vec<PirStmt>, HygieneError> {
    let mut out = Vec::with_capacity(stmts.len());
    let mut shadowed = false;
    for stmt in stmts {
        if shadowed {
            out.push(stmt.clone());
            continue;
        }
        let renamed = rename_stmt(stmt, from, to)?;
        if stmt_shadows_name(stmt, from) {
            shadowed = true;
        }
        out.push(renamed);
    }
    Ok(out)
}

pub(super) fn rename_stmt(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. } => rename_binding_stmt(stmt, from, to),
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => Ok(PirStmt::If {
            cond: rename_expr(cond, from, to)?,
            then_body: rename_stmts(then_body, from, to)?,
            else_body: rename_stmts(else_body, from, to)?,
        }),
        PirStmt::ForRange { .. }
        | PirStmt::ForEach { .. }
        | PirStmt::ForRecordList { .. }
        | PirStmt::CapFor { .. } => rename_for_stmt(stmt, from, to),
        PirStmt::While { cond, body } => Ok(PirStmt::While {
            cond: rename_expr(cond, from, to)?,
            body: rename_stmts(body, from, to)?,
        }),
        PirStmt::Forever { body } => Ok(PirStmt::Forever {
            body: rename_stmts(body, from, to)?,
        }),
        PirStmt::MemLimit { limit_bytes, body } => Ok(PirStmt::MemLimit {
            limit_bytes: *limit_bytes,
            body: rename_stmts(body, from, to)?,
        }),
        _ => rename_leaf_stmt(stmt, from, to),
    }
}

fn rename_binding_stmt(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::Let {
            input,
            array,
            name,
            ty,
            value,
        } => {
            if name == to {
                return Err(HygieneError::BinderCollision);
            }
            Ok(PirStmt::Let {
                input: input.clone(),
                array: array.clone(),
                name: name.clone(),
                ty: ty.clone(),
                value: rename_expr(value, from, to)?,
            })
        }
        PirStmt::LetPattern {
            names,
            pattern,
            ty,
            value,
        } => {
            if names.iter().any(|n| n == to) {
                return Err(HygieneError::BinderCollision);
            }
            Ok(PirStmt::LetPattern {
                names: names.clone(),
                pattern: rename_pattern(pattern, from, to)?,
                ty: ty.clone(),
                value: rename_expr(value, from, to)?,
            })
        }
        PirStmt::Assign {
            ty,
            line,
            name,
            op,
            value,
        } => {
            if name == from || name == to {
                return Err(HygieneError::MutatedBinder);
            }
            Ok(PirStmt::Assign {
                ty: ty.clone(),
                line: *line,
                name: name.clone(),
                op: *op,
                value: rename_expr(value, from, to)?,
            })
        }
        PirStmt::AssignTarget {
            guard,
            contract,
            line,
            target,
            op,
            value,
        } => Ok(PirStmt::AssignTarget {
            guard: guard.clone(),
            contract: contract.clone(),
            line: *line,
            target: rename_expr(target, from, to)?,
            op: *op,
            value: rename_expr(value, from, to)?,
        }),
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_for_body(
    body: &[PirStmt],
    shadowed: bool,
    from: &str,
    to: &str,
) -> Result<Vec<PirStmt>, HygieneError> {
    if shadowed {
        Ok(body.to_vec())
    } else {
        rename_stmts(body, from, to)
    }
}

fn rename_for_stmt(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::ForRange { .. } | PirStmt::CapFor { .. } => rename_range_for(stmt, from, to),
        PirStmt::ForEach { .. } | PirStmt::ForRecordList { .. } => rename_iter_for(stmt, from, to),
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_range_for(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::ForRange {
            var,
            start,
            end,
            inclusive,
            body,
        } => {
            if var == to {
                return Err(HygieneError::BinderCollision);
            }
            Ok(PirStmt::ForRange {
                var: var.clone(),
                start: rename_expr(start, from, to)?,
                end: rename_expr(end, from, to)?,
                inclusive: *inclusive,
                body: rename_for_body(body, var == from, from, to)?,
            })
        }
        PirStmt::CapFor {
            var,
            start,
            end,
            inclusive,
            cap,
            body,
        } => {
            if var == to {
                return Err(HygieneError::BinderCollision);
            }
            Ok(PirStmt::CapFor {
                var: var.clone(),
                start: rename_expr(start, from, to)?,
                end: rename_expr(end, from, to)?,
                inclusive: *inclusive,
                cap: *cap,
                body: rename_for_body(body, var == from, from, to)?,
            })
        }
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_iter_for(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::ForEach {
            pat_names,
            iter,
            cap,
            body,
        } => {
            if pat_names.iter().any(|p| p == to) {
                return Err(HygieneError::BinderCollision);
            }
            let shadowed = pat_names.iter().any(|p| p == from);
            Ok(PirStmt::ForEach {
                pat_names: pat_names.clone(),
                iter: rename_expr(iter, from, to)?,
                cap: *cap,
                body: rename_for_body(body, shadowed, from, to)?,
            })
        }
        PirStmt::ForRecordList {
            var,
            record_name,
            list_var,
            body,
        } => {
            if var == to {
                return Err(HygieneError::BinderCollision);
            }
            let renamed_list = if list_var == from {
                to.to_owned()
            } else {
                list_var.clone()
            };
            Ok(PirStmt::ForRecordList {
                var: var.clone(),
                record_name: record_name.clone(),
                list_var: renamed_list,
                body: rename_for_body(body, var == from, from, to)?,
            })
        }
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_leaf_stmt(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::Defer(e) => Ok(PirStmt::Defer(rename_expr(e, from, to)?)),
        PirStmt::Yield(e) => Ok(PirStmt::Yield(rename_expr(e, from, to)?)),
        PirStmt::Expr(e) => Ok(PirStmt::Expr(rename_expr(e, from, to)?)),
        PirStmt::Return(opt) => Ok(PirStmt::Return(
            opt.as_ref().map(|e| rename_expr(e, from, to)).transpose()?,
        )),
        PirStmt::Exit(opt) => Ok(PirStmt::Exit(
            opt.as_ref().map(|e| rename_expr(e, from, to)).transpose()?,
        )),
        _ => rename_io_or_ctrl_stmt(stmt, from, to),
    }
}

fn rename_io_or_ctrl_stmt(stmt: &PirStmt, from: &str, to: &str) -> Result<PirStmt, HygieneError> {
    match stmt {
        PirStmt::Print(parts) => Ok(PirStmt::Print(rename_print_parts(parts, from, to)?)),
        PirStmt::Assert {
            cond,
            message,
            line,
        } => Ok(PirStmt::Assert {
            cond: rename_expr(cond, from, to)?,
            message: rename_expr(message, from, to)?,
            line: *line,
        }),
        PirStmt::LoadCsv { var_name, .. } if var_name == to => Err(HygieneError::BinderCollision),
        PirStmt::Skip | PirStmt::Stop | PirStmt::LoadCsv { .. } => Ok(stmt.clone()),
        _ => Err(HygieneError::UnhandledNode),
    }
}

fn rename_pattern(pat: &PirPattern, from: &str, to: &str) -> Result<PirPattern, HygieneError> {
    match pat {
        PirPattern::Ident(s) => Ok(PirPattern::Ident(s.clone())),
        PirPattern::List(items) => Ok(PirPattern::List(
            items
                .iter()
                .map(|it| match it {
                    PirListPatItem::Rest(r) => Ok(PirListPatItem::Rest(r.clone())),
                    PirListPatItem::Item { pat, default } => Ok(PirListPatItem::Item {
                        pat: rename_pattern(pat, from, to)?,
                        default: default
                            .as_ref()
                            .map(|e| rename_expr(e, from, to))
                            .transpose()?,
                    }),
                })
                .collect::<Result<Vec<_>, _>>()?,
        )),
        PirPattern::Record(fields) => Ok(PirPattern::Record(
            fields
                .iter()
                .map(|f| match f {
                    PirRecPatField::Rest(r) => Ok(PirRecPatField::Rest(r.clone())),
                    PirRecPatField::Field { name, pat, default } => Ok(PirRecPatField::Field {
                        name: name.clone(),
                        pat: rename_pattern(pat, from, to)?,
                        default: default
                            .as_ref()
                            .map(|e| rename_expr(e, from, to))
                            .transpose()?,
                    }),
                })
                .collect::<Result<Vec<_>, _>>()?,
        )),
    }
}
