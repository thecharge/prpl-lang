//! Public compressed row descriptors keep their field types across assignments.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

fn record<const N: usize>(name: &str, fields: [(&str, Ty); N]) -> Ty {
    Ty::Record {
        name: Some(name.to_owned()),
        nominal: false,
        fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    }
}
impl SoundnessCtx<'_> {
    pub(super) fn infer_sparse(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("sparse.{field}");
        if prpl_stdlib::sparse::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let int = Ty::Int(None, None);
        let float = Ty::Float(crate::units::UnitDim::default());
        let index = Ty::List(Box::new(int.clone()));
        let vector = Ty::List(Box::new(float.clone()));
        let matrix = record(
            "sparse.csr",
            [
                ("rows", int.clone()),
                ("cols", int.clone()),
                ("indptr", index.clone()),
                ("indices", index.clone()),
                ("data", vector.clone()),
            ],
        );
        let (expected, result) = match field {
            "csr" => (vec![int.clone(), int, index.clone(), index, vector], matrix),
            "matvec" => (vec![matrix, vector.clone()], vector),
            _ => (
                vec![matrix, vector.clone(), float.clone(), int.clone()],
                record(
                    "sparse.cg",
                    [
                        ("solution", vector),
                        ("iterations", int),
                        ("residual", float),
                    ],
                ),
            ),
        };
        for (arg, required) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &required, false);
        }
        result
    }
}
