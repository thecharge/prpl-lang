//! Python & zero-copy Arrow/Parquet schema validation interop (`Task 11.6`, `S-TYP-25`, `R-TOOL-13`).

use prpl_check::{FieldInfo, RecordSchema, Ty};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

/// Zero-copy columnar Arrow/Parquet record batch.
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
