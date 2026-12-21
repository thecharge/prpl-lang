# Tasks: Overhaul Docs, Site UX, Language Book, Examples & Resilient Release CI

## 1. Resilient, Non-Duplicative Release & CI Pipeline
- [x] 1.1 Fix `scripts/release_worker.sh` to seal `distribution_reuse.py` right after Stage 3/7 and export `PRPL_RELEASE_ID` + `PRPL_RELEASE_VERIFIED_VERSION` into Stage 5/7 (`git push origin main`), eliminating the duplicate 22-minute `pre-push` re-run.
- [x] 1.2 Add per-commit stage checkpointing & `--resume` support to `scripts/release_scope.py` / `scripts/release_worker.sh` and decouple Stage 7 asset upload from the build timeout so interrupted uploads resume cleanly without restarting from Stage 1.
- [x] 1.3 Add unit/integration tests in `tests/hooks/` verifying `release_worker` reuse-receipt handoff and `--resume` stage skipping.

## 2. Site Index: 3 Complete, Runnable, Tested Hero Examples
- [ ] 2.1 Create `examples/site_showcase/api_crud_metrics.prpl`: User account CRUD + `http.openapi(...)` + metrics (`mem.used()`, counters) + explicit error handling on wrong input + positive & negative `test` blocks.
- [ ] 2.2 Create `examples/site_showcase/quadratic_math.prpl`: Irreducible quadratic calculator using pipes (`|>`) + `mem.limit(...)` + positive & negative `test` blocks.
- [ ] 2.3 Create `examples/site_showcase/lazy_jsonl_data.prpl`: Lazy JSONL pipeline with typed schema validation (`as Record`) and safe error recovery on malformed/wrong-type records + positive & negative `test` blocks.
- [ ] 2.4 Wire all 3 verified `.prpl` files directly into `scripts/build_pages.py` for `site/index.html` and verify all 3 pass `prpl test` (VM + C11).

## 3. Site Navigation, Information Architecture & Complete Language Reference
- [ ] 3.1 Unify sidebar & page titles in `scripts/site_layout.py` (consistent `"Language Reference"`, progressive order: Start Here -> Language Reference -> Language Book -> Standard Library -> Systems & Production Guides -> Examples & Patterns -> Performance Lab).
- [ ] 3.2 Remove `docs/guides/glossary.md`, consolidate duplicate HTTP guides & "Rebuild a native workspace", replace vague `language-comparison.md` fluff with concrete FFI/interop & factual comparison, and place GoF Design Patterns under Examples.
- [ ] 3.3 Rewrite `crates/prpl-config/templates/syntax.md.in` -> `docs/PRPL-Syntax.md` as a true A-to-Z Language Reference: all reserved keywords, all operators (including unary `-`, `!`, `~`, precedence & associativity), bindings, types, control flow, error handling, decorators table, testing vs proofs (`test`/`prove`/`@property`), and diagnostics link.

## 4. Language Book Rewrite (Plain Simplified English, <= 20 words/sentence, Positive + Negative Cases)
- [ ] 4.1 Rewrite Chapters 1–4 (`docs/books_doc_test.prpl` -> `docs/language/01`–`04`): clean install + `prpl run` only (no `--vm`, no toolchain diagram in Ch 1); `let`/`let mut`, functions, operators & checked math; strings (`""`/`"""`/`` `...` `` explained cleanly, zero cringe nested interpolation); lists/arrays, slices, records & destructuring.
- [ ] 4.2 Rewrite Chapters 5–8 (`05`–`08`): typed schemas with safe error recovery (`or` without crashing); enums & `is`; Memory Model (`mem.limit`, `Ring`, `Board`, swappable backends & disk spill) with **embedded visual SVG architecture diagrams**; structured concurrency with `cap` (1 thread -> multi-core).
- [ ] 4.3 Rewrite Chapters 9–12 (`09`–`12`): lazy streams, pipelines (`|>`), and complete file I/O (read/write/streaming/capabilities); physical units & exact decimal math (real cases, explaining why `std/decimal` is explicit); testing vs property tests vs SMT proofs; unified HTTP Services (router, validation, SSE, streaming, TLS, auth, OpenAPI 3.1).

## 5. Missing & Incomplete Guides Overhaul
- [ ] 5.1 Add dedicated **FFI & Multi-Language Interop Guide** (`docs/guides/ffi-and-interop.md`) with working C ABI (`prpl build --shared`), Python `ctypes`, and PyO3 examples.
- [ ] 5.2 Add dedicated **GPU & Embedded MCU Boards Guide** (`docs/guides/gpu-and-embedded.md`) covering `@gpu` kernels, MCU silicon targets, and external `boards/*.toml` pin/port definitions + LSP support.
- [ ] 5.3 Add dedicated **Structured Logging & Observability Guide** (`docs/guides/logging-and-observability.md`) covering structured logging + OTel traces/metrics/logs.
- [ ] 5.4 Expand and fix incomplete guides: `cli-reference.md`, `building-from-source.md`, `packages-and-deps.md` (with `pkg.toml` manifest & quality tools in one place), `decorators-and-quality.md` (complete decorator list + runnable examples), `distributed-stages.md` (concrete 1-machine multi-core -> multi-machine cluster + `prpl resume` examples), `editors-and-lsp.md` (complete VS Code, Neovim, Vim, DAP setup), and `http-services.md` (complete single authoritative HTTP guide).

## 6. Examples Standardization & End-to-End Verification
- [ ] 6.1 Standardize `examples/README.md` and audit examples so every runnable example follows consistent naming, has clear entry points + README, and passes `prpl test` (positive + negative cases).
- [ ] 6.2 Rebuild `docs/PRPL-Syntax.md`, `docs/language/*.md`, `docs/guides/stdlib-reference.md`, `web/docs_data.json`, and `site/`; verify Vale/STE (`<= 20` words/sentence), 0 broken links, 0 drift, Playwright browser suites, and clean local commits on `main`.
