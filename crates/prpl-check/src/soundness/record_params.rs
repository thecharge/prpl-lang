//! Check type-only record arguments after declarations have been collected.
use super::SoundnessCtx;
use prpl_syntax::ast::{Item, Program, TypeArg, TypeExpr};

impl SoundnessCtx<'_> {
    pub(super) fn check_record_annotations(&mut self, program: &Program) {
        for (item, file) in self.sources.items(program) {
            self.file = file;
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

    fn fits_index(dims: &[prpl_syntax::ast::ArrayDim]) -> bool {
        use prpl_syntax::ast::ArrayDim;
        if dims.contains(&ArrayDim::Fixed(0)) {
            return true;
        }
        dims.iter()
            .try_fold(1_i64, |product, dim| match dim {
                ArrayDim::Fixed(n) => product.checked_mul(i64::try_from(*n).ok()?),
                ArrayDim::Named(_) => Some(product),
            })
            .is_some()
    }

    pub(super) fn check_record_args(&mut self, ty: &TypeExpr, line: usize) {
        match ty {
            TypeExpr::Named { path, args } => self.check_named_args(path, args, line),
            TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
                for part in parts {
                    self.check_record_args(part, line);
                }
            }
            TypeExpr::Literal(..) => {}
            TypeExpr::Mapped(map) => {
                self.check_record_args(&map.domain, map.line);
                self.check_record_args(&map.value, map.line);
            }
            TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
                if let TypeExpr::Indexed { index, .. } = ty {
                    self.check_record_args(&index.value, index.line);
                    self.check_index_fields(fields, index);
                }
                for field in fields {
                    self.check_record_args(&field.ty, line);
                }
            }
            TypeExpr::Array { elem, dims } => {
                if !Self::fits_index(dims) {
                    self.diags.push(prpl_diag::expressions::static_array_shape(
                        self.file,
                        line,
                        prpl_diag::error_text!(array_size_overflow),
                    ));
                }
                self.check_record_args(elem, line);
            }
            TypeExpr::Optional(t)
            | TypeExpr::List(t)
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
    fn check_named_args(&mut self, path: &[String], args: &[TypeArg], line: usize) {
        if let [name] = path
            && let Some(params) = self
                .records
                .get(name)
                .and_then(|rec| rec.type_params.as_ref())
            && (params.len() != args.len() || args.iter().any(|a| !matches!(a, TypeArg::Type(_))))
        {
            self.diags.push(prpl_diag::soundness::type_argument_count(
                self.file,
                line,
                name,
                params.len(),
            ));
        }
        for arg in args {
            if let TypeArg::Type(t) = arg {
                self.check_record_args(t, line);
            }
        }
    }
}

pub(super) fn explicit_field<'a>(
    expr: &'a prpl_syntax::ast::Expr,
    key: &str,
) -> Option<&'a prpl_syntax::ast::Expr> {
    use prpl_syntax::ast::{Expr, RecordFieldInit};
    let Expr::Record { fields, .. } = expr else {
        return None;
    };
    for field in fields.iter().rev() {
        match field {
            RecordFieldInit::Field { name, value } if name == key => return Some(value),
            RecordFieldInit::Spread(_) => break,
            RecordFieldInit::Field { .. } => {}
        }
    }
    None
}

pub(super) fn refine_guarded_fields(
    actual: &mut super::SoundTy,
    guards: &prpl_syntax::record_ranges::FieldGuards,
) {
    use prpl_syntax::record_ranges::FieldCheck;
    let super::SoundTy::Record { fields, .. } = actual else {
        return;
    };
    for guard in guards.values() {
        let Some(field) = fields.get_mut(&guard.name) else {
            continue;
        };
        match &guard.check {
            FieldCheck::Record(children) => refine_guarded_fields(field, children),
            FieldCheck::Integer(limits) if matches!(field, super::SoundTy::Int(..)) => {
                if let Some((lo, hi)) = prpl_syntax::aliases::integer_endpoints(limits) {
                    *field = super::SoundTy::Int(Some(lo), Some(hi));
                }
            }
            FieldCheck::Integer(_) => {}
        }
    }
}
