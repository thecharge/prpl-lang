---
name: prpl-standards
description: Apply core PRPL ownership, modularity, complexity, and hygiene standards before editing repo code.
---

## Trigger

Load before editing files in `crates/`, `runtime/`, `tooling/`, `scripts/`, `editors/`, `web/`, or `examples/`.

## Architecture Rules

1. Keep production `.rs` files free of large inline `#[cfg(test)]` blocks (`<= 30` lines max).
2. Place unit tests in sibling `*_tests.rs` files and integration tests in `tests/*.rs`.
3. Centralize constants in `prpl-constants` and diagnostics in `prpl-diag`.
4. Keep package schemas in `prpl-config` and reusable Rust fixtures in `prpl-test-support`.
5. Use typed TOML configs and factory constructors instead of hardcoded thresholds or inline strings.
6. Put storage, migration, snapshot, and execution backends behind traits.
7. Keep physical files at most 1,000 lines and target at most 400 lines for new modules.
8. Keep functions at most 80 lines with cyclomatic complexity at most 15.
9. Enforce `#![forbid(unsafe_code)]` across all workspace crates via `[lints] workspace = true`.
10. Use `BTreeMap` and `BTreeSet` for serialized or hashed output.
11. Keep zero copyleft dependencies and verify with `cargo deny check`.
12. Store multi-line PRPL fixtures as standalone `.prpl` files under `assets/prpl/`.
13. Keep root `VERSION` as the single version source.

## Verification Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
tooling/standards/run.sh tooling/standards/check.py --staged
tooling/standards/run.sh tooling/standards/hygiene.py --staged
tooling/standards/run.sh tooling/standards/complexity.py --staged
tooling/standards/run.sh tooling/standards/native_format.py --staged
```
