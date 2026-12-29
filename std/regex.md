# `std/regex`

Linear-time regular expression matching, replacement, splitting, and file search.

## When to use

Use `std/regex` for pattern matching and log extraction without ReDoS risk.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `fs:read` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `is_match` | `regex.is_match(pattern: text, text: text): bool` | Linear-time Thompson NFA match (zero ReDoS backtracking). |
| `is_match_i` | `regex.is_match_i(pattern: text, text: text): bool` | Case-insensitive linear-time regex match. |
| `find_all` | `regex.find_all(pattern: text, text: text): text[]` | Return all non-overlapping matches in text. |
| `replace` | `regex.replace(pattern: text, text: text, replacement: text): text` | Replace all non-overlapping matches in text with replacement. |
| `split` | `regex.split(pattern: text, text: text): text[]` | Split text around all non-overlapping matches of pattern. |
| `search_file` | `regex.search_file(pattern: text, path: text, opts: record): record` | Zero-copy streaming SIMD/NFA file search with bounded memory. |
| `search_files` | `regex.search_files(pattern: text, paths: text[], opts: record): record` | Parallel multi-threaded SIMD/NFA search across multiple files in deterministic order. |

## Errors, faults, and complexity

- **Errors and faults:** Invalid patterns return `ValidationError`. File search requires `fs:read`.
- **Complexity:** Guaranteed `O(n)` matching time over input text.

## Runnable example

```prpl
use `std/regex`
let ok = regex.is_match(`[0-9]+`, `port 8080`)
let nums = regex.find_all(`[0-9]+`, `a1 b22`)
assert(ok && nums == [`1`, `22`], `regex matches and extracts tokens`)
print(nums)
```

Back to [Standard Library Index](index.md).
