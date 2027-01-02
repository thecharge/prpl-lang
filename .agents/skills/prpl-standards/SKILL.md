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

## Per-Task Shift-Left Caching (Mandatory)

1. Every developer and agent modifying a Rust crate MUST cache hypergraph receipts during that task before commit or handoff.
2. Run `prpl graph index`, `prpl graph test-crates --nextest`, and `prpl graph mutate --min-score 80` covering every touched crate.
3. Never defer unit-test caching or 80% mutation-score remediation to an end-of-release gate.
4. Run `python3 -B scripts/verify_agent_rlvr.py --crates <crate> --json` and verify `verdict = "ACCEPT"` (`reward = +1.0`). Any reward hacking or uncached handoff is automatically rejected (`REJECT_AND_PENALIZE`).

## Verification Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
target/debug/prpl graph index
target/debug/prpl graph test-crates --nextest
target/debug/prpl graph mutate --min-score 80
tooling/standards/run.sh tooling/standards/check.py --staged
tooling/standards/run.sh tooling/standards/hygiene.py --staged
tooling/standards/run.sh tooling/standards/complexity.py --staged
tooling/standards/run.sh tooling/standards/native_format.py --staged
```
