# Tasks: PRPL v1.0.0-alpha.7 — Core Language, Self-Documenting Engine, Examples & UX Overhaul

## 1. Core Language & Compiler Features (All Backends: VM, C11, LLVM, Cranelift, WASM, Embedded)
- [x] 1.1 Implement single-line ternary expression (`<cond> ? <true_expr> : <false_expr>`) across lexer/parser, type checker, PIR, VM, C11, LLVM, Cranelift, and WASM-lite.
- [x] 1.2 Implement native power operator (`^`, right-associative, higher precedence than `*`/`/`) for `int`, `float`, and `Decimal` across all backends.
- [x] 1.3 Implement first-class `Decimal` arithmetic (`+`, `-`, `*`, `/`, `^`, comparisons) with automatic widening when combined with `int` or `float` (no `.add`/`.mul` boilerplate) across VM, C11, LLVM, WASM, and Embedded.
- [x] 1.4 Implement unified single-and-multiline backtick string (`` `...` `` with `{expr}` templating) per confirmed migration policy, removing `"`, `'`, `"""` forms.
- [x] 1.5 Implement true streaming, schema-validated writers: `write_csv`, `write_psv`, `write_tsv`, `write_json`, and `write_jsonl` across all backends.
- [x] 1.6 Verify & add compiler E2E tests for multi-type spreads (`...TypeA, ...TypeB`), custom validation messages, and enum-keyed records/maps.

## 2. Self-Documenting Compiler & Test-Driven Doc Generator (Zero Hardcoded Doc Strings)
- [x] 2.1 Upgrade `prpl doc` so `@doc("section/subsection")` on any `.prpl` test dynamically contributes its plain-English wording, positive+negative code, and verified output to the generated Reference, Book, Stdlib, and Examples docs.
- [x] 2.2 Auto-generate exhaustive per-module Standard Library Reference (all 32 `std/*` modules) with descriptions, positive+negative test-sourced examples, and a per-module `VM | C11 | LLVM | WASM | GPU | Embedded` compatibility matrix.
- [x] 2.3 Auto-generate exhaustive Language Reference from compiler tables + `@doc` tests: every reserved keyword with example, every operator (including `? :`, `^`, unary) with precedence & example, every primitive + exact `std/time` & `std/iso` type, spreads, lists, slices, destructuring, objects/records, schemas, enums & enum-keyed structures, decorators, pipes/filtering/`cap`, testing/proofs, and `pkg.toml` packages/config.

## 3. Site UX, Compact Hero & Interactive Browser Animations
- [x] 3.1 Redesign `site/index.html` hero (compact, clean layout) with short tab titles **`Web`**, **`Math`**, **`Lazy`** sourced from real compiler tests (`Web` includes `/health`, OpenAPI, CRUD, metrics, idiomatic PRPL error handling; `Math` uses `^` + `|>` + `mem.limit`; `Lazy` streams a typed JSONL file with safe error handling).
- [x] 3.2 Rewrite Quick Start & Install cleanly from scratch.
- [x] 3.3 Build interactive browser animations for Memory Backends (`tree`, `slab`, `fixed_slab`, `heap`, `Ring`, `Board`, disk spill, limits, when to use each) and Distributed/`cap`/GPU/Embedded execution.

## 4. Exhaustive Step-by-Step Language Book (Chapters 1–12) & Examples Overhaul
- [x] 4.1 Add clear step-by-step instructions to every chapter and lesson (starting with Ch 1 "Your First Function and Test"), using plain simplified English (`<= 20` words/sentence) with positive + negative test cases.
- [x] 4.2 Overhaul Ch 4–6 (exhaustive types, multi-type spreads, custom validation messages, lists/slices/objects, enums & enum-keyed structures), Ch 7–8 (exhaustive memory backends + `cap` + interactive animations), Ch 9 (real JSONL file streaming + streaming `write_csv`/`psv`/`tsv`/`json`/`jsonl`), Ch 10 (units + native `Decimal` math equations like `a + b^2`), Ch 11 (exhaustive Testing, Property, Fuzz, SMT Proofs, Targets), Ch 12 (exhaustive HTTP capabilities, TLS, Auth, OpenAPI), and unified Packages & `pkg.toml` Configuration chapter/section.
- [x] 4.3 Overhaul `examples/` so every example is production-grade, consistently named, self-documented, and passes `prpl test` (positive + negative cases) across backends.

## 5. Full Verification & Qualification
- [x] 5.1 Run full `cargo nextest`, mutation qualification (100% kill rate), `check_docs_standards.py` (Vale/STE `<= 20` words/sentence, 0 broken links, 0 drift), and all Playwright browser suites (`e2e_playwright.mjs`, `test_portal.mjs`, `test_http_ping.mjs`, `test_vector_db.mjs`).

  - The local alpha.7 workspace run passed all 901 nextest cases with zero skips.
  - Chrome passed the 10-step IDE suite, HTTP replay, vector search and five live demos.
    The portal suite passed 71 pages at 100% and 200% zoom across three widths.
  - Documentation standards passed on 62 Markdown files. The generated portal had zero drift and zero broken links.
  - The verified mutation campaign caught all 463 viable mutations. The release rehearsal remains a separate gate.

## 6. Yesterday example and local assessment

- [x] 6.1 Recover and replay the closest past for the [PRPL logo](../../../examples/yesterday/README.md). Check both engines in `scripts/verify_examples.sh`.
  - Local alpha.6 passed eight tests on C11 and both VM memory backends. VM statement coverage reached 133/141 after JSON support.
  - The VM, native, optimized native and Node WASI runs produced identical output. ASan and UBSan replay matched.
  - The logo needs four edits. Three best histories agree on 58 cells. The displayed correction has one exact history.
  - An independent local enumeration checked all 256 two-column targets against all 256 seeds.
  - Z3 proved the local rule. Changing the inclusive count from four to five failed the proof and transition 39.
    Restoring four recovered the proof and integration tests.
- [x] 6.2 Check indexed compound assignment on both engines. With `let mut a = [1]`, `a[0] += 2` printed 2 on both.
  - The delivery tests now require 3 and single evaluation of both operands on VM, C11 and optimized C11.
    They also check overflow, out-of-bounds indices and recovery. Browser WASM reports F002 and recovers to 3.
- [x] 6.3 Restore the candidate CLI and language book hook suites. Check stale quoted fixtures and syntax expectations.
  The local run reported five failures and one error in the CLI suite and 18 failures in the book suite.
  The rebuilt alpha.7 CLI passed all 14 candidate tests and seven book tests. Book regeneration matched.
- [x] 6.4 Update the quoted pair fixture in `benchmarks/http_ping/verify_example.py` and rerun `scripts/verify_examples.sh`.
  The alpha.7 CLI passed the full verifier, including HTTP, snapshot recovery, sanitizers and memory limits.
- [x] 6.5 Verify local browser editing, invalid input recovery and exact replay with `node web/test_experiments.mjs`.
  - Chrome ran both sources through the browser WASM VM. Reversing the correction recovered one exact past.
  - An invalid edit showed a diagnostic. Removing the separation changed 552 links to 1,128. Restore recovered 552.
  - Both pages appear on the home page and under Examples. No publication or release qualification occurred.

## 7. Hopf Loom

- [x] 7.1 Generate the [ring paths](../../../examples/hopf_loom/README.md) and classify links in PRPL.
  - Six tests passed on C11 and both VM memory backends. VM statement coverage reached 100/107.
  - `scripts/verify_loom.py` compared both engines with independent trigonometry and polygon crossings on five designs.
  - Z3 checked the ring index bound. The proof covers neither topology nor manufacturing clearance.
- [x] 7.2 Export browser meshes and editable CAD. Verify both exports with SolidCraft.
  - The CLI read 196,608 STL faces and generated 48 individual solids from the default command stream.
  - The maximum measured center error was below 0.001 mm. The site includes the SolidCraft and STEP models.
- [x] 7.3 Render native paths with Blender and encode with FFmpeg.
  - The six-second film has 192 frames at 32 FPS. Chrome played it and downloaded the CAD script and STL.
- [x] 7.4 Investigate unit arithmetic across engines. A radian quantity times a float failed on the VM with F003.
  - Recheck equivalent typed and scalar angle sweeps on C11, VM and browser. Require finite matching coordinates.
  - Hopf Loom now uses typed radians. `scripts/verify_loom.py` matched both sweeps and validated five designs.
  - `web/test_experiments.mjs` matched all 6,144 browser points and rejected nonfinite values.

## 8. Interactive examples and renderer checks

- [x] 8.1 Show draw rate, mesh array size and peak PRPL VM allocation separately on Hopf Loom.
  - Chrome observed a positive draw rate in motion, a paused state and 6.00 MiB dropping to 0.25 MiB on isolation.
  - Memory values exclude browser and GPU overhead.
- [x] 8.2 Render [Bloody Good](../../../examples/bloody_good/main.prpl) from PRPL trajectories and export a film.
  - The initial native slab overflowed with separate arrays per sample. Packed coordinates preserved all 30,184 positions.
  - After retuning the motion, the VM and both native memory engines emitted identical default output.
  - FFmpeg produced 210 frames of H.264 at 1440 × 810. The CPU playback sample averaged 60 FPS in headless Chrome.
  - Chrome with SwiftShader rendered the two WebGPU passes. A second software configuration produced blank frames.
    The first-frame check switched it to CPU and a repeat capture showed the droplets.
- [x] 8.3 Measure sustained frame pacing and test device loss on physical WebGPU hardware before release.
  - `web/test_blood_hardware.mjs` captured assembly, airborne and pooled frames on AMD RDNA 3 and CPU.
  - At 4× speed, 940 animation callbacks averaged 60.01 FPS on WebGPU and 60.07 FPS on CPU.
    The 95th percentile intervals were 16.9 ms and 17.8 ms. Playback finished after explicit GPU device destruction.
- [x] 8.4 Run [Event Horizon](../../../examples/event_horizon/main.prpl) with the design system in both terminal and browser.
  - The exported ANSI frame matched the CLI host byte for byte. A local pseudo-terminal changed tilt, theme and contrast
    and returned to canonical input on Q.
- [x] 8.5 Compile [Echo Vault](../../../examples/echo_vault/main.prpl) to WASM in the browser.
  - A scripted route with perfect aim cleared all seven sentries and reached the exit with 79 HP.
    Keyboard checks restored a sentry via rewind. Editing the PRPL map changed the view and restore recovered it.
- [x] 8.6 Run local checks for the three new packages and all five experiment pages.
  - Nine PRPL tests passed on VM and C11. Each package passed its spelling and formatting checks.
    Default output matched on VM, tree C11 and slab C11. Coverage was 39/44, 47/61 and 99/113 statements respectively.
  - `node web/test_experiments.mjs` passed. `node web/test_portal.mjs` checked 71 pages at 100% and 200%.
    Site regeneration matched with zero broken links. Ownership and complexity checks passed.
- [x] 8.7 Reconcile examples-wide spelling findings. The workspace scan reported 462 issues, including the Hopf Loom
  references in the example index. The alpha.7 CLI reported zero issues in 166 files.
  Package vocabulary remains local. The offline dictionary covers Hopf, loom, tour and pow.

## 9. Candidate fixes and checks

- [x] 9.1 Resolve portal colors and motion from the shared design tokens. Verify computed styles on all five demos.
  The Chrome experiment suite passed with normal and reduced transitions. Event Horizon also matched the CLI ANSI frame.
- [x] 9.2 Restore the complete release mutation selection. Remove the alpha.6 file allowlist.
  The local inventory found 585 mutations before qualification. The inventory alone does not establish a kill rate.
- [x] 9.3 Repair the read-only policy check, thread flags, browser allocator and untyped property generator.
  The native policy, compiler argument, LLVM browser, WASI and property regression tests passed.
- [x] 9.4 Verify C11 checkpoint compatibility and the live HTTP contract.
  Seven focused tests passed, including trace corruption, maximum payloads and recovery from invalid JSON.
- [x] 9.5 Repair the vector verifier's shutdown and quote expectations.
  The native server drained requests on termination. The sanitizer and VM digest checks matched Node at all tested lengths.

- [x] 9.6 Restore grammar fixture coverage for backtick text and conditional expressions.
  Baseline verification passed 29 code blocks, 25 rejection cases, 262 rules and six subsystem tier checks.
- [x] 9.7 Check formal evidence. Both solvers verified 16 queries. Carcara checked ten certificates.
  Alive2 and the three Quint and Apalache specifications passed.
- [x] 9.8 Repeat qualification on a clean revision after correcting the failures found on `7dd5792`.
  The first campaign reached its deadline after 462 of 585 mutations. It recorded 184 caught, 89 unviable,
  161 missed and 28 timed out. No qualifying receipt was issued.
  The second campaign on `ff8511d` finished all 557 mutations with 451 caught, 93 unviable, eight missed and five timeouts.
  Added tests for archive listings, WASM sections, debugger output, linking, decimal powers and escaped delimiters.
  The scheduler now tries adjacent unit tests before fuzzy integration matches. Package fallback remains mandatory.
  The updated candidate passed all 900 workspace tests with zero skips, Clippy, formatting and the standards checks.
  The third run on `9061af1` failed the C11 baseline during TLS recovery. Three workers tested 448 of 566 mutations.
  No receipt was issued. New tests reproduce the host TLS failure and check the static fallback.
  Run `f9ee998` reached 566 mutations. One VM test timed out after repeated Cargo package cache waits.
  The report recorded 462 caught, 103 unviable and no misses. The timeout prevents qualification.
  The old nextest filter also skipped 25 baseline tests. Remove it and share each group across fewer concurrent builds.
  All 21 scheduling and evidence tests passed. The CLI and WASM were rebuilt.
  The clean `b6d6719` campaign passed in 774.571 seconds within the 20-minute budget.
  The four baselines passed 826 tests with no skips. All 566 mutations ran.
  The verifier confirmed 463 caught, 103 unviable, zero missed and zero timeouts.
  Verify the receipt against the release commit before packaging and rehearsal.
- [x] 9.9 Correct decimal debugger inspection and report F004 for decimal division by zero.
  Tests cover conversion, comparison, arithmetic and non-finite inputs. The updated workspace passed 895 tests.
- [x] 9.10 Separate native package baselines and try related integration tests first.
  All 17 scheduling, history and package tests passed. Inconclusive predictions still run the package checks.
- [x] 9.11 Open deep-linked projects directly and index other files in batches.
  The vector browser suite passed edited graph queries and cancellation during a project switch.
- [x] 9.12 Count dispatched requests after TLS negotiation. Check rejection followed by one trusted request.
  Both TLS paths passed. An overlapping build changed the compiler digest during catalog verification.
  An isolated rerun passed all 901 workspace tests with zero skipped and a stable compiler digest.
- [x] 9.13 Intersect learned test names with the original nextest filters. Keep the full fallback for inconclusive predictions.
  All nine history tests passed, including the moved detector and unrelated failure cases.

## 10. Examples, language reference and performance lab

- [x] 10.1 Require backticks for PRPL text across the examples, guides, generated lessons and release fixtures.
  The parser accepted all 159 example files. The lexer checked 141 documentation snippets.
  Each rendered snippet matched its IDE link. All 50 constrained decoding tasks passed the oracle.
- [x] 10.2 Preserve CSV field delimiters, embedded commas, doubled quotes and multiline fields.
  The VM and native format checks passed. Chrome checked a quoted field, an invalid count and recovery.
  Both language servers passed the CSV protocol test. No CSV codec change was needed.
- [x] 10.3 Add the illustrated example gallery, searchable source reader and language chapter navigation.
  Chrome checked the portal, lessons, six file formats, CSV editing, examples, HTTP, vector search and IDE journeys.
  The regenerated site passed the documentation checks with zero drift and zero broken links.
- [x] 10.4 Compare measured values using separate scales for each unit in the performance lab.
  Chrome checked all 15 workloads, the DBpedia comparison and keyboard access. The charts use existing measurements.
- [x] 10.5 Enforce the approved breaking change for the alpha.6 to alpha.7 transition.
  The previous gate failed on `examples/01_hello.prpl` at Level 1. The updated comparison checked all 432 pairs.
  The pinned release accepted 226 pairs. The candidate accepts the four unaffected originals and every migrated pair.
  All 222 affected originals require E001 at the pinned file and line. No parser compatibility mode exists.
  Local report `target/delivery/compatibility-1797858575715972441.json` includes the checks and paired timings.
  All 24 delivery tests passed. Repeat with the packaged binaries in the release workflow.

## Release rehearsal evidence

- The `1de00d3` packaging measurement passed in 165.4 seconds. Both compiler binaries and all four archives matched.
  The clean Docker install, CLI, LSP and browser completion checks passed.
- The first `./release.sh --dry-run` passed 901 workspace tests and stopped at 74% on the C11 Mull gate.
  The minimum is 80%. New tests cover board history, trace encoding, scheduler bounds, handle reuse and spill cleanup.
  The complete runtime gate then passed at 83%, including sanitizers, ARM64 and CBMC.
- Migrated PRPL literals in the container, Python, HTTP and compiler policy fixtures.
  Eight container cases, the blocked write check and both Python interop tests passed.
  Repeat qualification, packaging and rehearsal on the clean revision. Keep beta separate.
- The `fc46e4e` packaging measurement passed in 147.1 seconds. The rehearsal passed deep assurance and packaging.
  Delivery stopped at strict OpenSpec validation. The documentation overhaul lacked a specification delta.
  Added scenarios for the showcase, language reference, navigation and authenticated release evidence.
  All ten OpenSpec items now validate. The spelling workspace used a quoted import and failed three checks.
  After migration, all three spelling tests, the editor protocols, generated books and feature tiers passed.
- The `c46ec59` rehearsal passed the 432 compatibility checks and all 127 VM and C11 comparisons.
  Two generated documentation fixtures still showed quoted tests. Regenerated both with backticks and kept the intentional hand edit.
  All 167 cases and 127 comparisons passed locally. Coverage and differential receipts now include the actual conformance files.
- The home page now offers one primary action and a small install link above five demo thumbnails.
  The three larger programs open as IDE projects below the gallery. The JSONL project includes its orders file.
  All three passed in both browser memory backends. All five demos passed and Chrome checked 71 pages at both zoom levels.
  Repeat the complete qualification and release rehearsal on the new revision. Keep beta and publication separate.

## 11. Local candidate recovery

- [x] 11.1 Match mixed Decimal operations, comparisons and reciprocal powers on VM, C11 and LLVM.
  The packaged `4b7bb35` rejected a millionth and rounded a 17-digit float. Two unequal values compared equal.
  Its negative power lost the 18-place scale. The rebuilt CLI passed `decimal_native_math_e2e` with native caching disabled.
- [x] 11.2 Reject overflowing division with F002 and retain F004 for zero divisors.
  The native compiler printed incorrect quotients for overflowing scale factors and mantissas.
  Both engines rejected four invalid calculations and recovered with exact rounding and division.
- [x] 11.3 Replay the packaged HTTP example's typed JSON contract after an interrupted request.
  The `4b7bb35` rehearsal stopped at the stale plain-text expectation in `benchmarks/http_ping/test_handler.py`.
  The native and VM servers rejected malformed JSON and empty messages before serving the complete request.
- [x] 11.4 Restore the document path check after the backtick transition. Require E039 and subsequent valid generation.
  The old fixture stopped at E001. The rebuilt CLI passed all 21 STRIDE tests and four IDE checks.
- [ ] 11.5 Verify mutations, measure packaging and complete the full local rehearsal on the corrected commit.
  Require the authenticated rehearsal receipt, matching archives and a clean checkout. Stop before publication.
  At `4d94208` all 566 mutations were caught or unviable and packaging took 170.156 seconds.
  The first attempt exhausted disk space during coverage. The retry passed coverage and stopped at a stale browser proof.
  Retain both logs under `target/delivery/alpha7-4d94208-rehearsal*.log`. Repeat on the clean revision.
  The completion record is the verified `target/qualification/release-rehearsal/<commit>.json` for that revision.
- [x] 11.6 Restore the homepage introduction, guide links, installation and visible Web, Math and Lazy tabs.
  The new first-visit assertion failed on the collapsed samples. All three projects now run and test in Chromium.
  The portal passed 71 pages at three widths and two zoom levels. All five following cards are byte-identical.
  Each project has its own entry point and capabilities. The HTTP example rejects invalid updates and recovers.
- [x] 11.7 Preserve Decimal values after leaving a bounded arena.
  The tree backend returned 2.50 twice and the slab backend failed on the JSONL total.
  The regression in `decimal_native_math_e2e` now returns 100.50 and 2.50 on the VM and both native backends.
  The streaming program passed address and undefined behavior sanitizers on tree and slab.
- [x] 11.8 Use backticks in the browser proof and rejected filter fixtures.
  The retry failed at E001. The corrected test observes inconclusive, failed and proved trials,
  checks E005 and recovery, and passes all 56 builtin programs in Chromium.
- [x] 11.9 Correct the native IDE fixtures and verify recovery in the container.
  At `e48cf93` the local API fixture stopped at E001 during the container journey.
  The API now requires E001 for an old quote and runs a valid interpolation immediately afterwards.
  The editor tests use backticks for formatting, E005 and recovery. The diagram check now opens chapter five.
  All 25 Docker IDE steps, the sandbox checks and typed CSV passed with the rebuilt local CLI.
  See `target/delivery/alpha7-e48cf93-rehearsal.log` for the failed attempt. Repeat 11.5 on the new revision.
