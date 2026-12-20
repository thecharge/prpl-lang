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
