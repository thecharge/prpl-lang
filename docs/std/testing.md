# `std/testing`

Test helpers for golden snapshots, temporary directories, subprocesses, and fault mocks.

## When to use

Use `std/testing` inside `@unit`, `@integration`, and `@e2e` test suites.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `snapshot` | `testing.snapshot(value: T, label?: text): void` | Assert value matches recorded snapshot. |
| `tempdir` | `testing.tempdir(): text` | Create an isolated temporary directory for this test. |
| `run` | `testing.run(cmd: text, args?: text[]): { code: int, stdout: text, stderr: text }` | Run a subprocess in an @e2e test. |
| `mock` | `testing.mock(target: text, response: T, status?: int): void` | Register a deterministic mock response for unit tests. |
| `mock_down` | `testing.mock_down(target: text): void` | Simulate a network outage for a target in tests. |

## Errors, faults, and complexity

- **Errors and faults:** Snapshot mismatches or failed temp directory creation return `IoError`.
- **Complexity:** Temp directory and mock setup run in `O(1)` time.

## Runnable example

```prpl
use `std/testing`
let dir = testing.tempdir() or exit `tempdir failed`
assert(dir.len > 0, `tempdir creates an isolated test folder`)
print(`tempdir_ok`)
```

Back to [Standard Library Index](index.md).
