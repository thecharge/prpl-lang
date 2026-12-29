# Specification: Documentation Index And Showcase UX

## Purpose

Define the documentation index and showcase ux requirements for PRPL.

## Requirements

### Requirement: Single-source-of-truth auto-documentation generation and testing
Auto-documentation generation (`scripts/build_pages.py`, `docs/PRPL-Syntax.md`, `docs/guides/stdlib-reference.md`, `docs/kb.json`, and `prpl-lsp` hover) SHALL generate from one shared, tested source of truth (`TypeDoc`, `catalog.rs`, and verified runnable `.prpl` examples), automatically stripping test harnesses so rendered docs never leak `test "..." { ... }` boilerplate and never drift from compiler behavior.

#### Scenario: Doc snippets are tested without leaking test boilerplate into site pages
- **WHEN** `scripts/build_pages.py` and doc verification tests run
- **THEN** every code snippet on `index.html`, `docs.html`, `PRPL-Syntax.html`, and `stdlib-reference.html` executes and passes via `prpl test` while rendering clean, idiomatic PRPL code with zero `test "..." { ... }` wrapper noise

### Requirement: Zero-click front-door 3-script visual showcase on landing page
The landing page (`site/index.html`) SHALL present PRPL's core value proposition and an interactive 3-script visual showcase directly at/above the fold so visitors see real, boilerplate-free PRPL syntax, visual explanations of how it works, and its concrete advantages in zero clicks.

#### Scenario: Visitor sees real syntax and language advantages in zero clicks
- **WHEN** a visitor opens `https://prpl.sndv.xyz/`
- **THEN** the page displays 3 switchable, annotated, runnable PRPL showcase scripts (1: `@get`/`@post`/`@validate` HTTP API with visual `O(1)` arena reset & auto OTel; 2: bounded-RAM `yield |>` streaming pipeline with `mem.limit`, `Timestamp`, and `Decimal`; 3: multi-core `cap` + `Board` + physical units + real Z3 `prove` block) with 1-click "Run in Browser IDE" actions

### Requirement: Clear, scannable documentation index hub
The documentation index (`site/docs.html`) SHALL lead with a structured navigation hub covering Start Here, Language & Type System, Production & Runtime (including Production Readiness, Memory & Cluster, Decorators & Quality, Observability, and Security), and Reference, with categorized collapsible builtin tables and a self-contained runnable example.

#### Scenario: One-click discovery of core guides and syntax from docs index
- **WHEN** a visitor opens `https://prpl.sndv.xyz/docs.html`
- **THEN** all primary guide cards (including Production Readiness, CLI Reference, Type System, Decorators, GoF Patterns, and Conformance) appear above the fold before reference tables, breadcrumbs do not duplicate `Documentation / Documentation`, and book counts accurately reflect all 12 chapters

### Requirement: Boilerplate-free 1-screen syntax and types cheat sheet
`docs/PRPL-Syntax.md` (and its generated HTML page) SHALL open with a 1-screen, boilerplate-free Syntax & Types Cheat Sheet covering keywords, all primitive/numeric/temporal/bytes/collection types, operators, physical units, HTTP decorators, error handling (`or`/`is`), and real `prove`/`requires`/`ensures` syntax.

#### Scenario: Proofs and units sections show real syntax without test-wrapper noise
- **WHEN** a reader views `PRPL-Syntax.html`
- **THEN** the top cheat sheet requires zero `test "..." { ... }` boilerplate, the Physical Units and HTTP Decorators sections are present, and the Proofs section shows an actual `prove` block with `requires`/`ensures` and a counterexample rather than a 3-input unit test
