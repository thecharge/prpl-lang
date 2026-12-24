//! Distinguish imported names from methods, including local bindings shadowing imports.
use super::{LocalBindings, SoundTy, SoundnessCtx};
use prpl_stdlib::{core_type_members, std_module_members};
use prpl_syntax::ast::Expr;

pub(super) fn core_name(value: &SoundTy) -> Option<&'static str> {
    Some(match value {
        SoundTy::Int(..) | SoundTy::UInt64 => "int",
        SoundTy::Float(_) => "float",
        SoundTy::Decimal => "decimal",
        SoundTy::Text | SoundTy::TextValue(_) => "text",
        SoundTy::Bool | SoundTy::BoolValue(_) => "bool",
        SoundTy::List(_) | SoundTy::Array(..) => "list",
        SoundTy::Record { .. } | SoundTy::Indexed { .. } => "record",
        _ => return None,
    })
}

pub(super) fn fixed_count(args: &[(bool, Expr)]) -> Option<usize> {
    let mut count = 0;
    for (spread, value) in args {
        count += if *spread {
            let Expr::List { items, .. } = value else {
                return None;
            };
            fixed_count(items)?
        } else {
            1
        };
    }
    Some(count)
}

fn method_result(ty: &SoundTy, field: &str) -> SoundTy {
    use crate::call_result::MethodResult;
    match crate::call_result::method_result(field) {
        MethodResult::Text => SoundTy::Text,
        MethodResult::Bool => SoundTy::Bool,
        MethodResult::Int => SoundTy::Int(None, None),
        MethodResult::Float => SoundTy::Float(crate::units::UnitDim::default()),
        MethodResult::Texts => SoundTy::List(Box::new(SoundTy::Text)),
        MethodResult::Sequence => match ty {
            SoundTy::List(inner) | SoundTy::Array(inner, _) => SoundTy::List(inner.clone()),
            _ => SoundTy::Text,
        },
        MethodResult::Receiver => match ty {
            SoundTy::Int(..) => SoundTy::Int(None, None),
            _ => ty.clone(),
        },
        MethodResult::Element => match ty {
            SoundTy::List(inner) | SoundTy::Array(inner, _) => *inner.clone(),
            _ => SoundTy::Unknown,
        },
        MethodResult::List => SoundTy::List(Box::new(SoundTy::Unknown)),
        MethodResult::Unknown => SoundTy::Unknown,
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn check_fixed_arity(
        &mut self,
        name: &str,
        expected: usize,
        args: &[(bool, Expr)],
        line: usize,
    ) -> bool {
        let valid = fixed_count(args).is_none_or(|n| n == expected);
        if !valid {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, name,
            ));
        }
        valid
    }

    pub(super) fn is_module_or_enum(&self, receiver: &Expr, env: &LocalBindings) -> bool {
        matches!(receiver, Expr::Ident { name, span, .. }
            if !env.contains_key(name) || self.alias_reference(name, *span))
    }

    pub(super) fn check_export_arity(
        &mut self,
        module: &str,
        field: &str,
        args: &[(bool, Expr)],
        line: usize,
    ) {
        let Some(member) = std_module_members(module).iter().find(|m| m.name == field) else {
            return;
        };
        let name = format!("{module}.{field}");
        if let Some(arity) = member.arity {
            if fixed_count(args).is_some_and(|count| !arity.accepts(count)) {
                self.diags.push(prpl_diag::expressions::argument_count(
                    self.file, line, &name,
                ));
            }
        } else {
            self.diags.push(prpl_diag::expressions::unknown_method(
                self.file, line, module, field,
            ));
        }
    }

    fn check_list_change(
        &mut self,
        ty: &SoundTy,
        field: &str,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
    ) {
        let ([(false, item)], [actual]) = (args, types) else {
            return;
        };
        let (SoundTy::List(elem) | SoundTy::Array(elem, _)) = ty else {
            return;
        };
        let expected = match field {
            "push" => elem.as_ref(),
            "concat" => ty,
            _ => return,
        };
        let refined = super::indexed::contextual(item, actual, expected);
        if !super::types::check_record_literal_compat(&refined, expected, &self.records) {
            self.check_argument_type(field, line, &refined, expected, false);
        }
    }

    pub(super) fn infer_method(
        &mut self,
        receiver: &SoundTy,
        field: &str,
        args: &[(bool, Expr)],
        types: &[SoundTy],
        line: usize,
    ) -> SoundTy {
        let ty = match receiver {
            SoundTy::AppliedRecord(record, _) => record.as_ref(),
            value => value,
        };
        let count = fixed_count(args);
        if let SoundTy::Record { fields, .. } | SoundTy::Indexed { fields, .. } = ty
            && let Some(value) = fields.get(field)
        {
            return self.invoke_value(field, value, args, types, line);
        }
        let Some(kind) = core_name(ty) else {
            return SoundTy::Unknown;
        };
        let method = core_type_members(kind)
            .iter()
            .find(|m| m.name == field && m.is_method);
        let valid = if field == "fmt" {
            count.is_none_or(|n| n == 1)
        } else if let Some(arity) = method.and_then(|m| m.arity) {
            count.is_none_or(|n| arity.accepts(n))
        } else {
            self.diags.push(prpl_diag::expressions::unknown_method(
                self.file, line, kind, field,
            ));
            return SoundTy::Unknown;
        };
        if !valid {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, field,
            ));
        } else if kind == "list" && field == "sum" {
            return self.infer_list_sum(ty, line);
        } else if kind == "list" {
            self.check_list_change(ty, field, args, types, line);
        }
        method_result(ty, field)
    }
}
