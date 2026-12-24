//! Type checked projections of civil fields and exact time values.
use super::{SoundTy, SoundnessCtx};

fn record(name: &str, keys: &[&str]) -> SoundTy {
    SoundTy::Record {
        name: Some(format!("time.{name}")),
        fields: keys
            .iter()
            .map(|&k| {
                (
                    k.to_owned(),
                    if k == "zone" {
                        SoundTy::Text
                    } else {
                        SoundTy::Int(None, None)
                    },
                )
            })
            .collect(),
        nominal: false,
    }
}

fn sample() -> SoundTy {
    let keys = [
        "host_ms",
        "epoch_ms",
        "source",
        "quality",
        "reason",
        "synchronized",
        "attempts",
        "offset_us",
        "delay_us",
        "uncertainty_us",
        "stratum",
    ];
    SoundTy::Record {
        name: Some("time.ClockSample".to_owned()),
        fields: keys
            .into_iter()
            .map(|key| {
                let ty = match key {
                    "source" | "quality" | "reason" => SoundTy::Text,
                    "synchronized" => SoundTy::Bool,
                    _ => SoundTy::Int(None, None),
                };
                (key.to_owned(), ty)
            })
            .collect(),
        nominal: false,
    }
}

fn signature(field: &str) -> Option<(Vec<SoundTy>, SoundTy)> {
    use SoundTy::Text;
    let int = || SoundTy::Int(None, None);
    Some(match field {
        "add_days" => (vec![int(), int()], int()),
        "instant" => (vec![int(), Text], record("Instant", &["epoch_ms"])),
        "duration" => (vec![int(), Text], record("Duration", &["elapsed_ms"])),
        "plain_date" => (vec![Text], record("PlainDate", &["year", "month", "day"])),
        "plain_time" => (
            vec![Text],
            record("PlainTime", &["hour", "minute", "second", "millis"]),
        ),
        "plain_datetime" => (
            vec![Text],
            record(
                "PlainDateTime",
                &[
                    "year", "month", "day", "hour", "minute", "second", "millis", "local_ms",
                ],
            ),
        ),
        "zoned" => (
            vec![int(), Text],
            record(
                "ZonedDateTime",
                &[
                    "year",
                    "month",
                    "day",
                    "hour",
                    "minute",
                    "second",
                    "millis",
                    "local_ms",
                    "epoch_ms",
                    "zone",
                    "offset_seconds",
                ],
            ),
        ),
        "resolve" => (vec![int(), Text, Text], int()),
        "add_calendar_days" => (vec![int(), int(), Text, Text], int()),
        "format" => (vec![int(), Text, Text], Text),
        "parse" => (vec![Text, Text, Text, Text], int()),
        _ => return None,
    })
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_temporal(
        &mut self,
        field: &str,
        args: &[SoundTy],
        line: usize,
    ) -> Option<SoundTy> {
        if field == "sample" {
            if !args.is_empty() {
                self.diags.push(prpl_diag::expressions::argument_count(
                    self.file,
                    line,
                    "time.sample",
                ));
            }
            return Some(sample());
        }
        let (expected, output) = signature(field)?;
        let name = format!("time.{field}");
        if args.len() == expected.len() {
            for (actual, ty) in args.iter().zip(&expected) {
                self.check_argument_type(&name, line, actual, ty, false);
            }
        } else {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, &name,
            ));
        }
        Some(SoundTy::Result(
            Box::new(output),
            "ValidationError".to_owned(),
        ))
    }
}
