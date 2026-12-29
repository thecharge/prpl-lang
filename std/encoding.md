# `std/encoding`

RFC 4648 Base64, Base64URL, Base32, Hex, and HTTP Basic Auth encoders and decoders.

## When to use

Use `std/encoding` for tokens, auth headers, and binary-to-text transport.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `base64_encode` | `encoding.base64_encode(s: text): text` | Encode UTF-8 text as RFC 4648 standard Base64. |
| `base64_decode` | `encoding.base64_decode(s: text): text or ValidationError` | Decode RFC 4648 standard Base64 into UTF-8 text. |
| `base64url_encode` | `encoding.base64url_encode(s: text): text` | Encode UTF-8 text as RFC 4648 Section 5 URL-safe unpadded Base64. |
| `base64url_decode` | `encoding.base64url_decode(s: text): text or ValidationError` | Decode RFC 4648 Section 5 URL-safe Base64 into UTF-8 text. |
| `base32_encode` | `encoding.base32_encode(s: text): text` | Encode UTF-8 text as RFC 4648 Base32. |
| `base32_decode` | `encoding.base32_decode(s: text): text or ValidationError` | Decode RFC 4648 Base32 into UTF-8 text. |
| `hex_encode` | `encoding.hex_encode(s: text): text` | Encode UTF-8 text as lowercase hexadecimal. |
| `hex_decode` | `encoding.hex_decode(s: text): text or ValidationError` | Decode hexadecimal string into UTF-8 text. |
| `basic_auth` | `encoding.basic_auth(user: text, password: text): text` | Format an RFC 7617 HTTP Basic Authorization header value. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid alphabet characters or bad padding return `ValidationError`.
- **Complexity:** All encoders and decoders run in `O(n)` time and `O(n)` space.

## Runnable example

```prpl
use `std/encoding`
let b64 = encoding.base64_encode(`PRPL`)
let back = encoding.base64_decode(b64) or `err`
let hex = encoding.hex_encode(`ok`)
assert(back == `PRPL` && hex == `6f6b`, `Base64 and hex round-trip`)
print(b64, hex)
```

Back to [Standard Library Index](index.md).
