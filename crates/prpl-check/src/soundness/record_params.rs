//! Check type-only record arguments after declarations have been collected.
use super::SoundnessCtx;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, Program, TypeArg, TypeExpr};

impl SoundnessCtx<'_> {
    pub(super) fn check_record_annotations(&mut self, program: &Program) {
        for item in &program.items {
            let item = if let Item::Export { item, .. } = item {
                item.as_ref()
            } else {
                item
            };
            match item {
                Item::TypeDecl(td) => self.check_record_args(&td.ty, td.line),
                Item::FnDecl(fd) => {
                    for p in &fd.params {
                        self.check_record_args(&p.ty, fd.line);
                    }
                    if let Some(ret) = &fd.ret {
                        self.check_record_args(&ret.ok_ty, fd.line);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn check_record_args(&mut self, ty: &TypeExpr, line: usize) {
        match ty {
            TypeExpr::Named { path, args } => {
                if let [name] = path.as_slice()
                    && let Some(params) = self
                        .records
                        .get(name)
                        .and_then(|rec| rec.type_params.as_ref())
                    && (params.len() != args.len()
                        || args.iter().any(|a| !matches!(a, TypeArg::Type(_))))
                {
                    self.diags.push(Diagnostic::error(
                        "E005",
                        self.file,
                        line,
                        format!("{name} expects {} type argument(s)", params.len()),
                        "The record declaration fixes the order and number of type arguments.",
                        "Supply one type for each record parameter.",
                    ));
                }
                for arg in args {
                    if let TypeArg::Type(t) = arg {
                        self.check_record_args(t, line);
                    }
                }
            }
            TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
                for part in parts {
                    self.check_record_args(part, line);
                }
            }
            TypeExpr::Record(fields) => {
                for field in fields {
                    self.check_record_args(&field.ty, line);
                }
            }
            TypeExpr::Optional(t)
            | TypeExpr::List(t)
            | TypeExpr::Array { elem: t, .. }
            | TypeExpr::Limits { base: t, .. }
            | TypeExpr::Check { base: t, .. } => self.check_record_args(t, line),
            TypeExpr::Fn { params, ret } => {
                for p in params {
                    self.check_record_args(p, line);
                }
                if let Some(r) = ret {
                    self.check_record_args(&r.ok_ty, line);
                }
            }
        }
    }
}
