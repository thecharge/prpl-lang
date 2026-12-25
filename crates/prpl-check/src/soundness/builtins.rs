//! Check catalog constraints before runtime dispatch or target specialization.
use super::{SoundTy, SoundnessCtx, describe_sound_ty};
use prpl_stdlib::builtins::Parameter;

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
            matches!(
                **inner,
                SoundTy::Int(..)
                    | SoundTy::Float(_)
                    | SoundTy::Unknown
                    | SoundTy::Any
                    | SoundTy::Generic(_)
            )
        }
        _ => false,
    }
}

fn integer_elements(value: &SoundTy) -> bool {
    matches!(value, SoundTy::List(inner) | SoundTy::Array(inner, _)
            if matches!(**inner, SoundTy::Int(..) | SoundTy::Unknown | SoundTy::Any | SoundTy::Generic(_)))
}

fn convertible(value: &SoundTy) -> bool {
    numeric(value) || matches!(value, SoundTy::Text | SoundTy::Bool)
}

fn accepts(param: Parameter, value: &SoundTy) -> bool {
    if matches!(value, SoundTy::Unknown | SoundTy::Any | SoundTy::Generic(_)) {
        return true;
    }
    match param {
        Parameter::Text | Parameter::OptionalText => *value == SoundTy::Text,
        Parameter::Number => numeric(value),
        Parameter::Integer | Parameter::OptionalInteger => matches!(value, SoundTy::Int(..)),
        Parameter::Boolean => *value == SoundTy::Bool,
        Parameter::Integers => integer_elements(value),
        Parameter::List => list(value),
        Parameter::Numbers => numeric_elements(value),
        Parameter::Sequence => list(value) || *value == SoundTy::Text,
        Parameter::Convertible => convertible(value),
        Parameter::Result => matches!(
            value,
            SoundTy::Result(..) | SoundTy::Data | SoundTy::Optional(_)
        ),
        Parameter::Callback => matches!(value, SoundTy::Callback(..)),
        Parameter::Type | Parameter::Handle | Parameter::OptionalHandle => false,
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
        let optional = params
            .iter()
            .rev()
            .take_while(|p| {
                matches!(
                    p,
                    Parameter::OptionalText
                        | Parameter::OptionalHandle
                        | Parameter::OptionalInteger
                )
            })
            .count();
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

impl SoundnessCtx<'_> {}
