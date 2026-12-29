# `std/meta`

Compile-time compiler version, author, license, git revision, and lockfile digest.

## When to use

Use `std/meta` to print `--version` banners or embed build provenance.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `version` | `meta.version(): text` | Current PRPL version string. |
| `author` | `meta.author(): text` | Language author name. |
| `about` | `meta.about(): text` | Language attribution and summary. |
| `license` | `meta.license(): text` | SPDX license identifier. |
| `git_rev` | `meta.git_rev(): text` | Build git revision identifier. |
| `lock_sha256` | `meta.lock_sha256(): text` | Embedded prpl.lock SHA-256 digest. |

## Errors, faults, and complexity

- **Errors and faults:** Never fails at runtime.
- **Complexity:** All metadata getters run in `O(1)` time.

## Runnable example

```prpl
use `std/meta`
let ver = meta.version()
let lic = meta.license()
assert(ver.len > 0 && lic == `MIT`, `meta reports version and MIT license`)
print(ver, lic)
```

Back to [Standard Library Index](index.md).
