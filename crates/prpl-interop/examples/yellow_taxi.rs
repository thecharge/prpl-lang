//! Stream the frozen TLC editions to line-aligned PRPL input with exact cents.
use arrow_array::{Array, Float64Array, Int32Array, RecordBatch, TimestampMicrosecondArray};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
#[path = "yellow_taxi/pages.rs"]
mod pages;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{File, create_dir};
use std::io::{BufWriter, Seek, Write};
use std::path::Path;
type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;
const INPUT: &str = prpl_diag::error_text!(taxi_input);
const VALUE: &str = prpl_diag::error_text!(taxi_value);
const FIELDS: [&str; 10] = [
    "total_amount",
    "fare_amount",
    "extra",
    "mta_tax",
    "tip_amount",
    "tolls_amount",
    "improvement_surcharge",
    "congestion_surcharge",
    "Airport_fee",
    "cbd_congestion_fee",
];

#[derive(Deserialize)]
struct Edition {
    month: String,
    schema: String,
    sha256: String,
    bytes: u64,
    rows: usize,
    start: i64,
    end: i64,
}

fn pinned(editions: &[Edition]) -> ResultOf<()> {
    let [a, b] = editions else {
        return Err(INPUT.into());
    };
    if a.month != "2024-12"
        || b.month != "2025-01"
        || a.schema != "yellow-19"
        || b.schema != "yellow-20-cbd"
        || a.sha256 == b.sha256
        || a.start != 481_392
        || a.end != 482_136
        || b.start != a.end
        || b.end != 482_880
    {
        return Err(INPUT.into());
    }
    Ok(())
}

fn open(path: &Path, edition: &Edition) -> ResultOf<File> {
    let mut file = File::open(path.join(format!("yellow_tripdata_{}.parquet", edition.month)))?;
    let mut hash = Sha256::new();
    if std::io::copy(&mut file, &mut hash)? != edition.bytes
        || format!("{:x}", hash.finalize()) != edition.sha256
    {
        return Err(INPUT.into());
    }
    file.rewind()?;
    Ok(file)
}

fn cents(value: f64) -> ResultOf<i64> {
    let scaled = value * 100.;
    if !scaled.is_finite() || scaled.abs() > 1e9 || (scaled - scaled.round()).abs() > 1e-6 {
        return Err(VALUE.into());
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "bounded to a billion whole cents after the precision check"
    )]
    let result = scaled.round() as i64;
    Ok(result)
}

fn column<'a, T: Array + 'static>(batch: &'a RecordBatch, name: &str) -> ResultOf<&'a T> {
    batch
        .column_by_name(name)
        .and_then(|v| v.as_any().downcast_ref())
        .ok_or_else(|| INPUT.into())
}

fn write_batch(out: &mut impl Write, batch: &RecordBatch, fields: &[&str]) -> ResultOf<()> {
    let pickup = column::<TimestampMicrosecondArray>(batch, "tpep_pickup_datetime")?;
    let zones = column::<Int32Array>(batch, "PULocationID")?;
    let money = fields
        .iter()
        .map(|name| column::<Float64Array>(batch, name))
        .collect::<ResultOf<Vec<_>>>()?;
    if pickup.null_count() != 0 || zones.null_count() != 0 {
        return Err(VALUE.into());
    }
    for i in 0..batch.num_rows() {
        let hour = pickup.value(i).div_euclid(3_600_000_000);
        let zone = zones.value(i);
        if !(1..=265).contains(&zone) {
            return Err(VALUE.into());
        }
        write!(out, "{hour}|{zone}")?;
        for amount in &money {
            if amount.is_null(i) {
                write!(out, "|?")?;
            } else {
                write!(out, "|{}", cents(amount.value(i))?)?;
            }
        }
        writeln!(out)?;
    }
    Ok(())
}

fn project(file: File, edition: &Edition, dir: &Path) -> ResultOf<()> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(file.try_clone()?)?;
    let cbd = edition.schema == "yellow-20-cbd";
    let schema = builder.schema();
    if schema.fields().len() != 19 + usize::from(cbd)
        || schema.index_of("cbd_congestion_fee").is_ok() != cbd
    {
        return Err(INPUT.into());
    }
    let fields = &FIELDS[..9 + usize::from(cbd)];
    let index = ["tpep_pickup_datetime", "PULocationID"]
        .iter()
        .chain(fields)
        .map(|name| schema.index_of(name))
        .collect::<Result<Vec<_>, _>>()?;
    let name = dir.join(format!("{}.psv", edition.month));
    let mut out = BufWriter::with_capacity(65536, File::create_new(name)?);
    let mut count = 0;
    let mut file = file;
    for group in 0..builder.metadata().num_row_groups() {
        for batch in pages::project(&mut file, builder.metadata(), group, &index)? {
            let batch = batch?;
            write_batch(&mut out, &batch, fields)?;
            count += batch.num_rows();
        }
    }
    out.flush()?;
    if count != edition.rows {
        return Err(INPUT.into());
    }
    println!("{} {count} {}", edition.month, edition.sha256);
    Ok(())
}

fn main() -> ResultOf<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let [_, root, output] = args.as_slice() else {
        return Err(prpl_diag::error_text!(taxi_paths).into());
    };
    let editions: Vec<Edition> = serde_json::from_str(include_str!(
        "../../../examples/finance_ledger/taxi/partitions.json"
    ))?;
    pinned(&editions)?;
    let files = editions
        .iter()
        .map(|e| open(Path::new(root), e))
        .collect::<ResultOf<Vec<_>>>()?;
    let dest = Path::new(output);
    create_dir(dest)?;
    for (file, edition) in files.into_iter().zip(&editions) {
        project(file, edition, dest)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_cents_and_schema() {
        assert_eq!(cents(0.29).unwrap(), 29);
        assert_eq!(cents(-2.40).unwrap(), -240);
        for bad in [0.001, f64::NAN, f64::INFINITY, 1e9] {
            assert!(cents(bad).is_err());
        }
        let mut editions: Vec<Edition> = serde_json::from_str(include_str!(
            "../../../examples/finance_ledger/taxi/partitions.json"
        ))
        .unwrap();
        assert!(pinned(&editions).is_ok());
        assert!(pinned(&editions[..1]).is_err());
        editions[1].sha256 = editions[0].sha256.clone();
        assert!(pinned(&editions).is_err());
    }
}
