//! Split-complex spectra keep both channels statically visible.
use super::{SoundTy as Ty, SoundnessCtx};
use prpl_diag::expressions;

impl SoundnessCtx<'_> {
    pub(super) fn infer_fft(&mut self, field: &str, args: &[Ty], line: usize) -> Ty {
        let call = format!("fft.{field}");
        if prpl_stdlib::fft::arity(field) != Some(args.len()) {
            self.diags
                .push(expressions::argument_count(self.file, line, &call));
            return Ty::Unknown;
        }
        let channel = Ty::List(Box::new(Ty::Float(crate::units::UnitDim::default())));
        let length = Ty::Int(None, None);
        for (i, arg) in args.iter().enumerate() {
            self.check_argument_type(
                &call,
                line,
                arg,
                if i == 2 { &length } else { &channel },
                false,
            );
        }
        if field == "irfft" {
            return channel;
        }
        Ty::Record {
            name: None,
            nominal: false,
            fields: [
                ("real".to_owned(), channel.clone()),
                ("imag".to_owned(), channel),
            ]
            .into_iter()
            .collect(),
        }
    }
}
