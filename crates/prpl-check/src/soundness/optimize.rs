//! Validate function arguments and preserve all convergence fields.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;
use prpl_syntax::ast::Expr;

fn signature(field: &str, float: &Ty, vector: &Ty) -> Vec<Ty> {
    let f = float.clone();
    let v = vector.clone();
    let residual = Ty::Callback(vec![v.clone()], Box::new(v.clone()));
    let mut args = match field {
        "brentq" => vec![
            Ty::Callback(vec![f.clone()], Box::new(f.clone())),
            f.clone(),
            f.clone(),
        ],
        "minimize" => vec![
            Ty::Callback(vec![v.clone()], Box::new(f.clone())),
            residual,
            v.clone(),
            v.clone(),
            v,
        ],
        "curve_fit" => vec![
            Ty::Callback(vec![f.clone(), v.clone()], Box::new(f.clone())),
            v.clone(),
            v.clone(),
            v,
        ],
        _ => vec![residual, v],
    };
    args.extend([f, Ty::Int(None, None)]);
    args
}

fn result(name: String, field: &str, float: Ty, vector: Ty) -> Ty {
    let int = Ty::Int(None, None);
    let mut fields = vec![("iterations", int.clone()), ("evaluations", int)];
    match field {
        "brentq" => fields.extend([("root", float.clone()), ("value", float)]),
        "minimize" => fields.extend([
            ("solution", vector.clone()),
            ("gradient", vector),
            ("value", float.clone()),
            ("optimality", float),
        ]),
        _ => fields.extend([
            ("solution", vector.clone()),
            ("residuals", vector),
            ("cost", float.clone()),
            ("optimality", float),
        ]),
    }
    Ty::Record {
        name: Some(name),
        nominal: false,
        fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    }
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_optimize(
        &mut self,
        field: &str,
        exprs: &[(bool, Expr)],
        args: &[Ty],
        line: usize,
    ) -> Ty {
        let name = format!("optimize.{field}");
        let float = Ty::Float(crate::units::UnitDim::default());
        let vector = Ty::List(Box::new(float.clone()));
        let types = signature(field, &float, &vector);
        if types.len() != args.len() {
            self.diags
                .push(expressions::argument_count(self.file, line, &name));
            return Ty::Unknown;
        }
        for (i, (arg, required)) in args.iter().zip(types).enumerate() {
            if let Ty::Callback(params, ret) = required {
                self.check_numeric_callback(&name, line, &exprs[i].1, arg, params, *ret);
            } else {
                self.check_argument_type(&name, line, arg, &required, false);
            }
        }
        result(name, field, float, vector)
    }
}
