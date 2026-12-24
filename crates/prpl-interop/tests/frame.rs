//! Independent checks for label alignment, selection, projected I/O and failed reads.

use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int64Type};
use arrow_array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema};
use prpl_interop::frame::{frame, read_parquet, select_rows, to_parquet};
use std::sync::Arc;

fn fixture() -> RecordBatch {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, false),
        Field::new("value", DataType::Float64, true),
        Field::new("label", DataType::Utf8, true),
    ]));
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![41, 42, 43, 44, 45]));
    let values: ArrayRef = Arc::new(Float64Array::from(vec![
        Some(-2.0),
        Some(f64::NAN),
        None,
        Some(-0.0),
        Some(9.0),
    ]));
    let labels: ArrayRef = Arc::new(StringArray::from(vec![
        Some("a"),
        Some(""),
        None,
        Some("d"),
        Some("e"),
    ]));
    let result = frame(
        schema,
        vec![("value", values), ("label", labels), ("id", ids.clone())],
    )
    .unwrap();
    assert!(Arc::ptr_eq(result.column(0), &ids));
    result
}

#[test]
fn rejects_duplicate_missing_unexpected_and_unequal_columns() {
    let batch = fixture();
    let schema = batch.schema();
    let [id, value, label] = batch.columns() else {
        unreachable!()
    };
    for bad in [
        vec![("id", id.clone()), ("value", value.clone())],
        vec![
            ("id", id.clone()),
            ("value", value.clone()),
            ("id", id.clone()),
        ],
        vec![
            ("id", id.clone()),
            ("value", value.clone()),
            ("other", label.clone()),
        ],
        vec![
            ("id", id.clone()),
            ("value", value.slice(0, 2)),
            ("label", label.clone()),
        ],
        vec![
            ("id", id.clone()),
            ("value", label.clone()),
            ("label", value.clone()),
        ],
        vec![
            ("id", Arc::new(Int64Array::new_null(5)) as ArrayRef),
            ("value", value.clone()),
            ("label", label.clone()),
        ],
    ] {
        assert!(frame(schema.clone(), bad).is_err());
    }
    assert_eq!(fixture(), batch);
}

fn check_filtered(batch: &RecordBatch) {
    let ids: &[i64] = batch.column(1).as_primitive::<Int64Type>().values();
    let values = batch.column(2).as_primitive::<Float64Type>();
    let labels = batch.column(0).as_string::<i32>();
    assert_eq!(ids, &[42, 43, 44]);
    assert_eq!(ids.as_ptr().align_offset(align_of::<i64>()), 0);
    assert_eq!(values.values().as_ptr().align_offset(align_of::<f64>()), 0);
    assert!(values.is_valid(0) && values.value(0).is_nan());
    assert_eq!(
        labels.iter().collect::<Vec<_>>(),
        [Some(""), None, Some("d")]
    );
    assert!(values.is_null(1));
    assert_eq!(values.value(2).to_bits(), (-0.0_f64).to_bits());
}

#[test]
fn validity_survives_projection_filter_and_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("samples.parquet");
    let batch = fixture();
    std::fs::write(&path, "truncated").unwrap();
    assert!(read_parquet(&path, &[]).is_err());
    assert_eq!(to_parquet(&batch, &path).unwrap(), 5);
    for names in [vec!["absent"], vec!["id", "id"]] {
        assert!(read_parquet(&path, &names).is_err());
    }
    let mut reader = read_parquet(&path, &["label", "id", "value"]).unwrap();
    let projected = reader.next().unwrap().unwrap();
    assert!(reader.next().is_none());
    for mask in [BooleanArray::from(vec![true; 4]), BooleanArray::new_null(5)] {
        assert!(select_rows(&projected, &mask).is_err());
    }
    let mask = BooleanArray::from(vec![false, true, true, true, false]);
    check_filtered(&select_rows(&projected, &mask).unwrap());
    check_filtered(&projected.slice(1, 3));
    let empty = select_rows(&projected, &BooleanArray::from(vec![false; 5])).unwrap();
    assert_eq!(to_parquet(&empty, &path).unwrap(), 0);
    assert_eq!(read_parquet(&path, &[]).unwrap().count(), 0);
}

#[test]
fn reads_only_selected_columns_across_batches_in_caller_order() {
    let n = 16_387;
    let input = RecordBatch::try_from_iter(vec![
        (
            "id",
            Arc::new(Int64Array::from_iter_values(0..n)) as ArrayRef,
        ),
        (
            "omit",
            Arc::new(StringArray::new_null(usize::try_from(n).unwrap())),
        ),
        (
            "negated",
            Arc::new(Int64Array::from_iter_values((0..n).map(|id| -id))),
        ),
    ])
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.parquet");
    to_parquet(&input, &path).unwrap();
    let mut count = 0;
    for result in read_parquet(&path, &["negated", "id"]).unwrap() {
        let batch = result.unwrap();
        assert_eq!(batch.num_columns(), 2);
        assert!(batch.num_rows() <= 8192);
        for i in 0..batch.num_rows() {
            assert_eq!(batch.column(0).as_primitive::<Int64Type>().value(i), -count);
            assert_eq!(batch.column(1).as_primitive::<Int64Type>().value(i), count);
            count += 1;
        }
    }
    assert_eq!(count, n);
}
