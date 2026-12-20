//! Canonical `std/decimal` and `std/iso` catalog member specifications.

use crate::catalog::{StdMemberSpec, std_m};

pub(crate) const DECIMAL_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "parse",
        "decimal.parse(raw: text): text or ValidationError",
        "Parse and validate an exact base-10 decimal string.",
    ),
    std_m(
        "add",
        "decimal.add(a: text, b: text): text or ValidationError",
        "Add two exact base-10 decimals without IEEE-754 float drift.",
    ),
    std_m(
        "sub",
        "decimal.sub(a: text, b: text): text or ValidationError",
        "Subtract two exact base-10 decimals.",
    ),
    std_m(
        "mul",
        "decimal.mul(a: text, b: text): text or ValidationError",
        "Multiply two exact base-10 decimals.",
    ),
    std_m(
        "div",
        "decimal.div(a: text, b: text, scale: int): text or ValidationError",
        "Divide two exact decimals rounded half-away-from-zero to `scale` digits.",
    ),
    std_m(
        "round",
        "decimal.round(raw: text, scale: int): text or ValidationError",
        "Round an exact decimal half-away-from-zero to `scale` fractional digits.",
    ),
    std_m(
        "cmp",
        "decimal.cmp(a: text, b: text): int or ValidationError",
        "Compare two exact decimals numerically (`-1`, `0`, or `1`).",
    ),
    std_m(
        "from_int",
        "decimal.from_int(n: int): text",
        "Convert a 64-bit integer to an exact decimal string.",
    ),
    std_m(
        "to_float",
        "decimal.to_float(raw: text): float or ValidationError",
        "Convert an exact decimal string to a 64-bit float.",
    ),
];

pub(crate) const ISO_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "email",
        "iso.email(raw: text): text or ValidationError",
        "Validate and normalize an RFC 5322 email address.",
    ),
    std_m(
        "e164",
        "iso.e164(raw: text): text or ValidationError",
        "Validate an ITU-T E.164 international telephone number.",
    ),
    std_m(
        "country_code",
        "iso.country_code(raw: text): text or ValidationError",
        "Validate and uppercase an ISO 3166-1 alpha-2 country code.",
    ),
    std_m(
        "currency",
        "iso.currency(raw: text): text or ValidationError",
        "Validate and uppercase an ISO 4217 currency code.",
    ),
    std_m(
        "iban",
        "iso.iban(raw: text): text or ValidationError",
        "Validate and normalize an ISO 13616 IBAN using Mod-97 checksum verification.",
    ),
    std_m(
        "uuid",
        "iso.uuid(raw: text): text or ValidationError",
        "Validate and lowercase an RFC 9562 UUID.",
    ),
    std_m(
        "uuid_v7",
        "iso.uuid_v7(): text",
        "Generate a time-ordered RFC 9562 UUIDv7 (48-bit Unix ms + CSPRNG).",
    ),
    std_m(
        "uuid_v4",
        "iso.uuid_v4(): text",
        "Generate a random RFC 9562 UUIDv4 from the OS CSPRNG.",
    ),
    std_m(
        "url",
        "iso.url(raw: text): text or ValidationError",
        "Validate an RFC 3986 HTTP/HTTPS URL.",
    ),
    std_m(
        "ip_addr",
        "iso.ip_addr(raw: text): text or ValidationError",
        "Validate an IPv4 or IPv6 network address.",
    ),
    std_m(
        "semver",
        "iso.semver(raw: text): text or ValidationError",
        "Validate a SemVer 2.0.0 version string.",
    ),
];

pub(crate) const MAP_MEMBERS: &[StdMemberSpec] = &[
    std_m("new", "map.new(): record", "Create an empty ordered map."),
    std_m(
        "set",
        "map.set(m: record, key: text, val: any): record",
        "Return a map with `key` mapped to `val`, preserving insertion order.",
    ),
    std_m(
        "get",
        "map.get(m: record, key: text): any?",
        "Return the value stored at `key`, or `null` if absent.",
    ),
    std_m(
        "has",
        "map.has(m: record, key: text): bool",
        "Return `true` when `key` exists in `m`.",
    ),
    std_m(
        "remove",
        "map.remove(m: record, key: text): record",
        "Return a map with `key` removed.",
    ),
    std_m(
        "keys",
        "map.keys(m: record): text[]",
        "Return all keys in insertion order.",
    ),
    std_m(
        "values",
        "map.values(m: record): any[]",
        "Return all values in insertion order.",
    ),
    std_m(
        "len",
        "map.len(m: record): int",
        "Return the number of entries in `m`.",
    ),
    std_m(
        "merge",
        "map.merge(a: record, b: record): record",
        "Return a map combining `a` with entries from `b` overriding conflicts.",
    ),
];

pub(crate) const SET_MEMBERS: &[StdMemberSpec] = &[
    std_m("new", "set.new(): any[]", "Create an empty ordered set."),
    std_m(
        "from_list",
        "set.from_list(xs: any[]): any[]",
        "Create an ordered deduplicated set preserving first-seen order.",
    ),
    std_m(
        "add",
        "set.add(s: any[], item: any): any[]",
        "Return a set containing `item` without duplicates.",
    ),
    std_m(
        "remove",
        "set.remove(s: any[], item: any): any[]",
        "Return a set with `item` removed.",
    ),
    std_m(
        "has",
        "set.has(s: any[], item: any): bool",
        "Return `true` when `item` is present in `s`.",
    ),
    std_m(
        "len",
        "set.len(s: any[]): int",
        "Return the number of unique items in `s`.",
    ),
    std_m(
        "union",
        "set.union(a: any[], b: any[]): any[]",
        "Return the ordered union of `a` and `b`.",
    ),
    std_m(
        "intersection",
        "set.intersection(a: any[], b: any[]): any[]",
        "Return items present in both `a` and `b`.",
    ),
    std_m(
        "difference",
        "set.difference(a: any[], b: any[]): any[]",
        "Return items present in `a` and not in `b`.",
    ),
];

pub(crate) const BUF_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "new",
        "buf.new(): any[]",
        "Create an empty growable list buffer.",
    ),
    std_m(
        "push",
        "buf.push(b: any[], item: any): any[]",
        "Append `item` to `b` and return the updated buffer.",
    ),
    std_m(
        "extend",
        "buf.extend(b: any[], items: any[]): any[]",
        "Append all elements of `items` to `b`.",
    ),
    std_m(
        "len",
        "buf.len(b: any[]): int",
        "Return the number of buffered items.",
    ),
    std_m(
        "is_empty",
        "buf.is_empty(b: any[]): bool",
        "Return `true` when the buffer has zero items.",
    ),
    std_m(
        "freeze",
        "buf.freeze(b: any[]): any[]",
        "Freeze the buffer into an immutable list value.",
    ),
    std_m(
        "text_new",
        "buf.text_new(): text[]",
        "Create an empty arena-backed text builder.",
    ),
    std_m(
        "text_push",
        "buf.text_push(b: text[], part: text): text[]",
        "Append a text chunk to the text builder.",
    ),
    std_m(
        "text_finish",
        "buf.text_finish(b: text[]): text",
        "Join all buffered chunks into one text string in a single pass.",
    ),
];

pub(crate) const ONCE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "new",
        "once.new(): record",
        "Create an uninitialized single-assignment cell.",
    ),
    std_m(
        "is_set",
        "once.is_set(cell: record): bool",
        "Return `true` when `cell` has been initialized.",
    ),
    std_m(
        "set",
        "once.set(cell: record, val: any): record",
        "Initialize `cell` with `val` if unset; subsequent calls keep the first value.",
    ),
    std_m(
        "get",
        "once.get(cell: record): any?",
        "Return the initialized value, or `null` if unset.",
    ),
    std_m(
        "get_or",
        "once.get_or(cell: record, fallback: any): any",
        "Return the initialized value, or `fallback` if unset.",
    ),
];

pub(crate) const POOL_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "new",
        "pool.new(capacity: int): record",
        "Create a bounded reusable object pool with maximum `capacity`.",
    ),
    std_m(
        "release",
        "pool.release(p: record, item: any): record",
        "Return `item` to `p` when below capacity; drops excess safely.",
    ),
    std_m(
        "acquire",
        "pool.acquire(p: record): record",
        "Pop an idle item from `p`, returning `{ hit, value, pool }`.",
    ),
    std_m(
        "len",
        "pool.len(p: record): int",
        "Return the number of idle items currently stored in `p`.",
    ),
    std_m(
        "capacity",
        "pool.capacity(p: record): int",
        "Return the maximum capacity configured for `p`.",
    ),
];

pub(crate) const BYTES_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "from_text",
        "bytes.from_text(s: text): int[]",
        "Convert UTF-8 text into a list of byte values (`0..255`).",
    ),
    std_m(
        "to_text",
        "bytes.to_text(bs: int[]): text",
        "Decode a list of byte values into UTF-8 text.",
    ),
    std_m(
        "to_hex",
        "bytes.to_hex(bs: int[]): text",
        "Encode a byte list as lowercase hexadecimal text.",
    ),
    std_m(
        "from_hex",
        "bytes.from_hex(hex: text): int[] or ValidationError",
        "Decode a hexadecimal string into a byte list.",
    ),
    std_m("len", "bytes.len(bs: int[]): int", "Return the byte count."),
    std_m(
        "slice",
        "bytes.slice(bs: int[], start: int, end: int): int[]",
        "Return a clamped byte subslice `[start, end)`.",
    ),
    std_m(
        "concat",
        "bytes.concat(a: int[], b: int[]): int[]",
        "Concatenate two byte lists.",
    ),
    std_m(
        "eq",
        "bytes.eq(a: int[], b: int[]): bool",
        "Return `true` when two byte lists have identical lengths and bytes.",
    ),
    std_m(
        "crc32",
        "bytes.crc32(bs: int[]): int",
        "Compute the IEEE 802.3 CRC-32 checksum over a byte list.",
    ),
    std_m(
        "char_code",
        "bytes.char_code(s: text): int",
        "Return the Unicode scalar code point of the first character, or `-1` if empty.",
    ),
    std_m(
        "from_char_code",
        "bytes.from_char_code(cp: int): text",
        "Encode a Unicode scalar code point to single-character UTF-8 text.",
    ),
];

pub(crate) const CRYPTO_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "sha256",
        "crypto.sha256(data: text): text",
        "Compute the lowercase hex FIPS 180-4 SHA-256 digest.",
    ),
    std_m(
        "hmac_sha256",
        "crypto.hmac_sha256(key: text, data: text): text",
        "Compute the lowercase hex RFC 2104 HMAC-SHA256 authentication tag.",
    ),
    std_m(
        "hkdf_sha256",
        "crypto.hkdf_sha256(ikm: text, salt: text, info: text, len: int): text or ValidationError",
        "Derive `len` bytes of key material using RFC 5869 HKDF-SHA256 (returned as hex).",
    ),
    std_m(
        "encrypt",
        "crypto.encrypt(key_hex: text, nonce_hex: text, plaintext: text, aad: text): text or ValidationError",
        "Encrypt and authenticate UTF-8 plaintext with RFC 8439 ChaCha20-Poly1305 AEAD.",
    ),
    std_m(
        "decrypt",
        "crypto.decrypt(key_hex: text, nonce_hex: text, sealed_hex: text, aad: text): text or ValidationError",
        "Verify tag in constant time and decrypt RFC 8439 ChaCha20-Poly1305 ciphertext.",
    ),
    std_m(
        "constant_time_eq",
        "crypto.constant_time_eq(a: text, b: text): bool",
        "Compare two secrets or MAC tags in constant time.",
    ),
    std_m(
        "random_hex",
        "crypto.random_hex(byte_len: int): text or ValidationError",
        "Generate `byte_len` cryptographically secure random bytes as lowercase hex.",
    ),
];

pub(crate) const BPE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "load",
        "bpe.load(path: text): int",
        "Load a Hugging Face tokenizer.json or flat { vocab, merges } file into slot 0 and return vocab size.",
    ),
    std_m(
        "load_handle",
        "bpe.load_handle(path: text): int",
        "Load a Hugging Face tokenizer.json into a new multi-model slot and return its handle ID (>= 0).",
    ),
    std_m(
        "vocab_size",
        "bpe.vocab_size(): int",
        "Return the number of tokens in the loaded default BPE vocabulary.",
    ),
    std_m(
        "encode",
        "bpe.encode(input: text): list<int>",
        "Encode arbitrary UTF-8 text into Hugging Face Byte-Level BPE token IDs.",
    ),
    std_m(
        "encode_with",
        "bpe.encode_with(handle: int, input: text): list<int>",
        "Encode UTF-8 text using a specific multi-model BPE tokenizer handle.",
    ),
    std_m(
        "encode_flat",
        "bpe.encode_flat(joined: text, sep: text): list<int>",
        "Encode sep-delimited text lines into one flat token-ID list with -1 separators.",
    ),
    std_m(
        "decode",
        "bpe.decode(ids: list<int>): text",
        "Decode BPE token IDs back into exact original UTF-8 text.",
    ),
    std_m(
        "decode_with",
        "bpe.decode_with(handle: int, ids: list<int>): text",
        "Decode BPE token IDs using a specific multi-model BPE tokenizer handle.",
    ),
];

pub(crate) const ENCODING_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "base64_encode",
        "encoding.base64_encode(s: text): text",
        "Encode UTF-8 text as RFC 4648 standard Base64.",
    ),
    std_m(
        "base64_decode",
        "encoding.base64_decode(s: text): text or ValidationError",
        "Decode RFC 4648 standard Base64 into UTF-8 text.",
    ),
    std_m(
        "base64url_encode",
        "encoding.base64url_encode(s: text): text",
        "Encode UTF-8 text as RFC 4648 Section 5 URL-safe unpadded Base64.",
    ),
    std_m(
        "base64url_decode",
        "encoding.base64url_decode(s: text): text or ValidationError",
        "Decode RFC 4648 Section 5 URL-safe Base64 into UTF-8 text.",
    ),
    std_m(
        "base32_encode",
        "encoding.base32_encode(s: text): text",
        "Encode UTF-8 text as RFC 4648 Base32.",
    ),
    std_m(
        "base32_decode",
        "encoding.base32_decode(s: text): text or ValidationError",
        "Decode RFC 4648 Base32 into UTF-8 text.",
    ),
    std_m(
        "hex_encode",
        "encoding.hex_encode(s: text): text",
        "Encode UTF-8 text as lowercase hexadecimal.",
    ),
    std_m(
        "hex_decode",
        "encoding.hex_decode(s: text): text or ValidationError",
        "Decode hexadecimal string into UTF-8 text.",
    ),
    std_m(
        "basic_auth",
        "encoding.basic_auth(user: text, password: text): text",
        "Format an RFC 7617 HTTP Basic Authorization header value.",
    ),
];
