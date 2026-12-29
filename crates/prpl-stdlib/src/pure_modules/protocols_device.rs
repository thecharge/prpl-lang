//! Pure-Rust deterministic device & storage protocols (`Task 19.6`):
//! `std/hid`, `std/usb`, `std/sdio`, and `std/ram`.

use crate::crypto::{from_hex, to_hex};
use crate::encoding::crc32;
use prpl_diag::stdlib as diag;

fn decode_hex_bytes(hex: &str) -> Result<Vec<u8>, &'static str> {
    if hex.is_empty() {
        return Ok(Vec::new());
    }
    from_hex(hex).ok_or(diag::PROTO_INVALID_HEX)
}

/// Decoded HID report frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidReport {
    /// 8-bit HID report identifier.
    pub report_id: i64,
    /// Lowercase hex-encoded payload bytes.
    pub payload_hex: String,
    /// XOR checksum byte.
    pub checksum: i64,
    /// True when checksum matches.
    pub valid: bool,
}

/// Parsed summary of a USB HID report descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidDescriptor {
    /// First Global Usage Page item.
    pub usage_page: i64,
    /// First Local Usage item.
    pub usage: i64,
    /// Last Global Report Size item (bits).
    pub report_size: i64,
    /// Last Global Report Count item.
    pub report_count: i64,
    /// Total parsed HID descriptor items.
    pub item_count: i64,
}

fn xor_bytes(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc ^ b)
}

/// Compute XOR checksum over hex-encoded HID bytes.
pub fn hid_checksum(frame_hex: &str) -> Result<i64, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    Ok(i64::from(xor_bytes(&bytes)))
}

/// Encode a deterministic HID report frame `[report_id][payload...][xor_checksum]`.
pub fn hid_encode_report(report_id: i64, payload_hex: &str) -> Result<String, &'static str> {
    let rid = u8::try_from(report_id).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let payload = decode_hex_bytes(payload_hex)?;
    let mut frame = Vec::with_capacity(payload.len() + 2);
    frame.push(rid);
    frame.extend_from_slice(&payload);
    let csum = xor_bytes(&frame);
    frame.push(csum);
    Ok(to_hex(&frame))
}

/// Decode and verify a HID report frame.
pub fn hid_decode_report(frame_hex: &str) -> Result<HidReport, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() < 2 {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    let body = &bytes[..bytes.len() - 1];
    let got = bytes[bytes.len() - 1];
    let want = xor_bytes(body);
    if got != want {
        return Err(diag::PROTO_CHECKSUM_MISMATCH);
    }
    Ok(HidReport {
        report_id: i64::from(bytes[0]),
        payload_hex: to_hex(&bytes[1..bytes.len() - 1]),
        checksum: i64::from(got),
        valid: true,
    })
}

fn read_le_uint(slice: &[u8]) -> i64 {
    let mut val = 0i64;
    for (idx, &b) in slice.iter().enumerate() {
        val |= i64::from(b) << (idx * 8);
    }
    val
}

fn hid_apply_short_item(
    out: &mut HidDescriptor,
    seen_up: &mut bool,
    seen_u: &mut bool,
    hdr: u8,
    val: i64,
) {
    let b_type = (hdr >> 2) & 0x03;
    let b_tag = (hdr >> 4) & 0x0F;
    if b_type == 1 && b_tag == 0 && !*seen_up {
        out.usage_page = val;
        *seen_up = true;
    } else if b_type == 2 && b_tag == 0 && !*seen_u {
        out.usage = val;
        *seen_u = true;
    } else if b_type == 1 && b_tag == 7 {
        out.report_size = val;
    } else if b_type == 1 && b_tag == 9 {
        out.report_count = val;
    }
}

fn hid_skip_long_item(bytes: &[u8], i: &mut usize) -> Result<(), &'static str> {
    if *i + 1 >= bytes.len() {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    let dlen = usize::from(bytes[*i]);
    *i += 2;
    if *i + dlen > bytes.len() {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    *i += dlen;
    Ok(())
}

/// Parse short items in a USB HID Report Descriptor.
pub fn hid_parse_descriptor(desc_hex: &str) -> Result<HidDescriptor, &'static str> {
    let bytes = decode_hex_bytes(desc_hex)?;
    if bytes.is_empty() {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    let mut out = HidDescriptor {
        usage_page: 0,
        usage: 0,
        report_size: 0,
        report_count: 0,
        item_count: 0,
    };
    let (mut seen_up, mut seen_u, mut i) = (false, false, 0usize);
    while i < bytes.len() {
        let hdr = bytes[i];
        i += 1;
        if hdr == 0xFE {
            hid_skip_long_item(&bytes, &mut i)?;
            out.item_count += 1;
            continue;
        }
        let dlen = if (hdr & 0x03) == 3 {
            4
        } else {
            usize::from(hdr & 0x03)
        };
        if i + dlen > bytes.len() {
            return Err(diag::PROTO_TRUNCATED_FRAME);
        }
        let val = read_le_uint(&bytes[i..i + dlen]);
        hid_apply_short_item(&mut out, &mut seen_up, &mut seen_u, hdr, val);
        i += dlen;
        out.item_count += 1;
    }
    Ok(out)
}

/// Decoded USB 2.0 8-byte Setup Packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbSetupPacket {
    /// Request type bitmask.
    pub bm_request_type: i64,
    /// Specific request code.
    pub b_request: i64,
    /// 16-bit value field.
    pub w_value: i64,
    /// 16-bit index field.
    pub w_index: i64,
    /// 16-bit data-stage length.
    pub w_length: i64,
}

/// Encode a USB 2.0 8-byte Setup Packet (little-endian 16-bit fields).
pub fn usb_encode_setup(
    bm_request_type: i64,
    b_request: i64,
    w_value: i64,
    w_index: i64,
    w_length: i64,
) -> Result<String, &'static str> {
    let rt = u8::try_from(bm_request_type).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let req = u8::try_from(b_request).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let val = u16::try_from(w_value).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let idx = u16::try_from(w_index).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let len = u16::try_from(w_length).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let mut pkt = [0u8; 8];
    pkt[0] = rt;
    pkt[1] = req;
    pkt[2..4].copy_from_slice(&val.to_le_bytes());
    pkt[4..6].copy_from_slice(&idx.to_le_bytes());
    pkt[6..8].copy_from_slice(&len.to_le_bytes());
    Ok(to_hex(&pkt))
}

/// Decode a USB 2.0 8-byte Setup Packet.
pub fn usb_decode_setup(frame_hex: &str) -> Result<UsbSetupPacket, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() != 8 {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    Ok(UsbSetupPacket {
        bm_request_type: i64::from(bytes[0]),
        b_request: i64::from(bytes[1]),
        w_value: i64::from(u16::from_le_bytes([bytes[2], bytes[3]])),
        w_index: i64::from(u16::from_le_bytes([bytes[4], bytes[5]])),
        w_length: i64::from(u16::from_le_bytes([bytes[6], bytes[7]])),
    })
}

/// Compute USB 2.0 token CRC-5 over an 11-bit value (`0..=0x7FF`).
pub fn usb_crc5(value: i64) -> Result<i64, &'static str> {
    if !(0..=0x7FF).contains(&value) {
        return Err(diag::PROTO_RANGE_ERROR);
    }
    let mut crc = 0x1Fu8;
    let mut v = u16::try_from(value).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    for _ in 0..11 {
        let bit = ((v & 1) as u8) ^ (crc & 1);
        crc >>= 1;
        if bit != 0 {
            crc ^= 0x14;
        }
        v >>= 1;
    }
    Ok(i64::from((!crc) & 0x1F))
}

/// Compute USB 2.0 data CRC-16 over hex-encoded payload bytes.
pub fn usb_crc16(payload_hex: &str) -> Result<i64, &'static str> {
    let bytes = decode_hex_bytes(payload_hex)?;
    let mut crc = 0xFFFFu16;
    for &b in &bytes {
        crc ^= u16::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    Ok(i64::from(!crc))
}

/// Decoded 48-bit SD/SDIO command frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SdioCommand {
    /// 6-bit command index (`0..=63`).
    pub cmd_index: i64,
    /// 32-bit command argument.
    pub arg: i64,
    /// 7-bit CRC-7 value.
    pub crc7: i64,
    /// True when framing bits and CRC-7 match.
    pub valid: bool,
}

fn sdio_crc7_raw(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in bytes {
        for shift in (0..8).rev() {
            let bit = ((b >> shift) ^ (crc >> 6)) & 1;
            crc = (crc << 1) & 0x7F;
            if bit != 0 {
                crc ^= 0x09;
            }
        }
    }
    crc & 0x7F
}

/// Compute SD/SDIO 7-bit CRC over hex-encoded bytes.
pub fn sdio_crc7(frame_hex: &str) -> Result<i64, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    Ok(i64::from(sdio_crc7_raw(&bytes)))
}

/// Encode a 48-bit SD/SDIO command frame `[0x40|cmd][arg:4 BE][(crc7<<1)|1]`.
pub fn sdio_encode_cmd(cmd_index: i64, arg: i64) -> Result<String, &'static str> {
    if !(0..=63).contains(&cmd_index) {
        return Err(diag::PROTO_RANGE_ERROR);
    }
    let cmd_u8 = u8::try_from(cmd_index).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let arg_u32 = u32::try_from(arg).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let mut frame = [0u8; 6];
    frame[0] = 0x40 | cmd_u8;
    frame[1..5].copy_from_slice(&arg_u32.to_be_bytes());
    frame[5] = (sdio_crc7_raw(&frame[..5]) << 1) | 1;
    Ok(to_hex(&frame))
}

/// Decode and validate a 48-bit SD/SDIO command frame.
pub fn sdio_decode_cmd(frame_hex: &str) -> Result<SdioCommand, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() != 6 || (bytes[0] & 0xC0) != 0x40 || (bytes[5] & 1) != 1 {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    let want = sdio_crc7_raw(&bytes[..5]);
    let got = bytes[5] >> 1;
    if got != want {
        return Err(diag::PROTO_CHECKSUM_MISMATCH);
    }
    let arg = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    Ok(SdioCommand {
        cmd_index: i64::from(bytes[0] & 0x3F),
        arg: i64::from(arg),
        crc7: i64::from(got),
        valid: true,
    })
}

/// Compute SD/SDIO CRC-16-CCITT (poly `0x1021`, init `0x0000`) over hex-encoded block bytes.
pub fn sdio_block_crc16(block_hex: &str) -> Result<i64, &'static str> {
    let bytes = decode_hex_bytes(block_hex)?;
    let mut crc = 0u16;
    for &b in &bytes {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    Ok(i64::from(crc))
}

/// Computed DMA-aligned pool layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamPoolLayout {
    /// Aligned stride per block in bytes.
    pub stride: i64,
    /// Number of blocks in the pool.
    pub count: i64,
    /// Total aligned byte size (`stride * count`).
    pub total_bytes: i64,
    /// Verified power-of-two alignment in bytes.
    pub align: i64,
    /// Padding bytes per block (`stride - block_size`).
    pub waste_per_block: i64,
}

/// Align `size` upward to a power-of-two `align` boundary.
pub fn ram_align_up(size: i64, align: i64) -> Result<i64, &'static str> {
    if size < 0 {
        return Err(diag::PROTO_RANGE_ERROR);
    }
    if align <= 0 || (align & (align - 1)) != 0 {
        return Err(diag::RAM_INVALID_ALIGN);
    }
    let mask = align - 1;
    let sum = size.checked_add(mask).ok_or(diag::RAM_LAYOUT_OVERFLOW)?;
    Ok(sum & !mask)
}

/// Compute a DMA-aligned fixed-block pool layout.
pub fn ram_pool_layout(
    block_size: i64,
    count: i64,
    align: i64,
) -> Result<RamPoolLayout, &'static str> {
    if block_size <= 0 || count < 0 {
        return Err(diag::PROTO_RANGE_ERROR);
    }
    let stride = ram_align_up(block_size, align)?;
    let total_bytes = stride.checked_mul(count).ok_or(diag::RAM_LAYOUT_OVERFLOW)?;
    Ok(RamPoolLayout {
        stride,
        count,
        total_bytes,
        align,
        waste_per_block: stride - block_size,
    })
}

/// Compute IEEE CRC-32 DMA checksum over hex-encoded bytes.
pub fn ram_dma_checksum(payload_hex: &str) -> Result<i64, &'static str> {
    let bytes = decode_hex_bytes(payload_hex)?;
    Ok(i64::from(crc32(&bytes)))
}
