# `std/ui`

DTCG design token loading, role resolution, CSS variable emission, and ANSI terminal styling.

## When to use

Use `std/ui` to share one design token system across TUIs and web views.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `tokens_load` | `ui.tokens_load(raw_json: text): record or ValidationError` | Load a W3C DTCG 2025.10 design token JSON document and resolve all aliases. |
| `tokens_resolve` | `ui.tokens_resolve(tokens: record, path: text): any` | Look up a resolved design token value by dot-separated path or return null. |
| `tokens_css_vars` | `ui.tokens_css_vars(tokens: record): text` | Render a loaded design token record as a deterministic CSS :root custom-properties block. |
| `ansi_style` | `ui.ansi_style(text: text, style: text): text` | Wrap text in ANSI SGR escape sequences for space-separated style names. |
| `strip_ansi` | `ui.strip_ansi(text: text): text` | Strip ANSI CSI escape sequences from text. |

## Errors, faults, and complexity

- **Errors and faults:** Missing token files or unknown token paths return `IoError` or `ValidationError`.
- **Complexity:** Token resolution and ANSI styling run in `O(n)` time.

## Runnable example

```prpl
use `std/ui`
let styled = ui.ansi_style(`ready`, `green`)
let plain = ui.strip_ansi(styled)
assert(plain == `ready` && styled.len > plain.len, `ANSI style wraps and strips cleanly`)
print(plain)
```

Back to [Standard Library Index](index.md).
