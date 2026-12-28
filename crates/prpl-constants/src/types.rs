//! Shared PRPL scalar, numeric, temporal, and ISO domain type names and single-source-of-truth docs.

/// A list of any element type, including packed numeric storage.
pub const LIST: &str = "list";
/// A record of any shape.
pub const RECORD: &str = "record";
/// The PRPL int type (`i64`).
pub const INT: &str = "int";
/// 8-bit signed integer.
pub const I8: &str = "i8";
/// 16-bit signed integer.
pub const I16: &str = "i16";
/// 32-bit signed integer.
pub const I32: &str = "i32";
/// 64-bit signed integer.
pub const I64: &str = "i64";
/// 128-bit signed integer.
pub const I128: &str = "i128";
/// 256-bit signed integer.
pub const I256: &str = "i256";
/// 512-bit signed integer.
pub const I512: &str = "i512";
/// 8-bit unsigned integer.
pub const U8: &str = "u8";
/// 16-bit unsigned integer.
pub const U16: &str = "u16";
/// 32-bit unsigned integer.
pub const U32: &str = "u32";
/// 64-bit unsigned integer.
pub const U64: &str = "u64";
/// 128-bit unsigned integer.
pub const U128: &str = "u128";
/// 256-bit unsigned integer.
pub const U256: &str = "u256";
/// 512-bit unsigned integer.
pub const U512: &str = "u512";
/// Pointer-sized signed index.
pub const ISIZE: &str = "isize";
/// Pointer-sized unsigned index.
pub const USIZE: &str = "usize";
/// Lossless unsigned JSON identifier.
pub const UINT64: &str = "uint64";
/// The PRPL float type (`f64`).
pub const FLOAT: &str = "float";
/// 16-bit IEEE-754 half-precision float.
pub const F16: &str = "f16";
/// 16-bit Brain float.
pub const BF16: &str = "bf16";
/// 32-bit IEEE-754 single-precision float.
pub const F32: &str = "f32";
/// 64-bit IEEE-754 double-precision float.
pub const F64: &str = "f64";
/// 128-bit IEEE-754 quad-precision float.
pub const F128: &str = "f128";
/// 128-bit exact base-10 fixed-point decimal.
pub const DECIMAL: &str = "Decimal";
/// The PRPL text type (UTF-8 string).
pub const TEXT: &str = "text";
/// Raw binary byte slice.
pub const BYTES: &str = "bytes";
/// Single Unicode scalar value.
pub const CHAR: &str = "char";
/// The PRPL bool type.
pub const BOOL: &str = "bool";
/// The PRPL void type.
pub const VOID: &str = "void";
/// The PRPL null type.
pub const NULL: &str = "null";
/// Opaque input before a checked conversion.
pub const DATA: &str = "Data";
/// A value whose static type is unresolved.
pub const UNKNOWN: &str = "unknown";

/// Monotonic clock instant (`std/time`).
pub const INSTANT: &str = "Instant";
/// Typed nanosecond duration (`std/time`).
pub const DURATION: &str = "Duration";
/// UTC Unix epoch nanosecond timestamp (`std/time`).
pub const TIMESTAMP: &str = "Timestamp";
/// Proleptic Gregorian calendar date (`YYYY-MM-DD`).
pub const DATE: &str = "Date";
/// Time of day (`HH:MM:SS.nnnnnnnnn`).
pub const TIME: &str = "Time";
/// UTC or offset date-time (RFC 3339 / ISO 8601).
pub const DATETIME: &str = "DateTime";

/// Validated RFC 5322 email address.
pub const EMAIL: &str = "Email";
/// Validated ITU-T E.164 international phone number.
pub const E164: &str = "E164";
/// Structured ISO 19160 postal address.
pub const POSTAL_ADDRESS: &str = "PostalAddress";
/// ISO 3166-1 country code.
pub const COUNTRY_CODE: &str = "CountryCode";
/// BCP 47 / ISO 639 language tag.
pub const LANGUAGE_TAG: &str = "LanguageTag";
/// ISO 4217 currency code.
pub const CURRENCY: &str = "Currency";
/// Exact monetary amount (`Decimal` + `Currency`).
pub const MONEY: &str = "Money";
/// ISO 13616 International Bank Account Number.
pub const IBAN: &str = "Iban";
/// ISO 9362 Bank Identifier Code.
pub const BIC: &str = "Bic";
/// RFC 9562 Universally Unique Identifier (v4/v7).
pub const UUID: &str = "Uuid";
/// Lexicographically sortable 128-bit ULID.
pub const ULID: &str = "Ulid";
/// RFC 3986 Uniform Resource Locator.
pub const URL: &str = "Url";
/// IPv4 or IPv6 network address.
pub const IP_ADDR: &str = "IpAddr";
/// CIDR network prefix.
pub const CIDR: &str = "Cidr";
/// IEEE 802 MAC address.
pub const MAC_ADDR: &str = "MacAddr";
/// RFC 1123 network hostname.
pub const HOSTNAME: &str = "Hostname";
/// `SemVer` 2.0.0 version identifier.
pub const SEMVER: &str = "SemVer";
/// RFC 2045/6838 MIME media type.
pub const MIME_TYPE: &str = "MimeType";
/// Structured JSON value.
pub const JSON: &str = "Json";

/// Single-source-of-truth documentation metadata for a PRPL core or built-in domain type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrimitiveTypeDoc {
    /// Canonical type name.
    pub name: &'static str,
    /// High-level group (Numeric, Temporal, Text & Bytes, ISO Domain, Core).
    pub category: &'static str,
    /// Bit width and zero-GC arena/stack layout.
    pub layout: &'static str,
    /// Value range or governing standard.
    pub range_or_standard: &'static str,
    /// Concise explanation of semantics and memory behavior.
    pub summary: &'static str,
    /// Short idiomatic PRPL example.
    pub example: &'static str,
}

/// Shared registry consumed by `prpl-lsp` hover/completion and site documentation generators.
pub const PRIMITIVE_TYPE_DOCS: &[PrimitiveTypeDoc] = &[
    PrimitiveTypeDoc {
        name: INT,
        category: "Numeric",
        layout: "64-bit signed stack/register value (zero heap)",
        range_or_standard: "-9,223,372,036,854,775,808 .. 9,223,372,036,854,775,807",
        summary: "Default 64-bit signed integer with checked overflow (F002) and optional refinement bounds `int(lo, hi)`.",
        example: "let port: int(1, 65535) = 8080",
    },
    PrimitiveTypeDoc {
        name: I8,
        category: "Numeric",
        layout: "8-bit signed stack/register value (zero heap)",
        range_or_standard: "-128 .. 127",
        summary: "8-bit signed integer with checked arithmetic and explicit widening/narrowing.",
        example: "let delta: i8 = -12",
    },
    PrimitiveTypeDoc {
        name: I16,
        category: "Numeric",
        layout: "16-bit signed stack/register value (zero heap)",
        range_or_standard: "-32,768 .. 32,767",
        summary: "16-bit signed integer with checked arithmetic.",
        example: "let sample: i16 = 1024",
    },
    PrimitiveTypeDoc {
        name: I32,
        category: "Numeric",
        layout: "32-bit signed stack/register value (zero heap)",
        range_or_standard: "-2,147,483,648 .. 2,147,483,647",
        summary: "32-bit signed integer for compact binary protocols and SIMD buffers.",
        example: "let offset: i32 = 4096",
    },
    PrimitiveTypeDoc {
        name: I64,
        category: "Numeric",
        layout: "64-bit signed stack/register value (zero heap)",
        range_or_standard: "-2^63 .. 2^63 - 1",
        summary: "Explicit 64-bit signed integer alias of `int` with checked overflow.",
        example: "let seq: i64 = 1_000_000",
    },
    PrimitiveTypeDoc {
        name: I128,
        category: "Numeric",
        layout: "128-bit signed stack/arena value (zero heap)",
        range_or_standard: "-2^127 .. 2^127 - 1",
        summary: "Wide 128-bit signed integer for high-precision counters, nanosecond deltas, and fixed-point scaling.",
        example: "let ledger_units: i128 = 100_000_000_000_000",
    },
    PrimitiveTypeDoc {
        name: I256,
        category: "Numeric",
        layout: "256-bit signed stack/arena value (4x64-bit limbs, zero heap)",
        range_or_standard: "-2^255 .. 2^255 - 1",
        summary: "Wide 256-bit signed integer for cryptographic, ledger, and scientific arithmetic without heap BigInt.",
        example: "let acc: i256 = 0",
    },
    PrimitiveTypeDoc {
        name: I512,
        category: "Numeric",
        layout: "512-bit signed stack/arena value (8x64-bit limbs, zero heap)",
        range_or_standard: "-2^511 .. 2^511 - 1",
        summary: "Wide 512-bit signed integer for exact intermediate products, cryptography, and proofs without heap BigInt.",
        example: "let acc: i512 = 0",
    },
    PrimitiveTypeDoc {
        name: U8,
        category: "Numeric",
        layout: "8-bit unsigned stack/register value (zero heap)",
        range_or_standard: "0 .. 255",
        summary: "Unsigned byte integer for binary protocols, SQ8 quantization, and pixel buffers.",
        example: "let tag: u8 = 0x7f",
    },
    PrimitiveTypeDoc {
        name: U16,
        category: "Numeric",
        layout: "16-bit unsigned stack/register value (zero heap)",
        range_or_standard: "0 .. 65,535",
        summary: "Unsigned 16-bit integer for network ports and compact indices.",
        example: "let port: u16 = 443",
    },
    PrimitiveTypeDoc {
        name: U32,
        category: "Numeric",
        layout: "32-bit unsigned stack/register value (zero heap)",
        range_or_standard: "0 .. 4,294,967,295",
        summary: "Unsigned 32-bit integer for CRC32 checksums, IPv4 addresses, and vector IDs.",
        example: "let crc: u32 = 0xdeadbeef",
    },
    PrimitiveTypeDoc {
        name: U64,
        category: "Numeric",
        layout: "64-bit unsigned stack/register value (zero heap)",
        range_or_standard: "0 .. 18,446,744,073,709,551,615",
        summary: "Unsigned 64-bit integer for bitmasks, hashes, and lossless JSON IDs.",
        example: "let id: u64 = 18446744073709551615",
    },
    PrimitiveTypeDoc {
        name: U128,
        category: "Numeric",
        layout: "128-bit unsigned stack/arena value (zero heap)",
        range_or_standard: "0 .. 2^128 - 1",
        summary: "Unsigned 128-bit integer for UUIDs, IPv6 addresses, and 128-bit hashes.",
        example: "let trace_hi: u128 = 0",
    },
    PrimitiveTypeDoc {
        name: U256,
        category: "Numeric",
        layout: "256-bit unsigned stack/arena value (4x64-bit limbs, zero heap)",
        range_or_standard: "0 .. 2^256 - 1",
        summary: "Unsigned 256-bit integer for SHA-256 digests, cryptographic keys, and ledger values.",
        example: "let digest_num: u256 = 0",
    },
    PrimitiveTypeDoc {
        name: U512,
        category: "Numeric",
        layout: "512-bit unsigned stack/arena value (8x64-bit limbs, zero heap)",
        range_or_standard: "0 .. 2^512 - 1",
        summary: "Unsigned 512-bit integer for SHA-512 digests, RSA/EC intermediate products, and wide bitmasks.",
        example: "let digest_512: u512 = 0",
    },
    PrimitiveTypeDoc {
        name: ISIZE,
        category: "Numeric",
        layout: "Pointer-sized signed value (zero heap)",
        range_or_standard: "target signed pointer min .. target signed pointer max",
        summary: "Architecture-width signed index for offsets and distances.",
        example: "let delta: isize = -1",
    },
    PrimitiveTypeDoc {
        name: USIZE,
        category: "Numeric",
        layout: "Pointer-sized unsigned value (zero heap)",
        range_or_standard: "0 .. target pointer max",
        summary: "Architecture-width unsigned index for slice lengths and memory offsets.",
        example: "let n: usize = 1024",
    },
    PrimitiveTypeDoc {
        name: FLOAT,
        category: "Numeric",
        layout: "64-bit IEEE-754 double (zero heap)",
        range_or_standard: "IEEE-754 binary64 (supports compile-time `<unit>`)",
        summary: "Default 64-bit floating-point number with optional zero-cost compile-time physical units.",
        example: "let speed: float<m/s> = 10.0<m> / 2.0<s>",
    },
    PrimitiveTypeDoc {
        name: F16,
        category: "Numeric",
        layout: "16-bit IEEE-754 half float (zero heap)",
        range_or_standard: "IEEE-754 binary16",
        summary: "Compact 16-bit float for GPU kernels and vector embeddings.",
        example: "let w: f16 = 0.5",
    },
    PrimitiveTypeDoc {
        name: BF16,
        category: "Numeric",
        layout: "16-bit Brain float (zero heap)",
        range_or_standard: "bfloat16 (8-bit exponent, 7-bit mantissa)",
        summary: "ML/AI 16-bit float preserving `f32` dynamic range.",
        example: "let act: bf16 = 1.0",
    },
    PrimitiveTypeDoc {
        name: F32,
        category: "Numeric",
        layout: "32-bit IEEE-754 single float (zero heap)",
        range_or_standard: "IEEE-754 binary32",
        summary: "32-bit float for SIMD vector search, audio, and graphics.",
        example: "let vec: f32[1536] = ...",
    },
    PrimitiveTypeDoc {
        name: F64,
        category: "Numeric",
        layout: "64-bit IEEE-754 double (zero heap)",
        range_or_standard: "IEEE-754 binary64",
        summary: "Explicit 64-bit float alias of `float`.",
        example: "let pi: f64 = 3.141592653589793",
    },
    PrimitiveTypeDoc {
        name: F128,
        category: "Numeric",
        layout: "128-bit IEEE-754 quad float (zero heap)",
        range_or_standard: "IEEE-754 binary128 (~34 decimal digits)",
        summary: "Quad-precision floating point for scientific computing and high-accuracy numerical solvers.",
        example: "let eps: f128 = 1.0e-30",
    },
    PrimitiveTypeDoc {
        name: DECIMAL,
        category: "Numeric",
        layout: "128-bit scaled integer `{ mantissa: i128, scale: u8 }` (zero heap)",
        range_or_standard: "Exact base-10 fixed-point (28-38 digits)",
        summary: "Exact decimal arithmetic with zero IEEE-754 binary rounding drift for finance and billing.",
        example: "let total: Decimal = Decimal.parse(\"19.99\")",
    },
    PrimitiveTypeDoc {
        name: TEXT,
        category: "Text & Bytes",
        layout: "UTF-8 slice `{ ptr, len }` in active request arena (O(1) reset)",
        range_or_standard: "Valid UTF-8; optional length bounds `text(min, max)`",
        summary: "Immutable UTF-8 string allocated in the scoped arena and reclaimed in O(1) on return.",
        example: "let name: text(1, 64) = \"prpl\"",
    },
    PrimitiveTypeDoc {
        name: BYTES,
        category: "Text & Bytes",
        layout: "Raw byte slice `{ ptr, len }` in active arena (O(1) reset)",
        range_or_standard: "Arbitrary 8-bit binary payload",
        summary: "Zero-copy binary byte slice for sockets, hashing, compression, and file chunks.",
        example: "let payload: bytes = fs.read_bytes(\"frame.bin\") or exit",
    },
    PrimitiveTypeDoc {
        name: CHAR,
        category: "Text & Bytes",
        layout: "32-bit Unicode scalar value (zero heap)",
        range_or_standard: "Unicode scalar U+0000..U+D7FF, U+E000..U+10FFFF",
        summary: "Single validated Unicode scalar value.",
        example: "let sep: char = ','",
    },
    PrimitiveTypeDoc {
        name: BOOL,
        category: "Core",
        layout: "1-byte boolean (zero heap)",
        range_or_standard: "`true` or `false`",
        summary: "Strict boolean value; no implicit integer truthiness.",
        example: "let ok: bool = true",
    },
    PrimitiveTypeDoc {
        name: INSTANT,
        category: "Temporal",
        layout: "64-bit monotonic nanoseconds (zero heap)",
        range_or_standard: "CLOCK_MONOTONIC (never jumps backward)",
        summary: "Monotonic clock point for elapsed timing and deadlines; cannot mix with wall-clock `Timestamp`.",
        example: "let t0: Instant = time.Instant.now()",
    },
    PrimitiveTypeDoc {
        name: DURATION,
        category: "Temporal",
        layout: "64-bit signed nanoseconds (zero heap)",
        range_or_standard: "Typed time interval",
        summary: "Type-safe elapsed interval with unit constructors (`from_ms`, `from_secs`, `from_hours`).",
        example: "let timeout: Duration = time.Duration.from_ms(250)",
    },
    PrimitiveTypeDoc {
        name: TIMESTAMP,
        category: "Temporal",
        layout: "64-bit UTC Unix epoch nanoseconds (zero heap)",
        range_or_standard: "UTC Unix epoch / RFC 3339",
        summary: "Wall-clock UTC instant for logs, database rows, and wire protocols.",
        example: "let ts: Timestamp = time.Timestamp.now()",
    },
    PrimitiveTypeDoc {
        name: DATE,
        category: "Temporal",
        layout: "32-bit packed Gregorian day count (zero heap)",
        range_or_standard: "ISO 8601 `YYYY-MM-DD`",
        summary: "Calendar date without time-of-day or timezone ambiguity.",
        example: "let d: Date = time.Date.parse(\"2026-12-20\") or exit",
    },
    PrimitiveTypeDoc {
        name: TIME,
        category: "Temporal",
        layout: "64-bit nanoseconds since midnight (zero heap)",
        range_or_standard: "ISO 8601 `HH:MM:SS.nnnnnnnnn`",
        summary: "Wall-clock time of day without date or timezone.",
        example: "let t: Time = time.Time.parse(\"09:30:00\") or exit",
    },
    PrimitiveTypeDoc {
        name: DATETIME,
        category: "Temporal",
        layout: "Packed `{ date, time, offset_sec }` (zero heap)",
        range_or_standard: "RFC 3339 / ISO 8601",
        summary: "Calendar date and time with UTC or explicit offset and zero-allocation arena formatting.",
        example: "let dt: DateTime = time.DateTime.parse(\"2026-12-20T09:30:00Z\") or exit",
    },
    PrimitiveTypeDoc {
        name: EMAIL,
        category: "ISO Domain",
        layout: "Arena-validated UTF-8 slice",
        range_or_standard: "RFC 5322 / RFC 5321",
        summary: "Built-in validated email address type eliminating ad-hoc regexes.",
        example: "let contact: Email = Email.parse(\"ops@sndv.xyz\") or exit",
    },
    PrimitiveTypeDoc {
        name: E164,
        category: "ISO Domain",
        layout: "Arena-validated UTF-8 slice",
        range_or_standard: "ITU-T E.164 (`+` and up to 15 digits)",
        summary: "Built-in validated international telephone number.",
        example: "let phone: E164 = E164.parse(\"+4930123456\") or exit",
    },
    PrimitiveTypeDoc {
        name: POSTAL_ADDRESS,
        category: "ISO Domain",
        layout: "Arena-allocated structured record",
        range_or_standard: "ISO 19160 structured postal address",
        summary: "Built-in structured postal address (`street`, `city`, `region`, `postal_code`, `country: CountryCode`).",
        example: "let addr: PostalAddress = ...",
    },
    PrimitiveTypeDoc {
        name: COUNTRY_CODE,
        category: "ISO Domain",
        layout: "2-byte ASCII code (zero heap)",
        range_or_standard: "ISO 3166-1 alpha-2",
        summary: "Validated two-letter ISO country code.",
        example: "let cc: CountryCode = CountryCode.parse(\"BG\") or exit",
    },
    PrimitiveTypeDoc {
        name: CURRENCY,
        category: "ISO Domain",
        layout: "3-byte ASCII code (zero heap)",
        range_or_standard: "ISO 4217",
        summary: "Validated three-letter ISO currency code.",
        example: "let eur: Currency = Currency.parse(\"EUR\") or exit",
    },
    PrimitiveTypeDoc {
        name: MONEY,
        category: "ISO Domain",
        layout: "`{ amount: Decimal, currency: Currency }` (zero heap)",
        range_or_standard: "Exact `Decimal` + ISO 4217 `Currency`",
        summary: "Currency-tagged monetary value rejecting cross-currency addition at runtime/compile time.",
        example: "let price: Money = Money.of(Decimal.parse(\"49.99\"), \"EUR\") or exit",
    },
    PrimitiveTypeDoc {
        name: IBAN,
        category: "ISO Domain",
        layout: "Arena-validated UTF-8 slice",
        range_or_standard: "ISO 13616 with Mod-97 checksum",
        summary: "Validated International Bank Account Number.",
        example: "let acct: Iban = Iban.parse(\"DE89370400440532013000\") or exit",
    },
    PrimitiveTypeDoc {
        name: UUID,
        category: "ISO Domain",
        layout: "128-bit value (zero heap)",
        range_or_standard: "RFC 9562 (UUIDv4 / UUIDv7)",
        summary: "128-bit universally unique identifier with zero-allocation formatting.",
        example: "let req_id: Uuid = Uuid.v7()",
    },
    PrimitiveTypeDoc {
        name: URL,
        category: "ISO Domain",
        layout: "Arena-validated parsed URL slice",
        range_or_standard: "RFC 3986",
        summary: "Validated URL with scheme, host, port, path, and query accessors.",
        example: "let endpoint: Url = Url.parse(\"https://prpl.sndv.xyz/\") or exit",
    },
    PrimitiveTypeDoc {
        name: IP_ADDR,
        category: "ISO Domain",
        layout: "Tagged 4-byte IPv4 / 16-byte IPv6 (zero heap)",
        range_or_standard: "RFC 791 / RFC 8200",
        summary: "Validated IPv4 or IPv6 network address.",
        example: "let ip: IpAddr = IpAddr.parse(\"127.0.0.1\") or exit",
    },
    PrimitiveTypeDoc {
        name: DATA,
        category: "Core",
        layout: "Opaque arena buffer requiring `as T` validation",
        range_or_standard: "Untrusted external boundary payload",
        summary: "Opaque input returned by `read(...)` that must be validated via `as T` before field access.",
        example: "let cfg = read(\"config.json\") as Config or exit",
    },
];

/// Look up single-source-of-truth documentation for a PRPL core, temporal, or ISO domain type.
pub fn lookup_type_doc(name: &str) -> Option<&'static PrimitiveTypeDoc> {
    PRIMITIVE_TYPE_DOCS.iter().find(|doc| doc.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_doc_registry_covers_wide_numerics_temporal_and_iso_types() {
        for name in [
            I8,
            I128,
            I256,
            I512,
            U8,
            U128,
            U256,
            U512,
            F16,
            BF16,
            F128,
            DECIMAL,
            BYTES,
            CHAR,
            INSTANT,
            DURATION,
            TIMESTAMP,
            DATE,
            TIME,
            DATETIME,
            EMAIL,
            E164,
            POSTAL_ADDRESS,
            CURRENCY,
            MONEY,
            IBAN,
            UUID,
            URL,
            IP_ADDR,
        ] {
            let doc = lookup_type_doc(name).unwrap_or_else(|| panic!("missing TypeDoc for {name}"));
            assert!(!doc.summary.is_empty());
            assert!(!doc.layout.is_empty());
            assert!(!doc.example.is_empty());
        }
    }
}
