//! Dense matrices use lists of rows.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

impl SoundnessCtx<'_> {
    pub(super) fn infer_linalg(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("linalg.{field}");
        if prpl_stdlib::linalg::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let float = Ty::Float(crate::units::UnitDim::default());
        let series = Ty::List(Box::new(float.clone()));
        let rows = Ty::List(Box::new(series.clone()));
        for (index, arg) in args.iter().enumerate() {
            let expected = if index == 1 || field == "norm" {
                &series
            } else {
                &rows
            };
            self.check_argument_type(&call, line, arg, expected, false);
        }
        let count = Ty::Int(None, None);
        match field {
            "solve" => series,
            "cholesky" => rows,
            "qr" => result(&call, [("q", rows.clone()), ("r", rows)]),
            "svd" => result(
                &call,
                [
                    ("u", rows.clone()),
                    ("s", series),
                    ("vt", rows),
                    ("rank", count.clone()),
                    ("sweeps", count),
                ],
            ),
            "eigh" => result(
                &call,
                [("values", series), ("vectors", rows), ("sweeps", count)],
            ),
            "lstsq" => result(
                &call,
                [
                    ("solution", series),
                    ("residual", float),
                    ("rank", count.clone()),
                    ("sweeps", count),
                ],
            ),
            _ => float,
        }
    }
}

fn result<const N: usize>(name: &str, fields: [(&str, Ty); N]) -> Ty {
    Ty::Record {
        name: Some(name.to_owned()),
        nominal: false,
        fields: fields
            .into_iter()
            .map(|(name, ty)| (name.to_owned(), ty))
            .collect(),
    }
}
