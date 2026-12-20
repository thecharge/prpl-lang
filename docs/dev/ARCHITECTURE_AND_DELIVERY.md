# PRPL Architecture and Standard Delivery Guide

This guide defines where every PRPL component lives and how every feature ships across all backends.
Follow it alongside the [coding guidelines](../guidelines/CODING_GUIDELINES.md) and [local workflow](WORKFLOW.md).

## 1. Crate Ownership Map

Every concept has one owner.
Never duplicate type names, diagnostic codes, environment keys, or settings across crates.

| Layer | Crate or Path | Responsibility |
| :--- | :--- | :--- |
| Shared constants | `crates/prpl-constants` | Scalar/ISO type names, `TypeDoc` metadata, environment keys, integer bounds |
| Diagnostics | `crates/prpl-diag` | Error codes (`E001`..`E054`), fault codes (`F001`..`F008`), shared C/Rust messages |
| Configuration | `crates/prpl-config` | `pkg.toml`, `cluster.toml`, templates, starter projects, release text |
| Frontend | `crates/prpl-syntax`, `crates/prpl-expand` | Lexer, parser, AST, decorators, macro expansion |
| Type & security check | `crates/prpl-check` | Soundness types, refinements, units, capabilities, taint, complexity |
| IR & optimization | `crates/prpl-pir`, `crates/prpl-opt` | Typed PIR/SSA lowering, reachability tree-shaking, optimization passes |
| Standard library | `crates/prpl-stdlib` | Canonical `STD_MODULES`, `MODULE_MEMBERS` catalog, pure Rust algorithms |
| Execution engines | `crates/prpl-vm`, `prpl-backend-c11`, `prpl-backend-llvm`, `prpl-backend-cranelift`, `prpl-backend-wasm-lite`, `prpl-backend-gpu`, `prpl-wasm-web` | VM interpreter, native C11 runtime, LLVM, Cranelift, WASM, GPU, Browser IDE |
| Editor & CLI | `crates/prpl-lsp`, `crates/prpl-spell`, `crates/prpl-cli` | Language server, hover/completions, DAP debugger, spell checker, CLI commands |
| Standards & hooks | `tooling/standards/`, `.githooks/` | Automated enforcement of ownership, readers, complexity, formatting, and parity |

## 2. Standard Feature Delivery Contract

A new type, builtin, or `std/*` module is incomplete until all six steps pass.

1. Define names, constants, and `TypeDoc` metadata once in `crates/prpl-constants` and `crates/prpl-stdlib/src/catalog.rs`.
2. Implement type checking, bounds, capabilities, and diagnostics in `crates/prpl-check` and `crates/prpl-diag`.
3. Implement matching runtime behavior across every supported backend (`prpl-vm`, `prpl-backend-c11`, `prpl-backend-llvm`, WASM, and embedded where supported).
4. Add unit, integration, and differential end-to-end tests covering valid inputs, boundaries, invalid inputs, `or` recovery, and conversions.
5. Regenerate documentation from passing tests (`prpl doc`, `PRPL_WRITE_DOCS=1`, `scripts/build_pages.py`).
6. Verify LSP hover, completions, and all local standards hooks pass with zero warnings.

## 3. Automated Enforcement

Local hooks and release checks enforce these rules automatically.

- `tooling/standards/check.py` enforces single ownership of diagnostics, constants, and configuration.
- `tooling/standards/readers.py` audits every environment and configuration reader against `readers.csv`.
- `tooling/standards/complexity.py` enforces maximum cyclomatic complexity of 15 and file length of 1,000 lines.
- `tooling/standards/backend_parity.py` enforces `#![forbid(unsafe_code)]` on core crates and `std/*` parity between `catalog.rs` and C11.
- `tooling/standards/native_format.py` and `cargo fmt` enforce C11 and Rust formatting.
- `scripts/check_prose.py` enforces plain English and 20-word sentence limits on documentation.
