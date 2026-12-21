//! Check catalog constraints before runtime dispatch or target specialization.
use super::{EvalScope, LocalBindings, SoundTy, SoundnessCtx, describe_sound_ty};
use prpl_stdlib::builtins::Parameter;
use prpl_syntax::ast::{Expr, LambdaBody};

fn numeric(value: &SoundTy) -> bool {
    matches!(
        value,
        SoundTy::Int(..) | SoundTy::Float(_) | SoundTy::Decimal
    )
}

fn list(value: &SoundTy) -> bool {
    matches!(value, SoundTy::List(_) | SoundTy::Array(..))
}

fn numeric_elements(value: &SoundTy) -> bool {
    match value {
        SoundTy::List(inner) | SoundTy::Array(inner, _) => {
            numeric(inner) || matches!(**inner, SoundTy::Unknown | SoundTy::Generic(_))
        }
        _ => false,
    }
}

fn integer_elements(value: &SoundTy) -> bool {
    matches!(value, SoundTy::List(inner) | SoundTy::Array(inner, _)
            if matches!(**inner, SoundTy::Int(..) | SoundTy::Unknown | SoundTy::Generic(_)))
}

fn accepts(param: Parameter, value: &SoundTy) -> bool {
    if matches!(value, SoundTy::Unknown | SoundTy::Generic(_)) {
        return true;
    }
    match param {
        Parameter::Text | Parameter::OptionalText => *value == SoundTy::Text,
        Parameter::Number => numeric(value),
        Parameter::Integer => matches!(value, SoundTy::Int(..)),
        Parameter::Boolean => *value == SoundTy::Bool,
        Parameter::Integers => integer_elements(value),
        Parameter::List => list(value),
        Parameter::Numbers => numeric_elements(value),
        Parameter::Sequence => list(value) || *value == SoundTy::Text,
        Parameter::Convertible => numeric(value) || matches!(value, SoundTy::Text | SoundTy::Bool),
        Parameter::Result => matches!(
            value,
            SoundTy::Result(..) | SoundTy::Data | SoundTy::Optional(_)
        ),
        Parameter::Type | Parameter::Callback | Parameter::Handle | Parameter::OptionalHandle => {
            false
        }
        Parameter::Value | Parameter::Variadic => true,
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn check_builtin_parameters(
        &mut self,
        name: &str,
        args: &[SoundTy],
        line: usize,
        copy_files: bool,
    ) {
        let Some(spec) = prpl_stdlib::lookup_builtin(name) else {
            return;
        };
        let params = spec.parameters;
        if params == [Parameter::Variadic] {
            return;
        }
        let optional = usize::from(matches!(
            params.last(),
            Some(Parameter::OptionalText | Parameter::OptionalHandle)
        ));
        if !(params.len() - optional..=params.len()).contains(&args.len()) {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, name,
            ));
            return;
        }
        for (index, (&param, actual)) in params.iter().zip(args).enumerate() {
            let valid = if copy_files && index == 1 {
                matches!(actual, SoundTy::List(inner) | SoundTy::Array(inner, _) if **inner == SoundTy::Text)
            } else {
                accepts(param, actual)
            };
            if !valid {
                self.diags.push(prpl_diag::expressions::builtin_argument(
                    self.file,
                    line,
                    name,
                    index + 1,
                    spec.signature,
                    &describe_sound_ty(actual),
                ));
            }
        }
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_filter(
        &mut self,
        input: &SoundTy,
        predicate: &Expr,
        line: usize,
        env: &LocalBindings,
        scope: EvalScope<'_>,
    ) -> SoundTy {
        let element = match input {
            SoundTy::List(elem) | SoundTy::Array(elem, _) => elem.as_ref().clone(),
            SoundTy::Text => SoundTy::Text,
            _ => SoundTy::Unknown,
        };
        if let Expr::Lambda { params, body, .. } = predicate {
            let mut local = env.clone();
            if let [(pattern, _)] = params.as_slice() {
                super::patterns::bind_pattern(&mut local, pattern, element.clone());
            } else {
                self.diags
                    .push(prpl_diag::expressions::filter_arity(self.file, line));
            }
            match body {
                LambdaBody::Expr(expr) => {
                    let result = self.infer_expr(expr, &local, scope);
                    if !matches!(result, SoundTy::Unknown | SoundTy::Bool) {
                        self.diags
                            .push(prpl_diag::expressions::filter_type(self.file, line));
                    }
                }
                LambdaBody::Block(block) => {
                    if !crate::checker::block_always_returns(block) {
                        self.diags
                            .push(prpl_diag::expressions::filter_type(self.file, line));
                    }
                    let outer = self.current_ret.replace((SoundTy::Bool, false));
                    self.check_block(block, &mut local, scope);
                    self.current_ret = outer;
                }
            }
        }
        SoundTy::List(Box::new(element))
    }
}
