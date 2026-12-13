## ADDED Requirements

### Requirement: Executable Chapter 5 CSV lesson and full 11-chapter IDE verification (`Gap 07`)
`docs/books_doc_test.prpl` Chapter 5 and `scripts/build_pages.py` SHALL preserve the required `@e2e` tier annotation and virtual `data/people.csv` fixture in both rendered HTML and Browser IDE "Open in IDE" links so learners can run Chapter 5 cleanly without hitting `E043`. `web/e2e_playwright.mjs` SHALL click and execute **all 11 chapter "Open in IDE" links** in fresh browser sessions.

#### Scenario: All 11 language book chapter IDE links run cleanly in fresh sessions (`B14b`, `B14c`)
- **WHEN** `web/e2e_playwright.mjs` opens every chapter of the Language Book (including Chapter 5 CSV) and clicks each "Open in IDE" button in a clean session
- **THEN** all 11 chapters load their code and fixtures into the Browser IDE and execute to their exact expected output with exit `0` and zero console errors.

### Requirement: Mobile-responsive and WCAG 2.2 keyboard-accessible portal and Browser IDE (`Gap 13`)
`scripts/build_pages.py` and `web/` SHALL ensure across all 45+ generated portal pages and `ide/index.html`:
- Zero horizontal document overflow at `320 px` and `390 px` CSS viewport widths (and at 200% zoom).
- Collapsible mobile navigation (drawer or `<details>`) so `<h1>` starts above the fold (not buried at 2,100–2,388 px).
- Exactly one `<h1>` heading per page (fixing the 12 `<h1>` tags on `ide/index.html` and `language/book.html`).
- A visible-on-focus `<a class="skip-link" href="#main-content">Skip to main content</a>` reducing keyboard Tab stops to `<main>` from `53` to `<= 3`.
- Usable Browser IDE layout at `320 px` and `390 px` (responsive editor/output tabs or vertical stack where learner edits and error state are preserved across runs).

#### Scenario: Portal and IDE pass automated 320/390/1440 px layout and keyboard checks (`B14b`)
- **WHEN** Playwright audits every generated HTML page and `ide/index.html` at `320 px`, `390 px`, and `1440 px` plus keyboard-only Tab navigation and `prefers-reduced-motion`
- **THEN** `scrollWidth <= clientWidth` on 100% of pages, every page has exactly one `<h1>` positioned above the fold (`<= 240 px` on mobile), `<main>` is reachable in `<= 3` Tab presses, and a learner can read, edit, run, and recover from an error in the Browser IDE at `390 px`.

### Requirement: Single evolving 9-step flagship settlement report tutorial (`Gap 19`)
The repository and documentation portal SHALL ship one continuous evolving flagship companion example (`examples/settlement_journey/`) and guide taking a learner from a single browser snippet (`125050 + 200 - 50 = 125200`) through all 9 steps defined in `review/acceptance-suite.md`:
1. Learn & edit in Browser IDE (catching an invalid text write to an integer),
2. Clean-host install & reproduce (Browser == VM == native),
3. Export library package & 3-tier tests (catching a negative-entry mutation),
4. Ingest & deduplicate 6 records including Unicode escape & malformed JSON (`3` accepted, `1` dup, `2` rejected, sum `125200`),
5. Bound memory across 1,000 ID prefixes (`6,000` inputs, ring length `100`, sum `125200000`),
6. Interrupt worker at batch 500 (`62600000`) and idempotently resume durable checkpoint twice (`3,000` distinct IDs),
7. Serve over HTTPS & persist to SQLite with rollback verification and OTLP trace (`125200`),
8. Debug with `prpl dap` (line-accurate pending state), sign package, and verify offline tamper rejection,
9. Narrow an exported bound, reject SemVer under-bump (`E051`), resolve two majors simultaneously, and regenerate docs.

#### Scenario: 9-step settlement journey executes end-to-end against independent oracle (`B14a`, `B22b`)
- **WHEN** the automated settlement journey verification script runs Steps 1–9 against independent pre-computed expected hashes outside the output directory
- **THEN** all 9 steps match exact independent sums (`125200`, `125200000`, `62600000`), deduplicated ID digests, negative controls, and recovery steps without conflicting with `examples/21_payments_workspace/` (`124737`).

### Requirement: HTTP replay in the documentation benchmark lab
The portal SHALL render the candidate report using shared benchmark styles and include an embedded video, two downloadable aspect ratios, trial data, PRPL source and an editable offline IDE example.

#### Scenario: Replay and recover on mobile and desktop
- **WHEN** a reader selects an interval and changes pipeline depth at 320, 390 or 1440 CSS pixels
- **THEN** the readout, medians and trial table reflect the recorded samples and the browser decodes both videos
- **AND** the IDE reports `E005` for a numeric text payload and runs the restored route without networking
