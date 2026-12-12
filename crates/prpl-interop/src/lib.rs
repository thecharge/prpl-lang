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
    RecordBatch::try_new(schema, arrays).map_err(|e| format!("arrow RecordBatch error: {e}"))
}

/// Write an [`ArrowRecordBatch`] to a real binary Apache Parquet file.
pub fn write_arrow_batch_to_parquet(
    batch: &ArrowRecordBatch,
    path: &Path,
) -> Result<usize, String> {
    let rb = to_apache_record_batch(batch)?;
    let rows = rb.num_rows();
    let file = File::create(path).map_err(|e| format!("create parquet {}: {e}", path.display()))?;
    let mut writer = ArrowWriter::try_new(file, rb.schema(), None)
        .map_err(|e| format!("parquet writer init: {e}"))?;
    writer
        .write(&rb)
        .map_err(|e| format!("parquet write: {e}"))?;
    writer.close().map_err(|e| format!("parquet close: {e}"))?;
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
        let has_default = field.default_text.is_some() || field.default_int.is_some();
        match arrow_schema.index_of(&field.name) {
            Ok(idx) => validate_arrow_array_for_field(field, batch.column(idx).as_ref())?,
            Err(_) if has_default => defaulted_fields.push(field.name.clone()),
            Err(_) => {
                return Err(format!(
                    "missing required column '{}' for PRPL schema '{}'",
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
    let file = File::open(path).map_err(|e| format!("open parquet {}: {e}", path.display()))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| format!("parquet reader init: {e}"))?;
    let reader = builder
        .build()
        .map_err(|e| format!("parquet reader build: {e}"))?;

    let mut total_rows = 0usize;
    let mut defaulted_fields = Vec::new();
    for maybe_batch in reader {
        let batch = maybe_batch.map_err(|e| format!("parquet batch read: {e}"))?;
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

fn validate_arrow_array_for_field(field: &FieldInfo, array: &dyn Array) -> Result<(), String> {
    match field.ty {
        Ty::Int => {
            let Some(arr) = array.as_any().downcast_ref::<Int64Array>() else {
                return Err(format!(
                    "Arrow column '{}' expected Int64, got {:?}",
                    field.name,
                    array.data_type()
                ));
            };
            for (row, &v) in arr.values().iter().enumerate() {
                if let Some(lo) = field.min_bound
                    && v < lo
                {
                    return Err(format!("row {row} field '{}' = {v} < min {lo}", field.name));
                }
                if let Some(hi) = field.max_bound
                    && v > hi
                {
                    return Err(format!("row {row} field '{}' = {v} > max {hi}", field.name));
                }
            }
            Ok(())
        }
        Ty::Text => {
            let Some(arr) = array.as_any().downcast_ref::<StringArray>() else {
                return Err(format!(
                    "Arrow column '{}' expected Utf8, got {:?}",
                    field.name,
                    array.data_type()
                ));
            };
            for row in 0..arr.len() {
                let s = arr.value(row);
                let n = i64::try_from(s.chars().count()).unwrap_or(i64::MAX);
                if let Some(lo) = field.min_bound
                    && n < lo
                {
                    return Err(format!(
                        "row {row} field '{}' len {n} < min {lo}",
                        field.name
                    ));
                }
                if let Some(hi) = field.max_bound
                    && n > hi
                {
                    return Err(format!(
                        "row {row} field '{}' len {n} > max {hi}",
                        field.name
                    ));
                }
            }
            Ok(())
        }
        Ty::Float => {
            if array.as_any().downcast_ref::<Float64Array>().is_none() {
                return Err(format!(
                    "Arrow column '{}' expected Float64, got {:?}",
                    field.name,
                    array.data_type()
                ));
            }
            Ok(())
        }
        Ty::Bool => {
            if array.as_any().downcast_ref::<BooleanArray>().is_none() {
                return Err(format!(
                    "Arrow column '{}' expected Boolean, got {:?}",
                    field.name,
                    array.data_type()
                ));
            }
            Ok(())
        }
        _ => Err(format!(
            "unsupported PRPL field type {:?} for Arrow column '{}'",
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
                "Arrow batch column '{col_name}' length {} does not match row count {row_count}",
                col.len()
            ));
        }
    }

    let mut defaulted_fields = Vec::new();
    for field in &schema.fields {
        let has_default = field.default_text.is_some() || field.default_int.is_some();
        match batch.columns.get(&field.name) {
            Some(col) => validate_column_for_field(field, col)?,
            None if has_default => defaulted_fields.push(field.name.clone()),
            None => {
                return Err(format!(
                    "missing required column '{}' for PRPL schema '{}'",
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
                if let Some(lo) = field.min_bound
                    && v < lo
                {
                    return Err(format!("row {row} field '{}' = {v} < min {lo}", field.name));
                }
                if let Some(hi) = field.max_bound
                    && v > hi
                {
                    return Err(format!("row {row} field '{}' = {v} > max {hi}", field.name));
                }
            }
            Ok(())
        }
        (Ty::Text, ArrowColumn::Utf8(vals)) => {
            for (row, s) in vals.iter().enumerate() {
                let n = i64::try_from(s.chars().count()).unwrap_or(i64::MAX);
                if let Some(lo) = field.min_bound
                    && n < lo
                {
                    return Err(format!(
                        "row {row} field '{}' len {n} < min {lo}",
                        field.name
                    ));
                }
                if let Some(hi) = field.max_bound
                    && n > hi
                {
                    return Err(format!(
                        "row {row} field '{}' len {n} > max {hi}",
                        field.name
                    ));
                }
            }
            Ok(())
        }
        (Ty::Float, ArrowColumn::Float64(_)) | (Ty::Bool, ArrowColumn::Bool(_)) => Ok(()),
        _ => Err(format!(
            "Arrow column type mismatch for PRPL field '{}' (expected {:?})",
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
        .ok_or_else(|| format!("PRPL record schema '{record_name}' not found"))
}

#[cfg(feature = "python")]
mod py_bindings {
    use super::{
        ArrowRecordBatch, parse_record_schema, validate_arrow_batch_as_record,
        validate_parquet_file_as_record, write_arrow_batch_to_parquet,
    };
    use prpl_check::{check_program, check_soundness_passes};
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
    fn check_prpl(source: &str) -> Vec<String> {
        let parsed = parse(source, "<python>");
        if !parsed.diags.is_empty() {
            return parsed.diags.iter().map(ToString::to_string).collect();
        }
        let mut diags = check_program(&parsed.program, "<python>").diags;
        diags.extend(check_soundness_passes(&parsed.program, "<python>"));
        diags.iter().map(ToString::to_string).collect()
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
