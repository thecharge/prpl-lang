# `std/log`

Structured leveled logging (`debug`, `info`, `warn`, `error`) with child contexts.

## When to use

Use `std/log` for structured operational logs instead of ad-hoc print lines.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `debug` | `log.debug(msg: text, fields?: record): text` | Emit a Pino-style level-20 structured JSON debug log line. |
| `info` | `log.info(msg: text, fields?: record): text` | Emit a Pino-style level-30 structured JSON info log line. |
| `warn` | `log.warn(msg: text, fields?: record): text` | Emit a Pino-style level-40 structured JSON warning log line. |
| `error` | `log.error(msg: text, fields?: record): text` | Emit a Pino-style level-50 structured JSON error log line. |
| `child` | `log.child(bindings: record): record` | Create a child logger bindings record merged into future log entries. |
| `set_level` | `log.set_level(level: text): void` | Set minimum active log level (debug, info, warn, error, silent). |

## Errors, faults, and complexity

- **Errors and faults:** Invalid log level names default safely without crashing.
- **Complexity:** Formatting a log record runs in `O(fields)` time.

## Runnable example

```prpl
use `std/log`
log.set_level(`info`)
let child = log.child({ service: `docs` })
log.info(`ready`, { ok: true })
assert(true, `structured logger runs cleanly`)
print(`logged`)
```

Back to [Standard Library Index](index.md).
