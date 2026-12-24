# Navigation and editor replay

## Installation

Two Linux binaries built from the same local source matched byte for byte.
Their SHA-256 digest was `178998016c5c75d25722349a095c5c089becb7aed29d6b795c11322fa0ffe784`.
Two archives matched at `77eeb6f2f2b211287ebe52855cff9040fca635e531e0d6f514b323fee8517b38`.
These checks used the existing alpha.7 version string during development. They do not qualify a final versioned release.

`scripts/verify_linux_archive.sh` replayed the installed README and built the greeting in an empty home with Zig.
The browser checked the 11 published blocks, autocomplete, the language server and the packaged vector example.
The installed station analysis kept 23 of 30 records and rejected an insufficient trend.
`prpl doc --help` once replaced the books with the default examples. The CLI now returns before generation.
Ten documentation tests passed, including preservation of existing files. The regenerated book matched all 20 tested entries.

## Following links

`web/test_sections.mjs` checked 73 indexed destinations in Start, Learn, Reference, Guides, Examples and Performance.
It checked section labels, breadcrumbs, current pages and reversible links within sections.
At 320 and 1440 pixels the browser followed both Web routes, searched for the thermostat and returned from Pulse.
It also returned to the originating lesson after opening the editor.
`web/test_portal.mjs` checked 75 pages at widths 320, 390 and 1440 at 100 and 200 percent zoom.
The three opening tabs and five demos retained their order. The lab separates eight experiments from the learning sequence.

`web/test_search_form.mjs` submitted a form to the VM server and the compiled server.
The browser showed status 400 for limit 101. Changing it to 2 returned `200 · Eve + Я · page size 2`.
Both servers handled exactly three requests including the page load. The browser VM refused to open a listener.
The request diagram in the HTTP guide follows these three requests.

## Editor

`web/test_ide_panes.mjs` exercised pointer and keyboard resizing, file creation and editing at both mobile widths.
It kept the selected OTel and WAT panes, cancelled a long loop and ran a second program printing 12345678.
The CSV editor test checked completion, types, diagnostic repair and undo.
All ten steps in `web/e2e_playwright.mjs` passed without console or page errors.
The original Test action passed all 16 language lessons with the CSV and JSONL fixtures.

`web/test_book_engines.mjs` changes the test declaration to a main function for Run.
It keeps helpers, assertions and inputs. All 16 VM outputs matched. Only two JIT programs ran.
Each unsupported program returned exit 3 with no output or module bytes.

| Chapter | VM | Browser JIT result or first unsupported feature |
| --- | --- | --- |
| 1 | Pass | Pass, 420 bytes |
| 2 | Pass | Range check |
| 2a | Pass | Null |
| 3 | Pass | Text |
| 4 | Pass | List |
| 4a | Pass | Field access |
| 5 | Pass | Recovery |
| 5a | Pass | Record literal |
| 6 | Pass | Variant test |
| 7 | Pass | Recovery |
| 7a | Pass | Method call |
| 8 | Pass | List |
| 9 | Pass | Generator |
| 10 | Pass | Quantity |
| 11 | Pass | Pass, 408 bytes |
| 12 | Pass | Field access |

## Syntax lookup and repair

The [syntax generator](../../../scripts/site_syntax.py) produced 206 index entries from headings and validated rows.
The [journey test](../../../web/test_syntax_journeys.mjs) resolved every entry and replayed all 22 alpha.7 bookmarks.
It searched symbols and names at widths 320, 390 and 1440.
The website and embedded help opened 16 programs each. The editor selected Run at level one and Test at level two.
It reset an incompatible tier, preserved source text and loaded both fixtures. Output matched the executed lessons in both views.
The table check matched 118 rows across views. All 75 pages passed the zoom and width checks again.

The curriculum now includes the [readings program](../../../docs/books_doc_test.prpl) as a required inline test.
The generator publishes its body and captured output. A dependency outside that body stopped generation and preserved the prior page.
The diagnostic named the missing program. Restoring the self-contained test restored identical bytes.
All nine [book checks](../../../tests/hooks/test_language_book.py) passed, including canonical formatting and 15 standalone native tests.
With caching disabled, the VM and native program both printed the six expected lines.
Moving the exclusive endpoint from two to three kept 90 before 30. Repair restored every line in both engines.
All 21 documentation tests generated 26 files. The staged and working tree comparisons passed in the temporary test repository.
All 14 candidate CLI checks passed after verifying the default PTX target in both the artifact and compiler report.
The recursive candidate formatter check passed on the working examples.

## Reading the reference with a keyboard

For 33.12–14 run [the access check](../../../web/test_reference_access.mjs) with Node and Chromium.
The [operator test](../../../web/test_operator_tables.mjs) matched 118 rows across the portal and editor.
The browser found each header in the accessibility tree and matched the cell count of every syntax row.
It copied the complete readings program through the clipboard, including indentation, at 320, 390 and 1440 pixels.
At 200 percent the 320-pixel layout had two horizontally scrolling tables. The others fit the available space.
Five tables in the desktop help pane needed scrolling. Each wide region responded to both arrow directions.
The first implementation added a second scroll wrapper around preformatted tables. Keeping their original wrapper fixed the failure.
The portal test checked all 83 pages at both scales with reduced motion and recorded zero failures.
Both views ran all 16 programs. All 22 former bookmarks and 206 destinations resolved again.

The [study protocol](../../../docs/studies/USABILITY_STUDY_PROTOCOL.md) separates prompts from scoring and records original failures and repairs.
An automated trial needed level two. Removing the waiting key gave E005. Including the old reading gave F001.
Restoring each published test passed in both VM memory backends at level two.
The Web and trace checks are recorded above and in [HTTP evidence](http.md).
These automated runs do not establish learner outcomes. Reader sessions and replays remain open.
