//! Canonical Wave C3 catalog specifications for device, wireless/network, and binary RPC
//! protocols (`Tasks 19.6`, `19.7`, `19.9`): `std/hid`, `std/usb`, `std/sdio`, `std/ram`,
//! `std/ble`, `std/wifi`, `std/mqtt`, `std/coap`, `std/quic`, `std/grpc`, and `std/rpc`.

use crate::catalog::{StdMemberSpec, std_m};

/// Canonical method names for `std/hid`.
pub const HID_NAMES: &[&str] = &[
    "encode_report",
    "decode_report",
    "parse_descriptor",
    "checksum",
];

/// Canonical catalog entries for `std/hid`.
pub const HID_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_report",
        "hid.encode_report(report_id: int, payload_hex: text): text or ValidationError",
        "Encode a deterministic HID report frame with report ID and XOR checksum.",
    ),
    std_m(
        "decode_report",
        "hid.decode_report(frame_hex: text): record or ValidationError",
        "Decode and verify a HID report frame into { report_id, payload_hex, checksum, valid }.",
    ),
    std_m(
        "parse_descriptor",
        "hid.parse_descriptor(desc_hex: text): record or ValidationError",
        "Parse a USB HID report descriptor into usage page, usage, report size, count, and item count.",
    ),
    std_m(
        "checksum",
        "hid.checksum(frame_hex: text): int or ValidationError",
        "Compute the XOR checksum byte over hex-encoded HID bytes.",
    ),
];

/// Canonical method names for `std/usb`.
pub const USB_NAMES: &[&str] = &["encode_setup", "decode_setup", "crc5", "crc16"];

/// Canonical catalog entries for `std/usb`.
pub const USB_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_setup",
        "usb.encode_setup(bm_request_type: int, b_request: int, w_value: int, w_index: int, w_length: int): text or ValidationError",
        "Encode an 8-byte USB 2.0 Setup Packet in little-endian wire order.",
    ),
    std_m(
        "decode_setup",
        "usb.decode_setup(frame_hex: text): record or ValidationError",
        "Decode an 8-byte USB 2.0 Setup Packet into its five header fields.",
    ),
    std_m(
        "crc5",
        "usb.crc5(value: int): int or ValidationError",
        "Compute USB 2.0 token CRC-5 over an 11-bit value (0..2047).",
    ),
    std_m(
        "crc16",
        "usb.crc16(payload_hex: text): int or ValidationError",
        "Compute USB 2.0 data CRC-16 over hex-encoded payload bytes.",
    ),
];

/// Canonical method names for `std/sdio`.
pub const SDIO_NAMES: &[&str] = &["encode_cmd", "decode_cmd", "crc7", "block_crc16"];

/// Canonical catalog entries for `std/sdio`.
pub const SDIO_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_cmd",
        "sdio.encode_cmd(cmd_index: int, arg: int): text or ValidationError",
        "Encode a 48-bit SD/SDIO command frame with start/tx bits, CRC-7, and stop bit.",
    ),
    std_m(
        "decode_cmd",
        "sdio.decode_cmd(frame_hex: text): record or ValidationError",
        "Decode and verify a 48-bit SD/SDIO command frame.",
    ),
    std_m(
        "crc7",
        "sdio.crc7(frame_hex: text): int or ValidationError",
        "Compute the 7-bit SD/SDIO CRC-7 checksum over hex-encoded bytes.",
    ),
    std_m(
        "block_crc16",
        "sdio.block_crc16(block_hex: text): int or ValidationError",
        "Compute the SD/SDIO CRC-16-CCITT checksum over a hex-encoded data block.",
    ),
];

/// Canonical method names for `std/ram`.
pub const RAM_NAMES: &[&str] = &["align_up", "pool_layout", "dma_checksum"];

/// Canonical catalog entries for `std/ram`.
pub const RAM_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "align_up",
        "ram.align_up(size: int, align: int): int or ValidationError",
        "Round a byte size upward to a power-of-two alignment boundary.",
    ),
    std_m(
        "pool_layout",
        "ram.pool_layout(block_size: int, count: int, align: int): record or ValidationError",
        "Compute a DMA-aligned fixed-block pool layout (stride, total_bytes, waste_per_block).",
    ),
    std_m(
        "dma_checksum",
        "ram.dma_checksum(payload_hex: text): int or ValidationError",
        "Compute an IEEE CRC-32 integrity checksum over hex-encoded DMA buffer bytes.",
    ),
];

/// Canonical method names for `std/ble`.
pub const BLE_NAMES: &[&str] = &["encode_adv", "decode_adv", "send_adv", "recv_adv"];

/// Canonical catalog entries for `std/ble`.
pub const BLE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_adv",
        "ble.encode_adv(name: text, service_uuid_hex: text, flags: int): text or ValidationError",
        "Encode BLE GAP Advertising Data LTV structures as lowercase hex.",
    ),
    std_m(
        "decode_adv",
        "ble.decode_adv(frame_hex: text): record or ValidationError",
        "Decode BLE GAP Advertising Data LTV structures into { name, service_uuid_hex, flags, ad_count }.",
    ),
    std_m(
        "send_adv",
        "ble.send_adv(sock: int, addr: text, frame_hex: text): int or NetError",
        "Send a hex-encoded BLE advertising frame over an async UDP/HCI socket handle.",
    ),
    std_m(
        "recv_adv",
        "ble.recv_adv(sock: int, max_bytes?: int): record or NetError",
        "Receive a BLE advertising frame over an async UDP/HCI socket handle as { frame_hex, addr }.",
    ),
];

/// Canonical method names for `std/wifi`.
pub const WIFI_NAMES: &[&str] = &["wpa2_pmk_hex", "validate_ssid", "send_frame", "recv_frame"];

/// Canonical catalog entries for `std/wifi`.
pub const WIFI_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "wpa2_pmk_hex",
        "wifi.wpa2_pmk_hex(passphrase: text, ssid: text): text or ValidationError",
        "Derive a 256-bit IEEE 802.11i WPA2-PSK Pairwise Master Key using PBKDF2-HMAC-SHA1 (4096 iterations).",
    ),
    std_m(
        "validate_ssid",
        "wifi.validate_ssid(ssid: text): bool",
        "Validate that an IEEE 802.11 SSID is 1..32 non-NUL UTF-8 bytes.",
    ),
    std_m(
        "send_frame",
        "wifi.send_frame(sock: int, addr: text, frame_hex: text): int or NetError",
        "Send a hex-encoded Wi-Fi management/data frame over an async UDP socket handle.",
    ),
    std_m(
        "recv_frame",
        "wifi.recv_frame(sock: int, max_bytes?: int): record or NetError",
        "Receive a Wi-Fi frame over an async UDP socket handle as { frame_hex, addr }.",
    ),
];

/// Canonical method names for `std/mqtt`.
pub const MQTT_NAMES: &[&str] = &[
    "encode_publish",
    "decode_publish",
    "encode_connect",
    "send_frame",
    "recv_frame",
];

/// Canonical catalog entries for `std/mqtt`.
pub const MQTT_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_publish",
        "mqtt.encode_publish(topic: text, payload: text, qos: int): text or ValidationError",
        "Encode an MQTT 3.1.1 PUBLISH packet with remaining-length varint framing.",
    ),
    std_m(
        "decode_publish",
        "mqtt.decode_publish(frame_hex: text): record or ValidationError",
        "Decode an MQTT 3.1.1 PUBLISH packet into { topic, payload, qos, packet_id }.",
    ),
    std_m(
        "encode_connect",
        "mqtt.encode_connect(client_id: text, keep_alive: int): text or ValidationError",
        "Encode an MQTT 3.1.1 CONNECT packet with CleanSession flag and keep-alive seconds.",
    ),
    std_m(
        "send_frame",
        "mqtt.send_frame(conn: int, frame_hex: text): int or NetError",
        "Send a hex-encoded MQTT packet over a live async TCP connection handle.",
    ),
    std_m(
        "recv_frame",
        "mqtt.recv_frame(conn: int, max_bytes?: int): text or NetError",
        "Receive raw MQTT packet bytes from a live async TCP connection handle as lowercase hex.",
    ),
];

/// Canonical method names for `std/coap`.
pub const COAP_NAMES: &[&str] = &[
    "encode_packet",
    "decode_packet",
    "send_packet",
    "recv_packet",
];

/// Canonical catalog entries for `std/coap`.
pub const COAP_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_packet",
        "coap.encode_packet(msg_type: int, code: int, msg_id: int, path: text, payload: text): text or ValidationError",
        "Encode an RFC 7252 CoAP packet with delta-encoded Uri-Path options and 0xFF payload marker.",
    ),
    std_m(
        "decode_packet",
        "coap.decode_packet(frame_hex: text): record or ValidationError",
        "Decode an RFC 7252 CoAP packet into { msg_type, code, msg_id, path, payload }.",
    ),
    std_m(
        "send_packet",
        "coap.send_packet(sock: int, addr: text, packet_hex: text): int or NetError",
        "Send a hex-encoded CoAP datagram over an async UDP socket handle.",
    ),
    std_m(
        "recv_packet",
        "coap.recv_packet(sock: int, max_bytes?: int): record or NetError",
        "Receive a CoAP datagram over an async UDP socket handle as { packet_hex, addr }.",
    ),
];

/// Canonical method names for `std/quic`.
pub const QUIC_NAMES: &[&str] = &[
    "encode_varint",
    "decode_varint",
    "encode_initial_header",
    "send_datagram",
    "recv_datagram",
];

/// Canonical catalog entries for `std/quic`.
pub const QUIC_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_varint",
        "quic.encode_varint(n: int): text or ValidationError",
        "Encode an RFC 9000 QUIC variable-length integer (0..2^62-1) as lowercase hex.",
    ),
    std_m(
        "decode_varint",
        "quic.decode_varint(hex: text): record or ValidationError",
        "Decode an RFC 9000 QUIC variable-length integer into { value, bytes_read }.",
    ),
    std_m(
        "encode_initial_header",
        "quic.encode_initial_header(version: int, dcid_hex: text, scid_hex: text): text or ValidationError",
        "Encode an RFC 9000 QUIC Initial long-header prefix.",
    ),
    std_m(
        "send_datagram",
        "quic.send_datagram(sock: int, addr: text, payload_hex: text): int or NetError",
        "Send a hex-encoded QUIC UDP datagram over an async UDP socket handle.",
    ),
    std_m(
        "recv_datagram",
        "quic.recv_datagram(sock: int, max_bytes?: int): record or NetError",
        "Receive a QUIC UDP datagram over an async UDP socket handle as { payload_hex, addr }.",
    ),
];

/// Canonical method names for `std/grpc`.
pub const GRPC_NAMES: &[&str] = &["encode_frame", "decode_frame", "send_frame", "recv_frame"];

/// Canonical catalog entries for `std/grpc`.
pub const GRPC_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_frame",
        "grpc.encode_frame(payload_hex: text, compressed: bool): text or ValidationError",
        "Encode a 5-byte gRPC HTTP/2 Length-Prefixed-Message frame.",
    ),
    std_m(
        "decode_frame",
        "grpc.decode_frame(frame_hex: text): record or ValidationError",
        "Decode a gRPC Length-Prefixed-Message frame into { compressed, length, payload_hex }.",
    ),
    std_m(
        "send_frame",
        "grpc.send_frame(conn: int, payload_hex: text, compressed: bool): int or NetError",
        "Encode and transmit a 5-byte Length-Prefixed gRPC frame over a live async TCP handle.",
    ),
    std_m(
        "recv_frame",
        "grpc.recv_frame(conn: int): record or NetError",
        "Read and decode the next Length-Prefixed gRPC frame from a live async TCP handle.",
    ),
];

/// Canonical method names for `std/rpc`.
pub const RPC_NAMES: &[&str] = &[
    "encode_frame",
    "decode_frame",
    "new_traceparent",
    "validate_traceparent",
];

/// Canonical catalog entries for `std/rpc`.
pub const RPC_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_frame",
        "rpc.encode_frame(req_id: int, method: text, traceparent: text, payload_hex: text): text or ValidationError",
        "Encode a zero-copy PRPC binary frame with W3C traceparent and trailing IEEE CRC-32.",
    ),
    std_m(
        "decode_frame",
        "rpc.decode_frame(frame_hex: text): record or ValidationError",
        "Decode and verify a PRPC binary frame into { req_id, flags, method, traceparent, payload_hex, crc32 }.",
    ),
    std_m(
        "new_traceparent",
        "rpc.new_traceparent(trace_id_hex: text, span_id_hex: text): text or ValidationError",
        "Construct a canonical W3C Trace Context traceparent header (00-<32hex>-<16hex>-01).",
    ),
    std_m(
        "validate_traceparent",
        "rpc.validate_traceparent(tp: text): bool",
        "Validate a W3C Trace Context traceparent header string.",
    ),
];

/// Canonical method names for `std/pqc`.
pub const PQC_NAMES: &[&str] = &[
    "sha3_256",
    "sha3_512",
    "shake128",
    "shake256",
    "mlkem768_keygen",
    "mlkem768_encaps",
    "mlkem768_decaps",
    "mlkem1024_keygen",
    "mlkem1024_encaps",
    "mlkem1024_decaps",
    "mldsa65_keygen",
    "mldsa65_sign",
    "mldsa65_verify",
    "mldsa87_keygen",
    "mldsa87_sign",
    "mldsa87_verify",
    "slh_dsa_keygen",
    "slh_dsa_sign",
    "slh_dsa_verify",
    "slh_dsa_256f_keygen",
    "slh_dsa_256f_sign",
    "slh_dsa_256f_verify",
    "lms_sha256_192_verify",
    "x25519_mlkem768_keygen",
    "x25519_mlkem768_encaps",
    "x25519_mlkem768_decaps",
    "p384_mlkem1024_combine",
];

/// Canonical catalog entries for `std/pqc`.
pub const PQC_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "sha3_256",
        "pqc.sha3_256(hex: text): text or ValidationError",
        "Compute the FIPS 202 SHA3-256 digest over hex-encoded bytes as lowercase hex.",
    ),
    std_m(
        "sha3_512",
        "pqc.sha3_512(hex: text): text or ValidationError",
        "Compute the FIPS 202 SHA3-512 digest over hex-encoded bytes as lowercase hex.",
    ),
    std_m(
        "shake128",
        "pqc.shake128(hex: text, out_len: int): text or ValidationError",
        "Compute FIPS 202 SHAKE128 XOF output of `out_len` bytes over hex-encoded input.",
    ),
    std_m(
        "shake256",
        "pqc.shake256(hex: text, out_len: int): text or ValidationError",
        "Compute FIPS 202 SHAKE256 XOF output of `out_len` bytes over hex-encoded input.",
    ),
    std_m(
        "mlkem768_keygen",
        "pqc.mlkem768_keygen(d_hex: text, z_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 203 ML-KEM-768 keypair `{ ek, dk }` from two 32-byte hex seeds.",
    ),
    std_m(
        "mlkem768_encaps",
        "pqc.mlkem768_encaps(ek_hex: text, m_hex: text): record or ValidationError",
        "Encapsulate a 32-byte seed `m_hex` under ML-KEM-768 `ek_hex`, returning `{ ct, ss }`.",
    ),
    std_m(
        "mlkem768_decaps",
        "pqc.mlkem768_decaps(dk_hex: text, ct_hex: text): text or ValidationError",
        "Decapsulate an ML-KEM-768 ciphertext with implicit rejection, returning the 32-byte shared secret hex.",
    ),
    std_m(
        "mlkem1024_keygen",
        "pqc.mlkem1024_keygen(d_hex: text, z_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 203 CNSA 2.0 ML-KEM-1024 keypair `{ ek, dk }` from two 32-byte hex seeds.",
    ),
    std_m(
        "mlkem1024_encaps",
        "pqc.mlkem1024_encaps(ek_hex: text, m_hex: text): record or ValidationError",
        "Encapsulate a 32-byte seed `m_hex` under ML-KEM-1024 `ek_hex`, returning `{ ct, ss }`.",
    ),
    std_m(
        "mlkem1024_decaps",
        "pqc.mlkem1024_decaps(dk_hex: text, ct_hex: text): text or ValidationError",
        "Decapsulate an ML-KEM-1024 ciphertext with implicit rejection, returning the 32-byte shared secret hex.",
    ),
    std_m(
        "mldsa65_keygen",
        "pqc.mldsa65_keygen(seed_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 204 ML-DSA-65 keypair `{ pk, sk }` from a 32-byte hex seed.",
    ),
    std_m(
        "mldsa65_sign",
        "pqc.mldsa65_sign(sk_hex: text, msg: text, ctx?: text): text or ValidationError",
        "Sign UTF-8 text with a FIPS 204 ML-DSA-65 secret key and optional context string.",
    ),
    std_m(
        "mldsa65_verify",
        "pqc.mldsa65_verify(pk_hex: text, msg: text, sig_hex: text, ctx?: text): bool or ValidationError",
        "Verify a FIPS 204 ML-DSA-65 signature over UTF-8 text with optional context string.",
    ),
    std_m(
        "mldsa87_keygen",
        "pqc.mldsa87_keygen(seed_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 204 CNSA 2.0 ML-DSA-87 keypair `{ pk, sk }` from a 32-byte hex seed.",
    ),
    std_m(
        "mldsa87_sign",
        "pqc.mldsa87_sign(sk_hex: text, msg: text, ctx?: text): text or ValidationError",
        "Sign UTF-8 text with a FIPS 204 ML-DSA-87 secret key and optional context string.",
    ),
    std_m(
        "mldsa87_verify",
        "pqc.mldsa87_verify(pk_hex: text, msg: text, sig_hex: text, ctx?: text): bool or ValidationError",
        "Verify a FIPS 204 ML-DSA-87 signature over UTF-8 text with optional context string.",
    ),
    std_m(
        "slh_dsa_keygen",
        "pqc.slh_dsa_keygen(sk_seed_hex: text, sk_prf_hex: text, pk_seed_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 205 SLH-DSA-SHAKE-128f keypair `{ pk, sk }` from three 16-byte hex seeds.",
    ),
    std_m(
        "slh_dsa_sign",
        "pqc.slh_dsa_sign(sk_hex: text, msg: text): text or ValidationError",
        "Sign UTF-8 text with a FIPS 205 SLH-DSA-SHAKE-128f secret key and return the lowercase hex signature.",
    ),
    std_m(
        "slh_dsa_verify",
        "pqc.slh_dsa_verify(pk_hex: text, msg: text, sig_hex: text): bool or ValidationError",
        "Verify a FIPS 205 SLH-DSA-SHAKE-128f signature over UTF-8 text.",
    ),
    std_m(
        "slh_dsa_256f_keygen",
        "pqc.slh_dsa_256f_keygen(sk_seed_hex: text, sk_prf_hex: text, pk_seed_hex: text): record or ValidationError",
        "Generate a deterministic FIPS 205 CNSA 2.0 SLH-DSA-SHAKE-256f keypair `{ pk, sk }` from three 32-byte hex seeds.",
    ),
    std_m(
        "slh_dsa_256f_sign",
        "pqc.slh_dsa_256f_sign(sk_hex: text, msg: text): text or ValidationError",
        "Sign UTF-8 text with a FIPS 205 SLH-DSA-SHAKE-256f secret key and return the lowercase hex signature.",
    ),
    std_m(
        "slh_dsa_256f_verify",
        "pqc.slh_dsa_256f_verify(pk_hex: text, msg: text, sig_hex: text): bool or ValidationError",
        "Verify a FIPS 205 SLH-DSA-SHAKE-256f signature over UTF-8 text.",
    ),
    std_m(
        "lms_sha256_192_verify",
        "pqc.lms_sha256_192_verify(pk_hex: text, msg: text, sig_hex: text): bool or ValidationError",
        "Verify a NIST SP 800-208 single-tree LMS-SHA256/192 signature over UTF-8 text.",
    ),
    std_m(
        "x25519_mlkem768_keygen",
        "pqc.x25519_mlkem768_keygen(d_hex: text, z_hex: text, x_sk_hex: text): record or ValidationError",
        "Generate a deterministic SP 800-227 X25519MLKEM768 hybrid KEM keypair `{ ek, dk }`.",
    ),
    std_m(
        "x25519_mlkem768_encaps",
        "pqc.x25519_mlkem768_encaps(ek_hex: text, m_hex: text, eph_sk_hex: text): record or ValidationError",
        "Encapsulate under SP 800-227 X25519MLKEM768 with domain-separated SHA3-256 combiner.",
    ),
    std_m(
        "x25519_mlkem768_decaps",
        "pqc.x25519_mlkem768_decaps(dk_hex: text, ct_hex: text): text or ValidationError",
        "Decapsulate an SP 800-227 X25519MLKEM768 hybrid ciphertext, returning the 32-byte shared secret hex.",
    ),
    std_m(
        "p384_mlkem1024_combine",
        "pqc.p384_mlkem1024_combine(ss_pq_hex: text, ss_p384_hex: text, ct_pq_hex: text, ct_p384_hex: text, pk_p384_hex: text): text or ValidationError",
        "Combine ML-KEM-1024 and P-384 shared secrets using the SP 800-227 domain-separated SHA3-256 combiner.",
    ),
];
