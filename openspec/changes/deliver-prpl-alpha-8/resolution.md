# December 23 resolution register

The supplied review tested Linux x86-64 alpha.7 at `058595f`. Treat the repeated report as one set of findings.
The [new checks](tasks.md#december-23-review) supplement the 45 sections. Finish section 39 last.
Record independent reproduction, engine, corrected behavior and evidence before closing a row.

| Work | Review | Checks | Existing coverage to recheck |
| --- | --- | --- | --- |
| R1 | Differential testing | 1.8–10, 87 | Integer generators and fixed conformance cases |
| R2 | B1 | 1.11–12, 88 | Record schemas and HTTP validation |
| R3 | B2 | 1.13–15 | Open record writes and nested indices |
| R4 | B3 | 1.16–17 | Equality, short circuit and specialized functions |
| R5 | B4 and other loops | 1.18–19 | Decimal ledger and storage promotion |
| R6 | B5, B13 and return faults | 1.20–23 | Early recovery and cleanup paths |
| R7 | B6 | 1.24–25 | Registered signatures and user shadows |
| R8 | B7 and B8 | 1.26–27 | Discriminated records and ranged values |
| R9 | B11 and P4 | 1.28–29, 114 | Memory limits, logical charges and actual storage |
| R10 | P1 | 1.30–31, 89 | Regex cache and grep measurements |
| R11 | P2 | 1.32–33 | Persistent list operations |
| R12 | P3 | 1.34–35 | Literal search |
| R13 | B11 | 1.36 | Native fault locations and section 39.26 |
| R14 | B12 | 1.37 | Package capability checks and generated reference |
| R15 | B10 | 1.38 | HTTP fault mapping |
| R16 | B9 | 1.39 | VM execution limits |
| R17 | P4 | 1.40–41, 68, 90–92 | Numeric backing storage |
| R18 | Remaining B11 cases | 1.42–46 | Generator, range, key, formatting and CSV semantics |
| R19 | Packaging and beta | 1.47–49, 298–300 | One current version, document consistency, toolchain and beta crosswalk |
| Additional probes | Backend, proof and HTTP | 1.50–52 | Verify the concerns independently |
| R20 | Map construction in loops | 1.53–57 | Record indexing, aliases and ownership across rewinds |
| R21 | Growth comparisons | 1.62–64, 85–86 | Six workloads on both engines, released baseline and candidate |
| R22 | Fixed record storage | 1.58–59, 66, 98–99 | Field shape, optional data and dynamic record fallback |
| R23 | Short text storage | 1.60–61, 67, 100 | Byte boundaries and retained ownership |
| R24 | Buffer lifetime | 1.65, 69, 93–94 | Large allocations, ownership and budgets |
| R25 | Purity | 1.70–71 | Total catalog and conservative interprocedural inference |
| R26 | Repeated work | 1.72–73, 104 | Block-local reuse |
| R27 | Invariant work | 1.74–75, 104 | First-use execution inside loops |
| R28 | Last-use storage | 1.76–77 | Alias analysis and observed allocation |
| R29 | Case data | 1.78–79 | Scalar equivalence and linked size |
| R30 | Size option | 1.80–81 | Paired size and search times by compiler |
| R31 | Shared PIR facts including R25 | 1.95–97 | Ranges, ownership, effects, last use, proof dependencies |
| R32 | Dictionary columns | 1.101–103 | Code width, promotion and first use |
| R33 | Fixed memory plans | 1.112–113 | Allocation lifetimes, diagnostics and runtime fallback |
| R34 | Vector queries | 1.105–108 | [Matched orders](orders-lab.md), scalar agreement and throughput |
| R35 | Checked replay | 1.109–111 | First failure, private results, dependence and overhead |
| R36 | Shared embedded stack | 1.115, 294–297 | Implementation, compiler bound and measured multi-task images |
| Research | [Dependency cycles](cycles.md) | 1.116 | Evidence and recommendations only |
| Cross-cutting | Optimization acceptance | 1.68, 82–84, 117 | [Decisions and measurements](optimizations.md) |

## Comparison policy

Use independent expectations because both engines can accept the same invalid value.
Keep each counterexample even when the other engine also fails.
Any missing provider stays open. Use local review checks without GitHub Actions.
Keep release, publication and physical device evidence separate.

## R1 · Candidate comparison

The existing integer generator already runs an independent native comparison in the delivery suite.
The [new generator](../../../crates/prpl-test-support/src/engine_parity.rs) adds eight families with deterministic output and effect order.
The [fixed gate](../../../crates/prpl-cli/tests/generated_parity.rs) runs four seeds per family through the VM and both ordinary and optimized builds.
It executes the binaries separately in private directories with compiler caching disabled.
The [third fuzzer](../../../fuzz/fuzz_targets/fuzz_prpl_parity.rs) mutates the family, operands, action and optimization flag.

The local baseline failed 38 of 64 comparisons. Counts were 8 list casts, 6 text comparisons, 8 joins, 8 decimals and 8 unions.
See `target/review.TsZHX7m9/initial.log`. All eight record, cleanup and list comparisons per family passed.
The deterministic generator test covered 2048 inputs. Five hook tests passed including removal and restoration of the new requirements.
The fuzz lockfile initially omitted the VM TLS dependencies. Updating those dependencies offline restored the locked build.
Both earlier fuzzers completed 1000 iterations. The new one rejected the empty seed on its first case.
The VM reported `[1]` and the compiled executable printed `accepted` before both printed `2`.
The saved input and source are under `target/delivery/fuzz.g6EOca3L`.
The failing comparison remains a delivery blocker until the independent expectations pass.
Local push and release invoke the checks. Remote review enforcement is unverified.

## R2 · Nested limits

The [validation regression](../../../tests/hooks/test_nested_validation.py) initially recorded 20 failures.
The compiled handler returned 201 and a saved response for `{"name":"ada","tags":["waytoolong"]}`.
PIR now retains anonymous schemas beneath lists, optionals and records, including field defaults.
Each level validates its own limits and reports the failing field or index.

With `PRPL_NO_CACHE=1` and the local debug CLI all three regression groups passed.
The VM, default executable and optimized executable rejected the long tag with 400 and accepted the corrected input with 201.
The cast cases include `tags[0]` and `a[0].b[1]`, explicit null, omission and later valid input.
The same build passed 14 PIR mutation tests, 14 indexed record tests and two HTTP field tests.
See `target/review.TsZHX7m9/{nested-before,nested-after,r2qa}.log`.

## R3 · Record writes

The preexisting candidate passed typed record writes. Inferred records kept literal integer bounds and rejected a valid update.
Checking also accepted temporary roots, slices and multiple axes even when the runtime could drop the write.
The checker now widens integer literal fields in a mutable anonymous initializer, checks each path segment, preserves declared limits and rejects unsupported destinations.
The VM and C runtime fault on unsupported stores that reach execution.

The [record suite](../../../tests/hooks/test_indexed_records.py) observed `5 6 5 9 5` for simple, compound, nested field, nested list and negative index updates.
The original retained `1 1 1 1 2`. The index printed once on VM, default C11 and optimized C11 for typed and inferred roots.
Direct and nested writes of 50 against `int(0, 10)` failed with E005. Writing 10 to the nested copy succeeded with the original still 1.
All 16 record groups and 17 checker unit tests passed, followed by ownership, complexity and workspace Clippy.
See `target/review.TsZHX7m9/{r3tests,r3std}.log`.

## R4 · Text comparison and joining

The simple emitter compared text addresses and tried to add pointers. Text operations now use the value path when they need byte lengths or allocation.
The [engine contracts](../../../tests/hooks/test_engine_contracts.py) compare six operators and `mx` on 16 ordered pairs, including equal strings, prefixes, Unicode and zero bytes.
The VM, default C11 and optimized C11 printed `zebra` for the reported input and preserved the embedded zero in a joined, sliced and indexed value.
Five incompatible operations failed checking. All three groups passed. See `target/review.TsZHX7m9/r4tests.log`.

## R5 · Values carried across an arena rewind

The original four-operation case reproduced a blank result and AddressSanitizer reported use-after-poison in `pv_dec_parse_str` (`dec-before2.log`).
PIR now records the destination type and statement line. The emitter saves a changed decimal's formatted bytes across the rewind, without modifying an older alias.
It skips reclamation where it cannot establish that the other live values survive.

The three loop groups in the [engine contracts](../../../tests/hooks/test_engine_contracts.py) passed under VM, C11, optimized C11 and address and undefined behavior instrumentation.
The four totals were `16 -14 243 0.03125` and the saved value remained `1`. Tests cover range, list, text and condition loops, empty loops, skip, stop and mixed collection writes.
A 64 KB region produced `60001` after 20000 additions. See `target/review.TsZHX7m9/{r5build,r5tests,r5std3}.log`.
The 78 C11 library tests passed, followed by ownership, complexity, workspace Clippy and native formatting.

## R6 · Registered cleanup on each exit path

Three failures persisted locally. The VM skipped script cleanup, optimized native cleanup read the old value 1 after an assignment of 42 and a later fault, and an early return in a script produced invalid C.
After the host fixes, WebAssembly and freestanding embedded code printed the two expected actions but returned success on a fault in a return expression.
PIR now retains subscript lines. Script statements share the VM block cleanup path.
C11 uses the guarded emitter for every defer, protects captured locals against longjmp and checks for a fault before normal return cleanup.

The [seven cases](../../../tests/hooks/cleanup_cases.py) passed under the VM, both C11 modes, Node WebAssembly, linked ESP32-C6 RV32 and RP2040 Cortex-M0+ emulation.
The jump case printed `d0`, `d1` and `d2` exactly once, closed `res4` and reported F003 on line 14. The failing return printed `second` then `first item2 42` and reported F003 on line 8.
The three function cases passed at GCC O2 and O3 and with address and undefined behavior instrumentation.
Physical boards remain separate. See `target/review.TsZHX7m9/{r6tests2,r6unit}.log`, including the six fixed-math targets, 151 Rust tests, standards and native formatting.

## R7 · Check the called binding and argument count

The [call tests](../../../tests/hooks/test_engine_contracts.py) require E002 for undeclared functions and methods, and E005 for the wrong argument count, including `crypto.sha256()`, imported aliases, nested calls and literal spreads. Unknown-length dynamic spreads retain runtime handling.
The signature catalog derives member arities at compile time. The checker distinguishes imported names, local values and callbacks and selects viable overloads by argument count before comparing argument types.
All four groups passed, including the VM and both native modes for corrected programs. Seven alias tests and 121 checker and catalog tests passed. The Level 3 extern count check produced E005.
Adding the required offline connection argument to the two database cases preserves E016 for the unsafe query and the expected -1 from both engines on the parameterized query.

A serial check of 360 example, runtime and conformance sources against the previous development CLI found extra diagnostics only on the already incomplete standalone vector server helpers.
The actual vector entry point passed with warnings. PromQL now declares the mixed numeric timestamp and string value explicitly.
Its expanded tests passed under both VM memory modes and C11. See `target/review.TsZHX7m9/{r7tests4,r7prevserial,r7serial5,r7prom1,r7finalprobes,r7std6}.log`.

## R8 · Union membership and bounded floats

Initially both engines accepted 1.5 as `int | text` and converted the text `007` into the integer 7. The VM also accepted 5.0 against `float(0.0,1.0)` both alone and in a list.
Both engines accepted NaN against that interval.
Member validation now carries strict input kinds through aliases, records and lists. An explicit `as int` still parses numeric text.
The VM compares mixed endpoints without rounding a 64-bit bound to double. Both engines reject non-finite bounded floats.

All five [member groups](../../../tests/hooks/test_engine_contracts.py), three nested validator groups and 16 indexed record groups passed.
The expanded alias checks exposed optional JSON comparisons. The jq example now handles null explicitly before ordering.
All three jq tests passed in both VM memory modes and in generated C11. The compiled `select` filter also returned the expected rows from a three-object input for each of the six comparisons.
See `target/review.TsZHX7m9/{r8tests,r8vm,r8std,r8jq4}.log`.

## R1 · Local replay after R2–R8

All 64 deterministic comparisons passed. The two original fuzzers completed 1,000 runs each and the new differential fuzzer completed 64.
All three selected cargo-nextest cases passed, including generated trees with instrumented C.
The [local review command](../../../scripts/verify_review.sh) built the compiler, ran the removal and recovery controls, repeated the comparisons and fuzzers and confirmed the compiler digest was unchanged.
The push and release chains require the deterministic gate. See `target/review.TsZHX7m9/{after-r8,smoke-r8,r8review}.log`, `target/delivery/fuzz.04acWGHd` and `tests/hooks/test_fuzz_gate.py`.
This verifies the local review path only. Hosted pull-request enforcement remains unverified. Rerun on the final candidate.

### R13 · Source lines and conformance

PIR carries the line of unary, field, range and comprehension expressions. Native arithmetic, slices, index access, writes and list allocation now report the expression that failed. The allocation site follows nested construction and restores the caller's site when a protected call unwinds. The VM also checks the absolute value of the smallest signed integer.

`python3 -B tests/hooks/test_engine_contracts.py target/debug/prpl SourceLines` passed 14 cases through the VM and both C11 modes. All nine conformance faults reported matching positive lines in those modes, including line 2 for the 8 KB comprehension. Five native fixtures used to expect zero. The differential check now rejects a zero or different line even if someone changes the expected diagnostic. All eight conformance input tests passed.

The first complete replay found three snapshot failures after R7. The catalog now matches `testing.snapshot(value, label?)`. The next comparison passed all 167 cases and all 127 VM/C11 pairs. Regenerating the reference changed three rows to identical output. Library tests passed across the five selected crates, as did 22 integer-range and 16 runtime parity tests after fixing the recovery fixture's TOML quotes. See `target/review.TsZHX7m9/r13{build3,lines4,con4,tests,par4}.log`. These tests cover language fault paths. They do not prove source coverage of every failure internal to a host allocator.

### R14 · File grants in local packages

The same local manifest denied a read with a publishing version and skipped the check without it. The CLI now reads runtime settings for each owner. Command line, language server and browser project checks share the permission lookup. An unknown capability key, a Boolean `fs` or an unsupported level gets E050 at the manifest location. Missing grants for calls and imports get E015. The syntax guide describes read and write authority, including paths and links outside a package. This is operation checking. Directory confinement still needs operating system controls.

`python3 -B tests/hooks/test_engine_contracts.py target/debug/prpl FileGrants` passed. Eight denials ran through check, both run modes and build. Five bad manifests were rejected. A disposable parent file and symbolic link were readable with the grant on the VM and both C11 modes. The CLI replay passed 167 cases and 127 comparisons with the refreshed reference. The package, configuration, library, editor and browser crate tests passed after reconciling optional `fs.walk` parameters with both runtime implementations. The docs generator wrote 26 files from 21 passing tests and checked the result. See `target/review.TsZHX7m9/r14{build2,file,conformance,std}.log`. Browser tests here used the Rust library. A new web bundle still requires replay.

### R15 and request framing · Handler failures and Host

Initially the compiled listener returned 413 for a bad index in `/boom`. The VM disconnected and all three modes accepted HTTP/1.1 without Host. A handler fault now sends a shared 500 JSON response without source or user data. It closes the failed connection. VM execution budgets, native read conflicts and body admission retain their distinct handling.

The origin-form listeners require a single Host on HTTP/1.1 after parsing the version, even if Connection requests closure. They validate registered names, percent escapes, bracketed addresses and port syntax without DNS. HTTP/1.0 can omit Host. The loopback subset shares the C validator. See [RFC 9112 section 3.2](https://www.rfc-editor.org/rfc/rfc9112.html#section-3.2), [the Host field](https://www.rfc-editor.org/rfc/rfc9110.html#section-7.2) and [authority syntax](https://www.rfc-editor.org/rfc/rfc3986.html#section-3.2).

`tests/hooks/test_http_errors.py` exercised three cycles of 500, 413 and success per engine plus 19 Host cases. The same compiler passed eight wire tests, nine admission tests including an instrumented fiber run, five flow tests, two field tests, three connection tests, one binary body test and three validator tests. See `target/review.TsZHX7m9/r15{initial,final,style2}.log`. The replay used SHA-256 `223774882ba7795e358bca39a28d191d54265f71553f045700557d4aecf51e03`. HTTP pressure, soak and performance reports still need capture on the final candidate.

### R16 · Bounded recursion

The debug CLI previously aborted at depth 10000. Direct and mutually recursive calls now return F008 at the active call site, with an ordinary exit code of 2. Small calls still return 7. The VM library checks cleanup on unwinding and a later successful invocation on a small-stack host thread. The host limit is 512 active calls. WebAssembly has a separate limit of 64. The browser module in Node returned 7 at depth 63, F008 at 64 and 10000 and 7 again at depth one. See `crates/prpl-vm/src/eval/tests.rs`, `tests/hooks/test_engine_contracts.py` (Recursion), `web/test_web.mjs` and the local `target/review.TsZHX7m9/r16-test.log` with 53 VM library tests and the CLI replay. Rebuild the packaged browser module for final qualification.

### R18 and MIS5 · Saved generators, ranges, structured data and rendering

The owner selected a new traversal with repeated effects on every read. A saved generator retains its initial arguments. C11 opens a separate frame and pipeline counters for each consumer. The VM restores the caller's suspended consumer when forwarding a yield, and distinguishes a return in the consuming loop from a return in the generator. Completion, short reads, a zero limit, a consumer return and a fault each have independent output expectations, including the order of deferred cleanup. The same saved input feeds table, JSON and JSONL writers. The checks include a derived filter, a map, an unused pipeline and an exhausted generator. Integer slash inside a generator loop now gets E009.

A closed range retains its inclusive endpoint in PIR. The SSA, simple C, tagged C, unboxed, suspended, cap, lightweight Wasm and solver paths compare before advancing beyond the last signed value. The upper bound is evaluated once after the lower bound. The original upper-end example, empty and interrupted ranges, last-item skip, ordered waves and emitted side effects have explicit tests. Text record lookup keeps missing keys separate from bad list indices. Validation errors include the error kind. The table reader removes a single UTF-8 marker at the beginning, including before a quoted header. A later marker remains data.

The finite decimal routine is shared by hosted and freestanding C. Display and JSON choose their own tie, zero and exponent spelling. On December 23, `cargo test -p prpl-backend-c11 --test wasm_digits --locked --offline -- --nocapture` checked 22,520 finite binary64 inputs under AddressSanitizer and UndefinedBehaviorSanitizer. Display matched Rust's shortest display digits with canonical display zero, JSON matched the VM encoder, and a separate Rust float parse recovered the input bits, including signed zero. `python3 -B tests/hooks/test_value_parity.py target/debug/prpl` passed 23 tests in the VM, native and optimized native with selected sanitized C reruns. The earlier saved-stream and endpoint runs recorded 14 and 13 failing comparisons respectively. The other cases recorded 11 failures before the CSV and formatting repairs. The three backend suites in `range-providers.log` passed 39 tests, including actual V8 execution, Cranelift and bounded proofs. The local review and delivery scripts both run the value checks. The growth and budget requirements for B11 remain separate in R9. These results do not qualify the entire fourth stage.

### MIS9 expression depth and editing

The original 20,000-operator fixture aborted `check` and permitted a rewrite by `fmt`.
The parser now measures the resulting tree height, including chains built iteratively,
against the existing parser budget. Sibling expressions have independent heights.
The CLI checks the input before formatting and the editor returns no edits for a rejected document.

In `target/review.TsZHX7m9/`, `expr-before.log` records all four failures.
`expr-first.log` verifies E001 at line 2 from `check`, `fmt`, `fmt --stdout` and
`fmt --check` with unchanged bytes, and a 64-operator program on the VM and both C11 modes.
`expr-depth-tests.log` exercises prefix, suffix, binary and nested depth plus independent
siblings. `expr-core.log` passed 117 syntax, editor and CLI tests. `expr-replay.log`
confirms the editor clears the diagnostic and resumes formatting in the same session,
both formatter contract tests, hook wiring, scope and strict OpenSpec validation.
The 437 runtime, checker, PIR, optimizer and C11 tests in `range-complete.log` passed.
The five rustdoc targets there saw inconsistent dependency artifacts during the rebuild.
All five passed on a consistent build in `expr-replay.log`. `expr-style.log` passed
ownership, length, complexity, workspace Clippy and native formatting.

### MIS2 text repetition

`tests/hooks/test_value_parity.py Repeat` recorded 14 failed assertions in
`target/review.TsZHX7m9/repeat-before.log`. Both engines silently limited the
count to 100,000. The VM also missed the byte charge in `mem.limit`.
Both now check representable UTF-8 byte length first and fill one allocation
by copying complete repetitions. Empty input and nonpositive counts produce
empty text. An impossible byte count raises F008 at the call.

`repeat-first.log` passed the VM, C11 with and without optimization and
ASan/UBSan for two million ASCII characters, 100,001 Unicode repetitions,
a 3 MB success, 8 KB failures and recovery. Both 2^31 and the largest
signed 64-bit repeat count overflow for a two-byte unit before allocation.
`repeat-targets.log` passed the 100,001-count, Unicode and line-2 overflow
controls via the ESP32-C61 freestanding host adapter, a browser module
in V8 and LLVM. `repeat-style.log` passed the standards and lint checks.
Exact budget boundary equality for all allocations stays open under R9 and MIS8.

## MIS3 and MIS4 · Regex matching and diagnostics, December 23

The [regex suite](../../../tests/hooks/test_regex_parity.py) initially recorded 48 failures and seven errors in `target/review.TsZHX7m9/regex-before.log`.
Separate tests found six file search failures in `regex-search-before.log` and three reverse case equivalence failures in `regex-alias-before.log`.
Both matchers now consume Unicode scalar values and preserve UTF-8 byte offsets.
They use one [alphabet and flag policy](../../../crates/prpl-constants/src/regex.rs), including the C tables generated at build time.
The [design notes](../../../docs/dev/REGEX_ENGINE_RESEARCH.md) describe scope, word characters and case equivalence.
Malformed patterns and exceeded limits give F010 at the call. Tests include literal and computed patterns, prior output and recovery.
The file search checks include 300 matches on one line, several patterns, word and column positions and invalid input with an empty file list.

The 14 groups passed in `nul-5.log` with VM, plain and optimized C11, selected sanitizer runs, browser and LLVM checks and the documented embedded exclusion.
The cache comparison in that log passed with eight lanes. The full cache used 1,579,910 bytes against 12,638,240 with the old cache organization and current matcher. Each lane still used 196,640 scratch bytes.
`regex-alias2.log` also checked single scalar case folds. `regex-final.log` includes the Rust and CLI suites.
On this host the pinned two-core [search comparison](../../../benchmarks/grep_rg/search_times.py) recorded seven measured runs per case in `regex-perf2.json`. Alternation took 87.42 ms at the median, compared to 32.15 ms for ripgrep. The common literal took 58.29 ms, above its 50 ms target. These are development results on the repository corpus. Stage 8 still requires its own paired controls and acceptance runs.

## MIS6 and MIS7 · JSON, text and Board keys, December 23

[JSON and Board checks](../../../tests/hooks/test_json_text.py) exposed 16 initial failures in `nul-before.log`.
The [request suite](../../../tests/hooks/test_nested_validation.py) recorded 12 failures in `nul-web-before.log`.
JSON strings retain their token kind across nested validation and Board storage. An explicit conversion to text allows ordinary text conversion.
The parsers distinguish an escaped U+0000 from a raw invalid zero byte. The text, record and Board operations carry byte lengths through case conversion, search, formatting, keys, copying, interning and projection.
Board enumeration sorts by key across all three storage policies.

`nul-extra5.log` exposed loss of JSON token kind in the VM's shared text pool.
`nul-7-before.log` exposed a difference in skipped nonfinite numbers and a field-name truncation in the log path with synthetic fields.
`nul-8.log` passed all 15 JSON and Board groups and five log groups, including the shared-byte case, finite numbers, nested keys, sorted replacement and reinsertion.
The text function and round-trip tests also ran under V8, LLVM and the host embedded ABI. Selected cases ran with ASan and UBSan.
`nul-storage-san4.log` passed the scope matrix, arena and signed storage harnesses.
`nul-web-4.log` passed all seven validation groups and `nul-web-5.log` passed the extended request cases in both buffered and streaming modes across six configurations.
`nul-6.log` passed 231 Rust tests. `nul-style-8.log` passed standards, workspace Clippy, native formatting, hook checks and strict OpenSpec validation.
These results cover the stated tests. The full Stage 4 replay and release qualification are separate requirements.

## Stage 4 provider and replay checks on December 23

Task 1.50 follows the B2 and B3 repairs. The compiler provider tests live in `tests/hooks/providers`, `test_engine_contracts.py` and `direct_pir.rs`.
In `target/review.TsZHX7m9/g4-cli-before.log` the direct integer runner accepted record operations and printed zeros.
The Cranelift adapter now checks eligibility and rejects unsupported bindings, expressions and writes. The VM tier preserves the program.
`providers1.log` also showed that the kernel probe needed a mutation declaration to reach provider validation.
`g4-check-order.log` used `python3 -B tests/hooks/test_engine_contracts.py target/review.TsZHX7m9/prpl-g4-2 -v ValueProviders`.
The compiler SHA-256 was `6b87366955e743d304cc8045e0b720d135f02e5e80080af236c13306a6eddcac`.
Record updates gave 20 and the original fields each stayed 1. Text comparison and join gave `zebra`, `aa` and `ab猫`.
These answers matched on the VM, both C11 modes, LLVM, V8 browser Wasm and the host C61 ABI.
The four GPU formats rejected the three unsupported kernels in each mode with E022. This checks diagnostics only.
`g4-style4.log` records `cargo test --locked --offline --message-format=short -p prpl-pir --test parameters -p prpl-backend-cranelift --test direct_pir --test jit_and_repl` with 18 Cranelift tests and one PIR ordering test passing.
The two complexity failures in the same log were repaired by extracting parameter verification and generator scope exit.
`g4-style5.log` passed the repeated standards, workspace Clippy with warnings denied and native format checks.

Task 1.287 remains open. The following cases extend the release regression set.
All log names in this section are relative to `target/review.TsZHX7m9`.

- MIS6.U1 belongs to VM record validation. In `g4-combined.log` only `examples/account_types/main.prpl` failed among 127 suites.
  The VM failed to recognize a decoded text field as text in a record union. `eval/pattern.rs` and related readers now accept that representation.
  Both `g4acc2.log` and `g4-check-order.log` passed the seven account cases across the four engine and memory combinations.
- T2.D1 belongs to PIR and C11 parameter binding. A failed earlier bound must prevent the next default from printing.
  T2.D2 covers references to earlier destructured fields in defaults. The old native build failed to compile these references.
  `param_setup_ends` records the guards and bindings associated with each argument. The function emitter processes them in order.
  A generator runs this prologue once per fresh traversal, including defaults and rest arguments.
- B11.G1 belongs to `emit_coro.rs`. The old native path postponed loop cleanup and closed an inner source before its most recent consumer cleanup.
  Cursor and defer actions now unwind in reverse order at each surviving scope boundary, including early cancellation and loop control.
- `g4-more-baseline.log` and `g4-san-before.log` record the earlier compiler output. `g4-san-after1.log` passed the seven focused groups with the compiler above.
  The commands used `python3 -B tests/hooks/test_json_text.py target/debug/prpl -v DataRules.test_decoded_text_in_record_union`,
  `python3 -B tests/hooks/test_value_parity.py target/debug/prpl -v Streams.test_source_fault Streams.test_local_defer_on_each_read Streams.test_nested_cleanup Streams.test_generator_exits Streams.test_parameter_setup_on_first_pull`
  and `python3 -B tests/hooks/test_types_review.py target/debug/prpl -v Parameters.test_parameter_setup_order`.
  Faults were F004 on lines 4 and 7 or F005 on line 5, with the expected preceding output. Two early cleanup programs also passed ASan, UBSan, LLVM, V8 and the host embedded ABI.
- B11.G2 remains open for nested shadowing in saved frames. `g4-more3.log` showed `[3, 3]` in native and `[3, 2]` in the VM for `genshadow.prpl`.
- T2.G3 remains open for mutable generator arguments. `genm.prpl` in the same log changed a caller before the first pull in the VM and produced conflicting C signatures in native.

Input SHA-256 at this replay

```text
34d63a713486221aa15585263d6baaf995398b23b2abaa4c4c92a5f0df688934  tests/hooks/providers/record.prpl
b411d2375807f8ddd1c6a7518ea15ad601ba404b9155ee7aa26006d5cc5ddf18  tests/hooks/providers/text.prpl
e48974bd3fd68bbc0e9628f775bc55a1f1ca661bc99e4f06c8c06240bd634208  tests/hooks/test_engine_contracts.py
fea3ed1d97e76129a140dcc2dd4da2293298aa66c9143bdfdc6a8f4abf2aaea5  crates/prpl-backend-cranelift/tests/direct_pir.rs
8034de1ccab5d6651081b14ed199e16a40257c7602684c2600702c2ccd2c4f8d  tests/hooks/test_types_review.py
b68b13ed5b41bffa294a4990eb93bb7d821dd47ca49bd188140e60454676f631  tests/hooks/test_json_text.py
44642916ffc2708c8896a57ebcfb128f7f0edd0244a4d4afb56770eb179df2d6  tests/hooks/test_value_parity.py
```

## December 24 · Stage 4 replay in progress

The 45 sections remain in scope on local main. Stage 4 (1.287) depends on 1.284–286.
The following local replays in `target/review.TsZHX7m9/` extend the comparisons.
They do not qualify a release, physical hardware or a device driver.

- **B11.G2 and B11.G4**. In `g4-more3.log` through `g4-more5.log` a nested binding overwrote the outer value, a record iteration pattern failed to parse and a list iteration binding was missing in generated C.
  The syntax parser now disambiguates record patterns. PIR lowering in `lower/slots.rs` resolves lexical identifiers before creating coroutine frames and lowers destructured iterations to the existing pattern binding. `g4-shadow1.log` and `g4-shadowtests.log` show independent outer and inner values, the expected `[3, 2]` traversal, patterns, captures and rest arguments across four test groups.
- **B11.G5**. In `g4-providerfault1.log` division by zero trapped outside PRPL on V8 and the host ESP32-C61 ABI. `g4-late-before.log` showed twelve instances of registrations after the first fault. On targets where the fault handler returns, the C arithmetic and index helpers now return before the invalid operation and `emit_coro.rs` ends the step before any further statement. `g4-late1.log` covers division, remainder, three overflow cases and invalid indexing, preserving the source line and running only registered actions.
- **B11.G6–G7 and T2.D3**. `g4-both-before.log` showed a lost cleanup fault or a primary error replaced by a later one. VM statement unwinding and C unwind frames now isolate each cleanup, run the remainder in reverse order and keep the first fault. Parameter checks stop before later defaults. The initial sanitizer replay (`g4-san-late.log`) caught a GCC clobbered-counter warning. Emitting each registered bit in reverse order removed the counter across `setjmp`. `g4-both1.log`, `g4-san-late2.log` and `g4-c11-6.log` passed the fault and cleanup cases, ASan and UBSan, and 35 C11 tests including both books and conformance.
- **T2.M1–M3** remain under replay. `g4-inner-before.log` and `g4-inner-before2.log` show a stale mutable argument after a nested call, a later write after a fault, lost writeback through pipes, and changed earlier read-only arguments. The VM call path and C value emitter are being checked against S-SYN-10, S-VAL-5 and S-STR-3. T2.G3 is still pending the mutable generator decision.

Commands for the focused checks

```sh
python3 -B tests/hooks/test_value_parity.py target/debug/prpl -v Streams.test_shadowed_frame_values Streams.test_iteration_patterns Streams.test_saved_arguments
python3 -B tests/hooks/test_types_review.py target/debug/prpl -v DataRules.test_shadow_initializers
python3 -B tests/hooks/test_value_parity.py target/review.TsZHX7m9/g4-build/debug/prpl -v Streams.test_failing_cleanup Streams.test_source_stops_on_fault
python3 -B tests/hooks/test_engine_contracts.py target/review.TsZHX7m9/g4-build/debug/prpl -v Cleanup
python3 -B tests/hooks/test_types_review.py target/review.TsZHX7m9/g4-probes/debug/prpl -v Mutable.test_nested_argument_mutation Mutable.test_argument_fault Mutable.test_piped_mutation Mutable.test_ordered_snapshots
```

Input SHA-256 at this checkpoint

```text
e77a0a8a875c8c628cc8eaf0ccb2d79284c979b5eabc4dc82963d133edd4fc26  tests/hooks/test_types_review.py
7b4768341baa5baede43da42a16b3f0eeb3ae44524171be2f444700c3ad781ca  tests/hooks/test_value_parity.py
8a0ee4ca1213472e86a19888f4fc06434def4c42fd1f189f4861e9e0463fe8f7  tests/hooks/test_engine_contracts.py
ef2ca6bb1b5a22b8015f53e8a3b6bc3c3fcad8e8311b6c8082b535b25f35e0e2  target/review.TsZHX7m9/g4-build/debug/prpl
```

Next run the full R1 review on a single compiler digest. The earlier concurrent runs had 127 suites pass on one compiler and a timeout in `examples/yesterday` on another. Keep the existing timeout and all checks. Keep release qualification, publication, Actions and writes to hardware separate from this local review.

### Argument order and mutable aliases

- T2.M1. The VM now borrows a mutable binding at call entry and evaluates ordinary arguments once in order. `add(n, bump(n))` and `add(mut n, bump(mut n))` both produce 4 from 1. A direct or forwarded duplicate mutable binding fails with E003, including through a pipe.
- T2.M2. VM pipes use the common call path. The earlier argument fault leaves `after=1` and F004 on line 9. Native calls made during unwinding on targets without nonlocal jumps skip later effects.
- T2.M3. The C emitter sequences arguments, receivers, indexed values and binary operands before later writes. Ordinary parameters preserve the earlier list contents. The VM evaluates the receiver before the method arguments.
- T2.M4. The independent expectation in `g4-self-before.log` caught a shared wrong answer. Both engines appended to a modified receiver and printed `[2, 2]` instead of `[1, 2]`. Both now exclude potentially writing operands from the self-update shortcut.
- T2.M5. Native spread arguments to `print` appeared as a single list. The PIR call lowering now retains spread markers, including in pipes. The native runtime writes exactly one space between actual arguments and a newline for an empty spread. The same fixture checks a write after a spread. The two new cases failed 13 comparisons before the fixes.

`g4-dual1.log` passed seven groups on the local candidate below. The successful cases include VM, C11 in both modes, LLVM, V8 and the host C61 ABI. The snapshot, self-update and spread cases also passed ASan and UBSan.
`g4-style11.log` passed ownership, complexity, formatting, Clippy, gate wiring, scope, strict validation and both diff checks after extracting the VM layout query.
`g4-yesterday.log` passed the isolated eight trials with the original timeout. The earlier aggregate `g4-combined3.log` correctly rejected a compiler identity change during review. A full single-candidate replay is required.

```sh
python3 -B tests/hooks/test_types_review.py target/review.TsZHX7m9/g4-build/debug/prpl -v Mutable.test_nested_argument_mutation Mutable.test_argument_fault Mutable.test_piped_mutation Mutable.test_ordered_snapshots Mutable.test_self_update Mutable.test_spread_order Mutable.test_duplicate_writes
```

```text
b57d3a058f3f79cd3364ff4b948291a85f9bd0f5cee1839f78428f736732812a  tests/hooks/mutable_arguments.py
04196ae2245858ee4360646945d40774ac95080240d5af44dec56f23bad9d8ca  tests/hooks/test_types_review.py
0703f65a0f625e0880eea315c82cb96e209a2d87224216da6702eaaf06b8f734  target/review.TsZHX7m9/g4-build/debug/prpl
be0f962dbaad4a64757c9e645cc58d7a6d6d3854e56072d560b69190645dc40c  target/review.TsZHX7m9/g4-dual1.log
```

### December 24 aggregate replay

`scripts/verify_review.sh` completed on the Linux compiler `3dd3e76188f185166490e03be378f191bb12361c41269bb03c7450fbf7a503b6`.
The final identity check passed. The log `target/review.TsZHX7m9/g4-combined5.log` has SHA-256
`4506ad98e100b5be1f403895f7a9da332afcb0fbbc18b124c15fd188f6c263ff`.
All 127 suites matched across the four engine and memory combinations, with 1,054 trials per combination.
R21 passed 36 points (`target/delivery/growth.5rljlsr7`). Generated comparisons, the policy replay,
40 value checks, 14 regex checks, 16 JSON and text checks, Cranelift execution, 22 engine contracts and
67 type tests passed. This run predates the wide integer and TLS dependency changes.
The separate T2.G3 decision remains pending. Keep 1.287 open until that case and the latest compiler pass together.

### December 24 range guards in Stage 4

The active work is the full local alpha.8 change on main. The earlier order and publication limits still apply.
Keep 1.88 and 1.287 open until their remaining checks pass. No Actions, external publication or flash write
was performed for this run.

- `target/review.TsZHX7m9/g4-r2c-before.log` reproduced silent bad writes and missing checks on
  arguments, results, collection lengths and captures. The shared type graph in `prpl-syntax/src/range_guard.rs`
  now follows aliases, fields, optional values and list items. The VM keeps those checks with captured
  bindings. PIR carries them through assignments and SSA to the native and solver backends.
- `g4-rust6.log` failed six Rust targets. `g4-guards-rust4.log` passed all 53 tests on those six targets,
  including the existing Int256 proof, direct Cranelift execution, optimizer translation validation and
  the new obligations for checked array writes. Unsupported symbolic stores report unknown.
- `g4-ranges1.log` rejected a valid nested byte-list literal. After checking nested literal shapes and
  bounds together, `g4-ranges2.log` passed nine groups and the three executions of `02_errors.prpl`.
  `types-scan22.log` passed eight controls, 167 conformance cases and 141 comparisons on the same
  local compiler `be37ba41ac014f0980ac0211ffeb3e1de3c4ea6783bf744d713fdbfc301fc9b4`.
  The corresponding 742-file check introduced no new errors relative to `types-scan0.json`.
- `g4-r2-more.log` found another mismatch for an invalid dynamic fallback and missing checks on
  destructuring, spreads and ternaries. `g4-r2-more2.log` now reports F005 on those paths with
  the original values intact. Add permanent tests and recheck dynamic scalar kinds, typed records
  in lists, compiler quality checks, and the complete review on one digest. Keep the mutable generator
  policy question pending.


### December 24 · Generator rule and inherited checks

The owner resolved T2.G3. Reject `mut` in a generator declaration and suggest a value
parameter or a shared handle. S-VAL-5 and S-STR-1 now state the rule. The failing
`g4-gen-decision-before.log` accepted the unused declaration. `g4-gen-decision1.log`
and `g4-r2-proj1.log` passed the declaration test, both argument spellings and two
reads of the original value after the caller changed. All 30 grammar blocks, 25
negative checks and the mapping of 262 rules to 134 requirements passed in
`g4-gram-generator1.log`.

The following logs are under `target/review.TsZHX7m9`.

- `g4-r2-more3.log` identified a false rejection of `Pack[]` with a nested byte list.
  `g4-ranges3.log` then passed 12 groups, including the valid record list and invalid
  first and last items. Nonmatching scalar kinds now fail before measuring a range.
- `g4-r2-last1.log` lost limits in loops and typed lambdas. `g4-r2-extra1.log` and
  `g4-r2-gen-before.log` also reproduced a missing range check on a native
  `else` return and spread replacement, out-of-range yields and lost aliases through
  callbacks. `g4-r2-extra3.log` restored F005 at the expected line in each of
  17 programs in the VM and both native modes. The generator test pulls the valid
  prefix without evaluating the invalid suffix and checks cleanup on both traversals.
- `g4-ranges4.log` passed all 18 groups then present, including sanitizer,
  C61 host ABI, LLVM and WebAssembly checks. `types-scan24.log` checked 742
  inputs with 595 clean and no new errors relative to `types-scan0.json`. The 167
  conformance cases passed. `g4-r2-proj0.log` then exposed four more misses
  on index, slice and pipeline copies. `g4-r2-proj1.log` passed that new group.
- `g4-rust7.log` failed a Cranelift test whose expected string contained digit
  separators. Formatting the independent `i32::MIN` expectation restored all
  12 direct tests in `g4-r2jit.log`. `g4-guardstyle13.log` passed the Rust and
  native formatting, workspace Clippy, ownership, complexity and diff checks.
- Replay the complete review, including all 19 range groups, without changing
  the candidate. Keep 1.88 and 1.287 open until that review and the Rust suites
  agree. Local main remains the only checkout. No release, Actions or device
  firmware change is authorized by this replay.


- `g4-rust8.log` completed 664 checks in ten crates before the index and
  slice follow-up. On CLI `7bca4d7e96a89b6848492eaad855aed3f22ea9443cdbdb7eacc14ba1f6761462`
  the next `g4-combined6.log` passed all 4,216 trials, 36 growth points and
  both generated parity tests, then stopped at the locked fuzz workspace.
  The workspace still referenced the old TLS stack and lacked the wide
  integer dependency. Refreshed `fuzz/Cargo.lock` using offline Cargo metadata,
  then checked it with `--locked --offline` (91 packages). Review 7 and
  Rust replay 9 started from this correction on December 24.


### December 24 at 05:23 UTC

The seventh full run passed 4,216 engine comparisons, all 36 growth points, generated parity, the
bounded fuzz runs and the policy suite. The 40 value comparisons, 19 write tests and 14 regex tests
passed. It stopped in `test_decoded_and_plain` on all three engines. The sentinel `-1` was outside
the declared `int(0,9)` success type. Every mode reported F005 at line 13, as required for that fallback.
Retain the failing expression as a negative control. Test the quoted JSON number with a legal sentinel
of 9, then a numeric token producing 1. Both focused tests passed on all three engines.
The complete review restarted at 05:23 UTC as `g4-combined8.log` with compiler
`62e4ae5705a71f99fe197091e23204c41c6aede2f44de5a5ba90ebfd6f57f859`.
Keep the stage open until its final digest matches.
