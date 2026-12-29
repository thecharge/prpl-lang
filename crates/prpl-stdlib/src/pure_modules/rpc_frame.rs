//! Pure-Rust zero-copy binary RPC framing & W3C Trace Context (`Task 19.9`, `std/rpc`).
//!
//! Wire format:
//! `[magic:4 ("PRPC")][flags:1][req_id:8 BE][method_len:2 BE][tp_len:2 BE][payload_len:4 BE]`
//! `[method][traceparent][payload][crc32:4 BE]`

use crate::crypto::{from_hex, to_hex};
use crate::encoding::crc32;
use prpl_diag::stdlib as diag;

const RPC_MAGIC: [u8; 4] = *b"PRPC";
const RPC_HEADER_LEN: usize = 21;
const RPC_TRAILER_LEN: usize = 4;

/// Decoded binary RPC frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcFrame {
    /// 64-bit request identifier.
    pub req_id: i64,
    /// 8-bit frame flags.
    pub flags: i64,
    /// UTF-8 RPC method name.
    pub method: String,
    /// W3C `traceparent` header (empty if absent).
    pub traceparent: String,
    /// Lowercase hex-encoded payload bytes.
    pub payload_hex: String,
    /// Verified IEEE CRC-32 checksum.
    pub crc32: i64,
}

fn is_nonzero_hex(s: &str, expected_len: usize) -> bool {
    if s.len() != expected_len {
        return false;
    }
    let mut any_nonzero = false;
    for b in s.bytes() {
        if !b.is_ascii_hexdigit() {
            return false;
        }
        if b != b'0' {
            any_nonzero = true;
        }
    }
    any_nonzero
}

/// Build a canonical W3C Trace Context `traceparent` string (`00-<32hex>-<16hex>-01`).
pub fn rpc_new_traceparent(trace_id_hex: &str, span_id_hex: &str) -> Result<String, &'static str> {
    if !is_nonzero_hex(trace_id_hex, 32) || !is_nonzero_hex(span_id_hex, 16) {
        return Err(diag::RPC_INVALID_TRACEPARENT);
    }
    Ok(format!(
        "00-{}-{}-01",
        trace_id_hex.to_ascii_lowercase(),
        span_id_hex.to_ascii_lowercase()
    ))
}

/// Validate a W3C Trace Context `traceparent` string (`00-<32hex>-<16hex>-<2hex>`).
pub fn rpc_validate_traceparent(tp: &str) -> bool {
    let b = tp.as_bytes();
    if b.len() != 55 || &b[0..3] != b"00-" || b[35] != b'-' || b[52] != b'-' {
        return false;
    }
    is_nonzero_hex(&tp[3..35], 32)
        && is_nonzero_hex(&tp[36..52], 16)
        && b[53].is_ascii_hexdigit()
        && b[54].is_ascii_hexdigit()
}

/// Encode a binary `std/rpc` frame with trailing IEEE CRC-32 integrity check.
pub fn rpc_encode_frame(
    req_id: i64,
    method: &str,
    traceparent: &str,
    payload_hex: &str,
) -> Result<String, &'static str> {
    if req_id < 0 || method.is_empty() {
        return Err(diag::RPC_INVALID_FRAME);
    }
    if !traceparent.is_empty() && !rpc_validate_traceparent(traceparent) {
        return Err(diag::RPC_INVALID_TRACEPARENT);
    }
    let mlen = u16::try_from(method.len()).map_err(|_| diag::RPC_INVALID_FRAME)?;
    let tlen = u16::try_from(traceparent.len()).map_err(|_| diag::RPC_INVALID_FRAME)?;
    let payload = if payload_hex.is_empty() {
        Vec::new()
    } else {
        from_hex(payload_hex).ok_or(diag::PROTO_INVALID_HEX)?
    };
    let plen = u32::try_from(payload.len()).map_err(|_| diag::RPC_INVALID_FRAME)?;

    let mut out = Vec::with_capacity(
        RPC_HEADER_LEN + method.len() + traceparent.len() + payload.len() + RPC_TRAILER_LEN,
    );
    let req_u64 = u64::try_from(req_id).map_err(|_| diag::RPC_INVALID_FRAME)?;
    out.extend_from_slice(&RPC_MAGIC);
    out.push(0x00);
    out.extend_from_slice(&req_u64.to_be_bytes());
    out.extend_from_slice(&mlen.to_be_bytes());
    out.extend_from_slice(&tlen.to_be_bytes());
    out.extend_from_slice(&plen.to_be_bytes());
    out.extend_from_slice(method.as_bytes());
    out.extend_from_slice(traceparent.as_bytes());
    out.extend_from_slice(&payload);
    let checksum = crc32(&out);
    out.extend_from_slice(&checksum.to_be_bytes());
    Ok(to_hex(&out))
}

/// Decode and verify a binary `std/rpc` frame.
pub fn rpc_decode_frame(frame_hex: &str) -> Result<RpcFrame, &'static str> {
    let bytes = from_hex(frame_hex).ok_or(diag::PROTO_INVALID_HEX)?;
    if bytes.len() < RPC_HEADER_LEN + RPC_TRAILER_LEN || bytes[0..4] != RPC_MAGIC {
        return Err(diag::RPC_INVALID_FRAME);
    }
    let flags = i64::from(bytes[4]);
    let req_u64 = u64::from_be_bytes([
        bytes[5], bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11], bytes[12],
    ]);
    let req_id = i64::try_from(req_u64).map_err(|_| diag::RPC_INVALID_FRAME)?;
    let mlen = usize::from(u16::from_be_bytes([bytes[13], bytes[14]]));
    let tlen = usize::from(u16::from_be_bytes([bytes[15], bytes[16]]));
    let plen = u32::from_be_bytes([bytes[17], bytes[18], bytes[19], bytes[20]]) as usize;
    let total = RPC_HEADER_LEN
        .checked_add(mlen)
        .and_then(|v| v.checked_add(tlen))
        .and_then(|v| v.checked_add(plen))
        .and_then(|v| v.checked_add(RPC_TRAILER_LEN))
        .ok_or(diag::RPC_INVALID_FRAME)?;
    if total != bytes.len() {
        return Err(diag::RPC_INVALID_FRAME);
    }
    let body_end = bytes.len() - RPC_TRAILER_LEN;
    let got_crc = u32::from_be_bytes([
        bytes[body_end],
        bytes[body_end + 1],
        bytes[body_end + 2],
        bytes[body_end + 3],
    ]);
    if crc32(&bytes[..body_end]) != got_crc {
        return Err(diag::PROTO_CHECKSUM_MISMATCH);
    }
    let m_end = RPC_HEADER_LEN + mlen;
    let t_end = m_end + tlen;
    let method = String::from_utf8(bytes[RPC_HEADER_LEN..m_end].to_vec())
        .map_err(|_| diag::RPC_INVALID_FRAME)?;
    let traceparent =
        String::from_utf8(bytes[m_end..t_end].to_vec()).map_err(|_| diag::RPC_INVALID_FRAME)?;
    if !traceparent.is_empty() && !rpc_validate_traceparent(&traceparent) {
        return Err(diag::RPC_INVALID_TRACEPARENT);
    }
    Ok(RpcFrame {
        req_id,
        flags,
        method,
        traceparent,
        payload_hex: to_hex(&bytes[t_end..body_end]),
        crc32: i64::from(got_crc),
    })
}
