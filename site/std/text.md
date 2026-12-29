# `std/text`

UTF-8 string case folding, trimming, splitting, escaping, URL encoding, and SHA-256.

## When to use

Use `std/text` for string normalization, query encoding, and shell-safe escaping.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `upper` | `text.upper(s: text): text` | Convert text to uppercase. |
| `lower` | `text.lower(s: text): text` | Convert text to lowercase. |
| `trim` | `text.trim(s: text): text` | Strip leading and trailing whitespace. |
| `split` | `text.split(s: text, sep: text): text[]` | Split text by delimiter. |
| `byte_at` | `text.byte_at(s: text, idx: int): int` | Read unsigned byte value (0..255) at O(1) byte offset. |
| `sha256` | `text.sha256(s: text): text` | Return the lowercase SHA-256 checksum of the UTF-8 bytes. |
| `byte_len` | `text.byte_len(s: text): int` | Return exact UTF-8 byte length in O(1). |
| `replace` | `text.replace(s: text, from: text, to: text): text` | Replace all occurrences of a substring. |
| `contains` | `text.contains(s: text, sub: text): bool` | True when text contains substring. |
| `starts_with` | `text.starts_with(s: text, prefix: text): bool` | True when text starts with prefix. |
| `ends_with` | `text.ends_with(s: text, suffix: text): bool` | True when text ends with suffix. |
| `slice` | `text.slice(s: text, lo: int, hi: int): text` | Slice text by Unicode scalar index. |
| `join` | `text.join(parts: text[], sep: text): text` | Join text list with separator. |
| `fmt` | `text.fmt(val: any, spec: text): text` | Format a number or text value using a format specifier such as `.2`, `04x`, or `>10`. |
| `url_encode` | `text.url_encode(s: text): text` | Percent-encode text for URL query and path segments (RFC 3986). |
| `shell_escape` | `text.shell_escape(s: text): text` | Wrap and escape text safely as a single POSIX shell argument. |
| `regex_escape` | `text.regex_escape(s: text): text` | Escape regex metacharacters so text matches literally. |

## Errors, faults, and complexity

- **Errors and faults:** Pure text helpers never fail on valid UTF-8 strings.
- **Complexity:** All string transforms run in `O(n)` time.

## Runnable example

```prpl
use `std/text`
let clean = text.lower(text.trim(`  PRPL  `))
let enc = text.url_encode(`a b`)
assert(clean == `prpl` && enc == `a%20b`, `trims, lowers, and URL-encodes text`)
print(clean, enc)
```

Back to [Standard Library Index](index.md).
