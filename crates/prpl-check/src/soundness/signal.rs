//! Real-valued sequences, peak positions and cascaded filter state.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

impl SoundnessCtx<'_> {
    pub(super) fn infer_signal(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("signal.{field}");
        if prpl_stdlib::signal::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let series = Ty::List(Box::new(Ty::Float(crate::units::UnitDim::default())));
        let rows = Ty::List(Box::new(series.clone()));
        let (expected, result) = match field {
            "find_peaks" => (vec![series], Ty::List(Box::new(Ty::Int(None, None)))),
            "sosfilt" => (
                vec![rows.clone(), series.clone(), rows.clone()],
                Ty::Record {
                    name: None,
                    nominal: false,
                    fields: [("values".to_owned(), series), ("state".to_owned(), rows)]
                        .into_iter()
                        .collect(),
                },
            ),
            _ => (vec![series.clone(), series.clone(), Ty::Text], series),
        };
        for (arg, ty) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &ty, false);
        }
        result
    }
}
