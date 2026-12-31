//! Deterministic binary codec for `.prplg` portable hypergraph snapshots.

use super::{GraphSnapshotData, SnapshotMetadata};
use sha2::{Digest, Sha256};
use std::io;

/// 8-byte file magic identifying a portable PRPL hypergraph snapshot.
pub const SNAPSHOT_MAGIC: &[u8; SNAPSHOT_MAGIC_BYTES] = b"PRPLG\0\0\0";
/// Length of the `.prplg` magic prefix in bytes.
pub const SNAPSHOT_MAGIC_BYTES: usize = 8;
/// Current `.prplg` binary container format version.
pub const SNAPSHOT_FORMAT_VERSION: u32 = 1;
/// Fixed UTF-8 byte slot for global PRPL language version in the header.
pub const LANG_VERSION_BYTES: usize = 32;
/// Fixed binary header size in bytes (`8+4+4+32+8+8+8+8+32 = 112`).
pub const SNAPSHOT_HEADER_BYTES: usize = 112;
/// Byte offset of the 32-byte SHA-256 digest in the `.prplg` header.
pub const SNAPSHOT_SHA256_OFFSET: usize = 80;

const U32_BYTES: usize = 4;
const U64_BYTES: usize = 8;
pub(super) const SHA256_BYTES: usize = 32;
const HEX_CHARS_PER_BYTE: usize = 2;
const ZERO_OFFSET: usize = 0;
pub(super) const ZERO_BYTE: u8 = 0;
const MAX_SECTION_ITEMS: usize = 16_777_216;
const MIN_NODE_BYTES: usize = U32_BYTES + U32_BYTES;
const MIN_EDGE_BYTES: usize = U32_BYTES + U64_BYTES + U64_BYTES;
const MIN_INCIDENCE_BYTES: usize = U32_BYTES + U32_BYTES + U64_BYTES;

const OFF_MAGIC: usize = 0;
const OFF_FMT_VER: usize = 8;
const OFF_SCHEMA_VER: usize = 12;
const OFF_LANG_VER: usize = 16;
const OFF_NODES: usize = 48;
const OFF_EDGES: usize = 56;
const OFF_INCIDENCES: usize = 64;
const OFF_PAYLOAD_LEN: usize = 72;

pub(super) struct DecodedHeader {
    pub meta: SnapshotMetadata,
    pub sha256: [u8; SHA256_BYTES],
}

pub(super) fn encode_header(
    meta: &SnapshotMetadata,
    sha256: &[u8; SHA256_BYTES],
) -> io::Result<[u8; SNAPSHOT_HEADER_BYTES]> {
    let lang_bytes = meta.lang_version.as_bytes();
    if lang_bytes.len() > LANG_VERSION_BYTES {
        return Err(invalid_data("language version exceeds 32-byte header slot"));
    }
    let mut buf = [ZERO_BYTE; SNAPSHOT_HEADER_BYTES];
    buf[OFF_MAGIC..OFF_FMT_VER].copy_from_slice(SNAPSHOT_MAGIC);
    buf[OFF_FMT_VER..OFF_SCHEMA_VER].copy_from_slice(&meta.format_version.to_le_bytes());
    buf[OFF_SCHEMA_VER..OFF_LANG_VER].copy_from_slice(&meta.schema_version.to_le_bytes());
    buf[OFF_LANG_VER..OFF_LANG_VER + lang_bytes.len()].copy_from_slice(lang_bytes);
    buf[OFF_NODES..OFF_EDGES].copy_from_slice(&meta.node_count.to_le_bytes());
    buf[OFF_EDGES..OFF_INCIDENCES].copy_from_slice(&meta.edge_count.to_le_bytes());
    buf[OFF_INCIDENCES..OFF_PAYLOAD_LEN].copy_from_slice(&meta.incidence_count.to_le_bytes());
    buf[OFF_PAYLOAD_LEN..SNAPSHOT_SHA256_OFFSET].copy_from_slice(&meta.payload_len.to_le_bytes());
    buf[SNAPSHOT_SHA256_OFFSET..SNAPSHOT_HEADER_BYTES].copy_from_slice(sha256);
    Ok(buf)
}

pub(super) fn decode_header(buf: &[u8; SNAPSHOT_HEADER_BYTES]) -> io::Result<DecodedHeader> {
    if &buf[OFF_MAGIC..OFF_FMT_VER] != SNAPSHOT_MAGIC {
        return Err(invalid_data("invalid .prplg snapshot magic header"));
    }
    let format_version = read_hdr_u32(buf, OFF_FMT_VER);
    if format_version != SNAPSHOT_FORMAT_VERSION {
        return Err(invalid_data("unsupported .prplg format version"));
    }
    let raw_lang = &buf[OFF_LANG_VER..OFF_NODES];
    let lang_end = raw_lang
        .iter()
        .position(|&b| b == ZERO_BYTE)
        .unwrap_or(LANG_VERSION_BYTES);
    let lang_version = String::from_utf8(raw_lang[..lang_end].to_vec())
        .map_err(|_| invalid_data("invalid UTF-8 lang_version in snapshot header"))?;
    let mut sha256 = [ZERO_BYTE; SHA256_BYTES];
    sha256.copy_from_slice(&buf[SNAPSHOT_SHA256_OFFSET..SNAPSHOT_HEADER_BYTES]);
    Ok(DecodedHeader {
        meta: SnapshotMetadata {
            format_version,
            schema_version: read_hdr_u32(buf, OFF_SCHEMA_VER),
            lang_version,
            node_count: read_hdr_u64(buf, OFF_NODES),
            edge_count: read_hdr_u64(buf, OFF_EDGES),
            incidence_count: read_hdr_u64(buf, OFF_INCIDENCES),
            payload_len: read_hdr_u64(buf, OFF_PAYLOAD_LEN),
            sha256_hex: hex_lower(&sha256),
        },
        sha256,
    })
}

fn read_hdr_u32(buf: &[u8; SNAPSHOT_HEADER_BYTES], off: usize) -> u32 {
    let mut arr = [ZERO_BYTE; U32_BYTES];
    arr.copy_from_slice(&buf[off..off + U32_BYTES]);
    u32::from_le_bytes(arr)
}

fn read_hdr_u64(buf: &[u8; SNAPSHOT_HEADER_BYTES], off: usize) -> u64 {
    let mut arr = [ZERO_BYTE; U64_BYTES];
    arr.copy_from_slice(&buf[off..off + U64_BYTES]);
    u64::from_le_bytes(arr)
}

pub(super) fn encode_payload(data: &GraphSnapshotData) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(&(data.nodes.len() as u64).to_le_bytes());
    for (id, key) in &data.nodes {
        write_len_bytes(&mut out, id.as_bytes())?;
        write_len_bytes(&mut out, key)?;
    }
    out.extend_from_slice(&(data.edges.len() as u64).to_le_bytes());
    for (id, samples, total_ns) in &data.edges {
        write_len_bytes(&mut out, id.as_bytes())?;
        out.extend_from_slice(&samples.to_le_bytes());
        out.extend_from_slice(&total_ns.to_le_bytes());
    }
    out.extend_from_slice(&(data.incidences.len() as u64).to_le_bytes());
    for (edge_id, node_id, position) in &data.incidences {
        write_len_bytes(&mut out, edge_id.as_bytes())?;
        write_len_bytes(&mut out, node_id.as_bytes())?;
        out.extend_from_slice(&position.to_le_bytes());
    }
    Ok(out)
}

pub(super) fn decode_payload(raw: &[u8], meta: &SnapshotMetadata) -> io::Result<GraphSnapshotData> {
    let mut cur = BinaryCursor {
        raw,
        pos: ZERO_OFFSET,
    };
    let nodes = cur.take_section(MIN_NODE_BYTES, decode_node)?;
    let edges = cur.take_section(MIN_EDGE_BYTES, decode_edge)?;
    let incidences = cur.take_section(MIN_INCIDENCE_BYTES, decode_incidence)?;
    let matches_header = cur.pos == raw.len()
        && nodes.len() as u64 == meta.node_count
        && edges.len() as u64 == meta.edge_count
        && incidences.len() as u64 == meta.incidence_count;
    if !matches_header {
        return Err(invalid_data("snapshot payload counts disagree with header"));
    }
    Ok(GraphSnapshotData {
        schema_version: meta.schema_version,
        lang_version: meta.lang_version.clone(),
        nodes,
        edges,
        incidences,
    })
}

fn decode_node(cur: &mut BinaryCursor<'_>) -> io::Result<(String, Vec<u8>)> {
    Ok((cur.take_utf8()?, cur.take_bytes()?))
}

fn decode_edge(cur: &mut BinaryCursor<'_>) -> io::Result<(String, i64, i64)> {
    Ok((cur.take_utf8()?, cur.take_i64()?, cur.take_i64()?))
}

fn decode_incidence(cur: &mut BinaryCursor<'_>) -> io::Result<(String, String, i64)> {
    Ok((cur.take_utf8()?, cur.take_utf8()?, cur.take_i64()?))
}

pub(super) fn sha256_bytes(data: &[u8]) -> [u8; SHA256_BYTES] {
    let mut out = [ZERO_BYTE; SHA256_BYTES];
    out.copy_from_slice(&Sha256::digest(data));
    out
}

pub(super) fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * HEX_CHARS_PER_BYTE);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

pub(super) fn invalid_data(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn unexpected_eof(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, msg.into())
}

struct BinaryCursor<'a> {
    raw: &'a [u8],
    pos: usize,
}

impl BinaryCursor<'_> {
    fn take_u64(&mut self) -> io::Result<u64> {
        let val = u64::from_le_bytes(read_le_arr::<U64_BYTES>(self.raw, self.pos)?);
        self.pos += U64_BYTES;
        Ok(val)
    }
    fn take_i64(&mut self) -> io::Result<i64> {
        Ok(i64::from_le_bytes(self.take_u64()?.to_le_bytes()))
    }
    fn take_bytes(&mut self) -> io::Result<Vec<u8>> {
        let len = u32::from_le_bytes(read_le_arr::<U32_BYTES>(self.raw, self.pos)?) as usize;
        self.pos += U32_BYTES;
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| invalid_data("length overflow"))?;
        let slice = self
            .raw
            .get(self.pos..end)
            .ok_or_else(|| unexpected_eof("truncated bytes"))?;
        self.pos = end;
        Ok(slice.to_vec())
    }
    fn take_utf8(&mut self) -> io::Result<String> {
        String::from_utf8(self.take_bytes()?).map_err(|_| invalid_data("non-UTF8 identifier"))
    }
    fn take_section<T, F>(&mut self, min_item_bytes: usize, mut read_item: F) -> io::Result<Vec<T>>
    where
        F: FnMut(&mut Self) -> io::Result<T>,
    {
        let raw_count = self.take_u64()?;
        let count = usize::try_from(raw_count)
            .map_err(|_| invalid_data("snapshot section count exceeds platform capacity"))?;
        let remaining = self.raw.len().saturating_sub(self.pos);
        let max_by_bytes = remaining / min_item_bytes.max(1);
        if count > MAX_SECTION_ITEMS || count > max_by_bytes {
            return Err(invalid_data(
                "snapshot section count exceeds remaining payload or maximum limit",
            ));
        }
        let mut items = Vec::with_capacity(count);
        for _ in ZERO_OFFSET..count {
            items.push(read_item(self)?);
        }
        Ok(items)
    }
}

fn write_len_bytes(out: &mut Vec<u8>, bytes: &[u8]) -> io::Result<()> {
    let len = u32::try_from(bytes.len()).map_err(|_| invalid_data("record exceeds u32::MAX"))?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn read_le_arr<const N: usize>(buf: &[u8], off: usize) -> io::Result<[u8; N]> {
    buf.get(off..off + N)
        .ok_or_else(|| unexpected_eof("truncated integer"))?
        .try_into()
        .map_err(|_| invalid_data("invalid integer slice"))
}
