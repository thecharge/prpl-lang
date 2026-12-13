# From first visit to first useful program

[Decision and priorities](beta-readiness.md) · [Language findings](language.md) · [Benchmark review](benchmarks.md)

## First program

The [README](../../../../README.md) and [Chapter 1](../../../../docs/language/01-hello-and-install.md) mix a checkout with a new project.
I installed the local Linux archive under a temporary prefix. The installer verified the checksum.
In an empty directory, `prpl init hello` created the package and printed correct next steps.
The book’s next command, `prpl run examples/01_hello.prpl`, returned E001 because that path belongs to the repository.
The diagnostic catalog describes E001 as a syntax error. A missing file deserves its own category.

**Suggested first-run instructions after installation.** These commands worked from the parent directory on the review machine.

```bash
prpl init hello
prpl run --vm hello/main.prpl
prpl check hello/main.prpl
prpl test hello/main_test.prpl
prpl build hello/main.prpl -o hello_bin
./hello_bin
```

The VM and binary both printed `Hello, PRPL!`.
Explain PATH, compiler prerequisites and supported downloads before showing native commands.
Show a checkout path separately. Label the package manager templates according to the [packaging guide](../../../../docs/guides/packaging-install.md).
Keep the alpha download distinct from future macOS and Windows bundles.

The [starter generator](../../../../crates/prpl-cli/src/commands_dev.rs#L204) writes separate copies of `greet`.
The native test passed. `prpl test --coverage hello/main_test.prpl` reported zero of one statements in `main.prpl`.
`prpl mutate hello/main_test.prpl` reported zero of zero mutants killed and 100%.
Have the test exercise the shipped function. Show one deliberate regression and its fix before introducing coverage.

Two useful precedents solve different parts of this problem.
The [Rust book](https://doc.rust-lang.org/book/ch01-03-hello-cargo.html) stays in the project it creates through build and run.
The [Go tutorial](https://go.dev/doc/tutorial/add-a-test) tests the actual greeting and shows a broken implementation.
Adopt that continuity. Keep PRPL’s explicit commands and quick VM start.

## Learning path

The local book source passed 15 tests on each engine. Both README tests also passed on each engine.
The public [single-page book](https://prpl.sndv.xyz/language/book.html) exposed 11 code links.
I opened each in a fresh Chrome page and read the IDE output.
Ten passed. [Chapter 5](https://prpl.sndv.xyz/language/05-schemas-and-validation.html) failed with E043 and exit 1.

The [source lesson](../../../../docs/books_doc_test.prpl) marks the CSV test `@e2e`.
The rendered code omits the tier and references `data/people.csv`.
The IDE ran it as a unit test and rejected file access.
Preserve the tier and supply the exact fixture in the virtual workspace. Keep the unit isolation rule.
Verify both a successful import and a malformed row. Fixture availability after restoring the tier remains untested.

The local [Playwright suite](../../../../web/e2e_playwright.mjs#L328) passed all ten steps.
It counts the chapter buttons but clicks only the first in that step.
Exercise every published link and compare its visible result with the lesson.
Chapter 1 shows a printed sum. The linked test displayed a pass summary without that sum.
Offer separate “Run example” and “Run tests” actions or show captured output beside the assertion.

| Reader’s question | Current friction | Proposed update and check |
| --- | --- | --- |
| Which level do I need? | 13 of 24 top-level examples hit E030 without a level. The fix suggests editing a manifest even for standalone scripts. | Put the minimum level on each snippet. Offer a copyable one-file command and the package setting. |
| Can I use units now? | The [syntax overview](../../../../docs/PRPL-Syntax.md) places units at Level 2. Example 11 checks and runs at Level 1. | Decide the intended level and generate the overview from feature tests. |
| What does failure look like? | Chapter 6 describes propagation but its function returns an integer sentinel. Example 03 uses bare `or return`. | Teach success, a specific variant, propagation and a deliberate fallback using the same port parser. |
| Does this code prove anything? | Chapter 11 tests three constants. The actual solver example lives elsewhere. | Show the actual obligation, then a counterexample. Label bounded checks separately. |
| Can I copy the GPU command? | The [target guide](../../../../docs/guides/targets-and-os.md) omits `--level 3`. The SPIR-V command failed with E030. | Show the level and both generated filenames. Run the exact rendered command in isolation. |
| Where is the debugger? | The [editor guide](../../../../docs/guides/editors-and-lsp.md) describes F5. The comparison guide defers DAP. The CLI reference omits its command row. | Explain VM debugging now and native debugging status separately. Test one breakpoint in each supported mode. |
| How do I call a library function? | The stdlib table gives names and short summaries. HTTP and SQL lack an explicit mock boundary there. | Publish signatures, returns, errors, capability, allowed targets, version and a failing example per effect. |
| How do I find the next project? | The example index stops at 20. The payments workspace and later patterns sit outside that path. | Group by task, mark prerequisites and link each source to a runnable project. |

Keep a short tour and a separate normative reference.
The current syntax page leaves precedence, evaluation order, alias constraints, copying, imports and exhaustiveness largely implicit.
For each rule, pair a valid example with a rejected example and a stable diagnostic.
The [Rust visibility reference](https://doc.rust-lang.org/stable/reference/visibility-and-privacy.html) illustrates how to discuss accessibility across module boundaries.
Index PRPL error codes by cause and recovery. Link CLI, editor and browser diagnostics to the same entry.

## Website

I inspected the public [home](https://prpl.sndv.xyz/), CSV lesson, [benchmarks](https://prpl.sndv.xyz/benchmarks.html) and [IDE](https://prpl.sndv.xyz/ide/).
The public homepage returned HTTP 200 and matched the local HTML byte-for-byte.
Chrome 156 ran at 844 CSS pixels high. Measurements below use the top of the first heading before scrolling.

| Page | 1440 wide | 390 wide | 320 wide |
| --- | ---: | ---: | ---: |
| Home | 190 px | 2,143 px | 2,388 px |
| CSV lesson | 124 px | 2,107 px | 2,354 px |
| Benchmarks | 150 px | 2,151 px | 2,378 px |

**Desktop.** Keep the amber and charcoal identity, visible version, search and interactive traces.
The homepage shows a docs sidebar, top navigation, four hero actions and a right rail containing only Overview.
The dark metrics card leaves a large gap above four unrelated facts.
The first screen offers no PRPL source. Give that space to an editable example and output.
Keep both rails for long reference pages where they aid navigation.

**Mobile.** The [780 px rule](../../../../scripts/build_pages.py#L996) places the full sidebar above the article.
Use a compact header with search and a contents disclosure. Put a skip link first in keyboard order.
Keep the heading and first action visible without scrolling through navigation.
At 320 px the benchmark document measured 363 px wide.
Contain chart scrolling within each figure and provide a text table.
Use [WCAG reflow guidance](https://www.w3.org/WAI/WCAG22/Understanding/reflow.html) for the 320 px check, allowing exceptions for genuinely two-dimensional content.

**IDE.** At 390 px the project tree occupied about 190 px. Source lines clipped and output tabs extended beyond the viewport.
Use a files drawer and full-width editor with reachable Run and Test controls.
Let output expand on demand. Keep source, cursor and error context when toggling panes.
Test touch, keyboard focus return, zoom, copy and share. Check a screen reader separately.
These observations do not constitute an accessibility audit.

### Full portal and keyboard replay

I also rendered every HTML file from the local site through a loopback server in Chrome 156.0.8078.47.
I blocked external requests, awaited load and font readiness, then allowed two animation frames after resizing.
The [135 viewport readings](pages.csv) include the editor. Its hidden headings can distort heading position metrics.
All 44 other pages placed their first heading below the first 844 pixels at both phone widths.

| Width | Median first heading across all 45 files | Documents wider than viewport | Widest document |
| ---: | ---: | ---: | ---: |
| 1440 | 128 | 0 | 1440 |
| 390 | 2109 | 11 | 957 |
| 320 | 2354 | 18 | 957 |

At 320, design patterns reached 957 pixels, CLI reference 766, language comparison 727 and example index 604.
Fix the shared layout before editing individual tables. Then verify each route again, including diagrams and code samples.
Give large figures their own horizontal scrolling region and keep the article at viewport width.
Test a fresh mobile load as well as a resized window. These measurements came from desktop Chrome with narrow viewports.

I opened the homepage at 390 pixels and pressed Tab until focus entered main.
The first stop was the brand. **It took 53 presses to reach the first link inside main.**
The first destination there was PRPL Docs. Put a visible-on-focus skip link before the brand.
Follow [W3C guidance for repeated content](https://www.w3.org/WAI/WCAG22/Understanding/bypass-blocks.html).
For acceptance, the first Tab should expose the shortcut. Enter should move focus and the viewport into the article.
The next Tab should reach a useful action. Repeat after search, opening the contents drawer and following a chapter link.

For the comparison page, publish three views in this order.

1. **Can I trust the output?** Show valid, malformed and equivalent escaped rows. Keep mismatches visible.
2. **How long does a change take?** Show check, unchanged build and [changed build](comparisons.md#from-edit-to-executable) side by side.
3. **What fits on my machine?** Pair streaming tools under the [same limit](ingestion.md#one-gib-under-equal-limits).
   Show the full-file slurp as a separate approach. Give each chart a table, sample count and download.

### Suggested homepage copy and layout

> **Build a small, fast data tool in PRPL**
>
> Describe the records you expect. Handle bad input explicitly. Compile the same program to a native executable.
>
> **Try the example** · **Install the alpha**

Use the existing validation example with an editable age beside the output.
Show the effect of changing 36 to 250. Explain the permitted range on rejection.
Place a short platform and limitations link below the buttons.
Move the compiler diagram after the example and place the measured results beside their methodology.

Use task labels such as “Validate a file”, “Debug a program” and “Compare tools”.
Replace “Compile-Time Guarantees” above RSS and size with “Measured on Linux”.
Replace “Every snippet and command” with a per-example verification label tied to a build.
Prefer concrete verbs over “honest”, “real”, “zero overhead” and universal speed claims.
Use one canonical host across the README, portal and deep links. Verify redirects before retiring old links.

## One example worth finishing

Carry the same checkout log through the book, IDE, CLI, debugger and benchmark page.
A learner should change one input and predict every result.

| Moment | What the learner sees | Proposed acceptance check |
| --- | --- | --- |
| First minute | A valid row, its schema and output | Change latency from 250 to 251 and observe the count change. |
| First 15 minutes | A malformed row and a recoverable error | Identify the field and explain whether the row counted. |
| First hour | An exported function, tests and a bounded stream | Break the function, watch its test fail and recover using the diagnostic. |
| Second hour | A native binary, a trace and a proof check | Match VM totals, inspect memory, and distinguish trials from a solver result. |
| Next project | A locked dependency and a versioned package | Rebuild offline and diagnose a stale lock without losing work. |

Keep this proposed sequence separate from the pinned learner study until its protocol changes explicitly.
Update [doc tests](../../../../docs/books_doc_test.prpl), [page generation](../../../../scripts/build_pages.py) and [IDE sources](../../../../web/app.js) through their normal workflow.
Avoid editing rendered copies.
