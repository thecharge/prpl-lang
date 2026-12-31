//! Canonical `std/decimal` and `std/iso` catalog member specifications.

use crate::catalog::{StdMemberSpec, std_m};

pub(crate) const GPU_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "run",
        "gpu.run(kernel, count: int, ...args): void",
        "Run a pure @gpu kernel for each index on the host.",
    ),
    std_m(
        "dispatch",
        "gpu.dispatch(provider: text, kernel, count: int, ...args): record",
        "Run and return requested, provider, count and reason. Use auto for fallback or cpu to select the host.",
    ),
];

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
        "language_tag",
        "iso.language_tag(raw: text): text or ValidationError",
        "Check an ASCII language of two or three letters with optional script and region.",
    ),
    std_m(
        "ulid",
        "iso.ulid(raw: text): text or ValidationError",
        "Check 26 Crockford digits and reject overflow before converting to uppercase.",
    ),
    std_m(
        "cidr",
        "iso.cidr(raw: text): text or ValidationError",
        "Check an IPv4 or IPv6 address and its prefix length without masking host bits.",
    ),
    std_m(
        "mac_addr",
        "iso.mac_addr(raw: text): text or ValidationError",
        "Normalize six hexadecimal octets with consistent colon or hyphen separators.",
    ),
    std_m(
        "hostname",
        "iso.hostname(raw: text): text or ValidationError",
        "Lowercase an ASCII DNS host with labels of up to 63 characters.",
    ),
    std_m(
        "mime_type",
        "iso.mime_type(raw: text): text or ValidationError",
        "Check a type and subtype without parameters and return lowercase text.",
    ),
    std_m(
        "phone",
        "iso.phone(raw: text): Phone or ValidationError",
        "Separate an assigned geographic calling code from the remaining digits.",
    ),
    std_m(
        "iban_info",
        "iso.iban_info(raw: text): Iban or ValidationError",
        "Return the assigned country, check digits and basic account number after Mod-97 validation.",
    ),
    std_m(
        "bic",
        "iso.bic(raw: text): text or ValidationError",
        "Normalize an 8 or 11 character business identifier with an assigned country.",
    ),
    std_m(
        "bic_info",
        "iso.bic_info(raw: text): Bic or ValidationError",
        "Read a business identifier with an optional branch.",
    ),
    std_m(
        "email_info",
        "iso.email_info(raw: text): Email or ValidationError",
        "Preserve the local part and lowercase the domain of a simple ASCII mailbox.",
    ),
    std_m(
        "uuid_info",
        "iso.uuid_info(raw: text): Uuid or ValidationError",
        "Read versions 1 to 8 with the RFC variant.",
    ),
    std_m(
        "url_info",
        "iso.url_info(raw: text): Url or ValidationError",
        "Split a basic HTTP or HTTPS address without decoding escapes.",
    ),
    std_m(
        "ip_info",
        "iso.ip_info(raw: text): IpAddress or ValidationError",
        "Read the network order bytes and address version.",
    ),
    std_m(
        "semver_info",
        "iso.semver_info(raw: text): Version or ValidationError",
        "Check the numeric core, prerelease identifiers and build metadata.",
    ),
    std_m(
        "semver_compare",
        "iso.semver_compare(left: text, right: text): int or ValidationError",
        "Compare complete versions by precedence, ignoring build metadata.",
    ),
    std_m(
        "email",
        "iso.email(raw: text): text or ValidationError",
        "Check a simple ASCII mailbox and lowercase its domain.",
    ),
    std_m(
        "e164",
        "iso.e164(raw: text): text or ValidationError",
        "Check a plus sign and 7 to 15 digits starting with a nonzero digit.",
    ),
    std_m(
        "country_code",
        "iso.country_code(raw: text): text or ValidationError",
        "Uppercase two ASCII letters without checking assignment.",
    ),
    std_m(
        "currency",
        "iso.currency(raw: text): text or ValidationError",
        "Uppercase three ASCII letters without checking assignment.",
    ),
    std_m(
        "countries",
        "iso.countries(): list<Country>",
        "List assigned countries and territories in alpha-2 order.",
    ),
    std_m(
        "country",
        "iso.country(raw: text): Country or ValidationError",
        "Look up a country by its two-letter code.",
    ),
    std_m(
        "currencies",
        "iso.currencies(): list<CurrencyInfo>",
        "List current currency, fund and special codes in alphabetic order.",
    ),
    std_m(
        "currency_info",
        "iso.currency_info(raw: text): CurrencyInfo or ValidationError",
        "Look up a code and its optional minor unit count.",
    ),
    std_m(
        "country_currencies",
        "iso.country_currencies(raw: text): list<CurrencyPeriod> or ValidationError",
        "List recorded currency intervals for a country, including historical codes.",
    ),
    std_m(
        "iban",
        "iso.iban(raw: text): text or ValidationError",
        "Validate and normalize an ISO 13616 IBAN using Mod-97 checksum verification.",
    ),
    std_m(
        "uuid",
        "iso.uuid(raw: text): text or ValidationError",
        "Check the 8-4-4-4-12 hexadecimal pattern and lowercase the digits.",
    ),
    std_m(
        "uuid_v7",
        "iso.uuid_v7(): text",
        "Generate a version 7 UUID with a millisecond timestamp.",
    ),
    std_m(
        "uuid_v4",
        "iso.uuid_v4(): text",
        "Generate a version 4 UUID.",
    ),
    std_m(
        "url",
        "iso.url(raw: text): text or ValidationError",
        "Check a basic HTTP or HTTPS address and reject spaces and control characters.",
    ),
    std_m(
        "ip_addr",
        "iso.ip_addr(raw: text): text or ValidationError",
        "Validate an IPv4 or IPv6 network address.",
    ),
    std_m(
        "semver",
        "iso.semver(raw: text): text or ValidationError",
        "Check three numeric version components before the first hyphen or plus sign.",
    ),
    std_m(
        "iso8601_duration_parse",
        "iso.iso8601_duration_parse(raw: text): record or ValidationError",
        "Parse an ISO 8601 duration string (e.g. P1Y2M3DT4H5M6S) into structured fields.",
    ),
    std_m(
        "iso8601_duration_format",
        "iso.iso8601_duration_format(dur: record): text",
        "Format a structured duration record into canonical ISO 8601 duration text.",
    ),
    std_m(
        "iso8601_week_date",
        "iso.iso8601_week_date(year: int, month: int, day: int): text or ValidationError",
        "Convert a calendar date to ISO 8601 week date format (YYYY-Www-D).",
    ),
    std_m(
        "iso8601_ordinal_date",
        "iso.iso8601_ordinal_date(year: int, month: int, day: int): text or ValidationError",
        "Convert a calendar date to ISO 8601 ordinal date format (YYYY-DDD).",
    ),
    std_m(
        "subdivision",
        "iso.subdivision(raw: text): text or ValidationError",
        "Validate and canonicalize an ISO 3166-2 country subdivision code.",
    ),
    std_m(
        "language",
        "iso.language(raw: text): record or ValidationError",
        "Look up an ISO 639 language code and return its alpha-2, alpha-3, and English name.",
    ),
    std_m(
        "mod97_compute",
        "iso.mod97_compute(input: text): int or ValidationError",
        "Compute the ISO 7064 Mod 97-10 check digits (01..98) for an alphanumeric payload.",
    ),
    std_m(
        "mod97_check",
        "iso.mod97_check(input: text): bool",
        "Verify an ISO 7064 Mod 97-10 payload including its trailing two check digits.",
    ),
    std_m(
        "uuid_v5",
        "iso.uuid_v5(namespace_uuid: text, name: text): text or ValidationError",
        "Compute a deterministic RFC 9562 SHA-1 UUIDv5 from namespace UUID and name.",
    ),
    std_m(
        "ulid_new",
        "iso.ulid_new(): text or ValidationError",
        "Generate a fresh 26-character Crockford Base32 ULID.",
    ),
    std_m(
        "ip_canonical",
        "iso.ip_canonical(raw: text): text or ValidationError",
        "Parse and format an IPv4 or RFC 5952 compressed IPv6 address.",
    ),
    std_m(
        "cidr_contains",
        "iso.cidr_contains(cidr: text, ip: text): bool or ValidationError",
        "Return true when ip falls inside the IPv4 or IPv6 CIDR block.",
    ),
    std_m(
        "semver_satisfies",
        "iso.semver_satisfies(version: text, range: text): bool or ValidationError",
        "Check whether a semantic version satisfies a range (^, ~, >=, <=, >, <, =, OR, space-AND).",
    ),
];

/// Canonical method names for `std/graph`.
pub const GRAPH_NAMES: &[&str] = &[
    "new",
    "add_node",
    "add_edge",
    "neighbors",
    "affected",
    "pack",
    "len",
    "scc",
    "bidir_shortest_path",
];

pub(crate) const GRAPH_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "new",
        "graph.new(): record",
        "Create an empty hypergraph `{ nodes: [], edges: [] }`.",
    ),
    std_m(
        "add_node",
        "graph.add_node(g: record, key: text): record",
        "Return an updated hypergraph with deduplicated node `key`.",
    ),
    std_m(
        "add_edge",
        "graph.add_edge(g: record, nodes: text[], weight: int): record",
        "Add an ordered hyperedge over node keys, interning any new nodes.",
    ),
    std_m(
        "neighbors",
        "graph.neighbors(g: record, node: text): text[]",
        "Return sorted unique neighbor node keys incident via any hyperedge.",
    ),
    std_m(
        "affected",
        "graph.affected(g: record, seeds: text[]): text[]",
        "Return sorted transitive reachability closure from `seeds`.",
    ),
    std_m(
        "pack",
        "graph.pack(g: record): record",
        "Return dual-orientation CSR view `{ node_count, edge_count, incidence_count, node_offsets, edge_offsets }`.",
    ),
    std_m(
        "len",
        "graph.len(g: record): int",
        "Return the number of nodes in `g`.",
    ),
    std_m(
        "scc",
        "graph.scc(g: record): text[][]",
        "Return canonical strongly connected components (sorted nodes per component, sorted by first node).",
    ),
    std_m(
        "bidir_shortest_path",
        "graph.bidir_shortest_path(g: record, src: text, dst: text): text[]",
        "Return shortest path from src to dst using bidirectional BFS, or [] if unreachable.",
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
        "crypto.encrypt(key_hex: text, nonce_hex: text, plaintext: text, aad?: text): text or ValidationError",
        "Encrypt and authenticate UTF-8 plaintext with RFC 8439 ChaCha20-Poly1305 AEAD.",
    ),
    std_m(
        "decrypt",
        "crypto.decrypt(key_hex: text, nonce_hex: text, sealed_hex: text, aad?: text): text or ValidationError",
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
    std_m(
        "sha512",
        "crypto.sha512(data: text): text",
        "Compute the lowercase hex FIPS 180-4 SHA-512 digest.",
    ),
    std_m(
        "blake3",
        "crypto.blake3(data: text): text",
        "Compute the lowercase hex 256-bit BLAKE3 digest.",
    ),
    std_m(
        "hmac_sha512",
        "crypto.hmac_sha512(key: text, data: text): text",
        "Compute the lowercase hex RFC 2104 HMAC-SHA512 authentication tag.",
    ),
    std_m(
        "pbkdf2_sha256",
        "crypto.pbkdf2_sha256(password: text, salt: text, iterations: int, dk_len: int): text or ValidationError",
        "Derive key material using RFC 2898 PBKDF2-HMAC-SHA256 (returned as lowercase hex).",
    ),
    std_m(
        "aes256_gcm_encrypt",
        "crypto.aes256_gcm_encrypt(key_hex: text, nonce_hex: text, plaintext: text, aad?: text): text or ValidationError",
        "Encrypt and authenticate UTF-8 plaintext with NIST SP 800-38D AES-256-GCM.",
    ),
    std_m(
        "aes256_gcm_decrypt",
        "crypto.aes256_gcm_decrypt(key_hex: text, nonce_hex: text, sealed_hex: text, aad?: text): text or ValidationError",
        "Verify tag and decrypt AES-256-GCM ciphertext back into UTF-8 plaintext.",
    ),
    std_m(
        "ed25519_keygen",
        "crypto.ed25519_keygen(): record or ValidationError",
        "Generate an RFC 8032 Ed25519 keypair `{ private_hex, public_hex }`.",
    ),
    std_m(
        "ed25519_sign",
        "crypto.ed25519_sign(private_hex: text, message: text): text or ValidationError",
        "Sign message with a 32-byte hex Ed25519 private seed and return a 64-byte hex signature.",
    ),
    std_m(
        "ed25519_verify",
        "crypto.ed25519_verify(public_hex: text, message: text, sig_hex: text): bool or ValidationError",
        "Verify an RFC 8032 Ed25519 signature against a 32-byte hex public key.",
    ),
    std_m(
        "x25519_keygen",
        "crypto.x25519_keygen(): record or ValidationError",
        "Generate an RFC 7748 X25519 keypair `{ private_hex, public_hex }`.",
    ),
    std_m(
        "x25519_shared_secret",
        "crypto.x25519_shared_secret(private_hex: text, peer_public_hex: text): text or ValidationError",
        "Compute an RFC 7748 X25519 Diffie-Hellman shared secret as lowercase hex.",
    ),
    std_m(
        "random_bytes",
        "crypto.random_bytes(byte_len: int): text or ValidationError",
        "Generate `byte_len` cryptographically secure OS CSPRNG bytes as lowercase hex.",
    ),
    std_m(
        "jwt_sign_hs256",
        "crypto.jwt_sign_hs256(payload_json: text, secret: text): text or ValidationError",
        "Sign a JSON payload string as an RFC 7519 HS256 JWT.",
    ),
    std_m(
        "jwt_verify_hs256",
        "crypto.jwt_verify_hs256(token: text, secret: text): text or ValidationError",
        "Verify an RFC 7519 HS256 JWT signature and return its decoded payload JSON.",
    ),
    std_m(
        "jwt_eddsa_sign",
        "crypto.jwt_eddsa_sign(payload_json: text, private_hex: text): text or ValidationError",
        "Sign a JSON payload as an RFC 8037 EdDSA (Ed25519) compact JWT.",
    ),
    std_m(
        "jwt_eddsa_verify",
        "crypto.jwt_eddsa_verify(token: text, public_hex: text, now_unix?: int): text or ValidationError",
        "Verify an RFC 8037 EdDSA JWT and optional `exp` timestamp, returning its decoded payload JSON.",
    ),
    std_m(
        "jwks_export_ed25519",
        "crypto.jwks_export_ed25519(kid: text, public_hex: text): text or ValidationError",
        "Export a 32-byte hex Ed25519 public key as an RFC 7517 OKP JWKS JSON document.",
    ),
    std_m(
        "jwks_verify_jwt",
        "crypto.jwks_verify_jwt(jwks_json: text, kid: text, token: text, now_unix?: int): text or ValidationError",
        "Look up an Ed25519 key by `kid` in a JWKS document and verify an EdDSA JWT.",
    ),
    std_m(
        "paseto_v4_public_sign",
        "crypto.paseto_v4_public_sign(private_hex: text, message: text, footer?: text, implicit?: text): text or ValidationError",
        "Sign a message with PASETO v4.public (Ed25519 + PAE) and optional footer and implicit assertion.",
    ),
    std_m(
        "paseto_v4_public_verify",
        "crypto.paseto_v4_public_verify(public_hex: text, token: text, implicit?: text): record or ValidationError",
        "Verify a PASETO v4.public token and return `{ message, footer }`.",
    ),
    std_m(
        "paseto_v4_local_encrypt",
        "crypto.paseto_v4_local_encrypt(key_hex: text, nonce_hex: text, message: text, footer?: text, implicit?: text): text or ValidationError",
        "Encrypt and authenticate a message with PASETO v4.local (XChaCha20 + BLAKE2b).",
    ),
    std_m(
        "paseto_v4_local_decrypt",
        "crypto.paseto_v4_local_decrypt(key_hex: text, token: text, implicit?: text): record or ValidationError",
        "Authenticate and decrypt a PASETO v4.local token, returning `{ message, footer }`.",
    ),
];

pub(crate) const BPE_MEMBERS: &[StdMemberSpec] = &[
    std_m(
        "encode_pair",
        "bpe.encode_pair(handle: int, first: text, second: text): record",
        "Encode two sequences separately and return IDs, segment numbers, attention and special token masks.",
    ),
    std_m(
        "encode_literal",
        "bpe.encode_literal(handle: int, input: text): list<int>",
        "Encode the input as ordinary text even when it contains a special marker.",
    ),
    std_m(
        "offsets",
        "bpe.offsets(handle: int, input: text, original: bool): list<int>",
        "Return successive start and exclusive end byte offsets in the original or normalized input.",
    ),
    std_m(
        "close",
        "bpe.close(handle: int): bool",
        "Release a model handle. The default model and stale handles return false.",
    ),
    std_m(
        "last_error",
        "bpe.last_error(): text",
        "Read the failure stage after loading or decoding. A successful load or decode clears the stage.",
    ),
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
