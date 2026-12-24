//! Compare independent exact totals through projection, partitioning and cancellation.
use arrow_array::{ArrayRef, Int64Array, RecordBatch};
use prpl_interop::frame::{
    read_parquet,
    spill::{Group, Limits, group_i64},
    to_parquet,
};
use std::{collections::BTreeMap, path::Path, sync::Arc};
use tempfile::tempdir;

fn pair(i: i64) -> (Option<i64>, Option<i64>) {
    let key = match i % 13 {
        0 => None,
        1 => Some(i64::MIN),
        2 => Some(i64::MAX),
        3..=7 => Some(5),
        _ => Some(i % 137 - 68),
    };
    let value = match i % 7 {
        0 => None,
        1 | 2 => Some(i64::MAX),
        3 => Some(i64::MIN),
        _ => Some(53 - i),
    };
    (key, value)
}

fn batch(n: i64) -> RecordBatch {
    let (keys, values): (Vec<_>, Vec<_>) = (0..n).map(pair).unzip();
    RecordBatch::try_from_iter(vec![
        ("id", Arc::new(Int64Array::from(keys)) as ArrayRef),
        (
            "skip",
            Arc::new(Int64Array::from_iter_values(0..n)) as ArrayRef,
        ),
        ("amount", Arc::new(Int64Array::from(values)) as ArrayRef),
    ])
    .unwrap()
}

fn oracle(n: i64) -> Vec<Group> {
    let mut groups = BTreeMap::new();
    for (key, value) in (0..n).map(pair) {
        let g = groups.entry(key).or_insert(Group {
            key,
            rows: 0,
            present: 0,
            sum: 0,
        });
        g.rows += 1;
        if let Some(v) = value {
            g.present += 1;
            g.sum += i128::from(v);
        }
    }
    groups.into_values().collect()
}

fn limits(directory: &Path, partition_rows: usize, spill_bytes: u64) -> Limits<'_> {
    Limits {
        directory,
        partition_rows,
        spill_bytes,
    }
}

#[test]
fn projected_parquet_with_distinct_spill_points() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("input.parquet");
    let source = batch(16_391);
    to_parquet(&source, &path).unwrap();
    let expected = oracle(16_391);
    for size in [37, 512, 8192, 16_391] {
        let decoded = read_parquet(&path, &["amount", "id"]).unwrap();
        let opts = limits(dir.path(), size, 8_000_000);
        let result = group_i64(decoded, "id", "amount", opts, |_| false).unwrap();
        let stats = result.report;
        assert_eq!(stats.rows, 16_391);
        assert_eq!(stats.peak_rows, size);
        assert_eq!(stats.spill_bytes == 0, size == 16_391);
        assert!(stats.spill_bytes <= opts.spill_bytes);
        eprintln!("partition {size}: {stats:?}");
        assert_eq!(result.collect::<Result<Vec<_>, _>>().unwrap(), expected);
        for chunk in [23, 1003] {
            let batches = (0..source.num_rows())
                .step_by(chunk)
                .map(|i| Ok(source.slice(i, chunk.min(source.num_rows() - i))));
            let result = group_i64(batches, "id", "amount", opts, |_| false).unwrap();
            assert_eq!(result.report.spill_bytes, stats.spill_bytes);
            assert_eq!(result.collect::<Result<Vec<_>, _>>().unwrap(), expected);
        }
    }
}

#[test]
fn enforce_write_budget_during_merge_and_recover() {
    let dir = tempdir().unwrap();
    let run = |cap| {
        group_i64(
            [Ok(batch(4))],
            "id",
            "amount",
            limits(dir.path(), 2, cap),
            |_| false,
        )
    };
    // Two pairs of distinct groups, then four output groups. Each record costs 41 bytes.
    for cap in [0, 40, 41, 163, 164, 327] {
        let error = run(cap).err().unwrap();
        assert!(error.contains("Increase the partition size or the spill limit"));
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
    let complete = run(328).unwrap();
    assert_eq!(complete.report.spill_bytes, 328);
    assert_eq!(complete.collect::<Result<Vec<_>, _>>().unwrap(), oracle(4));
    let local = group_i64(
        [Ok(batch(4))],
        "id",
        "amount",
        limits(dir.path(), 4, 0),
        |_| false,
    )
    .unwrap();
    assert_eq!(local.collect::<Result<Vec<_>, _>>().unwrap(), oracle(4));
}

#[test]
fn cancel_during_ingestion_merge_or_after_a_partial_read() {
    let dir = tempdir().unwrap();
    let run = |merge| {
        group_i64(
            [Ok(batch(73))],
            "id",
            "amount",
            limits(dir.path(), 3, 100_000),
            |p| {
                if merge {
                    p.partitions == 2 && p.spill_bytes >= 7 * 41
                } else {
                    p.rows == 4
                }
            },
        )
    };
    for merge in [false, true] {
        let error = run(merge).err().unwrap();
        let expected = if merge {
            "6 input rows and 287 spill bytes"
        } else {
            "4 input rows and 123 spill bytes"
        };
        assert!(error.contains(expected), "{error}");
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
    let again = || {
        group_i64(
            [Ok(batch(73))],
            "id",
            "amount",
            limits(dir.path(), 3, 100_000),
            |_| false,
        )
        .unwrap()
    };
    let mut one = again();
    assert_eq!(one.next().unwrap().unwrap(), oracle(73)[0]);
    drop(one);
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    assert_eq!(again().collect::<Result<Vec<_>, _>>().unwrap(), oracle(73));
}

#[test]
fn reject_bad_input_before_returning_any_groups() {
    let dir = tempdir().unwrap();
    let opts = limits(dir.path(), 3, 100_000);
    let fail = |items: Vec<Result<RecordBatch, String>>, key: &str, o| {
        group_i64(items, key, "amount", o, |_| false).err().unwrap()
    };
    assert!(fail(vec![Ok(batch(9))], "unknown", opts).contains("Int64 column"));
    assert!(fail(vec![], "id", limits(dir.path(), 0, 1)).contains("positive"));
    assert!(fail(vec![], "id", limits(dir.path(), usize::MAX, 1)).contains("positive"));
    assert_eq!(
        fail(
            vec![Ok(batch(33)), Err("decoder stopped".into())],
            "id",
            opts
        ),
        "decoder stopped"
    );
    let missing = dir.path().join("missing");
    assert!(
        fail(vec![Ok(batch(9))], "id", limits(&missing, 3, 1000)).contains("temporary group run")
    );
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    let result = group_i64([Ok(batch(0))], "id", "amount", opts, |_| false).unwrap();
    assert_eq!(result.count(), 0);
}
