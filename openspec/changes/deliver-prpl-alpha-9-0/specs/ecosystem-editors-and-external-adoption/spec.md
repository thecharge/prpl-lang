## ADDED Requirements

### Requirement: Standalone pinned Zed extension candidate
`editors/zed/` (`P19`, `P-PR15`) SHALL be packaged as an independently installable extension root with its own manifest, compliant licenses, matching version, and a pinned branch-reachable `editors/tree-sitter-prpl` grammar revision (never floating `main`), verified on a clean local Zed install for tokenization, backtick strings, syntax errors, symbol navigation, LSP startup, and graceful offline fallback when the `prpl` CLI is absent (`zed-checklist.md`, `parser.log`).

#### Scenario: Clean local Zed install highlights PRPL and handles missing CLI gracefully
- **WHEN** the standalone Zed extension is installed from a fresh checkout on clean local Zed with and without `prpl` on `PATH`
- **THEN** parser generation succeeds from the pinned commit, highlights and diagnostics render accurately, LSP starts when `prpl` is present, and the extension degrades cleanly when `prpl` is absent

### Requirement: Owned external documentation syntax highlighter pilot
An owned Pygments entry-point plugin or independent Highlight.js language package (`P20`, `P-PR16`) SHALL derive tokens from the canonical PRPL grammar corpus, pass regression and regex stress tests (nested expressions, malformed strings, comments, long unterminated inputs) with a human-reviewed token dump and compliant license, and gather opt-in pilot feedback from two independent projects (`plugin-tests.log`, `feedback.md`).

#### Scenario: Two independent pilot projects render PRPL snippets cleanly
- **WHEN** the owned highlighter plugin runs its grammar/stress suite and is piloted in two independent projects
- **THEN** all tokenization and stress tests exit 0 with zero catastrophic backtracking and reproducible pilot feedback is logged

### Requirement: Local compile-only Compiler Explorer adapter prototype
A local compile-only Compiler Explorer adapter (`P21`, `P-PR17`) SHALL define `lib/languages.ts`, `lib/compilers/prpl.ts`, `examples/prpl/default.prpl`, and `etc/config/prpl.defaults.properties` (with zero private local paths leaked), verified locally via `make dev EXTRA_ARGS="--debug --language prpl"` and `/api/compilers` for valid compilation, compiler errors, timeout handling, blocked execution, and clear UI distinction between emitted C and assembly (`adapter.log`, `review.md`).

#### Scenario: Local Compiler Explorer discovers PRPL and blocks execution
- **WHEN** the local Compiler Explorer instance compiles `examples/prpl/default.prpl` and an invalid snippet
- **THEN** `/api/compilers` exposes the pinned PRPL compiler, emitted C is labeled accurately, errors surface cleanly, and arbitrary execution remains blocked

### Requirement: Honest external eligibility, OpenSSF self-assessment, and sustainability review
External adoption review (`P22`, `P-PR18`) SHALL record dated public GitHub Linguist usage queries and random-sample owner-diversity checks (never manufacturing activity or filler files to meet the 2,000-file threshold), complete a verified-answers-only OpenSSF Best Practices self-assessment if FLOSS-eligible, and establish a biweekly adoption review and supported release cadence (`eligibility.md`, `support-calendar.md`). An honest no-go deferral for ineligible upstream submissions SHALL validly complete the review.

#### Scenario: Eligibility review documents dated counts and defers ineligible upstream submissions
- **WHEN** the Linguist public search and OpenSSF self-assessment are executed
- **THEN** exact dated counts, owner diversity, adoption blockers, and explicit go/no-go dispositions are recorded in `eligibility.md` and `support-calendar.md`
