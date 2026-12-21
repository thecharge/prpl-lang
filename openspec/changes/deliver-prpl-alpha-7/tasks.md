# Tasks: PRPL v1.0.0-alpha.7 — Core Language, Self-Documenting Engine, Examples & UX Overhaul

## 1. Core Language & Compiler Features (All Backends: VM, C11, LLVM, Cranelift, WASM, Embedded)
- [x] 1.1 Implement single-line ternary expression (`<cond> ? <true_expr> : <false_expr>`) across lexer/parser, type checker, PIR, VM, C11, LLVM, Cranelift, and WASM-lite.
- [x] 1.2 Implement native power operator (`^`, right-associative, higher precedence than `*`/`/`) for `int`, `float`, and `Decimal` across all backends.
- [ ] 1.3 Implement first-class `Decimal` arithmetic (`+`, `-`, `*`, `/`, `^`, comparisons) with automatic widening when combined with `int` or `float` (no `.add`/`.mul` boilerplate) across VM, C11, LLVM, WASM, and Embedded.
- [ ] 1.4 Implement unified single-and-multiline backtick string (`` `...` `` with `{expr}` templating) per confirmed migration policy, removing `"`, `'`, `"""` forms.
- [ ] 1.5 Implement true streaming, schema-validated writers: `write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl` across all backends.
- [ ] 1.6 Verify & add compiler E2E tests for multi-type spreads (`...TypeA, ...TypeB`), custom validation messages, and enum-keyed records/maps.

## 2. Self-Documenting Compiler & Test-Driven Doc Generator (Zero Hardcoded Doc Strings)
- [ ] 2.1 Upgrade `prpl doc` so `@doc("section/subsection")` on any `.prpl` test dynamically contributes its plain-English wording, positive+negative code, and verified output to the generated Reference, Book, Stdlib, and Examples docs.
- [ ] 2.2 Auto-generate exhaustive per-module Standard Library Reference (all 32 `std/*` modules) with descriptions, positive+negative test-sourced examples, and a per-module `VM | C11 | LLVM | WASM | GPU | Embedded` compatibility matrix.
- [ ] 2.3 Auto-generate exhaustive Language Reference from compiler tables + `@doc` tests: every reserved keyword with example, every operator (including `? :`, `^`, unary) with precedence & example, every primitive + exact `std/time` & `std/iso` type, spreads, lists, slices, destructuring, objects/records, schemas, enums & enum-keyed structures, decorators, pipes/filtering/`cap`, testing/proofs, and `pkg.toml` packages/config.

## 3. Site UX, Compact Hero & Interactive Browser Animations
- [ ] 3.1 Redesign `site/index.html` hero (compact, clean layout) with short tab titles **`Web`**, **`Math`**, **`Lazy`** sourced from real compiler tests (`Web` includes `/health`, OpenAPI, CRUD, metrics, idiomatic PRPL error handling; `Math` uses `^` + `|>` + `mem.limit`; `Lazy` streams a typed JSONL file with safe error handling).
- [ ] 3.2 Rewrite Quick Start & Install cleanly from scratch.
- [ ] 3.3 Build interactive browser animations for Memory Backends (`tree`, `slab`, `fixed_slab`, `heap`, `Ring`, `Board`, disk spill, limits, when to use each) and Distributed/`cap`/GPU/Embedded execution.

## 4. Exhaustive Step-by-Step Language Book (Chapters 1–12) & Examples Overhaul
- [ ] 4.1 Add clear step-by-step instructions to every chapter and lesson (starting with Ch 1 "Your First Function and Test"), using plain simplified English (`<= 20` words/sentence) with positive + negative test cases.
- [ ] 4.2 Overhaul Ch 4–6 (exhaustive types, multi-type spreads, custom validation messages, lists/slices/objects, enums & enum-keyed structures), Ch 7–8 (exhaustive memory backends + `cap` + interactive animations), Ch 9 (real JSONL file streaming + streaming `write_csv`/`psv`/`tsv`/`json`/`jsonl`), Ch 10 (units + native `Decimal` math equations like `a + b^2`), Ch 11 (exhaustive Testing, Property, Fuzz, SMT Proofs, Targets), Ch 12 (exhaustive HTTP capabilities, TLS, Auth, OpenAPI), and unified Packages & `pkg.toml` Configuration chapter/section.
- [ ] 4.3 Overhaul `examples/` so every example is production-grade, consistently named, self-documented, and passes `prpl test` (positive + negative cases) across backends.

## 5. Full Verification & Qualification
- [ ] 5.1 Run full `cargo nextest`, mutation qualification (100% kill rate), `check_docs_standards.py` (Vale/STE `<= 20` words/sentence, 0 broken links, 0 drift), and all Playwright browser suites (`e2e_playwright.mjs`, `test_portal.mjs`, `test_http_ping.mjs`, `test_vector_db.mjs`).
