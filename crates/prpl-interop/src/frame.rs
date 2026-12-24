//! Typed Arrow frames with named columns, validity-preserving selection and Parquet I/O.

pub mod spill;

use arrow_array::{Array, ArrayRef, BooleanArray, RecordBatch};
use arrow_schema::{ArrowError, SchemaRef};
use arrow_select::filter::filter_record_batch;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::{ArrowWriter, ProjectionMask};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::Path;
use tempfile::NamedTempFile;

fn batch_error(error: &ArrowError) -> String {
    format!(prpl_diag::error_text!(record_batch), error)
}

fn labels_error() -> String {
    prpl_diag::error_text!(frame_labels).to_owned()
}

/// Align columns with the declared fields without copying the data buffers.
/// Reject duplicate, missing, unexpected, wrongly typed and unequal-length columns.
pub fn frame(schema: SchemaRef, columns: Vec<(&str, ArrayRef)>) -> Result<RecordBatch, String> {
    let count = schema.fields().len();
    if columns.len() != count {
        return Err(labels_error());
    }
    let mut by_name: BTreeMap<_, _> = columns.into_iter().collect();
    let arrays = schema
        .fields()
        .iter()
        .map(|field| {
            by_name
                .remove(field.name().as_str())
                .ok_or_else(labels_error)
        })
        .collect::<Result<Vec<_>, _>>()?;
    RecordBatch::try_new(schema, arrays).map_err(|e| batch_error(&e))
}

/// Materialize selected rows once, keeping each column's null bitmap aligned.
pub fn select_rows(batch: &RecordBatch, mask: &BooleanArray) -> Result<RecordBatch, String> {
    if mask.len() != batch.num_rows() || mask.null_count() != 0 {
        return Err(prpl_diag::error_text!(frame_selection).to_owned());
    }
    filter_record_batch(batch, mask).map_err(|e| batch_error(&e))
}

/// Write to the destination directory and replace the old file only after closing the writer.
pub fn to_parquet(batch: &RecordBatch, path: &Path) -> Result<usize, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let io_error = |e| format!(prpl_diag::error_text!(create_parquet), path.display(), e);
    let mut tmp = NamedTempFile::new_in(parent).map_err(io_error)?;
    let mut writer = ArrowWriter::try_new(tmp.as_file_mut(), batch.schema(), None)
        .map_err(|e| format!(prpl_diag::error_text!(initialize_parquet_writer), e))?;
    writer
        .write(batch)
        .map_err(|e| format!(prpl_diag::error_text!(write_parquet), e))?;
    writer
        .close()
        .map_err(|e| format!(prpl_diag::error_text!(close_parquet), e))?;
    tmp.as_file().sync_all().map_err(io_error)?;
    tmp.persist(path).map_err(|e| io_error(e.error))?;
    Ok(batch.num_rows())
}

/// Read only the requested root columns, in the caller's order. An empty list selects all.
/// Decode up to 8192 rows at a time. Errors from later batches propagate through the iterator.
pub fn read_parquet(
    path: &Path,
    names: &[&str],
) -> Result<impl Iterator<Item = Result<RecordBatch, String>> + use<>, String> {
    let file = File::open(path)
        .map_err(|e| format!(prpl_diag::error_text!(open_parquet), path.display(), e))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| format!(prpl_diag::error_text!(initialize_parquet_reader), e))?;
    let fields = builder.schema().fields();
    let indices: BTreeMap<_, _> = fields
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name().as_str(), i))
        .collect();
    if indices.len() != fields.len() {
        return Err(labels_error());
    }
    let requested = if names.is_empty() {
        (0..indices.len()).collect::<Vec<_>>()
    } else {
        names
            .iter()
            .map(|name| indices.get(name).copied().ok_or_else(labels_error))
            .collect::<Result<_, _>>()?
    };
    let sorted: BTreeSet<_> = requested.iter().copied().collect();
    if sorted.len() != requested.len() {
        return Err(labels_error());
    }
    let positions: BTreeMap<_, _> = sorted.iter().copied().zip(0..).collect();
    let order: Vec<_> = requested.iter().map(|i| positions[i]).collect();
    let projection = ProjectionMask::roots(builder.parquet_schema(), sorted);
    let reader = builder
        .with_projection(projection)
        .with_batch_size(8192)
        .build()
        .map_err(|e| format!(prpl_diag::error_text!(build_parquet_reader), e))?;
    Ok(reader.map(move |batch| {
        let batch = batch.map_err(|e| format!(prpl_diag::error_text!(read_parquet_batch), e))?;
        batch.project(&order).map_err(|e| batch_error(&e))
    }))
}
