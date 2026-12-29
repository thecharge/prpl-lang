# `std/wifi`

IEEE 802.11 SSID validation and WPA2 PBKDF2-SHA1 PMK derivation.

## When to use

Use `std/wifi` for embedded Wi-Fi provisioning and credential validation.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `wpa2_pmk_hex` | `wifi.wpa2_pmk_hex(passphrase: text, ssid: text): text or ValidationError` | Derive a 256-bit IEEE 802.11i WPA2-PSK Pairwise Master Key using PBKDF2-HMAC-SHA1 (4096 iterations). |
| `validate_ssid` | `wifi.validate_ssid(ssid: text): bool` | Validate that an IEEE 802.11 SSID is 1..32 non-NUL UTF-8 bytes. |

## Errors, faults, and complexity

- **Errors and faults:** Empty/oversized SSIDs or short passphrases return `ValidationError`.
- **Complexity:** PMK derivation runs 4096 PBKDF2-SHA1 iterations.

## Runnable example

```prpl
use `std/wifi`
let ok = wifi.validate_ssid(`PRPL-Lab`)
let pmk = wifi.wpa2_pmk_hex(`PRPL-Lab`, `correct-horse-battery`) or exit `pmk failed`
assert(ok && pmk.len == 64, `validates SSID and derives 256-bit PMK hex`)
print(ok, pmk.len)
```

Back to [Standard Library Index](index.md).
