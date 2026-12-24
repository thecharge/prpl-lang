//! Validate spatial argument and result types at the call site.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

impl SoundnessCtx<'_> {
    pub(super) fn infer_spatial(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("spatial.{field}");
        let int = Ty::Int(None, None);
        let float = Ty::Float(crate::units::UnitDim::default());
        let series = Ty::List(Box::new(float.clone()));
        let rows = Ty::List(Box::new(series.clone()));
        let indices = Ty::List(Box::new(int.clone()));
        let expected = [rows.clone(), rows.clone()];
        if args.len() != expected.len() {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        for (arg, required) in args.iter().zip(expected) {
            self.check_argument_type(&call, line, arg, &required, false);
        }
        if field == "cdist" {
            return rows;
        }
        Ty::Record {
            name: Some(call),
            nominal: false,
            fields: [
                ("indices".to_owned(), indices),
                ("distances".to_owned(), series),
            ]
            .into_iter()
            .collect(),
        }
    }
}
