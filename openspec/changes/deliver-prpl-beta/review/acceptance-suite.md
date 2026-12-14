# End-to-end acceptance suite for alpha exit

[Decision](beta-readiness.md) · [Benchmark protocol](beta-benchmark.md) · [What actually ran](verification.md) · [Runtime](runtime-bench.md) · [Delivery and tools](workflow-bench.md)

**Build and run this suite during alpha. Use beta to polish and repeat it.**
This is a review specification with executable examples and measured inputs. It has no effect on existing test runners.
The project already has valuable conformance, formal, runtime, browser and package tests.
Connect those tests through the same installed compiler, evolving examples and independent expected results.

## What to count

- The [scenario index](scenarios.csv) covers 114 named scenarios and seven requirements without scenario headings.
  Paths start here. The proposed case IDs map each row to the register below. R01–R16 belong to the change. R17–R72 belong to existing specifications.
  Read each WHEN and THEN at the linked location. Keep every clause in the enclosing requirement.
- [Surface inventory](surface.csv) names 295 entries at `491479d3`. Its source paths start at the repository root.
  It includes 28 advertised commands plus `config` and `diag` from dispatch, 18 decorators and 24 imports.
  It also covers 47 built-ins, 102 module members and 74 core members.
  Concurrent additions to the checkout need a fresh inventory on the next candidate.
- A probe line points to a recorded row in [probes.csv](probes.csv), including its header in the line count.
  The first pass covered 74 core, 51 module and 26 built-in entries.
  [Follow-up trials](effects.md) exercise 71 more entries. Live HTTP measurements cover the server.
  Agreement compares recorded responses. It cannot certify either response. Blank fields carry no execution claim.
- Also freeze the [167 expectations](release.md#conformance), [program list](workloads.md), package examples, flags, generated titles, targets, versions and demos.
  Discover new files and declarations from the candidate. A missing, duplicated or unexplained entry fails inventory reconciliation.

A suite case combines family, fixture, scenario or symbol, engine, target, configuration, input size and control.
For example, `B07a/06_memory_backends/fixed_slab/linux-x64/c11/unsupported` must reject with E049.
Its paired recovery changes only the supported list and must compute 2870 using the requested allocator.
Preserve separate receipts for positive, negative and recovery steps. No result can fill two engine cells.

## One product journey with a checkable answer

Use an evolving settlement report to connect the [payments workspace](../../../../examples/21_payments_workspace/), HTTP service and scanner.
Keep existing examples runnable independently. Add this walkthrough as a companion during alpha.
It tests whether someone can take a working program between tools and keep its meaning.

| Step | Fixed input and action | Independent result and recovery |
| --- | --- | --- |
| 1. Learn and edit | Open an editable book link. Sum cents 125050, 200 and −50 in a checked function. | 125200. Introduce text into the integer update. Diagnose the exact assignment and restore without losing edits. |
| 2. Install and reproduce | Download a candidate to an empty host. Verify bytes, install, initialize, paste that function, format twice and run. | Browser, VM and native agree. A corrupted update leaves the last executable working. |
| 3. Package and test | Move the function into an exported library. Call it from the real app and all three test tiers. | Removing the negative entry changes 125200 to 125250 and fails the affected tests. Restore and replay offline. |
| 4. Ingest | Read records A=125050, B=200, C=−50, duplicate B=200, D missing cents and malformed JSON. Deduplicate by ID. | Six inputs equal three accepted, one duplicate and two rejected. Sum 125200. Escaping A as a Unicode escape changes nothing. |
| 5. Bound memory | Repeat with 1,000 disjoint ID prefixes. Keep the final 100 accepted entries. Partition in input order across workers. | 6,000 inputs, 3,000 accepted, 1,000 duplicates, 2,000 rejected, total 125200000. Ring length 100. Verify each retained ID. |
| 6. Interrupt and resume | Stop a worker after persisting batch 500 and before its acknowledgement. Resume the last durable checkpoint twice. | After 500 batches the sum is 62600000. Final ledger has exactly 3,000 distinct IDs and one durable result per ID. |
| 7. Serve and persist | Submit one batch by HTTPS. Roll back a transaction for another 200 cents. Restart and read through a second client. | Ledger, client, database and trace agree on 125200. A repeated request with the same ID cannot double charge. |
| 8. Debug and deliver | Break before the credit. Inspect state, step, sign the package and consume it in a second project. | The balance changes only after stepping. A changed archive fails offline verification. Restoring the original reproduces the report. |
| 9. Upgrade and teach | Narrow an exported bound, propose a patch, then correct the version. Regenerate docs, benchmarks and demos. | Reject the under-bump. Resolve both major versions separately. A new learner reproduces the original sum from the installed release. |

The deduplication and rollback rules above belong to the proposed example.
Keep its arithmetic separate from the existing payments example, whose observed net is 124737.
Use an independent integer ledger and a byte-indexed error list. Hash the sorted accepted IDs and rejected positions.
Generate the expected files before invoking PRPL. Keep expected hashes outside the writable test output directory.

## Case register

Each row specifies a reproducible test family. Expand enumerated inputs into individual cases.
Stage numbers refer to the current [local release script](../../../../scripts/verify_release.sh).
Keep the protocol's [common metrics and comparison rules](beta-benchmark.md#how-to-measure-and-publish) for every timed row.
The last column names more evidence. It does not report a pass.

### Language and compilers

| Case | Fixture and operation | Pass condition, negative control and recovery | Stage and evidence |
| --- | --- | --- | --- |
| B01a | Generate 100, 1,000 and 100,000 lines with comments, raw braces, Unicode, unified ranges and empty slices. Run parse, fmt, fmt --check and AST JSON. | Canonical second pass has identical bytes and the same syntax tree without spans. Reject a reserved keyword and semicolon. Repair just the token. | 1, 3. Bytes/s, peak RSS, source ranges. |
| B01b | Run [frozen fixtures](release.md#conformance) and every book snippet through the canonical grammar, parser and editor grammar. | Resolve the seven named discrepancies explicitly. No silent skip or fixture rewrite. Restore deleted input and reconcile totals. | 1, 2, 6. Expected, discovered, executed, accepted. |
| B02a | Replay [level and type probes](contracts.md) at levels 1–3. Test ports 0, 1, 65535, 65536 through literals, aliases, arguments, fields, mutation, imports and returns. | Only 1 and 65535 satisfy the range. Reject invalid writes even on dead paths. Use the same rule after inlining. | 1, 3. Diagnostic code, span, expected fix and process status. |
| B02b | Extend examples 02b, 03, 04 and 11. Add and subtract 6 m and 2 m. Permute record order, enum branches, shapes, defaults and overloads. | 8 m and 4 m. Reject unlike units, bad shapes, ambiguous overloads and missing cases. Restore a complete branch and compare layout. | 1, 3. Value, inferred type, erased representation, compile time. |
| B02c | Call a generic identity over nested lists, closures and recursive variants. Use present, absent and error results with destructuring. | Preserve captured values and narrow each branch. Reject an unchecked error and an invalid mutable conversion. Recheck after a signature edit. | 1. Specialization count, stack depth, diagnostics. |
| B03a | Import a private symbol, deny one required capability and send tainted input through a wrapper. Repeat check, sec, run, test, build and editor validation. | Enforce rejection before effects, including cache hits. Export the symbol, grant only the needed capability and validate the input. | 1, 4. Exact codes, no side effects, graph and override reasons. |
| B03b | Use every decorator in [surface.csv](surface.csv) at its required level and below. Add custom expansion, layered overrides and a step-budget boundary. | Preserve argument order and call count. Reject forbidden effects, unreasoned exceptions and excess expansion. Removing the invalid override restores output. | 1, 4. Expanded form, steps, policy IDs, elapsed time. |
| B03c | Run all 16 existing STRIDE controls and negative policy fixtures with the candidate. Include dependency, license, sanitizer and secret-policy failures. | Each intentional failure stops its boundary. Repair the fixture and recover. Confirm logs contain no fixture credential values. | 1, 4. Control IDs, reports and sanitizer exits. |
| B04a | Build [matched programs](fixtures.md) cold, unchanged, after a comment, body, signature, dependency and flag change. Reverse each edit. | Restored output matches an independent clean build. Reuse unchanged work only. Reject corrupted cache entries and recover by recompiling. | 1, 5. Wall time, CPU, peak RSS, invalidated units and cache bytes. |
| B04b | Expand decorators, lower generic calls to typed PIR and compare optimized and unoptimized versions. Inject a known-invalid rewrite into the validation fixture. | Independent values, faults and effects agree. Validator rejects the bad rewrite and accepts its reversal. | 1. IR digest, pass timings, solver result, counterexample. |
| B05a | Run frozen and generated programs on VM, C11, Cranelift, LLVM scalar and SIMD, WASI and browser where supported. | Check independent stdout bytes, stderr, status and source location. An unsupported feature must diagnose explicitly. A forced result difference must fail comparison. | 1, 3, 6. Per-target case counts and first difference. |
| B05b | Exercise NaN, signed zero, numeric limits, recursive calls, unaligned data and vector lengths 0, 1, lane−1, lane, lane+1. | Apply each specified numeric contract. Reject stack exhaustion predictably, reset and rerun. Match scalar tails and cross-host float bits where required. | 1, 5. Exact bits, error, instructions, cycles per element. |
| B06a | Expand all 223 built-in, module and core declarations into valid, empty, singleton, large and wrong-type cases where applicable. | Reference output and type agree. Invalid arity and receiver fail. Verify effects through independent files, rows and calls. Repeat after restoring valid arguments. | 1, 3. Per-signature pass, failure, missing and unsupported counts. |
| B06b | Import all 24 modules. Compare catalog, actual lookup, completions, generated docs, package signatures and runtime dispatch. | Explain every entry, including map, set, buf, once and pool. Reject a misspelled member. Verify the suggested member actually runs. | 1, 2, 6. Missing and extra names per consumer. |

### Runtime and distributed execution

| Case | Fixture and operation | Pass condition, negative control and recovery | Stage and evidence |
| --- | --- | --- | --- |
| B07a | Replay [nine configurations](runtime-bench.md#configuration-and-execution) through all six commands, then tests and packaging. Include cluster overrides and nested limits. | Valid configurations return 2870. E045 and E049 block invalid combinations everywhere. Restore settings and prove allocator selection per owner. | 1, 3. Actual owner events versus profile and trace. |
| B07b | Repeat [allocator batches](replay.md#allocator) across 16, 64, 255, 256 and 257 bytes, tree, slab, fixed slab and auto. Exhaust and reuse the pool. | Check every payload. Fixed slab rejects excess without fallback. Auto selects the documented class. A released slot becomes reusable. | 1, 5. ns/op, resident bytes, selected class and wasted bytes. |
| B07c | Exercise nested scopes, child adoption, returns, yield, pinned FFI buffers, manual pool release and isolated owners with both offset widths. | Caller values survive. Shared transfers avoid copies. Isolated transfers validate ownership. Invalid transfers fail. Scope cleanup restores baseline and wipes protected bytes. | 1, 9. Copies, pages touched per exit, live owners, wipe verification. |
| B07d | Alternate hot and cold paused regions and board versions under a constrained budget. Add pinned, active, no-file and no-spill controls. | Match unconstrained bytes. Never exceed the configured budget on reload. Preserve protected regions. Restore storage and replay without stale values. | 1, 5. Eviction order, disk bytes, p99 and p99.9 pause, errors and RSS. |
| B07e | Repeat equal tree batches for 10,000 resets. Push 1,000 through five million ring items. Compare capacity 1, 100 and 4096. | Verify every retained value, bounded pages after warm-up and no accumulating live memory. Trigger typed MemoryError and reuse the process. | 1, 3, 5. Page slope, host peak, live bytes and time per reset. |
| B08a | Replay 08–10 with cap 1, 2, 4 and 8. Barrier-start work and delay the earliest result. Switch scheduler and core count. | Output order holds. Measured simultaneous workers respect cap and show overlap where promised. Inject a failing round and verify pending work stops. | 1, 3, 5. Overlap timeline, queue depth, fairness and completed tasks. |
| B08b | Take 0, 1 and 10 elements from a generator. Stop early, cancel a blocked consumer and fail inside nested defer scopes. | Exact pull count and cleanup order. No orphan handles. Reopen files and repeat. Reject unbounded growth under zero-storage rules. | 1, 3. Pulls, cleanup count, open resources and cancellation latency. |
| B09a | Run 14 and cluster_pipeline locally, across two containers and three nodes. Capture negotiated transport. Interrupt before and after checkpoint acknowledgement. | Compare partition IDs, totals and ordered digests. Reject incompatible or damaged checkpoints. Resume valid state twice without duplicate effects. | 5, 9, 10. Lost and duplicate IDs, retry count, pause and recovery time. |
| B09b | Repeat the [missing-work cases](ingestion.md) with absent input, unavailable worker, midstream loss and a real empty file. Restore each dependency. | Only a real empty input produces successful zero work. Enforce a configured deadline. Return typed failure or complete the exact ledger after retry. | 9, 10. Deadline, status, committed rows and remaining processes. |
| B09c | Run 15 and the settlement journey with telemetry off, buffered and streaming. Slow and disconnect the collector. | Parse exported spans independently. Preserve parent links and owner attribution. Count drops. Reconnect without blocking application progress or changing results. | 5, 9, 10. Trace IDs, received spans, CPU overhead and buffer peak. |

### Tests, tools and package management

| Case | Fixture and operation | Pass condition, negative control and recovery | Stage and evidence |
| --- | --- | --- | --- |
| B10a | Use the [tier fixture](replay.md#tests-and-documentation). Run all, each named tier, an absent tier and a misspelled tier. Compare native, VM and memory selections. | Exactly one expected test per tier. A required empty tier or invalid selector fails. Removing and restoring f.txt changes only the integration outcome. | 1, 3. Selected test IDs, real engine, backend, seed and counts. |
| B10b | Record a multiline snapshot with blank lines. Change one byte, run in check mode, restore, then explicitly update a disposable copy. | Drift fails without writes. Update changes only the intended snapshot. An unchanged rerun is byte-identical. Count executed production statements separately. | 1, 2. Snapshot hashes and covered statement IDs. |
| B10c | Mutate the starter's actual greeting, HTTP handler and each new example. Seed a surviving mutation and a zero-mutant package. | Real behavior change fails. Count killed, survived, invalid, timed out and excluded separately. Zero eligible mutants cannot earn 100%. Revoke unjustified exclusions. | 1, 3. Mutant IDs, denominator, exclusion reasons, build count and duration. |
| B10d | Run grammar fuzzing, generated program differential tests and CLI type fuzzing with multiple saved seeds. Replay a minimized mismatch twice. | No unexplained divergence, crash or timeout. Preserve input and seed on failure. Corrected behavior must pass the minimized fixture and its neighbors. | 1. Generated, accepted, executed, distinct paths, failures and CPU hours. |
| B10e | Prove true, false, overflow and undecidable or timed-out controls. Repeat across solvers and UI. Corrupt a proof certificate and use negative IR examples. | Check counterexamples by execution. Distinguish sampled, proved, refuted and unknown. Bad certificates and invalid IR fail. Restore the known-valid chain. | 1, 6. Solver/version, limits, proof digest, replay exit and trials. |
| B10f | Exercise table rows, 100 seeded property runs, assume, probe budgets, mocks, temp directories and an E2E child via testing.run. | Reproduce failing seed and assert real trial count. Reject forbidden unit effects. A child kills its active mutant and contributes production coverage. Restore and replay. | 1, 3. Actual trials, effects, child exit, cleanup and merged coverage. |
| B11a | Compare every command in [the inventory](surface.csv) with help, man, Bash, Zsh, Fish and PowerShell completions. Include config, diag, about and learn. | Valid commands agree on syntax, version and attribution. Missing operands and invalid options produce actionable diagnostics. Verify the corrected command. | 2, 3, 11. Exit, separate streams, JSON schema, stale names and startup ms. |
| B11b | Initialize a project twice, preserve a user file, enter a REPL, define x=7, submit a type error, print x and restart. | No unintended overwrite. State survives failed input and clears on restart. Test end-of-input and interruption. Repeat the documented lesson without a checkout. | 3, 11. Time to first answer, preserved hashes, session memory. |
| B11c | Exercise E003 repair, canonical fmt, AST JSON, shake, sec, profile and sig on a small app and payments workspace. Remove a referenced declaration. | Fix only the intended span. No second edit. Reachability and signatures match exports. Report the missing symbol and recover after restoration. | 1, 3. Edited bytes, retained names, diagnostic ranges and signature token count. |
| B11d | Run [eleven seeded spell errors](workflow-bench.md#spelling-and-safe-edits), 100 and 1,000 files, inline exclusions, dictionaries and forbidden words through CLI, audit and LSP. | Every intended span appears once. Protected strings, URLs and code remain byte-identical. Invalid target cannot produce a clean gate. Repair and rerun. | 1, 2, 6. Precision, recall, incorrect edits, eligible file count and latency. |
| B11e | Repeat input/inpt collision, shadowed locals, exported callers, UTF-8 comments and a read-only second file with spell --fix. | Preserve binding identities and output 3. Refuse the unsafe edit atomically. Remove the collision and verify a valid rename plus idempotent second pass. | 1, 3. Per-file hashes, diff, calls resolved and VM/native results. |
| B12a | Resolve a diamond requiring c 1.1 and 1.3 with 1.9 available, plus geo majors 1 and 2. Reverse traversal, vary graph size and remove a required version. | Choose c 1.3 and both geo majors. Emit stable locks. Fail unsatisfied resolution and recover from the restored index. | 1, 11. Graph digest, lookups, cold and cached resolve time. |
| B12b | Replay [payments](workflow-bench.md#package-resolution) from workspace root, member and unrelated CWD. Edit only a transitive leaf in a second graph. | One workspace lock supports all frozen offline builds. Exact net 124737. Reject changed content without lock mutation. Restore and rebuild offline. | 1, 3, 11. Tree, lock and executable digests, network request count. |
| B12c | Use isolated path, Git branch, release tag, monorepo subfolder, mirror and private registry fixtures. Change a remote branch after lock. | Pinned revision remains fixed. Warm cache works offline. Cold miss fails explicitly. Restore the mirror and hydrate once. Use test-only credential placeholders. | 1, 11. Resolved revision, cache hits, bytes fetched and redacted events. |
| B12d | Freeze tls@1 at 1.4.2 with and without reason. Offer a security update and introduce a conflicting higher minimum. | Pin survives ordinary upgrade. Show W004 when applicable. Reject missing reason or incompatible constraints with E053. Unfreeze explicitly and show the lock diff. | 1, 11. Selected versions, reason, changed capabilities and warnings. |
| B12e | Add denied, unlicensed and allowed transitive dependencies. Apply one scoped exception and change the version outside its scope. | E052 identifies the responsible path. Only the matching exception permits it. Compare audit, licenses, SBOM components and edges to the resolved graph. | 1, 4, 11. Missing packages, exception scope and audit time. |
| B12f | Change docs, add an export, narrow an existing input, change memory guarantees and bump a prerelease. Compare version JSON and proposed changelog. | Apply documented pre-1.0 and stable rules independently. Reject an under-bump with E051. No partial tag or manifest after failed rehearsal. | 1, 11. API delta, proposed release, clean rollback and reviewer rationale. |
| B12g | Package the actual starter and a library in disposable directories. Try a disallowed branch, missing signer, interrupted write and same-version race. | Reject policy violations. No visible partial release or overwrites. Inspect manifest, binary inclusions and test results per supported backend. Retry with a new version. | 3, 11. File list, hashes, publication states and archive size. |
| B12h | Resolve by name and version from a disposable signed static index. Clear the producer tree. Consume, build, disconnect and rebuild. | Verify trusted identity and digests before use. Reject altered index, archive or cache. Restore verified content and reproduce the exact output. | 11. Verification results, request log, consumer lock and offline output. |
| B13a | Replay LSP open, change, diagnostics, hover, completion, definition, rename and quick fixes on one and 1,000 files. Change a project dictionary while open. | Compare CLI results and UTF-16 ranges. Stale edits never overwrite newer text. Correcting input clears diagnostics and survives reconnect. | 1, 6, 7. First diagnostics, keystroke latency, unresolved symbols, edits applied. |
| B13b | Replay the [line 2 stop](workflow-bench.md#debugging), multiple files, loop iterations, step-in, step-out, exceptions and detach in VM and native modes. | Future variables and effects stay pending. Exact PRPL line, changing locals and caller frame match an external debugger. A failed launch leaves no child. | 1, 7, 11. Source maps, stack snapshots, stop latency and leaked processes. |

### Documentation, effects, deployment and adoption

| Case | Fixture and operation | Pass condition, negative control and recovery | Stage and evidence |
| --- | --- | --- | --- |
| B14a | Regenerate README, language and internals books, man page and knowledge base from the installed candidate. Break one annotated assertion and hand-edit an output. | Generation refuses the failed test. Drift check detects manual edits. Restore the lesson and regenerate twice. Match expected test IDs and bytes. | 2, 6. Lesson IDs, hashes, links, diagrams, spelling and prose results. |
| B14b | Run [all reviewed pages](experience.md) at 320, 390 and 1440 px, 200% zoom, keyboard only and reduced motion. Search and open every editor link. | No clipped controls or document overflow. Reach content before navigating a long menu. Preserve focus and the learner's input after a failed run. | 6. Screenshots, accessibility tree, tab steps, time to usable editor and broken links. |
| B14c | Run browser VM, WASM-JIT, WASI, web worker and container IDE with the same examples. Interrupt a loop and reopen a shared project offline. | Exact output and exit. UI stays responsive. Stale responses cannot overwrite current work. All named WASM fixtures must exist. | 6, 7. Download bytes, compile delay, cancel time and saved project hash. |
| B15a | Replay the [three-route server](runtime-bench.md#live-http-server). Increase bodies from zero to 1 MiB and connections from 1 to 32. Repeat with TLS and persistent connections. | Independent clients check every header contract, response and error. Cancellation and malformed traffic leave the next request usable. No lost successful writes. | 3, 5, 9. Offered rate, throughput, tails, timeouts, sockets and RSS. |
| B15b | Send GET, POST, PUT, DELETE and custom requests to a recording loopback server. Vary redirects, deadlines, certificate trust and custom headers. | Server confirms actual payload and method. Rejected certificates and timeouts cannot yield success. Trusted retry works. Preserve unit isolation and response taint. | 1, 3, 9. Request ledger, handshake time, redirects, failures and clean shutdown. |
| B16a | Use SQLite notes with 1, 1,000 and 100,000 rows, Unicode, nulls and parameters. Roll back half a batch, restart and inspect via a second client. | Exact typed and committed rows. Missing capability and unvalidated query fail before effects. Deferred close releases file resources after early exit. | 1, 3, 9. Independent dump, durable count, busy errors, rows/s and memory. |
| B16b | Repeat against live PostgreSQL with extended queries, TLS, two readers, canceled statements and connection loss. | Match reference rows and transaction visibility. Connection failure cannot fabricate results. Reconnect and verify the last committed transaction. | 3, 9. Server evidence, transaction IDs, p95, pool size and client dependencies. |
| B17a | Build [four desktop packages](release.md#delivery-and-debugging) twice in separate clean local build directories. Compare pure CLI, HTTP and database imports. | Match reproducible artifacts, metadata and expected dependencies. Pure builds omit optional symbols. Failed compilation leaves no deliverable. Rebuild cleanly. | 11. Per-archive and inner hashes, sections, symbols and static dependencies. |
| B17b | Install, upgrade, interrupt, roll back and remove from clean Linux x64 and ARM64, macOS ARM64 and Windows x64 environments. Include paths with spaces. | Detect OS and architecture. All three tools work. Tampering fails before changes. Match about, meta, help, license and site. Repeat after restoring PATH. | 11. Installer exits, previous hashes, install time and tool checks 54/54 and 40/40. |
| B17c | Compare [all subjects](subjects.csv), checksums, signed statements, SBOM and actual bytes. Substitute a stale WASM bundle with a matching local checksum list. | Fail on any stale subject, wrong builder or revision. Regenerate after final packaging and verify again from the consumer directory. | 11. Identity, artifact digest and independent verification logs. |
| B17d | Run 18_rootless_container and existing sandbox checks with minimal permissions, a denied write, a permitted write and a constrained process. | Only declared effects succeed. Re-run after the rejection. No unexpected filesystem change or abandoned container. | 4, 7, 11. Denials, file digests, cap enforcement and cleanup. |
| B18a | Link each of the seven [MCU presets](../tasks.md) and boot the matching physical board. Feed a fixed sensor sequence, reset and replay. | Verify startup, UART or RTT checksums against host arithmetic and absence of forbidden symbols. Distinguish emulation from hardware. | 3, 11. Board ID, firmware hash, flash, stack, cycles, resets. |
| B19a | Run 13 and 27 at lengths 1, 255, 256, 257 and 1,048,577 on each advertised GPU API. Include an unavailable device. | Numerical error within 1e−6 of the CPU oracle. Record real dispatch. Report fallback separately. Reconnect and verify readback. | 3, 5, 11. Device, driver, upload, kernel, readback and end-to-end speed. |
| B20a | Round-trip Python, Arrow and Parquet with sliced, nullable, empty and Unicode columns. Release the producer before reading. | Preserve schema, values and valid lifetimes. Reject invalid layouts. Retry after correction. Measure buffer sharing instead of inferring it. | 1, 3. Buffer identity, copies, peak RSS and rows/s. |
| B20b | Round-trip CSV, JSON, files and process streams with split UTF-8, quotes, missing fields, short reads and nonzero child exit. | Match an independent decoder and byte offsets. No dropped row or lost process error. Repair only the malformed record and replay. | 1, 3, 5. Rows, rejects, exit, copies and bytes/s. |
| B21a | Replay [matched grep and jq](comparisons.md) with stdin and files, no matches, rare, dense and regex cases. Include malformed input and a final line without newline. | Exact output and status before timing. Preserve shipped tool gates. Compare the same flags and bytes after repair. | 3, 5, 11. Startup, throughput, sizes, parity and distribution overhead. |
| B21b | Run [the 1 GiB fixture](ingestion.md) locally and across two constrained workers. Vary equivalent escapes and split points. | Preserve 77,807 matches and 34,235,025 total for the pinned valid corpus. Check exact reject counts on damaged variants. Restore inputs and repeat. | 5, 10. Cgroup peaks, swap, OOM, RSS, accepted IDs and elapsed time. |
| B22a | Run both pinned models against the same 50 tasks and grammar. Clear conversation state per task. Save the first output before repair. | Score check plus execution on independent tests. Report each model separately, including failures and timeouts. Keep retries outside first-pass totals. | 8. At least 40/50 first attempts per model, tokens, latency and failure class. |
| B22b | Observe five learners from a clean browser and host. Give the same error and follow-up task. Retest the corrected lesson separately. | Record unaided time to first working program and finished app against 15 and 120 minutes. Keep abandonments, assistance and all friction reports. | 2, 6, 8. Five anonymized records, recovery time, clarity rating and tracked fixes. |
| B23a | Exercise existing local hooks and release scripts on a clean disposable checkout. Remove an expected input and replace a report with an earlier revision. | Each control must stop the gate. Restore inputs and rerun. Preserve unrelated files and record empty or skipped subcommands explicitly. | 1–12. Stage exits, counts, time, candidate manifest and before/after status. |

## Integration with existing tests and delivery

Use one definition of each input and expected result across all four consumers.
The example teaches it. A regression test runs the small case. A benchmark scales it.
The delivery rehearsal repeats it from the shipped archive. Benchmark reports must identify the tested binary.

| Proposed adoption point | What to keep | What to add during alpha |
| --- | --- | --- |
| [CLI integration tests](../../../../crates/prpl-cli/tests/) and [conformance runner](../../../../scripts/run_conformance.py) | Command and diagnostic expectations, checkpoint and OTel tests. | B01–B06, B09 and B11. Repeat installed commands from an unrelated directory. Save both streams, actual target and file changes. |
| [Package tests](../../../../crates/prpl-pkg/tests/), [test runner](../../../../crates/prpl-test/tests/) and [editor tests](../../../../crates/prpl-lsp/tests/) | Existing MVS, snapshot, mutation, DAP and language server fixtures. | B10–B13. Feed the exact same fixture to the packaged CLI and compare the resulting workspace, diagnostics and paused state. |
| [C11 verification](../../../../scripts/verify_runtime_c11.sh), [cluster tests](../../../../cluster/chaos_test.py) and [interop](../../../../scripts/verify_python_interop.sh) | Existing sanitizers, model checks, fault tests and bindings. | B07–B09 and B20. Join allocator events, input IDs and external resource counts to the end-user run. |
| [Example runner](../../../../scripts/verify_examples.sh) | Existing 20-example checks and explicit PRPL_BIN option. | Discover every top-level and package example. Give each a purpose, independent oracle, negative variant, cleanup and supported target list. Include both proposed service examples from tasks 1.4 and 2.4. |
| [Benchmarks](../../../../benchmarks/) | Existing jq, grep and constrained-decoding reports. | Add compiler edits, runtime, CLI, packages, editor, HTTP, SQL and delivery reports with the same case IDs. Keep target and study receipts alongside their proposed task paths. |
| [Docs tests](../../../../crates/prpl-cli/tests/doc_gen_e2e.rs), [browser](../../../../web/e2e_playwright.mjs) and [site benchmark data](../../../../scripts/pages_assets/benchmarks.js) | Drift, links, runnable examples and local previews. | B14 and B22. Show successful and failing workloads, sample sizes, binary identity, raw data, limitations and the date of the last matching run. |
| [Deep checks](../../../../scripts/verify_deep.sh) and [release rehearsal](../../../../scripts/verify_release.sh) | All twelve existing stages and their thresholds. | B23a. Produce a machine-readable list of required and observed checks. Fail a missing receipt even when the parent command returned zero. |

## Gate order and decision rules

1. **Every affected change during alpha.** Replay its smallest independent failing case, neighbors and recovery.
   Run the owning crate, its CLI workflow, applicable examples and affected document checks. Preserve existing local hooks.
2. **Integrated alpha run.** Exercise all named cases, target variants and existing [verification requirements](../../../specs/verification-testing-and-appsec-pipeline/spec.md).
   Include long-running measurements, independent rebuilds, hardware and user studies before declaring alpha exit.
3. **Frozen alpha baseline.** Keep per-case measurements for a verified revision. Repeat with the same host class, caches and inputs.
   Keep the historical alpha.1 runs as diagnostic evidence. They include known incorrect outputs.
4. **Beta polish.** Repeat the integrated suite against the packaged candidate. Improve wording, layout, diagnostics, speed and recovery.
   Any newly discovered semantic or delivery failure reopens the corresponding finding.

### Where a successful script still needs evidence

| Current stage | Existing signal | Required corroboration for the same candidate |
| --- | --- | --- |
| 1 | Deep checks allow empty nextest discovery and condition several checks on file presence or executability. | Assert the expected test and tool inventory first. Record every unit, integration, E2E and fuzz denominator. Verify all named controls. |
| 2–4 | Docs and security use a debug binary. Example selection can depend on modification time. | Run existing checks, then repeat against the packaged binary by hash. Verify all examples and generated pages. Verify the 16 security controls. |
| 5 | Saved JSON supplies the scanner and grep verdicts. | Recompute with the candidate. Verify corpus hashes, real cap, independent outputs, trace and reference versions. Keep the 10× size rule and legacy controls. |
| 6–7 | Browser checks and a container IDE check-only invocation. | Complete a live edit, run, cancel and recovery in each surface. Record all pages, viewport widths, tool hashes and missing fixtures. |
| 8 | Reference answers run in oracle mode. | Check initial model responses and five learner records separately. Reference correctness remains a prerequisite. |
| 9–10 | Sanitized C cluster harness and chaos script. | Join live service, database, checkpoint, mixed allocator and distributed receipts to exact input IDs. Include service-specific sanitizers from tasks 1, 2 and 7. |
| 11–12 | Manifest presence, packaging verification and workspace check. | Install every artifact on its target, verify trust and identity, exercise interrupted upgrades and inspect cleanup outside the checkout too. |

### Thresholds and missing data

Preserve the [specified gates](../../../specs/verification-testing-and-appsec-pipeline/spec.md) and [change tasks](../tasks.md).
Apply the stricter rule when a task requires more evidence.

- Enforce complete traceability and conformance. The frontend, checker and PIR floors are 85% lines and 80% branches.
- Keep the 80% critical Rust and Mull floors, diff mutant controls and browser mutation campaign.
  Enforce the HTTP example's 100% requirement separately. Report every exclusion and empty eligible set.
- Keep the 14 MiB cap per scanner node, mandatory control outcomes, GPU tolerance and study targets.
  Preserve exact byte limits alongside the labels in historical reports.
- Keep every required platform, solver, engine, workload and example in the denominator.
  A blocked lab run stays blocked. A specified unsupported combination passes only through its expected rejection.
- Keep the [sampling protocol](beta-benchmark.md#how-to-measure-and-publish). Record pass, failure, blocked and unmeasured totals independently.
  Publish performance only for matching answers. Report failed attempts and timeouts beside the comparison.

**Proposed performance policy.** Establish noise using ten paired baseline repetitions on each host class.
For elapsed time, compare the candidate median divided by the baseline median within each matched block.
Use the larger of 5% or twice the median absolute baseline percentage change as an investigation threshold.
Reverse the ratio for throughput.
Investigate failed comparisons and repeat the full test on this machine. A second host is optional for diagnosis.
Reserve hard failure for existing budgets, correctness failures or explicitly approved per-workload limits.
An unbounded memory slope or lost work stays a correctness finding even if elapsed time improves.

**Evidence record.** Extend the [benchmark fields](beta-benchmark.md#how-to-measure-and-publish) with suite case, source scenario, example, release stage and owner.
Include selected and observed engine, allocator, policy, host limits, input size, seed and dependency graph.
Keep the expected and observed exit, stdout, stderr, output files, external effects and cleanup results separately.
Record a reason and follow-up for every unresolved result. Reject an empty required set, duplicate key or mismatched candidate.
Review the failing rows before any performance charts. A fast run cannot compensate for a missing platform or wrong answer.
