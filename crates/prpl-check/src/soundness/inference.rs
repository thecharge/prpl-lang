//! Hosted sample tests and regression results in std/stats.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

impl SoundnessCtx<'_> {
    pub(super) fn infer_statistic(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("stats.{field}");
        if prpl_stdlib::inference::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let float = Ty::Float(crate::units::UnitDim::default());
        let vector = Ty::List(Box::new(float.clone()));
        let expected = if field == "normal_cdf" {
            &float
        } else {
            &vector
        };
        for arg in args {
            self.check_argument_type(&call, line, arg, expected, false);
        }
        let names: &[&str] = match field {
            "normal_cdf" => return float,
            "zscore" => return vector,
            "ttest_ind" => &["statistic", "pvalue", "df"],
            "pearsonr" => &["statistic", "pvalue"],
            _ => &[
                "slope",
                "intercept",
                "rvalue",
                "pvalue",
                "stderr",
                "intercept_stderr",
            ],
        };
        let fields = names
            .iter()
            .map(|name| ((*name).to_owned(), float.clone()))
            .chain(std::iter::once((
                "iterations".to_owned(),
                Ty::Int(None, None),
            )))
            .collect();
        Ty::Record {
            name: Some(call),
            nominal: false,
            fields,
        }
    }
}
