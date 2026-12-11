//! E2E tests for `prpl-interop`: zero-copy Arrow schema validation & Python bridge (`Task 11.6`).

use prpl_check::check_program;
use prpl_interop::{ArrowColumn, ArrowRecordBatch, validate_arrow_batch_as_record};
use prpl_syntax::parse;
use std::collections::BTreeMap;
use std::process::Command;

#[test]
fn arrow_batch_validation_enforces_prpl_as_bounds_and_defaults() {
    let src = r#"
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = "unknown"
}
let x = 1
"#;
    let parsed = parse(src, "schema.prpl");
    let checked = check_program(&parsed.program, "schema.prpl");
    let schema = checked.records.get("Person").expect("Person schema");

    let mut cols = BTreeMap::new();
    cols.insert(
        "name".to_owned(),
        ArrowColumn::Utf8(vec!["Ada".to_owned(), "Bo".to_owned()]),
    );
    cols.insert("age".to_owned(), ArrowColumn::Int64(vec![36, 12]));
    let batch = ArrowRecordBatch { columns: cols };

    let rep = validate_arrow_batch_as_record(schema, &batch).expect("valid arrow batch");
    assert_eq!(rep.rows_validated, 2);
    assert_eq!(rep.defaulted_fields, vec!["city".to_owned()]);

    // Out-of-range age rejected cleanly
    let mut bad_cols = batch.columns.clone();
    bad_cols.insert("age".to_owned(), ArrowColumn::Int64(vec![36, 999]));
    let err = validate_arrow_batch_as_record(schema, &ArrowRecordBatch { columns: bad_cols })
        .expect_err("age 999 must fail");
    assert!(err.contains("999"));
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
