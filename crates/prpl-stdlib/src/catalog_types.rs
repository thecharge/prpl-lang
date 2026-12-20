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
