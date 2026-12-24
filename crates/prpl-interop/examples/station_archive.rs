//! Read the station example's validated JSON lines from stdin and verify a local Parquet export.

use arrow_array::cast::AsArray;
use arrow_array::types::Int64Type;
use arrow_array::{Array, BooleanArray, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use prpl_interop::frame::{frame, read_parquet, select_rows, to_parquet};
use serde::Deserialize;
use std::io::{BufRead, stdin};
use std::path::Path;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reading {
    record_id: i64,
    station: String,
    minute: String,
    tenths: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Message {
    Row(Reading),
    End { records: usize },
}

fn load() -> Result<Vec<Reading>, Box<dyn std::error::Error>> {
    let mut rows = Vec::new();
    let mut count = None;
    for line in stdin().lock().lines() {
        if count.is_some() {
            return Err(prpl_diag::error_text!(frame_archive).into());
        }
        match serde_json::from_str(&line?)? {
            Message::End { records } => count = Some(records),
            Message::Row(row) if row.record_id == i64::try_from(rows.len())? + 2 => rows.push(row),
            Message::Row(_) => return Err(prpl_diag::error_text!(frame_archive).into()),
        }
    }
    if count != Some(rows.len()) {
        return Err(prpl_diag::error_text!(frame_archive).into());
    }
    Ok(rows)
}

fn columns(rows: &[Reading]) -> Result<RecordBatch, Box<dyn std::error::Error>> {
    let schema = Schema::new(vec![
        Field::new("record_id", DataType::Int64, false),
        Field::new("station", DataType::Utf8, false),
        Field::new("minute", DataType::Utf8, false),
        Field::new("raw", DataType::Utf8, false),
        Field::new("tenths", DataType::Int64, true),
        Field::new("reason", DataType::Utf8, false),
    ]);
    let text =
        |f: fn(&Reading) -> &str| Arc::new(StringArray::from_iter_values(rows.iter().map(f)));
    let measurements = rows
        .iter()
        .map(|row| {
            row.reason
                .is_empty()
                .then(|| row.tenths.parse::<i64>())
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(frame(
        Arc::new(schema),
        vec![
            ("station", text(|r| &r.station)),
            (
                "record_id",
                Arc::new(Int64Array::from_iter_values(
                    rows.iter().map(|r| r.record_id),
                )),
            ),
            ("raw", text(|r| &r.tenths)),
            ("reason", text(|r| &r.reason)),
            ("minute", text(|r| &r.minute)),
            ("tenths", Arc::new(Int64Array::from(measurements))),
        ],
    )?)
}

fn check_archive(path: &Path, expected: &RecordBatch) -> Result<(), String> {
    let mismatch = prpl_diag::error_text!(frame_mismatch);
    let mut start = 0;
    for batch in read_parquet(path, &[])? {
        let actual = batch?;
        let n = actual.num_rows();
        if start + n > expected.num_rows() || expected.slice(start, n) != actual {
            return Err(mismatch.to_owned());
        }
        start += n;
    }
    if start != expected.num_rows() {
        return Err(mismatch.to_owned());
    }
    Ok(())
}

fn totals(path: &Path) -> Result<(usize, i128), String> {
    let mut count = 0;
    let mut sum = 0;
    for result in read_parquet(path, &["tenths", "record_id"])? {
        let batch = result?;
        let values = batch.column(0).as_primitive::<Int64Type>();
        let mask = (0..values.len())
            .map(|i| Some(values.is_valid(i)))
            .collect::<BooleanArray>();
        let selected = select_rows(&batch, &mask)?;
        let samples: &[i64] = selected.column(0).as_primitive::<Int64Type>().values();
        count += samples.len();
        sum += samples.iter().copied().map(i128::from).sum::<i128>();
    }
    Ok((count, sum))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [output] = args.as_slice() else {
        return Err(prpl_diag::error_text!(frame_destination).into());
    };
    let path = Path::new(output);
    let batch = columns(&load()?)?;
    let records = to_parquet(&batch, path)?;
    check_archive(path, &batch)?;
    let (accepted, sum) = totals(path)?;
    println!(
        "records={records} accepted={accepted} rejected={} tenths={sum}",
        records - accepted
    );
    Ok(())
}
