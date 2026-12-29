## Why

User and reviewer audit of `v1.0.0-alpha.6` identified fundamental language, compiler, stdlib, auto-documentation, and UX gaps that must be solved at the root—not patched with hardcoded doc strings:

1. **Missing Core Language Operators & First-Class Decimal Math:**
   - Single-line ternary expression (`<cond> ? <true> : <false>`) is missing.
   - Power operator (`^`, e.g., `a + b^2`) is missing from native language math.
   - `Decimal` cannot participate in standard arithmetic (`+`, `-`, `*`, `/`, `^`, comparisons) with automatic widening of `int`/`float` operands—forcing awkward `decimal.add`/`decimal.mul` calls.
   - String literals currently split across `"..."`, `"""..."""`, and `` `...` `` instead of one unified single-and-multiline backtick string (`` `...` ``) with `{expr}` templating.
   - Streaming data writers (`write_csv`, `write_psv`, `write_tsv`, `write_json`, `write_jsonl`) must be true streaming, schema-validated writers rather than synchronous whole-file helpers.
   - Multi-type record spreads (`...TypeA, ...TypeB`), custom validation messages, and enum-keyed structures need full compiler support and exhaustive test-backed examples.
2. **Hardcoded Documentation Violates Self-Documenting Quality Standards:**
   - Current docs contain hardcoded Markdown strings instead of generating 100% of examples, explanations, positive/negative cases, and backend compatibility matrices (`VM`, `C11`, `LLVM`, `WASM`, `GPU`, `Embedded`) directly from real compiler & stdlib tests (`@doc(...)` + `catalog.rs` + syntax metadata).
   - Adding a new test or stdlib function must automatically contribute to and regenerate the corresponding documentation section without manual editing.
3. **Site UX, Hero, Reference, Book & Interactive Animations:**
   - Home hero is cluttered with long tab titles (`Web API + OpenAPI + Metrics`, etc.) instead of crisp **`Web`**, **`Math`**, **`Lazy`** tabs; `Web` lacked `/health` and idiomatic PRPL error handling; Quick Start & Install was unchanged.
   - Language Reference had broken tables and lacked exhaustive per-keyword, per-operator, per-type (including every exact `std/time` & `std/iso` type), decorator, pipe/`cap`, and `pkg.toml` package/config documentation with runnable test-sourced examples.
   - Standard Library Reference lacked exhaustive per-module explanations, positive+negative test-sourced examples, and a target compatibility matrix (`CPU` / `GPU` / `WASM` / `Embedded`).
   - Language Book lacked step-by-step instructions on every lesson, interactive browser animations for memory backends (`tree`, `slab`, `fixed_slab`, `heap`, `Ring`, `Board`, disk spill), real JSONL file streaming in Chapter 9, and exhaustive coverage of Distributed/`cap`/GPU/Embedded/Testing/Proofs/HTTP capabilities/Packages.

## What Changes

### Phase 1: Core Language & Compiler Upgrades (All Backends: VM, C11, LLVM, Cranelift, WASM, Embedded)
- **Ternary expression (`cond ? a : b`)** in `prpl-syntax`, `prpl-check`, `prpl-pir`, `prpl-vm`, `prpl-backend-c11`, `prpl-backend-llvm`, `prpl-backend-cranelift`, `prpl-backend-wasm-lite`.
- **Power operator (`^`)** with right-associative high precedence (`a + b^2`) on `int`, `float`, and `Decimal` across all backends.
- **First-class `Decimal` operator participation:** `decimal` + `int`/`float`/`decimal` automatically promotes to exact `Decimal` across `+`, `-`, `*`, `/`, `^`, and comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`) in VM and native C11/LLVM/WASM/Embedded.
- **Unified backtick strings (`` `...` ``):** Single-and-multiline templated backtick strings as the single string form (pending cutover confirmation on legacy `"..."` removal vs automated full-repo migration).
- **Streaming data writers:** True streaming, validated `write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl` across all backends.
- **Enum-keyed maps/records, multi-type spreads, and custom validation messages** verified end-to-end across all backends.

### Phase 2: Self-Documenting Compiler & Test-Driven Doc Generator
- Upgrade `prpl doc` so **every** documentation page (Language Reference, Operators, Keywords, Types, Decorators, All 32 Stdlib Modules with `VM/C11/LLVM/WASM/GPU/Embedded` compatibility matrix, Language Book 12 Chapters, Packages & `pkg.toml`, HTTP, Memory, Distributed, GPU/Embedded, Examples) is dynamically assembled from `@doc(...)` test blocks and compiler/stdlib metadata—**zero hardcoded prose/code strings in tests**.

### Phase 3: Site UX, Compact Hero, Interactive Memory/Concurrency Animations & Complete Book/Guides
- Compact, clean Home Hero with **`Web`** (with `/health`, OpenAPI, CRUD, metrics, idiomatic `as`/`or` error handling), **`Math`** (irreducible quadratic using `^` + `|>` + `mem.limit`), and **`Lazy`** (real JSONL file stream + typed schema + safe error recovery) tabs—all sourced directly from compiler tests.
- Rewritten Quick Start & Install guide.
- Interactive browser animations for **Memory Backends** (`tree`, `slab`, `fixed_slab`, `heap`, `Ring`, `Board`, disk spill, limits, when to use each) and **Distributed / `cap` / GPU / Embedded** execution.
- Step-by-step instructions on every Language Book chapter (1–12), real JSONL file streaming in Chapter 9, exhaustive Chapter 11 (Testing/Property/Fuzz/SMT Proofs/Targets), exhaustive Chapter 12 (HTTP capabilities, TLS, Auth, OpenAPI), and a dedicated unified Packages & `pkg.toml` Configuration reference.
