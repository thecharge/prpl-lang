//! Pure-Rust deterministic wireless & network protocols (`Task 19.7`):
//! `std/ble`, `std/wifi`, `std/mqtt`, `std/coap`, `std/quic`, and `std/grpc`.

use crate::crypto::{from_hex, to_hex};
use prpl_diag::stdlib as diag;

fn decode_hex_bytes(hex: &str) -> Result<Vec<u8>, &'static str> {
    if hex.is_empty() {
        return Ok(Vec::new());
    }
    from_hex(hex).ok_or(diag::PROTO_INVALID_HEX)
}

/// Decoded BLE GAP Advertising Data frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleAdvPacket {
    /// Complete/shortened local name.
    pub name: String,
    /// 16-bit or 128-bit service UUID in lowercase hex.
    pub service_uuid_hex: String,
    /// Advertising flags byte.
    pub flags: i64,
    /// Number of LTV structures parsed.
    pub ad_count: i64,
}

/// Encode BLE GAP Advertising Data LTV structures.
pub fn ble_encode_adv(
    name: &str,
    service_uuid_hex: &str,
    flags: i64,
) -> Result<String, &'static str> {
    let fl = u8::try_from(flags).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let mut out = vec![2u8, 0x01, fl];
    if !service_uuid_hex.is_empty() {
        let uuid = decode_hex_bytes(service_uuid_hex)?;
        let ad_type = match uuid.len() {
            2 => 0x03u8,
            16 => 0x07u8,
            _ => return Err(diag::BLE_INVALID_UUID_LEN),
        };
        let ad_len = u8::try_from(uuid.len() + 1).map_err(|_| diag::PROTO_RANGE_ERROR)?;
        out.push(ad_len);
        out.push(ad_type);
        out.extend_from_slice(&uuid);
    }
    if !name.is_empty() {
        if name.len() > 250 {
            return Err(diag::PROTO_RANGE_ERROR);
        }
        let name_len = u8::try_from(name.len() + 1).map_err(|_| diag::PROTO_RANGE_ERROR)?;
        out.push(name_len);
        out.push(0x09);
        out.extend_from_slice(name.as_bytes());
    }
    Ok(to_hex(&out))
}

/// Decode BLE GAP Advertising Data LTV structures.
pub fn ble_decode_adv(frame_hex: &str) -> Result<BleAdvPacket, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.is_empty() {
        return Err(diag::PROTO_TRUNCATED_FRAME);
    }
    let mut pkt = BleAdvPacket {
        name: String::new(),
        service_uuid_hex: String::new(),
        flags: 0,
        ad_count: 0,
    };
    let mut i = 0usize;
    while i < bytes.len() {
        let len = usize::from(bytes[i]);
        i += 1;
        if len == 0 || i + len > bytes.len() {
            return Err(diag::PROTO_TRUNCATED_FRAME);
        }
        let ad_type = bytes[i];
        let val = &bytes[i + 1..i + len];
        if ad_type == 0x01 && !val.is_empty() {
            pkt.flags = i64::from(val[0]);
        } else if matches!(ad_type, 0x03 | 0x07) {
            pkt.service_uuid_hex = to_hex(val);
        } else if matches!(ad_type, 0x08 | 0x09) {
            pkt.name = String::from_utf8(val.to_vec()).map_err(|_| diag::PROTO_TRUNCATED_FRAME)?;
        }
        i += len;
        pkt.ad_count += 1;
    }
    Ok(pkt)
}

#[allow(clippy::many_single_char_names)]
fn sha1_compress(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 80];
    for (i, slot) in w.iter_mut().take(16).enumerate() {
        let o = i * 4;
        *slot = u32::from_be_bytes([block[o], block[o + 1], block[o + 2], block[o + 3]]);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, &wi) in w.iter().enumerate() {
        let (f, k) = match i {
            0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
            20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
            _ => (b ^ c ^ d, 0xCA62_C1D6u32),
        };
        let temp = a
            .rotate_left(5)
            .wrapping_add(f)
            .wrapping_add(e)
            .wrapping_add(k)
            .wrapping_add(wi);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = temp;
    }
    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
}

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut state = [
        0x6745_2301u32,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut blk = [0u8; 64];
        blk.copy_from_slice(chunk);
        sha1_compress(&mut state, &blk);
    }
    let mut out = [0u8; 20];
    for (i, &word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k_pad = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1_bytes(key);
        k_pad[..20].copy_from_slice(&hashed);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    for &b in &k_pad {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha1_bytes(&inner);
    let mut outer = [0u8; 84];
    for (i, &b) in k_pad.iter().enumerate() {
        outer[i] = b ^ 0x5C;
    }
    outer[64..84].copy_from_slice(&inner_hash);
    sha1_bytes(&outer)
}

/// Validate an IEEE 802.11 Wi-Fi SSID (`1..=32` non-NUL UTF-8 bytes).
pub fn wifi_validate_ssid(ssid: &str) -> bool {
    let bytes = ssid.as_bytes();
    !bytes.is_empty() && bytes.len() <= 32 && !bytes.contains(&0)
}

/// Derive a 256-bit IEEE 802.11i WPA2-PSK Pairwise Master Key (PBKDF2-HMAC-SHA1, 4096 iters).
pub fn wifi_wpa2_pmk_hex(passphrase: &str, ssid: &str) -> Result<String, &'static str> {
    if !wifi_validate_ssid(ssid) {
        return Err(diag::WIFI_INVALID_SSID);
    }
    if !(8..=63).contains(&passphrase.len()) {
        return Err(diag::WIFI_INVALID_PASSPHRASE);
    }
    let pass = passphrase.as_bytes();
    let salt = ssid.as_bytes();
    let mut dk = [0u8; 32];
    for block_idx in 1u32..=2 {
        let mut msg = Vec::with_capacity(salt.len() + 4);
        msg.extend_from_slice(salt);
        msg.extend_from_slice(&block_idx.to_be_bytes());
        let mut u = hmac_sha1(pass, &msg);
        let mut t = u;
        for _ in 1..4096 {
            u = hmac_sha1(pass, &u);
            for (dst, &src) in t.iter_mut().zip(u.iter()) {
                *dst ^= src;
            }
        }
        let start = ((block_idx - 1) as usize) * 20;
        let take = (32 - start).min(20);
        dk[start..start + take].copy_from_slice(&t[..take]);
    }
    Ok(to_hex(&dk))
}

fn mqtt_push_varint(out: &mut Vec<u8>, mut n: usize) -> Result<(), &'static str> {
    if n > 268_435_455 {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    loop {
        let mut byte = u8::try_from(n % 128).unwrap_or(0);
        n /= 128;
        if n > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if n == 0 {
            break;
        }
    }
    Ok(())
}

fn mqtt_read_varint(bytes: &[u8], start: usize) -> Result<(usize, usize), &'static str> {
    let mut mult = 1usize;
    let mut val = 0usize;
    let mut pos = start;
    for _ in 0..4 {
        if pos >= bytes.len() {
            return Err(diag::MQTT_INVALID_PACKET);
        }
        let b = bytes[pos];
        pos += 1;
        val += usize::from(b & 0x7F) * mult;
        if (b & 0x80) == 0 {
            return Ok((val, pos));
        }
        mult *= 128;
    }
    Err(diag::MQTT_INVALID_PACKET)
}

/// Decoded MQTT PUBLISH packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqttPublish {
    /// UTF-8 topic name.
    pub topic: String,
    /// UTF-8 payload string.
    pub payload: String,
    /// `QoS` level (`0`, `1`, or `2`).
    pub qos: i64,
    /// Packet identifier (0 when `qos == 0`).
    pub packet_id: i64,
}

/// Encode an MQTT 3.1.1 CONNECT packet.
pub fn mqtt_encode_connect(client_id: &str, keep_alive: i64) -> Result<String, &'static str> {
    let ka = u16::try_from(keep_alive).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let cid_len = u16::try_from(client_id.len()).map_err(|_| diag::PROTO_RANGE_ERROR)?;
    let mut body = Vec::with_capacity(12 + client_id.len());
    body.extend_from_slice(&[0x00, 0x04, b'M', b'Q', b'T', b'T', 0x04, 0x02]);
    body.extend_from_slice(&ka.to_be_bytes());
    body.extend_from_slice(&cid_len.to_be_bytes());
    body.extend_from_slice(client_id.as_bytes());
    let mut out = vec![0x10u8];
    mqtt_push_varint(&mut out, body.len())?;
    out.extend_from_slice(&body);
    Ok(to_hex(&out))
}

/// Encode an MQTT 3.1.1 PUBLISH packet.
pub fn mqtt_encode_publish(topic: &str, payload: &str, qos: i64) -> Result<String, &'static str> {
    if !(0..=2).contains(&qos) || topic.is_empty() {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    let tlen = u16::try_from(topic.len()).map_err(|_| diag::MQTT_INVALID_PACKET)?;
    let mut body = Vec::with_capacity(2 + topic.len() + 2 + payload.len());
    body.extend_from_slice(&tlen.to_be_bytes());
    body.extend_from_slice(topic.as_bytes());
    if qos > 0 {
        body.extend_from_slice(&1u16.to_be_bytes());
    }
    body.extend_from_slice(payload.as_bytes());
    let qos_u8 = u8::try_from(qos).map_err(|_| diag::MQTT_INVALID_PACKET)?;
    let mut out = vec![0x30u8 | (qos_u8 << 1)];
    mqtt_push_varint(&mut out, body.len())?;
    out.extend_from_slice(&body);
    Ok(to_hex(&out))
}

/// Decode an MQTT 3.1.1 PUBLISH packet.
pub fn mqtt_decode_publish(frame_hex: &str) -> Result<MqttPublish, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() < 4 || (bytes[0] & 0xF0) != 0x30 {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    let qos = i64::from((bytes[0] >> 1) & 0x03);
    if qos > 2 {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    let (rem_len, mut pos) = mqtt_read_varint(&bytes, 1)?;
    if pos + rem_len != bytes.len() || pos + 2 > bytes.len() {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    let tlen = usize::from(u16::from_be_bytes([bytes[pos], bytes[pos + 1]]));
    pos += 2;
    if pos + tlen > bytes.len() {
        return Err(diag::MQTT_INVALID_PACKET);
    }
    let topic = String::from_utf8(bytes[pos..pos + tlen].to_vec())
        .map_err(|_| diag::MQTT_INVALID_PACKET)?;
    pos += tlen;
    let packet_id = if qos > 0 {
        if pos + 2 > bytes.len() {
            return Err(diag::MQTT_INVALID_PACKET);
        }
        let pid = i64::from(u16::from_be_bytes([bytes[pos], bytes[pos + 1]]));
        pos += 2;
        pid
    } else {
        0
    };
    let payload =
        String::from_utf8(bytes[pos..].to_vec()).map_err(|_| diag::MQTT_INVALID_PACKET)?;
    Ok(MqttPublish {
        topic,
        payload,
        qos,
        packet_id,
    })
}

/// Decoded RFC 7252 CoAP packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoapPacket {
    /// Message type (`0`=CON, `1`=NON, `2`=ACK, `3`=RST).
    pub msg_type: i64,
    /// CoAP code byte (e.g. `1`=GET, `2`=POST, `69`=2.05 Content).
    pub code: i64,
    /// 16-bit Message ID.
    pub msg_id: i64,
    /// Reconstructed URI-Path joined with `'/'`.
    pub path: String,
    /// UTF-8 payload after `0xFF` marker.
    pub payload: String,
}

fn coap_encode_nibble(v: usize, ext: &mut Vec<u8>) -> Result<u8, &'static str> {
    if v < 13 {
        u8::try_from(v).map_err(|_| diag::COAP_INVALID_PACKET)
    } else if v < 269 {
        ext.push(u8::try_from(v - 13).map_err(|_| diag::COAP_INVALID_PACKET)?);
        Ok(13)
    } else if v < 65_805 {
        let ext_u16 = u16::try_from(v - 269).map_err(|_| diag::COAP_INVALID_PACKET)?;
        ext.extend_from_slice(&ext_u16.to_be_bytes());
        Ok(14)
    } else {
        Err(diag::COAP_INVALID_PACKET)
    }
}

fn coap_decode_nibble(nibble: u8, bytes: &[u8], pos: &mut usize) -> Result<usize, &'static str> {
    match nibble {
        0..=12 => Ok(usize::from(nibble)),
        13 => {
            if *pos >= bytes.len() {
                return Err(diag::COAP_INVALID_PACKET);
            }
            let v = usize::from(bytes[*pos]) + 13;
            *pos += 1;
            Ok(v)
        }
        14 => {
            if *pos + 2 > bytes.len() {
                return Err(diag::COAP_INVALID_PACKET);
            }
            let v = usize::from(u16::from_be_bytes([bytes[*pos], bytes[*pos + 1]])) + 269;
            *pos += 2;
            Ok(v)
        }
        _ => Err(diag::COAP_INVALID_PACKET),
    }
}

/// Encode an RFC 7252 CoAP packet with delta-encoded `Uri-Path` options and `0xFF` payload marker.
pub fn coap_encode_packet(
    msg_type: i64,
    code: i64,
    msg_id: i64,
    path: &str,
    payload: &str,
) -> Result<String, &'static str> {
    if !(0..=3).contains(&msg_type) {
        return Err(diag::COAP_INVALID_PACKET);
    }
    let msg_type_u8 = u8::try_from(msg_type).map_err(|_| diag::COAP_INVALID_PACKET)?;
    let code_u8 = u8::try_from(code).map_err(|_| diag::COAP_INVALID_PACKET)?;
    let mid_u16 = u16::try_from(msg_id).map_err(|_| diag::COAP_INVALID_PACKET)?;
    let mut out = vec![0x40u8 | (msg_type_u8 << 4), code_u8];
    out.extend_from_slice(&mid_u16.to_be_bytes());
    let mut prev_opt = 0usize;
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        let delta = 11usize - prev_opt;
        prev_opt = 11;
        let mut ext = Vec::new();
        let dn = coap_encode_nibble(delta, &mut ext)?;
        let ln = coap_encode_nibble(seg.len(), &mut ext)?;
        out.push((dn << 4) | ln);
        out.extend_from_slice(&ext);
        out.extend_from_slice(seg.as_bytes());
    }
    if !payload.is_empty() {
        out.push(0xFF);
        out.extend_from_slice(payload.as_bytes());
    }
    Ok(to_hex(&out))
}

/// Decode an RFC 7252 CoAP packet.
pub fn coap_decode_packet(frame_hex: &str) -> Result<CoapPacket, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() < 4 || (bytes[0] >> 6) != 1 {
        return Err(diag::COAP_INVALID_PACKET);
    }
    let msg_type = i64::from((bytes[0] >> 4) & 0x03);
    let tkl = usize::from(bytes[0] & 0x0F);
    if tkl > 8 || 4 + tkl > bytes.len() {
        return Err(diag::COAP_INVALID_PACKET);
    }
    let code = i64::from(bytes[1]);
    let msg_id = i64::from(u16::from_be_bytes([bytes[2], bytes[3]]));
    let mut pos = 4 + tkl;
    let mut cur_opt = 0usize;
    let mut segs = Vec::new();
    let mut payload = String::new();
    while pos < bytes.len() {
        if bytes[pos] == 0xFF {
            pos += 1;
            payload =
                String::from_utf8(bytes[pos..].to_vec()).map_err(|_| diag::COAP_INVALID_PACKET)?;
            break;
        }
        let hdr = bytes[pos];
        pos += 1;
        let delta = coap_decode_nibble(hdr >> 4, &bytes, &mut pos)?;
        let olen = coap_decode_nibble(hdr & 0x0F, &bytes, &mut pos)?;
        if pos + olen > bytes.len() {
            return Err(diag::COAP_INVALID_PACKET);
        }
        cur_opt += delta;
        if cur_opt == 11 {
            let seg = String::from_utf8(bytes[pos..pos + olen].to_vec())
                .map_err(|_| diag::COAP_INVALID_PACKET)?;
            segs.push(seg);
        }
        pos += olen;
    }
    Ok(CoapPacket {
        msg_type,
        code,
        msg_id,
        path: segs.join("/"),
        payload,
    })
}

/// Decoded RFC 9000 QUIC variable-length integer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuicVarint {
    /// Decoded unsigned integer value.
    pub value: i64,
    /// Number of bytes consumed (`1`, `2`, `4`, or `8`).
    pub bytes_read: i64,
}

/// Encode an RFC 9000 QUIC variable-length integer (`0..=(1<<62)-1`).
pub fn quic_encode_varint(n: i64) -> Result<String, &'static str> {
    if !(0..=(1i64 << 62) - 1).contains(&n) {
        return Err(diag::QUIC_INVALID_FRAME);
    }
    let v = u64::try_from(n).map_err(|_| diag::QUIC_INVALID_FRAME)?;
    if v <= 63 {
        Ok(to_hex(&[
            u8::try_from(v).map_err(|_| diag::QUIC_INVALID_FRAME)?
        ]))
    } else if v <= 16_383 {
        let v16 = u16::try_from(v).map_err(|_| diag::QUIC_INVALID_FRAME)?;
        Ok(to_hex(&(v16 | 0x4000).to_be_bytes()))
    } else if v <= 1_073_741_823 {
        let v32 = u32::try_from(v).map_err(|_| diag::QUIC_INVALID_FRAME)?;
        Ok(to_hex(&(v32 | 0x8000_0000).to_be_bytes()))
    } else {
        Ok(to_hex(&(v | 0xC000_0000_0000_0000).to_be_bytes()))
    }
}

/// Decode an RFC 9000 QUIC variable-length integer from hex.
pub fn quic_decode_varint(hex: &str) -> Result<QuicVarint, &'static str> {
    let bytes = decode_hex_bytes(hex)?;
    if bytes.is_empty() {
        return Err(diag::QUIC_INVALID_FRAME);
    }
    let len = 1usize << (bytes[0] >> 6);
    if bytes.len() < len {
        return Err(diag::QUIC_INVALID_FRAME);
    }
    let mut val = u64::from(bytes[0] & 0x3F);
    for &b in &bytes[1..len] {
        val = (val << 8) | u64::from(b);
    }
    Ok(QuicVarint {
        value: i64::try_from(val).map_err(|_| diag::QUIC_INVALID_FRAME)?,
        bytes_read: i64::try_from(len).map_err(|_| diag::QUIC_INVALID_FRAME)?,
    })
}

/// Encode an RFC 9000 QUIC Initial long-header prefix (`0xC0 | version | dcid | scid`).
pub fn quic_encode_initial_header(
    version: i64,
    dcid_hex: &str,
    scid_hex: &str,
) -> Result<String, &'static str> {
    let ver = u32::try_from(version).map_err(|_| diag::QUIC_INVALID_FRAME)?;
    let dcid = decode_hex_bytes(dcid_hex)?;
    let scid = decode_hex_bytes(scid_hex)?;
    if dcid.len() > 20 || scid.len() > 20 {
        return Err(diag::QUIC_INVALID_FRAME);
    }
    let mut out = Vec::with_capacity(7 + dcid.len() + scid.len());
    out.push(0xC0);
    out.extend_from_slice(&ver.to_be_bytes());
    out.push(u8::try_from(dcid.len()).map_err(|_| diag::QUIC_INVALID_FRAME)?);
    out.extend_from_slice(&dcid);
    out.push(u8::try_from(scid.len()).map_err(|_| diag::QUIC_INVALID_FRAME)?);
    out.extend_from_slice(&scid);
    Ok(to_hex(&out))
}

/// Decoded gRPC Length-Prefixed-Message frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrpcFrame {
    /// True when the gRPC compression flag is set.
    pub compressed: bool,
    /// Payload byte length.
    pub length: i64,
    /// Lowercase hex-encoded payload bytes.
    pub payload_hex: String,
}

/// Encode a 5-byte gRPC HTTP/2 Length-Prefixed-Message frame.
pub fn grpc_encode_frame(payload_hex: &str, compressed: bool) -> Result<String, &'static str> {
    let payload = decode_hex_bytes(payload_hex)?;
    let plen = u32::try_from(payload.len()).map_err(|_| diag::GRPC_INVALID_FRAME)?;
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(u8::from(compressed));
    out.extend_from_slice(&plen.to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(to_hex(&out))
}

/// Decode a 5-byte gRPC HTTP/2 Length-Prefixed-Message frame.
pub fn grpc_decode_frame(frame_hex: &str) -> Result<GrpcFrame, &'static str> {
    let bytes = decode_hex_bytes(frame_hex)?;
    if bytes.len() < 5 || bytes[0] > 1 {
        return Err(diag::GRPC_INVALID_FRAME);
    }
    let plen_u32 = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    let plen = plen_u32 as usize;
    if 5 + plen != bytes.len() {
        return Err(diag::GRPC_INVALID_FRAME);
    }
    Ok(GrpcFrame {
        compressed: bytes[0] == 1,
        length: i64::from(plen_u32),
        payload_hex: to_hex(&bytes[5..]),
    })
}
