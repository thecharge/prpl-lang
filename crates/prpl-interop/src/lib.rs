//! Python (`pyo3`) & zero-copy Apache Arrow / Parquet schema validation interop
//! (`Task 11.6`, `S-TYP-25`, `R-TOOL-13`).

use arrow_array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray,
};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use prpl_check::{FieldInfo, RecordSchema, Ty, check_program};
use prpl_syntax::parse;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

/// Columnar buffer mirroring an Apache Arrow / Parquet column without row copying.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ArrowColumn {
    /// Contiguous `int64` column slice.
    Int64(Vec<i64>),
    /// Contiguous `float64` column slice.
    Float64(Vec<f64>),
    /// Contiguous UTF-8 text column slice.
    Utf8(Vec<String>),
    /// Contiguous boolean column slice.
    Bool(Vec<bool>),
}

impl ArrowColumn {
    /// Number of rows in this column.
    pub const fn len(&self) -> usize {
        match self {
            Self::Int64(v) => v.len(),
            Self::Float64(v) => v.len(),
            Self::Utf8(v) => v.len(),
            Self::Bool(v) => v.len(),
        }
    }

    /// True if column has zero rows.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Zero-copy columnar Arrow/Parquet record batch descriptor.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArrowRecordBatch {
    /// Named columns (`BTreeMap` for deterministic validation order).
    pub columns: BTreeMap<String, ArrowColumn>,
}

/// Validation report for a columnar Arrow/Parquet batch checked against a PRPL `RecordSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrowValidationReport {
    /// Total rows validated in-place without row allocation.
    pub rows_validated: usize,
    /// Fields defaulted because they were absent from the batch but had schema defaults.
    pub defaulted_fields: Vec<String>,
}

/// Convert an [`ArrowRecordBatch`] into an official Apache Arrow [`RecordBatch`].
pub fn to_apache_record_batch(batch: &ArrowRecordBatch) -> Result<RecordBatch, String> {
    let mut fields = Vec::with_capacity(batch.columns.len());
    let mut arrays: Vec<ArrayRef> = Vec::with_capacity(batch.columns.len());
    for (name, col) in &batch.columns {
        match col {
            ArrowColumn::Int64(v) => {
                fields.push(Field::new(name, DataType::Int64, false));
                arrays.push(Arc::new(Int64Array::from(v.clone())));
            }
            ArrowColumn::Float64(v) => {
                fields.push(Field::new(name, DataType::Float64, false));
                arrays.push(Arc::new(Float64Array::from(v.clone())));
            }
            ArrowColumn::Utf8(v) => {
                fields.push(Field::new(name, DataType::Utf8, false));
                arrays.push(Arc::new(StringArray::from(v.clone())));
            }
            ArrowColumn::Bool(v) => {
                fields.push(Field::new(name, DataType::Boolean, false));
                arrays.push(Arc::new(BooleanArray::from(v.clone())));
            }
        }
    }
    let schema = Arc::new(Schema::new(fields));
    RecordBatch::try_new(schema, arrays)
        .map_err(|e| format!(prpl_diag::error_text!(record_batch), e))
}

/// Write an [`ArrowRecordBatch`] to a real binary Apache Parquet file.
pub fn write_arrow_batch_to_parquet(
    batch: &ArrowRecordBatch,
    path: &Path,
) -> Result<usize, String> {
    let rb = to_apache_record_batch(batch)?;
    let rows = rb.num_rows();
    let file = File::create(path)
        .map_err(|e| format!(prpl_diag::error_text!(create_parquet), path.display(), e))?;
    let mut writer = ArrowWriter::try_new(file, rb.schema(), None)
        .map_err(|e| format!(prpl_diag::error_text!(initialize_parquet_writer), e))?;
    writer
        .write(&rb)
        .map_err(|e| format!(prpl_diag::error_text!(write_parquet), e))?;
    writer
        .close()
        .map_err(|e| format!(prpl_diag::error_text!(close_parquet), e))?;
    Ok(rows)
}

/// Zero-copy validation of an official Apache Arrow [`RecordBatch`] against a PRPL `RecordSchema`.
pub fn validate_apache_record_batch(
    schema: &RecordSchema,
    batch: &RecordBatch,
) -> Result<ArrowValidationReport, String> {
    let row_count = batch.num_rows();
    let arrow_schema = batch.schema();
    let mut defaulted_fields = Vec::new();
    for field in &schema.fields {
        let has_default = field.has_default();
        match arrow_schema.index_of(&field.name) {
            Ok(idx) => validate_arrow_array_for_field(field, batch.column(idx).as_ref())?,
            Err(_) if has_default => defaulted_fields.push(field.name.clone()),
            Err(_) => {
                return Err(format!(
                    prpl_diag::error_text!(missing_schema_column),
                    field.name, schema.name
                ));
            }
        }
    }
    Ok(ArrowValidationReport {
        rows_validated: row_count,
        defaulted_fields,
    })
}

/// Read a binary Apache Parquet file and validate every Arrow batch zero-copy against `schema`.
pub fn validate_parquet_file_as_record(
    schema: &RecordSchema,
    path: &Path,
) -> Result<ArrowValidationReport, String> {
    let file = File::open(path)
        .map_err(|e| format!(prpl_diag::error_text!(open_parquet), path.display(), e))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| format!(prpl_diag::error_text!(initialize_parquet_reader), e))?;
    let reader = builder
        .build()
        .map_err(|e| format!(prpl_diag::error_text!(build_parquet_reader), e))?;

    let mut total_rows = 0usize;
    let mut defaulted_fields = Vec::new();
    for maybe_batch in reader {
        let batch =
            maybe_batch.map_err(|e| format!(prpl_diag::error_text!(read_parquet_batch), e))?;
        let rep = validate_apache_record_batch(schema, &batch)?;
        total_rows += rep.rows_validated;
        if defaulted_fields.is_empty() {
            defaulted_fields = rep.defaulted_fields;
        }
    }
    Ok(ArrowValidationReport {
        rows_validated: total_rows,
        defaulted_fields,
    })
}

fn check_integer_bounds(field: &FieldInfo, row: usize, value: i64) -> Result<(), String> {
    if let Some(lo) = field.min_bound
        && value < lo
    {
        return Err(format!(
            prpl_diag::error_text!(minimum_value),
            row, field.name, value, lo
        ));
    }
    if let Some(hi) = field.max_bound
        && value > hi
    {
        return Err(format!(
            prpl_diag::error_text!(maximum_value),
            row, field.name, value, hi
        ));
    }
    Ok(())
}

fn check_text_length(field: &FieldInfo, row: usize, text: &str) -> Result<(), String> {
    let n = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
    if let Some(lo) = field.min_bound
        && n < lo
    {
        return Err(format!(
            prpl_diag::error_text!(minimum_length),
            row, field.name, n, lo
        ));
    }
    if let Some(hi) = field.max_bound
        && n > hi
    {
        return Err(format!(
            prpl_diag::error_text!(maximum_length),
            row, field.name, n, hi
        ));
    }
    Ok(())
}

fn validate_arrow_array_for_field(field: &FieldInfo, array: &dyn Array) -> Result<(), String> {
    match field.ty {
        Ty::Int => {
            let Some(arr) = array.as_any().downcast_ref::<Int64Array>() else {
                return Err(format!(
                    prpl_diag::error_text!(arrow_int64),
                    field.name,
                    array.data_type()
                ));
            };
            for (row, &v) in arr.values().iter().enumerate() {
                check_integer_bounds(field, row, v)?;
            }
            Ok(())
        }
        Ty::Text => {
            let Some(arr) = array.as_any().downcast_ref::<StringArray>() else {
                return Err(format!(
                    prpl_diag::error_text!(arrow_utf8),
                    field.name,
                    array.data_type()
                ));
            };
            for row in 0..arr.len() {
                let s = arr.value(row);
                check_text_length(field, row, s)?;
            }
            Ok(())
        }
        Ty::Float => {
            if array.as_any().downcast_ref::<Float64Array>().is_none() {
                return Err(format!(
                    prpl_diag::error_text!(arrow_float64),
                    field.name,
                    array.data_type()
                ));
            }
            Ok(())
        }
        Ty::Bool => {
            if array.as_any().downcast_ref::<BooleanArray>().is_none() {
                return Err(format!(
                    prpl_diag::error_text!(arrow_boolean),
                    field.name,
                    array.data_type()
                ));
            }
            Ok(())
        }
        _ => Err(format!(
            prpl_diag::error_text!(unsupported_arrow_field),
            field.ty, field.name
        )),
    }
}

/// Validate a columnar [`ArrowRecordBatch`] in-place against a PRPL `type` [`RecordSchema`] (`as`).
pub fn validate_arrow_batch_as_record(
    schema: &RecordSchema,
    batch: &ArrowRecordBatch,
) -> Result<ArrowValidationReport, String> {
    let row_count = batch.columns.values().next().map_or(0, ArrowColumn::len);
    for (col_name, col) in &batch.columns {
        if col.len() != row_count {
            return Err(format!(
                prpl_diag::error_text!(column_length),
                col_name,
                col.len(),
                row_count
            ));
        }
    }

    let mut defaulted_fields = Vec::new();
    for field in &schema.fields {
        let has_default = field.has_default();
        match batch.columns.get(&field.name) {
            Some(col) => validate_column_for_field(field, col)?,
            None if has_default => defaulted_fields.push(field.name.clone()),
            None => {
                return Err(format!(
                    prpl_diag::error_text!(missing_schema_column),
                    field.name, schema.name
                ));
            }
        }
    }
    Ok(ArrowValidationReport {
        rows_validated: row_count,
        defaulted_fields,
    })
}

fn validate_column_for_field(field: &FieldInfo, col: &ArrowColumn) -> Result<(), String> {
    match (&field.ty, col) {
        (Ty::Int, ArrowColumn::Int64(vals)) => {
            for (row, &v) in vals.iter().enumerate() {
                check_integer_bounds(field, row, v)?;
            }
            Ok(())
        }
        (Ty::Text, ArrowColumn::Utf8(vals)) => {
            for (row, s) in vals.iter().enumerate() {
                check_text_length(field, row, s)?;
            }
            Ok(())
        }
        (Ty::Float, ArrowColumn::Float64(_)) | (Ty::Bool, ArrowColumn::Bool(_)) => Ok(()),
        _ => Err(format!(
            prpl_diag::error_text!(arrow_type_mismatch),
            field.name, field.ty
        )),
    }
}

/// Extract a named [`RecordSchema`] from PRPL source code.
pub fn parse_record_schema(schema_src: &str, record_name: &str) -> Result<RecordSchema, String> {
    let parsed = parse(schema_src, "<schema>");
    if !parsed.diags.is_empty() {
        return Err(parsed.diags[0].to_string());
    }
    let checked = check_program(&parsed.program, "<schema>");
    checked
        .records
        .get(record_name)
        .cloned()
        .ok_or_else(|| format!(prpl_diag::error_text!(missing_record_schema), record_name))
}

#[cfg(any(test, feature = "python"))]
#[cfg_attr(feature = "python", pyo3::pyfunction)]
fn check_prpl(source: &str) -> Vec<String> {
    let parsed = parse(source, "<python>");
    if !parsed.diags.is_empty() {
        return parsed.diags.iter().map(ToString::to_string).collect();
    }
    let diags = prpl_check::check_program_with_soundness(&parsed.program, "<python>").diags;
    diags.iter().map(ToString::to_string).collect()
}

#[test]
fn python_checker_reports_parse_and_type_errors() {
    assert!(!check_prpl("let =").is_empty());
    assert!(!check_prpl("let n: int = true").is_empty());
    assert!(check_prpl("let n: int = 1").is_empty());
}

#[cfg(feature = "python")]
mod py_bindings {
    use super::check_prpl;
    use super::{
        ArrowRecordBatch, parse_record_schema, validate_arrow_batch_as_record,
        validate_parquet_file_as_record, write_arrow_batch_to_parquet,
    };
    use prpl_syntax::parse;
    use prpl_vm::{VmConfig, run_program};
    use pyo3::exceptions::PyValueError;
    use pyo3::prelude::*;
    use std::path::Path;

    #[pyfunction]
    fn run_prpl(source: &str) -> PyResult<String> {
        let parsed = parse(source, "<python>");
        if !parsed.diags.is_empty() {
            return Err(PyValueError::new_err(parsed.diags[0].to_string()));
        }
        let vm = run_program(&parsed.program, &VmConfig::default());
        if vm.exit_code != 0 {
            return Err(PyValueError::new_err(format!(
                "PRPL runtime error (exit {}): {}",
                vm.exit_code, vm.stderr
            )));
        }
        Ok(vm.stdout)
    }

    #[pyfunction]
    fn write_parquet_json(path: &str, batch_json: &str) -> PyResult<usize> {
        let batch: ArrowRecordBatch = serde_json::from_str(batch_json)
            .map_err(|e| PyValueError::new_err(format!("invalid batch JSON: {e}")))?;
        write_arrow_batch_to_parquet(&batch, Path::new(path)).map_err(PyValueError::new_err)
    }

    #[pyfunction]
    fn validate_parquet_as(
        schema_src: &str,
        record_name: &str,
        parquet_path: &str,
    ) -> PyResult<String> {
        let schema = parse_record_schema(schema_src, record_name).map_err(PyValueError::new_err)?;
        let report = validate_parquet_file_as_record(&schema, Path::new(parquet_path))
            .map_err(PyValueError::new_err)?;
        serde_json::to_string(&report).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    #[pyfunction]
    fn validate_columns_as(
        schema_src: &str,
        record_name: &str,
        batch_json: &str,
    ) -> PyResult<String> {
        let schema = parse_record_schema(schema_src, record_name).map_err(PyValueError::new_err)?;
        let batch: ArrowRecordBatch = serde_json::from_str(batch_json)
            .map_err(|e| PyValueError::new_err(format!("invalid batch JSON: {e}")))?;
        let report =
            validate_arrow_batch_as_record(&schema, &batch).map_err(PyValueError::new_err)?;
        serde_json::to_string(&report).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    #[pymodule]
    fn prpl_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_function(wrap_pyfunction!(run_prpl, m)?)?;
        m.add_function(wrap_pyfunction!(check_prpl, m)?)?;
        m.add_function(wrap_pyfunction!(write_parquet_json, m)?)?;
        m.add_function(wrap_pyfunction!(validate_parquet_as, m)?)?;
        m.add_function(wrap_pyfunction!(validate_columns_as, m)?)?;
        Ok(())
    }
}

#[test]
fn column_bounds_include_endpoints_and_count_unicode_characters() {
    let schema =
        parse_record_schema("type Row = { size: int(1, 2), name: text(1, 2) }", "Row").unwrap();
    let size = schema.fields.iter().find(|f| f.name == "size").unwrap();
    let name = schema.fields.iter().find(|f| f.name == "name").unwrap();
    for (n, s, valid) in [
        (0, "", false),
        (1, "🌍", true),
        (2, "éé", true),
        (3, "abc", false),
    ] {
        assert_eq!(
            validate_column_for_field(size, &ArrowColumn::Int64(vec![n])).is_ok(),
            valid
        );
        assert_eq!(
            validate_column_for_field(name, &ArrowColumn::Utf8(vec![s.into()])).is_ok(),
            valid
        );
    }
}
