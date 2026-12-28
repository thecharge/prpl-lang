//! E2E tests for `prpl-interop`: zero-copy Apache Arrow & Parquet schema validation
//! and Python interop (`Task 11.6`, `S-TYP-25`, `R-TOOL-13`).

use prpl_check::check_program;
use prpl_interop::{
    ArrowColumn, ArrowRecordBatch, to_apache_record_batch, validate_apache_record_batch,
    validate_arrow_batch_as_record, validate_parquet_file_as_record, write_arrow_batch_to_parquet,
};
use prpl_syntax::parse;
use std::collections::BTreeMap;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn arrow_and_parquet_zero_copy_validation_enforces_prpl_as_bounds_and_defaults() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-interop/arrow_python_interop_arrow_and_parquet_zero_copy_validation_enforces_.prpl"
    ));
    let parsed = parse(src, "schema.prpl");
    let checked = check_program(&parsed.program, "schema.prpl");
    let schema = checked.records.get("Person").expect("Person schema");

    let mut cols = BTreeMap::new();
    cols.insert(
        "name".to_owned(),
        ArrowColumn::Utf8(vec!["Ada".to_owned(), "Bo".to_owned(), "Lin".to_owned()]),
    );
    cols.insert("age".to_owned(), ArrowColumn::Int64(vec![36, 12, 44]));
    cols.insert(
        "score".to_owned(),
        ArrowColumn::Float64(vec![98.5, 81.0, 92.25]),
    );
    cols.insert(
        "active".to_owned(),
        ArrowColumn::Bool(vec![true, false, true]),
    );
    let batch = ArrowRecordBatch { columns: cols };

    // 1. Validate columnar descriptor
    let rep = validate_arrow_batch_as_record(schema, &batch).expect("valid arrow batch");
    assert_eq!(rep.rows_validated, 3);
    assert_eq!(rep.defaulted_fields, vec!["city".to_owned()]);

    // 2. Validate official zero-copy Apache Arrow RecordBatch
    let apache_rb = to_apache_record_batch(&batch).expect("to apache rb");
    let rb_rep = validate_apache_record_batch(schema, &apache_rb).expect("valid apache rb");
    assert_eq!(rb_rep.rows_validated, 3);
    assert_eq!(rb_rep.defaulted_fields, vec!["city".to_owned()]);

    // 3. Round-trip to a real binary Apache Parquet file and validate zero-copy
    let dir = tempdir().expect("tmp");
    let pq_path = dir.path().join("people.parquet");
    let written = write_arrow_batch_to_parquet(&batch, &pq_path).expect("write parquet");
    assert_eq!(written, 3);
    let pq_rep = validate_parquet_file_as_record(schema, &pq_path).expect("validate parquet");
    assert_eq!(pq_rep.rows_validated, 3);
    assert_eq!(pq_rep.defaulted_fields, vec!["city".to_owned()]);

    // 4. Out-of-range Parquet value rejected with exact row/bound error
    let mut bad_cols = batch.columns.clone();
    bad_cols.insert("age".to_owned(), ArrowColumn::Int64(vec![36, 999, 44]));
    let bad_pq = dir.path().join("bad_people.parquet");
    write_arrow_batch_to_parquet(&ArrowRecordBatch { columns: bad_cols }, &bad_pq)
        .expect("write bad parquet");
    let err = validate_parquet_file_as_record(schema, &bad_pq).expect_err("age 999 must fail");
    assert!(err.contains("999") && err.contains("row 1"), "{err}");
}

#[test]
fn python_interop_module_runs_prpl_and_validates_columns() {
    let py = r"
import sys
sys.path.insert(0, 'python')
import prpl_interop
rows = prpl_interop.validate_columnar_records(
    {'name': {'type': 'text', 'min': 1, 'max': 50}, 'age': {'type': 'int', 'min': 0, 'max': 150}, 'city': {'type': 'text', 'default': 'unknown'}},
    {'name': ['Ada', 'Bo'], 'age': [36, 12]},
)
assert rows == 2
ports = {'port': {'type': 'int', 'min': 1, 'max': 65535}}
for bad, error in [(True, TypeError), (0, ValueError), (65536, ValueError)]:
    try:
        prpl_interop.validate_columnar_records(ports, {'port': [bad]})
    except error:
        pass
    else:
        raise AssertionError(bad)
assert prpl_interop.validate_columnar_records(ports, {'port': [1, 65535]}) == 2
print('PY_INTEROP_OK')
";
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let out = Command::new("python3")
        .args(["-c", py])
        .current_dir(repo_root)
        .output()
        .expect("run python3 interop");
    assert!(
        out.status.success(),
        "python interop failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "PY_INTEROP_OK");
}
