//! Scalar arguments are dimensionless except for explicit angles in radians.
use super::{SoundTy, SoundnessCtx};
use crate::units::UnitDim;

fn float() -> SoundTy {
    SoundTy::Float(UnitDim::default())
}

impl SoundnessCtx<'_> {
    /// Keep the text API exact. Conversion from a binary float requires an explicit cast.
    pub(super) fn check_decimal_operands(&mut self, field: &str, args: &[SoundTy], line: usize) {
        let call = format!("decimal.{field}");
        let arity = match field {
            "parse" | "from_int" | "to_float" => 1,
            "div" => 3,
            _ => 2,
        };
        if args.len() != arity {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, &call,
            ));
            return;
        }
        for (index, arg) in args.iter().enumerate() {
            if matches!((field, index), ("from_int", 0) | ("div", 2) | ("round", 1)) {
                self.check_argument_type(&call, line, arg, &SoundTy::Int(None, None), false);
            } else if matches!(arg, SoundTy::Float(_)) {
                self.check_argument_type(&call, line, arg, &SoundTy::Text, false);
            }
        }
    }

    pub(super) fn infer_math(&mut self, field: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let Some((operation, _)) = prpl_stdlib::math::lookup(field) else {
            return SoundTy::Unknown;
        };
        let call = format!("math.{field}");
        if args.len() != operation.arity() {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, &call,
            ));
            return SoundTy::Unknown;
        }
        let angle = matches!(operation.name, "sin" | "cos" | "tan");
        for (i, arg) in args.iter().enumerate() {
            if i == 1 && operation.name == "ldexp" {
                self.check_argument_type(&call, line, arg, &SoundTy::Int(None, None), false);
            } else if !matches!(arg, SoundTy::Int(..)) {
                let expected = if angle && matches!(arg,SoundTy::Float(u) if !u.is_dimensionless())
                {
                    SoundTy::Float(UnitDim::parse("rad").unwrap())
                } else {
                    float()
                };
                self.check_argument_type(&call, line, arg, &expected, false);
            }
        }
        if operation.name == "frexp" {
            return SoundTy::Record {
                name: None,
                nominal: false,
                fields: [
                    ("fraction".to_owned(), float()),
                    ("exponent".to_owned(), SoundTy::Int(None, None)),
                ]
                .into(),
            };
        }
        float()
    }
}
