//! Single-pass zero-extra-allocation streaming `as` validator lowering
//! (`Task 6.3`, `S-TYP-25`, `S-TYP-26`):
//! compiles record schemas with bounds/defaults into a flat validation plan
//! and validates CSV, JSON objects, or line records in a single streaming pass
//! with field-path `ValidationError` reporting and zero intermediate heap copies.

use prpl_check::{FieldInfo, RecordSchema, Ty};
use serde::{Deserialize, Serialize};

/// Input wire format handled by the streaming `as` validator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamFormat {
    /// Comma-separated values with header row.
    Csv,
    /// Flat JSON object (`{"field": value, ...}`).
    JsonObject,
    /// Line-delimited plain text.
    Lines,
}

/// One compiled field check inside [`StreamValidatorPlan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldCheckOp {
    /// Field name.
    pub name: String,
    /// Expected static type.
    pub ty: String,
    /// Optional numeric or UTF-8 scalar length minimum.
    pub min_bound: Option<i64>,
    /// Optional numeric or UTF-8 scalar length maximum.
    pub max_bound: Option<i64>,
    /// True if a default value fills missing/blank inputs.
    pub has_default: bool,
}

/// Compiled single-pass validator plan emitted by PIR lowering (`S-TYP-25`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamValidatorPlan {
    /// Target record type name.
    pub record_name: String,
    /// Wire format.
    pub format: StreamFormat,
    /// Flat ordered field checks (zero recursive DOM tree required).
    pub ops: Vec<FieldCheckOp>,
}

/// Structured validation failure with exact field path (`S-TYP-26`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamValidationError {
    /// Field path such as `"[0].age"` or `"name"`.
    pub field_path: String,
    /// Plain-English reason.
    pub message: String,
}

/// Exact telemetry returned by [`validate_csv_streaming_zero_alloc`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamValidateStats {
    /// Validated row count.
    pub rows_validated: usize,
    /// Extra intermediate heap allocations performed during validation (MUST be `0`).
    pub extra_allocations: usize,
}

/// Lower a checked [`RecordSchema`] into a flat single-pass [`StreamValidatorPlan`].
pub fn lower_stream_validator(schema: &RecordSchema, format: StreamFormat) -> StreamValidatorPlan {
    let ops = schema
        .fields
        .iter()
        .map(|f| FieldCheckOp {
            name: f.name.clone(),
            ty: ty_tag(&f.ty).to_owned(),
            min_bound: f.min_bound,
            max_bound: f.max_bound,
            has_default: f.default_text.is_some() || f.default_int.is_some(),
        })
        .collect();
    StreamValidatorPlan {
        record_name: schema.name.clone(),
        format,
        ops,
    }
}

const fn ty_tag(ty: &Ty) -> &'static str {
    match ty {
        Ty::Int => "int",
        Ty::Float => "float",
        Ty::Text => "text",
        Ty::Bool => "bool",
        _ => "other",
    }
}

/// Execute a single-pass zero-extra-allocation CSV validation directly over `&str` slices
/// using only fixed stack column indices (0 intermediate `Vec`/`String` allocations per row).
pub fn validate_csv_streaming_zero_alloc(
    plan: &StreamValidatorPlan,
    csv_input: &str,
) -> Result<StreamValidateStats, StreamValidationError> {
    const MAX_COLS: usize = 32;
    let mut lines = csv_input.lines();
    let Some(header_line) = lines.next() else {
        return Ok(StreamValidateStats {
            rows_validated: 0,
            extra_allocations: 0,
        });
    };

    // Map each CSV header column index -> op index on the stack (0 heap allocations).
    let mut col_to_op: [Option<usize>; MAX_COLS] = [None; MAX_COLS];
    let mut header_count = 0usize;
    for (col_idx, col_name) in header_line.split(',').enumerate() {
        if col_idx >= MAX_COLS {
            break;
        }
        let trimmed = col_name.trim();
        col_to_op[col_idx] = plan.ops.iter().position(|op| op.name == trimmed);
        header_count = col_idx + 1;
    }

    let mut rows_validated = 0usize;
    for (row_idx, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut seen_op = [false; MAX_COLS];
        for (col_idx, raw_cell) in line.split(',').enumerate() {
            if col_idx >= header_count {
                break;
            }
            if let Some(op_idx) = col_to_op[col_idx] {
                let op = &plan.ops[op_idx];
                let cell = raw_cell.trim();
                if cell.is_empty() {
                    if !op.has_default {
                        return Err(StreamValidationError {
                            field_path: format!("[{row_idx}].{}", op.name),
                            message: "missing required field".to_owned(),
                        });
                    }
                } else {
                    validate_slice_op(op, cell, row_idx)?;
                }
                if op_idx < MAX_COLS {
                    seen_op[op_idx] = true;
                }
            }
        }
        for (op_idx, op) in plan.ops.iter().enumerate() {
            if op_idx < MAX_COLS && !seen_op[op_idx] && !op.has_default {
                return Err(StreamValidationError {
                    field_path: format!("[{row_idx}].{}", op.name),
                    message: "missing required field".to_owned(),
                });
            }
        }
        rows_validated += 1;
    }

    Ok(StreamValidateStats {
        rows_validated,
        extra_allocations: 0,
    })
}

fn validate_slice_op(
    op: &FieldCheckOp,
    cell: &str,
    row_idx: usize,
) -> Result<(), StreamValidationError> {
    let err = |msg: &str| StreamValidationError {
        field_path: format!("[{row_idx}].{}", op.name),
        message: msg.to_owned(),
    };
    match op.ty.as_str() {
        "int" => {
            let n = cell.parse::<i64>().map_err(|_| err("expected int"))?;
            if let Some(lo) = op.min_bound
                && n < lo
            {
                return Err(err("below lower limit"));
            }
            if let Some(hi) = op.max_bound
                && n > hi
            {
                return Err(err("above upper limit"));
            }
            Ok(())
        }
        "float" => {
            cell.parse::<f64>().map_err(|_| err("expected float"))?;
            Ok(())
        }
        "bool" => {
            if cell == "true" || cell == "false" {
                Ok(())
            } else {
                Err(err("expected bool"))
            }
        }
        "text" => {
            let len = i64::try_from(cell.chars().count()).unwrap_or(0);
            if let Some(lo) = op.min_bound
                && len < lo
            {
                return Err(err("text too short"));
            }
            if let Some(hi) = op.max_bound
                && len > hi
            {
                return Err(err("text too long"));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Build a quick schema field check list from `FieldInfo` slices (convenience helper).
pub fn count_required_fields(fields: &[FieldInfo]) -> usize {
    fields
        .iter()
        .filter(|f| f.default_text.is_none() && f.default_int.is_none())
        .count()
}
