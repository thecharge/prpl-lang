//! A scalar position returns one value. A list returns values in query order.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;
impl SoundnessCtx<'_> {
    pub(super) fn infer_interpolate(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("interpolate.{field}");
        let [x, y, query] = args else {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        };
        let float = Ty::Float(crate::units::UnitDim::default());
        let list = Ty::List(Box::new(float.clone()));
        for samples in [x, y] {
            self.check_argument_type(&call, line, samples, &list, false);
        }
        let expected = if matches!(query, Ty::List(_)) {
            list
        } else {
            float
        };
        self.check_argument_type(&call, line, query, &expected, false);
        expected
    }
}
