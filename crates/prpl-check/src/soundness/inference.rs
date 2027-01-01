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
        let int_vector = Ty::List(Box::new(Ty::Int(None, None)));
        let expected = match field {
            "normal_cdf" => &float,
            "centered_cos_i8" => &int_vector,
            _ => &vector,
        };
        for arg in args {
            self.check_argument_type(&call, line, arg, expected, false);
        }
        let names: &[&str] = match field {
            "normal_cdf" | "mahalanobis_diag" | "centered_cos_i8" => return float,
            "zscore" => return vector,
            "welford" => {
                let fields = [
                    ("count".to_owned(), Ty::Int(None, None)),
                    ("mean".to_owned(), float.clone()),
                    ("variance".to_owned(), float.clone()),
                    ("stddev".to_owned(), float),
                ]
                .into_iter()
                .collect();
                return Ty::Record {
                    name: Some(call),
                    nominal: false,
                    fields,
                };
            }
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
