//! Attach the input schema when a handler starts by casting its request body.
use super::ValEmitter;
use crate::escape_c_str;
use prpl_pir::{PirExpr, PirFn, PirStmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

use prpl_pir::visit::{Visitor, walk_expr};

// Projection must preserve the raw request when a handler also inspects other input.
struct RawBody<'a>(&'a str);
impl Visitor for RawBody<'_> {
    type Break = ();
    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Var(name, _) if name == self.0 => Err(()),
            PirExpr::Field { base, field, .. } if base == self.0 && field == "body" => Err(()),
            PirExpr::FieldExpr { base, field, .. }
                if field != "body"
                    && matches!(base.as_ref(), PirExpr::Var(name, _) if name == self.0) =>
            {
                Ok(())
            }
            _ => walk_expr(self, expr),
        }
    }
}

fn entry_cast(handler: &PirFn) -> Option<&str> {
    let (param, _) = handler.params.first()?;
    let PirStmt::Let { value, .. } = handler.body.first()? else {
        return None;
    };
    RawBody(param).block(&handler.body[1..]).ok()?;
    let cast = match value {
        PirExpr::OrElse { left, .. } => left.as_ref(),
        other => other,
    };
    let PirExpr::As {
        expr, target_name, ..
    } = cast
    else {
        return None;
    };
    match expr.as_ref() {
        PirExpr::Field { base, field, .. } if base == param && field == "body" => Some(target_name),
        PirExpr::FieldExpr { base, field, .. }
            if field == "body"
                && matches!(base.as_ref(), PirExpr::Var(name, _) if name == param) =>
        {
            Some(target_name)
        }
        _ => None,
    }
}

impl ValEmitter<'_> {
    pub(super) fn http_schema(
        &mut self,
        out: &mut String,
        pad: &str,
        args: &[PirExpr],
    ) -> Option<String> {
        let PirExpr::Var(name, _) = args.get(1)? else {
            return None;
        };
        if self.is_any_local(name) {
            return None;
        }
        let handler = self.module.functions.iter().find(|f| f.name == *name)?;
        let root = entry_cast(handler)?.to_owned();
        let id = self.fresh("wire");
        let mut pending = vec![root.clone()];
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty.clone()) {
                continue;
            }
            if let Some(record) = self.module.type_checks.get(&ty) {
                for (ordinal, field) in record.fields.iter().enumerate() {
                    let base = field.base.trim_end_matches('?');
                    pending.push(base.trim_end_matches("[]").to_string());
                    rows.push((ty.clone(), field.info.name.as_str(), base, ordinal));
                }
            }
        }
        if rows.is_empty() {
            return None;
        }
        rows.sort_unstable();
        let fields = rows
            .iter()
            .map(|(ty, name, base, ordinal)| {
                format!(
                    "{{\"{}\", \"{}\", \"{}\", {ordinal}}}",
                    escape_c_str(ty),
                    escape_c_str(name),
                    escape_c_str(base)
                )
            })
            .collect::<Vec<_>>();
        let _ = writeln!(
            out,
            "{pad}static const prpl_wire_field {id}[] = {{ {} }};",
            fields.join(", ")
        );
        Some(format!(
            "(prpl_wire_schema){{\"{}\", {id}, {}}}",
            escape_c_str(&root),
            rows.len()
        ))
    }
}
