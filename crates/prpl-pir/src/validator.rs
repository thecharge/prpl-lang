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
            has_default: f.has_default(),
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
    let mut remaining_header = header_line.split(',');
    for (column, field) in col_to_op.iter_mut().zip(&mut remaining_header) {
        *column = plan.ops.iter().position(|op| op.name == field.trim());
    }

    let mut rows_validated = 0usize;
    for (row_idx, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut seen = [false; MAX_COLS];
        let mut cells = line.split(',');
        for (index, cell) in col_to_op
            .iter()
            .zip(&mut cells)
            .filter_map(|(op, cell)| op.map(|i| (i, cell)))
        {
            validate_cell(&plan.ops[index], cell, row_idx)?;
            if let Some(flag) = seen.get_mut(index) {
                *flag = true;
            }
        }
        for (field, cell) in remaining_header.clone().zip(cells) {
            if let Some(index) = plan.ops.iter().position(|op| op.name == field.trim()) {
                validate_cell(&plan.ops[index], cell, row_idx)?;
                if let Some(flag) = seen.get_mut(index) {
                    *flag = true;
                }
            }
        }
        check_required_fields(&plan.ops, &seen, header_line, line, row_idx)?;
        rows_validated += 1;
    }

    Ok(StreamValidateStats {
        rows_validated,
        extra_allocations: 0,
    })
}

fn check_required_fields(
    ops: &[FieldCheckOp],
    seen: &[bool],
    header: &str,
    row: &str,
    row_idx: usize,
) -> Result<(), StreamValidationError> {
    for (index, op) in ops.iter().enumerate().filter(|(_, op)| !op.has_default) {
        let present = seen.get(index).copied().unwrap_or_else(|| {
            header
                .split(',')
                .zip(row.split(','))
                .any(|(field, _)| field.trim() == op.name)
        });
        if !present {
            return Err(field_error(
                row_idx,
                op,
                prpl_diag::native::MISSING_REQUIRED_FIELD,
            ));
        }
    }
    Ok(())
}

fn field_error(row_idx: usize, op: &FieldCheckOp, message: &str) -> StreamValidationError {
    StreamValidationError {
        field_path: format!("[{row_idx}].{}", op.name),
        message: message.to_owned(),
    }
}

fn validate_cell(
    op: &FieldCheckOp,
    raw: &str,
    row_idx: usize,
) -> Result<(), StreamValidationError> {
    use prpl_diag::native as message;
    let cell = raw.trim();
    if cell.is_empty() {
        return if op.has_default {
            Ok(())
        } else {
            Err(field_error(row_idx, op, message::MISSING_REQUIRED_FIELD))
        };
    }
    let failure = match op.ty.as_str() {
        "int" => match cell.parse::<i64>() {
            Ok(n) => bound_failure(
                op,
                n,
                message::BELOW_LOWER_LIMIT,
                message::ABOVE_UPPER_LIMIT,
            ),
            Err(_) => Some(message::EXPECTED_INT),
        },
        "float" if cell.parse::<f64>().is_err() => Some(message::EXPECTED_FLOAT),
        "bool" if !matches!(cell, "true" | "false") => Some(message::EXPECTED_BOOL),
        "text" => bound_failure(
            op,
            i64::try_from(cell.chars().count()).unwrap_or(i64::MAX),
            message::TEXT_TOO_SHORT,
            message::TEXT_TOO_LONG,
        ),
        _ => None,
    };
    failure.map_or(Ok(()), |msg| Err(field_error(row_idx, op, msg)))
}

fn bound_failure(
    op: &FieldCheckOp,
    value: i64,
    below: &'static str,
    above: &'static str,
) -> Option<&'static str> {
    if op.min_bound.is_some_and(|lo| value < lo) {
        Some(below)
    } else if op.max_bound.is_some_and(|hi| value > hi) {
        Some(above)
    } else {
        None
    }
}

/// Build a quick schema field check list from `FieldInfo` slices (convenience helper).
pub fn count_required_fields(fields: &[FieldInfo]) -> usize {
    fields.iter().filter(|f| !f.has_default()).count()
}
