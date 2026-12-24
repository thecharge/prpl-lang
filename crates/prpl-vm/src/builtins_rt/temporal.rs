//! Temporal records keep naive wall times, instants and durations distinct.
use crate::eval::{as_i64, validation_err};
use crate::value::Value;
use indexmap::IndexMap;
use prpl_stdlib::time::{self, temporal, zones};

fn civil(ms: i64, kind: &str) -> IndexMap<String, Value> {
    let p = time::parts_from_unix_ms(ms);
    let mut fields = IndexMap::new();
    if kind != "plain_time" {
        fields.insert("year".to_owned(), Value::Int(p.year));
        fields.insert("month".to_owned(), Value::Int(i64::from(p.month)));
        fields.insert("day".to_owned(), Value::Int(i64::from(p.day)));
    }
    if kind != "plain_date" {
        fields.insert("hour".to_owned(), Value::Int(i64::from(p.hour)));
        fields.insert("minute".to_owned(), Value::Int(i64::from(p.minute)));
        fields.insert("second".to_owned(), Value::Int(i64::from(p.second)));
        fields.insert("millis".to_owned(), Value::Int(i64::from(p.millis)));
    }
    if matches!(kind, "plain_datetime" | "zoned") {
        fields.insert("local_ms".to_owned(), Value::Int(ms));
    }
    fields
}

fn zoned(ms: i64, zone: &str, rows: zones::Timeline) -> Result<Value, temporal::Failure> {
    let wall = zones::local(ms, rows).map_err(|e| ("epoch_ms".to_owned(), e))?;
    let mut fields = civil(wall, "zoned");
    fields.insert("epoch_ms".to_owned(), Value::Int(ms));
    fields.insert("zone".to_owned(), Value::Text(zone.to_owned()));
    fields.insert("offset_seconds".to_owned(), Value::Int((wall - ms) / 1000));
    Ok(Value::Record(fields))
}

fn text(args: &[Value], i: usize) -> &str {
    match args.get(i) {
        Some(Value::Text(s) | Value::JsonText(s)) => s,
        _ => "",
    }
}

fn zone_call(func: &str, args: &[Value], ms: i64) -> Result<Value, temporal::Failure> {
    let name = text(args, if func == "add_calendar_days" { 2 } else { 1 });
    let rows = zones::timeline(name).map_err(|e| ("zone".to_owned(), e))?;
    match func {
        "zoned" => zoned(ms, name, rows),
        "format" => temporal::format(ms, rows, text(args, 2)).map(Value::Text),
        "parse" => {
            temporal::parse(text(args, 0), rows, text(args, 2), text(args, 3)).map(Value::Int)
        }
        "resolve" => zones::resolve(ms, rows, text(args, 2))
            .map(Value::Int)
            .map_err(resolution_error),
        _ => zones::add_calendar_days(ms, as_i64(args.get(1)), rows, text(args, 3))
            .map(Value::Int)
            .map_err(resolution_error),
    }
}

fn resolution_error(e: &'static str) -> temporal::Failure {
    let key = match e {
        prpl_diag::native::ZONE_POLICY => "policy",
        prpl_diag::native::TIME_OVERFLOW => "days",
        _ => "local_ms",
    };
    (key.to_owned(), e)
}

pub(super) fn call(func: &str, args: &[Value]) -> Option<Value> {
    let value = as_i64(args.first());
    let raw = text(args, 0);
    let result = match func {
        "instant" | "duration" => {
            let key = if func == "instant" {
                "epoch_ms"
            } else {
                "elapsed_ms"
            };
            return Some(temporal::exact_ms(value, text(args, 1)).map_or_else(
                |e| {
                    validation_err(
                        if e == prpl_diag::native::TIME_UNIT {
                            "unit"
                        } else {
                            "value"
                        },
                        e,
                    )
                },
                |ms| Value::Record(IndexMap::from([(key.to_owned(), Value::Int(ms))])),
            ));
        }
        "plain_date" => time::parse_date(raw),
        "plain_time" => temporal::plain_time(raw),
        "plain_datetime" => temporal::plain_datetime(raw),
        "zoned" | "format" | "parse" | "resolve" | "add_calendar_days" => {
            return Some(
                zone_call(func, args, value).unwrap_or_else(|(path, e)| validation_err(&path, e)),
            );
        }
        _ => return None,
    };
    Some(result.map_or_else(
        |e| validation_err(func, e),
        |ms| Value::Record(civil(ms, func)),
    ))
}
