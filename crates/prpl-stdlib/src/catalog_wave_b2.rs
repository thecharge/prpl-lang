//! Canonical Wave B2 catalog specifications for `std/cert`, `std/compress`, and `std/ui`
//! plus method-name lists for extended `std/crypto`, `std/iso`, and `std/math` (`Tasks 18.7–18.12`).

use crate::catalog::{StdMemberSpec, std_m};

/// Canonical method names for `std/cert`.
pub const CERT_NAMES: &[&str] = &[
    "parse_pem",
    "parse_der",
    "inspect_pem",
    "fingerprint_sha256",
    "is_valid_at",
    "verify_hostname",
    "verify_chain",
    "generate_self_signed",
    "create_csr",
    "sign_csr",
];

/// Canonical catalog entries for `std/cert`.
pub const CERT_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse_pem",
        "cert.parse_pem(pem: text): record or ValidationError",
        "Parse a PEM-encoded X.509 certificate and return its metadata record.",
    ),
    std_m(
        "parse_der",
        "cert.parse_der(der_hex: text): record or ValidationError",
        "Parse a hex-encoded DER X.509 certificate and return its metadata record.",
    ),
    std_m(
        "inspect_pem",
        "cert.inspect_pem(pem: text): record or ValidationError",
        "Inspect subject, issuer, SANs, validity window, CA flag, and SHA-256 fingerprint of a PEM certificate.",
    ),
    std_m(
        "fingerprint_sha256",
        "cert.fingerprint_sha256(pem: text): text or ValidationError",
        "Compute the lowercase hex SHA-256 DER fingerprint of a PEM certificate.",
    ),
    std_m(
        "is_valid_at",
        "cert.is_valid_at(pem: text, unix_secs: int): bool or ValidationError",
        "Return true when unix_secs falls within the certificate not_before..not_after window.",
    ),
    std_m(
        "verify_hostname",
        "cert.verify_hostname(pem: text, host: text): bool or ValidationError",
        "Verify a hostname against RFC 6125 SAN DNS names or subject CN.",
    ),
    std_m(
        "verify_chain",
        "cert.verify_chain(leaf_pem: text, ca_pem: text, now_secs: int): bool or ValidationError",
        "Verify that leaf_pem is signed by ca_pem and both are valid at now_secs.",
    ),
    std_m(
        "generate_self_signed",
        "cert.generate_self_signed(cn: text, sans: text[], days: int): record or ValidationError",
        "Generate a self-signed Ed25519 X.509 v3 CA certificate and PKCS#8 private key PEM.",
    ),
    std_m(
        "create_csr",
        "cert.create_csr(cn: text, sans: text[]): record or ValidationError",
        "Generate an Ed25519 PKCS#10 certificate signing request and PKCS#8 private key PEM.",
    ),
    std_m(
        "sign_csr",
        "cert.sign_csr(csr_pem: text, ca_cert_pem: text, ca_key_pem: text, days: int): text or ValidationError",
        "Verify a PKCS#10 CSR and sign an X.509 v3 leaf certificate with the CA key.",
    ),
];

/// Canonical method names for `std/compress`.
pub const COMPRESS_NAMES: &[&str] = &[
    "deflate",
    "inflate",
    "gzip",
    "gunzip",
    "zstd_compress",
    "zstd_decompress",
];

/// Canonical catalog entries for `std/compress`.
pub const COMPRESS_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "deflate",
        "compress.deflate(data: text): text",
        "Compress UTF-8 text with raw RFC 1951 DEFLATE and return lowercase hex bytes.",
    ),
    std_m(
        "inflate",
        "compress.inflate(data_hex: text): text or ValidationError",
        "Decompress hex-encoded raw RFC 1951 DEFLATE bytes back into UTF-8 text.",
    ),
    std_m(
        "gzip",
        "compress.gzip(data: text): text",
        "Compress UTF-8 text with RFC 1952 GZIP framing and return lowercase hex bytes.",
    ),
    std_m(
        "gunzip",
        "compress.gunzip(data_hex: text): text or ValidationError",
        "Verify CRC-32/ISIZE and decompress hex-encoded RFC 1952 GZIP bytes into UTF-8 text.",
    ),
    std_m(
        "zstd_compress",
        "compress.zstd_compress(data: text): text",
        "Compress UTF-8 text into an RFC 8878 Zstandard frame with XXH64 checksum and return lowercase hex bytes.",
    ),
    std_m(
        "zstd_decompress",
        "compress.zstd_decompress(data_hex: text): text or ValidationError",
        "Verify XXH64 checksum and decompress a hex-encoded RFC 8878 Zstandard frame into UTF-8 text.",
    ),
];

/// Canonical method names for `std/ui`.
pub const UI_NAMES: &[&str] = &[
    "tokens_load",
    "tokens_resolve",
    "tokens_css_vars",
    "ansi_style",
    "strip_ansi",
    "term_width",
    "term_height",
    "text_node",
    "box_node",
    "row_node",
    "col_node",
    "render",
];

/// Canonical catalog entries for `std/ui`.
pub const UI_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "tokens_load",
        "ui.tokens_load(raw_json: text): record or ValidationError",
        "Load a W3C DTCG 2025.10 design token JSON document and resolve all aliases.",
    ),
    std_m(
        "tokens_resolve",
        "ui.tokens_resolve(tokens: record, path: text): any",
        "Look up a resolved design token value by dot-separated path or return null.",
    ),
    std_m(
        "tokens_css_vars",
        "ui.tokens_css_vars(tokens: record): text",
        "Render a loaded design token record as a deterministic CSS :root custom-properties block.",
    ),
    std_m(
        "ansi_style",
        "ui.ansi_style(text: text, style: text): text",
        "Wrap text in ANSI SGR escape sequences for space-separated style names.",
    ),
    std_m(
        "strip_ansi",
        "ui.strip_ansi(text: text): text",
        "Strip ANSI CSI escape sequences from text.",
    ),
    std_m(
        "term_width",
        "ui.term_width(): int",
        "Query the active terminal width in columns (falls back to COLUMNS or 80).",
    ),
    std_m(
        "term_height",
        "ui.term_height(): int",
        "Query the active terminal height in rows (falls back to LINES or 24).",
    ),
    std_m(
        "text_node",
        "ui.text_node(content: text, style?: text): UiNode",
        "Construct a typed UiNode text leaf with optional ANSI style.",
    ),
    std_m(
        "box_node",
        "ui.box_node(title: text, children: UiNode[], border?: bool): UiNode",
        "Construct a typed UiNode container with title and optional border.",
    ),
    std_m(
        "row_node",
        "ui.row_node(children: UiNode[], gap?: int): UiNode",
        "Construct a typed UiNode horizontal row layout.",
    ),
    std_m(
        "col_node",
        "ui.col_node(children: UiNode[], gap?: int): UiNode",
        "Construct a typed UiNode vertical column layout.",
    ),
    std_m(
        "render",
        "ui.render(node: UiNode): text",
        "Render a typed UiNode tree into formatted terminal text.",
    ),
    std_m("UiNode", "UiNode", "Typed terminal UI layout node record."),
];

/// Canonical method names for `std/math` Wave B2 extensions.
pub const MATH_EXT_NAMES: &[&str] = &[
    "pi",
    "tau",
    "e",
    "round",
    "fract",
    "sign",
    "clamp",
    "lerp",
    "fmod",
    "gcd",
    "lcm",
    "to_radians",
    "to_degrees",
    "is_nan",
    "is_inf",
    "is_finite",
];

/// Complete native method names for `std/crypto` (core + Wave B2).
pub const CRYPTO_NATIVE_NAMES: &[&str] = &[
    "sha256",
    "hmac_sha256",
    "hkdf_sha256",
    "encrypt",
    "decrypt",
    "constant_time_eq",
    "random_hex",
    "sha512",
    "blake3",
    "hmac_sha512",
    "pbkdf2_sha256",
    "aes256_gcm_encrypt",
    "aes256_gcm_decrypt",
    "ed25519_keygen",
    "ed25519_sign",
    "ed25519_verify",
    "x25519_keygen",
    "x25519_shared_secret",
    "random_bytes",
    "jwt_sign_hs256",
    "jwt_verify_hs256",
    "jwt_eddsa_sign",
    "jwt_eddsa_verify",
    "jwks_export_ed25519",
    "jwks_verify_jwt",
    "paseto_v4_public_sign",
    "paseto_v4_public_verify",
    "paseto_v4_local_encrypt",
    "paseto_v4_local_decrypt",
];

/// Complete native method names for `std/iso` (core + Wave B2).
pub const ISO_NATIVE_NAMES: &[&str] = &[
    "email",
    "e164",
    "phone",
    "iban_info",
    "bic",
    "bic_info",
    "email_info",
    "uuid_info",
    "url_info",
    "ip_info",
    "semver_info",
    "semver_compare",
    "language_tag",
    "ulid",
    "cidr",
    "mac_addr",
    "hostname",
    "mime_type",
    "country_code",
    "currency",
    "countries",
    "country",
    "currencies",
    "currency_info",
    "country_currencies",
    "iban",
    "uuid",
    "uuid_v7",
    "uuid_v4",
    "url",
    "ip_addr",
    "semver",
    "iso8601_duration_parse",
    "iso8601_duration_format",
    "iso8601_week_date",
    "iso8601_ordinal_date",
    "subdivision",
    "language",
    "mod97_compute",
    "mod97_check",
    "uuid_v5",
    "ulid_new",
    "ip_canonical",
    "cidr_contains",
    "semver_satisfies",
];
