//! Check known text literals against the same schema rules used by checked casts.
use crate::checker::Checker;
use prpl_syntax::ast::{Expr, LimitBound, RecordFieldInit, StrPart, TypeDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

impl Checker<'_> {
    pub(crate) fn check_literal_refinements(&mut self, expr: &Expr, ty: &TypeExpr) {
        let mut pending = vec![(expr, ty)];
        while let Some((value, schema)) = pending.pop() {
            let Some((schema, rules)) = literal_schema(schema, &self.type_decls) else {
                continue;
            };
            match value {
                Expr::Record { fields, line, .. } => {
                    if let TypeExpr::Record(decls) = schema {
                        self.check_record_literal_refinement(
                            fields,
                            *line,
                            decls,
                            &rules,
                            &mut pending,
                        );
                    }
                }
                Expr::List { items, .. } => {
                    if let TypeExpr::List(element) = schema {
                        pending.extend(
                            items
                                .iter()
                                .filter(|(spread, _)| !spread)
                                .map(|(_, item)| (item, element.as_ref())),
                        );
                    }
                }
                Expr::Str { parts, line, .. } => {
                    if let TypeExpr::Named { path, .. } = schema
                        && path == &["text"]
                        && let Some(text) = literal(parts)
                        && let Some(message) = rules
                            .into_iter()
                            .rev()
                            .find_map(|rule| text_error(text, rule, self.imports_regex))
                    {
                        self.result
                            .diags
                            .push(prpl_diag::statements::text_constraint(
                                self.file, *line, message,
                            ));
                    }
                }
                Expr::Int { .. }
                | Expr::WideInt { .. }
                | Expr::Float { .. }
                | Expr::Decimal { .. }
                | Expr::Bool { .. }
                | Expr::Null { .. }
                | Expr::Ident { .. }
                | Expr::Unary { .. }
                | Expr::Binary { .. }
                | Expr::Ternary { .. }
                | Expr::Range { .. }
                | Expr::As { .. }
                | Expr::Is { .. }
                | Expr::Or { .. }
                | Expr::Pipe { .. }
                | Expr::Call { .. }
                | Expr::Field { .. }
                | Expr::Index { .. }
                | Expr::Lambda { .. }
                | Expr::For { .. } => {}
            }
        }
    }

    fn check_record_literal_refinement<'a>(
        &mut self,
        fields: &'a [RecordFieldInit],
        line: usize,
        decls: &'a [prpl_syntax::ast::RecordFieldDecl],
        rules: &[&TypeExpr],
        pending: &mut Vec<(&'a Expr, &'a TypeExpr)>,
    ) {
        if let Some(message) = rules
            .iter()
            .rev()
            .find_map(|rule| record_check_error(fields, rule))
        {
            self.result
                .diags
                .push(prpl_diag::statements::text_constraint(
                    self.file, line, message,
                ));
        }
        for field in fields {
            if let RecordFieldInit::Field { name, value } = field
                && let Some(decl) = decls.iter().find(|f| f.name == *name)
            {
                pending.push((value, &decl.ty));
            }
        }
    }
}

// Peel aliases and refinements once per literal. Recursive record children
// are visited only when the source contains an actual child expression.
fn literal_schema<'a>(
    mut ty: &'a TypeExpr,
    types: &BTreeMap<&str, &'a TypeDecl>,
) -> Option<(&'a TypeExpr, Vec<&'a TypeExpr>)> {
    let mut rules = Vec::new();
    let mut aliases = BTreeSet::new();
    loop {
        match ty {
            TypeExpr::Check { base, .. } | TypeExpr::Limits { base, .. } => {
                rules.push(ty);
                ty = base;
            }
            TypeExpr::Optional(base) => ty = base,
            TypeExpr::Named { path, args } if args.is_empty() => {
                let [name] = path.as_slice() else { return None };
                let Some(alias) = types.get(name.as_str()) else {
                    break;
                };
                if !aliases.insert(name) {
                    return None;
                }
                ty = &alias.ty;
            }
            _ => break,
        }
    }
    Some((ty, rules))
}

fn literal(parts: &[StrPart]) -> Option<&str> {
    match parts {
        [] => Some(""),
        [StrPart::Literal(text)] => Some(text),
        _ => None,
    }
}

fn text_error(text: &str, ty: &TypeExpr, imports_regex: bool) -> Option<String> {
    match ty {
        TypeExpr::Limits {
            lo, hi, message, ..
        } => {
            let len = i64::try_from(prpl_stdlib::unicode_scalar_len(text)).ok()?;
            (matches!(lo, Some(LimitBound::Int(n)) if len < *n)
                || matches!(hi, Some(LimitBound::Int(n)) if len > *n))
            .then(|| {
                message
                    .clone()
                    .unwrap_or_else(|| prpl_diag::range::TEXT_LENGTH_OUTSIDE_BOUNDS.into())
            })
        }
        TypeExpr::Check {
            cond,
            param,
            message,
            ..
        } if imports_regex && regex_rejects(cond, param, text) => Some(message.clone()),
        _ => None,
    }
}

// Only evaluate a known pure intrinsic. Other predicates run during a checked cast.
fn regex_rejects(cond: &Expr, param: &str, text: &str) -> bool {
    let Expr::Call { callee, args, .. } = cond else {
        return false;
    };
    let [
        (false, Expr::Str { parts, .. }),
        (false, Expr::Ident { name, .. }),
    ] = args.as_slice()
    else {
        return false;
    };
    if name != param || crate::callee_dotted_name(callee).as_deref() != Some("regex.is_match") {
        return false;
    }
    literal(parts).is_some_and(|pattern| {
        !prpl_stdlib::Regex::compile(pattern, false).is_ok_and(|re| re.is_match(text))
    })
}

fn record_check_error(fields: &[RecordFieldInit], ty: &TypeExpr) -> Option<String> {
    let TypeExpr::Check {
        param,
        cond,
        message,
        ..
    } = ty
    else {
        return None;
    };
    let Expr::Binary {
        op, left, right, ..
    } = cond.as_ref()
    else {
        return None;
    };
    let lhs = const_record_int(left, param, fields)?;
    let rhs = const_record_int(right, param, fields)?;
    let holds = match op {
        prpl_syntax::ast::BinOp::Lt => lhs < rhs,
        prpl_syntax::ast::BinOp::Le => lhs <= rhs,
        prpl_syntax::ast::BinOp::Gt => lhs > rhs,
        prpl_syntax::ast::BinOp::Ge => lhs >= rhs,
        prpl_syntax::ast::BinOp::Eq => lhs == rhs,
        prpl_syntax::ast::BinOp::Ne => lhs != rhs,
        _ => return None,
    };
    (!holds).then(|| message.clone())
}

fn const_record_int(expr: &Expr, param: &str, fields: &[RecordFieldInit]) -> Option<i64> {
    match expr {
        Expr::Int { value, .. } => Some(*value),
        Expr::Field { value, field, .. } => {
            let Expr::Ident { name, .. } = value.as_ref() else {
                return None;
            };
            if name != param {
                return None;
            }
            fields.iter().find_map(|init| match init {
                RecordFieldInit::Field {
                    name: fname,
                    value: Expr::Int { value, .. },
                } if fname == field => Some(*value),
                _ => None,
            })
        }
        _ => None,
    }
}
