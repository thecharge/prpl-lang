//! Decode the Zstandard v1 pages of the two digest-checked TLC editions.
//! Arrow remains responsible for dictionary encoding, levels, types and nulls.
//! Keep only the projected chunks of one row group resident at a time.
use super::{INPUT, ResultOf};
use bytes::Bytes;
use parquet::arrow::ProjectionMask;
use parquet::arrow::arrow_reader::{
    ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReader,
    ParquetRecordBatchReaderBuilder,
};
use parquet::basic::Compression;
use parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData};
use parquet_format_safe::thrift::protocol::{TCompactInputProtocol, TCompactOutputProtocol};
use parquet_format_safe::{PageHeader, PageType};
use ruzstd::decoding::StreamingDecoder;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::sync::Arc;

const PAGE_LIMIT: usize = 16 * 1024 * 1024;

fn page(input: &mut impl Read, output: &mut Vec<u8>, expected: PageType) -> ResultOf<()> {
    let mut header = PageHeader::read_from_in_protocol(&mut TCompactInputProtocol::new(
        &mut *input,
        PAGE_LIMIT,
    ))?;
    let size = usize::try_from(header.uncompressed_page_size)?;
    let compressed = u64::try_from(header.compressed_page_size)?;
    if header.type_ != expected || header.crc.is_some() || size > PAGE_LIMIT || compressed == 0 {
        return Err(INPUT.into());
    }
    header.compressed_page_size = header.uncompressed_page_size;
    header.write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut *output))?;
    let start = output.len();
    let mut source = input.take(compressed);
    let decoder = StreamingDecoder::new(&mut source)?;
    decoder.take(u64::try_from(size)? + 1).read_to_end(output)?;
    if output.len() - start != size || source.limit() != 0 {
        return Err(INPUT.into());
    }
    Ok(())
}

fn column(
    file: &mut File,
    original: &ColumnChunkMetaData,
    output: &mut Vec<u8>,
) -> ResultOf<ColumnChunkMetaData> {
    if !matches!(original.compression(), Compression::ZSTD(_))
        || original.dictionary_page_offset().is_none()
        || original.index_page_offset().is_some()
    {
        return Err(INPUT.into());
    }
    let (start, bytes) = original.byte_range();
    file.seek(SeekFrom::Start(start))?;
    let mut input = BufReader::new(file).take(bytes);
    let dictionary = i64::try_from(output.len())?;
    page(&mut input, output, PageType::DICTIONARY_PAGE)?;
    let first = i64::try_from(output.len())?;
    while input.limit() != 0 {
        page(&mut input, output, PageType::DATA_PAGE)?;
    }
    let size = i64::try_from(output.len())? - dictionary;
    Ok(original
        .clone()
        .into_builder()
        .set_compression(Compression::UNCOMPRESSED)
        .set_dictionary_page_offset(Some(dictionary))
        .set_data_page_offset(first)
        .set_total_compressed_size(size)
        .set_total_uncompressed_size(size)
        .build()?)
}

pub(super) fn project(
    file: &mut File,
    metadata: &ParquetMetaData,
    group: usize,
    fields: &[usize],
) -> ResultOf<ParquetRecordBatchReader> {
    let mut output = Vec::new();
    let mut builder = metadata.clone().into_builder();
    let mut groups = builder.take_row_groups();
    let mut row_group = groups[group].clone().into_builder();
    let mut columns = row_group.take_columns();
    for &index in fields {
        columns[index] = column(file, &columns[index], &mut output)?;
    }
    groups[group] = row_group.set_column_metadata(columns).build()?;
    let updated = Arc::new(builder.set_row_groups(groups).build());
    let schema = ArrowReaderMetadata::try_new(updated, ArrowReaderOptions::default())?;
    let reader = ParquetRecordBatchReaderBuilder::new_with_metadata(Bytes::from(output), schema);
    let mask = ProjectionMask::roots(reader.parquet_schema(), fields.iter().copied());
    Ok(reader
        .with_row_groups(vec![group])
        .with_projection(mask)
        .with_batch_size(8192)
        .build()?)
}
