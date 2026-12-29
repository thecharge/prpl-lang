//! Standard-library pure module diagnostics (`std/cert`, `std/compress`, `std/iso`, `std/ui`).

/// Truncated ASN.1 DER element.
pub const ASN1_TRUNCATED: &str = "truncated ASN.1 DER element";
/// Invalid ASN.1 DER length encoding.
pub const ASN1_INVALID_LENGTH: &str = "invalid ASN.1 DER length";
/// ASN.1 DER length overflow.
pub const ASN1_LENGTH_OVERFLOW: &str = "ASN.1 DER length overflow";
/// ASN.1 DER value exceeds buffer.
pub const ASN1_EXCEEDS_BUFFER: &str = "ASN.1 DER value exceeds buffer";
/// Unexpected ASN.1 DER tag.
pub const ASN1_UNEXPECTED_TAG: &str = "unexpected ASN.1 DER tag";
/// Missing PEM header.
pub const PEM_MISSING_HEADER: &str = "missing PEM header";
/// Invalid PEM base64 payload.
pub const PEM_INVALID_BASE64: &str = "invalid PEM base64";

/// Invalid ASN.1 time string.
pub const CERT_INVALID_TIME: &str = "invalid ASN.1 time";
/// ASN.1 time must end with `Z`.
pub const CERT_TIME_NOT_UTC: &str = "ASN.1 time must be UTC";
/// Invalid `UTCTime` year field.
pub const CERT_INVALID_UTC_YEAR: &str = "invalid UTCTime year";
/// Invalid `GeneralizedTime` year field.
pub const CERT_INVALID_GEN_YEAR: &str = "invalid GeneralizedTime year";
/// Unsupported ASN.1 time format.
pub const CERT_UNSUPPORTED_TIME: &str = "unsupported ASN.1 time format";
/// Invalid ASN.1 month field.
pub const CERT_INVALID_MONTH: &str = "invalid ASN.1 month";
/// Invalid ASN.1 day field.
pub const CERT_INVALID_DAY: &str = "invalid ASN.1 day";
/// Invalid ASN.1 hour field.
pub const CERT_INVALID_HOUR: &str = "invalid ASN.1 hour";
/// Invalid ASN.1 minute field.
pub const CERT_INVALID_MINUTE: &str = "invalid ASN.1 minute";
/// Invalid ASN.1 second field.
pub const CERT_INVALID_SECOND: &str = "invalid ASN.1 second";
/// Invalid X.509 extension.
pub const CERT_INVALID_EXTENSION: &str = "invalid X.509 extension";
/// Empty subject public key.
pub const CERT_EMPTY_PUBKEY: &str = "empty subjectPublicKey";
/// Empty certificate signature.
pub const CERT_EMPTY_SIG: &str = "empty certificate signature";
/// Unsupported or malformed certificate signature.
pub const CERT_UNSUPPORTED_SIG: &str = "unsupported or malformed certificate signature";
/// Certificate signature verification failed.
pub const CERT_SIG_VERIFY_FAILED: &str = "certificate signature verification failed";
/// Leaf certificate expired or not yet valid.
pub const CERT_LEAF_TIME_INVALID: &str = "leaf certificate expired or not yet valid";
/// CA certificate expired or not yet valid.
pub const CERT_CA_TIME_INVALID: &str = "CA certificate expired or not yet valid";
/// Issuer certificate is not a CA.
pub const CERT_ISSUER_NOT_CA: &str = "issuer certificate is not a CA";
/// Certificate issuer mismatch.
pub const CERT_ISSUER_MISMATCH: &str = "certificate issuer mismatch";
/// System clock before UNIX epoch.
pub const SYSTEM_CLOCK_BEFORE_EPOCH: &str = "system clock before UNIX epoch";
/// Unsupported private key algorithm.
pub const CERT_UNSUPPORTED_PRIVKEY: &str = "unsupported private key algorithm";
/// Invalid Ed25519 private key length.
pub const CERT_INVALID_ED25519_LEN: &str = "invalid Ed25519 private key length";
/// Invalid self-signed certificate parameters.
pub const CERT_INVALID_SELF_SIGNED_PARAMS: &str = "invalid self-signed certificate parameters";
/// Invalid CSR common name.
pub const CERT_INVALID_CSR_CN: &str = "invalid CSR common name";
/// Unsupported CSR signature algorithm.
pub const CERT_UNSUPPORTED_CSR_SIG: &str = "unsupported CSR signature algorithm";
/// Invalid CSR public key.
pub const CERT_INVALID_CSR_PUBKEY: &str = "invalid CSR public key";
/// CSR self-signature verification failed.
pub const CERT_CSR_SIG_FAILED: &str = "CSR self-signature verification failed";
/// Invalid certificate validity days.
pub const CERT_INVALID_DAYS: &str = "invalid certificate validity days";
/// Signing certificate is not a CA.
pub const CERT_SIGNER_NOT_CA: &str = "signing certificate is not a CA";
/// CA private key does not match CA certificate.
pub const CERT_CA_KEY_MISMATCH: &str = "CA private key does not match CA certificate";

/// Unexpected end of deflate stream.
pub const DEFLATE_EOF: &str = "unexpected end of deflate stream";
/// Invalid Huffman code length.
pub const DEFLATE_INVALID_HUFF_LEN: &str = "invalid Huffman code length";
/// Corrupt Huffman symbol.
pub const DEFLATE_CORRUPT_SYMBOL: &str = "corrupt Huffman symbol";
/// Invalid Huffman code.
pub const DEFLATE_INVALID_HUFF_CODE: &str = "invalid Huffman code";
/// Invalid repeat code in dynamic header.
pub const DEFLATE_INVALID_REPEAT: &str = "invalid repeat code in dynamic header";
/// Invalid code-length symbol.
pub const DEFLATE_INVALID_CODELEN_SYM: &str = "invalid code-length symbol";
/// Dynamic Huffman length table overrun.
pub const DEFLATE_TABLE_OVERRUN: &str = "dynamic Huffman length table overrun";
/// Deflate output exceeds safety limit.
pub const DEFLATE_OUTPUT_LIMIT: &str = "deflate output exceeds safety limit";
/// Invalid deflate length symbol.
pub const DEFLATE_INVALID_LEN_SYM: &str = "invalid deflate length symbol";
/// Invalid deflate distance symbol.
pub const DEFLATE_INVALID_DIST_SYM: &str = "invalid deflate distance symbol";
/// Deflate back-reference out of bounds.
pub const DEFLATE_BACKREF_OOB: &str = "deflate back-reference out of bounds";
/// Corrupt stored deflate block length.
pub const DEFLATE_CORRUPT_STORED_LEN: &str = "corrupt stored deflate block length";
/// Invalid deflate block type.
pub const DEFLATE_INVALID_BLOCK_TYPE: &str = "invalid deflate block type";
/// Invalid gzip header.
pub const GZIP_INVALID_HEADER: &str = "invalid gzip header";
/// Truncated gzip extra field.
pub const GZIP_TRUNCATED_EXTRA: &str = "truncated gzip extra field";
/// Truncated gzip stream.
pub const GZIP_TRUNCATED_STREAM: &str = "truncated gzip stream";
/// Gzip CRC-32 mismatch.
pub const GZIP_CRC_MISMATCH: &str = "gzip CRC-32 mismatch";
/// Gzip ISIZE mismatch.
pub const GZIP_ISIZE_MISMATCH: &str = "gzip ISIZE mismatch";

/// Invalid ISO 8601 duration unit.
pub const ISO_DURATION_UNIT: &str = "invalid ISO 8601 duration unit";
/// Invalid ISO 8601 duration.
pub const ISO_DURATION_INVALID: &str = "invalid ISO 8601 duration";
/// Invalid ISO 8601 duration time separator.
pub const ISO_DURATION_TIME_SEP: &str = "invalid ISO 8601 duration time separator";
/// Invalid ISO 8601 duration number.
pub const ISO_DURATION_NUMBER: &str = "invalid ISO 8601 duration number";
/// Incomplete ISO 8601 duration.
pub const ISO_DURATION_INCOMPLETE: &str = "incomplete ISO 8601 duration";
/// Invalid calendar date.
pub const ISO_INVALID_DATE: &str = "invalid calendar date";
/// Invalid ISO 3166-2 subdivision.
pub const ISO_INVALID_SUBDIVISION: &str = "invalid ISO 3166-2 subdivision";
/// Unknown ISO 639 language code.
pub const ISO_UNKNOWN_LANGUAGE: &str = "unknown ISO 639 language code";
/// Invalid character for ISO 7064 Mod 97-10.
pub const ISO_MOD97_CHAR: &str = "invalid character for ISO 7064 Mod 97-10";
/// Empty input for ISO 7064 Mod 97-10.
pub const ISO_MOD97_EMPTY: &str = "empty input for ISO 7064 Mod 97-10";
/// Invalid namespace UUID.
pub const ISO_INVALID_UUID_NS: &str = "invalid namespace UUID";
/// Failed to decode random entropy.
pub const ISO_ENTROPY_DECODE: &str = "failed to decode random entropy";
/// Invalid IP address.
pub const ISO_INVALID_IP: &str = "invalid IP address";
/// Invalid CIDR notation.
pub const ISO_INVALID_CIDR: &str = "invalid CIDR";
/// Invalid CIDR network address.
pub const ISO_INVALID_CIDR_NET: &str = "invalid CIDR network";
/// Invalid CIDR prefix length.
pub const ISO_INVALID_CIDR_PREFIX: &str = "invalid CIDR prefix";
/// IPv4 prefix exceeds 32.
pub const ISO_IPV4_PREFIX_OOB: &str = "IPv4 prefix exceeds 32";
/// IPv6 prefix exceeds 128.
pub const ISO_IPV6_PREFIX_OOB: &str = "IPv6 prefix exceeds 128";
/// Invalid semver string.
pub const ISO_INVALID_SEMVER: &str = "invalid semver";
/// Invalid semver major version.
pub const ISO_INVALID_SEMVER_MAJOR: &str = "invalid semver major";
/// Invalid semver minor version.
pub const ISO_INVALID_SEMVER_MINOR: &str = "invalid semver minor";
/// Invalid semver patch version.
pub const ISO_INVALID_SEMVER_PATCH: &str = "invalid semver patch";

/// Root DTCG document cannot be a bare token.
pub const UI_ROOT_BARE_TOKEN: &str = "root document cannot be a bare token";

/// Expected JSON object at DTCG token prefix.
#[must_use]
pub fn ui_expected_object(prefix: &str) -> String {
    format!("expected JSON object at '{prefix}'")
}

/// Cyclic design token alias.
#[must_use]
pub fn ui_cyclic_alias(target: &str) -> String {
    format!("cyclic design token alias '{target}'")
}

/// Unresolved design token alias.
#[must_use]
pub fn ui_unresolved_alias(target: &str) -> String {
    format!("unresolved design token alias '{target}'")
}

/// Invalid DTCG JSON payload.
#[must_use]
pub fn ui_invalid_json(error: &dyn std::fmt::Display) -> String {
    format!("invalid DTCG JSON: {error}")
}

/// Invalid hexadecimal input for protocol framing.
pub const PROTO_INVALID_HEX: &str = "invalid hexadecimal input";
/// Protocol integer field out of range.
pub const PROTO_RANGE_ERROR: &str = "protocol field value out of range";
/// Protocol frame truncated or malformed.
pub const PROTO_TRUNCATED_FRAME: &str = "truncated or malformed protocol frame";
/// Protocol frame checksum or CRC mismatch.
pub const PROTO_CHECKSUM_MISMATCH: &str = "protocol checksum mismatch";
/// Alignment must be a positive power of two.
pub const RAM_INVALID_ALIGN: &str = "alignment must be a positive power of two";
/// Integer overflow computing memory layout.
pub const RAM_LAYOUT_OVERFLOW: &str = "memory layout overflow";
/// Invalid BLE service UUID length (expected 2 or 16 bytes).
pub const BLE_INVALID_UUID_LEN: &str = "BLE service UUID must be 2 or 16 bytes";
/// Invalid Wi-Fi SSID (must be 1..32 non-NUL bytes).
pub const WIFI_INVALID_SSID: &str = "Wi-Fi SSID must be 1..32 non-NUL bytes";
/// Invalid WPA2 passphrase length (must be 8..63 bytes).
pub const WIFI_INVALID_PASSPHRASE: &str = "WPA2 passphrase must be 8..63 bytes";
/// Invalid MQTT packet or `QoS` level.
pub const MQTT_INVALID_PACKET: &str = "invalid MQTT packet";
/// Invalid CoAP packet header or option encoding.
pub const COAP_INVALID_PACKET: &str = "invalid CoAP packet";
/// Invalid QUIC variable-length integer or header.
pub const QUIC_INVALID_FRAME: &str = "invalid QUIC frame";
/// Invalid gRPC length-prefixed frame.
pub const GRPC_INVALID_FRAME: &str = "invalid gRPC frame";
/// Invalid W3C traceparent or trace/span identifier.
pub const RPC_INVALID_TRACEPARENT: &str = "invalid W3C traceparent";
/// Invalid RPC frame magic, length, or CRC-32.
pub const RPC_INVALID_FRAME: &str = "invalid RPC frame";

/// Truncated ML-KEM encoding.
pub const PQC_MLKEM_TRUNCATED: &str = "ml-kem: truncated encoding";
/// ML-KEM coefficient out of range.
pub const PQC_MLKEM_COEFF_OOB: &str = "ml-kem: coefficient out of range";
/// Invalid ML-KEM encapsulation key length.
pub const PQC_MLKEM_INVALID_EK_LEN: &str = "ml-kem: invalid encapsulation key length";
/// Invalid ML-KEM decapsulation key or ciphertext length.
pub const PQC_MLKEM_INVALID_DK_OR_CT_LEN: &str =
    "ml-kem: invalid decapsulation key or ciphertext length";
/// Invalid ML-DSA secret key length.
pub const PQC_MLDSA_INVALID_SK_LEN: &str = "ml-dsa: invalid secret key length";
/// ML-DSA signing rejection loop exhausted.
pub const PQC_MLDSA_REJECTION_EXHAUSTED: &str = "ml-dsa: rejection loop exhausted";
/// Invalid base64url input length.
pub const B64U_INVALID_LEN: &str = "b64u: invalid length";
/// Invalid base64url character.
pub const B64U_BAD_CHAR: &str = "b64u: bad char";
/// Invalid JWT three-part structure.
pub const JWT_INVALID_STRUCTURE: &str = "jwt: invalid structure";
/// Invalid JWT header UTF-8.
pub const JWT_INVALID_HEADER_UTF8: &str = "jwt: invalid header utf8";
/// Unsupported JWT algorithm.
pub const JWT_UNSUPPORTED_ALG: &str = "jwt: unsupported alg";
/// Invalid JWT signature length.
pub const JWT_INVALID_SIG_LEN: &str = "jwt: invalid signature length";
/// JWT signature verification failed.
pub const JWT_SIG_VERIFY_FAILED: &str = "jwt: signature verification failed";
/// Invalid JWT payload UTF-8.
pub const JWT_INVALID_PAYLOAD_UTF8: &str = "jwt: invalid payload utf8";
/// JWT token expired.
pub const JWT_TOKEN_EXPIRED: &str = "jwt: token expired";
/// JWKS key identifier not found.
pub const JWKS_KID_NOT_FOUND: &str = "jwks: kid not found";
/// Malformed JWKS key object.
pub const JWKS_MALFORMED_KEY_OBJ: &str = "jwks: malformed key object";
/// JWKS key is not OKP Ed25519.
pub const JWKS_NOT_OKP_ED25519: &str = "jwks: key is not OKP Ed25519";
/// Missing JWKS x coordinate.
pub const JWKS_MISSING_X: &str = "jwks: missing x";
/// Invalid JWKS x coordinate length.
pub const JWKS_INVALID_X_LEN: &str = "jwks: invalid x length";
/// Invalid PASETO header.
pub const PASETO_INVALID_HEADER: &str = "paseto: invalid header";
/// Truncated PASETO body.
pub const PASETO_TRUNCATED_BODY: &str = "paseto: truncated body";
/// Invalid PASETO signature.
pub const PASETO_INVALID_SIG: &str = "paseto: invalid signature";
/// PASETO authentication failed.
pub const PASETO_AUTH_FAILED: &str = "paseto: authentication failed";
