# `std/iso`

ISO country, currency, IBAN, BIC, UUID, ULID, CIDR, email, URL, and SemVer validators.

## When to use

Use `std/iso` to normalize and validate real-world standard identifiers.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `language_tag` | `iso.language_tag(raw: text): text or ValidationError` | Check an ASCII language of two or three letters with optional script and region. |
| `ulid` | `iso.ulid(raw: text): text or ValidationError` | Check 26 Crockford digits and reject overflow before converting to uppercase. |
| `cidr` | `iso.cidr(raw: text): text or ValidationError` | Check an IPv4 or IPv6 address and its prefix length without masking host bits. |
| `mac_addr` | `iso.mac_addr(raw: text): text or ValidationError` | Normalize six hexadecimal octets with consistent colon or hyphen separators. |
| `hostname` | `iso.hostname(raw: text): text or ValidationError` | Lowercase an ASCII DNS host with labels of up to 63 characters. |
| `mime_type` | `iso.mime_type(raw: text): text or ValidationError` | Check a type and subtype without parameters and return lowercase text. |
| `phone` | `iso.phone(raw: text): Phone or ValidationError` | Separate an assigned geographic calling code from the remaining digits. |
| `iban_info` | `iso.iban_info(raw: text): Iban or ValidationError` | Return the assigned country, check digits and basic account number after Mod-97 validation. |
| `bic` | `iso.bic(raw: text): text or ValidationError` | Normalize an 8 or 11 character business identifier with an assigned country. |
| `bic_info` | `iso.bic_info(raw: text): Bic or ValidationError` | Read a business identifier with an optional branch. |
| `email_info` | `iso.email_info(raw: text): Email or ValidationError` | Preserve the local part and lowercase the domain of a simple ASCII mailbox. |
| `uuid_info` | `iso.uuid_info(raw: text): Uuid or ValidationError` | Read versions 1 to 8 with the RFC variant. |
| `url_info` | `iso.url_info(raw: text): Url or ValidationError` | Split a basic HTTP or HTTPS address without decoding escapes. |
| `ip_info` | `iso.ip_info(raw: text): IpAddress or ValidationError` | Read the network order bytes and address version. |
| `semver_info` | `iso.semver_info(raw: text): Version or ValidationError` | Check the numeric core, prerelease identifiers and build metadata. |
| `semver_compare` | `iso.semver_compare(left: text, right: text): int or ValidationError` | Compare complete versions by precedence, ignoring build metadata. |
| `email` | `iso.email(raw: text): text or ValidationError` | Check a simple ASCII mailbox and lowercase its domain. |
| `e164` | `iso.e164(raw: text): text or ValidationError` | Check a plus sign and 7 to 15 digits starting with a nonzero digit. |
| `country_code` | `iso.country_code(raw: text): text or ValidationError` | Uppercase two ASCII letters without checking assignment. |
| `currency` | `iso.currency(raw: text): text or ValidationError` | Uppercase three ASCII letters without checking assignment. |
| `countries` | `iso.countries(): list<Country>` | List assigned countries and territories in alpha-2 order. |
| `country` | `iso.country(raw: text): Country or ValidationError` | Look up a country by its two-letter code. |
| `currencies` | `iso.currencies(): list<CurrencyInfo>` | List current currency, fund and special codes in alphabetic order. |
| `currency_info` | `iso.currency_info(raw: text): CurrencyInfo or ValidationError` | Look up a code and its optional minor unit count. |
| `country_currencies` | `iso.country_currencies(raw: text): list<CurrencyPeriod> or ValidationError` | List recorded currency intervals for a country, including historical codes. |
| `iban` | `iso.iban(raw: text): text or ValidationError` | Validate and normalize an ISO 13616 IBAN using Mod-97 checksum verification. |
| `uuid` | `iso.uuid(raw: text): text or ValidationError` | Check the 8-4-4-4-12 hexadecimal pattern and lowercase the digits. |
| `uuid_v7` | `iso.uuid_v7(): text` | Generate a version 7 UUID with a millisecond timestamp. |
| `uuid_v4` | `iso.uuid_v4(): text` | Generate a version 4 UUID. |
| `url` | `iso.url(raw: text): text or ValidationError` | Check a basic HTTP or HTTPS address and reject spaces and control characters. |
| `ip_addr` | `iso.ip_addr(raw: text): text or ValidationError` | Validate an IPv4 or IPv6 network address. |
| `semver` | `iso.semver(raw: text): text or ValidationError` | Check three numeric version components before the first hyphen or plus sign. |
| `iso8601_duration_parse` | `iso.iso8601_duration_parse(raw: text): record or ValidationError` | Parse an ISO 8601 duration string (e.g. P1Y2M3DT4H5M6S) into structured fields. |
| `iso8601_duration_format` | `iso.iso8601_duration_format(dur: record): text` | Format a structured duration record into canonical ISO 8601 duration text. |
| `iso8601_week_date` | `iso.iso8601_week_date(year: int, month: int, day: int): text or ValidationError` | Convert a calendar date to ISO 8601 week date format (YYYY-Www-D). |
| `iso8601_ordinal_date` | `iso.iso8601_ordinal_date(year: int, month: int, day: int): text or ValidationError` | Convert a calendar date to ISO 8601 ordinal date format (YYYY-DDD). |
| `subdivision` | `iso.subdivision(raw: text): text or ValidationError` | Validate and canonicalize an ISO 3166-2 country subdivision code. |
| `language` | `iso.language(raw: text): record or ValidationError` | Look up an ISO 639 language code and return its alpha-2, alpha-3, and English name. |
| `mod97_compute` | `iso.mod97_compute(input: text): int or ValidationError` | Compute the ISO 7064 Mod 97-10 check digits (01..98) for an alphanumeric payload. |
| `mod97_check` | `iso.mod97_check(input: text): bool` | Verify an ISO 7064 Mod 97-10 payload including its trailing two check digits. |
| `uuid_v5` | `iso.uuid_v5(namespace_uuid: text, name: text): text or ValidationError` | Compute a deterministic RFC 9562 SHA-1 UUIDv5 from namespace UUID and name. |
| `ulid_new` | `iso.ulid_new(): text or ValidationError` | Generate a fresh 26-character Crockford Base32 ULID. |
| `ip_canonical` | `iso.ip_canonical(raw: text): text or ValidationError` | Parse and format an IPv4 or RFC 5952 compressed IPv6 address. |
| `cidr_contains` | `iso.cidr_contains(cidr: text, ip: text): bool or ValidationError` | Return true when ip falls inside the IPv4 or IPv6 CIDR block. |
| `semver_satisfies` | `iso.semver_satisfies(version: text, range: text): bool or ValidationError` | Check whether a semantic version satisfies a range (^, ~, >=, <=, >, <, =, OR, space-AND). |

## Errors, faults, and complexity

- **Errors and faults:** Invalid identifiers or unknown ISO codes return `ValidationError`.
- **Complexity:** Code lookups are `O(1)`. Format validators run in `O(n)`.

## Runnable example

```prpl
use `std/iso`
let mail = iso.email(`ada@example.com`) or `invalid`
let ver = iso.semver(`1.2.3`) or `invalid`
assert(mail != `invalid` && ver == `1.2.3`, `validates email and semver`)
print(mail, ver)
```

Back to [Standard Library Index](index.md).
