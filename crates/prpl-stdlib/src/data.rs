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
                serde_json::from_str(line).map_err(|error| format!("line {}: {error}", index + 1))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        _ => Err(format!("unknown data format '{format}'")),
    }
}

// The CSV reader accepts malformed quotes for compatibility with loose CSV files.
// Typed files require an unambiguous end for each quoted cell.
fn check_quotes(input: &str, delimiter: u8) -> Result<(), String> {
    let mut bytes = input.bytes().peekable();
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
            return Err("invalid quoted field".into());
        } else {
            at_start = boundary;
            closed = false;
        }
    }
    if quoted {
        Err("unterminated quoted field".into())
    } else {
        Ok(())
    }
}

fn decode_table(input: &str, separator: u8) -> Result<Value, String> {
    if input.is_empty() {
        return Ok(Value::Array(Vec::new()));
    }
    check_quotes(input, separator)?;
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
        return Err("expected distinct, nonempty column names".into());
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
            let rows = value.as_array().ok_or("JSONL requires a list")?;
            let mut output = String::new();
            for row in rows {
                output.push_str(&row.to_string());
                output.push('\n');
            }
            Ok(output)
        }
        _ => Err(format!("unknown data format '{format}'")),
    }
}

fn encode_table(value: &Value, separator: u8) -> Result<String, String> {
    let rows = value.as_array().ok_or("expected a list of records")?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let first = rows
        .first()
        .and_then(Value::as_object)
        .ok_or("cannot infer columns without a record")?;
    let keys: Vec<_> = first.keys().collect();
    if keys.is_empty() || keys.iter().any(|key| key.is_empty()) {
        return Err("expected nonempty column names".into());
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
            .ok_or_else(|| format!("row {index}: expected a record"))?;
        if record.len() != keys.len() {
            return Err(format!("row {index}: inconsistent columns"));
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
        _ => Err(format!("row {row}, column '{key}': expected a scalar cell")),
    }
}
