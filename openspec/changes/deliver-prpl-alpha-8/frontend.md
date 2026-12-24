# Alpha.8 language and portal checks

These local results cover the baseline, table repair and reference cases.
The candidate still needs the remaining [register](tasks.md) checks.

## Independent baseline

The released Linux x86_64 CLI comes from v1.0.0-alpha.7 at `058595f946c99b62670a3631e5175cffc6f1357d`.
The release archive has SHA-256 `d543c20ef3add5f75e1998692ac4e23eef4dcd7d098246e0faf784aea38f6e6c`.
The extracted CLI has SHA-256 `792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544`.

`PRPL_NO_CACHE=1 python3 -B tests/hooks/test_alpha8_baseline.py` passed three tests.
The suite checks 19 VM outcomes from [the review](evidence.md) and 241 beta links.
It rejects altered CLI bytes, missing or added IDs, duplicate links and stale line numbers.
The delivery and qualification suites passed 24 and 10 tests respectively.
Historical migration fixtures keep their original alpha.6 comparison.

## Operator tables

Before repair, logical OR, pipeline and the systems level occupied six, six and four cells.
After repair, the widths are four, four and three.
The examples index also had a split pipeline.

`python3 -B tests/hooks/test_operator_tables.py` passed five checks covering both renderers, including damage and bytewise recovery.
The prose check examines each rendered help cell and rejects oversized sentences and paragraphs.
`node web/test_operator_tables.mjs` compared 85 syntax rows in Chromium across site and embedded help.
It checked selected text for both operators, a pipeline expression and the mixed fixture.
`scripts/check_docs_standards.py` passed with a fresh site and zero broken links.
Ownership, reader inventory, complexity and file length also passed.

## TypeScript reference

`python3 -B tests/hooks/test_type_contract.py` passed two tests.
The npm lock pins TypeScript 6.0.2.
The compiler entry has SHA-256 `2cf94b017788761cff62c0f58d6fa3c299afd0c51f6576ca5786f5762b172962`.
The eight [pairs](../../../tests/language/type_contract.json) reproduce all four expected errors and four acceptances in separate modules.
Removing the wider union produces TS2411. Restoring it recovers the exact diagnostic list.
The PRPL phases describe expected behavior. Runtime enforcement requires separate VM and C11 evidence.
A dynamic store must accept retries and reject key_name without changing the prior label.

## Indexed record implementation

The original grammar rejected seven corrected declarations. The formatter removed a space from a dictionary signature.
`scripts/verify_baseline.sh grammar` passed after repair.
The [shared fixtures](../../../tests/grammar/record_types.tsv) have seven positive and thirteen negative examples.
The Rust syntax tests passed all 61 cases, including exact UTF-8 ranges and duplicate key recovery.
The checker suite passed 106 existing cases. New tests check both declaration orders, lookup types and literal boundaries.
The integer tests include adjacent values above 2^53. The Boolean tests cover both directions.
The PIR test compares the outer alias and a shadowing Boolean dictionary.
The VM test inspects the binding and its earlier copy after a rejected write.

The first native replay failed with F003 because the index expected an integer.
After repair, both engines print value and 5 for the widened and nested examples.
Both store 8 in retries and reject the subsequent key_name write with F005 on line 4.
The [CLI replay](../../../tests/hooks/test_indexed_records.py) passed eight tests with native caching disabled.
It also checks an absent field, a hyphenated key, a copied record and a spread.
The candidate CLI, language book and IDE suites passed 14, seven and two tests respectively.
The example formatter and language book generator checks passed.

## Tags, composition and file boundaries

The checker narrows named record alternatives after tag comparisons and early returns.
The VM and C11 report `replies[1].kind` for an unknown tag and `replies[0].problem` for a missing payload.
Invalid indexed fields keep the nested path in both engines.
The composition test rejects incompatible intersections and conflicting spread values. It reads the rightmost counter and verifies the earlier copy.
The file test writes 16 keys from loop scopes, reads the JSON file back and compares every key independently.
VM, native tree and native slab each printed value, 1, 16 and the invalid path `rows[0].attempt`.
This checks JSON. Other file formats and larger memory workloads need their own evidence.

## Scope and refinement regressions

The generator memory case failed in two native parity suites.
Its VM consumer could no longer read the total from the enclosing function.
The [nested regression](../../../crates/prpl-vm/tests/ergonomics_and_types.rs) also failed with F003 before repair.
The VM now suspends generator bindings while preserving region depth. The nested sum is 405.
The seven package test run passed after repair, including the native sanitizer suites.

The [range suite](../../../crates/prpl-cli/tests/integer_ranges.rs) then found a rejected computed port before spread validation.
The checker now follows the same surviving field graph as both execution engines.
All 22 range tests and three module binding tests passed with native caching disabled.
The suite covers 0, 1, 65535 and 65536 at direct bindings, aliases, mutations, parameters and returns.
It also checks nested records, package imports and JSON casts.
It distinguishes adjacent signed integers around 2^53 and rejects invalid arithmetic assignments.
Two [quantity tests](../../../crates/prpl-cli/tests/delivery_e2e.rs) passed, including addition, subtraction and specialized calls.
These checks do not measure unit allocation in hot loops.

## Mapped records and indexed reads

The [grammar cases](../../../tests/grammar/record_types.tsv) initially failed all seven new mapped declarations.
After repair, both parsers accept all 16 valid declarations and reject all 18 invalid forms.
The [syntax tests](../../../crates/prpl-syntax/tests/mapped.rs) check projection spans, array dimensions and binder collisions.
They reject cycles, duplicate outputs, open remaps and 4097 keys. Each rejection has a smaller working case.
The resolver test repeats a substitution 100 times with zero more expansions. A different argument increases the count.

The [CLI cases](../../../tests/hooks/test_indexed_records.py) exercise all eight TypeScript pairings.
VM and C11 print W 2 for the label and partial update, then W 1 when the update omits waiting.
Both preserve port 443 on omission and accept 65535. Explicit null and 65536 fail at port.
The suite also exercises enum keys, open maps, nested type arguments and writable copies.
The two mixed examples show both repairs. Each corrected example runs in both engines.

The [editor tests](../../../crates/prpl-lsp/tests/package_fields.rs) passed nine cases.
They verify the remapped label, readonly completion, text hover and original key range after an emoji.
Navigation covers earlier declarations in the active buffer. Cross-package projection navigation remains unverified.
The old WebAssembly bundle rejected the corrected program.
After rebuilding, [Chromium](../../../web/test_mapped_types.mjs) matched three CLI diagnostics and the repaired program printed W 2.

The presence checks found unchecked optional returns for plain integers.
Five stale dictionary reads now fail at the return. Each recovers with an explicit default.
The VM and C11 agree on guarded literal and variable keys.
The checker conservatively clears presence facts when passing a dictionary into a call or entering a loop.

## Word disjunction

The [release scan](../../../tests/hooks/test_word_or.py) reads 634 PRPL files at the pinned alpha.7 commit.
287 contain the word. One intentional newline error produces two parse diagnostics.
The [visitor](../../../crates/prpl-check/examples/word_inventory.rs) records 988 defaults by UTF-8 byte range, source expression and inferred domain.
The scan checks the digest of the ranges and expressions separately from the types.
The isolated checker inferred 59 results, 29 optionals, four other types and 896 unknowns.
No inferred plain Boolean appeared. An unknown domain alone cannot establish compatibility.

Review of the unknown expressions found collection reads, conversions, fallible calls, field accesses and chained defaults.
Only six sites have literal Boolean defaults, including three identical site copies.
The two board reads use Board<bool> in hnsw_sq8.prpl at lines 184 and 678.
The response field in mini_qdrant_server.prpl at line 23 is optional in api_schemas.prpl.
All six keep recovery. The scan verifies the declaration lines and operator spans against the release.
No released example required rewriting. Dynamic values outside that corpus remain unclassified.

The comparison runs the verified alpha.7 binary and current CLI on VM and C11.
Plain false now takes the right operand once. Previously it skipped the operand.
Keeping the left expression restores the old result and effect trace for each changed case.
Present false survives optional and result recovery. The control checks include nested cleanup, early return and failing exit.
An initial run missed native cleanup on skip and stop. The emitter now unwinds through the current iteration.

Grouping initially changed when pipeline checking cloned arguments. Clones now share the source operator identity.
Typed lambdas and guarded dictionary reads also failed before repair. All nine comparison tests passed after repair.
Chromium matched the CLI diagnostic for an invalid right operand and distinguished plain and optional false.

## Integer expressions

The grammar and formatter cover 16 accepted and six rejected integer cases.
Both static renderers and Monaco distinguish infix `xor` from a binding and a module member.
The [integer suite](../../../tests/hooks/test_integer_ops.py) and word-operator suite passed nine groups each.
They include 154 computed patterns against an independent Python calculation and 216 invalid-count checks with the original line on VM and C11 with optimization on and off.
Operators check the operand width for 8, 16, 32 and 64 bits, including projections and named aliases. Library masks remain separate.
The 202 Rust checks also exercised direct PIR evaluation, symbolic branches, WebAssembly and optimizer translation validation.
Cranelift object execution needs a separate check.

## December 24 integer replay

Earlier unsigned 64-bit results printed as signed values. A shift by 64 on
a 128-bit input faulted in the VM and generated an undeclared record in C.
The initial focused checks in `target/review.TsZHX7m9/g4-ops-before.log`
failed 27 comparisons. The new PIR word operations carry width and signedness
to the interpreter and C, including binding and returning values through
aliases. The interpreter uses fixed 256-bit storage for the wide arithmetic.
The C implementation uses 32-bit limbs and keeps values that fit in a scalar
in their existing slot.

`g4-word-all3.log` passed 15 groups on the local compiler with SHA-256
`52a4bcc34f7a7da9a016c6cf2799c26b3a2a2403897b396a649583efcd09af10`.
The cases include negative, zero, last and excessive shift counts for signed
and unsigned 8, 16, 32, 64, 128 and 256-bit inputs and both pointer-sized
types. A shift by 32 on `usize` succeeds on the 64-bit host and produces
F002 at line 4 on 32-bit browser WebAssembly. The C arithmetic harness
compares 15,459 input pairs with independent Python integer results under
ASan and UBSan. The ESP32-C61 check runs the device ABI on the host.

The wider Rust replay (`g4-rust4.log`) found five failing targets.
`g4-wabi-before.log` isolates an external `usize` argument emitted as `void`.
After the ABI fix, both sanitizer conformance suites passed (`g4-wabi-c11.log`).
`g4-smtw1.log` passed 17 real solver tests including unsigned comparisons,
high-bit shifts, increment overflow and an explicit unknown for a 128-bit
operation. `g4-vj1.log` passed 29 standard library, four document and 55 VM
tests after moving wide JSON number output out of the decoder. `g4-wconvert1.log`
passed the cast, assignment and nested wide JSON checks on compiler
`1f1dc8fce15c7f7e76a970a559017df79dd4ba7c62be8eeb75c9944b9830c0b0`.
Negative values and narrowing a 97-bit result to `u64` fail before truncation.

The final `6.16 replay in `g4-word-all5.log` passed all 18 groups on
`ed245b838768d5ea658d32ec9a9539500c436d1fe3653745db6c05331d29a66d`,
including 378 invalid shift cases across the interpreter and both native modes.
The ten-crate replay in `g4-rust5.log` passed 662 tests with no ignored tests.
The checks cover the syntax, checker, PIR, optimizer, VM, standard library,
test runner, C11, Cranelift and SMT crates.
The remaining aggregate and collection checks stay open.

## Reading and running the lessons

The starter check ran the VM, test and compiled greeting in fresh projects.
Double quotes produced `E001`. Replacing them with backticks printed the edited greeting.
Chromium followed the README link, ran the starter, edited the name and passed the test before and after the edit.
Installing a packaged alpha.8 artifact remains open.

The two books now use links in place of speculative diagrams.
The curriculum produced 25 files from 19 tests. The seven book checks passed, including missing lessons and native syntax examples.
The new lessons cover permission flags, sensor corrections and report keys.
The first site build omitted all three untracked chapters. Adding the Markdown pages to the index restored them.

The old comparison URL redirects to the typed CSV lesson. Search and recording scripts exclude the retired article.
Chromium compared 89 syntax rows against IDE help and followed the redirect.
It caught a missing chapter marker and excess space above the Internals heading on phones.
After both fixes all 74 tested pages passed at three widths and two zoom levels.
The same run exercised the Web, Math and Lazy programs and all five demo destinations.
The 598-file site matched a fresh build with zero broken links.

## File-local imports

The [parser tests](../../../crates/prpl-syntax/tests/import_aliases.rs) check path and alias spans after multibyte text.
The grammar and formatter passed three accepted and four rejected alias cases.
The original negative package case now checks a missing name after `as`. A named alias is valid.
Both local ranges receive `E014` for conflicting bindings. A renamed standard module reports the new name for stale references.

The [CLI tests](../../../crates/prpl-cli/tests/module_bindings.rs) check separate public types and one initialization per resolved directory.
The first sibling test printed 12 twice. Both files selected the same dependency before the fix.
The shared resolver now binds sibling qualifiers before merging files. Both engines printed 12 then 18.
The map and board lesson compares both implementations of `get` and prints three remaining requests.
The recipe initially pulled in two redundant imports. Module paths now contribute no dependencies.

The [package tests](../../../tests/hooks/test_module_aliases.py) passed four checks.
Two names preserve one locked dependency. A nested directory works with a frozen offline build and both runners.
Two packages from a local registry expose the same function name. Public wrappers preserve the taint diagnostic.
The network permission test denies access, grants it and removes it again with caches enabled.
It checks the compiler, security scan, both runners, build and both test modes.
The permitted request uses an unsupported scheme and checks the typed response. It contacts no external server.
The first VM run rejected network use in a unit test. The case now uses the integration tier.

The editor repeats the permission check with two virtual manifests. Private types and values fail before linking for local dependencies.
Rename checks protect shadowed parameters, comments and quoted text. Chromium navigated to the renamed alias and executed it.
The browser suite ran 119 entry selections across 33 projects.
The station and edge programs now pass opaque input to their validators. Both engines matched on the supplied data.

The expanded curriculum generated 26 files from 20 tests. Native sanitizer replay now compares the exact VM output for every documentation test.
The browser caught a misplaced chapter after the first generation. The corrected site passed 75 pages at both zoom settings.
The builder checked 599 files with zero broken links. The four new Markdown chapters are in the Git index.
The reader inventory follows the staged resolver move into the syntax crate.

## Projected lookup checks for §34.25

Native records retain declaration order with a sorted index for capacities of at least sixteen.
Reads use binary search. Insertion can still move a linear number of positions.
Wire and projected JSON lookups use sorted names and preserve field ordinals.

`python3 -B tests/hooks/test_indexed_records.py "$cli"` passed fourteen cases, including a reversed 128-field mapped schema.
The generated C probe wrapped both comparison functions with builtins disabled under ASan and UBSan.
It checked 4,096 permuted keys plus misses, bounding each lookup by fourteen comparisons.
The suite covers bindings, copied layouts, updates, recovery and JSON projections.
Both HTTP field tests passed with the same compiler as the [body checks](http.md).

## Next checks

Extend scalar store guards to composite values. Check cross-package projection navigation and standalone indexed access types.
Continue registry validation and the provider and receipt controls in section 1.
Check private installed dependencies, editor hover and edited workspace manifests across file boundaries.
