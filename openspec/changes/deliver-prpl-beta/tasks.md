# PRPL `v1.0.0-beta.1` Atomic Delivery Tasks

> **Execution rules:**
> 1. Every task targets **one subsystem / one crate boundary**, names the **exact problem** (with file/line from `review/`), states **one pinned fix** (zero "A or B" hedging), and defines a **falsifiable `Verify:` check** (positive + negative + recovery).
> 2. Every independent review finding (`Gap 01`–`Gap 38`) and every acceptance suite sub-case (`B01a`–`B23a`, 65/65) is explicitly mapped.
> 3. Tasks tagged **`[EXTERNAL-LAB]`** require physical hardware (MCU boards, GPU adapter), downloaded 1B GGUF weights, or human participants; their local automated harnesses are separated into preceding tasks so nothing is conflated.
> 4. A task may be marked `[x]` ONLY after its `Verify:` check passes against the candidate binary.

---

## Alpha.5 compiler ownership and executable builtin reference

See the [migration results](review/alpha5-delivery.md#compiler-owned-test-migration).

These tasks supersede instructions to keep the draft implementation.
Keep the independent language examples and expectations. Retire the draft compiler and saved results.

- [x] LIVE-01 Move all 130 standalone and 37 package cases into maintained compiler tests. Verify every original case remains discoverable.
- [x] LIVE-02 Replace the Python fuzz oracle with the native compiler. Compare generated programs against the Rust VM.
- [x] LIVE-03 Move grammar, proof, book, and editor inputs to their owners. Rebuild the editor grammars and verify the site.
- [x] LIVE-04 Remove the draft tree and its scanner exemptions. Fail verification if a build still needs that tree.
- [x] LIVE-05 Store case expectations with their source. Reject missing cases, renamed cases, unexpected output, and stale documentation.
- [x] LIVE-06 Isolate test writes. Disable native cache reads and writes for conformance. Test with a prepopulated cache and inspect it afterwards.
- [x] LIVE-07 Verify the candidate digest before and after each suite. Reject compiler replacement and verify recovery with the original binary.
- [x] LIVE-08 Derive builtin coverage from the Rust catalog. Reject missing, duplicate, extra, or skipped examples.
- [x] LIVE-09 Run each builtin through the checker, VM, native compiler, and optimized native compiler. Compare independently specified effects and outputs.
- [x] LIVE-10 Exercise each builtin on supported WASM and embedded targets. Check explicit rejection on unsupported targets.
- [x] LIVE-11 Test invalid arguments, boundary inputs, failure and recovery for every builtin. Test capabilities and resource limits where applicable.
- [x] LIVE-12 Generate builtin documentation from passing examples. Replay every published example and reject edited signatures, output, or source.
- [x] LIVE-13 Check builtin signatures, completion and hover in the language server and browser against the same catalog.
- [x] LIVE-14 Require the full inventory in local delivery, push and release checks. Remove a case to prove delivery fails.
- [x] LIVE-15 Check mutation results and applicable formal properties for each builtin family. Record proof bounds and unresolved failures.
- [x] LIVE-16 Replace predictable VM testing directories with private, owned directories. Verify unique paths, failure cleanup and recovery.
- [x] LIVE-17 Use the selected temporary root in native testing. Reject invalid roots and check recovery with a writable root.
- [x] LIVE-18 Move formatter, telemetry and scheduler expectations from Python into the language fixtures. Reject altered expectations and replay restored cases.
- [x] LIVE-19 Remove shared sentinel files from security checks. Verify isolation under a custom temporary root and repeat the suite.
- [x] LIVE-20 Remove fixed scratch paths from build scripts and examples. Check container tools, generated pages and cleanup on failure.
- [x] LIVE-21 Reject compiler symlinks before resolving paths. Test the actual runner with a link and recover with the real executable.
- [x] LIVE-22 Pin the selected compiler digest across delivery checks. Reject mismatches before executing candidate tests.
- [x] LIVE-23 Compare free calls accepted by each backend with the catalog. Resolve the status of `fill` and `crc32`.
- [x] LIVE-24 Compare Unicode case conversions across the VM and native code. Cover expanding mappings and mixed scripts.
- [x] LIVE-25 Reconcile the grammar example using `alloc_bytes(n)` with the runtime counter. Compile the corrected example.
- [x] LIVE-26 Replay module forms of text, bits and CSV calls on both engines. Generate module examples from passing tests.
- [x] LIVE-27 Reject invalid builtin arities and parameter types in direct and piped calls. Exercise shadowing, overloads and recovery.


## Alpha.5 compiler fuzzing and sanitizer gates

- [x] LIVE-28 Generate bounded, typed expression trees. Replay seeds and check the parsed AST, checker and PIR verifier.
- [x] LIVE-29 Compare generated programs with independent results on Tier-0, C11 and optimized C11. Reject a changed answer and verify recovery.
- [x] LIVE-30 Compile candidate C output with ASan and UBSan. Require both instrumentation symbols and reject runtime reports.
- [x] LIVE-31 Execute both libFuzzer targets. Preserve failing seeds and reject timeouts, crashes and invalid PIR.
- [x] LIVE-32 Require these suites from the shared push and release hook. Reject missing checks and recover after restoration.
- [x] LIVE-33 Bind qualification evidence to one clean local revision and compiler digest. Reject stale or incomplete evidence.
- [x] LIVE-35 Preserve the call line and distinguish division by zero from overflow across native and VM execution.
- [x] LIVE-36 Parse the signed minimum exactly. Reject out-of-range integer expressions before lowering instead of emitting zero.
- [x] LIVE-37 Keep deterministic archiver flags inside compiler builds. Test environment isolation before compiling libFuzzer.
- [x] LIVE-38 Recognize Greek and infinity in generated lessons. Confirm nearby spelling errors still trigger diagnostics.
- [x] LIVE-39 Supply fixture headers to the differential hook test. Reject each changed channel and accept matching output.
- [x] LIVE-40 Invoke the documented formatter from the IDE. Check the first edit and an unchanged second request.
- [x] LIVE-41 Verify compile and link arguments separately. Reject broken objects, preserve the previous executable, and rerun corrected multi-unit builds.
- [x] LIVE-42 Verify native function dependencies, link order, bounded graph convergence and output through an actual PRPL program.
- [x] LIVE-43 Reject a lowered typed CSV load on embedded targets. Accept the same record data supplied in memory.
- [x] LIVE-44 Bound native test execution. Stop and reap looping programs and verify successful recovery.
- [x] LIVE-45 Verify scalar C11 operations, fault locations, record access, arithmetic and assignment emission under mutation.
- [x] LIVE-46 Check scalar versus value emission for exits and printed numbers. Compile and execute the public value emitter.
- [x] LIVE-47 Verify overload selection for primitive, list and record arguments. Exclude optional and defaulted properties from required keys.
- [x] LIVE-48 Check external calls with integer, float, boolean, text and void results. Evaluate arguments once in source order.
- [x] LIVE-49 Distinguish functions, mutable parameters and shadowing locals when lowering variable references.
- [x] LIVE-50 Traverse printed expressions, nested statements and loop conditions before reclaiming native memory. Test escaping and scalar-only loops.
- [x] LIVE-51 Reclaim temporary nested generator results within the original memory budget. Retain mutations inside yielded expressions.
- [x] LIVE-52 Check native stage disconnection, recovery and typed CSV defaults through runtime output and generated code.
- [x] LIVE-53 Check empty and populated native range tables. Reject bad spread fields and accept corrected values.
- [x] LIVE-54 Test value-mode exits with and without a message. Check status, output and unreachable statements.
- [x] LIVE-55 Check native specialization against overloads, generators, decorators, wrappers and invalid argument types.
- [x] LIVE-56 Check index writes, assignment operators, branch conditions and loop bounds before selecting native scalar code.
- [x] LIVE-57 Exercise the WASM bridge through host tests. Include invocation isolation, virtual files, AST, security reports and test output.
- [x] LIVE-58 Check bounded proof counts, exclusions, counterexamples and recovery. Verify clock conversion on the browser target.
- [x] LIVE-59 Specialize single integer prints only. Keep text, multiple values and unsupported branch bodies on the value path.
- [x] LIVE-60 Keep empty virtual sessions off the host filesystem. Check reads, writes, metadata, package loading and fresh session isolation.
- [x] LIVE-61 Prevent a zero random state during bounded proofs. Check reproducibility and distinct samples.
- [x] LIVE-62 Resolve user functions before builtin lowering. Test zero and reduced arity, identical signatures and nested calls in all execution modes.
- [x] LIVE-63 Execute a specialized integer print. Check observable output and retain fallback for unsupported print shapes.
- [x] LIVE-64 Evaluate native text comparisons once per operand. Check equality, inequality and observable evaluation order against the VM.
- [x] LIVE-65 Verify text length counts Unicode characters and list length counts elements in scalar native functions.
- [x] LIVE-66 Preserve calls to user-defined len on list variables during PIR lowering. Specialize only the real list operation.
- [x] LIVE-67 Keep fractional values during native negation. Verify checked integer negation and boolean inversion alongside the float case.
- [x] LIVE-68 Distinguish plain scalar functions from wrappers, overloads, rich statement bodies and deferred assertions during emitter selection.
- [x] LIVE-69 Run an unconditional value-mode loop with skip and stop. Check ordered output against the VM under both sanitizers.
- [x] LIVE-70 Check generated C block nesting and temporary memory reclamation for each loop, collection branch and memory region.
- [x] LIVE-71 Verify that native integer addition traps overflow and float addition retains its fractional part.
- [x] LIVE-72 Match automatic sequential wave size to the VM. Preserve explicit widths and automatic parallel worker selection.
- [x] LIVE-73 Distinguish zero divisors from signed overflow in the Cranelift PIR runner. Cover division, remainder and recovery.
- [x] LIVE-74 Exercise direct PIR calls, conditional returns, range and while loops, short circuits and failing assertions.
- [x] LIVE-75 Verify hot thresholds, cumulative counts and VM globals before and after compilation.
- [x] LIVE-76 Print boolean PIR expressions as true and false. Compare their output to the Tier-0 VM.
- [x] LIVE-77 Preserve escaped text, booleans and null in REPL environment listings. Reject malformed input without changing stored values.
- [x] LIVE-78 Check runtime diagnostic factories against independent values, error codes, argument order and recovery guidance.
- [x] LIVE-79 Verify diagnostic names and counts for proofs, embedded rejection, nested types and spelling edits.
- [x] LIVE-80 Route REPL messages through the diagnostic catalog. Check reset, help, history, file errors and missing compiled functions.
- [x] LIVE-81 Report the original parser error before wrapping a malformed REPL input. Keep the previous bindings.
- [x] LIVE-82 Lower explicit and compound array assignments for add, subtract and multiply. Reject mismatched indexes and operands.
- [x] LIVE-83 Verify affine overflow, SAXPY length errors and recovery. Reject invalid workgroup sizes and missing names in all three emitters.
- [x] LIVE-84 Check SPIR-V versions, instruction lengths, offsets and function IDs against emitted and malformed modules.
- [x] LIVE-85 Share kernel validation across PTX, SPIR-V and WGSL. Move unsupported kernel errors into the diagnostic catalog.
- [x] LIVE-86 Validate the complete core WASM module before auditing imports. Reject malformed sections, bad versions and ambiguous import names.
- [x] LIVE-87 Build LLVM outputs privately. Preserve neighboring files and the previous artifact on compilation or validation failure.
- [x] LIVE-88 Isolate SIMD assembly probes. Check static linking flags, target flags and cleanup with pre-existing neighboring files.
- [x] LIVE-89 Compile the documented file reader with and without filesystem access. Inspect actual imports for both WASI targets and the browser.
- [x] LIVE-90 Report F004 for reachable division and remainder by zero in both proof adapters. Keep F002 for signed overflow.
- [x] LIVE-91 Include arithmetic faults in exported SMT-LIB. Check reachable faults, short circuits and safe recovery against the internal solver.
- [x] LIVE-92 Resolve external solvers through the trusted toolchain. Reject failed solver processes, ambiguous verdicts and project-local impostors.
- [x] LIVE-93 Escape proof labels in exported SMT comments. Verify multiline names cannot add solver commands.
- [x] LIVE-94 Reject symbolic merges with unequal list lengths, different record fields or incompatible kinds. Preserve matching branches.
- [x] LIVE-95 Exercise floating bounds, mixed powers, text equality and symbolic string changes with the real solver.
- [x] LIVE-96 Verify sparse exponents and the signed power cutoff. Check the greatest valid positive and negative inputs for each exponent.
- [x] LIVE-97 Compare arithmetic proofs with real cvc5 and Z3 in the shared formal gate.
- [x] LIVE-98 Match VM range iteration in WASM-Lite after skip, nested stop and shadowed range bounds. Test while and forever branches.
- [x] LIVE-99 Print boolean values as words in WASM-Lite. Resolve user declarations before the division builtin.
- [x] LIVE-100 Trap signed minimum remainder by negative one. Test zero divisors, operand order, assertion failures and recovery in V8.
- [x] LIVE-101 Reject unsupported function kinds, invalid loop jumps and missing variables before emitting executable WASM.
- [x] LIVE-102 Require the cvc5 test in the formal gate. Reject absent, empty, duplicate or failing adapters and replay all verifier controls.
- [x] LIVE-103 Check filter predicates identically for direct and piped calls. Keep user overloads and avoid duplicate diagnostics.
- [x] LIVE-104 Preserve repeated diagnostics when the two checker passes emit different counts on the same line.
- [x] LIVE-105 Test record destructuring, named and discarded rest bindings, and prohibited unit calls inside nested expressions.
- [x] LIVE-106 Build power bounds by adding each new bit. Recheck tightness after removing equivalent bitwise alternatives.
- [x] LIVE-107 Check compact SMT output for literal powers and symbolic powers independently.
- [x] LIVE-108 Check primary builtin result types and ensure fill checks each argument once.
- [x] LIVE-109 Check builtin argument positions, numeric lists, conversions and callback diagnostics against the catalog.
- [x] LIVE-110 Reject scalar values for list parameters and validate every variadic argument, including list spreads.
- [x] LIVE-111 Check loop control, generator yields, capture writes and allocation warnings at each scope boundary.
- [x] LIVE-112 Exercise board element types, missing annotations, matrix ranks, array bounds and opaque data operands.
- [x] LIVE-113 Check invalid memory budgets and valid recovery across integers, floats, units, strings and composite values.
- [x] LIVE-114 Validate generic function bodies after substitution and verify record length and values properties.
- [x] LIVE-115 Check applied record patterns, optional defaults and proof-only scope in nested tests and proofs.
- [x] LIVE-116 Test credential boundaries, decoded literals and taint propagation through indexed reads and writes.
- [x] LIVE-117 Require explicit permission for external calls and mutations. Test GPU purity and exact parameter limits.
- [x] LIVE-118 Narrow optional and fallible values only after every relevant error exits the current path.
- [x] LIVE-119 Keep handled variants local to each branch. Clear them on reassignment and shadowing.
- [x] LIVE-120 Require computed bounded arguments to use runtime checks. Reject invalid literal arguments before execution.
- [x] LIVE-121 Refine computed integer fields inside nested records. Preserve rejection of boolean fields and out-of-range literals.
- [x] LIVE-122 Resolve structural overloads by field count in either order. Reject passing distinct packed records by name.
- [x] LIVE-123 Verify plain floats, physical units, scalar names and compound types in editor and diagnostic strings.
- [x] LIVE-124 Infer generic return types from list elements and optional arguments. Reject incompatible assignments.
- [x] LIVE-125 Share opaque data and unknown type names with the existing scalar catalog.
- [x] LIVE-126 Build the SIMD benchmark in a fresh Cargo directory. Ignore stale inherited targets and disable native cache access.
- [x] LIVE-127 Check SIMD compiler identity before and after execution. Verify cleanup on success and failure with a stale build fixture.
- [x] LIVE-128 Keep lambda return types and generator context separate from enclosing functions. Restore both after each callback.
- [x] LIVE-129 Reject incomplete and bare returns in filter blocks. Accept complete conditional paths and text elements on both engines.
- [x] LIVE-130 Require both conditional branches to return a predicate. Accept bare returns in ordinary void functions.
- [x] LIVE-131 Reject truncated and oversized binary checkpoints independently. Replay the original C11 checkpoint after corruption.
- [x] LIVE-132 Reject altered state_json when the verified region remains unchanged. Test each field independently and recover.
- [x] LIVE-133 Require authenticated JSON execution when a checkpoint key is configured. Reject missing or malformed digests and stale epochs.
- [x] LIVE-134 Run checkpoint integrity and recovery tests against the pinned delivery compiler. Require its receipt before qualification.
- [x] LIVE-34 Keep formatter help and unknown switches read-only. Verify an explicit format still works afterward.

## Phase 1 — P0 Language Soundness, Refinements, Units, Visibility & Stdlib Parity (17 tasks; `1.1` & `1.16` moved to `deliver-prpl-alpha-8-7` Tasks `10.1` & `9.5`)

- [ ] 1.2 **Enforce named/aliased refinement bounds across all 8 paths** (*Gap 01*; `B02a`)
  - **Problem:** `crates/prpl-pir/src/lower/stmt.rs#L58` enforces direct `int(1, 65535)` bindings but silently bypasses named aliases (`type Port = int(1, 65535)`) in 6 of 8 paths (named `let`, mutation, parameter, return, record field, and C11 `as` cast).
  - **Fix:** Resolve type aliases to canonical refinement bounds in `prpl-check` and `prpl-pir` across direct binding, named binding, reassignment, parameter, return, record field, cross-module import, and JSON `as` cast.
  - **Verify:** Replay `probes.csv#L2-L33` (`0`, `1`, `65535`, `65536` across all 8 paths): only `1` and `65535` succeed; `0` and `65536` fail identically on `check`, VM, and C11 (and `as-alias-0`/`as-alias-65536` agree on VM and C11).

- [ ] 1.3 **Replace `double`-truncated refinement range checks with exact `int64_t` in C11** (*Gap 01*; `B02a`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_data.c#L24` casts integer bounds through IEEE-754 `double`, allowing `9007199254740993` (`2^53 + 1`) to bypass `int(0, 9007199254740992)` silently on native C11 while VM traps `F005`.
  - **Fix:** Compare integer refinement bounds in `std_data.c` and C11 codegen using exact `int64_t` comparisons (`lo <= v && v <= hi`) with zero `double` conversion.
  - **Verify:** Replay `more/int-bound` (`probes.csv#L227`): both VM and native C11 trap `F005` on `9007199254740993` and accept `9007199254740992`.

- [ ] 1.4 **Fix native C11 physical unit `+`/`-`/`+=`/`-=` arithmetic and preserve `f64` erasure** (*Gap 24*; `B02b`, `B04b`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/expr.rs#L340` (`BinOp::Add`) and `c_src/rt_collections.c#L223` (`pv_add`) silently return integer `0` on native C11 for `6.0<m> + 2.0<m>`, `6.0<m> - 2.0<m>`, and `a += 2.0<m>` while VM returns `8.0 m` / `4.0 m` / `3.0 m`.
  - **Fix:** Implement native C11 quantity `+`, `-`, `*`, `/`, `+=`, `-=`, comparisons, and reductions matching VM exact values while erasing units to unboxed `double` inside numeric hot loops.
  - **Verify:** Replay `controls/unit+compact`, `unit+explicit`, `unit-compact`, `unit-explicit`, `sum`, `diff`, `call`, and `follow/compound-valid` (`probes.csv#L255-L263`): VM and C11 both print `8.0 m`, `4.0 m`, `3.0 m`; unlike units fail `E012`; emitted C for scalar unit loops contains zero runtime unit-tag allocations.

- [ ] 1.5 **Enforce static private visibility (`E002`), capabilities (`E015`), and taint (`E016`) before bundling/caching** (*Gap 02*; `B03a`)
  - **Problem:** `crates/prpl-cli/src/commands_build.rs#L687, #L849` flattens modules into `&bundled` before calling `run_all_static_checks`, so `pkgs/private/main.prpl` fails `prpl check` with `E002` yet executes with exit `0` under `prpl run --vm`, `prpl run`, and `prpl build`.
  - **Fix:** Execute the unified multi-module static checker (`E002`, `E015`, `E016`) on the unbundled module graph prior to bundling, cache lookup, or execution across `check`, `sec`, `run --vm`, `run`, `test`, `build`, and `lsp`.
  - **Verify:** `pkgs/private/main.prpl`, a denied-capability fixture, and a wrapped tainted input fail with `E002`/`E015`/`E016` across all 7 entry points (including warm cache); exporting the symbol / granting the capability restores exit `0`.

- [ ] 1.6 **Verify custom `@decorator` step-budget/override governance and all 16 STRIDE security controls** (*Gap 02*, *Gap 18*; `B03b`, `B03c`)
  - **Problem:** Custom decorator expansion budgets, non-overridable security policies (`E035`/`E036`/`E015`/`E016`/`E049`), and all 16 STRIDE negative policy controls require candidate-level positive, negative, and recovery verification.
  - **Fix:** Add automated candidate tests exercising every decorator in `surface.csv` at and below its required level, custom expansion step-budget overflow, unreasoned override rejection, and all 16 STRIDE/license/sanitizer/secret negative fixtures (confirming zero credential values in logs).
  - **Verify:** All 16 negative controls fail at their boundary, zero fixture secrets appear in stdout/stderr/logs, and repairing each fixture recovers exit `0`.

- [ ] 1.7 **Implement full Unicode `.upper()` / `.lower()` case folding in C11 matching VM** (*Gap 03*; `B05a`, `B06a`)
  - **Problem:** `crates/prpl-backend-c11/c_src/rt_builtins.c#L458` (`strcmp(method, "upper")`) only converts ASCII bytes (`"Straße".upper()` → `"STRAßE"`, `" Abé! ".upper()` → `" ABé! "`), disagreeing with `crates/prpl-vm/src/methods.rs#L392` (`"STRASSE"`, `" ABÉ! "`).
  - **Fix:** Embed a compact generated Unicode Full case-folding table (< 12 KiB) in `rt_builtins.c` matching Rust `str::to_uppercase`/`to_lowercase` byte-for-byte.
  - **Verify:** `"Straße".upper()`, `"ß".upper()`, `"İ".lower()`, and `" Abé! ".upper()` emit identical UTF-8 byte sequences on VM, C11, and Browser WASM; `prpl-grep` stripped binary remains `< 300 KiB`.

- [ ] 1.8 **Unify the 24-module `prpl-stdlib` catalog as a single source of truth** (*Gap 20*; `B06b`)
  - **Problem:** Stdlib counts drift across `crates/prpl-stdlib/src/catalog.rs#L694-L715` (`std_module_members` has only 19 match arms), comments (22), public guide (23), and registered modules (24); `map`, `set`, `buf`, `once`, and `pool` are missing from `std_module_members` and docs.
  - **Fix:** Drive checker lookup, LSP completions, generated stdlib docs, and dispatch coverage assertions from one canonical 24-module table in `prpl-stdlib` covering all 24 modules including `map`, `set`, `buf`, `once`, and `pool`.
  - **Verify:** Automated inventory test imports all 24 modules and asserts zero missing/extra entries across `prpl-stdlib`, `prpl-check`, `prpl-lsp` completions, and generated `guides/stdlib-reference.md`; misspelled member returns a runnable suggestion.

- [ ] 1.9 **Fix all 13 `std/bits` operations across VM and native C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L159-L168`: `bits.rotl`, `rotr`, `popcount`, `clz`, `ctz`, and `sub_borrow` return `null` on VM and fail `unsupported native C11 call`; `bits.add_carry(1, 2)` returns `{ sum: 3, carry: 0 }` on VM vs `0` on C11; `bits.not`/`shl`/`shr` must match across engines.
  - **Fix:** Implement all 13 `std/bits` operations (`and`, `or`, `xor`, `not`, `shl`, `shr`, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, `add_carry`, `sub_borrow`, plus `wrap_add/sub/mul`) with identical return types and edge-case semantics in `prpl-vm` and `prpl-backend-c11`.
  - **Verify:** Paired VM == C11 test exercises all 16 `std/bits` functions on `0`, `-1`, `1`, `INT64_MAX`, `INT64_MIN`, and shift-width boundaries with 0 divergences.

- [ ] 1.10 **Fix `std/text.*` module functions in VM and C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L150-L153`: `std/text.contains`, `std/text.starts_with`, `std/text.ends_with`, and `std/text.slice` return `null` on VM and fail `unsupported native C11 call`.
  - **Fix:** Wire all four `std/text.*` module-call forms in `prpl-vm` and `prpl-backend-c11` to match their method-call equivalents identically (including UTF-8 character/byte slicing contracts).
  - **Verify:** Paired VM == C11 tests pass valid, empty, Unicode, out-of-bounds, and wrong-arity controls for all 4 `std/text.*` module functions.

- [ ] 1.11 **Fix 17 broken standalone builtins in VM and native C11** (*Gap 26*; `B06a`)
  - **Problem:** `supplement.csv` & `probes.csv`: standalone `round`, `floor`, `min`, `max`, `upper`, `lower`, `alloc_bytes`, `now`, `now_ms`, `now_ns`, `read_line`, `any`, `assume`, `range`, `open`, `create`, `close`, and `write_csv` fail C11 compilation (`undeclared prpl_fn_*` / `unsupported native C11 call`) or return `null` on VM.
  - **Fix:** Lower all 17 standalone builtins in `prpl-vm` and `prpl-backend-c11` (emitting explicit unsupported-target diagnostics only on `no_std`/`wasm32` where OS I/O is forbidden).
  - **Verify:** All 17 builtins pass paired VM == C11 valid, empty, boundary, and wrong-arity tests with 0 C11 compile errors and 0 `null` fallbacks.

- [ ] 1.12 **Fix `std/csv.{parse,write}` RFC 4180 structured row parity in VM and C11** (*Gap 26*; `B06a`)
  - **Problem:** `probes.csv#L225-L226`: `csv.parse` returns opaque `Data` on VM / raw string on C11 and fails on quoted fields (`more/csv-shape`, `more/csv-quoted`); `csv.write` returns `null` on VM and fails C11.
  - **Fix:** Implement RFC 4180 `csv.parse` (returning structured record/row lists with quoted/escaped field handling) and `csv.write` identically across `prpl-vm` and `prpl-backend-c11`.
  - **Verify:** Paired VM == C11 round-trip tests pass simple, quoted-comma, escaped-quote, empty-field, and malformed-row CSV fixtures identically.

- [ ] 1.13 **Fix `std/fs`, `std/os`, `std/probe`, and `std/mem` C11 namespace lowering & type parity** (*Gap 26*; `B06a`)
  - **Problem:** `supplement.csv`: `std/fs.{read,write,safe_path}` fail `unsupported native C11 call`; `std/os.{args,env}` and `std/probe.{bytes,steps}` fail C11 (`undeclared prpl_v_os`/`prpl_v_probe`); `std/mem.MemoryError` fails C11 (`unknown type name`) and `mem.peak`/`rss_bytes` diverge sharply.
  - **Fix:** Wire C11 module lowering for `std/fs`, `std/os`, `std/probe`, and `std/mem.MemoryError` struct generation, and align `mem.peak`/`rss_bytes` to real allocator/OS byte counts on both engines.
  - **Verify:** Paired VM == C11 tests pass `fs.read`/`write`/`safe_path` (including traversal rejection), `os.args`/`os.env`, `probe.bytes`/`steps`, and `mem.MemoryError` compilation.

- [ ] 1.14 **Fix `std/log` stderr+`trace_id` parity and `std/regex.search_files` stray C11 stdout** (*Gap 26*; `B06a`)
  - **Problem:** `std/log` writes JSON to stdout (`time: 0`, with `trace_id`) on VM vs stderr (real time, missing `trace_id`) on C11; `std/regex.search_files` prints a stray `abc\n` line to stdout on C11.
  - **Fix:** Standardize `std/log` on stderr JSON with real epoch-ms timestamp and `trace_id` on both VM and C11; remove the stray stdout write in `std/regex.search_files` C11 runtime.
  - **Verify:** Paired VM == C11 tests assert identical stderr JSON keys (`level`, `time > 0`, `trace_id`, `msg`) on `std/log` and zero stray stdout bytes on `std/regex.search_files`.

- [ ] 1.15 **Fix `std/meta.{git_rev,lock_sha256}` real build metadata and `std/testing.{mock,run}` parity** (*Gap 26*; `B06a`)
  - **Problem:** `std/meta.git_rev` returns `"dev"` and `lock_sha256` returns 64 zeros; `std/testing.mock` fails `F001` on C11; `std/testing.run` returns `.exit` while `catalog.rs#L603` documents `.code`.
  - **Fix:** Inject real git revision and workspace `prpl.lock` SHA-256 into `std/meta` at compile time; fix `testing.mock` dispatch in C11; update `catalog.rs#L603` and docs to `.exit` matching runtime.
  - **Verify:** Paired VM == C11 tests verify non-placeholder `meta.git_rev`/`lock_sha256`, passing C11 `testing.mock`, and matching `.exit` field on `testing.run`.

- [ ] 1.17 **Reconcile remaining frozen conformance fixtures to `167/167` and eliminate 12 stderr divergences** (*Gap 10*; `B01b`, `B05a`; differential oracle infrastructure moved to `deliver-prpl-alpha-8-7` Task `9.1`)
  - **Problem:** `scripts/run_conformance.py` passes only `160/167` (`pkgs/private/main.prpl`, `lvl_gate`, `sec_scan`, `tool_fmt_bad`, `tool_fmt_ok`, `settings_profile`, `settings_stream`), and 12 of 127 differential `run` replays differ on stderr.
  - **Fix:** Apply the pinned resolutions in `specs/compiler-frontend-and-pir/spec.md` (fix `pkgs/private` via 1.5; keep Level 1 `enum` and test a Level 2-only feature in `lvl_gate`; pin `E035` code in `sec_scan`; test `fmt --check` separately from `fmt` in `tool_fmt_*`; assert parsed OTLP spans in `settings_*`) and align VM vs C11 stderr formatting across the 12 diverging `run` fixtures.
  - **Verify:** Copy frozen fixtures to a temp dir and run `scripts/run_conformance.py` + 127-case VM vs C11 differential replay: **`167/167` pass**, `0` silent skips, `0` unexplained stdout or stderr diffs.

  - **Alpha.3 work.** Run the isolated conformance and differential suites on both delivery paths. Keep the nine native fault format differences and two scheduler formats visible. Check the streamed span tree on both engines. Track source location parity separately from semantic agreement.

- [x] 1.18 **Check type-only record parameters and generic accessors for alpha.3**
  - **Problem.** The checker erased record parameters. It accepted mismatched payloads and rejected a valid typed accessor.
  - **Fix.** Substitute ordered type arguments and check arity, kind, duplicate parameters, field access and accessor return types.
  - **Verify.** Run `cargo test --locked -p prpl-check --test record_params` and `verify_example.py` against the candidate. Confirm positive calls, `E005` controls and recovery. Replay `02b_custom_types.prpl` in VM and native modes.
  - **Evidence.** Ten checker tests and five CLI end-to-end tests passed. The two-parameter accessor printed 200 on both backends. The checker, PIR and VM now resolve declared accessors before builtins. The `read` regression exercises both engines.
  - **Compatibility.** Both CLIs checked 64 original and current examples at three levels. Only the original Level 3 jq program changed acceptance. Six invalid generic returns now produce E005. Its corrected result annotations compile. The new checker regression first produced six messages for two errors. It now reports each distinct error once.
  - **Regression checks.** Keep fixes and reproducing tests together. The same delivery script tests the source build and extracted release tools. Compare stdout, stderr contracts, exit codes, hashes and performance. Include the instrumented conformance replay in coverage. Workspace tests alone missed the 80 percent checker branch floor at 75.47 percent. Keep alpha.3 local pending full verification and review.
  - **Test reliability.** The C11 generator test hit a busy executable before startup. The initial release check then stopped on a busy matrix test image. All C11 backend suites now share the bounded startup retry. A Linux regression holds a writer open, closes it after the first busy start and verifies exit code 7. Its regression checks verify success, permanent errors and exhaustion. Test process failures never trigger a retry.
  - **Local review.** Independent CLI builds matched SHA-256 `0c2d0e7872fab7bdd9c726d23b5f5f75f9fc2cff1326f9dcc538cfeffa770d1f`. All 355 workspace tests passed. All 167 cases and 127 differential replays passed the documented contracts. The 12 stderr format differences remain visible under 1.17. Mutations exposed missing checks for numeric builtin lowering and the VM error kind. The new tests caught both. Isolated runs across 105 Rust mutations found 83 caught and 22 unviable after those fixes. Stryker reported 91.49 percent for the browser bridge. The 270 layout checks passed. Require a clean revision and fresh verification before release.


- [x] 1.19 **Preview ordered record composition in the local Web IDE**
  - **Scope.** Copy fields with spreads. Combine concrete records with `&`. Later fields replace earlier definitions.
  - **Overrides.** A required `null` field retains its key. An optional field can be absent.
  - **Omission.** `Omit<T, x | y>` skips named fields from one source. Diagnose unknown keys and composition cycles.
  - **Verification.** Exercise all forms in the browser, VM and native compiler. Check incompatible overrides and unused union aliases.
  - **Local evidence.** All 369 workspace tests and all 167 conformance fixtures passed. All 127 VM/native comparisons passed their documented contracts.
  - **Browser.** The served WASM example accepted both composition forms. The browser diagnosed invalid omissions, null overrides, and unguarded reads.
  - **Coverage.** Syntax, checker and PIR exceeded 85 percent line coverage and 80 percent branch coverage.
  - **Mutation.** Rust tests caught all 76 viable mutations. Another 31 failed to compile. The browser bridge scored 91.49 percent.
  - **Scope.** The preview composes concrete records in named, same-module declarations. Public release qualification remains separate.


---

## Phase 2 — P0 Memory Engines, Concurrency, Distributed Faults & Data Ingestion Integrity (11 tasks; `2.3`, `2.4`, `2.8` moved to `deliver-prpl-alpha-8-7` Tasks `10.4` & `10.5`)

- [ ] 2.1 **Wire real `pkg.toml` + `cluster.toml` memory contracts (`E045`/`E049`) across all 6 CLI commands and backend codegen** (*Gap 29*; `B07a`, `B07b`)
  - **Problem:** `crates/prpl-cli/src/commands_core.rs#L192` passes `&BTreeMap::new()` into `check_memory_boundaries` (`crates/prpl-pkg/src/contracts.rs#L114`): `unsupported` (`fixed_slab`) and `disk` (`spill="forbid"`) exit `0` across all 6 commands; all 7 valid/invalid configs compile to the exact same binary SHA-256 (`memory.csv`); `tiny` (`1KB`) budget is unenforced at runtime.
  - **Fix:** Load and pass the full resolved package + `cluster.toml` memory contract map into `prpl-pkg::contracts` across `check`, `run --vm`, `build`, `run`, `test`, `publish`, and `profile`; emit the selected allocator (`tree`/`slab`/`fixed_slab`/`auto`) and hard runtime budget into the compiled binary's startup config.
  - **Verify:** Replay all 9 configs in `review/runtime-bench.md` across all 6 commands: valid configs produce distinct binary SHA-256s returning `2870`; `unsupported`/`disk` fail `E049` everywhere; `typo`/`missing` fail `E045` everywhere; `tiny` traps `F006` at 1 KiB; `16/64/255/256/257` B sweeps pass `fixed_slab` overflow rejection and slot reuse (`B07b`).

- [ ] 2.2 **Replace simulated allocator in `prpl profile` with observed runtime owner instrumentation** (*Gap 29*; `B07a`, `B12g`)
  - **Problem:** `crates/prpl-cli/src/commands_pkg_ops.rs#L408, #L481` runs a simulated allocator that exits `0` even on `typo`/`missing` (`E045`) and reports fabricated slot counts.
  - **Fix:** Enforce full static + memory contract checks before profiling, execute the actual compiled/VM binary with per-owner runtime allocation counters, and label output fields explicitly as `observed` (with any static upper bound separated as `estimated`).
  - **Verify:** `prpl profile --by-package` and `--slots` fail `E045`/`E049` on invalid configs and syntax errors, and their reported peak/owner bytes match actual runtime allocation events on `examples/06_memory_backends/`.

- [ ] 2.5 **Charge `mem.limit(...)` before OS/heap allocation in C11 and VM** (*Gap 11*; `B07a`; streaming generator & `map.set` loop memory moved to `deliver-prpl-alpha-8-7` Tasks `8.5`, `8.7a`, `8.7b`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/expr.rs#L513` (`emit_mem_limit_call`) and `c_src/rt_ops.c#L676` charge `mem.limit` *after* allocation, causing 8×–24× native RSS overruns and VM `F006` trapping only at 113 MiB for a `1<MB>` ceiling.
  - **Fix:** Check and reserve requested byte counts against the active `mem.limit` scope **before** calling `malloc`/`mmap` or allocating VM collections; roll back reservation on error and allow recovery after typed `MemoryError`.
  - **Verify:** `mem.limit(1<MB>)` traps deterministically with `F006` before RSS exceeds `2×` limit on both VM and native C11, and subsequent work in the same process succeeds after handling the error.

- [ ] 2.6 **Extend C11 `for ... cap N` to general bodies with overlap, cancellation, and bounded stream cleanup** (*Gap 11*; `B08a`, `B08b`)
  - **Problem:** `crates/prpl-backend-c11/src/emit_val/stmt.rs#L475` only parallelizes unboxed scalar calls; general bodies run sequentially without overlap, cancellation on error, or bounded generator/defer cleanup proofs.
  - **Fix:** Route general `for ... cap N` bodies onto the bounded POSIX worker thread pool with deterministic input-order output buffer, immediate cancellation of queued tasks on first error, and verified early-stop generator `defer` teardown.
  - **Verify:** Barrier-synchronized tests on `cap 1, 2, 4, 8` with delayed item 0 prove simultaneous worker overlap `<= cap`, exact input-order results, immediate cancellation on injected failure, and zero leaked handles after taking `0`, `1`, or `10` elements from a generator.

- [ ] 2.7 **Emit standard OTLP `ExportTraceServiceRequest` camelCase JSON verified by live collector** (*Gap 11*; `B09c`)
  - **Problem:** Current OTel JSONL uses snake_case fields rather than OTLP `ExportTraceServiceRequest` camelCase and lacks live collector ingestion and drop-counter verification.
  - **Fix:** Emit valid OTLP camelCase JSON (`resourceSpans`, `scopeSpans`, `traceId`, `spanId`, `parentSpanId`, `startTimeUnixNano`) over buffered non-blocking transport with explicit dropped-span counters when the collector is slow or disconnected.
  - **Verify:** Run `examples/15_otel_observability.prpl` against a live loopback OTLP receiver in off, buffered, streaming, slow, and disconnected modes: an independent OTLP validator parses every span and parent link, drop counters increment cleanly on disconnect, and application results/exit are unaffected.

- [ ] 2.9 **Bound `@stage` RPC retries with deadlines and verify idempotent checkpoint resume** (*Gap 27*; `B09a`, `B09b`; deterministic concurrency/checkpoint test substrate moved to `deliver-prpl-alpha-8-7` Task `9.6`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_system.c#L774` retries endlessly per call (177 s) and `benchmarks/jq_1gb/prpl_jq.prpl#L51` substitutes zero totals on stage failure, exiting `0` with `0` rows when no worker is listening.
  - **Fix:** Enforce a configurable RPC deadline in `std_system.c`, propagate worker/transport loss as typed `StageError` (never substituting zero totals), validate checkpoint integrity, and make checkpoint resume idempotent across retries.
  - **Verify:** Negative control (TCP selected, no worker listening) fails non-zero within the configured deadline (e.g., `<= 5 s`); killing a worker mid-run before/after checkpoint acknowledgement and resuming twice across local, 2-container, and 3-node runs yields exact deduplicated partition IDs and totals.

- [ ] 2.10 **Fix RFC 8259 JSON escapes, surrogates, trailing tokens, and required fields in native C11** (*Gap 25*; `B20b`, `B21b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_data.c#L76` copies unknown `\u` letters (losing all 8,324 matches on `check\u006fut` and corrupting `\ud83d\ude42` and escaped keys `{"\u0073":"checkout"}`); `std_data.c#L247` accepts trailing garbage (`{"s":"checkout"}x`); `emit_val_ext.rs#L130` + `rt_ops.c#L359` stringify missing required fields to `"null"`.
  - **Fix:** Implement full RFC 8259 `\uXXXX` + UTF-16 surrogate-pair decoding in values and object keys in `std_data.c`, reject trailing non-whitespace tokens after root values, and fail typed `as` casts whenever a required record field is absent.
  - **Verify:** Replay `probes.csv#L60-L65, L236` and the 100,000-row `escaped` corpus on VM and native C11: both engines return **`8,324` matches / `5,190,985` sum**, decode `🙂` and `{"\u0073":"checkout"}`, and reject `{"s":"checkout"}x` and `{}` cast to `{ s: text }`.

- [ ] 2.11 **Fix NDJSON record-boundary framing for rows > `262,145` bytes** (*Gap 25*; `B20b`, `B21b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/rt_ops.c#L548` emits a partial 256 KiB chunk when no newline fits, and `benchmarks/jq_1gb/prpl_jq.prpl#L24` splits and silently drops invalid fragments (losing half the matches on `262,146` / `524,288` / `1,048,576`-byte rows).
  - **Fix:** Buffer incomplete NDJSON lines across chunk boundaries dynamically up to the configured max record ceiling (or emit an explicit record-too-large error) and handle final lines without trailing `\n`.
  - **Verify:** Feed `262,146`, `524,288`, and `1,048,576`-byte rows plus a final line without `\n` into the compiled scanner: exact oracle match (`2` matches / `502` sum on the boundary fixture), `0` silent drops, and exact reject count on malformed rows.

- [ ] 2.12 **Fix `examples/prpl_jq/main.prpl` error exits and unsupported-filter handling** (*Gap 08*; `B21a`)
  - **Problem:** `examples/prpl_jq/main.prpl#L620` exits `0` with empty output on malformed/truncated JSON (where `jq` exits `5`) and silently returns `null` with exit `0` on `.x + 1` and `.missing // "n/a"`.
  - **Fix:** Exit `5` with stderr diagnostic on malformed/truncated JSON; implement arithmetic (`.x + 1`) and alternative (`.missing // "n/a"`) filter operators matching `jq`, and exit non-zero clearly on any unsupported filter syntax (never fabricating `null`).
  - **Verify:** Malformed/truncated JSON exits `5`; `.x + 1`, `.missing // "n/a"`, and the 40-case `prpl-jq` parity suite match `jq` stdout and exit codes byte-for-byte; invalid filter syntax exits non-zero.

- [ ] 2.13 **Remove fake benchmark constants and fix binary-size & 14 MiB `jq` framing in `site/benchmarks.html`** (*Gap 14*; `B21a`, `B21b`)
  - **Problem:** `benchmarks/grep_rg/run_benchmark.sh#L211` hardcodes a fake `22,000 ms` Rust build time; binary-size numbers contradict (`165 KiB` vs `269 KB`); `site/benchmarks.html` claims `jq` OOMs under 14 MiB even though streaming `jq 1.7` passes `--memory=14m --memory-swap=14m` (`oom_kill=0`, 12.86 s vs PRPL 3.57 s).
  - **Fix:** Measure real peer build commands or remove unmeasured build columns in `run_benchmark.sh`; bind every size/timing figure in `site/benchmarks.html` to candidate binary SHA-256s; update 14 MiB copy to present verified streaming `jq` vs PRPL numbers honestly with identical output bytes.
  - **Verify:** `grep 22000 benchmarks/grep_rg/run_benchmark.sh` returns empty; 1 GiB 14 MiB cgroup run matches `77,807` matches / `34,235,025` total with `oom_kill=0` and oracle-verified output equality.
  - **Progress.** Removed the unmeasured Rust build constant from the grep runner, historical report and chart. The remaining jq and binary-size checks are open.

- [ ] 2.14 **Verify Python, Arrow, and Parquet zero-copy buffer sharing and lifetime safety** (*Gap 18*; `B20a`)
  - **Problem:** `scripts/verify_python_interop.sh` does not directly measure buffer-pointer identity after producer release across sliced, nullable, empty, and Unicode Arrow/Parquet columns (`acceptance-suite.md#L138`).
  - **Fix:** Add direct buffer-pointer identity assertions, producer-release lifetime tests, and invalid-layout rejection controls to `scripts/verify_python_interop.sh`.
  - **Verify:** `scripts/verify_python_interop.sh` passes sliced, nullable, empty, and Unicode Arrow/Parquet round-trips after producer release, rejects invalid layouts, and records measured buffer sharing vs copy counts.

---

## Phase 3 — P0 Verification, Mutation, Testing, Spelling, Workspace & Publishing Integrity (11 tasks; `3.1`, `3.2`, `3.6`, `3.13` moved to `deliver-prpl-alpha-8-7` Tasks `8.8`, `10.2`, `10.6`, `10.3`)

- [ ] 3.3 **Propagate coverage and mutant kills into `testing.run("child.prpl")` subprocesses** (*Gap 38*; `B10c`, `B10f`)
  - **Problem:** `@e2e` tests launching `testing.run("child.prpl")` report `0 of 0 statements (100.0%)` coverage and `0 of 0 mutants (100.0%)` (`review/child.csv`, `review/effects.md`).
  - **Fix:** Pass active coverage-recording and mutant-ID environment instrumentation into `testing.run(...)` child invocations, merge child production coverage into the parent report, and execute child binary mutations against the E2E suite.
  - **Verify:** Replay `review/effects.md` child fixture: `prpl test --coverage` reports non-zero production statements in `child.prpl`, and `prpl mutate` kills seeded mutations inside `child.prpl` (and fails if a mutation survives).

- [ ] 3.4 **Fix `prpl test` tier validation and truthful `--vm` engine reporting** (*Gap 36*; `B10a`)
  - **Problem:** `crates/prpl-cli/src/commands_test_doc.rs#L40` runs all 3 tiers and exits `0` on `--tier bad`; `--ci --tier e2e` with `0` matches exits `0`; `#L114` unconditionally prints both VM and native backends under `--vm`.
  - **Fix:** Validate `--tier` strictly (`unit`, `integration`, `e2e`, `all`) exiting non-zero on unknown values; exit non-zero whenever a requested tier selects `0` tests; print only the actually executed engine (`VM` or `native C11`).
  - **Verify:** Replay `review/replay.md#tests-and-documentation`: `--tier bad` exits non-zero; `--tier e2e` with 0 E2E tests exits non-zero; `--vm` reports VM only; removing/restoring `f.txt` changes only the `@integration` outcome.

- [ ] 3.5 **Add `--seed`/`--count` to `prpl test --fuzz` and fail `prpl doc` on 0 doc tests** (*Gap 36*; `B10d`)
  - **Problem:** `commands_test_doc.rs#L52` hardcodes `seed=1, count=50`, and `prpl doc` exits `0` when 0 doc tests match.
  - **Fix:** Expose `--seed <u64>` and `--count <usize>` on `prpl test --fuzz` (saving minimized failing seed/input for replay) and exit non-zero in `prpl doc` when 0 doc tests exist.
  - **Verify:** `prpl test --fuzz --seed 42 --count 100` executes 100 trials and replays a saved failing seed deterministically; `prpl doc` on a file with 0 doc tests exits non-zero.

- [ ] 3.7 **Resolve workspace root `prpl.lock` on `prpl build --frozen --offline` from any CWD** (*Gap 05*; `B12b`)
  - **Problem:** `examples/21_payments_workspace/`: `prpl lock --offline` succeeds at workspace root, yet `prpl build --frozen --offline app/main.prpl` fails `E033` looking for `app/prpl.lock` instead of walking up to the workspace lockfile.
  - **Fix:** Walk ancestor directories in `prpl-pkg` / `prpl-cli` to locate the enclosing workspace `[workspace]` manifest and `prpl.lock` identically from workspace root, member directory, and unrelated CWD.
  - **Verify:** Run `prpl build --frozen --offline app/main.prpl` from workspace root, `app/`, and `/tmp`: all three succeed offline producing net `124737`, and editing a transitive leaf fails `E033` without mutating `prpl.lock`.

- [ ] 3.8 **Verify full package resolution & governance suite (`MVS`, Git mirrors, pins, `audit`, SemVer)** (*Gap 05*; `B12a`, `B12c`, `B12d`, `B12e`, `B12f`)
  - **Problem:** Package resolution, private Git/mirror hydration, freeze/pin `W004`/`E053`, `prpl audit` `E052`/SBOM, and SemVer under-bump `E051` must be verified end-to-end through the installed candidate CLI (`acceptance-suite.md#L110-L115`).
  - **Fix:** Add packaged-CLI integration tests covering `B12a` (diamond `c 1.1`/`1.3` + dual-major `geo 1 & 2`), `B12c` (pinned Git branch/tag/subfolder/mirror + offline cache + redacted creds), `B12d` (freeze `tls@1` `1.4.2`, `W004`, `E053`), `B12e` (denied/unlicensed transitive `E052` + scoped exception + SBOM edge parity), and `B12f` (SemVer `E051` under-bump + clean rollback).
  - **Verify:** All five suites pass positive, negative, and recovery steps using the packaged `prpl` binary with zero leaked credentials.

- [ ] 3.9 **Fix `prpl init` starter scaffold for immediate test coverage and publishability** (*Gap 06*; `B10c`, `B12g`)
  - **Problem:** `crates/prpl-cli/src/commands_dev.rs#L204` generates `pkg.toml` without `[[package.authors]]` (`E050`) and duplicates `fn greet` in both `main.prpl` and `main_test.prpl` (`E054` duplicate + `0/1` production coverage).
  - **Fix:** Include `[[package.authors]]` in generated `pkg.toml`, export `greet` from `main.prpl`, and import & test `greet` from `main_test.prpl` with zero duplicated definitions.
  - **Verify:** Outside the repo checkout, `prpl init hello && cd hello && prpl check && prpl test --coverage && prpl mutate && prpl publish` succeeds with `> 0` production coverage; breaking `greet` in `main.prpl` fails `main_test.prpl`.

- [x] 3.10 **Make `prpl publish` atomic, immutable, and manifest-filtered** (*Gap 33*; `B12g`, `B12h`)
  - **Problem:** `journeys.csv#L15-L25`: failed `--require-signature` leaves `artifact.tar.gz` behind; re-publishing changed code under `0.1.0` silently overwrites the existing archive; tarballs leak stray local binary `./hello` and `./.gitignore`.
  - **Fix:** Build archives inside a temp directory using strict manifest allowlist/exclude rules (excluding compiled binaries and `.gitignore`), verify signatures **before** atomic rename into the registry path, and reject republishing modified content under an already-published version.
  - **Verify:** Failed `--require-signature` leaves zero `artifact.tar.gz` files; re-publishing modified `0.1.0` exits non-zero keeping original archive SHA-256 unchanged; valid tarball listing contains zero binaries or `.gitignore`; bumping to `0.1.1` succeeds.
  - **Alpha.2 evidence** — Both Linux builds produced CLI SHA-256 `3eb3cffb9048783439f735f0b36cf73113a0f6f793f0399be0940cbcf523a4bc`.
    `PRPL_BIN=target/repro_release_1/release/prpl python3 tests/security/test_publish.py` passed, including interrupted writes and concurrent publication.
    The release gate repeats this check with the extracted executable. This task covers the local file registry only.

- [ ] 3.11 **Make `prpl spell --fix` collision-safe across lexical and module scopes** (*Gap 34*; `B11e`)
  - **Problem:** `quality.csv#L12-L16`: `prpl spell --fix` renames `let inpt = 2` to `let input = 2` next to `let input = 1`, still passing `prpl check` and silently changing program output from `3` to `4`.
  - **Fix:** Before writing any identifier fix in `prpl-spell`, resolve all lexical and cross-module bindings in scope; if the proposed rename collides with or shadows an existing symbol, refuse atomically with zero file writes and a clear diagnostic.
  - **Verify:** Replay `collision.prpl` (`let input = 1; let inpt = 2; print(input + inpt)`), shadowed locals, exported callers, UTF-8 comments, and read-only second file: colliding fix exits non-zero preserving output `3` and file hashes; non-colliding rename succeeds and is idempotent on second pass.

- [ ] 3.12 **Share `[spell]` config between CLI and `prpl-lsp`, fail on missing paths, and calibrate dictionary** (*Gap 35*; `B11d`, `B13a`)
  - **Problem:** `crates/prpl-lsp/src/features.rs#L93, #L306` ignores `pkg.toml` `[spell]` (`dictionary_file`, `extra_words`, `ignore`, `forbidden_words`, inline suppressions); `prpl spell --check missing` exits `0`; shipped `examples/` (527 warnings) and `docs/` (159 warnings) fail `prpl spell --check` due to valid technical terms (`KiB`, `GiB`, `GoF`, `idx`, `acc`, `res`, `collector`).
  - **Fix:** Extract one shared `SpellConfig::load_for_path` used by both `prpl-cli` and `prpl-lsp` (reloading on dictionary edits); exit non-zero when any target path does not exist; calibrate built-in technical dictionary + repo `prpl.dict` so real typos fail while standard engineering terms pass cleanly.
  - **Verify:** Replay `extras/pkg.toml` (`quality.csv#L3, L37, L48-L50`): CLI and LSP report the exact same spans (flagging `user` and `performace`, allowing `calcluate`/`recieve`/`inpt`); `prpl spell --check missing` exits non-zero; `prpl spell --check examples/ docs/` exits `0`.

- [ ] 3.14 **Fix missing-file & `E030` CLI diagnostics, reconcile `config`/`diag` commands, and align conflicting guides** (*Gap 12*; `B01a`, `B11a`, `B11b`, `B11c`, `B14a`)
  - **Problem:** Missing source file reports `E001` (syntax error); `E030` suggests `pkg.toml` for standalone scripts; `config` and `diag` exist in `main.rs#L62-L63` dispatch without matching `--help`/`man`/completions; `docs/guides/targets-and-os.md` omits `--level 3` on GPU command and units/DAP docs conflict.
  - **Fix:** Emit a dedicated file-not-found diagnostic distinct from `E001`; tailor `E030` hints for standalone scripts; document and complete `config` and `diag` across `--help`, `man/prpl.1`, and Bash/Zsh/Fish/PowerShell completions; fix `targets-and-os.md`, unit-level docs, and DAP docs.
  - **Verify:** `prpl check nonexistent.prpl` does not emit `E001`; CLI command inventory matches `--help`/`man`/completions 100%; REPL state recovery (`B11b`) and `E003`/canonical `fmt`/AST/`shake`/`sec`/`sig` (`B01a`, `B11c`) pass.

- [ ] 3.15 **Freeze WASM/test inventories and bind release-gate stages to the packaged binary SHA-256** (*Gap 18*, *Gap 21*; `B01b`, `B14a`, `B14c`, `B23a`)
  - **Problem:** `scripts/verify_wasm_targets.sh` silently skips 4 missing fixtures (`bas_arith`, `bas_strings`, `board_cap`, `fn_closures`); `verify_deep.sh` allows empty `nextest` discovery; Stages 2–4 run debug `prpl` causing debug vs release `prpl doc --readme --check` drift; Stage 5 trusts stale benchmark JSON.
  - **Fix:** Restore/freeze all 4 missing WASM fixtures and fail hard on any missing inventory item; assert non-empty `nextest` counts; pass explicit packaged release `PRPL_BIN` (verified by SHA-256) through Stages 2–8; recompute benchmark verdicts from the candidate binary; emit a machine-readable stage manifest.
  - **Verify:** Negative controls deleting one WASM fixture or substituting a stale benchmark JSON halt `verify_release.sh` non-zero; restoring candidate inputs passes all stages cleanly with zero debug vs release README drift.

---

## Phase 4 — Real `std/http` TLS & Real `std/db` Drivers (9 tasks — *Gap 09*)

- [ ] 4.1 **Reconcile taint diagnostic to `E016` and unify `std/http` TLS config & types** (*Gap 09*, *Gap 26*; `B15a`, `B15b`)
  - **Problem:** Earlier beta deltas assigned taint to `E040`, colliding with `docs/guides/diagnostics.md` and `crates/prpl-test/src/runner.rs#L808` (`E040` = coverage, `E016` = taint); HTTP TLS config mixed PEM strings and paths; `HttpError` and `Response` fail C11 compilation (`unknown type name`).
  - **Fix:** Standardize taint on `E016` across `prpl-stdlib`, `prpl-check`, `docs/guides/diagnostics.md`, and tests; pin `http.serve_tls` config fields (`{ cert_path, key_path }` vs `{ cert_pem, key_pem }`, `max_body_bytes`, `timeout_ms`); emit `HttpError` and `Response` structs in C11.
  - **Verify:** Tainted HTTP input into a sink fails `prpl check` with `E016` (while low coverage still emits `E040`); C11 programs referencing `HttpError` and `Response` compile cleanly.

- [ ] 4.2 **Implement live HTTP/1.1 + `rustls` TLS 1.2/1.3 client & `http.serve_tls` in `prpl-vm`** (*Gap 09*; `B15a`, `B15b`)
  - **Problem:** `prpl-vm` returns synthetic `200` on `http.get` without contacting loopback servers and fails on `http.post`/`put`/`delete`/`request`.
  - **Fix:** Implement live HTTP/1.1 + `rustls` (with `webpki-roots` + custom test CA trust option) outbound `get`/`post`/`put`/`delete`/`request` (timeouts, redirect limits, headers, body caps, cancellation) and concurrent `http.serve_tls` in `prpl-vm` (guarded for `wasm32`), keeping `@unit` `E043`/`F007` mock isolation.
  - **Verify:** Loopback recording server confirms real method/headers/payload on `prpl run --vm`; untrusted cert and timeout return `HttpError` (never `200`); unmocked `@unit` test still fails `E043`/`F007`.

- [ ] 4.3 **Implement live HTTP/1.1 + conditional mbedTLS 3.x client & `http.serve_tls` in C11** (*Gap 09*, *Gap 22*; `B15a`, `B15b`)
  - **Problem:** `crates/prpl-backend-c11/c_src/std_system.c#L234-L256` (`pv_std_http`) hardcodes synthetic `200 ok` on `http.get` and rejects `http.post`/`put`/`delete`/`request`.
  - **Fix:** Remove synthetic stub; implement live HTTP/1.1 + vendored **mbedTLS 3.x** (Apache-2.0, TLS 1.2 + TLS 1.3) compiled and linked **only** when the module imports `std/http`, matching `prpl-vm` response shape, timeout, redirect, and error semantics.
  - **Verify:** Paired loopback HTTP & HTTPS tests match `prpl-vm` byte-for-byte; `nm` on compiled `examples/01_hello.prpl` and `prpl-grep` shows zero `mbedtls_` symbols.

- [ ] 4.4 **Add `examples/https_client_server/` with concurrent loopback HTTPS E2E & 100% mutation gate** (*Gap 09*; `B15a`, `B15b`)
  - **Problem:** No live end-to-end HTTPS service/client verification covers concurrent load, body sweeps, malformed traffic, and ASan/LSan leak checks.
  - **Fix:** Create `examples/https_client_server/` exercising `http.serve_tls` and `http.get`/`post`/`put`/`delete`/`request`, plus E2E tests sweeping 1–32 connections, 0–1 MiB bodies, canceled connections, malformed HTTP traffic, and untrusted-cert rejection.
  - **Verify:** Independent clients match all responses on VM and native C11 under ASan/UBSan/LSan with zero socket/memory leaks, and `prpl mutate examples/https_client_server/` achieves **`100%`** mutation score.

- [ ] 4.5 **Update `std/db` signatures, `DbError`, `[capabilities] db = true`, and `E016` SQL taint gate** (*Gap 09*, *Gap 26*; `B16a`)
  - **Problem:** `std/db` lacked `db.open`/`close`/`exec`/`begin`/`commit`/`rollback` handles, conflicted on `E040` vs `E016` taint and `fs:write` vs `db = true`, and failed C11 compilation on `DbError`.
  - **Fix:** Register complete handle-based `DB_MEMBERS` and `DbError` in `prpl-stdlib` and C11; require `[capabilities] db = true` (separate from `fs:write` and `net`); enforce `E016` SQL injection taint on interpolated queries; pin typed row/null/int64/decimal/blob/duplicate-column semantics.
  - **Verify:** Missing `db = true` fails `E015`; interpolated tainted SQL fails `E016` directly and through a wrapper; `DbError` compiles on C11.

- [ ] 4.6 **Replace synthetic `std/db` stub with real embedded SQLite in VM and C11** (*Gap 09*; `B16a`)
  - **Problem:** `c_src/std_system.c#L261` (`pv_std_db`) returns synthetic `[{ id: 1 }]` without touching any database, and `db.exec` fails on VM and C11.
  - **Fix:** Back `sqlite://:memory:` and `sqlite:///path` with bundled `rusqlite` in `prpl-vm` and conditionally compiled/linked `sqlite3.c` amalgamation in `prpl-backend-c11` (linked **only** when `std/db` is imported), releasing handles cleanly on `defer db.close`.
  - **Verify:** Insert 1, 1,000, and 100,000 rows with Unicode, nulls, blobs, and bound params, roll back half a batch, exit, and verify exact persisted rows via an independent `sqlite3` client on both VM and C11 under ASan/LSan; non-DB binaries contain zero `sqlite3_` symbols.

- [ ] 4.7 **Implement PostgreSQL v3 extended-query wire protocol in VM and native C11** (*Gap 09*; `B16b`)
  - **Problem:** `std/db` has zero PostgreSQL wire-protocol implementation.
  - **Fix:** Implement pure-Rust (`prpl-vm`) and pure-C11 (`std_system.c`, reusing conditional mbedTLS 3.x for `SSLRequest` TLS upgrade) PostgreSQL v3 `Parse`/`Bind`/`Execute` parameterized queries, transactions, cancellation, and clean error surfacing with zero `libpq` dependency.
  - **Verify:** `db.open(env("PRPL_TEST_POSTGRES_URL"))` executes parameterized queries (`SELECT $1::int + $2::int AS total` → `[{ total: 42 }]`) identically on VM and C11 and surfaces `DbError` on connection loss (never fabricating rows).

- [ ] 4.8 **Add `examples/sqlite_notes_api/` and mandatory SQLite + live PostgreSQL E2E suites** (*Gap 09*; `B16a`, `B16b`)
  - **Problem:** Task 2.4 previously called live PostgreSQL optional while the SQL spec mandated it (`release.md#L50`).
  - **Fix:** Build `examples/sqlite_notes_api/` (SQLite + `http.serve` JSON REST API) and mandatory `@integration`/`@e2e` suites covering SQLite CRUD/rollback/reopen/ASan + **mandatory** live PostgreSQL (TLS, two concurrent readers, canceled statement, disconnect/reconnect recovery).
  - **Verify:** Both SQLite and live PostgreSQL suites pass on VM and native C11 with matching reference rows, clean `defer db.close`, and zero leaks under ASan/LSan.

- [x] 4.9 **Verify the alpha.3 fixed loopback server independently of general HTTP**
  - **Problem.** The benchmark needs testable route logic, strict startup and explicit bounds on its security and proof claims.
  - **Fix.** Implement the typed route and dedicated native path with offline preview, restricted framing and bounded per-client buffers.
  - **Verify.** Run `benchmarks/http_ping/verify_example.py` with the candidate, `bash scripts/verify_http_fixed.sh` and the STRIDE suite. Require three proofs, counterexamples, invalid-frame rejection and recovery. Check all 30 capped intervals above 1M/s, peak below 1 MB and two workers.
  - **Evidence.** See `benchmarks/http_ping/REVIEW.md` and `report.json`. The final local candidate passed eight wire tests, 16 STRIDE cases, five arithmetic checks in each solver and both CBMC harnesses. The capped run averaged 4,613,115 verified replies/s with a peak of 860,160 bytes.

---

## Phase 5 — Multi-OS Releases, True-State VM/Native DAP, `sndv.xyz` Registry & Compiler/Tool Speed (11 tasks)

- [ ] 5.1 **Fix `macos-aarch64` cross-build, decouple pure-CLI runtime, and make build outputs atomic** (*Gap 22*; `B17a`)
  - **Problem:** `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac` fails exit `3` on undeclared `strncasecmp` in HTTP header code (even for a hello program!) and leaves a `0`-byte `hello-mac` file; target name conflicts between `macos-aarch64` and `macos-arm64`.
  - **Fix:** Decouple HTTP runtime compilation from non-HTTP programs, include `<strings.h>` / portable case-insensitive header compare, map `macos-aarch64` and `macos-arm64` identically across CLI/installer/docs, and write outputs to a temp file renamed atomically only after link success.
  - **Verify:** `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac` succeeds emitting a valid Mach-O binary with zero HTTP/TLS/SQLite symbols; intentional compile error leaves zero output file on disk.

- [ ] 5.2 **Build 4-triple release matrix (`prpl`, `prpl-grep`, `prpl-jq`) and single-candidate SLSA provenance** (*Gap 15*, *Gap 32*; `B17a`, `B17c`)
  - **Problem:** `subjects.csv#L3`: shipped `wasm-bundle.tar.gz` SHA-256 (`52fbb20a...`) mismatches its SLSA provenance subject (`80868db8...`, stale commit `ad827d13`); release archives omitted `prpl-grep`/`prpl-jq` in primary install check; Windows/macOS/ARM64 matrix incomplete.
  - **Fix:** Extend `scripts/package_release.sh` for pinned triples `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`, `aarch64-apple-darwin`, and `x86_64-pc-windows-gnu`, packaging ALL 3 binaries (`prpl`, `prpl-grep`, `prpl-jq`), `LICENSE`, man page, and CycloneDX SBOM; generate `SHA256SUMS.txt` and SLSA v1 provenance **last** after all desktop and `wasm-bundle.tar.gz` archives are finalized.
  - **Verify:** Independent verification confirms every archive digest (including `wasm-bundle.tar.gz`) and candidate commit SHA match `SHA256SUMS.txt` and `*.slsa.intoto.jsonl`; negative control substituting a stale WASM bundle fails non-zero.

- [ ] 5.3 **Ship rollback-safe `install.sh` + `install.ps1` and verify clean-host, QEMU, and rootless sandbox** (*Gap 15*; `B17b`, `B17d`)
  - **Problem:** `install.sh` only installed `prpl` + man page (`journeys.csv#L3`), lacked `install.ps1` for Windows x64, and lacked interrupted-upgrade rollback verification.
  - **Fix:** Update `scripts/install.sh` (`linux-x86_64`, `linux-aarch64`, `macos-arm64`/`macos-aarch64`) and create `scripts/install.ps1` (`windows-x86_64`) to verify SHA-256, stage atomically, install all 3 binaries + man pages (supporting paths with spaces), and roll back cleanly on failure.
  - **Verify:** Clean-prefix install/upgrade/tamper-abort/rollback/uninstall tests pass on Linux x64, Linux ARM64 (`qemu-aarch64-static`: `prpl-grep` 54/54, `prpl-jq` 40/40), Windows x64, and macOS ARM64; `examples/18_rootless_container` denies undeclared writes and permits declared writes (`B17d`).

- [ ] 5.4 **Fix VM DAP pre-execution bug in `crates/prpl-lsp/src/dap.rs#L167`** (*Gap 37*; `B13b`)
  - **Problem:** `quality.csv#L44`: stopping at a line 2 breakpoint (`let beta = 32`) already displays `beta: 32`, `total: 42`, and `cfg` from lines 2–4 because `dap.rs#L167` (`run_program_with_globals`) executes the entire program before pausing.
  - **Fix:** Refactor VM DAP execution to step statement-by-statement on a live suspended VM frame, halting **before** evaluating the breakpointed line so future variables and side effects remain unexecuted until `next`/`stepIn`/`stepOut`/`continue`.
  - **Verify:** Replay `workflow-bench.md#debugging` (line 2 stop), loops, multi-file calls, exceptions, and `disconnect`: at line 2 `beta`/`total`/`cfg` are absent, stepping updates locals line-by-line, and disconnect leaves zero orphan processes.

- [ ] 5.5 **Emit C11 `#line <prpl_line> "<prpl_file>"` directives under `prpl build -g`** (*Gap 15*, *Gap 37*; `B13b`)
  - **Problem:** Compiled C11 binaries lack `.prpl`-to-C source-line mapping for DWARF debuggers.
  - **Fix:** Add `-g` / `BuildOptions.debug_info` to `prpl build` and emit accurate `#line <prpl_line> "<prpl_file>"` directives before lowered functions and statements in `crates/prpl-backend-c11`, compiling with `-g -O0`.
  - **Verify:** `prpl build -g --emit-c app.prpl` emits valid `#line` directives matching `.prpl` line numbers and produces a valid DWARF-annotated executable whose `addr2line`/`objdump -Wl` maps instructions back to `app.prpl`.

- [ ] 5.6 **Implement native DWARF debugging (`"mode": "native"`) in `prpl dap` and VS Code extension** (*Gap 15*; `B13b`)
  - **Problem:** `prpl dap` supports VM mode only and cannot debug compiled native C11 binaries.
  - **Fix:** Implement `crates/prpl-lsp/src/dap_native.rs` driving `gdb --interpreter=mi3` on Linux/Windows and `lldb-dap` on macOS ARM64 against `-g` native binaries; wire `"mode": "native"` into `editors/vscode-prpl/`.
  - **Verify:** `dap_native_e2e.rs` verifies line 2 pending state, line 12 stop, multi-file frames, loop variables, `stepIn`/`stepOut`, generated-code fault stop, and clean child termination on detach/failed launch matching VM DAP identically.

- [ ] 5.7 **Implement signed static `https://prpl.sndv.xyz/registry/` index client and publisher** (*Gap 15*, *Gap 33*; `B12h`)
  - **Problem:** `prpl-pkg` has no static registry index client, signing identity/rotation procedure, or signed index publication flow under `sndv.xyz`.
  - **Fix:** Define `registry/index/<p2>/<name>.json` schema with Ed25519/Sigstore signatures, document trusted signing identity & key rotation, implement `prpl-pkg` index client + `prpl publish --index`, and publish initial packages to `site/registry/`.
  - **Verify:** Resolve a package from a disposable signed static index with empty cache, delete producer tree, rebuild offline identically; negative controls tampering with index, archive, cached bytes, or using a revoked key all fail non-zero; rollback drill passes.

- [ ] 5.8 **Implement per-module/per-function `.o` incremental caching in `cas_cache.rs`** (*Gap 28*; `B04a`)
  - **Problem:** `crates/prpl-backend-c11/src/cas_cache.rs#L17` hashes the entire translation unit, causing a 90× rebuild cliff (`7.8 ms` unchanged → `706 ms` after editing a single constant).
  - **Fix:** Partition C11 codegen into per-module/per-function compilation units cached as `.o` files keyed on alpha-normalized PIR digests plus precompiled runtime `.a` archives, rejecting corrupted cache entries safely.
  - **Verify:** On `review/fixtures.md` matched build benchmark, single-constant edit rebuild median is **`<= 150 ms`** (down from `706 ms`), unchanged units record cache hits, corrupted cache entry triggers clean recompile, and restored edit matches a clean build byte-for-byte.

- [ ] 5.9 **Optimize `std/regex` DFA & SIMD literal prefilter for `prpl-grep`** (*Gap 28*; `B21a`)
  - **Problem:** `prpl-grep` regex throughput lags `/usr/bin/rg` by `18.8×–27.1×` (`review/comparisons.md`).
  - **Fix:** Wire SIMD literal prefix/inner-substring prefiltering ahead of the bounded Lazy DFA in `std/regex` and eliminate per-line heap allocations in `examples/prpl_grep/main.prpl` hot match loops.
  - **Verify:** `prpl-grep` passes `54/54` parity + ReDoS linear-time tests and runs within **`<= 2.0×`** of `/usr/bin/rg` median wall time on the pinned regex corpus (down from `18.8×–27.1×`) with exact matching stdout and exit status.

- [ ] 5.10 **Optimize `prpl-jq` compound filter evaluation** (*Gap 28*; `B21a`)
  - **Problem:** `prpl-jq` takes `4.865 s` vs `0.419 s` for `jq` (`11.6×` slower) on the 32 MiB compound filter corpus (`review/beta-readiness.md#L45`).
  - **Fix:** Compile parsed `prpl-jq` filter ASTs into a flat bytecode/unboxed dispatch loop with zero-copy slice extraction in `examples/prpl_jq/main.prpl` instead of repeated dynamic tree/string reallocations per record.
  - **Verify:** `prpl-jq` passes `40/40` parity + malformed-input `exit 5` tests and executes the 32 MiB compound filter within **`<= 2.0×`** of `jq` median wall time (down from `11.6×`) with identical stdout bytes.

- [ ] 5.11 **Separate VM vs LLVM in Criterion SIMD benchmarks and verify numeric/SIMD edge cases** (*Gap 28*; `B05b`)
  - **Problem:** `crates/prpl-backend-llvm/benches/tier2_simd_bench.rs` conflates VM and LLVM timings in one Criterion suite; numeric edge cases (`NaN`, `-0.0`, `INT64_MIN / -1`, stack exhaustion, unaligned SIMD tails) need systematic qualification.
  - **Fix:** Split Criterion benchmark groups cleanly into `vm_*` vs `llvm_scalar_*` vs `llvm_simd_*` and add edge-case conformance tests for `NaN`, signed zero, numeric limits, recursion stack overflow reset, unaligned data, and vector lengths `0`, `1`, `lane-1`, `lane`, `lane+1`.
  - **Verify:** Criterion outputs separate VM, scalar, and SIMD groups cleanly; all numeric/SIMD edge tests match scalar reference bits across supported targets.

---

## Phase 6 — Portal Mobile/Accessibility & 9-Step Flagship Journey (6 tasks; `6.1` moved to `deliver-prpl-alpha-8-7` Task `10.6`)

- [x] 6.2 **Fix mobile horizontal overflow, buried `<h1>`, duplicate `<h1>`, and 53-Tab keyboard nav on all 45+ pages** (*Gap 13*; `B14b`)
  - **Problem:** `pages.csv` & `scripts/build_pages.py#L996`: horizontal overflow on 11/45 pages at `390 px` and 18/45 at `320 px`; stacked sidebar pushes `<h1>` to `2,090–2,388 px` on 44/45 pages; `ide/index.html` and `language/book.html` have 12 `<h1>` tags; reaching `<main>` takes **53 Tab presses**.
  - **Fix:** Add `<a class="skip-link" href="#main-content">Skip to main content</a>`; replace mobile sidebar stack with a collapsed `<details>`/drawer toggle; enforce exactly one `<h1>` per page (converting secondary headings to `<h2>`); wrap wide tables/code blocks with responsive horizontal scroll containers.
  - **Verify:** Playwright audits 100% of generated HTML pages at `320 px`, `390 px`, `1440 px`, 200% zoom, keyboard-only, and `prefers-reduced-motion`: `0` pages overflow (`scrollWidth <= clientWidth`), every page has exactly `1` `<h1>` with `h1_top <= 240 px`, and `<main>` is reached in `<= 3` Tab presses.
  - **Progress.** Local alpha.3 review with `web/test_portal.mjs` covered 45 pages at 320, 390 and 1440 px, normal and simulated 200% zoom, reduced motion and keyboard navigation. All 270 layouts passed the heading and overflow limits. Tab then Enter reached main.

- [ ] 6.3 **Make Browser IDE responsive at `320/390 px`, add loop cancellation, and exercise container IDE live** (*Gap 13*, *Gap 18*; `B14b`, `B14c`)
  - **Problem:** Browser IDE is squeezed/clipped at `390 px` (`h1_top_px = 0`), lacks live infinite-loop interruption and stale-response guarding, and Stage 7 container IDE check is check-only (`acceptance-suite.md#L180`).
  - **Fix:** Build stacked/tabbed mobile layout for `web/` preserving learner edits and focus on failed runs; run Browser VM/WASM execution in a Web Worker with `Cancel` termination and request-sequence guard; add live edit/run/cancel assertions to container IDE verification.
  - **Verify:** Playwright reads, edits, triggers an error (preserving text & focus), fixes, runs, and cancels an infinite loop at `390 px` and `1440 px`; container IDE test executes live edit/run/cancel cleanly. Track the [browser module size and parity checks](review/alpha86-performance.md#browser-module).

- [ ] 6.4 **Author `examples/settlement_journey/` (Steps 1–9) and its independent external oracle** (*Gap 19*; `B14a`, `B22b`)
  - **Problem:** Readers must piece together syntax, packaging, JSON ingestion, rings, checkpoints, HTTPS/SQLite, DAP, and SemVer from unrelated lessons (`acceptance-suite.md#L31-L52`).
  - **Fix:** Build the 9-step evolving settlement report companion example (`examples/settlement_journey/`) separate from `examples/21_payments_workspace/` (`124737`) along with an independent pre-computed Python integer ledger & hash generator stored outside the writable output directory.
  - **Verify:** Independent oracle generates expected sums (`125200`, `125200000`, `62600000`) and sorted accepted-ID / rejected-position digests before PRPL is invoked.

- [ ] 6.5 **Wire the 9-step settlement journey into the Language Book, Browser IDE, and automated E2E verifier** (*Gap 19*; `B14a`, `B22b`)
  - **Problem:** The flagship journey must be directly teachable from the portal/IDE and verified end-to-end against every negative control and recovery step.
  - **Fix:** Add the companion walkthrough chapter to `docs/books_doc_test.prpl`, bundle Step 1 into the Browser IDE, and add an automated verifier executing all 9 steps (invalid text write, clean install, mutation test, Unicode/malformed ingest, 1,000-prefix ring, batch-500 worker kill + double resume, HTTPS + SQLite rollback + OTLP, DAP step + signed offline tamper check, SemVer `E051` under-bump + dual-major resolve).
  - **Verify:** Automated 9-step verifier passes all positive, negative, and recovery assertions matching independent oracle hashes 100%.

- [x] 6.6 **Integrate the alpha.3 HTTP replay and videos into the Performance lab**
  - **Problem.** The standalone recording diverged from the documentation style and lacked a playable portal version.
  - **Fix.** Share the portal cards, controls and stylesheet. Link the typed source and browser IDE to the same report.
  - **Verify.** Check report hashes and negative controls, site links and drift. Run `web/test_http_ping.mjs` and `web/test_portal.mjs` for playback, keyboard controls, responsive layout, IDE diagnostics and recovery.
  - **Evidence.** The final review build passed both video decodes, keyboard replay, generic type errors and recovery at three widths. All 45 pages passed at 100% and simulated 200% zoom. Site drift and broken links were zero. The full local deep gate passed with 337 tests. Public alpha.3 packaging and deployment remain pending review.

- [x] 6.7 **Replace the website video with a paused HTTP race**
  - **Problem.** The player sat below the first screen. The Levenshtein race started automatically and clipped narrow lanes.
  - **Fix.** This supersedes video publication in 6.6. Serve the report and animate measured median rates on demand. Keep social recordings local. Stack narrow Levenshtein lanes and start both races paused.
  - **Verify.** Run `node web/test_http_ping.mjs`, `node web/test_portal.mjs` and `node web/e2e_playwright.mjs`. Check local recordings separately from the website.
  - **Evidence.** Chrome showed Play on the first 320 × 568 screen. Both batch sizes passed position, crossing, keyboard and replay checks. Local portrait and landscape recordings decoded. Neither recording appears in the generated site.

---

## Phase 7 — Hardware HIL (7 MCUs + Live GPU) & External Validation (`B-PER-1`, `B-PER-2`) (8 tasks)

- [ ] 7.1 **Add board examples, linker scripts, startup stubs, and linked images for all 7 MCU presets** (*Gap 16*; `B18a`)
  - **Problem:** Only 4 board examples exist for 7 declared presets (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`) and builds stop at relocatable `.o` files (`release.md#L85-L96`).
  - **Fix:** Ship 7 dedicated board programs under `examples/embedded_mcu/` with board linker scripts, startup stubs, and linked ELF/BIN/UF2 output under `prpl build --mcu <preset>`, reporting `.text`/`.rodata`/`.bss` sizes and verifying zero forbidden symbols.
  - **Verify:** All 7 presets build linked flashable images (`elf`/`bin`/`uf2`), `nm` confirms zero `malloc`/`free`/`open`/`socket` symbols, and ARM/RISC-V QEMU emulation passes deterministic checksums (labeled `EMULATED`).

- [ ] 7.2 **Build `scripts/hil_mcu_verify.sh` physical flashing and UART/RTT checksum capture harness** (*Gap 16*; `B18a`)
  - **Problem:** No standardized harness flashes physical boards, feeds fixed sensor sequences, resets, captures UART/RTT checksums, and separates emulation from hardware receipts.
  - **Fix:** Implement `scripts/hil_mcu_verify.sh --mcu <preset> --port <dev>` supporting `espflash`, `probe-rs`, `picotool`, and `wlink`, recording board ID, firmware SHA-256, flash/stack bytes, cycles, reset count, and UART/RTT checksum vs host arithmetic into `benchmarks/hil/mcu_<preset>.json`.
  - **Verify:** Dry-run/mock-serial self-test validates JSON receipt schema, mismatch failure detection, and explicit `BLOCKED` status when `--port` is absent.

- [ ] 7.3 **`[EXTERNAL-LAB]` Run physical MCU HIL verification across all 7 attached boards** (*Gap 16*; `B18a`)
  - **Problem:** Physical boot, peripheral timing, and real flash/stack metrics require real attached MCU hardware (`release.md#L86-L91`).
  - **Fix:** Connect each physical board (`esp32c3`, `esp32c6`, `stm32f4`, `stm32h7`, `rp2040`, `ch32v003`, `ch32v307`), run `scripts/hil_mcu_verify.sh`, and commit verified hardware receipts under `benchmarks/hil/` (any unattached board stays explicitly `BLOCKED`, never `PASS`).
  - **Verify:** Every tested board prints its exact host-matched UART/RTT checksum across boot + reset replay with valid recorded hardware receipt.

- [ ] 7.4 **Implement live GPU compute dispatch (`wgpu` Vulkan/Metal/DX12 + CUDA PTX runner) and `scripts/hil_gpu_verify.sh`** (*Gap 16*; `B19a`)
  - **Problem:** `@gpu` only emits SPIR-V 1.3 files (`kernels_saxpy.spv`, `kernels_vec_mul.spv`) without executing on a GPU runtime; `hardware-hil-validation/spec.md` previously mixed tolerance and exact parity (`release.md#L93-L95`).
  - **Fix:** Implement `prpl run --gpu` runtime dispatch via `wgpu` (Vulkan/Metal/DX12 primary path) plus a CUDA Driver API PTX runner when `--gpu-api cuda` is requested on CUDA hosts, and ship `scripts/hil_gpu_verify.sh` testing `examples/13_gpu_kernel.prpl` and `examples/27_gpu_multi_kernel.prpl` across lengths `1`, `255`, `256`, `257`, and `1,048,577` against the CPU oracle (exact integer equality, `|gpu - cpu| <= 1e-6` float parity, NaN parity, and explicit `SOFTWARE_FALLBACK` flagging when no hardware adapter is present).
  - **Verify:** Offline test verifies unavailable-device control reports explicit error or labeled `SOFTWARE_FALLBACK` (never claiming hardware dispatch), and adapter/driver/kernel-hash/upload/kernel/readback receipt schema validates cleanly.

- [ ] 7.5 **`[EXTERNAL-LAB]` Execute `scripts/hil_gpu_verify.sh` on a physical Vulkan/Metal/CUDA GPU** (*Gap 16*; `B19a`)
  - **Problem:** Zero live physical GPU execution was measured at alpha (`release.md#L90-L91`).
  - **Fix:** Run `scripts/hil_gpu_verify.sh` on a host with a physical GPU adapter across all 5 lengths and both GPU examples, committing the verified hardware receipt under `benchmarks/hil/gpu_report.json`.
  - **Verify:** Real hardware adapter recorded (not software fallback), exact integer equality, float max error `<= 1e-6`, and readback verified across all 5 vector lengths.

- [ ] 7.6 **Upgrade `benchmarks/llm_1b/` (`B-PER-2`) harness with unseen inputs and anti-cheat grading** (*Gap 17*; `B22a`)
  - **Problem:** `benchmarks/constrained_decoding/run_benchmark.py` only ran in oracle mode against 4 template families checking single-line VM stdout, allowing constant-output solutions to cheat (`release.md#L101-L107`).
  - **Fix:** Build `benchmarks/llm_1b/run_benchmark.sh` with frozen prompts, grammar (`prpl.gbnf`), model-hash logging, fresh conversation per task, unseen input test cases + multi-function application tasks, `prpl check` + `prpl test` grading, and strict separation of first-attempt pass counts from retries.
  - **Verify:** Oracle reference solutions pass `50/50` under the new unseen-input harness; constant-output negative control fails grading; report JSON logs separate per-model schemas.

- [ ] 7.7 **`[EXTERNAL-LAB]` Run pinned `Qwen2.5-1.5B-Instruct` & `Llama-3.2-1B-Instruct` constrained-decoding study (`B-PER-2`)** (*Gap 17*; `B22a`)
  - **Problem:** Zero live 1B-model evaluations have been executed (`release.md#L101-L107`).
  - **Fix:** Run both pinned models locally via `llama.cpp` + `llguidance` + `prpl.gbnf` across all 50 tasks + unseen cases, saving every raw first output before repair into `benchmarks/llm_1b/results/report.json`.
  - **Verify:** Both models are reported separately with exact digests, tokens, latencies, and failure classes, achieving **`>= 40/50` (`>= 80%`)** first-attempt pass rate per model.

- [ ] 7.8 **`[EXTERNAL-LAB]` Execute 5-learner usability study (`B-PER-1`) after Chapter 5 & mobile fixes** (*Gap 17*; `B22b`)
  - **Problem:** `docs/studies/USABILITY_STUDY_PROTOCOL.md` has 0 of 5 completed sessions and could not run honestly while Chapter 5 was broken (`release.md#L109-L112`).
  - **Fix:** After Tasks 6.1–6.5 land, observe 5 independent learners starting from a clean browser and clean host (including an injected error and follow-up task), publish anonymized session records in `docs/guides/usability-study.md`, and retest any resulting lesson fix separately.
  - **Verify:** `>= 4/5` learners reach first working program unaided in `<= 15 min` and finish the app in `<= 120 min`; all 5 records, interventions, abandonments, clarity scores, and tracked fixes are published.

---

## Phase 8 — Single-Candidate 65-Case Acceptance Gate, Mutation/Coverage & `v1.0.0-beta.1` Release (4 tasks)

- [ ] 8.1 **Run and archive the complete 65-case acceptance suite (`B01a`–`B23a`) on one candidate SHA-256** (*Gap 18*; `B01a`–`B23a`)
  - **Problem:** Alpha checks ran piecemeal across debug/release binaries and left unmeasured gaps across the 23 workload groups (`review/verification.md`).
  - **Fix:** Execute all 65 acceptance cases (`B01a`–`B23a`) and a freshly discovered `surface.csv` (295+ entries) against the single packaged release candidate binary identified by SHA-256, saving separate positive, negative, and recovery receipts per case/engine/target.
  - **Verify:** Machine-readable candidate ledger shows **zero failed or missing mandatory rows** (never averaging failures into a percentage) and zero unexplained surface inventory diffs.

- [ ] 8.2 **Pass all coverage, mutation, linter, license, and sanitizer floors on the candidate** (*Gap 04*, *Gap 18*, *Gap 38*; `B10c`, `B23a`)
  - **Problem:** Release gates require enforced line/branch coverage, mutation floors, zero-leak sanitizers, and clean permissive dependencies.
  - **Fix:** Run and archive `llvm-cov` coverage, `cargo mutants` + Mull C11 mutation campaigns, browser mutation campaign, `prpl mutate` on beta examples, `cargo deny check`, `cargo clippy --workspace --all-targets -- -D warnings`, and ASan/UBSan/LSan on HTTP/TLS/SQLite/DWARF/C11 binaries.
  - **Verify:** Frontend/checker/PIR **`>= 85%` lines / `>= 80%` branches**; critical Rust & Mull mutations **`>= 80%`**; HTTP/HTTPS service example **`100%`**; `cargo deny`, strict `clippy`, and sanitizers all exit `0`.
  - **Alpha.8.6 follow-up.** Use the SQLite dependency graph to reuse verified conventional Cargo mutation results. Moved to alpha tasks 54.45 through 54.47 for the release. At `ad1e75f4`, the graph supported reuse of 1,526 out of 1,785 bundled cases. Cargo still selected all 1,643 conventional cases. Bind each group to all source, dependency, fixture, tool and policy inputs. Compare warm and cold inventories, outcomes, baseline tests and witness logs. Invalidate changed dependencies, altered evidence and interrupted runs. Restore the original input and verify recovery. Keep the 20-minute campaign limit.
  - **Alpha.3 mutation investigation.** At `1de7ddd`, stage 3 reported 55 missed, 28 caught and 22 unviable Rust mutations. With shared artifacts, two changes to `unify_generic` rebuilt the unit harness but left the integration tests linked to an earlier library. A fresh Cargo directory rebuilt both and caught both changes. Push and release checks now isolate each campaign. A regression test runs a real library mutation with an unusable inherited target directory.

- [ ] 8.3 **Run 10-pair host-noise benchmark baselines and bind all published charts to candidate hashes** (*Gap 14*, *Gap 28*; `B04a`, `B21a`, `B21b`)
  - **Problem:** Earlier benchmarks mixed historical revisions and lacked statistical noise thresholds (`acceptance-suite.md#L200-L205`).
  - **Fix:** Run 10 paired baseline repetitions per host class across `prpl-grep`, `prpl-jq`, 1 GiB 14 MiB scanner, Levenshtein, incremental compiler edits, HTTP, SQLite, and allocators; enforce `max(5%, 2 * MAD%)` regression checks and zero unbounded RSS/page slopes; regenerate `site/benchmarks.html` from candidate-bound JSON receipts.
  - **Verify:** Every published number links to the candidate binary SHA-256, reproducible command, corpus digest, and oracle-verified output equality; zero unbounded memory slopes remain.
  - **Progress.** Local HTTP slice only. See `benchmarks/http_ping/REVIEW.md` and `report.json`. The initial two runs exceeded 1M verified replies/s per interval at depth 32 but varied beyond the noise thresholds. The typed example has its own report. The reviewed replay had 60.38 percent depth-32 noise tolerance. Keep the first 5 percent depth-32 gate and 10.07 percent depth-one gate active against the raw pinned baseline too. Host repeatability, other workloads, sustained memory trends and release binding remain open.
  - **Earlier alpha.3 failure at stage 3 of 12.** Revision `58e90a635f0a8493ea1445207d79a99cb5cf8cce` passed 356 workspace tests, the deep gate, both independent builds and all 167 conformance cases. The packaged CLI passed all 16 STRIDE cases. The two paired tools matched expected output. Grep and jq median time decreased by 7.58 and 3.31 percent on this run. The independent coverage check passed after replaying conformance under instrumentation. The complete Rust diff run caught 83 mutations with 22 unviable, zero missed and zero timeouts. Its reports under `target/delivery/` passed the workspace cleanliness check. Syntax measured 92.07% lines and 83.43% branches. Checker measured 93.82% and 83.71%. PIR measured 95.59% and 85.58%.
  - **Investigation.** Preserve `benchmarks/http_ping/failed-repeat.json`. All executable hashes matched. The capped run kept two workers, 864,256 peak server bytes and at least 2,666,218 verified replies/s per interval. Depth-one throughput dropped from 182,595.5 to 126,972.5 replies/s against a 12.98% limit. The Go control dropped 30.43 percent alongside PRPL's 30.46 percent. Host effects remain unconfirmed. The comparison still rejects this result.
  - **Local recovery.** See `benchmarks/http_ping/REVIEW.md` and `recovery.json`. With identical binaries, 40 fresh trials recovered to 217,434 and 6,120,025 median PRPL replies/s at depths one and 32. The new capped test passed all intervals. The push and release paths require fresh local measurements against both baselines. Another host is optional for diagnosis. Fix any confirmed regression with tests and rerun all gates before release.
  - **Release rerun at `1de7ddd`.** The extracted CLI passed both HTTP comparisons. The two-worker capped test averaged 5,483,407 verified replies/s over 30 seconds with a peak of 978,944 bytes. The subsequent Rust mutation failure is recorded under 8.2.
  - **Open alpha.8.6 work.** Resolve [W1, W3 and W5 medians](review/alpha86-performance.md#runtime-medians), [baseline builds](review/alpha86-performance.md#baseline-builds), and [p95 and RSS increases](review/alpha86-performance.md#tail-latency-and-memory). Retain prior misses, both modes, ranks and all existing checks.

- [ ] 8.4 **Bump to `1.0.0-beta.1`, regenerate E2E docs/site/WASM/videos with packaged binary, and cut release** (*Gap 18*, *Gap 21*, *Gap 32*; `B14a`–`B14c`, `B17c`, `B23a`)
  - **Problem:** Release docs, site, WASM bundle, demos, and provenance must all originate from the exact `1.0.0-beta.1` candidate binary.
  - **Fix:** Bump workspace, CLI, `std/meta`, `man/prpl.1`, and portal version to `1.0.0-beta.1`; regenerate all E2E docs (`doc_gen_e2e`, `prpl doc --readme`, `prpl doc docs/books_doc_test.prpl`) with the packaged release binary; rebuild Browser WASM + `site/`; re-record demo videos for local social use only; verify `verify_release.sh` and `publish_pages.sh --dry-run`.
  - **Verify:** Zero broken links, STE `<= 20` words/sentence, valid Mermaid diagrams, Playwright `320/390/1440 px` + 11-chapter IDE green, all archive + `wasm-bundle.tar.gz` SLSA provenance digests match, and `verify_release.sh` + `publish_pages.sh --dry-run` exit `0`.

## Alpha.4 compiler and typed file increment

- [x] Verify optional tree shaking and PIR optimization separately and together on executable builds, workspace dependencies, and IDE compilation. Compare output, faults, and emitted reachability with the default build.
- [x] Deliver typed file reading, validation and writing for CSV, PSV, TSV, JSONL, JSON, and YAML. Exercise disk and IDE virtual-file round trips, invalid input and field paths on VM and native. Include runnable documentation and the release gate.
- [x] Exercise exhaustion and recovery for tree, slab and heap with deterministic bounds. Record a reusable-block design spike covering lifetime, clearing, capacity accounting and stale references.


Local review used the native C11 compiler, the reference VM and the browser build. The six-format example passed disk round trips on both engines. Playwright opened each generated file in the IDE. External fixtures checked quoted cells, multiline records, block YAML, malformed syntax, nested records, unions and missing fields. Both engines reported `[0].readings[0].count` for the same invalid nested record. A failed tabular encoding preserved an existing output file.

A three-package workspace returned 42 with each of the four compiler flag combinations. The emitted C contained the unused dependency function only with tree shaking disabled. All combinations preserved an argument evaluation fault. The tree, slab and heap allocators each recovered from a scoped budget error. Each reported F008 under a 64 MiB process address-space limit.

The local workspace run passed 371 tests. The release compiler passed 167 conformance cases and 127 VM/native comparisons. Compatibility checked 195 original alpha.3 example and language-level combinations. Full release qualification, including the HTTP comparison and mutation gate, remains open until the complete chain passes on the review candidate.

**Release qualification is blocked by the HTTP comparison.** The local candidate CLI SHA-256 was `588cd79f78c9672843a18c5977481961ff45e70ba3fa9ed89397e87d59f813ad`. Two independent 40-trial runs used the exact alpha.3 server, load generator and reference executable bytes. Both capped runs kept two active workers throughout 30 seconds.

| Local measurement | First run | Repeat |
| --- | ---: | ---: |
| Depth-one median verified replies/s | 127,695.5 | 124,241 |
| Go control depth-one median replies/s | 62,744 | 64,123.5 |
| Depth-32 median verified replies/s | 3,305,727.5 | 3,599,146 |
| Capped average verified replies/s | 3,358,551 | 3,811,204 |
| Capped minimum one-second rate | 2,455,378 | 3,078,338 |
| Peak server cgroup bytes under the cap | 872,448 | 868,352 |

The reviewed depth-one median was 182,595.5 with a 12.98% tolerance. Both runs missed it. The original depth-32 baseline was 3,499,609.5 with a 5% tolerance. The first run also missed that threshold. The Go control dropped on both runs. The source of host variation remains unconfirmed. Keep the existing thresholds for the next local qualification run.

Local receipts are `target/delivery/http-run.OOSe0AWP-first.json`, `target/delivery/http-run.OOSe0AWP-repeat.json` and `target/delivery/alpha4-review-current.log`. The chain stopped before core coverage and release mutation testing. The 16 security regressions passed. Gitleaks found no leaks across 88 commits. A scan of the working files flagged four PEM header literals in the secret detector as one finding. All four matched the detector in the published alpha.3 source.

**Same-host retry, 14 December at 14:44 local time.** The compiler digest matched the previous attempt. Both 40-trial runs cleared the original and reviewed alpha.3 baselines at both depths. Depth-one medians recovered to 221,417.5 and 215,967.5 verified replies/s. At depth 32 the median fell from 6,165,339.5 to 5,825,155 between runs. This 5.52% drop exceeded the 5% repeat tolerance. The Go control dropped 2.19% at that depth. The server, load generator and control matched their reviewed alpha.3 executable hashes.

Both 30-second capped runs used two workers and peaked at 864,256 cgroup bytes. They averaged 6,146,281 and 5,688,517 verified replies/s. The lowest one-second rate across both runs exceeded 5.10 million. All 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed. The delivery chain stopped at the repeat comparison before coverage and mutation testing. The cause of the timing variation remains unconfirmed.

The local log is `target/delivery/alpha4-retry-20261214-1444.log`. The receipts are `target/delivery/http-run.VTpRUxnB-first.json` and `target/delivery/http-run.VTpRUxnB-repeat.json`.

**Same-host cold rebuild, 14 December at 14:57 local time.** Cleanup increased free space from 85 to 240 GiB before rebuilding. Four unused PRPL images and one detached workspace volume were removed. The verified volume backup is `target/delivery/cleanup-20261214-1455/prpl_workspaces.tar.gz`. The running development container retained its CI image.

The compiler SHA-256 matched the earlier candidate. Both HTTP trials cleared the original and reviewed alpha.3 baselines. Depth-one medians were 203,579.5 and 202,148.5 verified replies/s. Depth-32 medians were 5,724,394.5 and 5,719,740. The corresponding repeat losses were 0.70% and 0.08%, each below 5%.

The 30-second capped runs averaged 5,753,601 and 5,669,239 verified replies/s with two workers. Peak cgroup memory was 983,040 and 991,232 bytes. The slowest one-second interval across the runs exceeded 5.30 million verified replies/s. Ten-second host samples showed similar median CPU temperatures in each set of trials. This comparison does not isolate a cause for earlier timing changes.

HTTP receipts are `target/delivery/http-run.YrKMfMTo-first.json` and `target/delivery/http-run.YrKMfMTo-repeat.json`. The verification log and host samples are in `target/delivery/cleanup-20261214-1455/`. All 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed before coverage began.

The same delivery run passed core coverage. Syntax, checker and PIR branch coverage measured 83.72%, 83.01% and 83.23%. Browser mutation testing scored 90.34% against the 80% floor. All ten Chrome end-to-end checks passed. The Rust mutation run identified 326 candidates. Its receipts are under `target/delivery/run.YrKMfMTo-rust/mutants.out/`.

**Final result of the cold retry.** The delivery script exited 2 at the Rust mutation gate. Its unmodified baseline passed all 263 selected tests. Of 326 mutations, tests caught 205, missed 53, and 68 could not build. None timed out. Thirteen misses concerned VM data calls and six concerned VM schema validation. The complete list is in `missed.txt` beside the mutation receipts. Review the surviving changes, add regression tests for observable differences, and rerun the gate before release. The HTTP comparison passed.

**Alpha.4 mutation repair.** The new crate-level regressions cover native nested schemas, VM document validation, tabular encoding, the data module catalog, checker and PIR result types, optimizer shadowing and argument forwarding. The native and VM CLI tests pass flags, an empty argument and a second literal delimiter through the program entry point. The repair also makes the checker reject incompatible forwarded results for integer returns. The first workspace run passed all 383 tests. Strict workspace Clippy passed after sharing the argument collection between both backends. The browser WASM and local site rebuilt with 323 files and zero broken links. Release qualification still requires fresh mutation and delivery receipts.

**Account import demonstration for alpha.4.** Exercise composed account types against external JSON, bounded scalars, cross-field checks, generic receipts, defaults and nested validation errors. The local IDE exposes Run and Test. The delivery script runs the native and VM suites, checks a changed seat bound and requires both Z3 obligations.

The expanded demo exposed two checker issues. Fallible functions can now forward compatible list casts, and optional record fields remain covariant through generic payloads. Native union validation now reports the path of the unmatched value and the same error message as the VM. Regression tests cover the original failures. All 385 workspace tests and strict Clippy passed. The six account tests passed natively, on both VM memory backends and in the browser. The browser test changed the seat bound, observed a failed test, restored the source and confirmed recovery. Z3 discharged the generic integer receipt and access-window order obligations. The local delivery candidate digest is `223b1101a2b37575aaf2c2c8380d1dedfe9822ca7bd7b13077d65f799dd850c7`.

The first expanded-demo campaign caught 264 of 265 buildable Rust mutations. The other 68 could not build. The surviving change inverted the VM sandbox environment setting. A CLI regression now checks enabled, disabled and unset values with a synthetic label. The next delivery run produced the same compiler digest. During overlapping builds, one workspace run failed the existing 40 ns/span C runtime timing assertion. Keep the threshold and rerun the workspace tests separately after delivery verification.

**Local review verification.** The complete delivery script exited 0 for candidate `223b1101a2b37575aaf2c2c8380d1dedfe9822ca7bd7b13077d65f799dd850c7`. The final mutation report at `target/delivery/run.rNXxOvYE-rust/mutants.out/outcomes.json` records 265 caught, 68 unviable, zero missed and zero timeouts. Core coverage, browser mutation (90.34%), all ten Chrome E2E steps, all 167 conformance cases, 127 VM/native comparisons and 16 security regressions passed. The two-worker capped HTTP runs averaged 5,710,292 and 5,685,363 verified replies/s over 30 seconds. Cgroup peaks were 987,136 and 974,848 bytes. Receipts are `target/delivery/http-run.rNXxOvYE-{first,repeat}.json`. A separate final workspace run passed all 386 tests, including the C runtime timing assertion with its original threshold. The alpha.4 changes are local for review.

**Live type feedback review for alpha.4.** The WASM language server accepted an out-of-range literal and a text value for a named integer range. Checked record declarations also lost their field types. The earlier account browser test ran the program after editing and missed these failures. Regression checks now cover the packaged CLI, native LSP notifications, and live Monaco markers and Problems rows before Run. Member completion queries the checker at the edited expression, including narrowed unions and nested generic records. Each editor model owns its pending document change.

**Account email review.** The previous email contact accepted any text. The account and contact now share a named text type with inclusive 6–254 Unicode scalar limits, an ASCII regex and separate messages. Annotated text and record literals report errors while editing. Checked casts handle imported data at runtime. Tests cover both endpoints, length and format failures, nested paths and correction in Monaco. The existing regex module groups matching and file search, so its example manifest declares read access.

The local pre-push check exposed a compatibility regression in the bundled jq tool. Registering a partially resolved recursive JSON alias changed how its generic comparisons were checked. The scalar-alias change now leaves compound recursion with the existing checker. A regression test checks the actual jq source. The earlier delivery receipt predates these fixes.

The next verification passed 393 workspace tests, all 195 previous example/level checks and the runtime formal gate. Frozen conformance then exposed two regressions. A computed integer must reach the existing inline range check and raise F005 at runtime. Checked records with value parameters must bind a function's currency argument across inputs and its return. Added checker regressions for both contracts, including mixed currencies. The frozen fixtures and their expected results remain intact.

Candidate `b1c6e75` passed 396 workspace tests, all 167 conformance cases, 127 native/VM comparisons and all 16 security regressions. Both 30-second HTTP runs passed. They averaged 5,187,387 and 5,742,294 verified replies/s, with cgroup peaks of 987,136 and 831,488 bytes. Core coverage, browser mutation and Chrome E2E passed, including live email diagnostics. A retained alpha.3 archive matched the pinned public SHA-256 after DNS prevented a download.

The Rust gate then caught 356 mutations, missed two and could not build 78. Its report is `target/delivery/run.7ioJNcf8-rust/mutants.out/outcomes.json`. New tests distinguish a generic parameter from a same-named outer refinement and check an empty AST text literal. A fresh delivery campaign must verify them.

**Account type and IDE verification, 14 December.** The full local pre-push hook passed on clean commit `3a4d22a`. All 398 workspace tests, 195 alpha.3 compatibility checks, 167 conformance cases, 127 native/VM comparisons and 16 security regressions passed. The native LSP and browser verified the custom email errors on the edited field and their removal after a correction. All ten Chrome end-to-end checks passed. Browser mutation testing scored 90.34%. Rust tests caught all 358 buildable mutations, including both earlier misses. Another 78 mutations could not build. None timed out.

Both two-worker HTTP runs lasted 30 seconds. They averaged 5,707,372 and 5,669,827 verified replies/s with peak cgroup memory of 995,328 and 974,848 bytes. Gitleaks scanned 93 commits across local refs and found no leaks. The hook log is `target/delivery/alpha4-types-3a4d22a.log`. Mutation receipts are in `target/delivery/run.7clCKQV5-rust/mutants.out/`. This qualifies the local source for alpha.4 review. Publication remains pending.

## Alpha.5 task register for review

### Delivery defects from the December 15 review

- [x] GD-01 Make the Level 2 checker use the four numeric limits in S-CMP-2. Test each boundary and its successor.
- [x] GD-02 Generate printed Level 2 limits from the package defaults. Compare CLI JSON and generated Markdown against S-CMP-2.
- [x] GD-03 Parse the formatter depth before the source path. Test both argument orders and the directory boundary.
- [x] GD-04 Preserve union key spacing inside generic type arguments. Format the Account example twice and check its parsed source.
- [x] GD-05 Format every shipped PRPL example. Check the complete directory with the delivery candidate and run its example suite.
- [x] GD-06 List config and diag in help and four shell completions. Execute both commands in candidate regression tests.
- [x] GD-07 Generate the installed manual and CLI manual from one command catalog. Compare both outputs byte for byte.
- [x] GD-08 Generate the syntax reference from executed examples. Remove one required example and require generation to fail.
- [x] GD-09 Generate the LLM command reference from the CLI catalog. Replay published command examples in a temporary project.
- [x] GD-10 Run each command example in distributed PRPL programming skills. Report the exact skill and command on failure.
  The generated programming skill passed all three starter commands through `scripts/verify_quickstart.py`.
  The candidate CLI hook rejected stale commands, missing skills, and incorrect output. Restoration and site comparison passed.
- [x] GD-11 Verify every documented autocomplete example through native LSP and Monaco. Check its receiver, edit, and recovery.
  The typed CSV protocol and Chromium tests passed field changes, text methods, aliases, hover types, and recovery.
  The builtin editor test verified 49 signatures in the native server and browser.
- [x] GD-12 Compare documented AST binding names, types where promised, and spans against the CLI and WASM after each edit.
  `web/csv_ast_test.mjs` compared eight CLI and WASM snapshots. All 13 binding ranges matched independent UTF-8 byte offsets.
  Monaco restored the original bindings after undo. The language servers verified inferred types through hover.
- [x] GD-13 Check published IDE project files against formatted sources. Detect stale examples before packaging the website.
- [x] GD-14 Enumerate complexity exclusions. Require supplier identity, exact scope, justification, and a tested replacement check for external packages.
- [x] GD-15 Reconcile implementation file length policy with the coding guide. Test a boundary and a one-line increase.
- [x] GD-16 Replay every documented CLI option against its owning command. Check valid arguments, invalid values, and exit status.
  `cargo test --locked -p prpl-cli --test cli_options` compared every catalog option with the executed command inventory.
  Invalid channels no longer produce stable versions. Invalid levels, telemetry modes, version bumps, and test tiers return status three.
  The tests verified recovery, built temporary artifacts, and generated the CLI guide. The 14 candidate CLI tests also passed.
- [x] GD-17 Preserve explicit package limits equal to Level 2 defaults. Test each override at Levels 1 and 3.

Existing tasks A5-50 and A5-51 cover plain English across published text.
The full scan reports zero complexity and file size findings. OWN-09 covers final candidate assurance.

#### File length findings

Each task requires a passing full file length check for its files and the named behavior check.
The [source inventory](review/complexity.md#files-over-1000-lines) records paths and line counts.
Vendor changes require the documented supplier, digest, justification, and replacement tests for any exception.

- [x] SIZE-01 Split `std_regex_fs.c` by runtime module. Replay native regex and file conformance cases.
- [x] SIZE-02 Split `std_system.c` by system interface. Replay native environment and process conformance cases.
- [x] SIZE-03 Split the C11 value statement emitter. Compare native and VM control-flow outputs and faults.
- [x] SIZE-04 Split the C11 unboxed emitter. Verify scalar output and overflow faults with optimization enabled and disabled.
- [x] SIZE-05 Resolve the libyaml `api.c` finding. Verify native YAML round trips and malformed input handling.
- [x] SIZE-06 Resolve the libyaml `parser.c` finding. Compare valid nested documents and rejected syntax on both engines.
- [x] SIZE-07 Resolve the libyaml `scanner.c` finding. Test quoted scalars and invalid tokens on both engines.
- [x] SIZE-08 Resolve the libyaml `yaml.h` finding. Compile the native consumer and execute the YAML codec tests.
- [x] SIZE-09 Move the spelling corpus into dictionary data. Verify all entries and corrections against the current corpus.
- [x] SIZE-10 Separate VM standard-library dispatch by module. Replay each affected module's frozen cases.
- [x] SIZE-11 Separate site rendering from assembly in `scripts/build_pages.py`. Require zero drift and zero broken links.
- [x] SIZE-12 Separate the benchmark charts by workload. Replay the interactive benchmark tests in Chromium.
- [x] SIZE-13 Separate editor project loading and command execution in `web/app.js`. Replay opening, editing, running, and undoing.

The [December 15 delivery review](review/alpha5-delivery.md) records each local fix, its verification, and the remaining release blockers.

Alpha.4 shipped at `936021d`. Its release log is `target/delivery/publish-alpha4-936021d.log`.

Implementation was approved on December 15. Check each task after its recorded acceptance test passes.
Each ID owns one result. Preserve the failing fixture, the passing result, and the candidate revision.
A passing baseline case needs a permanent guard. A failing case needs a fix and a passing replay.
Use existing coverage and mutation floors. Run timed comparisons on this machine.

### Typed CSV, completions, and the AST

Start from `examples/typed_files/main.prpl`. Use the same on-disk fixture and browser virtual files. The expected field set comes from the declared schema.

- [x] A5-01 **Capture the alpha.4 editor baseline.**
  - Owner: `web/test_typed_files.mjs`.
  - Verify: Record the shipped CLI and WASM digests. Save actual versus expected completion, hover, AST and diagnostic results for the shared fixture.

  - Alpha.4 CLI SHA-256 `b9edb8777c7a13fc00f86d13b5e77ca175ad1214fc0fbcdb32fd609e004d10db`.
  - Alpha.4 browser WASM SHA-256 `8f62f555f2c3723e539c7157138d168f2303bb3e4da35d43e1083d9acbc0f9a5`.
  - The native and WASM protocol servers both returned the three declared fields and three built-in record properties.
  - Both offered `upper` on all three bindings. Only the text field should offer it.
  - Neither showed the three expected binding types. Native hover on `count` returned unrelated knowledge-base text.
  - Renaming the schema field changed the completion list. Accessing a missing field produced E005.
  - Both AST commands omitted destructured names and spans. Renaming a binding did not change the displayed metadata.

- [x] A5-02 **Create the typed CSV fixture.**
  - Owner: `examples/typed_files`.
  - Verify: Use columns `station,count,online` and row `North,42,true`. Check `Reading[]` accepts that row and rejects `count=bad` at `[0].count`.

- [x] A5-03 **Preserve the indexed row type.**
  - Owner: `prpl-check`.
  - Verify: After parsing and validating the CSV, `rows[0]` has type `Reading`. Accept `.station` and reject `.unknown` on that expression.

- [x] A5-04 **Infer destructured field types.**
  - Owner: `prpl-check`.
  - Verify: Destructure the row. Assign the bindings to `text`, `int`, and `bool` respectively. Swapping the text and integer bindings must fail.

- [x] A5-05 **Complete fields at the receiver.**
  - Owner: `prpl-lsp/src/complete.rs`.
  - Verify: At `row.`, return `station`, `count`, and `online` exactly once among field items. Exclude an unrelated record’s fields.

- [x] A5-06 **Show inferred types on hover.**
  - Owner: `prpl-lsp/src/features.rs`.
  - Verify: Request hover on all three destructured bindings at their uses. Require the three expected types and the range of each binding.

- [x] A5-07 **Complete methods on destructured values.**
  - Owner: `prpl-lsp/src/complete.rs`.
  - Verify: Offer the supported text method `upper` on `station`. Exclude it from `count` and `online`. Test actual completion responses.

- [x] A5-08 **Invalidate stale fields after an edit.**
  - Owner: `prpl-lsp/src/server.rs`.
  - Verify: Rename `station` to `city` in the schema. Before saving, require `city` in completion and an error on the stale access. Correct the access and require the error to clear.

- [x] A5-09 **Keep the declared type on a renamed binding.**
  - Owner: `prpl-check`.
  - Verify: Destructure `station` as `label`. Require `label` to have type `text`. Reject the old local name unless it has its own declaration.

- [x] A5-10 **Refresh the AST for the current edit.**
  - Owner: `web/app.js`.
  - Verify: With the AST panel open, rename a destructured binding. Require the new name and source span in the displayed tree. Undo and require the original tree.

- [x] A5-11 **Replay the typed CSV journey over native LSP.**
  - Owner: `crates/prpl-lsp/tests/lsp_jsonrpc.rs`.
  - Verify: Drive initialize, open, edits, completion, hover, diagnostics, and close through the packaged server. Compare results with the shared fixture.

- [x] A5-12 **Replay the journey in VS Code.**
  - Owner: `editors/vscode-prpl`.
  - Verify: Open the fixture using the installed extension in an extension host. Invoke actual completion and hover providers. Assert the edit, diagnostic, and recovery sequence.

- [x] A5-13 **Replay the journey in the WASM IDE.**
  - Owner: `web/test_typed_files.mjs`.
  - Verify: Open the published lesson in fresh Chromium. Type the completion trigger in Monaco. Check visible suggestions, hover, AST, error, and recovery before Run.

- [x] A5-14 **Replay the journey in the container IDE.**
  - Owner: `ide`.
  - Verify: Open the fixture through the served container UI. Require the visible field suggestion, binding type, current AST, and cleared error after correction.

#### Local verification on December 15

The working tree starts from `936021d`. These checks cover the local development build.
The staged binary diff against HEAD, excluding this register, has SHA-256 `1226369b8ae236d2c0b7207e92808000baefb5ec136e08d62ce031755fe00e25`.
The pre-commit hook passed. The staged secret scan found no leaks.
The grammar and traceability checks passed. All six subsystems had unit, integration, and end-to-end tests.
The development CLI passed all 16 security regressions.

- A5-02 passed on native C11 and both VM memory backends. The negative test checks the error type and field path.
- A5-03, A5-04, and A5-09 passed in `cargo test -p prpl-check --test typed_csv`.
- A5-05 through A5-08 passed in `web/test_csv_protocol.mjs` with the native executable and browser WASM.
- A5-10 and A5-13 passed in Chromium with the bundled lesson. The test pasted an alias and undid that edit.
- The first browser run exposed missing CSV files. The generator now requires both tracked inputs.
- A5-11 lacked a packaged server replay on December 15. VS Code and the hardened container passed their typed CSV journeys.
- The checker rejected its own suggested record properties and reported each missing field twice.
- Both protocol servers now accept `keys`, `values`, and `len`. Each missing field produces one diagnostic per access.
- The checker regression also covers two different missing fields and a repeated access on one line.

#### Starter project verification on December 16

The quickstart replay regenerated the README, first-project guide, and developer reference from two passing documentation tests.
The generated starter exposed incorrect declaration kinds in the native language server and two editors.
The [protocol test](../../../crates/prpl-lsp/tests/lsp_jsonrpc.rs) checks function, record, and enum kinds for outlines and completion.
The [browser test](../../../web/starter_editor_test.mjs) selects the generated greeting and compares the resulting source.
The [desktop test](../../../editors/vscode-prpl/tests/extension-host.cjs) requests the same function in the installed extension.
The [binary test](../../../crates/prpl-cli/tests/delivery_e2e.rs) checks byte equality after adding test and proof blocks.
All four checks passed locally. The package under review still declares alpha.4.
The two independently built CLI binaries had identical bytes.
A5-11 passed with the installed Linux archive. The native server and WASM passed every shared CSV protocol assertion.
The receipt is `target/delivery/alpha5-starter-packaged-protocol.log`.
The installer also replayed the published starter commands and completed the generated function in Chromium.
The alpha.5 installer replay now passes on a clean revision. See A5-43.
See the [delivery review](review/alpha5-delivery.md) for scope and outstanding gates.

### Spelling across source, documentation, and editors

Use `crates/prpl-spell`, OpenSpec 3.11–3.12, and `review/spelling.csv`. Compare exact codes and source ranges.

- [x] A5-15 **Inventory the spelling guarantees.**
  - Owner: `prpl-spell`.
  - Verify: Map each documented scope, configuration key, suppression, and fix to a named fixture. Record alpha.4 results and distinguish missing coverage from confirmed failures.

- [x] A5-16 **Test spelling by source region.**
  - Owner: `prpl-spell`.
  - Verify: Place `performace` in a comment, doc comment, and identifier. Toggle each region separately. Assert only its corresponding diagnostics disappear and return.

- [x] A5-17 **Test spelling in Markdown.**
  - Owner: `prpl-spell`.
  - Verify: Flag `performace` in guide prose at its exact range. Correct it to `performance` and require zero findings for that fixture.

- [x] A5-18 **Share package spelling configuration.**
  - Owner: `prpl-spell`.
  - Verify: Load the same package rules for CLI and LSP. Test enablement, allowed and forbidden words, exclusions, and inline suppression against identical expected spans.

- [x] A5-19 **Reload edited project dictionaries.**
  - Owner: `prpl-lsp`.
  - Verify: Add a fixture term to the project dictionary while its document is open. Require its warning to clear. Remove the entry and require the warning to return.

- [x] A5-20 **Fail spelling checks for missing inputs.**
  - Owner: `prpl-cli`.
  - Verify: Run `prpl spell --check` on a missing file and on a missing directory. Both must fail and name the path. Create each input and retry successfully.

- [x] A5-21 **Protect spelling fixes from name collisions.**
  - Owner: `prpl-spell`.
  - Verify: Attempt a fix that would shadow an existing binding. Require unchanged source and an actionable diagnostic. A collision-free correction must update its references.

- [x] A5-22 **Calibrate the project word list.**
  - Owner: `prpl-spell`.
  - Verify: Accept reviewed technical terms such as `KiB` and `GiB`. Keep `performace` detectable. Check the shipped examples and docs with the resulting dictionary.

The [spelling inventory](review/spelling-baseline.csv) records 21 cases against the pinned alpha.4 Linux archive.
The updated compiler passed all 21 cases. Eight cases failed on alpha.4.
Native and WASM editors matched the CLI ranges after an emoji.
The browser updated the existing warning after adding and removing a dictionary entry.
The documentation and example scans found zero spelling warnings.
A5-21 passed the Rust binding tests and three CLI workspace tests in `tests/hooks/test_spelling_workspace.py`.
Partial renames, sibling collisions, and read-only files preserved every source. Complete edits ran twice with unchanged output.

- [x] A5-23 **Verify spelling in VS Code.**
  - Owner: `editors/vscode-prpl`.
  - Verify: Open the typo fixture. Require a visible W010 and the expected correction. Apply it through the editor and require the warning to clear.

- [x] A5-24 **Verify spelling in the WASM IDE.**
  - Owner: `web`.
  - Verify: Type the fixture typo in Monaco. Require matching underline and Problems ranges. Apply the correction and verify both clear without Run.

The VS Code extension and Monaco both selected and corrected the typo after an emoji.
The protocol regression checks UTF-16 ranges for both the warning and its edit.
The source-region and Markdown fixtures passed.
The CLI regression `spelling_check_requires_existing_input` passed for missing files, missing directories, and both recovery cases.
The dictionary fixture now uses an isolated integration workspace. Checker unit tests embed the adults example at compile time.

### Numeric bounds and reusable types

OpenSpec 1.2–1.3. For each Port test, use 0, 1, 65535, and 65536. Only the two endpoints pass. Use runtime inputs for runtime checks. Preserve checked-cast errors.

- [x] A5-25 **Fix exact native integer comparison.**
  - Owner: `prpl-backend-c11`.
  - Verify: Replay `more/int-bound` on native and VM. Both accept 9007199254740992 and raise F005 for the computed next integer. Include the mirrored negative boundary.

- [x] A5-26 **Guard the direct binding path.**
  - Owner: `prpl-check`.
  - Verify: Apply the Port corpus to a directly bounded binding.

Both engines accepted the two Port endpoints and rejected both adjacent values with F005 on line two.
The signed precision regression exercised four exact endpoints and twelve computed inputs per engine.
The original out-of-range literal now fails earlier with E005 in both engines.
The computed equivalent fails with F005 in both engines.
Z3 proved the odd positive endpoint and returned the exact negative counterexample.

- [x] A5-27 **Guard the aliased binding path.**
  - Owner: `prpl-check`.
  - Verify: Repeat the corpus through a second alias of `Port`.

The VM and native compiler accepted 1 and 65535 through `TcpPort`.
Both reported F005 on the binding line for 0 and 65536, with the declared message.
The [December 16 review](review/alpha5-delivery.md) records the candidate and regression tests.

- [x] A5-28 **Guard the reassignment path.**
  - Owner: `prpl-check`.
  - Verify: Update a mutable Port with each corpus value. Cover both assignment and a compound update crossing the upper bound.

- [x] A5-29 **Guard the function argument path.**
  - Owner: `prpl-check`.
  - Verify: Pass each corpus value to a function accepting Port. Verify its body only receives accepted values.

- [x] A5-30 **Guard the function return path.**
  - Owner: `prpl-check`.
  - Verify: Return each corpus value from a function promising Port. Check the rejected return at its source.

The native and VM regressions cover mutable storage, named parameters, and ordinary integer returns.
Both engines reject invalid arguments before the function prints.
The tests also cover function values, shadowing, and the exact fault locations.
See the [local range review](review/alpha5-delivery.md#range-checks-and-spelling-data).

- [x] A5-31 **Guard the record field path.**
  - Owner: `prpl-check`.
  - Verify: Place each value into a nested Port field. Identify the rejected field and accept both endpoints.

- [x] A5-32 **Guard the cross-package import path.**
  - Owner: `prpl-pkg`.
  - Verify: Import the Port alias from the schema package. Verify the consumer observes the same four outcomes.

  Record spreads check the surviving value, including fields reached through recursive records.
  See the [spread regression results](review/alpha5-delivery.md#december-16-record-spread-follow-up).

  See the [package and nested-field regression evidence](review/alpha5-delivery.md#december-16-port-fixes).

- [x] A5-33 **Guard the external data cast path.**
  - Owner: `prpl-vm / native parity fixture`.
  - Verify: Cast each JSON value into a record containing Port. Compare accepted values and rejected paths across engines.

- [x] A5-34 **Prove the signed range predicate.**
  - Owner: `formal`.
  - Verify: Connect the proof harness to the actual native integer check. Prove inclusive bounds for signed 64-bit inputs. Require a counterexample after changing an endpoint comparison.

CBMC proved the native predicate for all signed values and optional bounds.
Changing either inclusive endpoint produced a counterexample.

### Incremental native compilation and workspaces

OpenSpec 3.7 and 5.8. Use a three-package fixture with a changed dependency and an unaffected sibling.

- [x] A5-35 **Resolve the workspace lockfile from a member.**
  - Owner: `prpl-pkg`.
  - Verify: Run the frozen offline build from the root and member. Require identical resolution. Remove the root lock and require an actionable failure.
  - Evidence: [The CLI regression](../../../tests/hooks/test_candidate_cli.py) runs the payments workspace from three directories.
    Native builds, native runs, and VM runs produced the expected total. Both stale and missing locks failed.

- [x] A5-36 **Cache native compilation units.**
  - Owner: `prpl-backend-c11/src/cas_cache.rs`.
  - Verify: Compile the fixture twice. Record compiled unit IDs on each run. The unchanged second build must reuse every eligible object.

- [x] A5-37 **Invalidate changed dependencies.**
  - Owner: `prpl-backend-c11`.
  - Verify: Edit a dependency’s exported value. Check the new executable output and exact set of affected units. The unrelated sibling must remain a cache hit.

- [x] A5-38 **Separate incompatible cache entries.**
  - Owner: `prpl-backend-c11`.
  - Verify: Change the target, compiler identity, optimization, or tree-shaking setting individually. Require a different key whenever the change affects generated code.

- [x] A5-39 **Recover from a corrupted object.**
  - Owner: `prpl-backend-c11`.
  - Verify: Damage one cached object. Require clean recompilation of that unit and executable bytes matching a clean build.

- [x] A5-40 **Verify optimized build parity.**
  - Owner: `scripts/verify_delivery.sh`.
  - Verify: Run all four optimization and tree-shaking combinations. Compare clean versus incremental bytes, stdout, exit status, and a known runtime fault within each combination.

The [workspace regression](../../../scripts/verify_native_units.py) built six native objects and reused all six from the member directory.
Changing the risk function rebuilt only its object. Damaging the ledger object rebuilt only that object.
The repaired executable matched a fresh build byte for byte.
GCC and Zig used separate keys. The AArch64 output contained no host objects.
All four optimization settings preserved clean output, executable bytes, and the division fault.

- [x] A5-41 **Measure one-edit native rebuild time.**
  - Owner: `benchmarks`.
  - Verify: On this machine, record cold and edited builds for alpha.4 and the candidate. Keep every sample. Require a median at most 150 ms for the specified edit.

The [ten paired rounds](review/native-builds.csv) used the pinned alpha.4 Linux archive and a local optimized CLI.
All compiled results matched an independent calculation. The candidate reduced median cold time by 5.90%.
The median edit took 83.52 ms, down 79.02%. Final archive measurements remain part of A5-72.

### Executable docs, plain English, and website components

Use `docs/readme_doc_test.prpl`, `docs/books_doc_test.prpl`, `scripts/build_pages.py` and `web/test_portal.mjs`. Follow the existing documentation visual guide.

- [x] A5-42 **Generate the local first-project instructions.**
  - Owner: `README generator`.
  - Verify: Create a project in an empty directory. Generate commands and output from its own source and test. A repository-only example path must fail this check.

- [x] A5-43 **Replay the release installer quickstart.**
  - Owner: `packaging`.
  - Verify: Install the archive into an empty prefix. With no checkout present, follow the rendered guide literally. Require the documented greeting and passing starter test.

- [x] A5-44 **Expose the first project on the homepage.**
  - Owner: `scripts/build_pages.py`.
  - Verify: Follow the local quickstart link from the homepage in a fresh browser. Require the intended section, command, and expected output on screen.

- [x] A5-45 **Generate the typed CSV lesson from execution.**
  - Owner: `documentation generator`.
  - Verify: Use the shared CSV fixture to generate the example, accepted output, and invalid-field message. Changing the fixture must produce a documentation diff.

- [x] A5-46 **Generate a spelling guide from fixtures.**
  - Owner: `documentation generator`.
  - Verify: Render configuration, an actual W010, a correction, and its clean result from the spelling fixtures. Fail on stale snippets or messages.

- [x] A5-47 **Generate the incremental workspace guide.**
  - Owner: `documentation generator`.
  - Verify: Generate the root and member commands from the three-package fixture. Show a changed unit and an unaffected cache hit from an actual build.

- [x] A5-48 **Run every language-book IDE link.**
  - Owner: `web/e2e_playwright.mjs`.
  - Verify: Open each of the eleven chapter links in a clean browser context. Verify the expected project, fixtures, and output for every chapter.
  - Local evidence: `web/book_journeys.mjs` passed all eleven chapters through both the portal and IDE book buttons.

- [x] A5-49 **Fail documentation generation on missing tests.**
  - Owner: `prpl-test`.
  - Verify: Remove the required lesson test in a disposable copy. The generator must fail and identify it. Restoring it must reproduce the checked-in page.
  - Local evidence: `tests/hooks/test_language_book.py` removed each required target. Restoring all fifteen reproduced every page.

- [x] A5-50 **Check sentence length throughout published text.**
  - Owner: `scripts/check_docs_standards.py`.
  - Verify: Enumerate all published docs and first-party website and IDE prose. Include lists, cells, captions, and revealed help. A 20-word sentence passes. A 21-word sentence fails with its location.

The checker reads 48 Markdown files, 50 pages, IDE help, and text from 17 first-party scripts.
The boundary tests cover captions, hidden help, table cells, and interpolated browser messages.

- [x] A5-51 **Rewrite unclear public instructions.**
  - Owner: `docs and site copy`.
  - Verify: Track findings by page and instruction. Fix undefined terms, unsupported claims, and missing prerequisites. Require a reviewed page inventory and zero outstanding findings.
  - Evidence: `tooling/standards/reviewed_pages.csv` tracks 51 pages and their instruction reviews. No open rows remain.
  - The staged and delivery checks reject changed or missing pages. The 49 Markdown documents passed Vale.

- [x] A5-52 **Build one reusable runnable-lesson component.**
  - Owner: `scripts/pages_assets`.
  - Verify: Use the same component in the quickstart and CSV lesson. Require independent input, Run, output, and Reset state for two instances.

- [x] A5-53 **Expose editable validation feedback in the lesson.**
  - Owner: `scripts/pages_assets`.
  - Verify: Edit the CSV count to invalid text. Show its field error. Restore 42 and clear the error. Reset must restore the original fixture.

- [x] A5-54 **Verify component keyboard operation.**
  - Owner: `web/test_portal.mjs`.
  - Verify: Use only the keyboard to edit, run, and reset. Require visible focus, reachable output, and a working return path.

- [x] A5-55 **Verify component layout and visual states.**
  - Owner: `web/test_portal.mjs`.
  - Verify: Capture ready, error, and recovery states at 320, 390, and 1440 pixels. Check overflow, shared guide styles, and reduced motion.

- [x] A5-56 **Verify the deployed lesson security policy.**
  - Owner: `web/test_portal.mjs`.
  - Verify: Serve the built site with its shipping CSP. Run both lessons. Require working controls and zero CSP violations without adding unsafe script permissions.

The first-project check passed in an empty directory. The regenerated README passed both E2E documentation tests.
The homepage test followed the rendered quickstart link and found the starter command and greeting.
Chromium checked 45 pages at both zoom settings and three widths. It reported zero layout failures.
The rendered installer and starter commands passed with the published alpha.4 Linux archive in a temporary home.
The clean alpha.5 archive from `29ecc6c` passed the rendered installer, starter, native LSP, and browser autocomplete test.

### Release gates, performance, and cleanup

Use the existing local hooks and release script. All release and reproducibility checks remain mandatory. Use disposable remotes for release failure tests.

- [x] A5-57 **Pin alpha.4 as the compatibility baseline.**
  - Owner: `scripts/verify_compatibility.py`.
  - Verify: Verify the public alpha.4 tag, commit, and archive digest. Reject a substituted archive before starting the candidate comparison.

The remote tag resolves to `936021d320ad6146f388cb69b84dc68e8767cc4c`.
The verified Linux archive starts with SHA-256 `420e9596`. The substituted archive test stopped before extraction.

- [x] A5-58 **Gate the editor and docs journeys.**
  - Owner: `scripts/verify_delivery.sh`.
  - Verify: Require a passing result per named CLI, native LSP, desktop, browser, container, and docs journey. A failed or missing result must stop delivery.

- [x] A5-59 **Gate the checker’s normal regression tests.**
  - Owner: `crates/prpl-check/tests`.
  - Verify: Run named unit and integration cases for row indexing, destructuring, and aliases. Assert the exact inferred types and error spans. Fail on zero selected tests.

- [x] A5-60 **Enforce the existing coverage floors.**
  - Owner: `scripts/verify_core_coverage.sh`.
  - Verify: Require each core crate to reach 85 percent line coverage and 80 percent branch coverage. Reject a missing crate or counter report.

The local coverage receipt is `target/delivery/coverage.ni93h1ur.json`.
Line and branch coverage reached 92.64% and 83.93% for syntax.
The checker reached 94.01% and 84.62%. PIR reached 95.44% and 83.23%.
All 167 conformance cases and 127 VM/C11 comparisons passed.
The hook tests rejected every missing crate and counter, either threshold violation, and an empty branch count.
Four named checker tests passed separately. Selecting a missing test stopped nextest with exit code 4.
Six typed CSV tests passed, including repeated fields and exact name spans after an emoji.
Native and WASM editors returned matching UTF-16 ranges for both missing fields.

- [x] A5-61 **Enforce mutation coverage of the reported failures.**
  - Owner: `mutation tests`.
  - Verify: Seed incorrect row typing, stale completion, dropped W010, and stale browser diagnostics individually. Require each designated regression test to detect its seeded change.

All four reviewed mutants failed their named checks. Restoring each implementation recovered the passing checker and browser journeys.
The indexed-row test now checks the inferred record directly. Another checker previously masked the lost type.

- [x] A5-62 **Gate the range proof on the candidate.**
  - Owner: `scripts/verify_deep.sh`.
  - Verify: Run the range proof against candidate source. Missing proof output, a counterexample, or an unknown solver result must stop release.

The runtime gate runs the candidate proof during pre-push and deep release verification.
The gate test rejected missing results, unknown results, failed properties and solver errors.

- [ ] A5-63 **Record release time and disk usage by stage.**
  - Owner: `release.sh`.
  - Verify: Write elapsed time and build-directory bytes for each stage, including failure. Compare the candidate with a measured full run on this machine.

- [x] A5-64 **Bind reusable verification results to their inputs.**
  - Owner: `release verification`.
  - Verify: Record source tree, toolchain, policy, gate inputs, and artifact digests. Change each input separately. Every changed or incomplete record must be rejected.

- [x] A5-65 **Remove duplicate eligible release work.**
  - Owner: `release.sh and pre-push hook`.
  - Verify: Run hooks normally and reuse only validated results for identical work. Count actual executions. Preserve both independent builds and required repeat benchmarks.

The [site gate tests](../../../tests/hooks/test_site_verification.py) count one build for two consumers.
They reject source, tool, policy, index, artifact, or receipt changes.
The delivery run checked 49 documents and 20 IDE projects against the same site.
The live IDE checked its installed compiler digest before all 25 browser checks.
Full releases run the workspace test suite in the deep gate. Pages-only releases retain their source gate.

- [x] A5-66 **Isolate temporary directories per release.**
  - Owner: `scripts/package_release.sh`.
  - Verify: Run two preparations with separate temporary roots. Verify each owns its build directories and cannot overwrite the other run’s files.

- [x] A5-67 **Clean up after a successful release.**
  - Owner: `release.sh`.
  - Verify: Finish a disposable release. Assert that its temporary paths, containers, images, and volumes are gone. Verify the archives and evidence still exist.

- [x] A5-68 **Clean up after a failed release.**
  - Owner: `release.sh`.
  - Verify: Inject failure after packaging. Require a nonzero exit, retained failure evidence, and removal of every temporary resource owned by this run.

- [x] A5-69 **Clean up after an interrupted release.**
  - Owner: `release.sh`.
  - Verify: Send SIGTERM during a staged build. Confirm child processes exit and owned resources disappear. Preserve the interruption record.

- [x] A5-70 **Protect shared resources during cleanup.**
  - Owner: `scripts/clean.sh`.
  - Verify: Place unrelated files, containers, images, and volumes beside owned resources. Verify their hashes or identities survive every cleanup path.

The three disposable runs in `tests/hooks/test_release_scope.py` returned 0, 17, and 143.
Each retained its archive and cleanup record. Each removed its temporary directory, container, volume, and image.
The interruption test checked child exit. Each run checked neighboring file bytes and Docker resource identities.

- [x] A5-71 **Resume publication after a partial release.**
  - Owner: `release.sh`.
  - Verify: Interrupt a disposable release after the source push. Retry the same commit, verify all asset digests, and reject any conflicting tag or asset.

- [x] A5-79 Forward the release worker count to Cargo. Isolate parallel build products and reject invalid counts.
  - Verify two concurrent workers compile separate mutations. Confirm each test links its changed library.
- [x] A5-80 Avoid repeating identical Rust mutation inputs during one local rehearsal.
  - Verify identical scopes run once. Changed scopes require fresh testing. Missing evidence must never authorize reuse.
  - Keep actual push hooks independent and rerun them for every push.

- [x] A5-81 Enforce one 1,800-second deadline from execution through publication and cleanup. Test interruption and blocked downstream actions.
- [ ] A5-82 Reuse byte-identical verification across stages. Test invalidation for tools, source, settings, policy, artifacts and incomplete results.
  - Prepare the content-tagged Docker image separately. Reject a changed digest and verify warm lookup under 15 seconds.
  - Preserve the cached image through cleanup. Test a missing image, altered receipt and recovery.
  - Prepare read-only vendored Z3 separately. Reject modified bytes and launch two fresh concurrent builds.
  - Verify identical SHA-256 values. Compare stage two against 826.238 seconds and require at least 40 percent improvement.
  - Prequalify every Rust mutation for the exact clean commit. Reject missing, altered, incomplete and foreign results.
  - Verify the authenticated result in seconds before rehearsal. Keep publication disabled.

On `97f07db`, the warm image check took 0.05 seconds.
Stage two took 121.095 seconds, down 85.34 percent. Both fresh compilers matched byte for byte.
Rust qualification stopped after 1,497 outcomes. Seven mutations survived, so no receipt was issued.
New tests cover opaque arguments, malformed checkpoint digests, freestanding calls and local or exported functions.
The focused replay caught all seven mutations and the related export mutation. Full qualification remains open.

- [x] A5-83 Remove only owned build and container resources. Check neighbors and preserve failure evidence after cancellation.
- [ ] A5-84 Demonstrate the complete delivery within 30 minutes on this host. Report measured stage times and execution counts.
  - No reduced test selection, skipped hooks, weaker thresholds or extrapolated acceptance. Publication requires explicit authorization.

- [x] A5-85 Require explicit user permission before creating any linked worktree. Reject publication before pushing without permission.
  - Verify both publication entry points reject missing permission. Check local main is the only checkout.

- [x] A5-86 Keep incremental Rust compilation private to each mutation worker. Verify reuse and reject cross-worker artifacts.
- [x] A5-87 Prioritize fast tests before expensive integration tests. Compare test inventories and exercise a late failure.
- [x] A5-88 Bound nested compilation and test concurrency by available CPUs. Verify parallel overlap and single-CPU behavior.
- [x] A5-89 Benchmark identical Rust mutations before and after tuning. Compare outcomes, baseline tests and the complete release inventory.
  - Report wall time, worker build time and test time. Keep partial measurements separate from full qualification.

The first comparison on `105eb51` took 319.71 seconds before tuning and 288.08 seconds afterwards.
Both runners passed 218 baseline tests. They caught the same 67 mutations and rejected 41 during compilation.
Worker test time increased from 310.39 to 339.84 seconds. The broad catalog rule delayed a fast permission check.
Require the permission check before ordinary integration tests. Run expensive catalog generation later and verify that failures still block delivery.

The [worker tests](../../../tests/hooks/test_mutation_scheduling.py) checked private cold and warm builds, CPU limits, ordering and late failure recovery.
The [pipeline tests](../../../tests/hooks/test_pipeline.py) observed concurrent isolated workers and rejected changed policies.
The [comparison](../../../scripts/measure_mutations.py) checked all 4,590 inventory entries. It timed 108 checker and CLI mutations.
On `f2517e7`, the permission check moved from position 212 to 22. All 218 baseline test identities matched.
The baseline took about 96 seconds instead of 90. No tests were skipped.
Both runners caught the same 67 mutations. The other 41 failed compilation. None survived or timed out.
Worker compilation fell from 546.74 to 371.12 seconds. Worker testing fell from 310.39 to 37.37 seconds.
Elapsed time fell from 319.71 to 201.87 seconds, including the baseline. This saved 36.86 percent.
Local evidence: `target/delivery/mutation-speed-q5u9yegi/corrected-comparison.json`. This comparison grants no qualification receipt.

- [x] A5-90 Learn detector names from previous mutation logs. Treat them only as scheduling hints.
- [x] A5-91 Build the predicted Rust test target first. Require a fresh failing test before stopping early.
- [x] A5-92 Run the ordinary suite when predictions pass, disappear, fail compilation or produce no matching failure.
- [x] A5-93 Keep the baseline complete. Test missing history, malicious input, late detection and surviving mutations.
- [x] A5-94 Measure real C11 outliers and compare individual classifications, baseline identities and elapsed times.
- [x] A5-95 Describe slow mutations by source, build time, test time and detecting test. Keep slow cases in the denominator.
- [x] A5-96 Compare representative workloads across the compiler, VM, editor, packages and security before full qualification.
- [x] A5-97 Evaluate isolated native object reuse against cold compilation, tampering, tool changes and sanitizer boundaries.
- [x] A5-98 Preserve Cargo jobserver pipes for predicted targets. Reject jobserver connection failures in worker tests.

The first mixed benchmark found jobserver warnings in predicted test processes. The launcher closed inherited file descriptors.
The benchmark stopped before completion. The corrected run kept the completed reference measurement.

The [scheduler tests](../../../tests/hooks/test_mutation_history.py) checked late detection, surviving mutations, invalid hints and fallback.
The [mixed benchmark](../../../scripts/measure_mutations.py) compared `1545ffd` and `43c1925` across 14 packages.
Use `--outliers` with the original campaign's `mutants.out` directory. The runner reports slow cases in `outliers.json`.
Both runs passed the same 521 baseline tests with zero skips. They classified 100 mutations identically.
Tests caught 90 mutations. Ten failed compilation. No mutation survived or timed out.
The corrected run confirmed 78 predicted failures without jobserver warnings. Both inventories contained the same 4,590 entries.
Elapsed time fell from 623.49 to 439.28 seconds. Baseline time rose from 165.08 to 244.20 seconds.
The 43 original outliers consumed 989.92 worker seconds before tuning and 188.02 afterwards.
Both baselines checked cache bypass, corruption, compiler replacement, sanitizer separation and recovery.
Keep generated native code uncached during qualification under the [project standard](../../../.agents/skills/prpl-standards/SKILL.md).
The scheduler avoids unrelated builds without restoring a previous native executable or verdict.
Local comparison evidence lives in `target/delivery/mutation-speed-6jfu7vy5/corrected-comparison.json`.
The benchmark does not qualify the full campaign or establish the release deadline.

The [pipeline tests](../../../tests/hooks/test_pipeline.py) observed overlapping Rust tests in two separate build directories.
All twelve mutations were caught. The first scope took 2.31 seconds. The identical second scope took 0.13 seconds.
Deleting the report forced another run. A narrower diff ran its single mutation separately.
The receipt test rejected a missing mutation gate. Both publication commands refused missing worktree permission.
The [cleanup tests](../../../tests/hooks/test_release_scope.py) preserved neighboring containers, images, volumes and files after interruption.
The supervisor reserves cleanup time and limits container commands to the remaining budget.
The deadline test blocked the next action. The exhausted budget test blocked further container commands.
The C11 baseline passed all 100 tests. Both runs caught the same change to `validate_app_name`.
Immediate cancellation reduced its test phase from 45.39 seconds to 5.25 seconds.
The site gate now checks the domain and seven publication files before sealing its result.
The Pages dry run verified 356 files, 52 Markdown documents and 20 IDE projects.
Changes to the environment, tools, source, index, rules or site invalidate the check.
The local rehearsal compares these inputs before reusing the completed stage.
These measurements cover the fixtures and one compiler mutation. Full delivery timing and qualification remain open.

- [ ] A5-72 **Qualify the complete alpha.5 candidate.**
  - Owner: `scripts/verify_release.sh`.
  - Verify: Run the full local release rehearsal against one clean SHA. Require normal tests, compatibility, formal, security, mutations, browser, and performance gates. Archive their results.

### Compiler integrity for alpha.5

- [x] A5-73 Ignore workspace compiler settings in VS Code. Verify a conflicting setting with the installed extension.
- [x] A5-74 Reject project-local native drivers. Rebuild the same program with an installed driver and check its output.
- [x] A5-75 Reject compiler overrides at each release entry point. Check rejection before starting the build.
- [x] A5-76 Verify the packaged compiler against an independent digest. Reject different bytes and accept the restored member.
- [x] A5-77 Generate the security reference from all passing compiler integrity cases. Check the generated site for drift.
The archive test on `29ecc6c` rejected changed WASM, builder, revision, inventory, and compiler identity.
The original archive passed verification after restoration. Final rehearsal remains open.

- [ ] A5-78 Qualify these controls on the clean alpha.5 release archive. Run the normal release rehearsal before publication.

The [security suite](../../../tests/security/run_stride_suite.py) passed all 20 cases with the locally built release compiler.
The [extension test](../../../editors/vscode-prpl/tests/extension-host.cjs) completed the LSP and debugger handshakes with a conflicting workspace setting.
The [archive test](../../../tests/security/test_release_assets.py) rejected replacement bytes with refreshed checksums, provenance, and SBOM.
The two local compiler builds matched `e1ad49af3200e035e59e78f7147d9e85228e00898b1edd7f8734f45610e7630a`.
Site regeneration passed drift and link checks. Packaging stopped because `site/ide` differed from the current commit.
The manifest still identifies alpha.4. Final alpha.5 coverage, mutation, formal, and release results remain open.

### Restore archived ownership checks for alpha.5

Archiving task 25.1 left ownership rules without a mandatory skill or source gate.
Alpha.5 publication requires a clean ownership audit alongside the existing quality gates.

- [x] OWN-01 Restore ownership guidance in the coding guide and repository skill. Validate the skill metadata.
- [x] OWN-02 Exercise the real commit hook with a bad index and corrected working file. Stage the correction and retry.
- [x] OWN-03 Check the compiled signed predicate with CBMC. Require separate counterexamples for both syntax-tree mutations.
- [x] OWN-04 Route every reported Rust diagnostic through its owner. Compare its code, line, wording, and suggested correction.
- [x] OWN-05 Check the extracted native runtime and generated C diagnostics against the catalog. Replay VM and C conformance.
- [x] OWN-06 Verify spelling defaults with missing, partial and explicit package settings. Check the CLI and editor consumers.
- [x] OWN-07 Verify the packaged browser, extension, Python API and worker resolve their owned messages and settings.
- [x] OWN-08 Run the full ownership scan from release preflight. Require zero findings without exemptions for earlier releases.
- [ ] OWN-09 Verify formatting, fresh coverage, mutation scores, and formal results against the same candidate revision.

The local hook fixture rejected the staged literal and accepted its correction.
The CBMC harness proved the signed predicate and refuted both strict endpoint mutations.
The workspace suite passed 415 tests after restoring its normal cache settings.
The initial workspace run used a cache override incompatible with the package hydration fixture.
The initial ownership audit found 374 locations. The release rehearsal stopped at the ownership gate.

Commit `ab30a96` passed all 422 workspace tests and all 167 frozen conformance cases.
The VM and C backend completed all 127 comparisons.
Release preflight reported zero ownership findings and protected the existing alpha.4 tag.
The hook suite exercised rejected commits and release preflight without an active change directory.

The alpha.4 comparison covered 167 source files, including 76 with diagnostics.
Output and exit status matched byte-for-byte on 166 files.
The remaining file retained one original E005 message and removed a duplicate for the same field access.
Tests also check distinct field occurrences, package spelling defaults, IDE recovery, and a real REPL subprocess.

The browser suite passed all ten journeys. Browser mutation testing scored 90.69 percent.
All nine mutations of the new browser message catalog were caught.
CBMC proved signed range membership and rejected both strict endpoint variants.
Alive2 checked eleven refinements and two negative controls. Quint checked three specifications to eight steps.

Fresh coverage initially failed in the diagnostic and configuration crates.
Tests now cover missing input, embedded memory profiles, version conflicts, changelog errors, and spelling exclusions.
Both owners passed their original thresholds after these tests were added.

A further source audit found returned Rust errors outside the catalog.
The expanded rule covers direct errors, I/O errors, optional values, and error mapping closures.
It checks argument syntax so data separators do not count as messages.
The mutation run at `ab30a96` was interrupted after that discovery.
OWN-09 remains open until the complete Rust mutation gate passes on the corrected sources.

Implementation commit `318812d` moved 250 returned errors from 33 files into the Rust diagnostic catalog.
The full scan and release preflight reported zero findings across 18 ownership rules.
Both workspace runs passed 422 tests. The first reported two open output handles.
The four-thread replay reported none. Both runs included the WASI and browser conformance test.
All 167 frozen cases passed. The VM and C backend completed all 127 comparisons.
Gitleaks scanned 104 commits without findings. All 16 security regression cases passed.

The five core crates met the existing 85 percent line and 80 percent branch minimums.
The diagnostic crate reached 85.49 percent line coverage and 100 percent branch coverage.
The configuration crate reached 97.86 percent line coverage and 93.33 percent branch coverage.
The local coverage receipt is `target/delivery/coverage.x6N3Cbnt.json`.
The isolated Rust mutation campaign covers 1,638 candidates since the published alpha.4 tag.
Its local report directory is `target/delivery/ownership-rust-318812dc03a1/mutants.out/`.

The deep release gate previously skipped formal checks when verifier files were missing.
Push and release now call the same formal verification script.
Tests remove each verifier, restore a failing verifier, then restore a successful verifier.
The deep gate also requires its hook, runtime, browser target, and integration checks.

### Factory ownership and executable reference

- [x] FAC-01 Generate a starter manifest with the TOML serializer. Round-trip quoted names through `prpl init`.
- [x] FAC-02 Render changelogs in the release configuration module. Test existing content, a new file, and a repeated write.
- [x] FAC-03 Share integer radix recognition between the lexer, expression parser, and bound parser. Test each notation and signed overflow.
- [ ] FAC-04 Derive diagnostic identifiers and reference entries from one catalog. Compare rendered diagnostics against the previous release.
- [x] FAC-05 Reject duplicated compiler diagnostic identifiers and consumer-owned changelog text in the source ownership check.
- [x] FAC-06 Measure first-party function complexity in compiler, runtime, editors, tests, and delivery tools. Record each failing function.
- [x] FAC-07 Refactor each function over the limit. Recheck its consumers, boundary cases, and measured complexity.
  - Evidence: [source counts](review/complexity.md) and [consumer regressions](review/alpha5-delivery.md#december-16-port-fixes).
- [x] FAC-08 Generate the design pattern guide using package metadata. Compare actual native and VM results for every example.
- [x] FAC-09 Publish the exact example and result for binary and hexadecimal bounds from an executable language book test.
- [x] FAC-10 Generate a STRIDE test index from the security runner. Reject empty categories, missing cases, and documentation drift.
- [x] FAC-11 Trace syntax, compiler, formatter, and optimization features to specific unit, integration, and end-to-end cases.
- [x] FAC-12 Link each documented guarantee to its verification command. Identify checked properties and bounds for formal claims.
- [x] FAC-13 Inventory configuration and environment readers across first-party languages. Test resource ownership and each runtime consumer.
  - The staged and delivery checks compare source access counts in `tooling/standards/readers.csv`.
  - Three CLI regressions reproduced startup logging, trace validation, and sandbox isolation failures before the fix.
  - Both engines passed startup and trace checks. The sandbox ignored both host trace settings.
  - Eight ownership tests, six service and worker tests, IDE hardening, and 32 package tests passed locally.
- [x] FAC-14 Build the manuals and browser bundle from the revised compiler. Replay documented examples and compare published content locally.
  - Regenerated 21 book outputs and four starter outputs in isolation. All compared equal.
  - Checked 20 IDE projects, 52 Markdown documents, 53 rendered pages, and 356 site assets.
  - Replayed 49 browser and WASI cases. Chromium executed 39 freestanding binaries. Ten hosted calls failed as required.
  - The embedded catalog caught unavailable library functions in log parsing. Reusing the runtime whitespace helper restored all seven catalog tests.
- [ ] FAC-15 Run security, coverage, mutation, and formal verification on the resulting candidate. Keep every failure visible.
- [x] FAC-16 Generate both README files in one test run using the starter factory, documented cases, and observed output.
- [x] FAC-17 Reject an empty or failing README suite before writing. Detect drift and verify recovery for both generated files.
- [x] FAC-18 Replay README commands with the candidate CLI in an empty directory. Compare outputs and source files.
- [x] FAC-19 Reject literal VM fault codes. Test a literal code and recovery with a catalog code.
- [x] FAC-20 Reject literal VM validation messages. Test a formatted message and its factory replacement.
- [x] FAC-21 Reject literal messages inside VM error values. Test qualified constructors and reordered fields.
- [x] FAC-22 Reject literal messages passed to the C typed-file error helper. Replay typed-file failures on both engines.
- [x] FAC-23 Restrict local preview files to documented host and port settings. Prevent compiler and Compose overrides.
  - Verify both launchers reject unrelated settings and preserve explicit overrides. Exercise the check from the compiler integrity suite.
  - The preview test failed before the fix. Both launchers now preserve file, shell, and command precedence.
  - The STRIDE suite and all 25 container IDE steps passed. Compose removed the test containers, images, and network.

The mutation run on `318812d` passed its baseline. It was interrupted when the compiler sources changed again.

#### Local verification and outstanding work

FAC-06 records each failing function in [the complexity inventory](review/complexity.md).
The first scan found 233 violations. The hooks reject staged increases and the release gate rejects every remaining violation.
The inventory includes vendored libyaml. Its entries remain visible.

FAC-01 through FAC-03 have factory tests and CLI or backend coverage.
The starter test now calls the same greeting implementation as the generated program.
Changing that implementation makes its test fail. Restoring it makes the test pass.
Initialization also checks conflicting files before writing and refuses symlink destinations.

FAC-04 reproduced the published alpha.4 diagnostic catalog byte-for-byte in Markdown and JSON.
The catalogs matched across 4,643 and 8,208 bytes, respectively.
The native emitter also uses identifiers from the Rust diagnostic catalog.
The local CLI matched the verified alpha.4 archive for all 59 individual lookups and both catalog formats.
`tests/hooks/test_delivery.py` rejected a changed lookup with unchanged catalogs and verified recovery.
The compatibility gate records a digest for every lookup. Keep FAC-04 open until the final candidate repeats this comparison.

FAC-08 checked all 23 design pattern programs on the VM and native backend.
The generator also ran their package assertions.
FAC-09 generated the numeric example from the language book and verified its output.
FAC-10 ran all 16 threat-model cases and checked the generated index.

FAC-11 now generates a case index after all 167 frozen cases pass.
The index includes each rule, input, command, exit code, and applicable backend comparison.
Of 127 comparisons, 116 matched exactly.
Eight checked fault formatting, two checked scheduler traces, and one checked telemetry.
The [feature index](../../../docs/dev/feature-tests.md) links four feature groups to twelve passing tests.
`scripts/verify_feature_cases.py` executes each named case before generating or comparing the page.
The delivery hook rejected missing tiers, missing features, skipped cases, and incorrect test names in focused tests.

FAC-12 now generates the concurrency reference after Apalache checks all three models at depth eight.
The SMT suite passed 16 checks, including ten strict proof certificates.
Alive2 passed eleven positive checks and two negative controls. Eight dual-solver checks passed.
The [formal reference](../../../docs/dev/formal-checks.md) maps solver inputs, transformation names, and runtime loop limits to commands.
The stricter verifier passed 16 SMT checks with ten certificates, eleven Alive2 rewrites, two counterexamples, and eight dual-solver queries.
`tests/hooks/test_proof_results.py` checks missing harnesses, changed bounds, false counterexamples, incomplete rewrites, solver exits, and recovery.

A workspace replay passed 429 tests after the stale generated README was rebuilt.
The Docker IDE passed 25 browser checks, including typed CSV completions.
The cluster suite returned a disconnected node once. A direct three-item stage then returned 14.
The repeated three-node run passed, including checkpoint recovery and a final sum of 140.
The initial disconnect remains unexplained. Release qualification and Rust mutation testing remain open.

### Alpha.5 editor and reference regressions

- [x] A5-99 Resolve nested fields inside functions from preceding module bindings. Check parameter shadowing and incomplete edits.
- [x] A5-100 Resolve sibling declarations in native and browser completion and hover. Test changes, recovery, and package isolation.
- [x] A5-101 Include package siblings in native and browser AST metadata. Preserve active binding offsets and exclude tests.
- [x] A5-102 Follow sibling calls in both shake reports. Prove an unused sibling gets removed and a referenced sibling stays.
- [x] A5-103 Link runnable lessons, types, syntax, builtin examples and machine references from the documentation entry point. Test the links.
- [x] A5-104 Compile a function reading an earlier module record in C11. Compare its output with the VM and check parameter shadowing.

The package field tests cover disk discovery, unsaved edits, diagnostics and recovery.
The native and WASM protocol tests compare sibling AST bindings and reachability.
The browser test edits the generated starter and checks the builtin links against the reference.
The module binding tests run the same record programs through C11 and the VM.
These checks cover sibling files in one package. They do not establish transitive dependency support.
Release qualification remains open.

### Alpha.5 local workspace linking

- [x] A5-105 Fix the Payments workspace returning a null settlement in WASM. Compare both shaking modes with the CLI.
- [x] A5-106 Resolve declared workspace path imports for AST and shake. Check transitive calls and exclude unrelated packages.
- [x] A5-107 Complete exported members and typed return fields in workspace imports. Check virtual edits, private symbols and isolation.

The Payments browser test opens the documented example and checks net=124737.
The protocol test compares the native and WASM AST and shake reports.
The snapshot tests reject private calls, import cycles and import-time statements.
This resolver handles declared path dependencies among direct workspace members.
It does not fetch remote dependencies or resolve registry versions.

### Alpha.5 rehearsal reuse

- [x] A5-108 Authenticate the retained distribution only after all eleven checks, seven orchestration stages and cleanup succeed within budget.
- [x] A5-109 Validate the source, compiler, host tools, environment, policy, reports and asset bytes before reusing a rehearsal.
- [x] A5-110 Reject changed or incomplete evidence. Preserve publication authorization, preflight, push hooks, provenance and checksum verification.

Five isolated distribution tests cover the authentication and invalidation rules.
The tests substitute a verifier for the archive contents. A5-72 and A5-84 still require a real release rehearsal.

### Alpha.5 package symbol visibility

- [x] A5-111 Complete unopened sibling declarations and navigate to their exact names. Exclude unrelated packages and tests.
- [x] A5-112 Suggest destructured bindings. Exclude later declarations and parameters from other functions.
- [x] A5-113 Compare native and WASM editor replies before and after a sibling buffer changes.
- [x] A5-114 Test F12 in Monaco. Open the sibling file and move the cursor to its declaration.
- [x] A5-115 Limit rename edits to open package sources. Preserve comments, quoted text and UTF-16 positions.

The protocol test first failed on an unopened function. The browser test then timed out on F12.
Both now pass with the rebuilt WASM editor. VS Code checks an unopened definition and an edited sibling type.
Rename uses identifier tokens in open files. It cannot yet distinguish homonyms in different lexical scopes.

### Alpha.5 coverage build

- [x] A5-116 Reuse verified, read-only vendored Z3 for coverage. Rebuild all Rust instrumentation in empty directories.
- [x] A5-117 Reject invalid Z3 before Cargo starts. Check its digest again after testing and preserve isolation on failure.

The coverage isolation test rejects an invalid archive before Cargo starts.
It checks the static link options and cleanup after a failed build.
The five per-crate coverage thresholds remain unchanged. OWN-09 requires a fresh measurement.

### Alpha.5 mutation time limit

- [x] A5-118 Stop push and release mutation workers within 1,200 seconds. Include inventory, baseline, builds, tests and report checks.
- [x] A5-119 Bind elapsed time and the limit to signed results. Reject missing, invalid, partial and late evidence.
- [x] A5-120 Give the single multi-package baseline build the host CPU budget. Keep concurrent workers within their allocated slots.
- [ ] A5-121 Demonstrate full qualification within 1,200 seconds on this host. Compare inventory and outcomes without dropping tests.

A timeout fails qualification. The separate 1,800-second delivery budget remains unchanged.

[Qualification tests](../../../tests/hooks/test_qualification.py) cover stalled inventory, worker shutdown, private build cleanup and authenticated timing.
[Scheduling tests](../../../tests/hooks/test_mutation_scheduling.py) build both baseline packages and check the per-worker CPU limits.
These fixtures do not establish full campaign speed. A5-121 requires the complete release inventory on a clean revision.

### Alpha.5 mutation compilation work

- [x] A5-122 Learn test target names from fresh failures inside this campaign. Never reuse an earlier verdict.
- [x] A5-123 Build a matching integration target first. Retry the original package on an inconclusive result.
- [x] A5-124 Compare both drivers on identical changed runtime diagnostics. Match all baseline names, mutation names and classifications.
- [x] A5-125 Compile predicted targets with Cargo directly. Run fresh nextest checks and retain full fallback.

Run `python3 -B scripts/measure_mutations.py --runtime` from the clean candidate to compare against `7a3c075`.
The first comparison caught the same 45 changes. Both baselines passed the same 20 tests without skips.
Elapsed time fell from 29.89 to 28.24 seconds. A discarded metadata experiment took 32.99 seconds.
The regression switches from an unrelated target to the correct detector. Another regression preserves ten surviving mutations.
These measurements cover runtime diagnostics only. A5-121 remains open until the entire inventory passes within 1,200 seconds.

- [x] A5-126 Isolate temporary packages from the checkout's ignore rules. Preserve ignore checks inside each package repository.
- [x] A5-127 Allocate the available test threads to the sole multi-package baseline. Keep per-worker limits for mutations.

At `378b1e1`, test 352 of 653 failed before any mutation ran.
The checkout ignored the temporary package under `target/`. The CLI correctly refused to publish its ignored file.

At `2fff517`, all 653 baseline tests passed without skips. The campaign stopped at the deadline with exit 124.
It classified 1,526 of 4,762 mutations. Tests caught 1,292, two survived, and 232 could not compile.
The remaining 3,236 have no verdict. No qualification receipt was issued. A5-121 remains open.
Evidence lives in `target/qualification/rust-mutations/2fff517e23eb824f7910b57479ffa9d2b6257e09/campaign-3acklhda/mutants.out`.

- [x] A5-128 Catch missing destructured module bindings. Check storage, shadowing and output on C11 and the VM.
- [x] A5-129 Catch missing soundness checks for exports. Test opaque and concrete arguments in both visibility modes.
- [x] A5-130 Replay both surviving mutations by name and require fresh failures.
- [x] A5-131 Exercise native and cross-target CLI output failures, successful recovery and actual executable output before expensive package tests.
- [x] A5-132 Check the architecture of cross-target ELF output on this x86-64 host. Reject a host binary bearing a cross-target name.

The focused replay passed 200 baseline tests without skips and caught all six mutations in the selected statements.
Both original survivors failed their new tests. See `target/delivery/mutation-recovery-sc9p2par/mutants.out`.
A CLI diagnostic filter also selected unrelated field deletions. The run was interrupted after the requested cases.
Its CLI-only misses cannot establish package-wide survival. The replacement probe listed the exact lines before execution.
All four CLI option tests passed. They caught nine native build mutations in 59 seconds, including the dropped target.
See `target/delivery/cli-build-replay.NABh0SGT/mutants.out`. Neither focused report qualifies a release.

### Alpha.5 package scheduling

- [x] A5-133 Assign each changed package to one isolated worker. Bound total concurrency by available CPUs.
- [x] A5-134 Validate every worker's baseline, mutation names and outcomes. Reject missing, duplicated or changed evidence.
- [x] A5-135 Compare four compiler packages on identical sources, test names, mutation names and classifications.
- [x] A5-136 Check starter package names for spaces, hyphens, missing names and invalid UTF-8. Remove unreachable checks.

The original four-package sample found five survivors in `prpl-config/src/starter.rs`.
Two replaced the result. Three changed redundant checks after the path API had already excluded empty and current-directory components.

Both drivers ran the same corrected sources. All 152 baseline test names and 43 mutation classifications matched.
Tests caught 19 mutations. Rust rejected 24 during compilation. The previous queue took 64.01 seconds.
Package workers took 36.92 seconds. See `target/delivery/package-workers-ivgzp5iw/comparison.json`.
Run `python3 -B scripts/measure_mutations.py --packages` to repeat the comparison on a clean revision.
The two-worker regression rejects changed or missing baselines, inventories and outcomes. Delivery runs this check.
This benchmark does not qualify the full campaign. A5-121 remains open.

### Alpha.5 package regressions found during qualification of ad9d599

- [x] A5-137 Check manifest defaults, CLI flags, dictionary isolation and generated guides against surviving configuration mutations.
- [x] A5-138 Replay syntax mutations for radix scanning, alias cycles, spans, nested ranges and parser depth.
- [x] A5-139 Check spelling collisions, stale edits, workspace renames, local completion and UTF-16 hover positions.
- [x] A5-140 Check registry isolation, credential escaping, frozen builds and dependency cache selection before compiler integration tests.
- [x] A5-141 Replay VM mutations for stream input, simulated memory, collections, path display and injected clocks.
- [ ] A5-142 Run each package baseline and replay every prior miss and timeout. Keep unresolved classifications visible.
- [x] A5-143 Check inlining barriers, column bounds, Python diagnostics and documentation recipe boundaries.

Use independent expectations for each test. A focused replay cannot issue a qualification receipt.
Schedule direct checks for known stalls before slower tests. Preserve the full fallback suite and 1,200-second limit.

- [x] A5-144 Stop nested test process groups before cleaning worker directories. Verify unrelated processes survive.
- [x] A5-145 Exercise the conformance inventory, generated expressions, and the shared execution fixture directly.

On ad9d599 all eight baselines passed 657 tests. Workers classified 3,343 of 4,759 mutations before shutdown.
Tests caught 2,055. Rust rejected 818. Another 464 survived and six timed out. No qualification receipt was issued.
Two native test processes in separate process groups kept writing while the supervisor removed their temporary directory.

The supervisor now stops nested process groups within its private session. All ten qualification hook tests passed.
A child ignored termination in a separate process group. Cleanup stopped that child and preserved an unrelated session.
The package checks passed 245 tests, plus two CLI cache tests. The Python feature compiled with the shared checker.

- [x] A5-146 Resolve recursive documentation dependencies once per name. Verify import order, overloads and missing lessons.
- [x] A5-147 Traverse interpolated strings without an unbounded token cursor. Verify UTF-8 ranges and spelling fixes.
- [x] A5-148 Verify ignored rest bindings, declaration columns and editor corrections through their public interfaces.

- [x] A5-149 Reject HTTP registry bearer credentials unless the entire host is a loopback name or address.
- [x] A5-150 Prove a misleading host never reaches curl. Keep synthetic tokens out of diagnostics and refresh the STRIDE guide.
- [x] A5-151 Extract into a fresh private directory. Preserve the existing package when authentication or extraction fails.

- [x] A5-152 Exercise workspace exports and dictionary refresh over JSON-RPC, including unrelated changes and unsaved buffers.
- [x] A5-153 Check AST primary values, exact name spans, nested calls, records, interpolation and indices in source order.

- [x] A5-154 Verify package graph checks for private declarations, capability grants, name collisions, and lock tampering with recovery.

- [x] A5-155 Reject oversized simulator allocations before spilling. Check the maximum 64-bit budget and recovery after freeing.
- [x] A5-156 Verify VM sandbox reads and new files reject escaping symlinks. Cover stream and JSON dispatch.

The focused replay on 85ebd7b selected 775 mutations on previously failing lines across eleven packages.
It caught 580, rejected 84 during compilation, missed 108 and timed out three. All 152 configuration mutations were caught.
See `target/delivery/recover-y6wzeqbg`. The CLI was checked separately without a mutation replay.
The subsequent fixes for A5-146 through A5-156 still require a new mutation qualification.

The previous compiler invoked the fake downloader for an HTTP lookalike. The rebuilt compiler rejected both lookalikes before transport.
The harness allowed exact loopback and HTTPS through to its local stub. All 21 STRIDE tests passed.
Both memory regression tests failed before the allocator change. All 265 tests in the eleven affected packages passed after it.
The generated book matched all 15 lessons. Seven book checks and all ten Chrome steps passed.
Chromium ran 49 builtin programs. Native and WASM completion and hover checks covered the same 49 builtins.
The fresh site had 356 files with no broken links. Verification covered 52 Markdown documents and 21 IDE projects.

- [x] A5-157 Point document symbols and definition results at the same UTF-16 name range, including test and proof titles.
- [x] A5-158 Verify multiline interpolation line numbers and distinguish explicit record checks from spread checks.
- [x] A5-159 Verify substitution inside nested calls and AST mutation paths through both operands.
- [x] A5-160 Deduplicate spelling scopes structurally and report the exact collision line after earlier edits.

- [x] A5-161 Exercise the registry transport and Git credential helper in a child with isolated synthetic credentials.
- [x] A5-162 Verify registry archive extraction, failed installation rollback, and cache paths without a live registry.
- [x] A5-163 Verify VM handle ownership, failed writes and stream closure against a real temporary file.

The focused replay on 5bf4f3e covered 254 mutations on remaining lines and their replacements across eight packages.
Tests caught 165, compilation rejected 48, and 41 survived. None timed out. See `target/delivery/recheck-1tqzb4to`.
This selection differs from the earlier replay. Neither selection qualifies a release.

The outline regression selected columns 0 through 4 before the fix. Both servers now select columns 10 through 14.
The editor journey checks exported functions, Unicode test titles and proofs against independent expected positions.
All 276 Rust package tests passed after these changes. Clippy, site verification, CSV completion and spelling recovery passed.
The remaining work includes validating the full mutation inventory, then completing the release checks on the same clean revision.

The focused replay on 7206f82 selected 133 mutations across six packages.
Tests caught 83, compilation rejected 35, and 15 survived. None timed out.
See `target/delivery/recheck-kal39hwm`. Syntax, optimization and test support had no survivors in this selection.
The preceding replays covered configuration, interop and documentation recipes. The full campaign remains open.

- [x] A5-164 Test both host stdin and sandbox denial using an observable input provider.
- [x] A5-165 Check independent offline controls, lock read errors, stale checksums and repeated export discovery.
- [x] A5-166 Check nested spelling references, compound collisions and edits spanning multiple tokens.
- [x] A5-167 Check loose document isolation and declaration offsets after preceding identifiers.

On 330bd35, four package baselines passed. The focused replay selected 53 mutations across VM, LSP, packages and spelling.
Tests caught 46, compilation rejected seven, and none survived or timed out. See `target/delivery/recheck-wap6mw2f`.
Both CLI cache tests caught the previous incorrect empty cache return. This run used only the CLI binary tests.
The selector also included 28 field deletions. All survived that restricted suite. None matched the 4,770 release mutations.
See `target/delivery/cli-detector-2JJTir4q`. This is a separate coverage finding outside the release diff.
Recheck those field deletions with integration tests before drawing conclusions about package coverage.

All 282 tests across eleven Rust packages passed. Both CLI cache tests passed on unchanged code.
All 21 security regressions passed. Native and WASM servers passed the typed CSV protocol tests.
Chromium verified 49 builtin programs, 49 signatures, six file formats and ten browser journeys without console errors.
A5-142 remains open until all package baselines and prior cases pass together. No qualification receipt was issued.

### Alpha.5 vector database example and comparison

- [x] A5-168 Build the PRPL workspace from local path dependencies. Run its editable search example in Chromium.
- [ ] A5-169 Compare cosine, dot, Euclidean and Manhattan ordering against an independent oracle. Test ties and dimensions.
- [ ] A5-170 Check SQ8 saturation and zero range. Prove the integer clamp. Rerank graph candidates with original floats.
- [ ] A5-171 Build hierarchical links with configurable M and ef_construct. Verify degree bounds, deletion and recall.
- [ ] A5-172 Pack signed bytes. Test quantile calibration, RAM placement and measured allocation sizes.
- [ ] A5-173 Validate create, read, list and delete requests. Reject unsupported collection settings before mutation.
- [ ] A5-174 Round-trip UUIDs and unsigned 64-bit IDs without truncation. Test record and column batches atomically.
- [x] A5-175 Compare search and query results with projections, pagination, thresholds, exact mode and hnsw_ef.
- [ ] A5-176 Index keyword, integer, float and geo payloads. Compare filter plans against exhaustive scans.
- [ ] A5-177 Test must, should and must_not. Check HTTP status codes and success and error envelopes.
- [ ] A5-178 Verify bounded decoding and memory limits under a 25 GB cap. Monitor RSS for 24 hours.
- [ ] A5-179 Persist staged checkpoints atomically. Kill and restart during writes. Recover every acknowledged wait=true write.
- [ ] A5-180 Test synthetic credentials against logs, crash output and telemetry. Reject unredacted secrets.
- [ ] A5-181 Compare Recall@10 against exhaustive truth on VM, sanitized C11, release C11, SPIR-V, PTX and WGSL. Require at least 0.999.
- [ ] A5-182 Run checks, spelling, proofs, test tiers and instrumented native binaries. Block stale IDE and benchmark examples.
- [x] A5-183 Verify a pinned upstream REST adapter and matching configuration. Exercise collection setup, upload and search.
- [ ] A5-184 Run matched DBpedia 100K and 1M comparisons. Save raw recall, latency, throughput, upload and total times.
- [ ] A5-185 Publish a reproducible source download with package manifests. Build the extracted example offline.

### Alpha.5 HTTP memory and vector workload blockers

- [x] A5-186 Expose max_body_bytes and stream_chunk_bytes through configuration and server options. Preserve existing text handlers.
- [ ] A5-187 Enforce remaining nested and global budgets. Reject oversized requests before invoking either engine's handler.
- [x] A5-188 Reject ambiguous framing, malformed lengths and partial bodies. Check the next valid request on both engines.
- [x] A5-189 Decode socket JSON incrementally through bounded buffers. Test split UTF-8, numeric tokens, escapes and nesting.
- [ ] A5-190 Stream 1,024 vectors with 1,536 dimensions through typed validation. Measure raw buffering, peak RSS and retained allocations.
- [x] A5-191 Require official runner uploads and independently computed top-ten truth for 5D and 7D. Reject missing or empty truth.
- [ ] A5-192 Compare both engines with identical settings. Report measured performance against the 10–20× improvement target.
- [ ] A5-193 Verify graph traversal scores fewer than all rows for selective queries. Check hierarchy, pruning and exact reranking separately.

- [x] A5-194 Preserve boolean and floating-point defaults in native record casts. Test omitted and explicit values on both engines.
- [x] A5-195 Check request rejection under a smaller outer memory limit. Recover after rejection with one-byte reads.
- [ ] A5-196 Reclaim native request allocations while preserving live boards. Measure retained bytes after repeated writes and searches.
- [ ] A5-197 Decode directly into the requested schema. Account for all handler copies within the same hard budget.
- [ ] A5-198 Reject unsupported configuration fields and report unsupported payload indexes consistently.
- [ ] A5-199 Exercise the 1,024 by 1,536 upload against the actual index. Compare stored vectors after restart.
- [x] A5-200 Reject malformed request lines and oversized targets on both engines. Prevent routing by truncated prefixes.

Local evidence lives in `benchmarks/vector_db/README.md` and `benchmarks/vector_db/results/`.
The offline gate runs through `scripts/verify_examples.sh`. The browser test runs through `scripts/verify_delivery.sh`.
The external runner uses a disposable loopback process. This sample misses the performance target.
The native arena can keep stateful request allocations. Qualification remains blocked.

The focused Linux replay checked the extracted archive and the original text handler.
Each runtime accepted three 26,740,759-byte typed requests. The checksum was 256 for each upload.
Peak resident memory stayed at 333,768 KiB on optimized C11 and 905,144 KiB on the VM.
These peaks include validation copies. They do not measure retained allocations or database insertion.
One-byte windows handled split UTF-8, escapes and fractional exponents. A smaller outer limit rejected oversized inputs.
The sanitizer run covered small requests and rejection paths. The clamp proof discharged one obligation.

### Alpha.5 ordered native remediation against dfc8173

Each sprint requires its own clean local commit after passing its proofs. Stop on failure. Preserve the benchmark.
Measure live VmRSS after requests. Never select reclamation by module contents.

- [x] F-01 Charge each raw allocation against active limits before allocation. Reject excess inside 14 MB.
- [x] F-02 Promote escaping values, rewind scopes, poison reclaimed memory and unpoison reused storage.
- [x] F-03 Separate persistent state and rewind every HTTP request after reply.
- [x] F-04 Require GCC -O2, 128 five-dimensional vectors and 200 searches. Require final RSS below 25 MiB. Growth from search 50 must stay below 2 MiB.
- [x] F-11 Move fresh binding values without cloning.
- [x] F-12 Move fresh assignment values without cloning.
- [x] F-13 Mutate uniquely owned self-appends safely. Run the full ASan and UBSan suite with poisoning.
- [x] F-05 Use open addressing and reclaim overwritten and deleted Board values.
- [x] F-06 Run standalone and generated Board tests against one implementation.
- [x] F-07 Reclaim Ring evictions. Keep 100,000 record pushes below 5 MiB and verify stability through one million pushes.
- [x] F-08 Decode typed HTTP input directly from 256 KiB windows without generic intermediate trees.
- [x] F-09 Pack float vectors and matrices contiguously.
- [x] F-10 Run ten stateful 1024 by 1536 uploads below 45 MiB each. Keep final retained RSS within 5% of the first.
- [x] F-14 Reuse HTTP connections and dispatch through persistent workers. Verify reuse with strace.
- [x] F-15 Pool capped loops without serial fallback. Require unchanged upstream 5D and 7D runs at 1000 RPS and perfect Recall@10. Verify no per-query thread creation.
- [x] F-16 Remove synthetic HTTP successes outside explicit mocks.
- [x] F-17 Remove synthetic database results outside explicit mocks.
- [x] F-18 Replace restricted CSV splitting with dynamic quoted parsing and shared diagnostics.
- [x] F-19 Fail closed on checkpoint errors. Sync file and directory, verify rename and test SIGKILL recovery without corruption or secret exposure.
- [x] F-20 Support native flamegraphs or diagnose unsupported requests. Run cargo test, check, spelling, proofs and both sanitizers.

Sprint 1 evidence covers hosted C11. The fixed embedded slab cannot detach a second arena.
The backend suite passed 102 tests, including both sanitizer conformance gates and the standalone C11 runtime.
The 14 MB allocation test rejected three million integers and recovered for one million on tree, heap and slab.
ASan checked poisoning and partial reuse on a live page.
GCC -O2 measured 3,620 KiB live after searches 50 and 200 with perfect recall.
The separate three-upload ingestion probe peaked at 239,080 KiB. Sprint 2 remains open.

Sprint 2 evidence covers the C11 typed HTTP boundary. Both Board APIs share the same open-addressed slot implementation.
The fixed ABI still retains its bounded snapshot history. Generated programs own values per slot.
A handler casting its body on entry uses schema slots and packed numeric storage directly.
Routes inspecting raw JSON before choosing a schema preserve dynamic records. Their floating arrays also use packed storage.
The ten replacements peaked at 43,120 KiB sampled RSS. Both endpoint readings were 14,712 KiB.
Ring RSS was 2,044 KiB at both checkpoints. All 102 backend tests passed.
The separate VM ingestion probe reached 903,792 KiB peak. This result excludes the VM from the native memory claim.

Sprint 3 used the unchanged qdrant_native adapter. All 78 Python files matched upstream.
The final short runs reached 1205.25 and 1183.97 RPS respectively. Both achieved perfect Recall@10.
The 1000-query trace recorded seven startup clones and one successful accept. Thread count remained eight.
Four workers handle concurrent connections and decoding. A mutex serializes callbacks that share program state.
Independent scalar range and list maps use persistent workers. Other bodies retain ordered semantics with native compiler notes.
GCC measured 5584 KiB after 200 searches. The combined backend, PIR and diagnostic suites passed 144 tests.

Sprint 4 removed synthetic responses on both engines. Native flamegraphs now report an unsupported option.
The CSV regression covers malformed fields, 72 columns, escaped quotes and embedded newlines.
Four SIGKILL cases and four injected I/O errors recovered the expected state on Linux.
The workspace passed 761 tests with no failures or ignored tests.
The final REST runs reached 1183.56 and 1180.60 RPS with perfect Recall@10.
See [native runtime evidence](review/native-remediation.md) for the exact output, source locations and scope limits.

### Alpha.5 production vector gates in delivery order

Keep A5-169 through A5-199 active where unchecked. Earlier small fixtures cannot qualify production.
Record the candidate, host, commands, raw results and failures in review before closing each gate.

#### Gate 1 — shared reads and memory

See [Gate 1 evidence](review/vector-scaling.md).

- [x] A5-201 Allow simultaneous search and query snapshots. Test writer exclusion and reject writes through read routes.
- [ ] A5-202 Dispatch ready keep-alive sockets without tying workers to idle clients. Exercise timeouts and shutdown.
- [x] A5-203 Reuse bounded worker scratch pages. Release oversized allocations and preserve shared memory accounting.
- [x] A5-204 Trace 1,000 verified searches after ingestion. Require fewer than 50 combined mmap and munmap calls.
- [x] A5-205 Measure single-core and multicore throughput at 16 and 100 clients. Require scaling and independently verify Recall@10.
- [x] A5-206 Repeat ten 25.5 MiB matrix uploads. Require peak RSS below 45 MiB and retained drift below 5%.

#### Gate 2 — storage and compatibility

- [x] A5-207 Traverse HNSW with packed signed SQ8. Verify exact reranking over oversample times limit and measure storage.
- [x] A5-208 Replace collection size limits and whole-index rebuilds with bounded incremental updates. Verify links after replacement.
- [x] A5-209 Test collection lifecycle and both point formats on port 6333 with the official Python client.
- [x] A5-210 Persist wait=true upserts and point deletions before acknowledgment. Replay WAL and checkpoints after restart.
- [x] A5-211 Maintain keyword, integer and float indexes through replacements, point deletions and collection removal.
- [x] A5-212 Compare must, should and must_not results below and above full_scan_threshold with exhaustive truth.
- [x] A5-213 Exercise indexed search, universal query, point deletion and drop through the official client.
- [x] A5-214 Kill the live server during writes. Verify all acknowledged IDs, exact Recall@10 and zero logged API keys after recovery.

#### Gate 3 — comparative qualification

See [the failed comparison and mixed-load evidence](review/vector-comparison.md).

- [ ] A5-215 Run unchanged upstream DBpedia 100K cosine on both servers. Match recall at 0.95 and 0.99 for parallelism 1 and 100.
- [ ] A5-216 Measure recall and throughput for 10%, 1% and 0.1% selectivity on both engines.
- [ ] A5-217 Record available RAM. Repeat with DBpedia 1M under 25 GB when at least 16 GiB is available.
- [x] A5-218 Mix upserts and concurrent reads for 15 minutes or 50,000 queries. Log live RSS every minute and check retention.
- [ ] A5-219 Generate a same-host scoreboard from raw runs. Include upload time, peak RSS, mean, P95, P99, RPS and Recall@10.

#### Review and distribution

- [x] A5-220 Generate benchmark docs from verified results. Explain reproduction, limits and links to editable IDE sources.
- [x] A5-221 Replay real HNSW layer transitions, visited nodes, candidates and reranking. Test playback, stepping, reset and reduced motion.
- [x] A5-222 Render the replay to downloadable video. Verify playback and match the trace to the documented run.
- [ ] A5-223 Package the workspace with manifests, documentation and reproducible benchmark inputs. Verify checksums and offline extraction.
- [ ] A5-224 Require pinned Qdrant comparison evidence in delivery. Reject missing, stale, tampered and failed results.
- [ ] A5-225 Validate the same clean candidate with cargo test, check, spelling, prove, ASan, UBSan and browser tests.

#### Follow-up findings from local verification

- [x] A5-226 Infer the element type of a leading list spread. Reject incompatible elements and run the corrected WASM project.
- [x] A5-227 Prevent mutation staging from recursively copying its own scratch directory. Test the standalone delivery fixture.
- [x] A5-228 Release streaming upload scratch pages. Check retained RSS across ten independent native processes without changing limits.
- [x] A5-229 Check native integer text and interpolation against signed boundaries. Preserve the failed throughput report and repeat both dimensions.
- [x] A5-230 Verify pinned upstream sources before the examples gate. Reject altered and shadow Python modules and stale reports.
- [x] A5-231 Follow indirect Board writes through helper call chains before rewinding loop storage. Check native replay against VM output.
- [ ] A5-232 Resolve transitive standard imports without requiring a second import in the caller. Test the replay without its mem import.
- [x] A5-233 Send successful native HTTP responses only after shared state commits. Inject a failed commit and test recovery.
- [ ] A5-234 Bound storage after removing nested Boards. Repeat collection creation and removal while sampling live RSS.
- [x] A5-235 Add explicit atomic replacement to hosted write. Test directory synchronization and regenerate the executed builtin lesson.
- [ ] A5-236 Reject corrupt or missing journal records, protect against multiple writers and verify recovery after file system faults.
- [ ] A5-237 Compact journal segments and obsolete graph nodes safely. Verify bounded recovery memory and deletion retention policy.
- [ ] A5-238 Reconcile numeric conversion diagnostics. Reject invalid text inputs to float consistently on both engines.
- [x] A5-239 Limit neighbor selection work with binary insertion. Reorder changed nodes after replacements. Keep the existing VM step budget.
- [x] A5-240 Calibrate packed codes from the first batch. Use the same clipping radius for queries and verify scalar settings through the client.
- [ ] A5-241 Fix repeated HTTP upload timeouts with 16 writers on DBpedia 100K. Keep upstream batch sizes and timeouts unchanged.
- [x] A5-242 Measure packed integer reduction and graph insertion costs. Verify optimized lowering against overflow, differing lengths and VM behavior.
- [ ] A5-243 Verify the authenticated 100K receipt against the extracted release compiler after a complete passing run.

### Production review order and full language gauntlet

The order below supersedes the earlier three gates. A5-218 records a shorter diagnostic only.
Use real transports, storage and compiler output. Reject fabricated results, missing tests and test-specific native shims.
Stop on failure and repair the owning compiler or runtime before advancing. Record raw evidence for every suite.

#### Vector phase one

- [x] A5-244 Use concurrent snapshots for single and batch retrieval, paginated scroll and filtered count. Exercise simultaneous reads and writer exclusion.
- [x] A5-245 Repeat A5-204 through A5-206 with the expanded read routes. Distinguish matrix retention from complete index ingestion.

#### Vector phase two

- [x] A5-246 Authenticate api-key before accepting bodies. Reject missing or invalid keys. Inspect logs and traces for secrets.
- [x] A5-247 Exercise all collection operations through qdrant-client. Check storage reclamation and index counts after drop.
- [x] A5-248 Preserve UUID and full unsigned 64-bit IDs across both upsert formats, retries, reads and recovery.
- [x] A5-249 Test ordered scroll with inclusive offset, next_page_offset, filters, projections and deleted IDs through the official client.
- [x] A5-250 Merge payload keys by IDs and filter. Verify index changes, untouched keys and restart.
- [x] A5-251 Overwrite complete payloads by IDs and filter. Check absent keys and old index entries.
- [x] A5-252 Delete selected payload keys and clear entire payloads. Validate selectors before writes.
- [x] A5-253 Delete points by filter and IDs. Prove idempotence and exclusion from both search planners.
- [x] A5-254 Drop individual indexes. Recreate each supported type. Verify old terms disappear.
- [x] A5-255 Run the full authenticated CRUD and search lifecycle on 6333 with both query routes, thresholds and search parameters.
- [x] A5-256 Repeat the acknowledged-write SIGKILL drill with payload changes and active authentication. Verify recall and secret hygiene.

#### Vector phase three

See [local snapshot evidence and limits](review/vector-backup.md).

- [x] A5-257 Publish consistent collection snapshots using O_TMPFILE, file and directory fsync, atomic rename and SHA-256 metadata.
- [x] A5-258 List and delete snapshots. Stream downloads with bounded live RSS. Reject traversal and symlink escapes.
- [x] A5-259 Recover a verified file URI into isolated storage. Check priority, checksum and rollback on failure.
- [x] A5-260 Stream multipart restores into isolated storage. Create missing collections and reject corrupted bodies before activation.
- [x] A5-261 Create, list, download and delete consistent full-node snapshots. Check identities and metadata across collections.
- [x] A5-262 Implement --storage-snapshot cold startup. Recover every collection, payload, index and vector in an empty private directory.
- [x] A5-263 Snapshot 10,000 indexed points. Delete 1,000, overwrite 500 payloads and insert 500 new points.
- [x] A5-264 Download, drop and restore the original 10,000 points by checksum. Compare every ID and payload and exact Recall@10.
- [x] A5-265 Flip one byte. Require HTTP 4xx and compare all live data before and after rejection.
- [x] A5-266 Restart an empty node from the full backup. Check all collections against the original data and interrupt publication at each barrier.

#### Vector phase four

- [ ] A5-267 Complete A5-215 through A5-217 and A5-219 on the same host. Verify both recall targets and all three selectivities.
- [x] A5-268 Require 900 seconds of searches, upserts, payload changes and periodic snapshots. Sample live RSS each minute and reject any error.
- [ ] A5-269 Verify a clean candidate with cargo test, check, spelling, proof, ASan and UBSan. Bind evidence to that candidate.

#### Additional suites in delivery order

- [ ] A5-270 Implement pooled outbound HTTP/1.1 with timeouts, streaming and explicit mocks. Reject invalid framing and test reconnects.
- [ ] A5-271 Serve the gateway on 8080 with two real upstreams, round-robin balancing and @retry(2) on refusal or 502.
- [ ] A5-272 Redact Authorization and X-API-Key in debug logs. Kill one upstream during 10,000 requests at concurrency 50.
- [ ] A5-273 Require zero failed responses or leaks, at least 5,000 RPS and flat live RSS below 32 MiB before committing gateway.
- [ ] A5-274 Serve pipelined RESP2 on 6379 with suspended coroutines and Board-backed PING, SET, GET, DEL and INCR.
- [ ] A5-275 Implement PUBLISH and SUBSCRIBE using Rings. Check complete ordered delivery to ten subscribers.
- [ ] A5-276 Run redis-benchmark ping,set,get with 100,000 operations, 50 clients and pipeline 16. Validate replies and churn 100,000 overwrites and deletes below 25 MiB.
- [ ] A5-277 Generate deterministic 10M station rows and quoted CSV logs. Decode lazily with yield, table_decode, regex and grep.
- [ ] A5-278 Run ingest and aggregate stages under 64 MB with parallel workers. Check every station minimum, mean and maximum.
- [ ] A5-279 Require native -O2 peak live RSS below 64 MiB. Compare 100K rows byte-for-byte with the VM and independent truth.
- [ ] A5-280 Reuse freed WASM memory on free and rewind. Verify fragmentation, boundary checks and recovery.
- [x] A5-281 Remove VM ingestion amplification. Reproduce the large upload peak and check bounded repeated requests.
- [ ] A5-282 Transform and validate JSON and CSV across native, VM and WASM. Compare all 100 consecutive 1 MiB outputs.
- [ ] A5-283 Check memory.size for every request from 10 through 100. Reject growth and require flat VM RSS below 64 MiB.
- [ ] A5-284 Run check, spelling, generated C11 ASan and UBSan on each suite. Commit each suite separately after its complete gate passes.
- [ ] A5-285 Run benchmarks/run_gauntlet.sh sequentially. Exit at the first missing or failing numeric, parity, security or memory check.
- [ ] A5-286 Generate a Markdown scoreboard from the five measured runs and preserve verbatim cargo test and restore evidence.
- [x] A5-287 Remove the native regex parser's unrelated 64-repeat ceiling. Check 65 and 256 repetitions, overflow, rejection and recovery.
- [x] A5-288 Reject empty and trailing interpolation expressions. Preserve literal JSON objects through payload clearing and journal recovery.

- [x] A5-289 Implement fs.safe_path on native and VM. Check absolute paths, parent components and valid relative names.
- [x] A5-290 Recover interrupted segment retirement. Prove a neighboring collection remains readable after deleting and recreating the first collection.
- [x] A5-291 Test long-running table storage reuse and verify retained memory after a collection reaches its largest size.
- [x] A5-292 Validate the rebuilt browser compiler, package, and complete workspace with one compiler digest after VM packing.
- [x] A5-293 Strip authenticated key headers before dispatch. Verify callback data, debug output and a nonempty native trace.
- [x] A5-294 Remove process-wide cap submission serialization. Require 1,000 paired worker rendezvous under ASan and UBSan.
- [x] A5-295 Recheck read scaling, the syscall trace and memory gates after changing worker scheduling.
- [x] A5-296 Stream file SHA-256 on native and VM. Check padding boundaries, binary input, missing files and symlink rejection.
- [x] A5-297 Verify atomic_lines preserves a prior destination after a failed source. Test both runtimes and reject non-text lists.
- [x] A5-298 Prevent VM tests from starting sibling main functions. Verify explicit application launches still execute main.
- [x] A5-299 Resolve the VM test summary claiming two memory backends after one run. Require independent runs and detect different output.
- [x] A5-300 Resolve sibling imports for native and VM package tests. Exclude dependency test files and test declarations from consumer runs.

#### Runtime and qualification regressions from recovery testing

- [x] A5-301 Measure shared Board probing for decimal and prefixed keys at 75% occupancy. Check lookups and deletion under sanitizers.
- [x] A5-302 Delay the benchmark results request in browser tests. Check all four rows after both graph and result data arrive.
- [x] A5-303 Reject changed manifest fields, truncated archives, malformed journal operations and incorrect checksums before publishing restored state.
- [x] A5-304 Calculate exact filtered ground truth for 5,000 DBpedia queries per selectivity. Validate IDs through the official reader.
- [x] A5-305 Reject qualification receipts missing filtered runs, eligible 1M results, latency values or minute samples.
- [x] A5-306 Repeat the sustained mixed workload on the revised Board implementation. Verify live memory from the same compiler candidate.
- [x] A5-307 Bound temporary disk use after interrupted multipart uploads and snapshot publication. Reclaim only server-owned abandoned files.
- [x] A5-308 Test local restore of archives larger than the HTTP body limit. Verify bounded memory and unchanged neighboring collections.

- [x] A5-309 Track only changed Board keys in native transactions. Test nested rollback, reinsertion order and growth under ASan and UBSan.
- [x] A5-310 Interrupt a live multipart upload on both engines. Check scratch cleanup and preserve unrelated files after restart.
- [x] A5-311 Report unavailable upload storage as HTTP 500 on both engines. Retry after restoring the storage directory.
- [ ] A5-312 Remove the large import bottleneck. Retain all 16 upstream upload workers, full graph settings and the original timeout.
- [x] A5-313 Recompute winners from upstream reports. Reject missing binary digests, substituted raw throughput and slower qualifying rows.
- [x] A5-314 Preserve graph revisions on identical upload retries. Test changed vectors and payloads separately on native and VM targets.
- [x] A5-315 Discover package tests consistently across engines. Reject failed sibling tests and preserve per-file snapshots and tier filters.
- [x] A5-316 Add an optional HTTP maintenance callback. Commit bounded work in separate scopes and stop on callback failure.
- [x] A5-317 Defer HNSW insertion for asynchronous appends. Keep pending points searchable and report accurate index progress.
- [x] A5-318 Exercise retries, edits, deletion and recovery during indexing. Require a complete graph before measuring search.
- [x] A5-319 Calibrate unconfigured vector ranges. Rerank tied SQ8 candidates across the cutoff and test a displaced Euclidean neighbor.
- [x] A5-320 Enforce explicit oversampling budgets. Test two-way and three-way quantization ties with and without a caller limit.
- [x] A5-321 Retry fallible idempotent calls after early errors. Test first success, recovery and exhaustion across both engines.
- [x] A5-322 Enforce retries through package tests and optimized builds. Preserve explicit mocks and reject missing idempotence.
- [x] A5-323 Pack eligible fresh integer comprehensions before repeated arithmetic. Verify aliases, overflow, updates and parity under sanitizers.
- [x] A5-324 Acquire exclusive storage ownership before replay or cold restore. Release it on process exit or VM teardown.
- [x] A5-325 Reject competing native and VM writers. Kill the owner and verify both engines can reopen without losing acknowledged data.
- [x] A5-326 Hash UTF-8 bytes consistently in both engines. Check padding boundaries against an independent digest.
- [x] A5-327 Verify sealed journal operations before replay or export. Reject a valid JSON mutation and missing records without changing files.
- [x] A5-328 Preserve full monotonic keep-alive intervals. Advertise a shorter client timeout and recheck pending input before closing.
- [x] A5-329 Verify reuse near timeout and closure after inactivity. Repeat the 900-second workload without retries after a socket failure.
- [x] A5-330 Drain admitted multipart bodies on storage errors. Test a delayed final chunk, HTTP 500 and successful recovery on both engines.
- [x] A5-331 Preserve the child exit status and safe fault identifiers when live RSS disappears. Test unexpected shutdown without printing secrets.
- [x] A5-332 Exercise a width-512 graph where every new neighbor improves the score. Bound scratch while preserving ranking and visits.
- [x] A5-333 Reject duplicate or redirected dataset definitions before running comparisons. Check both upstream sizes before costly imports.
- [x] A5-334 Pin both 1M files and verify their hashes before and after qualification when host capacity requires that dataset.
- [x] A5-335 Compare each displayed scaling measurement with its live-test transcript in the browser gate.
- [x] A5-336 Reject unknown predicate keys and mismatched payload values before evaluating filters. Preserve all data on malformed exclusions.
- [x] A5-337 Test rejected filters on counts, search, payload writes and deletes in the VM and native builds with sanitizers.
- [x] A5-338 Reproduce retention of variable-sized scratch pages. Keep reusable pages in fixed size classes and test poisoning after reuse.
- [x] A5-339 Repeat the optimized 900-second workload after the scratch correction. Keep the 5% retention and syscall gates.
- [x] A5-340 Restrict cache growth to read transactions. Check uploads, failed admissions, maintenance and writes against the worker budget.
- [x] A5-341 Show both engines and all eight measured search configurations. Check each published value against its upstream report.
- [ ] A5-342 Diagnose and correct the measured 0.98384 recall ceiling without bypassing HNSW, raising query budgets or changing ground truth.
- [x] A5-343 Reproduce disconnected HNSW insertions after duplicate vectors fill the nearest lists. Preserve bounded reciprocal links through replacement.
- [x] A5-344 Test 5D and 7D outliers through both search routes, graph traversal, the VM and native sanitizers.
- [x] A5-345 Preserve the graph when upserts change only payloads. Test updated payload visibility and revision counts on both engines.
- [x] A5-346 Prevent evenly spaced calibration samples from skipping whole coordinate groups. Test a repeating vector pattern on both engines.
- [x] A5-347 Enforce the ten-upload memory thresholds on a live vector collection with 1,024 distinct 1,536-dimensional points. Check indexed counts and readback after every replacement.
- [x] A5-348 Bound temporary storage per indexed row and per replacement comparison. Verify graph insertion, replacement and rollback under sanitizers.
- [x] A5-349 Transfer self-contained Board allocations into the parent transaction. Test nested handles, accounting, rollback and overwrite under sanitizers.
- [x] A5-350 Isolate the executable writer from sibling test forks. Keep exactly two launch attempts and both exit-code assertions.
- [x] A5-351 Release cached pages when workers have no active connections after a poll timeout. Check repeated indexed uploads and active connection reuse.
- [x] A5-352 Distribute live connections across the least occupied HTTP workers. Test staggered connections, closure, capacity, shutdown and worker reuse.
- [x] A5-353 Trace 1,000 responses by thread. Reject mapping calls on the active worker and retain the whole-process syscall limit.
- [x] A5-354 Store short keys inside the Board slot without expanding it. Verify the inline boundary, ownership, rehashing, deletion, reinsertion and memory under load.
- [x] A5-355 Keep small JSON windows and initial packed number buffers in request scratch. Check growth, mixed arrays, active mappings and indexed uploads.
- [x] A5-356 Reproduce redundant HNSW links in one direction. Keep useful edges towards other regions within the same degree limit.
- [x] A5-357 Compare selected neighbors with exact cosine rankings on the same DBpedia input before and after the change. Keep qualification separate.
- [ ] A5-358 Release surplus Linux tree pages independently of live neighbors. Verify mapping removal, cache reuse, ASan poisoning and live RSS.
- [x] A5-359 Release detached parent arenas on explicit process exit. Test nested scopes, borrowed worker storage and corrupt journal startup with LeakSanitizer.
- [x] A5-360 Record live RSS before transmitting the pending write. Require 4 MiB growth before SIGKILL and prove the request stayed unanswered.
- [x] A5-361 Bank the vector checkpoint on local main. Verify the clean tree at 452db99 before profiling.
- [x] A5-362 Sample construction for ten seconds on DBpedia 100K. Record GDB frames in target/gauntlet/construction100.top. Stop before rebuilding for search.
- [ ] A5-363 Use aligned packed signed bytes and lossless float storage. Verify vector instructions, tails, overflow fallback and VM parity.
- [x] A5-364 Index graph rows directly by integer. Check replacement, rollback, sparse rows and deletion.
- [x] A5-365 Reuse worker generation marks and bounded heaps. Test rollover, duplicate visits, equal scores and deterministic ordering.
- [ ] A5-366 Build neighborhoods concurrently on immutable batches. Verify reciprocal edge limits and concurrent reads during publication.
- [ ] A5-367 Run matched DBpedia 100K with unchanged settings. Require upload plus indexing below 120 seconds.
- [ ] A5-368 Require 250 serial searches per second and 99% Recall@10 at ef 64. Record 100-client and higher-recall results.
- [x] A5-369 Verify at least 774 workspace tests, vector sanitizers and ten stateful uploads before the optimization commit.
- [x] A5-370 Preserve local names that shadow package symbols in nested blocks. Verify the bundled native and VM reductions.
- [x] A5-371 Verify static Zig linking without libgcc CPU symbols. Compare optimized output with the original traversal trace.
- [x] A5-372 Keep the 100K comparison blocked until the 10K DBpedia prefix indexes below ten seconds, reaches 350% CPU and achieves 99% Recall@10 at ef 64.
- [ ] A5-373 Lower fixed-size mutable numeric list kernels to native arrays. Preserve aliases and indexed bounds faults on both engines.
- [ ] A5-374 Remove Board dispatch and string keys from traversal. Verify contiguous adjacency storage and generation reuse under ASan.
- [ ] A5-375 Isolate batch visibility, pruning and SQ8 losses against exact cosine rankings. Reject any recall regression.
- [ ] A5-376 Verify concurrent immutable planning and bounded edge publication. Record live CPU and two ten-second profiles.
- [x] A5-377 Keep cumulative VM probe counts. Enforce the step ceiling on each long-running HTTP request and the entire finite execution.

- [x] A5-378 Reject a slow 100K build even when upload alone passes. Require serial ef 64 independently of other search results.
- [x] A5-379 Retry interrupted HTTP header and body reads. Verify a real socket pair under ASan and UBSan, including EOF.
- [x] A5-380 Restore VM Board rows and Ring contents when an enclosing memory limit fails after a nested commit.
- [x] A5-381 Keep user-defined calls on the value path when a mutable numeric function shadows a builtin.
- [ ] A5-382 Reduce mapping churn in concurrent neighborhood planning. Compare construction profiles and preserve physical budget enforcement.
- [ ] A5-383 Measure concurrent planning separately from reciprocal publication. Remove remaining serial work without exposing an incomplete index.

See [local HNSW evidence](hnsw-review.md) for the candidate, commands, measurements and open limits.

#### Vector architecture and recall isolation

- [x] A5-384 Bank all 71 staged files on local main. Verify empty porcelain status after 2ee944f.
- [x] A5-385 Rebuild 100K in fixed row order. Partition all 50,000 expected hits by visit, beam, shortlist and final response.
- [x] A5-386 Compare connectivity and score losses against the same queries. Require at most 500 misses at ef 64.
- [ ] A5-387 Instrument HTTP ingestion and parsing. Check disabled span allocation and key redaction.
- [ ] A5-388 Measure quantization, slab writes, planning and edge publication independently on 10K and 100K.
- [ ] A5-389 Measure query parsing, graph traversal and reranking separately. Compare against end-to-end wall time.
- [x] A5-390 Decode typed JSON memory and worker settings. Test invalid bounds, missing fields and recovery on both engines.
- [ ] A5-391 Pipeline typed ingestion into bounded indexing jobs. Verify overlap, backpressure and durable acknowledgment order.
- [ ] A5-392 Reuse traversal slabs without per-candidate records. Verify mapping counts, ownership and identical ranking.
- [ ] A5-393 Partition reciprocal writes by node. Preserve deterministic edge order and reader snapshots during concurrent publication.
- [ ] A5-394 Parse JSON decimals with correct rounding. Check boundaries and bit parity against both engines.
- [ ] A5-395 Repeat sanitizers, dual-engine memory, crash and restore drills. Verify standards and all workspace tests.
- [ ] A5-396 Requalify the same candidate on 10K then 100K. Record unchanged settings, latency, throughput, recall and live RSS.
- [x] A5-397 Preserve parallel cap execution after nested read-only destructuring. Reject effectful defaults and aliases to shared mutable handles.

### Suite 1 segmented indexing and matched-host qualification

- [ ] A5-398 Route point data and graph links into independent segments. Verify mutation, filter, deletion and recovery across boundaries.
- [ ] A5-399 Give cap lanes exclusive segment ownership during construction. Prove no global writer or cross-segment locks on reciprocal writes.
- [x] A5-400 Merge segment beams by SQ8 gain and stable global row order before exact reranking. Check both engines.
- [ ] A5-401 Gather unvisited IDs and prefetch packed vectors. Verify no scratch mapping or per-hit records in traversal.
- [x] A5-402 Reuse each query load across two to four AVX-512 products. Verify scalar equivalence and inspect emitted instructions.
- [ ] A5-403 Overlap zero-copy HTTP uploads with indexing. Require upload within 14 seconds and report the nine stage timings.
- [ ] A5-404 Require 10K under four seconds with at least 99% recall at ef 64. Retain the CPU and score checks.
- [ ] A5-405 Require 100K within 39.6 seconds and 1.6 GiB live RSS. Require 360/1270 RPS at ef 64, one/100 clients.
- [ ] A5-406 Compare both engines on the same host at ef 64 and 128 using the unchanged runner. Review before other suites.
- [x] A5-407 Keep packed VM float arrays through direct function arguments and record fields. Check shared storage and spread behavior.
- [ ] A5-408 Resolve F006 during durable VM upserts without bypassing the evaluator budget. Require 511 surviving points after interruption.
- [ ] A5-409 Bound VM upload memory below 45 MiB through all ten uploads. Record incomplete samples before reporting failures.
- [ ] A5-410 Complete the VM backup drill on 10,000 rows. Verify exact recovery and corruption rejection.

### Adaptable storage and segment publication

- [x] A5-411 Accept explicit exclusive, cow and dedup storage on both engines. Reject unknown strategies. Preserve existing board.open() programs.
- [ ] A5-412 Index dense exclusive integers directly. Verify hot reads and replacement without hashing or reference counting.
- [ ] A5-413 Share immutable cow blocks with compact handles. Verify first-write separation, unique reuse and nested rollback.
- [ ] A5-414 Intern dedup text by content. Test collisions, duplicate handles, replacement, last deletion and free slot reuse.
- [x] A5-415 Exercise all strategies in PRPL through both engines, both memory backends and ASan/UBSan. Check failed memory boundaries.
- [ ] A5-416 Use exclusive adjacency and scratch, cow point views and dedup metadata. Report physical blocks versus logical entries.
- [ ] A5-417 Measure socket input and tokenization separately from handler time and client serialization. Verify no body or secret leakage.
- [ ] A5-418 Give segments independent publication transactions. Force failure during concurrent writes and check reader visibility before and after rollback.
- [ ] A5-419 Measure overlapping planning and publication wall time below 1.5 seconds on the 10K prefix.
- [ ] A5-420 Persist slab and WAL before durable acknowledgment. Drain bounded VM indexing jobs under unchanged budgets and request deadlines.
- [ ] A5-421 Verify all three VM drills, native sanitizers, workspace tests and source standards on the same candidate.
- [ ] A5-422 Pass A5-404 before running A5-405 and A5-406. Record before and after measurements, memory ratios and stage durations.

### Suite 1 intrinsic and performance evidence

- [ ] A5-423 Register signed byte dot product and squared norm. Reject wrong types, ranges and unequal lengths on both engines.
- [ ] A5-424 Charge each VM reduction once. Verify packed native SIMD against scalar results and regenerate the executed builtin reference.
- [ ] A5-425 Run ten streamed VM uploads below 45 MiB with unchanged step budgets. Repeat both recovery drills.
- [ ] A5-426 Commit segment overlays independently. Check reader isolation, stale revisions and rollback under sanitizers.
- [ ] A5-427 Separate segment factories, metric validation, ownership modes and maintenance states. Test all supported configurations.
- [ ] A5-428 Generate accessible memory, recall, throughput and span charts from receipts. Include host details, replay commands and missing observations.
- [ ] A5-429 Publish the attribution in both local READMEs. State the actual protocol boundary beside it.
- [ ] A5-430 Bound native segment work and queue admission. Measure upload-handler overlap with planning and publication.
- [ ] A5-431 Give each segment an independent root. Test simultaneous publication, stale inputs, rollback and visibility.
- [ ] A5-432 Bound dispatch recursion, budget CAS retries, startup replay and background drains. Reject callback re-entry.
- [ ] A5-433 Flood a full queue with concurrent reads, status polls and uploads. Check fault and shutdown wakeups under TSan and ASan/UBSan.
- [ ] A5-434 Qualify 10K before the unmodified 100K comparison. Preserve step, durability, search and time limits.

### Unified qualification order

Do not commit, push or tag alpha.5 before every gate below passes and its output is available.
Keep every earlier time, memory, durability, search and VM budget. This supersedes separate suite commits in A5-284.

- [x] A5-435 Trace ten uploads, segment stages, lock waits and hold times once. See `results/lab/lock-wall.txt` under `benchmarks/vector_db`.
- [x] A5-436 Admit committed work before replying. Test rollback without admission, queue saturation and concurrent reads.
- [ ] A5-437 Consume bounded per-segment batches outside the catalog lock. Prove independent owner progress during a stalled peer.
- [x] A5-438 Dispatch safe float array reductions and transforms. Reject effects and check generated worker submissions.
- [ ] A5-439 Preserve native and VM memory, kill recovery and restore results. Bind all receipts to the tested candidate.
- [ ] A5-440 Require 10K under four seconds, active indexing under 1.5 seconds, 360 serial RPS and 99% recall.
- [ ] A5-441 Run unchanged DBpedia 100K on both servers at ef 64 and 128 with one and 100 clients.
- [ ] A5-442 Require 39.6 seconds total, 360 serial RPS, 1,270 parallel RPS, 99% recall and 1.6 GiB peak RSS.
- [ ] A5-443 Register typed Request, Response, Headers, URL and AbortSignal. Test each against WinterTC cases.
- [ ] A5-444 Validate HTTP/1.1 framing and semantics against RFC 9110 and 9112. Compare SIMD and scalar parsing.
- [ ] A5-445 Enforce request deadlines and header and body limits. Reject ambiguous message boundaries before dispatch.
- [ ] A5-446 Implement RFC 9113 framing and flow control. Test multiplexing, cancellation and protocol errors.
- [ ] A5-447 Implement TLS 1.3 and ALPN. Test trust validation, negotiation, failures and clean shutdown.
- [ ] A5-448 Test RFC 6455 upgrade, masking, fragmentation, ping and close across supported transports.
- [ ] A5-449 Test SSE framing, disconnect cancellation and bounded buffering under slow consumers.
- [ ] A5-450 Compile radix routes in C11 and build VM tries at startup. Measure allocations during lookup.
- [ ] A5-451 Validate path, query and JSON extractors. Test middleware order, wildcard precedence and encoded newline rejection.
- [ ] A5-452 Implement readable, writable and transform streams. Prove cancellation releases borrowed chunks under mem.limit.
- [ ] A5-453 Test stream.pipe, stream.json and stream.compress against short writes, fragmented input and backpressure.
- [ ] A5-454 Test exclusive rings, shared request views and deduplicated metadata for reuse, detachment and eviction.
- [ ] A5-455 Propagate traceparent, tracestate and baggage. Test malformed context rejection and trace correlation in JSON logs.
- [ ] A5-456 Export request duration, active requests, errors and arena watermarks. Reconcile counters with completed requests.
- [ ] A5-457 Test nonblocking OTLP batch delivery, bounded exporter failure and disabled overhead using OTEL_* configuration.
- [ ] A5-458 Validate env.schema at startup. Verify secret redaction in logs, exported telemetry and journals.
- [ ] A5-459 Drain in-flight requests, queues, WAL and telemetry before the shutdown deadline on SIGTERM and SIGINT.
- [ ] A5-460 Verify health and readiness responses during startup, normal operation, failure and shutdown.
- [ ] A5-461 Replay protocol, stream, router and telemetry conformance across C11, both VM backends and WASM.
- [ ] A5-462 Generate builtin documentation from executed examples. Check parser, type checker, editor and backend agreement.
- [ ] A5-463 Compare identical routes on PRPL, Hono, Express and native code. Record telemetry on and off.
- [ ] A5-464 Apply A5-270 through A5-286 using the qualified builtins. Publish no suite results without receipts.
- [ ] A5-465 Check attribution and transport scope in both READMEs for all five suites.
- [ ] A5-466 Generate interactive percentile, memory, drift and stage comparisons with hardware, commands and source receipts per suite.
- [ ] A5-467 Verify accessible chart controls and exact displayed values against receipts. Test missing and incomplete inputs.
- [ ] A5-468 Report full workspace, sanitizers, recovery, standards, links and benchmark output before any commit or publication.

### Browser execution regressions

- [x] A5-469 Execute every bundled PRPL file through its configured Run target. Check project arguments and file levels in web/test_web.mjs.
- [x] A5-470 Check table-test bindings inside their body. Reject leaked names and verify recovery in web/test_web.mjs.
- [x] A5-471 Export one WASM entry point. Check initialization order, reserved names and exit codes against the VM.
- [x] A5-472 Verify explicit VM selection after unsupported JIT input. Recheck JIT execution in web/example_runs.mjs.
- [x] A5-473 Exercise collection creation, insertion and ranking through the server handlers in Chrome, native VM and sanitized C11.
- [ ] A5-474 Compile all 23 core lessons with the browser JIT. Require output and exit parity without interpreter substitution.

### Production HTTP, Async Runtime, Competitive Gauntlet & UX Overhaul (Milestones 1–4)

- [x] A5-475 **Fix C11 `or return` / `or exit` defer unwinding and zero-copy `FloatList`/`IntList` unboxing.**
  - Owner: `crates/prpl-backend-c11`.
  - Verify: Regression tests confirm LIFO `defer` execution on `or return` and unboxed `prpl_uvec_f64_from_pv` zero-copy lowering for `float[]`.
- [ ] A5-476 **Upgrade `http.Router` to production-grade routing with `:param` / `*` extraction, query parsing, and trie-backed `read_routes`.**
  - Owner: `crates/prpl-stdlib`, `crates/prpl-vm`, `crates/prpl-backend-c11`.
  - Verify: Unit, VM, and native C11 parity tests verify extracted path params, query params, 404/405 handling, and zero-alloc trie lookup.
- [ ] A5-477 **Upgrade native `http.serve` to `epoll` + `SO_REUSEPORT` buffered I/O (zero `MSG_PEEK`) and lock-free read snapshots.**
  - Owner: `crates/prpl-backend-c11/c_src/http_pool.c`, `http_input.c`, `http_admission.c`.
  - Verify: ASan/UBSan + TSan concurrency suite passes; p99 under 100 concurrent clients drops below 25 ms.
- [ ] A5-478 **Implement full pooled HTTP/1.1 client (`get`, `post`, `put`, `delete`, `request`) with keep-alive reuse across C11 and VM.**
  - Owner: `crates/prpl-backend-c11/c_src/http_client.c`, `crates/prpl-vm/src/builtins_rt/std_calls.rs`.
  - Verify: Loopback E2E tests verify all 5 methods, custom headers, timeouts, error recovery, and `gateway` throughput >= 50,000 RPS with 0 dropped failover requests.
- [ ] A5-479 **Add AVX-512 VNNI SQ8 dot products, SIMD `quantize_sq8`, unboxed HNSW frontier/gather, and reusable visited-generation table.**
  - Owner: `crates/prpl-backend-c11`, `examples/vector_db/kernel/`.
  - Verify: 100K DBpedia head-to-head matches or beats Qdrant 1.16.0 on Upload (<= 15.5s), Upload+Index (<= 40.5s), Serial RPS (>= 350), Parallel RPS (>= 1,250), Recall@10 (>= 99.7%), and Peak RSS (< 1.8 GiB).
- [ ] A5-480 **Cache constant compiled regexes in C11 and optimize `etl_1brc` with zero-copy byte scanning and 16-thread local aggregation.**
  - Owner: `crates/prpl-backend-c11/c_src/std_grep_exec.c`, `examples/etl_1brc/main.prpl`.
  - Verify: 10M-row `etl_1brc` finishes under 2.0 s at < 16 MiB peak RSS with exact ASan/UBSan SHA-256 parity.
- [ ] A5-481 **Redesign `benchmarks.html` into tabbed Performance Lab views with one unified responsive SVG chart engine and zero hardcoded metrics.**
  - Owner: `scripts/build_pages.py`, `scripts/performance_lab.py`, `scripts/pages_assets/`.
  - Verify: Playwright audits 320/390/1440 px viewports with zero horizontal overflow, working tooltips, consistent CSS tokens, and zero broken links/drift.
- [ ] A5-482 **Overhaul Browser Web IDE UX/UI (decluttered header, resizable splitters, mobile drawer/file switcher, non-hijacking bottom tabs, file CRUD).**
  - Owner: `web/`.
  - Verify: Playwright E2E verifies desktop + 390 px mobile editing, file switching, OTel/WAT tab preservation across runs, and all 5 gauntlet projects.
- [ ] A5-483 **Expand E2E-generated Language & Internals Books (`docs/books_doc_test.prpl`) to cover `std/http`, `http.Router`, async, generics, modules, `@stage`, `prove`, `defer`, `match`, and testing.**
  - Owner: `docs/books_doc_test.prpl`, `docs/books_doc_test.lessons.toml`.
  - Verify: `verify_language_book.py` and `test_language_book.py` pass byte-for-byte with native replay.
- [ ] A5-484 **Complete full OpenSpec verification and deliver via `./release.sh` (mutation qualification, dry-run rehearsal, and official publication).**
  - Owner: `release.sh`.
  - Verify: `./release.sh --dry-run` passes all 11 distribution stages cleanly before publication.
- [ ] A5-485 **Migrate `parser.rs` AST storage onto `AstArena` (SoA) and `ArtInterner` (`SymId`) end-to-end.**
  - Owner: `crates/prpl-syntax/src/arena.rs`, `art.rs`, `parser.rs`.
  - Verify: Byte-for-byte AST parity across all 127 language suites with zero `unsafe` violations (`simd_lex` is already wired into live `lexer.rs` in `1.0.0-alpha.8`).
- [ ] A5-486 **Make the durable hypergraph storage backend configurable behind a `HyperGraphBackend` trait (keeping SQLite as the default backend).**
  - Owner: `crates/prpl-query/src/sqlite_store/`, `crates/prpl-config/src/manifest.rs`, `crates/prpl-cli/src/commands_graph.rs`.
  - Verify: `[graph] backend = "sqlite"` remains the zero-config default; alternate pluggable backends (e.g., RocksDB, DuckDB, PostgreSQL, or remote content-addressed store) pass the identical `PackedCsrGraph` bijection, `EvidenceReceipt`, and Merkle snapshot conformance suite.

### Windows & Apple Cross-Compilation Vision (see `docs/dev/CROSS_COMPILATION_VISION.md`)

- [ ] A5-487 **Add Windows MSVC cross-targets (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`) via `clang-cl` + `lld-link` + `xwin` alongside `zig cc` GNU targets.**
  - Owner: `crates/prpl-backend-c11/src/cross.rs`, `crates/prpl-cli/src/commands_build.rs`.
  - Verify: Positive: `prpl build --target x86_64-pc-windows-gnu` and `--target x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc` emit deterministic PE binaries (`SOURCE_DATE_EPOCH=0`, `/Brepro`). Negative: missing `xwin` sysroot fails with actionable diagnostic. Recovery: pointing to a valid sysroot succeeds cleanly.
- [ ] A5-488 **Implement Windows IOCP async reactor (`CreateIoCompletionPort`, `GetQueuedCompletionStatusEx`, overlapped I/O) and Win32 fibers or x64 Windows ABI `prpl_ctx_swap` (`xmm6..xmm15`, TIB stack limits).**
  - Owner: `crates/prpl-backend-c11/c_src/async_reactor.c`.
  - Verify: Positive: concurrent socket and timer tests pass on `windows-latest` with zero `xmm6..xmm15` corruption and valid SEH stack bounds. Negative: invalid handle/closed socket returns typed I/O error without crash. Recovery: reactor drains and accepts new tasks after fault.
- [ ] A5-489 **Implement Win32 UTF-16 `std/fs` (`FindFirstFileW`, `FindNextFileW`, `GetFileAttributesExW`, `CreateFileW`) and `std/os` (`CreateProcessW`, Job Objects) in the C11 runtime.**
  - Owner: `crates/prpl-backend-c11/c_src/host_files.c`, `std_fs_entries.c`, `std_system.c`.
  - Verify: Positive: Unicode filenames, long paths, directory walks, and child process termination via Job Objects match VM output on `windows-latest`. Negative: missing path and traversal paths fail with typed errors. Recovery: creating the target path succeeds on retry.
- [ ] A5-490 **Implement Winsock2 (`WSAStartup`, IOCP) `std/net`, Schannel/rustls `std/http` TLS, and `BCryptGenRandom` `std/crypto` on Windows.**
  - Owner: `crates/prpl-backend-c11/c_src/http_pool.c`, `http_client.c`, `http_tls.c`, `std_crypto.c`.
  - Verify: Positive: loopback HTTP/HTTPS client and server tests and `BCryptGenRandom` entropy checks pass on `windows-latest`. Negative: untrusted TLS certificate and refused port fail with typed errors. Recovery: valid trust store and live listener succeed.
- [ ] A5-491 **Implement Windows AppContainer and Restricted Token sandboxing with policy parity to Linux Landlock LSM.**
  - Owner: `crates/prpl-backend-c11/c_src/std_system.c`, `crates/prpl-check/`.
  - Verify: Positive: sandboxed binary reads allowed directory and exits `0` on `windows-latest`. Negative: unauthorized filesystem or network access is denied by OS policy. Recovery: granting the declared capability restores exit `0`.
- [ ] A5-492 **Verify Windows GPU backend targets (DX12, SPIR-V, WGSL, CUDA PTX, ROCm HIP) in `prpl-backend-gpu` and `prpl-backend-c11`.**
  - Owner: `crates/prpl-backend-gpu/src/`, `crates/prpl-backend-c11/c_src/std_gpu.c`.
  - Verify: Positive: kernel emitters produce valid modules for DX12/SPIR-V/WGSL/PTX/HIP and pass validation tests on `windows-latest`. Negative: invalid workgroup dimensions or impure kernel operations fail compile-time validation. Recovery: fixing kernel bounds passes cleanly.
- [ ] A5-493 **Deliver Windows `.zip`, `.msi`, and `winget` packaging with Authenticode signing, `SHA256SUMS.txt`, SLSA v1.0, CycloneDX SBOM, and `windows-latest` matrix CI.**
  - Owner: `.github/workflows/release-matrix.yml`, `packaging/windows/`.
  - Verify: Positive: `windows-latest` CI builds, signs, packages, and executes the extracted `prpl.exe` with verified `SHA256SUMS.txt`, SLSA provenance, and CycloneDX SBOM. Negative: tampered archive fails checksum/signature gate. Recovery: clean rebuild passes all release gates.
- [ ] A5-494 **Add Apple Universal2 (`lipo`) and iOS `aarch64-apple-ios` staticlib targets in `CrossTarget` and enforce Apple SDK / `osxcross` licensing boundaries.**
  - Owner: `crates/prpl-backend-c11/src/cross.rs`, `crates/prpl-cli/src/commands_build.rs`.
  - Verify: Positive: `aarch64-apple-darwin`, `x86_64-apple-darwin`, Universal2, and `aarch64-apple-ios` staticlib emit valid Mach-O / `.a` outputs on `macos-15`; repo contains zero redistributed Apple SDK files. Negative: unconfigured Linux SDK path fails with clear licensing/setup diagnostic. Recovery: supplying a local SDK or running on macOS succeeds.
- [ ] A5-495 **Complete Darwin `kqueue` async reactor (`EVFILT_READ`, `EVFILT_WRITE`, `EVFILT_TIMER`, `EVFILT_PROC`) and `aarch64` Darwin ABI `prpl_ctx_swap` preserving `x18`.**
  - Owner: `crates/prpl-backend-c11/c_src/async_reactor.c`.
  - Verify: Positive: concurrent socket, timer, and child-exit tests pass on `macos-14` / `macos-15` Apple Silicon with `x18` preserved across 10,000 context swaps. Negative: closed descriptor and expired deadline return typed errors. Recovery: reactor resumes cleanly on subsequent requests.
- [ ] A5-496 **Implement Darwin native stdlib bindings (`opendir`/`readdir`/`lstat`/`getattrlistbulk`, `Security.framework`/rustls TLS, `SecRandomCopyBytes`, `os_unfair_lock`).**
  - Owner: `crates/prpl-backend-c11/c_src/std_fs_entries.c`, `http_tls.c`, `std_crypto.c`, `cap_pool.c`.
  - Verify: Positive: directory listing, TLS handshake, entropy generation, and contended lock tests match VM output on `macos-14` / `macos-15`. Negative: invalid path or bad TLS trust fails with typed errors. Recovery: valid inputs pass parity checks.
- [ ] A5-497 **Implement macOS `sandbox-exec` and Entitlements policy enforcement with parity to Linux Landlock LSM.**
  - Owner: `crates/prpl-backend-c11/c_src/std_system.c`, `crates/prpl-check/`.
  - Verify: Positive: sandboxed macOS binary runs allowed operations cleanly on `macos-15`. Negative: undeclared filesystem or network access is blocked by Darwin sandbox policy. Recovery: adding the declared capability restores exit `0`.
- [ ] A5-498 **Implement Metal Shading Language (MSL) emitter (`crates/prpl-backend-gpu/src/msl.rs`) and verify MSL + WGSL execution on Apple Silicon.**
  - Owner: `crates/prpl-backend-gpu/src/msl.rs`, `lib.rs`, `wgsl.rs`.
  - Verify: Positive: `msl.rs` emits valid Metal compute kernels that compile with `xcrun metal` and execute on Apple Silicon alongside `wgsl.rs`. Negative: unsupported types or invalid workgroup sizes fail with catalog diagnostics. Recovery: correcting kernel parameters passes validation and execution.
- [ ] A5-499 **Build and verify Apple Universal2 fat binaries (`lipo`) with `codesign`, Apple `notarytool` notarization, and Homebrew formula (`brew install prpl`).**
  - Owner: `.github/workflows/release-matrix.yml`, `packaging/homebrew/`.
  - Verify: Positive: `lipo -info` reports both `arm64` and `x86_64`, `codesign --verify --strict` and `notarytool` succeed, and `brew install --build-from-source` / bottle installs cleanly. Negative: unsigned or single-arch binary fails release verification. Recovery: full signed Universal2 build passes.
- [ ] A5-500 **Automate `macos-14` / `macos-15` CI release pipeline with `SHA256SUMS.txt`, SLSA v1.0 provenance, CycloneDX SBOM, and native candidate test replay.**
  - Owner: `.github/workflows/release-matrix.yml`.
  - Verify: Positive: `macos-14` and `macos-15` runners build, test, checksum, and attach SLSA v1.0 provenance and CycloneDX SBOM to release artifacts. Negative: checksum mismatch or failed native smoke test aborts publication. Recovery: clean rerun publishes verified artifacts.

