//! Text codecs for PRPL's typed data files. File access is handled by the runtime.
use serde_json::{Map, Value};
use std::collections::BTreeSet;

fn delimiter(format: &str) -> Option<u8> {
    match format {
        "csv" => Some(b','),
        "psv" => Some(b'|'),
        "tsv" => Some(b'\t'),
        _ => None,
    }
}

/// Reports whether typed data supports this file format.
pub fn supports_format(format: &str) -> bool {
    delimiter(format).is_some() || matches!(format, "json" | "jsonl" | "yaml" | "yml")
}

/// Decode a document for subsequent validation against a PRPL type.
pub fn decode(input: &str, format: &str) -> Result<Value, String> {
    if let Some(separator) = delimiter(format) {
        return decode_table(input, separator);
    }
    match format {
        "json" => serde_json::from_str(input).map_err(|error| error.to_string()),
        "yaml" | "yml" => {
            let doc: serde_yaml_ng::Value =
                serde_yaml_ng::from_str(input).map_err(|error| error.to_string())?;
            serde_json::to_value(doc).map_err(|error| error.to_string())
        }
        "jsonl" => input
            .lines()
            .enumerate()
            .map(|(index, line)| {
                serde_json::from_str(line)
                    .map_err(|error| format!(prpl_diag::error_text!(data_line), index + 1, error))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        _ => Err(format!(prpl_diag::error_text!(unknown_data_format), format)),
    }
}

// The CSV reader accepts malformed quotes for compatibility with loose CSV files.
// Typed files require an unambiguous end for each quoted cell.
fn check_quotes(input: impl Iterator<Item = u8>, delimiter: u8) -> Result<(), String> {
    let mut bytes = input.peekable();
    let mut at_start = true;
    let mut quoted = false;
    let mut closed = false;
    while let Some(byte) = bytes.next() {
        let boundary = byte == delimiter || matches!(byte, b'\r' | b'\n');
        if quoted {
            if byte == b'"' && bytes.next_if_eq(&b'"').is_none() {
                quoted = false;
                closed = true;
            }
        } else if at_start && byte == b'"' {
            quoted = true;
            at_start = false;
        } else if byte == b'"' || (closed && !boundary) {
            return Err(prpl_diag::native::INVALID_QUOTED_FIELD.into());
        } else {
            at_start = boundary;
            closed = false;
        }
    }
    if quoted {
        Err(prpl_diag::error_text!(unterminated_quoted_field).into())
    } else {
        Ok(())
    }
}

struct Chunks<'a> {
    remaining: std::vec::IntoIter<&'a str>,
    current: &'a [u8],
}

impl std::io::Read for Chunks<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut count = 0;
        while count < buf.len() {
            if self.current.is_empty() {
                let Some(next) = self.remaining.next() else {
                    break;
                };
                self.current = next.as_bytes();
            }
            count += self.current.read(&mut buf[count..])?;
        }
        Ok(count)
    }
}

/// Validate quoting across chunk boundaries, then stream a header and records into a typed consumer.
pub fn csv_rows(
    mut chunks: Vec<&str>,
    mut consume: impl FnMut(&csv::StringRecord) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    use prpl_diag::native::FRAME_CSV;
    if let Some(first) = chunks.iter_mut().find(|s| !s.is_empty()) {
        *first = first.strip_prefix('\u{feff}').unwrap_or(first);
    }
    check_quotes(chunks.iter().flat_map(|s| s.bytes()), b',').map_err(|_| FRAME_CSV)?;
    let source = Chunks {
        remaining: chunks.into_iter(),
        current: &[],
    };
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(source);
    let mut row = csv::StringRecord::new();
    while reader.read_record(&mut row).map_err(|_| FRAME_CSV)? {
        consume(&row)?;
    }
    Ok(())
}

fn decode_table(input: &str, separator: u8) -> Result<Value, String> {
    if input.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    // The CSV reader consumes one initial UTF-8 marker before the first field.
    let content = input.strip_prefix('\u{feff}').unwrap_or(input);
    check_quotes(content.bytes(), separator)?;
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(separator)
        .from_reader(input.as_bytes());
    let headers = reader.headers().map_err(|error| error.to_string())?.clone();
    let mut names = BTreeSet::new();
    if headers.is_empty()
        || headers
            .iter()
            .any(|name| name.is_empty() || !names.insert(name))
    {
        return Err(prpl_diag::error_text!(non_unique_columns).into());
    }
    reader
        .records()
        .map(|record| {
            let record = record.map_err(|error| error.to_string())?;
            let fields = headers
                .iter()
                .zip(&record)
                .map(|(key, value)| (key.to_owned(), Value::String(value.to_owned())))
                .collect();
            Ok(Value::Object(fields))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

/// Encode a PRPL data value. Tabular formats require uniformly shaped scalar rows.
pub fn encode(value: &Value, format: &str) -> Result<String, String> {
    if let Some(separator) = delimiter(format) {
        return encode_table(value, separator);
    }
    match format {
        "json" => serde_json::to_string(value).map_err(|error| error.to_string()),
        "yaml" | "yml" => serde_yaml_ng::to_string(value).map_err(|error| error.to_string()),
        "jsonl" => {
            let rows = value
                .as_array()
                .ok_or(prpl_diag::native::JSONL_REQUIRES_A_LIST)?;
            let mut output = String::new();
            for row in rows {
                output.push_str(&row.to_string());
                output.push('\n');
            }
            Ok(output)
        }
        _ => Err(format!(prpl_diag::error_text!(unknown_data_format), format)),
    }
}

fn encode_table(value: &Value, separator: u8) -> Result<String, String> {
    let rows = value
        .as_array()
        .ok_or(prpl_diag::native::EXPECTED_A_LIST_OF_RECORDS)?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let first = rows
        .first()
        .and_then(Value::as_object)
        .ok_or(prpl_diag::error_text!(infer_columns))?;
    let keys: Vec<_> = first.keys().collect();
    if keys.is_empty() || keys.iter().any(|key| key.is_empty()) {
        return Err(prpl_diag::error_text!(empty_columns).into());
    }
    let mut writer = csv::WriterBuilder::new()
        .delimiter(separator)
        .from_writer(Vec::new());
    writer
        .write_record(&keys)
        .map_err(|error| error.to_string())?;
    for (index, row) in rows.iter().enumerate() {
        let record = row
            .as_object()
            .ok_or_else(|| format!(prpl_diag::error_text!(missing_row_record), index))?;
        if record.len() != keys.len() {
            return Err(format!(prpl_diag::error_text!(inconsistent_columns), index));
        }
        let fields = keys
            .iter()
            .map(|key| encode_cell(record, key, index))
            .collect::<Result<Vec<_>, _>>()?;
        writer
            .write_record(fields)
            .map_err(|error| error.to_string())?;
    }
    String::from_utf8(writer.into_inner().map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())
}

fn encode_cell(record: &Map<String, Value>, key: &str, row: usize) -> Result<String, String> {
    match record.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Null) => Ok(String::new()),
        Some(value @ (Value::Bool(_) | Value::Number(_))) => Ok(value.to_string()),
        _ => Err(format!(prpl_diag::error_text!(scalar_cell), row, key)),
    }
}
