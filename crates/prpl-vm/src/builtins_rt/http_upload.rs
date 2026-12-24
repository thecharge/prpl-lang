//! Single-file HTTP form uploads. The server owns the path and its lifetime.
use super::http_input::{Input, header_line};
use crate::value::Value;
use prpl_constants::http::{BAD_REQUEST, UPLOAD_BOUNDARY, UPLOAD_CHARS, UPLOAD_MEDIA, UPLOAD_PART};
use std::io::{BufRead, Read, Take, Write};
use tempfile::NamedTempFile;

fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= UPLOAD_BOUNDARY && s.chars().all(|c| UPLOAD_CHARS.contains(c))
}

fn disposition(line: &str) -> Input<()> {
    let (prefix, rest) = line
        .split_at_checked(UPLOAD_PART.len())
        .ok_or(BAD_REQUEST)?;
    let (field, file) = rest.split_once("\"; filename=\"").ok_or(BAD_REQUEST)?;
    if !prefix.eq_ignore_ascii_case(UPLOAD_PART) || !token(field) || !file.ends_with('"') {
        return Err(BAD_REQUEST);
    }
    Ok(())
}

pub(super) fn receive(
    reader: &mut Take<impl BufRead>,
    headers: &Value,
    root: Option<&str>,
) -> Input<Option<NamedTempFile>> {
    let Value::Record(fields) = headers else {
        return Err(BAD_REQUEST);
    };
    let Some(Value::Text(media) | Value::JsonText(media)) = fields.get("content-type") else {
        return Ok(None);
    };
    let Some((prefix, boundary)) = media.split_at_checked(UPLOAD_MEDIA.len()) else {
        return Ok(None);
    };
    if !prefix.eq_ignore_ascii_case(UPLOAD_MEDIA) {
        return Ok(None);
    }
    if !token(boundary) {
        return Err(BAD_REQUEST);
    }
    read_part_header(reader, boundary)?;
    let result = copy_file(reader, boundary, root.ok_or(BAD_REQUEST)?);
    if matches!(&result, Err(error) if *error == prpl_constants::http::UPLOAD_ERROR) {
        drain_failed_upload(reader);
    }
    result.map(Some)
}

fn read_part_header(reader: &mut impl BufRead, boundary: &str) -> Input<()> {
    let mut left = prpl_constants::memory::MAX_HEADER_BYTES;
    if header_line(reader, &mut left)? != format!("--{boundary}") {
        return Err(BAD_REQUEST);
    }
    disposition(&header_line(reader, &mut left)?)?;
    let mut end = header_line(reader, &mut left)?;
    if end.to_ascii_lowercase().starts_with("content-type:") {
        end = header_line(reader, &mut left)?;
    }
    if !end.is_empty() {
        return Err(BAD_REQUEST);
    }
    Ok(())
}

fn drain_failed_upload(reader: &mut Take<impl BufRead>) {
    let deadline = std::time::Duration::from_secs(prpl_constants::http::IDLE_SECONDS as u64);
    let start = std::time::Instant::now();
    let mut buffer = [0; 8192];
    while start.elapsed() < deadline {
        if !matches!(reader.read(&mut buffer), Ok(n) if n > 0) {
            break;
        }
    }
}

fn copy_part(reader: &mut impl Read, file: &mut impl Write, mut remaining: u64) -> Input<()> {
    let mut chunk = [0; 8192];
    while remaining > 0 {
        let n = usize::try_from(remaining)
            .unwrap_or(usize::MAX)
            .min(chunk.len());
        reader
            .read_exact(&mut chunk[..n])
            .map_err(|_| BAD_REQUEST)?;
        file.write_all(&chunk[..n])
            .map_err(|_| prpl_constants::http::UPLOAD_ERROR)?;
        remaining -= n as u64;
    }
    Ok(())
}

fn copy_file(reader: &mut Take<impl BufRead>, boundary: &str, root: &str) -> Input<NamedTempFile> {
    let tail = format!("\r\n--{boundary}--\r\n");
    let len = reader
        .limit()
        .checked_sub(tail.len() as u64)
        .ok_or(BAD_REQUEST)?;
    let mut file = tempfile::Builder::new()
        .prefix(prpl_constants::http::UPLOAD_PREFIX)
        .tempfile_in(root)
        .map_err(|_| prpl_constants::http::UPLOAD_ERROR)?;
    copy_part(reader, &mut file, len)?;
    let mut trailer = String::new();
    reader
        .read_to_string(&mut trailer)
        .map_err(|_| BAD_REQUEST)?;
    if trailer != tail {
        return Err(BAD_REQUEST);
    }
    Ok(file)
}
