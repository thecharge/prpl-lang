//! Numerical callbacks accept ordinary functions and PRPL lambdas.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;
use prpl_syntax::ast::Expr;

impl SoundnessCtx<'_> {
    pub(super) fn check_numeric_callback(
        &mut self,
        call: &str,
        line: usize,
        expr: &Expr,
        actual: &Ty,
        params: Vec<Ty>,
        result: Ty,
    ) {
        if let Expr::Lambda {
            params: patterns, ..
        } = expr
        {
            if patterns.len() != params.len() {
                self.diags
                    .push(expressions::argument_count(self.file, line, call));
            }
            return;
        }
        let expected = Ty::Callback(params, Box::new(result));
        if let Expr::Ident { name, .. } = expr
            && matches!(actual, Ty::Unknown)
            && let Some(sigs) = self.fn_sigs.get(name)
            && let [(args, ret)] = sigs.as_slice()
        {
            let named = Ty::Callback(
                args.iter().map(|(_, ty)| ty.clone()).collect(),
                Box::new(ret.clone()),
            );
            self.check_argument_type(call, line, &named, &expected, false);
            return;
        }
        self.check_argument_type(call, line, actual, &expected, false);
    }

    pub(super) fn infer_integrate(
        &mut self,
        field: &str,
        exprs: &[(bool, Expr)],
        args: &[Ty],
        line: usize,
    ) -> Ty {
        let call = format!("integrate.{field}");
        let quad = field == "quad";
        if args.len() != if quad { 5 } else { 6 } {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let int = Ty::Int(None, None);
        let float = Ty::Float(crate::units::UnitDim::default());
        let initial = vec![float.clone(); if quad { 1 } else { 2 }];
        self.check_numeric_callback(&call, line, &exprs[0].1, &args[0], initial, float.clone());
        for (i, arg) in args.iter().enumerate().skip(1) {
            let required = if i + 1 == args.len() { &int } else { &float };
            self.check_argument_type(&call, line, arg, required, false);
        }
        let vector = Ty::List(Box::new(float.clone()));
        let mut fields = vec![("evaluations", int.clone())];
        if quad {
            fields.extend([
                ("value", float.clone()),
                ("error", float),
                ("intervals", int),
            ]);
        } else {
            fields.extend([
                ("times", vector.clone()),
                ("values", vector),
                ("steps", int.clone()),
                ("attempts", int),
            ]);
        }
        Ty::Record {
            name: Some(call),
            nominal: false,
            fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }
}
