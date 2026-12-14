//! Check known text literals against the same schema rules used by checked casts.
use crate::checker::Checker;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, LimitBound, RecordFieldInit, StrPart, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

impl Checker<'_> {
    pub(crate) fn check_literal_refinements(&mut self, expr: &Expr, ty: &TypeExpr) {
        let mut pending = vec![(expr, ty)];
        while let Some((value, schema)) = pending.pop() {
            let Some((schema, rules)) = literal_schema(schema, &self.type_decls) else {
                continue;
            };
            match (value, schema) {
                (Expr::Record { fields, .. }, TypeExpr::Record(decls)) => {
                    for field in fields {
                        if let RecordFieldInit::Field { name, value } = field
                            && let Some(decl) = decls.iter().find(|f| f.name == *name)
                        {
                            pending.push((value, &decl.ty));
                        }
                    }
                }
                (Expr::List { items, .. }, TypeExpr::List(element)) => {
                    pending.extend(
                        items
                            .iter()
                            .filter(|(spread, _)| !spread)
                            .map(|(_, item)| (item, element.as_ref())),
                    );
                }
                (Expr::Str { parts, line, .. }, TypeExpr::Named { path, .. })
                    if path == &["text"] =>
                {
                    if let Some(text) = literal(parts)
                        && let Some(message) = rules
                            .into_iter()
                            .rev()
                            .find_map(|rule| text_error(text, rule, self.imports_regex))
                    {
                        self.result.diags.push(Diagnostic::error(
                            "E005",
                            self.file,
                            *line,
                            message,
                            "The text literal violates its declared type.",
                            "Use a value that satisfies the type.",
                        ));
                    }
                }
                _ => {}
            }
        }
    }
}

// Peel aliases and refinements once per literal. Recursive record children
// are visited only when the source contains an actual child expression.
fn literal_schema<'a>(
    mut ty: &'a TypeExpr,
    types: &BTreeMap<&str, &'a TypeExpr>,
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
                ty = alias;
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
                    .unwrap_or_else(|| "text length outside declared bounds".into())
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
