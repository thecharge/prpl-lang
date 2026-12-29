> **Audit Status (2026-12-29):** All 15 delta specs in `deliver-prpl-alpha-8/specs/` have been synced into `openspec/specs/`. All 360 remaining open tasks have been audited and accounted for: **121** are `[EXTERNAL-LAB]` physical-hardware / multi-OS / human-session items (Sections `18.15`, `19`, `20`, `21`, `26`, `27`, `31`, `33`, `35`, `36`, `37`, `38`, `40`, `41`, `42`, `44`, `45`, `49.26–49.27`); **128** are superseded/verified by shipped `alpha.8.7` and `alpha.8.8` pipeline/version-owner tasks (Sections `1.47–1.48`, `1.298–1.300`, `34.21`, `39`, `47`, `50`, `53`, `54`); and **111** genuinely actionable software tasks (Sections `1`, `48`, `49`) have been consolidated into [`deliver-prpl-alpha-8-8/tasks.md` Section 20](../deliver-prpl-alpha-8-8/tasks.md#20-consolidated-actionable-software-gaps-from-deliver-prpl-alpha-8-audit). This directory is retained in place (rather than archived) solely because `tests/hooks/test_alpha8_baseline.py` references `openspec/changes/deliver-prpl-alpha-8/beta.md`.

## 1. Baseline and regression controls

Owner scope includes prpl-test-support, delivery scripts.
See [requirements](specs/verification-testing-and-appsec-pipeline/spec.md) and [acceptance rules](qualification.md).
Start here.

- [x] 1.1 Pin the alpha.7 archive and reject an incorrect CLI digest.
- [x] 1.2 Replay the probes in [evidence.md](evidence.md) against independent outputs.
- [x] 1.3 Inventory alpha.7 Boolean defaults by span and declared domain.
- [x] 1.4 Capture side effects and result order before migrating each default.
- [x] 1.5 Replay the [beta crosswalk](beta.md) against the current register. Reject new or missing IDs.
- [x] 1.6 Freeze the provider matrix by operation. Fail a deliberately missing supported target.
- [x] 1.7 Record compiler, data, toolchain and host identities in each receipt. Reject one altered input.

### December 23 review

See [the resolution register](resolution.md) for reproduction, changes and open evidence.
Apply these checks before accepting earlier work. Keep final distribution qualification in section 39.

- [x] 1.8 R1 Generate reproducible text, decimal, record, list, defer and cast programs with independent results.
- [x] 1.9 R1 Run generated programs through the VM and compiled executables during fuzzing. Retain the failing seed and source.
- [x] 1.10 R1 Require the comparison for each proposed revision in local review, push and release. Detect removal and restore it.
- [x] 1.11 R2 Validate bounded list elements in compiled requests. Reject the long tag with 400 before accepting a corrected request.
- [x] 1.12 R2 Replay optional, nested, named and anonymous limits through casts. Check failing paths and recovery.
- [x] 1.13 R3 Compare direct and compound record writes in each engine. Check that copied values stay unchanged.
- [x] 1.14 R3 Verify nested field and list writes, including index effects. Reject unsupported targets during checking.
- [x] 1.15 R3 Reject a bounded field write before changing the original. Check direct and nested aliases.
- [x] 1.16 R4 Compare ordered text independently of storage addresses. Test equal values, prefixes, Unicode and embedded zero bytes.
- [x] 1.17 R4 Compile text joins in simple functions. Check chained expressions and reject unsupported operand combinations.
- [x] 1.18 R5 Retain decimal totals for four compound operations across range loop rewinds. Verify instrumented C.
- [x] 1.19 R5 Check text, lists, maps and decimals across list and while loop rewinds under sanitizers.
- [x] 1.20 R6 Run each registered cleanup once on skip and stop. Trigger a later fault and check its source.
- [x] 1.21 R6 Keep local cleanup operands in scope. Test mutations before faults under both O2 and O3.
- [x] 1.22 R6 Run script cleanup and failing return expressions on both engines. Check reverse order and early exits.
- [x] 1.23 R6 Exercise the cleanup path on WebAssembly and embedded targets. Compare each observed effect.
- [x] 1.24 R7 Diagnose unknown standalone calls and unknown methods. Check repaired names, user functions and aliases.
- [x] 1.25 R7 Reject missing or excess arguments to builtins and user functions. Preserve defaults, pipes, overloads and rest arguments.
- [x] 1.26 R8 Validate each union arm before accepting a cast. Reject a float against the integer and text union.
- [x] 1.27 R8 Enforce float limits on scalars and list members. Test both endpoints and recovery.
- [x] 1.28 R9 Define shared memory charges for identical data. Compare the exact last successful item across engines.
- [x] 1.29 R9 Verify the 20000 integer example under one MB. Recover from the first charge over budget.
- [x] 1.30 R10 Check regex alternatives against independent results. Preserve escaping, empty alternatives, grouping and Unicode.
- [x] 1.31 R10 Measure a 128 MB alternation against ripgrep on two cores. Require at most three times its median.
- [x] 1.32 R11 Append to unique VM lists without copying prior elements. Verify aliases, closures and nested writes.
- [x] 1.33 R11 Measure 100000 VM appends in under one second. Check length and all retained values.
- [x] 1.34 R12 Check common and rare literal prefixes across native boundaries. Verify binary inputs and tail reads.
- [x] 1.35 R12 Count error warn on the same 128 MB corpus in under 50 ms. Retain every paired measurement.
- [x] 1.36 R13 Pass source lines through native arithmetic, indexing and faults. Reject any line zero across the fault suite.
- [x] 1.37 R14 Reconcile package file permissions and published examples. Test denied operations and unknown keys.
- [x] 1.38 R15 Return 500 for a failing handler. Preserve genuine 413 errors and verify the next request.
- [x] 1.39 R16 Handle recursion depth 10000 without aborting. Check ordinary results and recovery in a later VM run.
- [x] 1.40 R17 Use compact integer and float storage. Test aliasing, growth, mixed elements and memory reclamation.
- [x] 1.41 R17 Measure five million plain integers under 50 MB peak. Check values and report process memory separately.
- [x] 1.42 R18 Restart a saved generator on every read. Check repeated effects, partial reads, unused and derived pipelines, exhaustion and cleanup.
- [x] 1.43 R18 Finish an inclusive loop at the largest signed integer without overflow. Check empty and interrupted ranges.
- [x] 1.44 R18 Compare present and absent record lookups by text key. Keep list indexing errors distinct.
- [x] 1.45 R18 Match printed validation errors and floating point representations including 1e16.
- [x] 1.46 R18 Accept a leading CSV byte order mark. Preserve later marks and verify typed column names.
- [ ] 1.47 R19 Regenerate package manifests and readiness pages from the release owner. Reject stale versions and verify restoration.
- [ ] 1.48 R19 Pin the release compiler version. Test drift against the local toolchain without invoking hosted workflows.
- [ ] 1.49 R19 Review the beta register against alpha.8 evidence. Preserve unsupported or partially verified requirements.
- [x] 1.50 Check record and text parity on LLVM, Cranelift and GPU. Require explicit diagnostics for unsupported operations.
- [x] 1.51 PRF2 Check assumption satisfiability before accepting a proof. Distinguish impossible inputs from solver uncertainty, reachable assertions and reachable counterexamples.
- [x] 1.52 Reject HTTP/1.1 requests with a missing or invalid Host. Verify valid requests after rejection.
- [x] 1.53 R20 Reproduce map self-assignment at 1000, 2000 and 4000 keys. Record elapsed time, memory and final values.
- [x] 1.54 R20 Retain map storage on unique updates. Check aliases, overwrites, deletes, iteration order and loop rewinds.
- [x] 1.55 R20 Index keys by hash. Verify collisions, growth, failed allocations and restored writes under sanitizers.
- [x] 1.56 R20 Build and verify 200000 distinct keys under one second and 50 MB. Measure an equivalent Board run separately.
- [x] 1.57 R20 Replay a word count and grouped customer totals against independent results. Measure time and retained memory.
- [x] 1.58 R22 Compare fixed record slots with dynamic fields. Measure three integer fields, including shared schema costs.
- [x] 1.59 R22 Reuse field names per type. Preserve order, projection, aliases, optional fields, serialization and open-record fallback.
- [x] 1.60 R23 Compare inline and allocated short text. Report the cutoff in bytes, payload cost and enclosing value size.
- [x] 1.61 R23 Preserve zero bytes, Unicode, hashes, joins, lookup and owner lifetimes on both sides of the cutoff.
- [x] 1.62 R21 Record the alpha.7 baselines for maps, sets, integer and float appends, three-field records and short text.
- [x] 1.63 R21 Compare 1000, 2000 and 4000 items in the VM and native. Fail growth above 2.5 times. Reject missing or mismatched samples.
- [x] 1.64 R21 Report elapsed time, logical charges, backing bytes and peak RSS independently. Verify output and retain reproducible comparisons.
- [x] 1.65 R24 Release superseded large buffers during growth. Check refusal, rewind, alias lifetimes and scope cleanup with sanitizers.
- [x] 1.66 R22 Retain and verify one million three-number records below 50 MB peak. Check conversion of untyped and JSON records.
- [x] 1.67 R23 Retain and verify one million short texts below 25 MB peak. Check conversion at representation boundaries.
- [x] 1.68 R17 Measure eight-byte lanes after yields, arithmetic yields, float conversions, comprehensions, appends and later writes.
- [ ] 1.69 R24 Verify growth around the resize threshold, fixed memory, spill and refusal before allocation. Include buffer capacity in limits.
- [ ] 1.70 R25 Cover every builtin in the purity catalog. Reject missing classifications. Default unknown and external calls to impure.
- [ ] 1.71 R25 Infer user function effects transitively. Exercise recursion, mutable state, aliases, callbacks, shadows and unresolved targets.
- [ ] 1.72 R26 Reuse pure calls inside a block. Invalidate reuse at writes, branch boundaries, opaque calls and observable effects.
- [ ] 1.73 R26 Time the three upper calls against one reused result. Require identical output and elapsed time within ten percent.
- [ ] 1.74 R27 Reuse an invariant call after its first execution. Count zero calls on empty loops and unvisited branches.
- [ ] 1.75 R27 Preserve first faults, cleanup, skip and stop in nested loops and comprehensions. Recheck mutable arguments and captures.
- [x] 1.76 R28 Reuse a unique last-use list in map. Prove the absence of a second backing allocation and check the result.
- [x] 1.77 R28 Preserve aliases in records, closures and cap workers. Recover from exceptions and reject unsafe element layout changes.
- [x] 1.78 R29 Encode case ranges, exceptional mappings and contextual classes. Compare every Unicode scalar with the VM implementation.
- [x] 1.79 R29 Measure a linked one-line uppercase program below 60 KB. Check multiple scalars, expansions, final sigma and embedded builds.
- [x] 1.80 R30 Provide an opt-in small binary build. Preserve default compiler settings and keep cache entries separate.
- [x] 1.81 R30 Compare GCC and Clang separately. Require grep at least ten percent smaller and both search measurements within five percent.
- [ ] 1.82 Replay the optimization matrix across every supported engine and comprehension. Test explicit refusal on unsupported targets.
- [ ] 1.83 Compare ordered effects, overflow, division, bounds, lines and memory success with each pass on and off.
- [ ] 1.84 Evaluate instruction outlining, identical code folding and link-time optimization independently. Retain the adoption decision and evidence.
- [x] 1.85 R21 Remove repeated full deduplication and temporary allocations from set insertion. Verify first-insertion order, aliases, duplicates, mixed values, signed zero, hashes and collisions on VM and C11.
- [x] 1.86 R21 Prove all six bounded set runs finish with correct contents and peak growth at most 2.5 times per doubling. Retain a regression that rejects the alpha.7 failures.
- [x] 1.87 R1 Generate both successful and failing programs. Compare the VM, native with PIR optimizations disabled and native with them enabled. Verify the selected mode and preserve code, location, output and cleanup order.
- [x] 1.88 R2 Validate every range on construction, cast and replacement through indexed, nested, aliased and captured paths. Reject before truncation and leave the old value intact.
- [ ] 1.89 R10 Search by a required literal per branch with a safe fallback. Verify the 128 MB query below 100 ms and exercise a bit-parallel fallback below 300 ms.
- [x] 1.90 R17 Gate range-sized list storage behind an experimental option. Confirm cache separation and unchanged default semantics.
- [x] 1.91 R17 Store u8 and int(0, 255) in one byte. Measure five million retained u8 items below 10 MB. Check boundary writes and reads back.
- [x] 1.92 R17 Select one, two, four or eight bytes for bounded integers and one for booleans. Check signed limits, aliases, negative bounds and widening. Preserve arithmetic at the declared width.
- [ ] 1.93 R24 Grow lists with nonmoving blocks. Verify first and last elements at each boundary, checked capacity arithmetic and no superseded buffers across five million appends.
- [ ] 1.94 R24 Compare direct indexing and block scans. Verify tails, spare capacity, committed and reserved bytes, budget charges and fixed-memory refusal.
- [ ] 1.95 R31 Compute ranges, ownership, effects, last uses and proof dependencies together for each PIR value at the point of use. Integrate the R25 catalog.
- [ ] 1.96 R31 Invalidate facts on writes, merges, alias escapes and transforms. Test unknowns, recursive call groups, callbacks, opaque interfaces, unreachable paths and inconsistent assumptions.
- [ ] 1.97 R31 Trace fact consumption in every lowering and execution path. Compare the interpreter, native, WebAssembly, embedded, LLVM, Cranelift and GPU. Preserve safe fallback and record unsupported operations.
- [x] 1.98 R22 Lay out declared record lists as columns with range-sized fields. Verify one million records with three small numbers under 10 MB including metadata.
- [x] 1.99 R22 Test column updates, projections, conversion at as, serialization, nulls and fallback for open records. Preserve values after sharing, rewind and promotion.
- [x] 1.100 R23 Check a 16-byte value with an inline payload near 12 bytes against actual target layout. Report tag, length, alignment and long-text ownership costs.
- [ ] 1.101 R32 Encode one million rows with 200 distinct names in one byte of codes per row. Account separately for strings, offsets, index, temporary and total memory.
- [ ] 1.102 R32 Verify equality and round trips for empty text, zero bytes, Unicode and hash collisions. Exercise 255, 256 and 257 names, high cardinality and fallback between blocks.
- [ ] 1.103 R32 Count pure transformations once per distinct input when reached. Preserve first-use order, output spelling, nulls and first failure.
- [ ] 1.104 R26/R27 Share one reuse pass for repeated and invariant work. Validate idempotence per operation and type. Retain the original when equivalence or exception behavior is unknown.
- [x] 1.105 R34 Reproduce all six supplied orders stages and both PRPL programs. Preserve original totals and timing boundaries and record comparability limits.
- [x] 1.106 R34 Compare identical rows with an independent oracle. Separate load and query, retain all samples and verify the filtered and full sums for one million rows.
- [ ] 1.107 R34 Execute eligible compact column loops using SIMD. Prove scalar equivalence across alignment, tails, widths, unsupported instruction sets and comprehensions.
- [ ] 1.108 R34 Time the full sum within three times the matched C prototype on the same host and input. Record the path selected, compiler options and working set.
- [x] 1.109 R35 Reproduce the supplied checked-addition experiment. Compare cache-sized and streaming data, early, middle, late and multiple faults and an incomplete final block.
- [ ] 1.110 R35 Use private or prechecked restartable blocks for eligible hot loops. Verify scalar replay gives the first failing item, code and line with ordered cleanup.
- [ ] 1.111 R35 Verify prefix overflow with cancellation and R28 alias conflicts. Exclude dependent, recursive and effectful work. Measure extra code size and scratch space.
- [ ] 1.112 R33 Plan lifetimes and report peak memory for provably fixed sizes. Verify reuse against simultaneous live ranges and actual peak allocations.
- [ ] 1.113 R33 Diagnose provably impossible mandatory budgets at compilation. Preserve recoverable failures, dynamic sizes and the runtime fallback when the result is uncertain.
- [ ] 1.114 R9 Compare item-by-item memory charges after block, column, dictionary, replay and fixed layouts. Recheck success under earlier valid limits with optimization on and off.
- [x] 1.115 R36 Record later embedded shared-stack feasibility and a worst-case stack acceptance test for multiple tasks. Include interrupts, recursion, preemption, suspension and unknown callers.
- [x] 1.116 Research compiler cycles without changing cycle behavior. Check crate, package, module, alias, shape, call, proof and optimization dependencies. Distinguish invalid cycles, benign sharing and legal recursion.
- [x] 1.117 Review the supplied research and record which decisions apply now, which need measurement and which stay deferred. Keep prototype estimates separate from PRPL results.

### Type system, function calls and results

The [type review](types-review.md) records the cases, decisions and qualification evidence. See [compiler requirements](specs/compiler-frontend-and-pir/spec.md).

- [x] 1.118 T1.1 Reject a list of unchecked cast results at method and free numeric reductions. Keep the failing item out of both fast and generic kernels. Test handled recovery.
- [x] 1.119 T1.1 Force a dynamic invalid item into each runtime reduction. Require the same fault and source, no numeric output, clean ASan and UBSan, and a later valid sum.
- [x] 1.120 T1.2 Apply numeric operators element by element to dynamic lists. Compare each supported arithmetic operation and the first failing element in both engines.
- [x] 1.121 T1.2 Verify fixed shapes, scalar broadcast, empty axes, shape mismatch, checked overflow and division by zero. Ensure text plus text still joins.
- [x] 1.122 T1.2 Verify list and array concatenation by spread. Migrate concatenating additions in code, fixtures, published examples and the reference.
- [x] 1.123 T1.3 Stop an ordered cap comprehension at the first stop across window boundaries. Verify skip, effects, nested loops, cleanup and cap widths 1, 2 and 4.
- [x] 1.124 T1.4 Collect yields in nested statement loops into the surrounding expression. Check ranges, list iteration, while, nested expressions and generator isolation.
- [x] 1.125 T1.5 Reject equality between incompatible known types. Test number versus text in both orders, legal narrowings and a repaired comparison.
- [x] 1.126 T1.6 Reject text plus number at check time in both orders. Exercise simple and boxed functions and recover via explicit conversion.
- [x] 1.127 T1.7 Execute text plus text at top level and in a simple function, including empty and Unicode operands, with optimization on and off.
- [x] 1.128 T1.8 Reject null returns masquerading as integer values. Compare direct, branching and implicit return paths with valid optionals.
- [x] 1.129 T1.9 Reject incompatible callback results before lowering, including expression and block lambdas, typed variables and named functions.
- [x] 1.130 T1.10 Treat a missing map key as optional. Prevent arithmetic on unchecked lookups, fault consistently on dynamic misuse, and accept a checked default.
- [x] 1.131 T1.11 Report integer sum overflow at the original call in both engines. Exercise method, free, packed and optimized paths and exact bounds.
- [x] 1.132 T2.1 Preserve direct and compound record writes through mutable parameters, including forwarding, aliases and copies. Check caller values after return.
- [x] 1.133 T2.2 Enforce S-VAL-5 at each mutable argument. Reject immutable bindings, temporaries, incompatible aliases and a second mutable use of the same binding in one call. Accept mutable locals, forwarded parameters and value snapshots.
- [x] 1.134 T2.2 Support both `inc(r)` and `inc(mut r)` for a mutable argument. Reject misplaced markers. Round-trip formatter, editor and package calls.
- [x] 1.135 T2.3 Type-check defaults against the declared parameter in the proper lexical scope. Verify omission and explicit valid replacements.
- [x] 1.136 T2.4 Reject required parameters after defaults. Verify legal optional and rest tails and the actual value used by each backend.
- [x] 1.137 T2.5 Reject duplicate parameter bindings including destructuring. Preserve distinct nested scopes and wildcard discards.
- [x] 1.138 T2.6 Derive callback parameters and results from expected signatures. Enforce arity, variance, fallibility and mutability, including higher-order generic methods.
- [x] 1.139 T2.7 Check direct short-function calls for missing, excess and mismatched arguments. Test both lambda body forms and successful recovery.
- [x] 1.140 T2.8 Reject calls to non-function values, including locals that shadow declarations. Test valid callable shadows.
- [x] 1.141 T2.9 Check parameter text bounds including aliases. Test Unicode, both endpoints, dynamic input and failure before body effects.
- [x] 1.142 T3.1 Check every return against its declared type. Include primitive, optional, list, fixed array, enum, record, union, callback, generic, fallible and no-value paths.
- [x] 1.143 T3.2 Enforce result text bounds including aliases before exposing a value. Exercise multiple exit sites and cleanup on failure.
- [x] 1.144 T3.3 Reject binding, passing or using a void result as a value. Accept valid effect statements.
- [x] 1.145 T3.4 Preserve error alternatives through generic substitution. Reject using an unchecked cast passed through `id` as a plain number and accept explicit handling.
- [x] 1.146 T4.1 Reject unknown type names in declarations, nested types, casts, tests, parameters and results. Preserve legitimate imported and generic names.
- [x] 1.147 T4.2 Reject missing enum choices in references and constructors. Verify the corrected storage mode dispatch.
- [x] 1.148 T4.3 Check enum payload presence, count and type on construction. Verify both bare and payload-bearing variants.
- [x] 1.149 T4.4 Reject unknown choices in `is` tests and patterns. Verify a valid choice narrows correctly.
- [x] 1.150 T4.5 Reject repeated explicit fields in declarations and literals. Verify deliberate spread replacement still respects field types.
- [x] 1.151 T4.6 Reject duplicate type declarations in one namespace. Check package qualification and valid identical local names in different scopes.
- [x] 1.152 T4.7 Reject inverted integer, float, text and collection limits at their declaration. Check open and equal endpoints.
- [x] 1.153 T4.8 Compile scalar aliases on parameters and results with their underlying representation and checks. Compare forward aliases and direct calls.
- [x] 1.154 T4.9 Reject unknown units at the source. Check known units and conversions with the same displayed value.
- [x] 1.155 T4.10 Preserve element types through push, concat and indexed writes, including mutation and static limits. Test empty and nonempty lists.
- [x] 1.156 T4.10 Check record updates and spreads against the resulting field types. Verify nested writes and aliases cannot evade constraints.
- [x] 1.157 T4.11 Enforce one Unicode scalar for char. Compare empty, multibyte, combining and multiple scalars, and compile valid parameters.
- [x] 1.158 T4.12 Define same-block name reuse consistently. Diagnose invalid redeclarations before C emission and test nested shadowing.
- [x] 1.159 T5.1 Narrow optionals on null equality, inequality and is-tests, in both operand orders. Check guards, early exits, logical operators, ternaries and field paths.
- [x] 1.160 T5.1 Invalidate narrowings across nested writes, branches, loop back edges, shadowing and mutable calls. Check overwritten parents and sibling fields.
- [x] 1.161 T5.1 Require a prior null check for comparisons with values, including board lookups. Preserve comparisons against null for narrowing itself.
- [x] 1.162 T5.2 Widen inferred mutable record literals without erasing declared ranges. Verify incrementing a zero-valued field and an invalid bounded write.
- [x] 1.163 T5.3 Infer compatible generic arguments across distinct literals. Verify `add(1, 2)` and reject genuinely incompatible instantiations.
- [x] 1.164 T6 Carry source identity across imported declarations through checking. Test identical line numbers in different files, alias rewriting, transitive imports and the correct file after repair.
- [x] 1.165 T6 Verify file, line, span and fix in CLI text and JSON, editor and browser diagnostics. Keep entry-file diagnostics stable.
- [x] 1.166 C1 Compile forward calls and reordered functions, including mutual recursion, aliases and package imports. Check matching declarations before native use.
- [x] 1.167 T7.1 Separate explicit any from unresolved inference. Track open variables separately and prevent an unresolved expression from silently proving a concrete type.
- [x] 1.168 T7.1 Expose stable `prpl check --types` counts by expression kind and source. Count visited expressions once across overload retries and generic revisits.
- [x] 1.169 T7.1 Freeze a source inventory and a reproducible inference baseline. Report any, unresolved, checked and failed totals, per-file changes and checker latency.
- [x] 1.170 T7.1 Enforce a non-increasing unresolved count in the local review gate. Test an injected regression and recovery. Once zero is reached reject internal inference gaps.
- [ ] 1.171 T7.2 Guard dynamic values crossing typed bindings, parameters, returns, collection writes and callbacks. Require F005 at the boundary before side effects.
- [ ] 1.172 T7.3 Consolidate duplicate expression and statement typing into soundness. Preserve existing diagnostics and delete superseded type rules after parity tests.
- [ ] 1.173 T7.3 Export validated types and facts to PIR for all backends. Verify unknown facts disable layout and arithmetic shortcuts and preserve typed checks.
- [x] 1.174 T7.4 Parse every catalog signature as a build test, including methods, properties, errors, variadics and generics. Reject malformed or missing contracts.
- [ ] 1.175 T7.4 Use catalog types at calls and method chains. Check overloads, constraints, substitutions, callbacks, optional results and errors against actual implementations.
- [x] 1.176 T7.4 Reconcile `bits.add_carry` carry types across the catalog, implementations, tests and docs. Verify boundary carry values and invalid types.
- [ ] 1.177 T7.5 Infer interior ranges from function contracts and data flow. Retain runtime checks when unproven, allow existing annotations and preserve overflow faults.
- [ ] 1.178 T7.6 Warn on unambiguous crossed argument names. Check reversed identifiers, ambiguous names, overloads, correct order and suppression of false positives.
- [ ] 1.179 T7.6 Support named arguments. Check duplicates, omissions, invalid names, defaults, mixing, overload resolution, source evaluation order and formatter round trips.
- [ ] 1.180 T7.6 Add distinct scalar types with explicit checked conversions, preserving transparent aliases. Verify accidental interchange fails and representation stays native.
- [ ] 1.181 T7.7 Diagnose discarded fallible results at statements, pipelines and calls. Migrate existing code and verify explicit handling and propagation.
- [x] 1.182 T7.7 Require matching fallback and success types for `or`. Migrate mismatched fallbacks, including write failures, and retain valid typed recovery.
- [x] 1.183 T7.8 Require an explicit any element context for heterogeneous lists, including SQL parameters, spread and generic calls. Reject uncontextualized mixed values.
- [x] 1.184 T8.1 Audit vector storage selection against actual enum choices. Exercise all supported selections and prove the requested mode is used.
- [x] 1.185 T8.2 Handle key creation and nonce generation failures before saving or using their values. Test forced failures and recovery without exposing key material.
- [x] 1.186 T8.3 Handle decimal comparison failures separately from unbalanced ledgers. Test valid, invalid and balanced inputs.
- [x] 1.187 T8.4 Validate raw edge input before passing text to typed code. Test invalid data and valid WebAssembly execution.
- [x] 1.188 T8.5 Handle memory-limit failure in the jq example without breaking its integer main contract or recursive JSON comparison test.
- [x] 1.189 T8.6 Check missing and present environment variables before computing length. Exercise a missing variable, empty text and a valid value.
- [x] 1.190 T8.7 Regenerate all affected site and IDE examples from corrected sources. Compare every copy and execute the advertised paths.
- [ ] 1.191 T9.1 Run positive, negative, boundary and recovery fixtures for all T and C1 cases against independent expectations. Compare check, VM and C11 with both optimization settings.
- [ ] 1.192 T9.2 Cover every applicable language test in the local differential review. Fail on missing outputs, error mismatches, crashes or unexplained backend exclusions.
- [ ] 1.193 T9.3 Recheck all current PRPL sources, classify historical failures and fix regressions without exemptions. Record reproducible independent counts and timing for this candidate.

### Dependency cycles and recursion

The [cycle review](cycles.md) supersedes research-only handling for the cases below. C1 is 1.166. The host VM depth probe is 1.39. C11–C13 here label additional checks from the report.

- [x] 1.194 C2 Reject direct, indirect and imported aliases that never consume input. Report the ordered alias path before validation or lowering. Verify a concrete replacement.
- [x] 1.195 C3 Reject an unconstructible record or recursive payload component, even if an unrelated field is optional. Name the mandatory path and suggest an optional or list edge.
- [x] 1.196 C3 Accept recursive lists, optional nodes, finite union alternatives and enums with a reachable terminating choice. Validate finite nested inputs on VM and C11.
- [x] 1.197 C4 Reject validators that call themselves on unchanged input through a cast, alias, predicate or helper. Show the path and accept terminating validation of a child.
- [x] 1.198 C4 Bound recursive validation of data on supported backends. Test both sides of the limit, malformed children, the original source location and recovery.
- [x] 1.199 C5 Extend the VM recursion check to native execution, including simple and boxed mutual calls. Endless non-tail recursion must report a located PRPL fault and run cleanup without a host stack abort.
- [x] 1.200 C5 Exercise stack limits at task, worker, callback, embedded and WebAssembly boundaries. Verify reset after errors and independent limits on concurrent work.
- [x] 1.201 C6 Separate test-root imports from production edges. Run a test of A importing B when B imports the production A. Check both engines and imported code visibility.
- [x] 1.202 C6 Reject the same back edge moved into ordinary source. Verify test declarations and dependencies never leak through production exports or package artifacts.
- [x] 1.203 C7 Resolve import edges with original source spans, local aliases and actual symbol uses. Exclude comments, shadowed names, strings and unrelated private symbols.
- [x] 1.204 C7 Report self imports and two- and three-package loops with E013 and every edge. Prefer the shortest cycle deterministically when several exist.
- [x] 1.205 C7 Rank removal of genuinely unused imports first, shared types and small independent declaration moves next. Show file, line, symbols and affected declarations for each repair.
- [x] 1.206 C7 Follow transitive dependencies before suggesting a move. Suppress any repair that merely re-creates the cycle, including hidden private helper dependencies.
- [x] 1.207 C7 Suggest passing a single computed value or a function when applicable. Put merging last. Run repaired examples for all three refactorings in VM and native modes.
- [x] 1.208 C7 Preserve structured loop edges, locations, reasons and ranked fixes in check JSON. Underline each participating import through the editor, and clear all stale diagnostics after repair.
- [x] 1.209 C8 Reject unknown, missing and undeclared packages at the use site, including unused imports. Verify declared dependency recovery, standard libraries and legitimate local source paths.
- [x] 1.210 C9 Resolve nested folder imports by canonical package identity or reject unsupported paths explicitly. Verify sibling folders, aliases, renamed folders and transitive calls without silent nulls.
- [x] 1.211 C10 Recognize eligible mutually tail-recursive groups before backend optimization. Preserve simultaneous argument evaluation, side effects, parameter types and error locations.
- [x] 1.212 C10 Run three million alternating tail calls with bounded stack and matching values on VM and native at every optimization level. Preserve limits on non-tail calls and pending cleanups.
- [x] 1.213 C11 Diagnose constant use before initialization and cycles with the offending source and dependency order. Verify an ordered definition works without lazy evaluation.
- [x] 1.214 C12 Preserve acyclic value semantics across self-insertion into records, lists, maps and nested containers. Verify captures and workers retain snapshots, including after arena rewinds.
- [ ] 1.215 C13 Analyze strongly connected function components together for R31 purity and range convergence. Propagate a single impure member, widen at the iteration limit and reject circular proofs.
- [ ] 1.216 C13 Invalidate the affected component and downstream consumers after edits. Keep unaffected groups cacheable and recheck cache identity on recovery.
- [ ] 1.217 C13 Retain general recursive fields alongside safe compact scalar fields. Exclude ordinary recursion from SIMD and restartable blocks. Recheck storage costs and first failures.

### December 23 combined review

Use the [combined review](combined-review.md) for priorities, acceptance and links to previous findings.
Keep sensitive reports and test receipts local until the fixes ship.

#### Package permissions and trust boundaries

- [x] 1.218 SEC1 Intersect every dependency grant with its own capabilities. Test a narrower caller and a narrower dependency, including grants that match exactly.
- [x] 1.219 SEC1 Carry restrictions through transitive and aliased imports. Verify two paths to one dependency cannot widen its grants by traversal order.
- [x] 1.220 SEC2 Apply the same capability rules to a pipeline stage and its equivalent call. Cover bare names, explicit arguments, nested expressions and repaired grants.
- [x] 1.221 SEC3 Reject malformed manifests and invalid capability types with E050 at their source. Keep a genuinely absent manifest distinct from one that cannot be read.
- [x] 1.222 SEC3 Exercise the root and imported package failures in check, run, build, test and editor checks. Verify rejection precedes execution and artifact creation, then correct the manifest.
- [x] 1.223 SEC4 Require exported declarations across package boundaries. Check private calls, value references, types and aliases at the real use site with E002. Preserve internal calls.
- [x] 1.224 SEC4 Verify visibility through nested modules, re-exports and transitive paths. Repair each example by exporting only the intended interface.
- [x] 1.225 SEC6 Explain compile-time operation grants, dependency limits and their scope. Compare the published examples with actual denials and recoveries in both engines.

#### Tests and proofs

- [x] 1.226 TST1 Share discovery, expansion, selection and verdicts between native and VM test runners. Require native execution evidence for native test bodies.
- [x] 1.227 TST1 Sample 100 legal values for property tests. Replay a recorded seed and witness against an incorrect property and a repaired one in both engines.
- [x] 1.228 TST2 Generate only in-range values for int(5, 9), singletons and nested bounds. Confirm neither runner substitutes a zero default.
- [x] 1.229 TST3 Construct record factories with generated defaults and explicit overrides. Check bounded fields and independent values in repeated cases.
- [x] 1.230 TST4 Expand each table row into a distinct interpolated name. Identify the failing row and verify selectors and reported totals.
- [x] 1.231 TST5 Enforce E043 before a unit test can perform file I/O. Verify the permitted tier and denied indirect call in both modes.
- [x] 1.232 TST6 Save missing snapshots according to the test policy. Fail on mismatches, restrict updates to explicit requests and compare the saved bytes in both modes.
- [x] 1.233 TST7 Exercise both specified memory backends for every applicable test. Surface backend-specific failures and identify the backend in results.
- [x] 1.234 TST8 Attribute statement hits to their declaring file across a package. Exercise two functions from a sibling test and verify exact covered and untouched lines.
- [x] 1.235 TST9 Enforce min_coverage at the package boundary. Verify just below, equal, above and invalid settings against independent statement counts.
- [x] 1.236 TST9 Enforce min_mutation_score against actual mutants and the command-line threshold. Verify boundary, lower override, missing data and recovery.
- [x] 1.237 TST10 Warn separately for files with no tests and zero-row tables. Preserve intentional filtering and distinguish zero from a tested pass.
- [x] 1.238 TST11 Diagnose duplicate expanded test names with both source locations. Verify same names in separate packages and corrected names.
- [x] 1.239 TST12 Bound nonterminating test cases in both modes. Report the case and limit, clean up workers and verify a subsequent test can run.
- [x] 1.240 TST13 Resolve package directories for check, including the current directory. Exercise a missing entry, a sibling error and successful file-mode recovery.
- [x] 1.241 TST13 Discover tests from a directory in stable order with no duplicates. Compare file and package results, including exclusions and empty packages.
- [x] 1.242 PRF1 Query whether a proof loop can continue after its bound. Separate complete proof from bounded evidence for zero, exact, nested and incomplete loops.
- [x] 1.243 PRF1 Make incomplete proofs nonzero by default. Display the checked round count, exercise explicit bounded acceptance and find the real counterexample at a higher bound.
- [x] 1.244 PRF3 Reject an empty proof block as nothing to prove. Verify assertion counts including mixed files and branches containing no assertions.
- [x] 1.245 PRF4 Report unsupported solver expressions as unknown with original source and line. Test text, lists, enums, recursion and variable divisors alongside a genuine counterexample. Preserve the declared domain of generated inputs and reject fabricated integer witnesses for unsupported values.
- [x] 1.246 R1 Compare the complete discovered test inventory across native and VM modes in local review. Fail on skipped cases, missing backends, empty reports and mismatched verdicts, including generated cases.

#### Configuration and workspaces

- [x] 1.247 PKG1 Reject unknown manifest sections and keys, including nested and dependency settings. Suggest the nearest valid spelling when unambiguous. Preserve dynamic dependency names.
- [x] 1.248 PKG2 Validate level type and range, version, edition, toolchain constraints and secrets policy in every manifest consumer. Check rejection and repair through actual commands.
- [x] 1.249 PKG3 Reconcile the package memory budget with supported configuration. Exercise a small limit and recovery, reject unsupported settings and regenerate affected examples.
- [x] 1.250 PKG4 Preserve the effective cluster budget in a standalone build. Relocate the binary and compare the F008 boundary with run and the VM.
- [x] 1.251 PKG5 Expand workspace member patterns deterministically. Test multiple matches, duplicates, unmatched paths and workspace containment.
- [x] 1.252 PKG6 Resolve workspace dependencies and member inheritance. Compare lock entries and builds, reject unknown inherited names and invalid conflicting sources.
- [x] 1.253 PKG7 Combine workspace and member policy using the stricter rule. Test function length in both directions and equality at the boundary.
- [x] 1.254 PKG8 Lock all workspace members. Verify E033 after edits, restoration, root lock refresh and external dependency hash checks from root and member commands.
- [x] 1.255 PKG9 Use one root lock for member commands. Verify equivalent lock contents from multiple directories and the absence of a nested lock.
- [x] 1.256 PKG10 Compare version recommendations and publication compatibility checks against the same previous local release. Test removed and changed signatures, compatible additions and unchanged APIs offline.
- [x] 1.257 PKG11 Resolve the declared package entry. Reject missing or invalid paths with a source diagnostic and verify nondefault entries from root and member directories.

#### Logging and OpenTelemetry

- [x] 1.258 OBS1 Use Unix epoch milliseconds for actual logs and deterministic time for fixtures. Check the timestamp between two independent wall clock readings on both engines.
- [x] 1.259 OBS2 Redact nested records and lists recursively in both modes. Verify allowed sibling fields, escaping and repeated values in concurrent log output.
- [x] 1.260 OBS3 Preserve level, time, message and trace metadata on user field collisions. Keep all user values available under unambiguous names.
- [x] 1.261 OBS4 Return an error for an invalid log level without silently changing the filter. Warn on an invalid environment setting and verify valid overrides.
- [x] 1.262 OBS5 Teach std/log through executed VM and compiled examples. Include levels, structured data, redaction, failures and trace correlation.
- [x] 1.263 OBS6 Extend 11.22 to ordinary HTTP handlers. Verify five independent requests, valid parent continuation and invalid context isolation over reused connections and concurrent workers.
- [x] 1.264 OBS7 Complete open spans exactly once on native and VM unwind. Verify success and error status, parent links, original fault and subsequent request isolation.
- [x] 1.265 OBS8 Align the supported tracing settings with package, cluster and environment documentation. Exercise each documented mode and precedence with standalone builds.
- [x] 1.266 OBS9 Warn once per invalid trace mode or unwritable destination. Exercise repeated spans, recovery, and a valid quiet configuration.
- [x] 1.267 OBS10 Distinguish the flat event stream from OTLP. Verify conversion or native OTLP export against an independent receiver including resources, scope, kind, status and IDs.
- [x] 1.268 OBS11 Emit exactly one documented span event per completed span in stream mode. Compare schema and counts across engines and keep program output separate.

#### Remaining compiler, data and runtime checks

- [x] 1.269 SEC5 Propagate taint from receivers and arguments through methods to checked sinks. Verify E016 after case conversion and preserve existing interpolation, record, callback and function-result checks.
- [x] 1.270 SEC5 Propagate taint through loop-carried assignments and nested control flow. Check multiple iterations, zero trips, safe replacement and a parameterized query.
- [x] 1.271 MIS1 Preserve unit powers and dimensionless numerators when formatting the science example. Reparse and compare meaning, execution and byte-for-byte idempotence.
- [x] 1.272 MIS1 Validate formatted output before replacing a source file. Prove a failed validation leaves the original bytes intact and subsequent valid edits succeed.
- [x] 1.273 MIS2 Remove silent text repetition truncation in both engines. Check a two-million-character result, Unicode, zero, negative and overflow behavior under real memory budgets.
- [x] 1.274 MIS3 Match Unicode scalar boundaries in regex literals, quantifiers, classes and dot. Check complete matched text and offsets for accented and four-byte characters.
- [x] 1.275 MIS4 Share regex semantics for word boundaries, inline case flags and invalid patterns. Exercise literal and dynamic patterns, diagnostics, subsequent recovery and search performance.
- [x] 1.276 MIS5 Emit shortest round-tripping JSON floats without losing floating type. Check 0.1, 1.0, exponents, negative zero and precision boundaries against independent decoding.
- [x] 1.277 MIS6 Specify JSON escaped zero handling. Verify byte lengths, round trips, following characters and malformed escapes in both engines.
- [x] 1.278 MIS6 Specify typed JSON number coercion. Test quoted and numeric values in scalars, lists, nested records and request validation while preserving explicit conversions.
- [x] 1.279 MIS7 Define deterministic Board key ordering. Compare insertion permutations, replacement, deletion and reinsertion in both modes.
- [x] 1.280 MIS8 Integrate repeated text into R9. Compare the exact limit boundary in bytes for ASCII and Unicode, require F008 or the documented handled error, then verify recovery.
- [x] 1.281 MIS9 Reject excessive expression depth with a source diagnostic. Exercise 20000 operators in check, fmt and the editor without a crash or file modification, then verify a legal chain.

### December 23 production gates

Use the [nine-stage order](combined-review.md#stage-order-and-acceptance). Earlier component evidence remains scoped to its original inputs. Do not start a later stage until its predecessor passes.

- [x] 1.282 Stage 1 Pair the same independent reproducer for each of the 13 testing and four proof defects with its failing alpha.7 observation and passing candidate result. Require the specific failure, the repaired case and the tested binary identities.
- [x] 1.283 Stage 1 Exercise the local continuous integration command with R1 and R21. Verify actual engine selection and negative controls for missing tests, changed results, absent peaks and excessive growth. Retain failures against their owning checks.
- [x] 1.284 Stage 2 Replay private regression and repair pairs for permission handling, every nested validator boundary, taint, nested log redaction and T1.1. Reject invalid reductions in the checker and verify safe runtime refusal if a dynamic value reaches them.
- [x] 1.285 Stage 3 Record elementwise list and array arithmetic, spread joins, required null guards, explicit any for mixed lists, same-type error recovery and both mutable call forms in tests/grammar/SPEC.md. Check examples against the confirmed decisions.
- [x] 1.286 Stage 3 Record duplicate local binding rules, escaped zero and quoted JSON number rules, Board key ordering and workspace member edits in SPEC.md. Link the boundary cases to T4.12, MIS6, MIS7 and PKG8.
- [x] 1.287 Stage 4 Require a complete R1 comparison with no differences across VM and native modes. Include the full B11 matrix, all reported T1 and T2 programs, additional loop and cleanup probes, supported providers and sanitizer runs.
- [x] 1.288 Stage 5 Check every type and cycle program against the agreed outcome, including negative diagnostics, productive recursion, file ownership and recovery. Verify all repository examples, packaged copies and formatter round trips.
- [x] 1.289 Stage 6 Run a monorepo end to end through check, test, build, lock and tracing. Reconcile package and workspace settings, request and fault traces, and relocated binaries with independent client observations.
- [x] 1.290 Stage 7 Enable one storage change at a time, retaining a reproducible switch and result pair for each. Compare R1 and R21 in both states for every eligible engine, comprehension, loop and fallback.
- [x] 1.291 Stage 7 Record individual storage thresholds and rejection cases alongside the full growth matrix. Verify R9 and MIS8 at the same item count on both engines after the final layout change.
- [x] 1.292 Stage 8 Isolate individual speed changes, including R26 and R27 in the shared pass. Recheck R1, output order, first fault, cleanup, memory limits and fallbacks in both states before accepting the next change.
- [x] 1.293 Stage 8 Compare the full benchmark inventory against paired controls on the same host. Preserve raw runs, investigate noise and reject a slower benchmark or missing comparison even when an individual target passes.
- [x] 1.294 R36 Implement a shared stack for eligible embedded tasks. Preserve separate suspended state, priority, preemption, interrupt handling, cleanup and task isolation. Exercise multiple tasks and forced nesting.
- [x] 1.295 R36 Report a fixed worst-case stack size in bytes per target using actual frame data, maximum live call chains, aligned saved contexts, interrupt nesting and permitted preemption. Verify sequential tasks share space.
- [x] 1.296 R36 Reject unbounded recursion, unknown external frames, dynamic stack use and unbounded nesting for fixed stack plans. Reject undersized reservations before producing a usable image. Verify recovery with a bounded program.
- [x] 1.297 R36 Compare a linked multi-task image, stack reservation, frame records and measured high-water mark with the reported bound under worst permitted task and interrupt ordering. Retain separate emulator and authorized board evidence.
- [ ] 1.298 R19 Generate every current release reference from one version owner. Compare installers, Homebrew, winget, readiness, guides, site, manifests and generated artifacts. Keep explicitly historical receipts attributable to their tested revision.
- [ ] 1.299 R19 Fail local release verification on an older current-version reference in each output family or on untracked release surfaces. Tamper with disposable copies, restore and recheck all outputs and the pinned compiler.
- [ ] 1.300 Stage 9 Reconcile every current document with executed behavior, verify size and stack results, and complete all applicable local section 39 checks on a single candidate after the preceding gates. Retain open hardware and release requirements until independently observed.

## 2. Operator table repair

Owner scope includes scripts/site_markdown.py, web.
See [requirements](specs/language-learning-and-reference/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 2.1 Reproduce all three malformed rows with original headers.
- [x] 2.2 Test escaped bars and nested backtick spans in one fixture.
- [x] 2.3 Tokenize Markdown cells outside code spans in the site renderer. Assert exact copied characters.
- [x] 2.4 Apply the same fixture to embedded help. Verify copied text.
- [x] 2.5 Report a wrong cell count at its source line.
- [x] 2.6 Rebuild the syntax page. Assert row widths 4, 4 and 3.
- [x] 2.7 Compare embedded help tokens with rendered site tokens.
- [x] 2.8 Damage one delimiter in a copy. Restore it and compare generated HTML bytewise.

## 3. Literal type declarations

Owner scope includes prpl-syntax, prpl-check.
See [requirements](specs/compiler-frontend-and-pir/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 3.1 Pin TypeScript and verify all eight strict reference cases.
- [x] 3.2 Pair each TypeScript case with its PRPL counterpart and expected phase.
- [x] 3.3 Extend the grammar for literal and indexed fields. Reject malformed keys.
- [x] 3.4 Extend the Rust parser for literal and indexed fields. Preserve token spans.
- [x] 3.5 Match GBNF acceptance to the Rust parser for literal and indexed field fixtures.
- [x] 3.6 Extend the formatter for literal and indexed fields. Check idempotence.
- [x] 3.7 Canonicalize equivalent field spellings and report both duplicate spans.
- [x] 3.8 Reject nonconstant singleton keys and accept a corrected constant expression.
- [x] 3.9 Narrow `text` literal values. Reject a different tag.
- [x] 3.10 Narrow integer literal values. Test adjacent values.
- [x] 3.11 Narrow Boolean literal values. Exclude the opposite branch.
- [x] 3.12 Narrow tagged unions and reject wrong-variant reads.
- [x] 3.13 Report the path of an invalid nested JSON tag.
- [x] 3.14 Validate index constraints in both declaration orders.
- [x] 3.15 Compile widened and nested counter examples while preserving the label type.
- [x] 3.16 Type known bracket reads precisely and include absence for open keys.
- [x] 3.17 Reject incompatible literal-key writes without mutation.
- [x] 3.18 Invalidate presence facts after an aliasing call.
- [x] 3.19 Check dynamic stores in the VM. Verify rejected label and accepted counter writes.
- [x] 3.20 Guard dynamic C11 stores with the same two outcomes.
- [x] 3.21 Preserve open fields through `PIR`. Compare resolved metadata.
- [x] 3.22 Preserve open fields through `typed files`. Verify nested paths.
- [x] 3.23 Preserve open fields through `serialization`. Reopen the original keys.
- [x] 3.24 Preserve open fields through `spread`. Check rightmost values.
- [x] 3.25 Preserve open fields through `intersection`. Reject conflicting keys.
- [x] 3.26 Preserve open fields through `tree promotion`. Read after allocation.
- [x] 3.27 Preserve open fields through `slab promotion`. Read after allocation.
- [x] 3.28 Reject invalid compound updates after a mutable binding.
- [x] 3.29 Test refinement bounds above 2^53 using exact native integers.
- [x] 3.30 Replay aliased refinements at all eight beta boundaries.
- [x] 3.31 Verify unit-preserving arithmetic on VM and C11.

## 4. Mapped records and projections

Owner scope includes prpl-syntax, prpl-check, prpl-lsp.
See [requirements](specs/compiler-frontend-and-pir/spec.md) and [acceptance rules](qualification.md).
Depends on §3.

- [x] 4.1 Parse contextual keyof without reserving old identifiers.
- [x] 4.2 Parse mapped binders with a scoped key and value.
- [x] 4.3 Parse modifier signs and reject a malformed sign.
- [x] 4.4 Parse indexed projections with stable spans.
- [x] 4.5 Resolve shape and field binders for T[], T[3], T[N] and T[k].
- [x] 4.6 Round-trip the dimension fixture through both parsers and formatter.
- [x] 4.7 Report ambiguous binders and show a verified rename.
- [x] 4.8 Expand finite literal unions and report omitted or excess members.
- [x] 4.9 Project enum domains with stable key identity.
- [x] 4.10 Preserve open text maps without enumerating keys.
- [x] 4.11 Substitute nested generics and compare projected value types.
- [x] 4.12 Apply optional modifiers and distinguish missing from invalid null.
- [x] 4.13 Apply readonly modifiers and test removal through a writable projection.
- [x] 4.14 Preserve validation bounds through a partial update.
- [x] 4.15 Remap finite keys and diagnose duplicate outputs.
- [x] 4.16 Reject unbounded remaps and accept a finite correction.
- [x] 4.17 Diagnose mixed bodies and show a working intersection.
- [x] 4.18 Repair the original some-text example with an index signature.
- [x] 4.19 Bound recursion and recover after narrowing the domain.
- [x] 4.20 Memoize identical substitutions and measure repeated expansion count.
- [x] 4.21 Expose projected keys in `hover`. Compare value types.
- [x] 4.22 Expose projected keys in `completion`. Check remapped labels.
- [x] 4.23 Expose projected keys in `navigation`. Check declaration spans.
- [x] 4.24 Expose projected keys in `browser diagnostics`. Compare compiler errors after repair.

## 5. Word disjunction

Owner scope includes prpl-syntax, prpl-check, prpl-pir.
See [requirements](specs/compiler-frontend-and-pir/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 5.1 Resolve word disjunction from declared domains before narrowing.
- [x] 5.2 Freeze grouping with pipelines, ternaries, parentheses and symbolic operators.
- [x] 5.3 Lower lazy branches and count evaluated effects.
- [x] 5.4 Diagnose an unreachable ill-typed right side.
- [x] 5.5 Keep optional false and result false distinct from absence.
- [x] 5.6 Replay return, exit, stop and skip through defer unwinding.
- [x] 5.7 Report every changed alpha.7 result with an executable correction.
- [x] 5.8 Reject ambiguous generic disjunction and verify explicit narrowing.
- [x] 5.9 Preserve early `or return` in VM and C11 entry points and tests. Verify function results separately.
- [x] 5.10 Report native test compilation errors before comparing engine outputs. Run a valid test after the failure.
- [x] 5.11 Resolve callback parameters before same-named functions. Check argument types, arity and lexical scope in both engines.
- [x] 5.12 Qualify private package calls in ternary conditions and both branches. Test the same names in the importing program.

## 6. Integer expressions

Owner scope includes prpl-syntax, prpl-pir, prpl-vm, prpl-backend-c11.
See [requirements](specs/compiler-frontend-and-pir/spec.md) and [acceptance rules](qualification.md).
Depends on §5.

- [x] 6.1 Register integer tokens in the grammar. Preserve exponentiation.
- [x] 6.2 Teach both parsers to distinguish shifts from nested closers.
- [x] 6.3 Round-trip the integer fixture through formatting.
- [x] 6.4 Highlight operators without changing identifiers.
- [x] 6.5 Freeze mask precedence against comparisons, power, units and type operators.
- [x] 6.6 Replay the existing std/bits catalog on VM and C11.
- [x] 6.7 Reject mixed Boolean and integer operands.
- [x] 6.8 Compare constant folding with independently computed bit patterns.
- [x] 6.9 Lower `AND` in the VM and generated C. Check 5 and 3 produce 1.
- [x] 6.10 Lower `OR` in the VM and generated C. Check 5 and 3 produce 7.
- [x] 6.11 Lower `xor` in the VM and generated C. Check 5 and 3 produce 6.
- [x] 6.12 Lower `complement` in the VM and generated C. Invert zero to negative one.
- [x] 6.13 Lower `left shift` in the VM and generated C. Discard high bits.
- [x] 6.14 Lower `arithmetic right shift` in the VM and generated C. Preserve sign.
- [x] 6.15 Lower `logical right shift` in the VM and generated C. Zero-fill high bits.
- [x] 6.16 Check every supported width at negative, zero, last and excessive counts.
- [x] 6.17 Replay shifted negative patterns under native sanitizers.

## 7. Module aliases

Owner scope includes prpl-syntax, prpl-pkg, prpl-lsp.
See [requirements](specs/package-and-toolchain-ecosystem/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 7.1 Parse aliases with separate local and path spans.
- [x] 7.2 Format aliased imports idempotently.
- [x] 7.3 Resolve conflicting exports from `standard modules`. Check values.
- [x] 7.4 Resolve conflicting exports from `workspace packages`. Check public types.
- [x] 7.5 Resolve conflicting exports from `installed packages`. Check functions.
- [x] 7.6 Prove two aliases preserve one lock identity.
- [x] 7.7 Count exactly one initialization per module.
- [x] 7.8 Deny a network operation through an alias and verify permitted recovery.
- [x] 7.9 Report both spans for a local collision.
- [x] 7.10 Reject an aliased private export before bundling.
- [x] 7.11 Rename only the local binding in the editor.
- [x] 7.12 Verify browser navigation after renaming.
- [x] 7.13 Replay a transitive standard import without duplicating it in the caller.
- [x] 7.14 Compare capability checks before bundling across all beta command paths.
- [x] 7.15 Verify taint propagation across a re-exported alias.
- [x] 7.16 Replay offline dependency lookup from a nested workspace directory.

## 8. Registry membership and structured validation

Owner scope includes prpl-stdlib, prpl-config.
See [requirements](specs/package-and-toolchain-ecosystem/spec.md) and [acceptance rules](qualification.md).
Depends on §3.

- [x] 8.1 Compare compiler and published validation inventories. Report each missing member.
- [x] 8.2 Record source, license and digest for `countries`. Reject an unreviewed revision.
- [x] 8.3 Record source, license and digest for `currencies`. Verify redistribution terms.
- [x] 8.4 Generate CountryCode and sorted immutable rows. Compare numeric padding.
- [x] 8.5 Generate CurrencyCode and rows. Compare missing precision.
- [x] 8.6 Verify country iteration and BG lookup agree.
- [x] 8.7 Verify currency iteration and EUR lookup agree.
- [x] 8.8 Test historical and multiple country associations.
- [x] 8.9 Compare unknown codes with legacy normalizers and strict errors.
- [x] 8.10 Return structured `phone` data. Validate country prefix.
- [x] 8.11 Return structured `IBAN` data. Check country and account offsets.
- [x] 8.12 Return structured `BIC` data. Check location and optional branch.
- [x] 8.13 Return structured `email` data. Preserve the local part.
- [x] 8.14 Return structured `UUID` data. Check version and variant.
- [x] 8.15 Return structured `URL` data. Separate path and query.
- [x] 8.16 Return structured `IP` data. Verify version and address bytes.
- [x] 8.17 Return structured `semantic version` data. Keep prerelease ordering.
- [x] 8.18 Generate scope and support from tested members. Fail one missing target.
- [x] 8.19 Bind generated diagnostic IDs to the compiler catalog. Reject a stale reference entry.
- [x] 8.20 Replay the original conformance fixtures and compare stderr with the pinned alpha.7 results.

## 9. Civil time and configured clocks

Owner scope includes prpl-stdlib, prpl-config, prpl-vm, prpl-backend-c11.
See [requirements](specs/package-and-toolchain-ecosystem/spec.md) and [acceptance rules](qualification.md).
Depends on §3.

- [x] 9.1 Introduce `Instant`. Reject lossy epoch conversion.
- [x] 9.2 Introduce `PlainDate`. Check leap days.
- [x] 9.3 Introduce `PlainTime`. Check subsecond precision.
- [x] 9.4 Introduce `PlainDateTime`. Reject date rollover.
- [x] 9.5 Introduce `ZonedDateTime`. Verify offsets.
- [x] 9.6 Introduce `Duration`. Reject arithmetic overflow.
- [x] 9.7 Replay legacy millisecond conversions at both numeric limits.
- [x] 9.8 Format the Sofia instant with a custom pattern.
- [x] 9.9 Parse it back and report an invalid pattern position.
- [x] 9.10 Pin zone data and test a missing zone.
- [x] 9.11 Check explicit earlier and later resolution across a gap.
- [x] 9.12 Check both instants of a repeated hour.
- [x] 9.13 Compare one calendar day with 24 elapsed hours.
- [x] 9.14 Verify time.add_days at month and year boundaries.
- [x] 9.15 Parse optional endpoint settings and reject invalid ports.
- [x] 9.16 Bound configuration deadlines and retry counts.
- [x] 9.17 Read host time before consulting a provider. Assert zero network calls without settings.
- [x] 9.18 Verify imports, builds, formatting and monotonic reads cannot request network time.
- [x] 9.19 Check capability denial before DNS.
- [x] 9.20 Validate request timestamps with a loopback responder.
- [x] 9.21 Check offset, delay, source, quality and uncertainty against fixed samples.
- [x] 9.22 Reject stale and mismatched responses. Accept the next valid sample.
- [x] 9.23 Reject invalid server quality and recover.
- [x] 9.24 Prove retries stop at deadline and release sockets.
- [x] 9.25 Expose failed synchronization beside the original host sample.
- [x] 9.26 Test a caller that rejects host fallback.
- [x] 9.27 Verify unsupported targets report unavailability.
- [x] 9.28 Check that neither success nor failure sets the system clock.

## 10. Memory contracts and pressure

Owner scope includes prpl-pkg, prpl-cli, runtime/c11.
See [requirements](specs/memory-and-execution-runtime/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 10.1 Replay the nine memory configurations from beta across CLI commands. Assert E045 and E049 where specified.
- [x] 10.2 Pass resolved package memory choices to the VM. Verify selected owner.
- [x] 10.3 Pass resolved memory choices through native emission. Verify selected owner.
- [x] 10.4 Replace rounded slab peaks with observed high-water marks.
- [x] 10.5 Replace simulated slot counts with actual allocation transitions.
- [x] 10.6 Reconcile per-package usage with independently counted allocations.
- [x] 10.7 Reject a VM over-budget allocation before reserving storage. Verify recovery.
- [x] 10.8 Reject a C11 over-budget allocation before calling the allocator. Verify recovery.
- [x] 10.9 Replay 10,000 equal tree resets. Check adoption, wipe and retained-page plateau.
- [x] 10.10 Replay 100,000 slab pressure events. Check pinned slots and live bytes during reload.
- [x] 10.11 Compare reported pause percentiles with recorded pressure samples.
- [x] 10.12 Verify board deletion releases nested values without affecting neighbors.
- [x] 10.13 Cancel a general cap body and check ordered results and worker cleanup.
- [x] 10.14 Check malformed UTF-16 escapes against an independent JSON oracle.
- [x] 10.15 Reassemble NDJSON above 262,145 bytes without dropping a split record.
- [x] 10.16 Report missing input before emitting a successful empty report.
- [x] 10.17 Preflight fixed slab and spill policy conflicts during profiling.
- [x] 10.18 Verify unsupported backend selection leaves no executable.
- [x] 10.19 Test per-owner memory and stale handles after canceled scopes.
- [x] 10.20 Reject a gateway fixture without read access. Restore its declared capability and exercise allocator admission on all three engines.

## 11. HTTP service concurrency

Owner scope includes prpl-backend-c11/c_src, prpl-vm, benchmarks/gateway.
See [requirements](specs/memory-and-execution-runtime/spec.md) and [acceptance rules](qualification.md).
Depends on §10.

- [x] 11.1 Reproduce the typed integer route taking the writer lock. Record lock wait.
- [x] 11.2 Share resolved route identity with read admission. Prove overlap on two gated reads.
- [x] 11.3 Preserve exclusive mutations under concurrent snapshot reads. Replay under TSan.
- [x] 11.4 Test a bounded server's last admission with one invalid request.
- [x] 11.5 Check static, typed and wildcard precedence against the VM.
- [x] 11.6 Decode typed query fields and reject duplicate singleton values.
- [x] 11.7 Check method mismatch separately from path absence.
- [x] 11.8 Validate middleware order on success and early response.
- [x] 11.9 Replace native peek reads with persistent input buffers. Replay fragmented headers.
- [x] 11.10 Preserve unread pipelined bytes across dispatch. Check ordered replies.
- [x] 11.11 Reject ambiguous message lengths before dispatch. Verify next connection succeeds.
- [x] 11.12 Enforce clock deadlines on stalled requests without blocking ready sockets.
- [x] 11.13 Bound pending response bytes under partial writes. Check disconnect cleanup.
- [x] 11.14 Reuse request scratch after response completion. Measure bytes per request.
- [x] 11.15 Check native pool reuse across all five documented methods.
- [x] 11.16 Add VM keep-alive reuse. Count physical connections across repeated requests.
- [x] 11.17 Verify HTTPS reuse per trust configuration with a local test endpoint.
- [x] 11.18 Forbid automatic replay of non-idempotent operations after uncertain writes.
- [x] 11.19 Check cancellation releases streaming body buffers before a new request.
- [x] 11.20 Verify health and readiness across startup, serving and drain.
- [x] 11.21 Drain accepted requests on shutdown. Check deadline and resource release.
- [x] 11.22 Correlate incoming context with handler spans and reject invalid context.
- [x] 11.23 Check bounded OTLP export against an actual local collector during recovery.
- [x] 11.24 Compare trace-off allocations with enabled and unreachable exporter cases.
- [x] 11.25 Redact credentials from the captured gateway logs and spans.
- [x] 11.26 Distribute healthy requests across both upstreams and check hit counts.
- [x] 11.27 Check bounded retries on refusal and 502 with an idempotent request.
- [x] 11.28 Stop one upstream during 10,000 requests at concurrency 50. Match every response to its original ID.
- [x] 11.29 Verify primary recovery after the outage without restarting the gateway.
- [x] 11.30 Fix expected Go reference shutdown in the router harness. Keep PRPL graceful-exit assertions.
- [x] 11.31 Remove substituted outage rates from the lab. Test missing and measured values.
- [x] 11.32 Check the HTTP version and request target on both supported engines.
- [x] 11.33 Verify typed request extraction from nullable JSON bodies.
- [x] 11.34 Test local certificate trust and hostname rejection before pooling connections.
- [x] 11.35 Verify trace IDs survive proxy forwarding without exporting credentials.
- [x] 11.36 Replace the least recently used idle connection at capacity. Verify recovery across nine destinations on VM and C11.

## 12. Host portability and installers

Owner scope includes prpl-backend-c11, prpl-cli, packaging scripts.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 12.1 Reproduce macOS O_NOFOLLOW failure and restore safe platform-specific file access.
- [x] 12.2 Fix Windows FILETIME declarations and compare epoch conversion with the host.
- [x] 12.3 Stage output atomically. Preserve an existing binary and leave no empty file after failure.
- [x] 12.4 Normalize macOS Arm64 aliases in CLI and installer. Verify identical output.
- [x] 12.5 Exclude unused HTTP and database dependencies from a standalone hello build.
- [x] 12.6 Check rollback after a rejected archive in the POSIX installer.
- [x] 12.7 Check rollback after a rejected archive in the PowerShell installer.

## 13. Board support and memory limits

Owner scope includes boards, prpl-backend-c11/src/embedded.rs.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 13.1 Validate board schema and reject overlapping pin claims.
- [x] 13.2 Resolve board definitions from package configuration. Verify selected architecture.
- [x] 13.3 Check board symbols in hover and completion against the actual TOML file.
- [x] 13.4 Generate memory regions from reviewed board capacities. Reject overflow before linking.
- [x] 13.5 Reduce CH32V003 static output storage. Prove its linked image fits 2,048 bytes including stack.
- [x] 13.6 Audit undefined symbols against freestanding runtime helpers. Reject host dependencies.
- [x] 13.7 Check an invalid interrupt vector and verify corrected reset startup.
- [x] 13.8 Reject forbidden heap and networking imports in the embedded profile.
- [x] 13.9 Run the supported ARM emulator fixture. Compare checksum to the VM.
- [x] 13.10 Run the supported RISC-V emulator fixture. Compare checksum to the VM.
- [x] 13.11 Distinguish user-mode emulation from booting a board image in each report.

## 14. Buffer ABI and lifetime

Owner scope includes prpl-interop, prpl-backend-c11, python.
See [requirements](specs/buffer-interop/spec.md) and [acceptance rules](qualification.md).
Depends on §10.

- [x] 14.1 Freeze a versioned descriptor with fixed-width fields. Check offsets using a C consumer.
- [x] 14.2 Guard element count and signed stride arithmetic against overflow.
- [x] 14.3 Check address alignment before borrowing. Report copied and rejected layouts.
- [x] 14.4 Pin owners through scope exit. Count the last release exactly once.
- [x] 14.5 Transfer ownership to a foreign caller. Reject a second transfer.
- [x] 14.6 Marshal length-delimited UTF-8. Round-trip embedded NUL.
- [x] 14.7 Translate native failures without unwinding through C. Verify a later valid call.
- [x] 14.8 Exercise a generated header from C++ with a sliced buffer.
- [x] 14.9 Verify Python buffer sharing by address and mutation visibility.
- [x] 14.10 Expose a read-only NumPy view and verify its lifetime after garbage collection.
- [x] 14.11 Export Arrow offsets and validity through the C Data interface. Count release callbacks.
- [x] 14.12 Import a sliced Arrow batch and verify null positions without copying.
- [x] 14.13 Check a Parquet decode separately from Arrow sharing. Report materialized bytes.
- [x] 14.14 Export a CPU DLPack tensor. Verify a single consuming owner.
- [x] 14.15 Import a noncontiguous DLPack view and reject forbidden copies.

## 15. Existing BPE project

Owner scope includes examples/bpe_tokenizer, prpl-stdlib/src/bpe.rs, std_bpe.c.
See [requirements](specs/byte-level-tokenization/spec.md) and [acceptance rules](qualification.md).
Depends on §14.

- [x] 15.1 Move the filesystem round trip to integration. Preserve a negative E043 unit fixture.
- [x] 15.2 Freeze the existing 2,048-token model and exact independent IDs.
- [x] 15.3 Pin a licensed GPT-2 byte-level model and reference pipeline digest.
- [x] 15.4 Select a redistributable multilingual BPE fixture. Record its required stages.
- [x] 15.5 Validate vocabulary identity and reject duplicate or missing IDs.
- [x] 15.6 Validate merge ranks and reject missing operands with stage paths.
- [x] 15.7 Enforce model size limits before allocation. Test a valid load after refusal.
- [x] 15.8 Keep the active model after an invalid reload. Verify previous cached results.
- [x] 15.9 Implement configured normalization and preserve original byte offsets.
- [x] 15.10 Match pretoken boundaries on contractions, combining marks, whitespace and code.
- [x] 15.11 Match special token precedence and literal-text opt-out.
- [x] 15.12 Implement the selected postprocessor. Check paired inputs and token masks.
- [x] 15.13 Reject unsupported pipeline stages at load time. Test the exact stage index.
- [x] 15.14 Check byte mapping against all 256 input byte values.
- [x] 15.15 Verify ranked adjacent merges on overlaps and repeated symbols.
- [x] 15.16 Compare an incremental pair queue with exhaustive rescanning on long pieces.
- [x] 15.17 Return explicit errors for invalid IDs and malformed decoded text.
- [x] 15.18 Preserve raw bytes when a token sequence ends inside a character.
- [x] 15.19 Stream across every split of a multilingual fixture. Compare final IDs and offsets.
- [x] 15.20 Replace delimiter batching with lengths and offsets. Preserve empty rows and separator bytes.
- [x] 15.21 Add handle-scoped C entry points and verify two models concurrently.
- [x] 15.22 Update the Python binding to release each returned buffer once.
- [x] 15.23 Bound the VM cache by bytes. Verify behavior during eviction.
- [x] 15.24 Bound native scratch and cache growth across repeated disjoint inputs.
- [x] 15.25 Close model handles safely during concurrent reads. Reject stale generations.
- [x] 15.26 Train deterministically on repeated pair ties. Compare serialized artifacts.
- [x] 15.27 Reopen the trained artifact with an independent tokenizer and compare held-out IDs.
- [x] 15.28 Compare full outputs across VM, generated C and LLVM using identical fixtures.
- [x] 15.29 Run randomized round trips with fixed seeds and native sanitizers.
- [x] 15.30 Measure load, training, cold and warm encode and decode separately.
- [x] 15.31 Compare identical batch materialization costs. Separate foreign conversion and incompatible vocabularies.
- [x] 15.32 Replay training through native service inference from a clean example checkout.
- [x] 15.33 Compare all 256 decoded byte values through the C binding.
- [x] 15.34 Verify decoded text offsets for a normalized multilingual model.
- [x] 15.35 Compare a compound stream with adversarially long tokens against the fixed workspace bound.
- [x] 15.36 Verify batch results with simultaneous model reload under the thread sanitizer.
- [x] 15.37 Measure steady RSS after ten model reload cycles and a bounded cache soak.

## 16. Numeric storage and semantics

Owner scope includes prpl-stdlib, prpl-check, prpl-pir.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §14, §3.

- [x] 16.1 Freeze dtype promotion with explicit rejected combinations and matching diagnostics.
- [x] 16.2 Register array ranks and dimension constraints. Verify symbolic shape errors.
- [x] 16.3 Lower shape, dtype, device and strides into PIR. Compare metadata on an empty array.
- [x] 16.4 Preserve list semantics during explicit conversion. Report copy or sharing.
- [x] 16.5 Validate negative-stride views at both allocation boundaries.
- [x] 16.6 Reject overlapping mutable views and accept a disjoint write.
- [x] 16.7 Implement trailing-axis broadcasting. Test zero dimensions and singleton expansion.
- [x] 16.8 Define reductions on empty axes and nonfinite inputs. Freeze signed-zero results.
- [x] 16.9 Preserve units across compatible reductions and reject incompatible operands.
- [x] 16.10 Expose fixed-workspace scalar kernels on constrained targets. Check unsupported operations before linking.
- [x] 16.11 Freeze the random stream and seed mapping. Check reproducibility across worker schedules.
- [x] 16.12 Record the accuracy and resource contract for each proposed operation before optimizing it.

## 17. Vector dispatch and measurement

Owner scope includes prpl-backend-llvm, prpl-opt, scripts/verify_tier2_simd.sh.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §16.

- [x] 17.1 Separate VM startup from native kernel time in Criterion.
- [x] 17.2 Implement baseline dispatch with CPU and OS feature checks. Simulate an unavailable instruction set.
- [x] 17.3 Check scalar tails around each vector width with unaligned inputs under sanitizers.
- [x] 17.4 Reject vectorization when an alias changes loop dependencies.
- [x] 17.5 Compare ordered floating reductions bitwise with scalar execution.
- [x] 17.6 Check packed signed-byte dot products against widened integer multiplication.
- [x] 17.7 Check squared norms at extreme magnitudes and reject overflow.
- [x] 17.8 Check SIMD SQ8 quantization against scalar rounding and saturation.
- [x] 17.9 Distinguish actual kernel instructions from vector instructions elsewhere in the binary.

## 18. Portable kernel dispatch

Owner scope includes prpl-backend-gpu, prpl-cli, prpl-vm.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §16.

- [x] 18.1 Derive PTX headers and CLI version from one target record. Compare emitted bytes.
- [x] 18.2 Reconcile facade and CLI architecture selection. Reject an incompatible target.
- [x] 18.3 Validate SPIR-V with an independent validator and repair a malformed fixture.
- [x] 18.4 Validate WGSL bindings against host argument order and element width.
- [x] 18.5 Reject host side effects and unsupported kernels at their source spans.
- [x] 18.6 Check zero-length and partial final workgroups against a guarded output buffer.
- [x] 18.7 Expose device enumeration with actual driver, architecture and availability.
- [x] 18.8 Report automatic fallback and reject explicit unavailable providers.
- [x] 18.9 Bound device allocations by owner. Test failure and successful retry.
- [x] 18.10 Pin borrowed host memory until asynchronous completion.
- [x] 18.11 Invalidate stale kernels when compiler, architecture or driver identity changes.
- [x] 18.12 Cancel outstanding work and check all event and buffer releases.
- [x] 18.13 Run a software Vulkan reference separately from physical device evidence.
- [x] 18.14 Verify WebGPU readback and report the browser adapter type.
- [ ] 18.15 Verify physical Vulkan readback against an independent scalar fixture.
- [x] 18.16 Record a missing-device fallback trace without any GPU timing.
- [x] 18.17 Invalidate per-device results after changing the firmware or driver identity.

## 19. Platform matrix

Owner scope includes release packaging, installation fixtures.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §12, §14.

- [x] 19.1 Build a linux-x86_64 example and check executable headers.
- [x] 19.2 Package linux-x86_64 CLI, grep and jq twice. Compare reproducible contents.
- [x] 19.3 On linux-x86_64 install offline and execute each packaged tool.
- [x] 19.4 Load the shared library on linux-x86_64 and verify ownership across the ABI.
- [x] 19.5 Build a linux-aarch64 example and check executable headers.
- [ ] 19.6 Package linux-aarch64 CLI, grep and jq twice. Compare reproducible contents.
- [ ] 19.7 On linux-aarch64 install offline and execute each packaged tool.
- [ ] 19.8 Load the shared library on linux-aarch64 and verify ownership across the ABI.
- [x] 19.9 Build a macos-aarch64 example and check executable headers.
- [ ] 19.10 Package macos-aarch64 CLI, grep and jq twice. Compare reproducible contents.
- [ ] 19.11 On macos-aarch64 install offline and execute each packaged tool.
- [ ] 19.12 Load the shared library on macos-aarch64 and verify ownership across the ABI.
- [x] 19.13 Build a windows-x86_64 example and check executable headers.
- [ ] 19.14 Package windows-x86_64 CLI, grep and jq twice. Compare reproducible contents.
- [ ] 19.15 On windows-x86_64 install offline and execute each packaged tool.
- [ ] 19.16 Load the shared library on windows-x86_64 and verify ownership across the ABI.

## 20. Per-board firmware

Owner scope includes boards, examples/embedded_mcu.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §13.

- [x] 20.1 Check esp32c3 telemetry checksum with a VM oracle.
- [x] 20.2 Bind esp32c3 startup and vectors to the board definition. Check the reset entry.
- [x] 20.3 Link esp32c3 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.4 On authorized esp32c3 hardware record reset and serial checksum against the oracle.
- [x] 20.5 Check esp32c6 packet sequence with a VM oracle.
- [x] 20.6 Bind esp32c6 startup and vectors to the board definition. Check the reset entry.
- [x] 20.7 Link esp32c6 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.8 On authorized esp32c6 hardware record reset and serial checksum against the oracle.
- [x] 20.9 Check ch32v003 bounded PWM calculation with a VM oracle.
- [x] 20.10 Bind ch32v003 startup and vectors to the board definition. Check the reset entry.
- [x] 20.11 Link ch32v003 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.12 On authorized ch32v003 hardware record reset and serial checksum against the oracle.
- [x] 20.13 Check ch32v307 ring wrap with a VM oracle.
- [x] 20.14 Bind ch32v307 startup and vectors to the board definition. Check the reset entry.
- [x] 20.15 Link ch32v307 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.16 On authorized ch32v307 hardware record reset and serial checksum against the oracle.
- [x] 20.17 Check stm32f4 sensor clamp with a VM oracle.
- [x] 20.18 Bind stm32f4 startup and vectors to the board definition. Check the reset entry.
- [x] 20.19 Link stm32f4 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.20 On authorized stm32f4 hardware record reset and serial checksum against the oracle.
- [x] 20.21 Check stm32h7 fixed filter with a VM oracle.
- [x] 20.22 Bind stm32h7 startup and vectors to the board definition. Check the reset entry.
- [x] 20.23 Link stm32h7 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.24 On authorized stm32h7 hardware record reset and serial checksum against the oracle.
- [x] 20.25 Check rp2040 PID step with a VM oracle.
- [x] 20.26 Bind rp2040 startup and vectors to the board definition. Check the reset entry.
- [x] 20.27 Link rp2040 firmware and audit flash, stack, slab and telemetry totals.
- [ ] 20.28 On authorized rp2040 hardware record reset and serial checksum against the oracle.

## 21. Instruction families

Owner scope includes prpl-backend-llvm, prpl-backend-wasm-lite.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §17.

- [x] 21.1 Inspect AVX2 output in the selected hot loop.
- [x] 21.2 Execute AVX2 tail and overflow fixtures on a matching target.
- [x] 21.3 Compare AVX2 against scalar on the same host with fixed thread counts.
- [x] 21.4 Inspect AVX-512 output in the selected hot loop.
- [x] 21.5 Execute AVX-512 tail and overflow fixtures on a matching target.
- [x] 21.6 Compare AVX-512 against scalar on the same host with fixed thread counts.
- [x] 21.7 Inspect NEON output in the selected hot loop.
- [ ] 21.8 Execute NEON tail and overflow fixtures on a matching target.
- [ ] 21.9 Compare NEON against scalar on the same host with fixed thread counts.
- [x] 21.10 Inspect SVE output in the selected hot loop.
- [ ] 21.11 Execute SVE tail and overflow fixtures on a matching target.
- [ ] 21.12 Compare SVE against scalar on the same host with fixed thread counts.
- [x] 21.13 Inspect WASM SIMD128 output in the selected hot loop.
- [x] 21.14 Execute WASM SIMD128 tail and overflow fixtures on a matching target.
- [x] 21.15 Compare WASM SIMD128 against scalar on the same host with fixed thread counts.

## 22. NumPy counterparts

Owner scope includes std/array, prpl-stdlib, prpl-backend-c11.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §16.

- [x] 22.1 Implement `array`. Reject ragged rows.
- [x] 22.2 Implement `asarray`. Verify shared compatible input.
- [x] 22.3 Implement `zeros`. Test zero axes.
- [x] 22.4 Implement `ones`. Check integer dtype.
- [x] 22.5 Implement `full`. Reject lossy fill.
- [x] 22.6 Implement `zeros_like`. Preserve dtype and shape.
- [x] 22.7 Implement `arange`. Check negative steps and zero rejection.
- [x] 22.8 Implement `linspace`. Check included and excluded endpoints.
- [x] 22.9 Implement `meshgrid`. Check xy versus ij order.
- [x] 22.10 Implement `diag`. Test an offset diagonal.
- [x] 22.11 Implement `eye`. Test rectangular identity.
- [x] 22.12 Implement `reshape`. Check inferred dimensions.
- [x] 22.13 Implement `transpose`. Verify stride permutation.
- [x] 22.14 Implement `ravel`. Report noncontiguous copies.
- [x] 22.15 Implement `slice`. Check reversed axes.
- [x] 22.16 Implement `take`. Check out-of-range indices.
- [x] 22.17 Implement `mask`. Reject incompatible shapes.
- [x] 22.18 Implement `where`. Verify broadcast branches.
- [x] 22.19 Implement `concatenate`. Reject differing ranks.
- [x] 22.20 Implement `stack`. Verify inserted axis.
- [x] 22.21 Implement `broadcast_to`. Keep repeated addresses read-only.
- [x] 22.22 Implement `add`. Check overflow.
- [x] 22.23 Implement `subtract`. Check signed bounds.
- [x] 22.24 Implement `multiply`. Test broadcast columns.
- [x] 22.25 Implement `divide`. Check zero handling.
- [x] 22.26 Implement `power`. Test integer exponent limits.
- [x] 22.27 Implement `abs`. Check minimum signed integer.
- [x] 22.28 Implement `sqrt`. Check domain and zero.
- [x] 22.29 Implement `sin`. Compare quadrant boundaries.
- [x] 22.30 Implement `cos`. Compare quadrant boundaries.
- [x] 22.31 Implement `exp`. Check overflow.
- [x] 22.32 Implement `log`. Check near one.
- [x] 22.33 Implement `clip`. Reject inverted bounds.
- [x] 22.34 Implement `isnan`. Distinguish nulls.
- [x] 22.35 Implement `isfinite`. Check infinities.
- [x] 22.36 Implement `sum`. Check cancellation order.
- [x] 22.37 Implement `mean`. Check promoted accumulator.
- [x] 22.38 Implement `std`. Verify degrees of freedom.
- [x] 22.39 Implement `var`. Test large offsets.
- [x] 22.40 Implement `min`. Check empty axis.
- [x] 22.41 Implement `max`. Check signed zeros.
- [x] 22.42 Implement `argmin`. Select first tie.
- [x] 22.43 Implement `argmax`. Select first tie.
- [x] 22.44 Implement `cumsum`. Check axis order.
- [x] 22.45 Implement `quantile`. Compare interpolation at repeated values.
- [x] 22.46 Implement `sort`. Preserve equal keys.
- [x] 22.47 Implement `argsort`. Check inverse permutation.
- [x] 22.48 Implement `unique`. Verify counts and order.
- [x] 22.49 Implement `dot`. Check inner dimensions.
- [x] 22.50 Implement `matmul`. Verify batched broadcasting.
- [x] 22.51 Implement `default_rng`. Reproduce a frozen seed stream.
- [x] 22.52 Implement `uniform`. Verify endpoint exclusion.
- [x] 22.53 Implement `normal`. Compare deterministic samples and moments.
- [x] 22.54 Implement `save`. Verify numeric NPY header.
- [x] 22.55 Implement `load`. Reject pickled object arrays.

## 23. Pandas counterparts

Owner scope includes std/frame, prpl-stdlib, prpl-interop.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §16, §4, §9.

- [x] 23.1 Validate equal length and label alignment when constructing a typed frame.
- [x] 23.2 Keep validity bitmaps separate from NaN and empty strings.
- [x] 23.3 Implement `read_csv`. Read quoted multiline values across chunks.
- [x] 23.4 Implement `to_csv`. Round-trip null conventions.
- [x] 23.5 Implement `read_parquet`. Verify projected nullable columns.
- [x] 23.6 Implement `to_parquet`. Verify independent reader results.
- [x] 23.7 Implement `Index`. Test duplicate labels.
- [x] 23.8 Implement `Categorical`. Preserve category order.
- [x] 23.9 Implement `head`. Check shorter input.
- [x] 23.10 Implement `tail`. Check negative counts.
- [x] 23.11 Implement `select`. Preserve column order.
- [x] 23.12 Implement `loc`. Check label ranges.
- [x] 23.13 Implement `iloc`. Check positional boundaries.
- [x] 23.14 Implement `filter`. Reject nullable masks without an explicit policy.
- [x] 23.15 Implement `drop`. Reject a missing label.
- [x] 23.16 Implement `rename`. Reject collisions.
- [x] 23.17 Implement `assign`. Verify derived columns.
- [x] 23.18 Implement `apply`. Check typed pure callbacks.
- [x] 23.19 Implement `astype`. Report the failing row.
- [x] 23.20 Implement `reset_index`. Preserve displaced labels.
- [x] 23.21 Implement `replace`. Check exact matching.
- [x] 23.22 Implement `copy`. Prove mutation isolation.
- [x] 23.23 Implement `unique`. Keep first appearance.
- [x] 23.24 Implement `value_counts`. Verify null inclusion.
- [x] 23.25 Implement `sort_values`. Check stable ties.
- [x] 23.26 Implement `concat`. Align unequal column sets.
- [x] 23.27 Implement `isna`. Compare missing and empty entries.
- [x] 23.28 Implement `fillna`. Preserve the column dtype.
- [x] 23.29 Implement `dropna`. Test selected columns.
- [x] 23.30 Implement `drop_duplicates`. Keep the chosen occurrence.
- [x] 23.31 Implement `groupby`. Verify composite null keys.
- [x] 23.32 Implement `sum`. Check group overflow.
- [x] 23.33 Implement `mean`. Verify valid counts.
- [x] 23.34 Implement `min`. Check an empty group.
- [x] 23.35 Implement `max`. Ignore nulls by policy.
- [x] 23.36 Implement `count`. Count valid rows.
- [x] 23.37 Implement `agg`. Compare multiple reductions.
- [x] 23.38 Implement `join`. Check repeated index keys.
- [x] 23.39 Implement `merge`. Check inner, outer, left and right multiplicity.
- [x] 23.40 Implement `pivot_table`. Check duplicate cell aggregation.
- [x] 23.41 Implement `melt`. Check output row order.
- [x] 23.42 Implement `rolling`. Preserve partial windows across chunks.
- [x] 23.43 Implement `resample`. Cover a named-zone clock change.
- [x] 23.44 Implement `describe`. Compare quartiles and counts.
- [x] 23.45 Test partitioned grouping under an enforced spill limit and cancellation.
- [x] 23.46 Compare hash join with ordered merge on skewed keys.

## 24. Scientific algorithms

Owner scope includes prpl-stdlib, native numerical kernels.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §22.

- [x] 24.1 Freeze permissive provider licenses and exact versions. Reject undeclared runtime dependencies.
- [x] 24.2 Implement `linalg.solve`. Check pivoted LU residual and singular failure.
- [x] 24.3 Implement `linalg.cholesky`. Reject indefinite input.
- [x] 24.4 Implement `linalg.qr`. Check reconstruction and orthogonality.
- [x] 24.5 Implement `linalg.svd`. Check singular values and reconstruction.
- [x] 24.6 Implement `linalg.lstsq`. Verify minimum norm under rank loss.
- [x] 24.7 Implement `linalg.eigh`. Check repeated eigenvalue subspaces.
- [x] 24.8 Implement `linalg.norm`. Avoid overflow on scaled vectors.
- [x] 24.9 Implement `linalg.det`. Verify pivot sign.
- [x] 24.10 Implement `fft.fft`. Compare impulse and prime sizes to direct DFT.
- [x] 24.11 Implement `fft.ifft`. Check inverse normalization.
- [x] 24.12 Implement `fft.rfft`. Check odd-length output.
- [x] 24.13 Implement `fft.irfft`. Recover original length.
- [x] 24.14 Implement `signal.convolve`. Verify direct convolution modes.
- [x] 24.15 Implement `signal.fftconvolve`. Check padding against direct output.
- [x] 24.16 Implement `signal.correlate`. Verify lag direction.
- [x] 24.17 Implement `signal.sosfilt`. Compare chunked state with one pass.
- [x] 24.18 Implement `signal.find_peaks`. Verify plateau positions.
- [x] 24.19 Implement `optimize.brentq`. Reject invalid brackets.
- [x] 24.20 Implement `optimize.minimize`. Verify bounded L-BFGS-B convergence.
- [x] 24.21 Implement `optimize.least_squares`. Check trust-region termination.
- [x] 24.22 Implement `optimize.curve_fit`. Recover known coefficients.
- [x] 24.23 Implement `optimize.root`. Verify a coupled residual and iteration limits.
- [x] 24.24 Implement `integrate.quad`. Check error estimates on analytic functions.
- [x] 24.25 Implement `integrate.solve_ivp`. Compare RK45 exponential decay.
- [x] 24.26 Implement `interpolate.linear`. Verify knots and range errors.
- [x] 24.27 Implement `interpolate.pchip`. Check monotone inputs for overshoot.
- [x] 24.28 Implement `sparse.csr`. Coalesce duplicate entries.
- [x] 24.29 Implement `sparse.matvec`. Verify empty rows.
- [x] 24.30 Implement `sparse.cg`. Check residual and breakdown.
- [x] 24.31 Implement `spatial.cdist`. Check blocked distances.
- [x] 24.32 Implement `spatial.kdtree`. Compare exact neighbors with exhaustive search.
- [x] 24.33 Implement `ndimage.gaussian_filter`. Check impulse and edge modes.
- [x] 24.34 Implement `ndimage.label`. Compare component connectivity.
- [x] 24.35 Implement `stats.median`. Check even and odd lengths.
- [x] 24.36 Implement `stats.pearsonr`. Handle constant samples.
- [x] 24.37 Implement `stats.ttest_ind`. Compare unequal-variance results.
- [x] 24.38 Implement `stats.normal_cdf`. Check tail accuracy.
- [x] 24.39 Implement `stats.zscore`. Check constant vectors.
- [x] 24.40 Implement `stats.linregress`. Fit a known slope.
- [x] 24.41 Compare blocked matmul with scalar across size classes. Include packing.
- [x] 24.42 Measure prime FFT planning and reuse against direct transforms.
- [x] 24.43 Measure convolution crossover for each supported precision.
- [x] 24.44 Reject an accelerated provider that violates the frozen residual bound.

## 25. Matplotlib counterparts

Owner scope includes std/plot, native renderers, web.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §22, §23.

- [x] 25.1 Define a backend-neutral scene. Round-trip data coordinates and accessible labels.
- [x] 25.2 Implement `figure`. Verify physical dimensions.
- [x] 25.3 Implement `axes`. Check viewport clipping.
- [x] 25.4 Implement `subplots`. Check panel order.
- [x] 25.5 Implement `axis`. Test aspect constraints.
- [x] 25.6 Implement `xlim`. Check reversed extent.
- [x] 25.7 Implement `ylim`. Test constant input.
- [x] 25.8 Implement `xticks`. Match explicit positions.
- [x] 25.9 Implement `yticks`. Check localized labels.
- [x] 25.10 Implement `xlabel`. Preserve units.
- [x] 25.11 Implement `ylabel`. Measure rotated text.
- [x] 25.12 Implement `title`. Avoid panel overlap.
- [x] 25.13 Implement `text`. Verify anchored placement.
- [x] 25.14 Implement `legend`. Match series labels.
- [x] 25.15 Implement `tight_layout`. Prevent clipped text.
- [x] 25.16 Implement `plot`. Break lines at missing values.
- [x] 25.17 Implement `scatter`. Check per-point colors.
- [x] 25.18 Implement `bar`. Check negative baselines.
- [x] 25.19 Implement `hist`. Include final bin endpoint.
- [x] 25.20 Implement `boxplot`. Check whisker policy.
- [x] 25.21 Implement `imshow`. Verify image origin.
- [x] 25.22 Implement `contour`. Check saddle cells.
- [x] 25.23 Implement `errorbar`. Reject negative uncertainties.
- [x] 25.24 Implement `fill_between`. Separate masked segments.
- [x] 25.25 Implement `scatter_matrix`. Verify frame column order.
- [x] 25.26 Implement `linear_scale`. Check inverse mapping.
- [x] 25.27 Implement `log_scale`. Handle nonpositive values.
- [x] 25.28 Implement `colorbar`. Match domain endpoints.
- [x] 25.29 Implement `save_svg`. Verify semantic vector markup.
- [x] 25.30 Implement `save_png`. Compare decoded pixels within fixed tolerance.
- [x] 25.31 Implement `show`. Check browser focus and redraw.
- [x] 25.32 Compare accessible table values with plotted points and units.
- [x] 25.33 Keep headless export independent of browser and Python dependencies.

## 26. NVIDIA provider

Owner scope includes prpl-backend-gpu, native CUDA adapter.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §18, §22.

- [x] 26.1 Discover the CUDA driver dynamically. Check missing and incompatible versions.
- [ ] 26.2 Load target PTX through the Driver API. Check a mismatched entry point.
- [x] 26.3 Bind CUDA arguments from the shared layout. Verify width and alignment.
- [ ] 26.4 Transfer device buffers and compare round-trip bytes after synchronization.
- [ ] 26.5 Launch CUDA SAXPY on a physical NVIDIA device and verify all tail values.
- [ ] 26.6 Run CUDA integer affine overflow boundaries against the CPU.
- [ ] 26.7 Verify CUDA elementwise binary updates and alias rejection.
- [ ] 26.8 Verify CUDA DLPack handoff between streams. Check final release.
- [ ] 26.9 Compare optional cuBLAS matmul with the portable kernel including transfers.
- [ ] 26.10 Capture CUDA event times and synchronized wall time separately.
- [ ] 26.11 Recover from a failed launch without stale output or leaked memory.

## 27. AMD provider

Owner scope includes prpl-backend-gpu, native HIP adapter.
See [requirements](specs/backend-facade-and-targets/spec.md) and [acceptance rules](qualification.md).
Depends on §18, §22.

- [ ] 27.1 Identify a supported GPU and ROCm combination. Reject unsupported ISA selection.
- [x] 27.2 Lower verified PIR to HIP source. Reject unsupported effects.
- [x] 27.3 Build an architecture-specific code object. Check its target metadata.
- [ ] 27.4 Load the code object with HIP. Test missing module and function recovery.
- [x] 27.5 Bind HIP arguments from the shared layout. Verify width and alignment.
- [ ] 27.6 Transfer device buffers and compare synchronized bytes.
- [ ] 27.7 Launch HIP SAXPY on physical AMD hardware and verify all tail values.
- [ ] 27.8 Run HIP integer affine overflow boundaries against the CPU.
- [ ] 27.9 Verify HIP elementwise binary updates and alias rejection.
- [ ] 27.10 Verify ROCm DLPack handoff between streams. Count final releases.
- [ ] 27.11 Compare optional rocBLAS matmul with the portable kernel including transfers.
- [ ] 27.12 Capture HIP event times and synchronized wall time separately.
- [ ] 27.13 Recover from an exhausted device allocation without stale output.

## 28. Design system and controls

Owner scope includes examples/design_tokens_tui, scripts/pages_assets, web.
See [requirements](specs/web-design-system/spec.md) and [acceptance rules](qualification.md).
Depends on §1.

- [x] 28.1 Generate PRPL palette roles from the token source. Reject unresolved references.
- [x] 28.2 Generate matching Web theme roles. Compare computed colors to PRPL values.
- [x] 28.3 Generate spacing and typography scales. Test long Bulgarian labels.
- [x] 28.4 Apply shared motion settings. Check reduced and disabled motion.
- [x] 28.5 Move climate transitions into one PRPL model. Replay identical terminal and browser inputs.
- [x] 28.6 Render semantic Web controls in the preview and isolate source in another pane.
- [x] 28.7 Render distinct terminal settings and reset states. Check cancel and confirm.
- [x] 28.8 Implement accessible `button`. Check keyboard activation.
- [x] 28.9 Implement accessible `link`. Check destination.
- [x] 28.10 Implement accessible `checkbox`. Verify mixed state.
- [x] 28.11 Implement accessible `switch`. Announce the selected state.
- [x] 28.12 Implement accessible `radio group`. Check arrow navigation.
- [x] 28.13 Implement accessible `tabs`. Preserve focus on selection.
- [x] 28.14 Implement accessible `slider`. Check keyboard bounds.
- [x] 28.15 Implement accessible `text field`. Associate validation errors.
- [x] 28.16 Implement accessible `select`. Test keyboard dismissal.
- [x] 28.17 Implement accessible `disclosure`. Expose expanded state.
- [x] 28.18 Implement accessible `dialog`. Return focus on close.
- [x] 28.19 Implement accessible `tooltip`. Show on focus.
- [x] 28.20 Implement accessible `notice`. Announce updates.
- [x] 28.21 Implement accessible `progress`. Handle unknown duration.
- [x] 28.22 Implement accessible `table`. Associate headers.
- [x] 28.23 Implement accessible `menu`. Test dismissal.
- [x] 28.24 Implement accessible `form`. Focus the first invalid input.
- [x] 28.25 Implement `stack` layout. Verify spacing tokens.
- [x] 28.26 Implement `grid` layout. Reflow at 320 pixels.
- [x] 28.27 Implement `scroll` layout. Keep focused children visible.
- [x] 28.28 Implement `flex` layout. Check long text.
- [x] 28.29 Implement `surface` layout. Check elevation in forced colors.
- [x] 28.30 Bind studio properties to rendered state and generated source. Verify one edited value.
- [x] 28.31 Label desktop, mobile and MCU output as source previews until each target runs.
- [x] 28.32 Replace simulated GPU agreement with verified readback or unavailable state.
- [x] 28.33 Bind RGB565 proof to the actual packer. Test a deliberately wrong mask.
- [x] 28.34 Limit spring claims to verified behavior. Compare sampled motion against its stated bounds.
- [x] 28.35 Adopt shared controls in the documentation. Verify keyboard order.
- [x] 28.36 Adopt shared controls in the IDE. Preserve editor focus.
- [x] 28.37 Adopt shared controls in the Performance Lab. Verify displayed values against receipts.
- [x] 28.38 Measure first render, interaction latency and memory after repeated theme changes.

## 29. README and orientation

Owner scope includes prpl-config templates, scripts, web.
See [requirements](specs/language-learning-and-reference/spec.md) and [acceptance rules](qualification.md).
Depends on §2, §28, §11.

- [x] 29.1 Rewrite the first README program in docs/readme_doc_test.prpl. Check its output.
- [x] 29.2 Regenerate the README from templates and verify its links.
- [x] 29.3 Run the clean-directory install and build lesson.
- [x] 29.4 Run the same example and test in the IDE.
- [x] 29.5 Repair a legacy delimiter using the printed diagnostic.
- [x] 29.6 Separate the six main sections. Check active navigation.
- [x] 29.7 Move experiments to a labeled lab and verify return links.
- [x] 29.8 Add breadcrumbs and test deep links.
- [x] 29.9 Scope previous and next links to each section.
- [x] 29.10 Display search result sections and verify destinations.
- [x] 29.11 Restore the originating lesson when leaving the IDE.
- [x] 29.12 Remove the comparison article from generators and source inventories.
- [x] 29.13 Check search, recording scripts and required-page tests for removed links.
- [x] 29.14 Verify the unlisted redirect reaches a useful guide.
- [x] 29.15 Replay Web, Math and Lazy tabs with exact IDE projects.
- [x] 29.16 Check the five demo destinations and order.
- [x] 29.17 Expose Web under Guides and Examples. Check both routes.
- [x] 29.18 Trace one request through validation to a rendered browser response.
- [x] 29.19 Explain browser and server responsibilities with a rejected browser capability.
- [x] 29.20 Replay a malformed request and corrected submission.
- [x] 29.21 Verify file creation and editing through the mobile drawer.
- [x] 29.22 Keep selected OTel and WAT tabs stable across runs.
- [x] 29.23 Test resizable editor panes and keyboard resizing.
- [x] 29.24 Verify cancellation of a long browser program.
- [x] 29.25 Check Chapter 5 CSV fixtures and all chapter IDE links.
- [x] 29.26 Record actual JIT and VM execution for each original core lesson. Report unsupported JIT input.

## 30. Language book and reference

Owner scope includes docs/books_doc_test.prpl, scripts.
See [requirements](specs/language-learning-and-reference/spec.md) and [acceptance rules](qualification.md).
Depends on §29, §4, §6, §7, §8, §9.

- [x] 30.1 Generate a searchable construct index with stable anchors.
- [x] 30.2 Replay old bookmarks and verify relevant sections.
- [x] 30.3 Publish exact passing formatted programs with required fixtures.
- [x] 30.4 Verify Run and Test select the correct action and level.
- [x] 30.5 Teach the original type conflict and both working alternatives.
- [x] 30.6 Teach package aliases with conflicting symbols.
- [x] 30.7 Generate operator precedence and migration examples from tests.
- [x] 30.8 Publish registry lookup and unknown-code recovery.
- [x] 30.9 Show a parsed validation error and repair.
- [x] 30.10 Reformat a zoned date and reverse it.
- [x] 30.11 Show offline and configured clock results.
- [x] 30.12 Replay the readings lesson with the off-by-one edit and repair.
- [x] 30.13 Show empty and omitted slice endpoints.
- [x] 30.14 Show reverse steps and invalid bound recovery.
- [x] 30.15 Verify record spread precedence in a complete program.
- [x] 30.16 Show nested destructuring with optional fields.
- [x] 30.17 Declare mandatory lessons in the curriculum. Reject a missing lesson.
- [x] 30.18 Verify regenerated books and native replay bytewise.

## 31. Execution and hardware lessons

Owner scope includes docs/books_doc_test.prpl, docs/guides.
See [requirements](specs/execution-guides/spec.md) and [acceptance rules](qualification.md).
Depends on §29, §11, §13, §18, §17, §14, §15.

- [x] 31.1 Compare cap 1, 2 and 0 with measured overlap.
- [x] 31.2 Teach cancellation and retry with numbered worker events.
- [x] 31.3 Replay the JSONL Decimal after scope exit. Verify 100.50 on both engines.
- [x] 31.4 Show budget exhaustion and recovery with observed counters.
- [x] 31.5 Compare allocation policies with Ring, Board and spill behavior.
- [x] 31.6 Trace a build and explain its three phases.
- [x] 31.7 Read runtime span parents and units from the standalone executable.
- [x] 31.8 Separate VM function events from timed spans.
- [x] 31.9 Compare native run with profile and stream outputs.
- [x] 31.10 Repair disabled tracing and explain collector ingestion.
- [x] 31.11 Show a complete freestanding project with toolchain, board selection and exact build commands.
- [x] 31.12 Explain startup, GPIO mapping and bounded storage using a real linker map.
- [x] 31.13 Reproduce a board overflow and teach a verified smaller configuration.
- [x] 31.14 Generate one page per MCU from its exact build and available execution evidence.
- [x] 31.15 Teach CPU SAXPY by hand. Compare one output with the VM.
- [x] 31.16 Show how to inspect shader formats, launch sizes and argument layout.
- [ ] 31.17 Teach CUDA device discovery, allocation, launch and readback using matching hardware evidence.
- [ ] 31.18 Teach ROCm compatibility, code objects and HIP readback using matching hardware evidence.
- [x] 31.19 Teach automatic fallback versus explicit device failure on a CPU-only host.
- [x] 31.20 Show SIMD instruction selection and scalar tails in a measured kernel.
- [x] 31.21 Trace an Arrow borrow and release through a real Python consumer.
- [ ] 31.22 Show inter-stream DLPack handoff and a rejected copy-free conversion.
- [x] 31.23 Replay generation and linking of a C consumer with the packaged compiler.
- [x] 31.24 Teach a complete BPE load, encode, decode and model replacement.
- [x] 31.25 Teach BPE training with a held-out independent compatibility check.

## 32. Scientific workflow

Owner scope includes examples, docs/books_doc_test.prpl.
See [requirements](specs/native-data-science/spec.md) and [acceptance rules](qualification.md).
Depends on §25, §24, §29.

- [x] 32.1 Generate a deterministic station input with quoted cells, gaps and independent expected records.
- [x] 32.2 Validate and join station metadata. Verify every rejected row.
- [x] 32.3 Publish rolling summaries with an independent group oracle.
- [x] 32.4 Borrow a measurement column and verify alignment after filtering.
- [x] 32.5 Estimate a known frequency from the filtered series. Compare the spectral peak.
- [x] 32.6 Fit a known trend and report failure for insufficient samples.
- [x] 32.7 Export the trend and residual panels. Verify labeled coordinates.
- [x] 32.8 Read exported Parquet back and verify row identity and missingness.
- [x] 32.9 Replay the project from a clean native installation without Python.
- [x] 32.10 Replay supported steps in the IDE. Display precise diagnostics for unsupported actions.

## 33. Visual evidence and usability

Owner scope includes scripts, web, docs/studies.
See [requirements](specs/execution-guides/spec.md) and [acceptance rules](qualification.md).
Depends on §31, §30, §32.

- [x] 33.1 Map every figure to a source and question. Reject unsupported artwork.
- [x] 33.2 Bind captures to source, revision, inputs and backend. Reject stale events.
- [x] 33.3 Add a source-linked `slice` replay with input changes. Verify selected indices.
- [x] 33.4 Add a source-linked `cap` replay with input changes. Verify emission order.
- [x] 33.5 Add a source-linked `memory` replay with input changes. Verify owner transitions.
- [x] 33.6 Add a source-linked `HTTP` replay with input changes. Verify handler results.
- [x] 33.7 Add a source-linked `trace` replay with input changes. Verify parent spans.
- [x] 33.8 Show unavailable evidence for missing device results.
- [x] 33.9 Check distributed views against matching event captures.
- [x] 33.10 Verify keyboard stepping against recorded order.
- [x] 33.11 Compare reduced motion with the equivalent event table.
- [x] 33.12 Check tables at 320, 390 and 1440 pixels under normal and doubled zoom.
- [x] 33.13 Check copied code and keyboard scrolling at narrow widths.
- [x] 33.14 Extend the [usability protocol](../../../docs/studies/USABILITY_STUDY_PROTOCOL.md) with Web, types, slices and compiled tracing.
- [ ] 33.15 Record authorized learner sessions separately from automated runs.
- [ ] 33.16 Replay each failed navigation journey after its repair.

## 34. Performance experiments

Owner scope includes benchmarks, prpl-backend-c11, scripts/gauntlet_lab.py.
See [requirements](specs/memory-and-execution-runtime/spec.md) and [acceptance rules](qualification.md).
Depends on §11, §22, §17.

- [x] 34.1 Record ten paired runs with randomized order and fixed inputs. Preserve outliers.
- [x] 34.2 Measure temporary allocation and copy counts for gateway bodies.
- [x] 34.3 Sweep gateway workers at 1, 4, 8 and 16 with tracing disabled and enabled.
- [x] 34.4 Verify 50,000 gateway requests per second with zero lost failover requests.
- [x] 34.5 Verify native HTTP p99 below 25 ms at 100 clients.
- [x] 34.6 Check flat gateway live RSS below 32 MiB during repeated outages.
- [x] 34.7 Compare the same route mix with Go, Express and Hono. Validate every response.
- [x] 34.8 Isolate regex cache storage at eight lanes. Compare retained bytes against alpha.7.
- [x] 34.9 Share immutable constant regex programs and verify concurrent matches.
- [x] 34.10 Bound dynamic regex storage lazily. Test eviction and repeated invalid patterns.
- [x] 34.11 Replace per-row station string splitting with checked byte slices. Compare malformed-row diagnostics.
- [x] 34.12 Merge worker-local station totals deterministically. Compare output at 1, 8 and 16 lanes.
- [x] 34.13 Check the 100K station output against VM and independent truth.
- [x] 34.14 Verify 10M rows below two seconds and 16 MiB RSS. Preserve the sanitized checksum.
- [x] 34.15 Check 100 consecutive 1 MiB outputs on C11, VM and browser WASM.
- [x] 34.16 Assert stable WASM pages from request 10 and VM RSS below 64 MiB with no sustained growth.
- [x] 34.17 Measure vector ingestion, planning and publication separately. Preserve durable acknowledgment ordering.
- [x] 34.18 Compare packed traversal and scalar scores against exhaustive neighbors.
- [x] 34.19 Qualify the 10K vector prefix under four seconds with indexing under 1.5 seconds.
- [x] 34.20 Repeat the unchanged matched-host DBpedia 100K comparison at ef 64 and 128.
- [ ] 34.21 Check the 100K targets in the [qualification contract](qualification.md) against raw measurements.
- [x] 34.22 Generate accessible latency, memory and recall charts. Reject missing or substituted measurements.
- [x] 34.23 Compare fixed-shape numeric loops with scalar bounds checks on identical inputs.
- [x] 34.24 Measure cold build and one-function edit time using the same workspace.
- [x] 34.25 Verify projected dictionary lookups avoid linear scans on a large schema.
- [x] 34.26 Profile JSON body decoding and distinguish raw input from schema copies.
- [x] 34.27 Measure independent worker progress while one vector segment stalls.
- [x] 34.28 Test reader snapshots during concurrent vector publication.
- [x] 34.29 Replay ten VM uploads below 45 MiB with unchanged step budgets.
- [x] 34.30 Replay vector crash recovery and check every acknowledged update.
- [x] 34.31 Verify the vector backup restores 10,000 rows and rejects a corrupted copy.

## 35. Native scalar and array math

Owner scope includes prpl-stdlib, prpl-check, prpl-backend-c11, prpl-backend-gpu.
See [requirements](specs/native-math-and-scheduling/spec.md) and [acceptance rules](qualification.md).
Depends on §16, §19–22, §26 and §27.

- [x] 35.1 Inventory every scalar builtin against VM, native and GPU lowering. Report missing implementations.
- [x] 35.2 Replace GPU math prefix acceptance with typed operation lookup. Reject an unknown member.
- [x] 35.3 Freeze finite accuracy bounds and zero, subnormal, infinity and NaN results per precision.
- [x] 35.4 Generate independent high-precision fixtures offline. Refuse inconclusive rounding intervals.
- [x] 35.5 Preserve existing unit-aware radians behavior. Reject incompatible angles.
- [x] 35.6 Check Decimal methods reject silent binary conversion.
- [x] 35.7 Qualify `abs` for f32 and f64. Check that -0 becomes +0.
- [x] 35.8 Qualify `copysign` for f32 and f64. Check that 1 with negative zero becomes -1.
- [x] 35.9 Qualify `floor` for f32 and f64. Check that -1.25 becomes -2.
- [x] 35.10 Qualify `ceil` for f32 and f64. Check that -1.25 becomes -1.
- [x] 35.11 Qualify `trunc` for f32 and f64. Check that -1.75 becomes -1.
- [x] 35.12 Qualify `round_even` for f32 and f64. Check that 2.5 becomes 2.
- [x] 35.13 Qualify `sqrt` for f32 and f64. Check that 9 becomes 3.
- [x] 35.14 Qualify `cbrt` for f32 and f64. Check that -8 becomes -2.
- [x] 35.15 Qualify `hypot` for f32 and f64. Check that 3 and 4 give 5.
- [x] 35.16 Qualify `fma` for f32 and f64. Check that 2 times 3 plus 4 gives 10.
- [x] 35.17 Qualify `pow` for f32 and f64. Check that 2 raised to -3 gives 0.125.
- [x] 35.18 Qualify `exp` for f32 and f64. Check that 0 gives 1.
- [x] 35.19 Qualify `expm1` for f32 and f64. Check that a tiny positive input stays positive.
- [x] 35.20 Qualify `exp2` for f32 and f64. Check that 3 gives 8.
- [x] 35.21 Qualify `log` for f32 and f64. Check that 1 gives zero.
- [x] 35.22 Qualify `log1p` for f32 and f64. Check that a tiny negative input stays negative.
- [x] 35.23 Qualify `log2` for f32 and f64. Check that 8 gives 3.
- [x] 35.24 Qualify `log10` for f32 and f64. Check that 100 gives 2.
- [x] 35.25 Qualify `sin` for f32 and f64. Check that negative zero stays negative.
- [x] 35.26 Qualify `cos` for f32 and f64. Check that zero gives 1.
- [x] 35.27 Qualify `tan` for f32 and f64. Check that zero gives zero.
- [x] 35.28 Qualify `asin` for f32 and f64. Check that 1 gives half pi.
- [x] 35.29 Qualify `acos` for f32 and f64. Check that -1 gives pi.
- [x] 35.30 Qualify `atan` for f32 and f64. Check that 1 gives π/4 radians.
- [x] 35.31 Qualify `atan2` for f32 and f64. Check that positive y and zero x give half pi.
- [x] 35.32 Qualify `sinh` for f32 and f64. Check that negative zero stays negative.
- [x] 35.33 Qualify `cosh` for f32 and f64. Check that zero gives 1.
- [x] 35.34 Qualify `tanh` for f32 and f64. Check that positive infinity gives 1.
- [x] 35.35 Qualify `asinh` for f32 and f64. Check that zero gives zero.
- [x] 35.36 Qualify `acosh` for f32 and f64. Check that 1 gives zero.
- [x] 35.37 Qualify `atanh` for f32 and f64. Check that zero gives zero.
- [x] 35.38 Qualify `erf` for f32 and f64. Check that zero gives zero.
- [x] 35.39 Qualify `erfc` for f32 and f64. Check that zero gives 1.
- [x] 35.40 Qualify `gamma` for f32 and f64. Check that 5 gives 24.
- [x] 35.41 Qualify `lgamma` for f32 and f64. Check that 2 gives zero.
- [x] 35.42 Qualify `nextafter` for f32 and f64. Check that zero toward 1 gives the smallest positive subnormal.
- [x] 35.43 Qualify `ldexp` for f32 and f64. Check that 0.75 scaled by two cubed gives 6.
- [x] 35.44 Qualify `frexp` for f32 and f64. Check that 6 decomposes to 0.75 and exponent 3.
- [x] 35.45 Test fused multiply-add against a separately rounded counterexample.
- [x] 35.46 Compare large-argument trigonometric reduction to offline references near multiples of half pi.
- [x] 35.47 Verify each supported array form against its scalar result with an odd-length tail.
- [x] 35.48 Inspect generated native loops for boxing or interpreter calls.
- [x] 35.49 Audit minimal binary dependencies and dead math elimination using a one-function fixture.
- [x] 35.50 Execute supported math fixtures on Linux x86-64. Record precision and actual provider.
- [ ] 35.51 Execute supported math fixtures on Linux Arm64. Record precision and actual provider.
- [ ] 35.52 Execute supported math fixtures on Windows x64. Record precision and actual provider.
- [ ] 35.53 Execute supported math fixtures on macOS Arm64. Record precision and actual provider.
- [x] 35.54 Execute supported math fixtures on browser WASM. Record precision and actual provider.
- [ ] 35.55 Execute supported math fixtures on CUDA. Record precision and actual provider.
- [ ] 35.56 Execute supported math fixtures on HIP. Record precision and actual provider.
- [ ] 35.57 Execute supported math fixtures on physical Vulkan. Record precision and actual provider.
- [x] 35.58 Execute supported math fixtures on WebGPU. Record precision and actual provider.
- [x] 35.59 Check the esp32c3 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.60 Check the esp32c6 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.61 Check the ch32v003 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.62 Check the ch32v307 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.63 Check the stm32f4 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.64 Check the stm32h7 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.65 Check the rp2040 math subset against the link budget. Verify supported results or precise refusals.
- [x] 35.66 Generate the math availability table from qualified results. Reject an unverified cell.

## 36. CPU topology and bounded parallelism

Owner scope includes prpl-vm, runtime/c11, native worker pools.
See [requirements](specs/native-math-and-scheduling/spec.md) and [acceptance rules](qualification.md).
Depends on §10, §17 and §35.

- [x] 36.1 Read the process CPU allowance. Exclude a masked core in a fixture.
- [x] 36.2 Distinguish physical cores from sibling threads. Verify against independent topology data.
- [x] 36.3 Map sockets to memory nodes. Test two nodes within one socket.
- [x] 36.4 Use bounded shared queues when locality data is absent. Verify complete output.
- [x] 36.5 Apply the active cap to nested array operations. Count simultaneous workers.
- [x] 36.6 Limit optional BLAS teams to their assigned budget. Check peak concurrency.
- [x] 36.7 Place scratch near its owning worker. Record local allocation and fallback counts.
- [x] 36.8 Partition uneven ranges once. Verify seven outputs across four workers.
- [x] 36.9 Compare local and remote stealing with a stalled worker. Preserve every result.
- [x] 36.10 Freeze reduction chunks independently of worker count. Compare cancellation-sensitive sums bitwise.
- [x] 36.11 Cancel nested work under pressure and verify a later job can reuse the pool.
- [x] 36.12 Check worker lifetime under the thread sanitizer across repeated pool shutdown.
- [x] 36.13 Measure throughput at one, two, four and eight permitted cores against serial.
- [ ] 36.14 Run a matched physical two-socket comparison with memory traffic per node.
- [x] 36.15 Teach users to read the cap, worker count and node placement in one trace.

## 37. Multiple devices and mixed execution

Owner scope includes prpl-backend-gpu, runtime device scheduler.
See [requirements](specs/native-math-and-scheduling/spec.md) and [acceptance rules](qualification.md).
Depends on §14, §26, §27 and §36.

- [x] 37.1 Resolve visible ordinals to device identities. Reorder visibility without stale selection.
- [x] 37.2 Reject duplicate or missing explicit devices before reserving buffers.
- [x] 37.3 Match operation and precision per device. Reject mixed groups missing a requested capability.
- [x] 37.4 Reserve all scratch and output bytes per device. Recover after a second-device refusal.
- [x] 37.5 Bound in-flight chunks under staging pressure. Verify producer backpressure.
- [x] 37.6 Plan disjoint SAXPY ranges for seven elements split four and three. Check output guards.
- [x] 37.7 Partition matrix rows across devices. Compare uneven final tiles to scalar.
- [x] 37.8 Partition independent FFT batches. Preserve batch order after reversed completion.
- [x] 37.9 Combine reduction leaves in deterministic order. Compare one-device output bitwise.
- [x] 37.10 Check asynchronous completion before reusing a device buffer.
- [ ] 37.11 Probe CUDA peer permissions separately in each direction. Verify transferred bytes.
- [ ] 37.12 Probe HIP peer permissions separately in each direction. Verify transferred bytes.
- [x] 37.13 Replay a denied peer route through bounded host staging. Preserve output order.
- [ ] 37.14 Stage NVIDIA to AMD through host memory. Compare synchronized readback.
- [ ] 37.15 Stage AMD to NVIDIA through host memory. Compare synchronized readback.
- [x] 37.16 Cancel a pending transfer. Count every final release once.
- [x] 37.17 Simulate loss of the second device. Prevent partial output visibility.
- [x] 37.18 Replay pure work under automatic placement. Prohibit replay of external effects.
- [x] 37.19 Verify explicit device failure leaves the group reusable after recovery.
- [ ] 37.20 Run uneven SAXPY on two NVIDIA GPUs. Verify physical identities and all output ranges.
- [ ] 37.21 Run uneven SAXPY on two AMD GPUs. Verify physical identities and all output ranges.
- [ ] 37.22 Run uneven SAXPY on one CPU and one NVIDIA GPU. Verify physical identities and all output ranges.
- [ ] 37.23 Run uneven SAXPY on one CPU and one AMD GPU. Verify physical identities and all output ranges.
- [ ] 37.24 Run uneven SAXPY on one NVIDIA and one AMD GPU. Verify physical identities and all output ranges.
- [ ] 37.25 Compare resident throughput against the fastest eligible single device.
- [ ] 37.26 Compare complete host round trips with identical input placement and final synchronization.
- [x] 37.27 Teach explicit device groups using one verified trace and one failed selection.

## 38. Target-specific native kernels

Owner scope includes prpl-backend-llvm, native kernel objects, packaging.
See [requirements](specs/native-math-and-scheduling/spec.md) and [acceptance rules](qualification.md).
Depends on §21, §34 and §35.

- [x] 38.1 Profile signed-byte dot products across aligned and odd sizes. Identify the limiting instructions.
- [x] 38.2 Profile dense matrix tiles including packing cost. Record the bottleneck by shape.
- [x] 38.3 Compare portable code against compiler vectorization at equal precision.
- [ ] 38.4 Compare target intrinsics against the fastest approved native library.
- [x] 38.5 Freeze a narrow kernel ABI with sizes and alignment. Reject unsupported layouts before entry.
- [ ] 38.6 Isolate specialized objects from the baseline. Verify startup on the minimum CPU.
- [x] 38.7 Inspect Linux x86-64 System V dispatch and record any measured gap after intrinsics.
- [x] 38.8 Evaluate a Linux x86-64 System V assembly candidate for the measured gap or document why no candidate qualifies.
- [x] 38.9 Check Linux x86-64 System V register preservation and stack alignment at the kernel boundary.
- [x] 38.10 Verify Linux x86-64 System V unwinding across the selected native call.
- [ ] 38.11 Inspect Windows x64 dispatch and record any measured gap after intrinsics.
- [ ] 38.12 Evaluate a Windows x64 assembly candidate for the measured gap or document why no candidate qualifies.
- [ ] 38.13 Check Windows x64 register preservation and stack alignment at the kernel boundary.
- [ ] 38.14 Verify Windows x64 unwinding across the selected native call.
- [ ] 38.15 Inspect Linux Arm64 AAPCS64 dispatch and record any measured gap after intrinsics.
- [ ] 38.16 Evaluate a Linux Arm64 AAPCS64 assembly candidate for the measured gap or document why no candidate qualifies.
- [ ] 38.17 Check Linux Arm64 AAPCS64 register preservation and stack alignment at the kernel boundary.
- [ ] 38.18 Verify Linux Arm64 AAPCS64 unwinding across the selected native call.
- [ ] 38.19 Inspect Apple Arm64 dispatch and record any measured gap after intrinsics.
- [ ] 38.20 Evaluate a Apple Arm64 assembly candidate for the measured gap or document why no candidate qualifies.
- [ ] 38.21 Check Apple Arm64 register preservation and stack alignment at the kernel boundary.
- [ ] 38.22 Verify Apple Arm64 unwinding across the selected native call.
- [x] 38.23 Verify the caller's floating-point environment after each specialized call.
- [x] 38.24 Check guard pages around unaligned inputs at each vector tail.
- [x] 38.25 Compare every specialized result with scalar under randomized boundary inputs.
- [x] 38.26 Test dispatch with a missing OS feature and verify the portable path.
- [ ] 38.27 Inspect NVIDIA machine code for the measured device kernel. Compare vendor primitive timing.
- [ ] 38.28 Inspect AMD machine code for the measured device kernel. Compare vendor primitive timing.
- [ ] 38.29 Measure MCU cycles and interrupt latency before enabling a board-specific kernel.
- [ ] 38.30 Report binary growth and workspace per variant. Reject a board budget overrun.
- [x] 38.31 Enforce the paired speed threshold in each selected size range. Reject a deliberately slower candidate.
- [ ] 38.32 Verify end-to-end benefit against the fastest eligible baseline before enabling a specialization.
- [x] 38.33 Document how to identify the executed kernel and force the portable reference.
- [x] 38.34 Compile the standalone SIMD lesson with GCC overflow warnings fatal. Verify nested fault recovery.

## 39. Local qualification

Owner scope includes tooling/standards, tests/hooks, release.sh.
See [requirements](specs/verification-testing-and-appsec-pipeline/spec.md) and [acceptance rules](qualification.md).
Depends on every other group, including the five projects after this section. Run this group last.

- [ ] 39.1 Set alpha.8 through its version owner. Verify generated release text.
- [ ] 39.2 Check diagnostic catalog ownership and dynamic factories.
- [ ] 39.3 Check shared constants and reusable fixture ownership.
- [ ] 39.4 Run complexity and file-length checks.
- [ ] 39.5 Verify formatting and lint checks.
- [ ] 39.6 Replay the applicable STRIDE inventory.
- [ ] 39.7 Verify exact compiler identity and native cache bypass.
- [ ] 39.8 Run compiler-owned feature cases with independent results.
- [ ] 39.9 Run the complete builtin target matrix with explicit unsupported cases.
- [ ] 39.10 Reject a modified candidate and verify recovery.
- [ ] 39.11 Compare alpha.7 diagnostics and migration effects.
- [ ] 39.12 Measure editor completion latency on large projected shapes.
- [ ] 39.13 Report paired workload regressions against the pinned baseline.
- [ ] 39.14 Replay quickstart against the packaged compiler.
- [ ] 39.15 Run language book hooks with missing-lesson recovery.
- [ ] 39.16 Run candidate CLI hooks and formatter checks.
- [ ] 39.17 Verify the rendered site with a broken-link negative control.
- [ ] 39.18 Measure per-core line and branch coverage.
- [ ] 39.19 Run independent mutation qualification with a green baseline.
- [ ] 39.20 Replay allocator and buffer proofs with CBMC.
- [ ] 39.21 Run the remaining applicable formal checks.
- [ ] 39.22 Verify proof output distinguishes sampled cases from formal proofs.
- [ ] 39.23 Reject empty mutation denominators and nonpassing baselines.
- [ ] 39.24 Check actual VM versus native engine labels on a failing tier fixture.
- [ ] 39.25 Reject documentation generation with zero executed cases.
- [ ] 39.26 Replay packaged runtime fault locations against source spans.
- [ ] 39.27 Record distribution time and disk usage per stage.
- [ ] 39.28 Rehearse all distribution stages from one clean revision.
- [ ] 39.29 Reject mismatched reports and verify restored evidence.
- [ ] 39.30 Rebuild assets independently and compare digests.
- [ ] 39.31 Record the candidate, open limitations and gate results in this change. Stop before publication.

### Alpha.8.6 recovery and delivery

See the [code and test audit](alpha86-audit.md) and [execution order](alpha86-delivery.md).
Run the early rejection checks while preparing the candidate. Keep 39.1–31 as final acceptance.
The publication checks describe a separately authorized operation.

- [ ] 39.32 Bind the base to the preceding public tag and digest. Reject a wrong baseline and retain the independent alpha.7 regressions.
- [ ] 39.33 Run the actual pre-push hook on simulated refs. Reject runner failure, changed source, missing evidence and a stale receipt, then accept the repaired fixture.
- [ ] 39.34 Make both release paths consume one required inventory. Remove each result in turn, reject missing, duplicate, skipped and failed checks, then restore and verify.
- [ ] 39.35 Exercise Taskfile conditions, dependencies, deferred failure, output, cache invalidation and deadlines against go-task and local publication doubles.
- [ ] 39.36 Verify run-private scratch, interruption, cancellation and cleanup with two concurrent runs. Preserve unrelated paths and surface failed cleanup.
- [ ] 39.37 Capture inputs before execution. Change a command, tool, dependency, fixture, compiler and output separately and verify precise invalidation and recovery.
- [ ] 39.38 Rebuild the compiler and tools independently. Reject a copied pair or changed archive. Bind all consumers to the compared bytes.
- [ ] 39.39 Verify worker limits at 2, 8 and 16 CPUs with actual starts, completions, failures and cancellation. Measure cold and warm scheduling.
- [ ] 39.40 Reproduce the packed float deletion and prior C11 misses. Record named assertions and recovery, then require a fresh complete mutation run with no timeouts.
- [ ] 39.41 Reconcile the public syntax API removals and structural scanner claims with 46.3–4. Compile prior clients and compare lexer outputs on both sides of chunk boundaries.
- [ ] 39.42 Expose verified and refuted contracts in the actual CLI. Reject unsupported proofs. Detect an incorrect transformation through the same production path.
- [ ] 39.43 Reject unsupported direct LLVM bodies or lower them faithfully. Execute emitted objects for scalar, index, assignment, call and loop cases against independent results.
- [ ] 39.44 Prove conservative interval rules for bit operations. Check every small interval, wide limits and overflow against exact evaluation and retained checks.
- [ ] 39.45 Specify sharding and error semantics. Match row identities and order across direct loops, saved streams, VM, native and supported virtual files, including invalid requests.
- [ ] 39.46 Exercise all 16 new provider rows on advertised targets with explicit unsupported diagnostics, invalid cases, boundaries, recovery and independent outputs.
- [ ] 39.47 Distinguish optimizer modes in the differential driver, assert pass execution, reduce mismatches and replay the advertised backend matrix. Review each claim in 46.1–16.
- [ ] 39.48 Resolve the tree and slab timeout mismatch. Repeat under idle and contended loads with the following test still passing and the expected suite status.
- [ ] 39.49 Check HTTP admission after transient resets and embedded cleanup with and without a trap. Detect deliberately wrong status, output and cleanup order.
- [ ] 39.50 Exercise install, upgrade, failure and rollback for all four tools in an empty prefix and clean image. Verify dry-run and upload inventories match.
- [ ] 39.51 Repair and replay every published lesson and navigation journey. Verify interactive vector comparison, task project, WASM, links, generated assets and source parity.
- [ ] 39.52 Require output parity for task timings and full-size independent answers for every language workload. Derive rankings from candidate-bound raw results.
- [ ] 39.53 Measure the complete critical path and the fixed sampling floor. Reconcile conflicting clocks before qualification. Reject late work before external writes.
- [ ] 39.54 Rehearse staged publication and interruption with local doubles. Refuse conflicting tags or assets. Verify exact resume and recovery without rewriting history.
- [ ] 39.55 After authorization, verify remote revision, tag, public assets, clean download, installation, Pages tree, live site and IDE bytes. Record elapsed time through live verification.
- [ ] 39.56 Align prpl-task package level with its build and default tests. Reject a missing declaration and replay the restored package through the full inventory.
- [ ] 39.57 Compare direct and saved sharded streams on the same input. Fail on missing or duplicated records across any supported backend.
- [ ] 39.58 Specify duplicate-hit semantics for interpolation search. Check every allowed result and require identical behavior where the contract specifies a unique index.
- [ ] 39.59 Count native compilations and prototype batching by compatible suite and memory policy. Retain isolated process witnesses and match every trial against the existing adapter.
- [ ] 39.60 Investigate the 11 field deletions outside the release diff in the [extended VM review](alpha86-recovery.md#vm-acceptance-and-extended-review). Require a failing witness and recovery or demonstrate equivalent behavior for each.

- [x] 39.61 Implement the [PRPL release status and packaged checks](alpha86-pipeline.md#where-prpl-takes-over). Verify interrupted runs, damaged data and recovery with the packaged tool tests.
- [ ] 39.62 Resolve every [bundled mutation finding](alpha86-pipeline.md#mutation-findings) and verify the full changed-line selection on the same clean revision within 1,200 seconds.
- [ ] 39.63 Compare the [recorded stage timings](alpha86-pipeline.md#local-measurements) against a complete eleven-step run. Verify reuse across phases and the total through live publication.
- [x] 39.64 Restore paired bars, separate baseline and optimized headers and expose all 84 builds in the comparison. Check five widths from 320 to 1280 pixels, links and generated site parity.

- [x] 39.65 Reproduce the [B-tree mismatch](alpha86-pipeline.md#follow-up-measurements-and-fixes). Verify partial and complete nodes on VM and C11, including independent expected slots and recovery.
- [ ] 39.66 Compare the same 37 uncached sanitizer builds in serial and parallel. Repeat the bundled C11 tests under the shared CPU budget. Keep every native comparison and both order checks.

## 40. Agent terminal and resource monitor

Owner scope includes examples/opencode_server, examples/opentui_rune_adapter, native terminal adapters.
See [requirements](specs/performance-projects/spec.md), [project design](projects.md) and [acceptance rules](qualification.md).
Depends on §14, §19 and §28.

- [x] 40.1 Pin libghostty-vt source, license and ABI. Reject a mismatched native library.
- [x] 40.2 Launch a Unix PTY and echo Unicode input through a real child process.
- [ ] 40.3 Launch Windows ConPTY and verify exit status after a resize.
- [x] 40.4 Render terminal escape sequences inside the child pane. Preserve host terminal state.
- [x] 40.5 Restore terminal settings after an interrupted session. Verify normal shell input.
- [x] 40.6 Reuse virtual rows for 100,000 lines. Verify bounded history and accurate reverse search.
- [x] 40.7 Keep wide characters and combining marks intact across a cell boundary.
- [x] 40.8 Preserve prompt selection during resize from 160×50 to 80×24.
- [x] 40.9 Expose keyboard help and pane navigation. Complete a workflow without a mouse.
- [x] 40.10 Add multiline editing with undo. Compare submitted bytes after a paste.
- [x] 40.11 Switch model profiles without copying secrets into session history.
- [x] 40.12 Initialize an ACP agent over standard streams. Reject an incompatible protocol version.
- [x] 40.13 Create an ACP session with its workspace. Verify the negotiated capabilities.
- [x] 40.14 Render incremental ACP updates without duplicating text after a split message.
- [x] 40.15 Connect the existing agent server. Verify a native prompt and response.
- [x] 40.16 Keep independent prompts isolated during two interleaved agent runs.
- [x] 40.17 Bind tool approvals to session and action. Deny a stale prompt without effects.
- [x] 40.18 Preview a proposed edit and compare the reviewed base before applying it.
- [x] 40.19 Reject a denied edit. Compare every project file with its prior digest.
- [x] 40.20 Undo one accepted change while preserving an unrelated edit.
- [x] 40.21 Show a test process in the terminal and report the exact exit code.
- [x] 40.22 Cancel one streaming turn while a second session continues.
- [x] 40.23 Release owned children on exit and preserve external sessions.
- [x] 40.24 Resume a supported agent after restart and continue a prior conversation.
- [x] 40.25 Show read-only history when an agent lacks live resume.
- [x] 40.26 Fork a conversation and verify separate subsequent turns.
- [x] 40.27 Recover the journal after an interrupted write. Keep complete messages.
- [x] 40.28 Export a redacted transcript. Verify a fixture secret is absent.
- [x] 40.29 Compute per-process CPU from two timed samples. Compare to an independent busy loop.
- [x] 40.30 Measure current and peak RSS during an allocation. Identify the correct child.
- [x] 40.31 Reject stale samples after PID reuse. Show unavailable values for remote agents.
- [x] 40.32 Report time to first token separately from total turn duration.
- [x] 40.33 Show token rate and context occupancy only with a known counting source.
- [x] 40.34 Compare event totals with the live tool timeline during a queue burst.
- [x] 40.35 Measure key-to-render p99 under four active agents with an independent PTY observer.
- [x] 40.36 Measure idle CPU with and without sampling. Report observer cost.
- [x] 40.37 Measure retained memory over a 30-minute session churn test.
- [ ] 40.38 Run a clean packaged session with two real agents. Verify reviewed edits and test results.
- [x] 40.39 Replay a credential-free fixture and prevent replay metrics from appearing as live results.
- [x] 40.40 Verify the packaged walkthrough from a fresh installation. Reproduce the documented failure and repair.
- [x] 40.41 Link the Examples page to its Performance entry. Reject a result from a different input digest.

## 41. Financial reconciliation and scale

Owner scope includes examples/finance_ledger, benchmarks, exact decimal runtime.
See [requirements](specs/performance-projects/spec.md), [project design](projects.md) and [acceptance rules](qualification.md).
Depends on §10, §23 and §34.

- [x] 41.1 Preserve the four-invoice 12-place regression and label its repeat count.
- [x] 41.2 Reject missing nonbase exchange rates. Verify recovery with a pinned rate.
- [x] 41.3 Replace silent arithmetic defaults with row diagnostics. Reject malformed prices.
- [x] 41.4 Validate minor-unit scale before posting. Reject an unrepresentable fraction.
- [x] 41.5 Check overflow at accumulator limits without partially posting a journal entry.
- [x] 41.6 Implement the three-account payment fixture. Assert each signed posting independently.
- [x] 41.7 Detect a cash and fee swap even when aggregate balance remains zero.
- [x] 41.8 Reverse a payment exactly once. Confirm all three accounts return to zero.
- [x] 41.9 Persist a source digest and edition for each public input. Reject silently rotated data.
- [x] 41.10 Project Land Registry data without address columns. Audit fixture attribution.
- [x] 41.11 Replay the checked monthly input against all three status counts and price totals.
- [ ] 41.12 Import an earlier sale snapshot. Compare opening balances to independent aggregates.
- [x] 41.13 Apply a changed price by replacing its prior effect. Check the net difference.
- [x] 41.14 Reverse a deletion by original ID. Quarantine an unknown original.
- [x] 41.15 Process a category replacement with a new ID. Verify only one current sale.
- [x] 41.16 Deduplicate a repeated source revision across a process restart.
- [x] 41.17 Freeze yellow taxi partitions with schema versions. Detect a missing or repeated file.
- [x] 41.18 Check reported fare components against totals. Count unresolved differences by reason.
- [x] 41.19 Handle the congestion fee schema change without fabricating historical values.
- [x] 41.20 Report actual fare row counts independently from inferred transaction counts.
- [x] 41.21 Generate deterministic postings from a seed. Verify an independently computed small truth set.
- [x] 41.22 Tag duplicate, reversal and late-correction cases with expected outcomes.
- [x] 41.23 Bound batch memory with sorted spill. Compare results across different spill points.
- [x] 41.24 Persist input position with effects. Interrupt before commit and verify replay.
- [x] 41.25 Interrupt after commit before acknowledgment. Check every account after restart.
- [x] 41.26 Compare fixed-scale arithmetic with a separately compiled checked integer reference.
- [x] 41.27 Compare aggregation with exact DuckDB decimal results under identical scale rules.
- [x] 41.28 Time decoded arithmetic without IO and report the excluded work.
- [x] 41.29 Measure input through final reconciliation including parsing and spill.
- [x] 41.30 Measure durable commit throughput with the synchronization policy recorded.
- [x] 41.31 Reconcile 1M generated events. Match independent account totals and event counts.
- [x] 41.32 Reconcile 10M generated events. Match independent account totals and event counts.
- [x] 41.33 Reconcile 100M generated events. Match independent account totals and event counts.
- [x] 41.34 Reconcile 1B generated events. Match independent account totals and event counts.
- [x] 41.35 Resume the interrupted billion-event job and match the uninterrupted journal.
- [x] 41.36 Measure the 64 MiB worker budget. Report actual peak RSS, spill bytes and any refusal.
- [x] 41.37 Measure the 128 MiB worker budget. Report actual peak RSS, spill bytes and any refusal.
- [x] 41.38 Measure the 256 MiB worker budget. Report actual peak RSS, spill bytes and any refusal.
- [x] 41.39 Audit peak resident memory independently of allocator counters.
- [x] 41.40 Plot the fastest correct run per memory budget with raw measurements.
- [x] 41.41 Trace one account discrepancy from the result view back to its source event.
- [x] 41.42 Verify the packaged walkthrough from a fresh installation. Reproduce the documented failure and repair.
- [x] 41.43 Link the Examples page to its Performance entry. Reject a result from a different input digest.
- [ ] 41.44 Process 1B real taxi source rows across distinct partitions. Verify independent row and fare totals.
- [x] 41.45 Reconcile 2B generated events under a fixed worker budget. Verify no count or byte offset wraps.
- [x] 41.46 Verify 1B accepted unique generated payments separately from retries, rejected events and posting counts.

## 42. Energy and urban demand analysis

Owner scope includes scientific examples, std/frame, std/plot, benchmarks.
See [requirements](specs/performance-projects/spec.md), [project design](projects.md) and [acceptance rules](qualification.md).
Depends on §32, §35 and §41.

- [x] 42.1 Verify the UCI ZIP digest and dataset attribution before ingestion.
- [x] 42.2 Parse minute records across input blocks. Assert 2,075,259 source rows.
- [x] 42.3 Count 25,979 incomplete readings using all measurement fields.
- [x] 42.4 Convert active power to integer watts. Match the valid watt-minute total.
- [x] 42.5 Reject duplicate minute slots and verify 1,358 complete days.
- [x] 42.6 Compare the mean daily profile to the independent peak minute and sum.
- [x] 42.7 Render the daily heatmap and inspect the source values behind one selected cell.
- [x] 42.8 Reconcile household energy and submeter readings in the same units.
- [x] 42.9 Carry filter state across irregular input chunks. Match single-pass output.
- [x] 42.10 Check a causal filter cannot see a later sample.
- [x] 42.11 Label centered filtering as retrospective. Verify both end windows.
- [x] 42.12 Center the daily mean and reproduce the five ranked spectral bins.
- [x] 42.13 Verify real FFT energy including DC and the Nyquist endpoint.
- [x] 42.14 Reconstruct all components within the frozen error bound.
- [x] 42.15 Change the retained frequencies and verify displayed residual energy.
- [x] 42.16 Measure detection delay against a known injected step in held-out data.
- [x] 42.17 Compare the same signal under portable and SIMD execution.
- [ ] 42.18 Measure eligible GPU transforms including upload, synchronization and readback.
- [x] 42.19 Aggregate taxi pickups by hour from verified zone-compatible partitions.
- [x] 42.20 Flag missing coverage separately from actual zero-demand intervals.
- [x] 42.21 Resolve local clock ambiguity under the frozen time policy.
- [x] 42.22 Build lagged features. Change later observations and verify earlier features remain identical.
- [x] 42.23 Implement a weekly seasonal forecast and compare a hand-computed week.
- [x] 42.24 Fit regularized coefficients through augmented QR. Compare an independent solution.
- [x] 42.25 Freeze rolling time splits and verify every training timestamp precedes evaluation.
- [x] 42.26 Score absolute forecast errors by zone and horizon against the weekly baseline.
- [x] 42.27 Trace a selected forecast miss to its input counts and coefficients.
- [x] 42.28 Round-trip forecast tables through Parquet with original labels and times.
- [x] 42.29 Compare SVG coordinates and PNG output with the same observed and predicted values.
- [x] 42.30 Replay both analyses from a packaged native installation without Python.
- [x] 42.31 Verify the packaged walkthrough from a fresh installation. Reproduce the documented failure and repair.
- [x] 42.32 Link the Examples page to its Performance entry. Reject a result from a different input digest.

## 43. Gateway API and delivery evidence

Owner scope includes examples/gateway, benchmarks/gateway, prpl-backend-c11.
See [requirements](specs/performance-projects/spec.md), [project design](projects.md) and [acceptance rules](qualification.md).
Depends on §11 and §34.

- [x] 43.1 Start the packaged gateway with two loopback backends. Verify readiness and teardown.
- [x] 43.2 Keep the browser routing exercise labeled as a simulation.
- [x] 43.3 Generate the API contract from typed handlers. Check every documented example response.
- [x] 43.4 Forward a typed transaction lookup with the original query intact.
- [x] 43.5 Preserve permitted response headers and binary content type. Compare actual bytes.
- [x] 43.6 Validate a transfer body and refuse an invalid amount before contacting an upstream.
- [x] 43.7 Record an idempotency key and effect in one upstream commit.
- [x] 43.8 Return the original result for the same key and payload across a backend restart.
- [x] 43.9 Reject reuse of a key with a different amount.
- [x] 43.10 Drop a reply after an ordinary write commits. Verify explicit uncertainty and zero automatic retries.
- [x] 43.11 Drop a keyed reply after commit. Verify one effect through independent journal inspection.
- [x] 43.12 Resume an event stream from its last acknowledged ID without a duplicate.
- [x] 43.13 Cancel a large report during streaming. Verify bounded memory and upstream release.
- [x] 43.14 Exercise deadline exhaustion with a slow backend. Verify no late response contaminates the next request.
- [x] 43.15 Check weighted route distribution against a fixed request sequence.
- [x] 43.16 Observe priority fallback and cooldown with timestamped backend selections.
- [x] 43.17 Reject excess traffic for one tenant while another continues to make progress.
- [x] 43.18 Check access policy on a protected route with a local identity fixture.
- [x] 43.19 Serve the same fixture over local TLS. Check the client trust configuration.
- [x] 43.20 Replace a route during an active stream. Verify old and new revision boundaries.
- [x] 43.21 Reject an invalid reload without changing the last good configuration.
- [x] 43.22 Drain accepted requests on shutdown. Verify readiness changes before admission stops.
- [x] 43.23 Surface route revision, queues and connection state in the live terminal.
- [x] 43.24 Match live CPU and RSS counters against operating system observations.
- [x] 43.25 Record issued IDs independently from the gateway and backends.
- [x] 43.26 Stop the primary with confirmed requests in flight. Validate the §11 outage workload.
- [x] 43.27 Distinguish duplicate upstream tries from duplicate client results.
- [x] 43.28 Verify a missing request makes the delivery report fail.
- [x] 43.29 Test total upstream loss and recovery separately from single-backend failover.
- [x] 43.30 Measure p50, p95, p99 and worst latency by phase. Include failures in the report.
- [x] 43.31 Measure successful throughput during the actual outage interval.
- [x] 43.32 Check matched HTTP behavior against a pinned NGINX configuration.
- [x] 43.33 Check matched HTTP behavior against a pinned Envoy configuration.
- [x] 43.34 Run service comparisons under equal workers and connection limits. Reject unequal policies.
- [x] 43.35 Publish the original gateway and expanded API results separately.
- [x] 43.36 Verify the packaged walkthrough from a fresh installation. Reproduce the documented failure and repair.
- [x] 43.37 Link the Examples page to its Performance entry. Reject a result from a different input digest.

## 44. Peripheral library and ESP32-C61

Owner scope includes boards, examples/embedded_mcu, prpl-stdlib, prpl-backend-c11.
See [requirements](specs/embedded-peripherals/spec.md), [project design](projects.md) and [acceptance rules](qualification.md).
Depends on §13, §20 and §35.

- [x] 44.1 Define the portable peripheral capability table. Reject an absent driver at compile time.
- [x] 44.2 Enforce exclusive pin ownership. Report both claimants before startup.
- [x] 44.3 Release peripheral handles on scope exit and reject stale reuse.
- [x] 44.4 Bound the interrupt event queue. Account for dropped events.
- [x] 44.5 Implement monotonic deadlines with a timer wrap fixture.
- [x] 44.6 Implement periodic timers. Report missed ticks after a delayed handler.
- [x] 44.7 Read a GPIO input using an explicitly supported pull mode.
- [x] 44.8 Set a GPIO output and compare the expected transition on a loopback fixture.
- [x] 44.9 Debounce a button against a fixed bounce sequence.
- [x] 44.10 Cancel an interrupt subscription and verify no later callback runs.
- [x] 44.11 Transmit a length-delimited UART frame containing zero bytes.
- [x] 44.12 Receive fragmented UART frames with a fixed ring. Test overflow recovery.
- [x] 44.13 Report partial UART reads at a deadline and accept a later frame.
- [x] 44.14 Run a combined I²C register read with a repeated start.
- [x] 44.15 Recover from an I²C refusal and verify a valid device response.
- [x] 44.16 Transfer an SPI buffer with declared clock mode. Compare a loopback result.
- [x] 44.17 Release chip select after a failed transfer. Check the following transaction.
- [x] 44.18 Set PWM frequency and duty. Reject unattainable timing.
- [x] 44.19 Read calibrated ADC samples with explicit units. Label raw values separately.
- [x] 44.20 Exercise watchdog expiry in an isolated test fixture. Verify reset reason.
- [x] 44.21 Preserve the previous settings record after interrupted nonvolatile storage.
- [x] 44.22 Wake from timed sleep. Report elapsed time and retained state.
- [ ] 44.23 Connect a test Wi-Fi profile on an isolated network and verify reconnect.
- [ ] 44.24 Exchange a BLE notification with a dedicated test peer. Measure queue pressure.
- [x] 44.25 Check disabled radio profiles omit their drivers from the image.
- [x] 44.26 Replay capability tests on the seven original presets. Preserve unsupported results.
- [x] 44.27 Separate passive bridge discovery from active chip identification.
- [x] 44.28 Confirm the C61 module and board revision before selecting pins or a partition table.
- [x] 44.29 Pin the ESP-IDF toolchain for the confirmed module. Verify target compiler flags.
- [x] 44.30 Register C61 as a distinct target. Reject C6 firmware for C61 selection.
- [x] 44.31 Generate the board definition from the matched schematic. Reject flash and strapping conflicts.
- [x] 44.32 Build a console-only SDK image and inspect startup, entry point and partition sizes.
- [x] 44.33 Compare static RAM and flash against the confirmed module limits.
- [x] 44.34 Preserve a recoverable board state before any authorized firmware change.
- [x] 44.35 Verify the approved image digest and physical boot banner after an authorized flash.
- [x] 44.36 Acknowledge a sampling-period command over UART. Keep the prior value after bad input.
- [x] 44.37 Drive the addressable LED using its confirmed protocol and verify physical output.
- [x] 44.38 Capture a physical button transition and compare debounce events.
- [ ] 44.39 Read a documented external sensor. Distinguish it from internal test values.
- [x] 44.40 Detect invalid checksums, sequence gaps and duplicate frames in a host replay.
- [x] 44.41 Distinguish a serial reconnect from a reset with a boot identifier.
- [x] 44.42 Compare the embedded fixed-buffer filter against host replay of the captured data.
- [x] 44.43 Measure stack margin and heap high-water during a sustained board run.
- [x] 44.44 Measure sampling jitter and missed deadlines against an independent clock.
- [x] 44.45 Measure sustained UART byte rate and lost frames at the declared baud.
- [ ] 44.46 Publish a C61 walkthrough with separate simulation, link and physical evidence.
- [x] 44.47 Verify the packaged walkthrough from a fresh installation. Reproduce the documented failure and repair.
- [x] 44.48 Link the Examples page to its Performance entry. Reject a result from a different input digest.
- [x] 44.49 Run the freestanding sampling console over a private terminal pair. Verify binary replies and recovery.
- [x] 44.50 Verify zero bytes in a UART frame on the confirmed board with an independent receiver.

## 45. CAN, USB and wider peripheral support

Owner scope includes prpl-config, prpl-cli, prpl-backend-c11, prpl-lsp and runtime/embedded.
See [requirements](specs/embedded-peripherals/spec.md), [design](design.md) and [acceptance rules](qualification.md).
Depends on §13 and §44 for board and physical inputs. Portable tests can run independently.
See the [local results](implementation.md) for board selection and [adapter checks](adapters.md) for portable bus, signal and USB tests.
See [restart, capture and USB checks](recovery.md) for failure cases, measured storage and emulated runs.

- [x] 45.1 Reproduce unknown port acceptance. Reject unsupported port kinds and incompatible signal fields.
- [x] 45.2 Check required port signals, rates, namespace collisions and pin modes.
- [x] 45.3 Validate the MCU and declared architecture together across all presets.
- [x] 45.4 Stop board discovery at a missing or invalid explicit board. Never inherit a substitute.
- [x] 45.5 Select the package or local board during embedded compilation and check the emitted architecture.
- [x] 45.6 Reject an MCU override from a different chip even when both share one ISA.
- [x] 45.7 Reject an oversized slab before generating code. Check the valid build after refusal.
- [x] 45.8 Register ESP32-C61 for RV32IMAC object emission. Inspect the emitted ELF and ISA.
- [x] 45.9 Expose validated CAN and USB port details through completion and hover.
- [x] 45.10 Check classic CAN, CAN FD and USB roles across the seven presets and C61.
- [x] 45.11 Validate standard and extended CAN identifiers at both range boundaries.
- [x] 45.12 Encode and decode all canonical CAN FD lengths. Reject invalid lengths without truncation.
- [x] 45.13 Reject CAN FD remote frames and invalid bit rate switching.
- [x] 45.14 Test masked acceptance with separate standard and extended identifiers.
- [x] 45.15 Decode USB SETUP fields with checked length and little-endian words.
- [x] 45.16 Validate USB endpoint addresses and direction. Reject reserved address bits.
- [x] 45.17 Bound USB descriptor traversal. Reject truncated and nonadvancing descriptors.
- [x] 45.18 Run the portable CAN and USB package through VM and native code with identical outputs.
- [x] 45.19 Cross-compile the package consumer for ARM and RISC-V. Inspect object headers.
- [x] 45.20 Calculate CAN timing from source clocks. Reject unreachable nominal rates.
- [ ] 45.21 Program an on-chip CAN controller for internal loopback. Check received ID and bytes.
- [ ] 45.22 Connect a transceiver and independent analyzer on an authorized isolated bench. Verify arbitration loss.
- [x] 45.23 Implement bounded CAN transmit and receive queues. Report overruns and timestamps.
- [ ] 45.24 Test CAN error counters and bus-off recovery under a controlled bench fault.
- [ ] 45.25 Exercise CAN FD data timing with a second capable node and verified transceivers.
- [ ] 45.26 Bind an external CAN controller over SPI. Verify identity before enabling the bus.
- [x] 45.27 Reassemble segmented ISO-TP data with a fixed maximum. Reject sequence gaps.
- [ ] 45.28 Run a USB Serial/JTAG console without claiming programmable USB endpoints.
- [x] 45.29 Implement USB control transfer state and reset. Verify address changes after acknowledgment.
- [ ] 45.30 Enumerate a USB CDC ACM device on an independent host. Check fragmented writes.
- [ ] 45.31 Verify USB HID report lengths and idle behavior with a test device.
- [ ] 45.32 Exercise USB mass storage using a disposable RAM disk and verify eject handling.
- [ ] 45.33 Verify a composite device with disjoint endpoint and interface assignments.
- [ ] 45.34 Test host enumeration with a known device and a controlled disconnect.
- [ ] 45.35 Verify host VBUS control and overcurrent reporting on a wired fixture.
- [ ] 45.36 Exercise USB suspend, wake, stall and clear-halt with bounded transfer cleanup.
- [ ] 45.37 Verify isochronous audio timing and missed packets on a compatible USB target.
- [ ] 45.38 Switch dual-role USB only on supported wiring. Verify ownership release after detach.
- [ ] 45.39 Check RS-485 direction timing under half-duplex turnaround.
- [x] 45.40 Check LIN break and protected identifier handling against known frames.
- [x] 45.41 Test UART DMA wrap and idle detection under backpressure.
- [x] 45.42 Verify I²C target addressing and bounded clock stretching.
- [x] 45.43 Verify SPI target chip-select transitions and partial transfers.
- [x] 45.44 Test QSPI flash page boundaries and write protection on a disposable fixture.
- [x] 45.45 Test SDMMC block reads across sector boundaries with independent data.
- [ ] 45.46 Verify SDIO device flow control against an independent host.
- [ ] 45.47 Verify DAC settling and output range against an external measurement.
- [ ] 45.48 Measure analog comparator threshold and hysteresis on a fixture.
- [ ] 45.49 Capture synchronized multi-channel ADC via DMA. Account for lost samples.
- [x] 45.50 Measure timer input capture across counter wrap.
- [x] 45.51 Check quadrature encoder direction and missed-edge reporting.
- [ ] 45.52 Verify complementary PWM dead time with disconnected loads.
- [ ] 45.53 Replay pulse trains with RMT or PIO on capable targets.
- [ ] 45.54 Check an RTC alarm across sleep and independent reset.
- [x] 45.55 Record brownout and reset causes without overwriting the previous boot record.
- [ ] 45.56 Loop back I²S audio and check sample rate, framing and channel order.
- [x] 45.57 Verify PDM decimation against an independent signal reference.
- [ ] 45.58 Check Ethernet MAC and PHY link recovery under packet pressure.
- [ ] 45.59 Verify IEEE 802.15.4 frame exchange on an isolated supported radio pair.
- [x] 45.60 Test parallel display updates against a known color pattern.
- [ ] 45.61 Capture a camera frame using bounded DMA and verify row strides.
- [x] 45.62 Verify DMA buffer ownership across cancellation and cache maintenance.
- [ ] 45.63 Measure interrupt-to-task latency during concurrent bus traffic.
- [x] 45.64 Generate a per-board capability matrix separating silicon, routing, driver and physical evidence.
- [x] 45.65 Preserve queued records across freestanding loop rewinds. Verify reuse, exhaustion and repeat execution.
- [x] 45.66 Reject an unwritable or conflicting embedded header path. Verify a repaired build emits the interrupt API.
- [x] 45.67 Cross-compile the queue replay for RP2040 and C61 without importing atomic helper functions.
- [x] 45.68 Verify a read-only MCP2518FD identity probe with synthetic replies. Reject partial data and failed release.
- [x] 45.69 Compare the register replay with independent output on host and emulated targets. Cross-build both objects.
- [x] 45.70 Validate a single-packet USB HID input against its declared size and report ID. Reject malformed idle requests.
- [x] 45.71 Replay changes, refused transfers, idle expiry and late idle updates against a simulated interrupt endpoint.
- [x] 45.72 Verify ADC and PWM across counter wrap in VM, native code and QEMU. Build two freestanding objects.
- [x] 45.73 Replay a UART overflow and SPI retry within 16384 slab bytes. Compare output across three emulated architectures.
- [x] 45.74 Recover settings and boot history in 16384 slab bytes. Interrupt first and alternating writes at each byte boundary.
- [x] 45.75 Check embedded package spelling against local terminology. Reject an unrelated typo.
- [x] 45.76 Route a composite configuration in the VM and freestanding C. Reject a duplicate address before installing routes.
- [x] 45.77 Reject 22 selected peripheral faults with named test failures. Restore each module and rerun its original tests.


## 46. Five-stage verified bare-metal and multi-target compiler

The [December 26 audit](alpha86-audit.md) disputes completion of several items below.
The original checks record historical claims. Use 39.41–49 to establish current acceptance.

- [x] 46.1 Parse, format (`prpl fmt`), check, and lower first-class markers `@pure`, `@hot`, `@cold`, `@noalias`, `@align(N)`, `@const_eval`, and `@verify(pre, post)` across native, GPU, VM, WASM, container, and embedded targets.
- [x] 46.2 Implement the typed-IR semantic linter enforcing `@pure` purity, `@const_eval` constancy, discarded fallible results (`T7.7`), crossed argument names (`T7.6`), alignment hazards, and unbounded loop allocations.
- [x] 46.3 Implement 64-byte chunk SIMD structural lexing (`crates/prpl-syntax/src/simd_lex.rs`) with AVX2/SSE2/NEON and portable scalar fallback, verified byte-for-byte against the reference lexer.
- [x] 46.4 Implement the Adaptive Radix Tree (`ArtNode4`/`Node16` SSE2/`Node48`/`Node256`) interner (`crates/prpl-syntax/src/art.rs`) and contiguous SoA flat-arena AST (`crates/prpl-syntax/src/arena.rs`) with 32-bit `NodeId`/`SymId` handles.
- [x] 46.5 Implement the unified PIR fact, effect, range, alias, read-only borrow, and last-use ownership catalog (`R25`, `R31`, `C13`) across SCCs in `prpl-pir`/`prpl-opt`.
- [x] 46.6 Implement range-sized compact list storage (`R17` `u8`/`i8`/`i16`/`i32`/`i64`/`f64`/`bool`), columnar/flat record lists (`R22`, `1M 3-field < 10 MB`), inline short text (`R23`, `1M < 25 MB`), and last-use `map` buffer reuse (`R28`, `R33`) with unified byte accounting (`R9`, `MIS8`) across native, VM, WASM, container, and embedded targets.
- [x] 46.7 Implement the polyhedral loop optimizer (`crates/prpl-opt/src/polyhedral.rs`) performing affine nest extraction, dependence legality checks, L1 cache tiling ($T=32$), loop interchange to unit stride, and SIMD vectorization lowering (`R34`), verified on `matmul` and dense kernels across VM, native, and WASM.
- [x] 46.8 Replace stub counting in `prpl-opt` with real IR transformations: general inlining, `@const_eval` folding, pure-call CSE (`R26`), loop-invariant code motion (`R27`), bounds/overflow check elimination (`R35`), and stack promotion.
- [x] 46.9 Implement E-graph equality saturation (`crates/prpl-opt/src/egraph.rs`) with hash-consed e-classes, algebraic/bitwise/strength-reduction/branchless rewrite rules, and cost-model extraction.
- [x] 46.10 Implement the SMT-backed CEGIS superoptimizer (`crates/prpl-backend-smt/src/superopt.rs`) using Z3 `Optimize` to synthesize and prove minimum-cycle branchless sequences for `@hot @pure` scalar functions (`abs`, `min`, `max`, `clamp`, bit-ops) over all $2^{64}$ inputs.
- [x] 46.11 Generalize unboxed native codegen (`prpl-backend-c11`) for typed functions, `mut` params, read-only borrows (zero `pv_share`/`pv_clone`), flat structs, `@cold` sections, `@align(N)`, and `@noalias` `restrict` across bare-metal native, WASM, container, and embedded targets.
- [x] 46.12 Implement direct typed LLVM IR emission (`crates/prpl-backend-llvm/src/ir_emit.rs`) with `noalias`, `nsw`, `align`, and `hot`/`cold` attributes for native, WASM, and embedded targets.
- [x] 46.13 Implement Alive2-style SMT translation validation (`crates/prpl-backend-smt/src/validate.rs`) verifying `(Before_PIR, After_PIR)` refinement for `prpl-opt` passes and rejecting injected miscompilations with concrete counterexamples.
- [x] 46.14 Wire `@verify(pre, post)` Hoare contract obligations into `prpl-backend-smt` (Z3) with positive proofs and counterexample diagnostics on invalid contracts.
- [x] 46.15 Implement grammar-aware differential fuzzing (`crates/prpl-test/src/fuzz.rs`, `tests/hooks/test_diff_fuzz.py`) comparing VM (`-O0`), native (`--optimize`), WASM, and embedded/container targets with automatic delta reduction, plus IR pass-order shuffling and fault/OOM chaos injection.
- [x] 46.16 Re-qualify Vector DB (`34.19`, `34.21`), grep (`R10`, `R12`), collections (`R17`–`R24`), and full `scripts/verify_review.sh` purely from compiler-level optimizations with zero example-level workarounds.

## 47. Version-independent release graph

[Local proof and reproduction commands](alpha86-pipeline.md#candidate-audit-on-27-december) distinguish test fixtures from release qualification.

- [ ] 47.1 Specify independent release obligations. [Remove a required check from both plan and report, then restore it](release-graph.md#policy).
- [ ] 47.2 Define stable job IDs, dependencies and outputs. [Reject cycles and duplicate producers, then repair them](release-graph.md#graph).
- [x] 47.3 Replace positional comparisons with keyed joins. [Reorder independent jobs and prove the same coverage](release-graph.md#join).
- [x] 47.4 Exercise graph evolution. [Add five jobs, retire one with review and detect an accidental deletion](release-graph.md#evolution).
- [ ] 47.5 Resolve one release identity and prior public baseline. [Reject moved pins, then replay two transitions](release-graph.md#versions).
- [ ] 47.6 Version the evidence schema. [Load historical reports without granting them current release credit](release-graph.md#migration).
- [ ] 47.7 Expose each release job through PRPL tasks. [Compare actual command coverage before and after splitting scripts](release-graph.md#runner).
- [ ] 47.8 Trace each job with OpenTelemetry. [Reject broken ancestry and recover an interrupted trace](release-graph.md#trace).
- [ ] 47.9 Check release prerequisites before heavy work. [Break one prerequisite and show no compiler starts](release-graph.md#preflight).
- [x] 47.10 Derive both mutation inventories independently. [Reject a missing package and recover its full selection](release-graph.md#mutants).
- [ ] 47.11 Balance conventional mutations using observed baseline costs. [Reject skipped tests and replay all groups](release-graph.md#conventional).
- [ ] 47.12 Schedule isolated bundled campaigns. [Reject survivors, missing witnesses and invalid baselines, then rerun](release-graph.md#bundled).
- [ ] 47.13 Enforce one mutation deadline. [Interrupt either engine and prove cleanup before recovery](release-graph.md#campaign).
- [ ] 47.14 Bind reuse to complete inputs and products. [Alter each dependency class and prove selective reruns](release-graph.md#cache).
- [ ] 47.15 Authenticate every cached report. [Reject altered bytes and regenerate evidence](release-graph.md#tamper).
- [ ] 47.16 Separate reusable work from release approval. [Test changed versions, identical inputs and forced cold execution](release-graph.md#reuse).
- [ ] 47.17 Bound nested CPU, memory and scratch use. [Throttle competing workers and verify recovery](release-graph.md#capacity).
- [ ] 47.18 Measure peak work and NVMe writes. [Reject an unmeasured spill and prove bounded recovery](release-graph.md#writes).
- [ ] 47.19 Cancel the whole owned process tree on failure. [Interrupt each phase and prove a clean retry](release-graph.md#stop).
- [ ] 47.20 Stage 1. Compare two independent packages. [Substitute one compiler and verify a clean rebuild](release-graph.md#package).
- [ ] 47.21 Stage 1. Verify installed tools in a clean host. [Remove a native prerequisite and restore it](release-graph.md#install).
- [ ] 47.22 Stage 2. Split independent assurance checks. [Omit a verifier and prove a complete retry](release-graph.md#deep).
- [ ] 47.23 Stage 2. Bound native parity workers. [Compare serial and parallel failures, then restore both modes](release-graph.md#native).
- [ ] 47.24 Stage 2. Share only identical fuzz work. [Change the corpus and prove fresh execution](release-graph.md#fuzz).
- [ ] 47.25 Stage 3. Expose all candidate regressions. [Remove a nested case and recover full coverage](release-graph.md#delivery).
- [x] 47.26 Stage 3. Reduce duplicate native compilation. [Compare individual and grouped trials under both memory policies](release-graph.md#trials).
- [ ] 47.27 Stage 3. Schedule independent user journeys. [Reject a missing observation and replay it](release-graph.md#journeys).
- [ ] 47.28 Stage 3. Isolate both live HTTP runs. [Reject lost samples and reproduce the full comparison](release-graph.md#http).
- [ ] 47.29 Stage 3. Parallelize instrumented tests after timing. [Reject missing counters and restore every crate](release-graph.md#coverage).
- [ ] 47.30 Stage 4. Revalidate publishing, site inputs and WASM. [Alter browser evidence and prove reruns](release-graph.md#security).
- [ ] 47.31 Stage 5. Verify streaming and grep reports. [Reject stale identities and remeasure affected inputs](release-graph.md#reports).
- [ ] 47.32 Stage 6. Share one verified site build. [Invalidate changed pages and confirm browser recovery](release-graph.md#pages).
- [x] 47.33 Stage 7. Check the entire reference corpus. [Break a reference and verify exact recovery](release-graph.md#oracle).
- [ ] 47.34 Stage 8. Isolate the C11 cluster test. [Reject a missing sanitizer and verify restored instrumentation](release-graph.md#sanitizer).
- [ ] 47.35 Stage 9. Verify live three-node recovery. [Interrupt active work and compare restored output](release-graph.md#chaos).
- [ ] 47.36 Stage 10. Authenticate the full distribution. [Change an archive and verify rejection after checksum updates](release-graph.md#assets).
- [ ] 47.37 Stage 11. Seal complete reports after cleanup. [Reject failed, missing and duplicate receipts before retry](release-graph.md#seal).
- [ ] 47.38 Measure the critical path. [Replay overlapping jobs and recover from a missed deadline](release-graph.md#clock).
- [ ] 47.39 Promote only sealed bytes through normal hooks. [Reject changed candidates and resume a partial upload](release-graph.md#promote).
- [ ] 47.40 Verify the public installation and site. [Reject stale downloads and confirm successful recovery](release-graph.md#public).
- [ ] 47.41 Align release skills and workflow. [Remove a required instruction and restore automated enforcement](release-graph.md#workflow).

- [x] 47.42 [Verify security task routing](alpha86-pipeline.md#security-and-runtime-checks). Fail each component separately and verify recovery with the selected compiler.
- [x] 47.43 [Check Mull exit and threshold](alpha86-pipeline.md#security-and-runtime-checks). Reject tool errors and missing, low or repeated scores.
- [ ] 47.44 [Verify hosted and ARM runtime bundles](alpha86-pipeline.md#security-and-runtime-checks). Require markers, controls, recovery and an unchanged report through rehearsal.
- [ ] 47.45 [Bundle the complete Cargo diff](alpha86-pipeline.md#rust-bundle-evidence). Prove named test failures and compiler rejections against fresh source. Reject missing cases and invalid controls.
- [ ] 47.46 [Verify release signing and AppSec](alpha86-pipeline.md#security-and-runtime-checks). Require the full policy for the candidate and distinguish signed release assets from registry fixtures.
- [ ] 47.47 [Verify workload equivalence](alpha86-pipeline.md#matched-performance-checks). Check worker counts, compatible baselines, build times, repeated builds and binary sizes on the release compiler.
- [x] 47.48 [Check streaming report parsing](alpha86-pipeline.md#streaming-report-reader). Reject incomplete frames and prove bounded reads with files, pipes and bound arguments.

## 48. Language and editor assurance

- [ ] 48.1 [Preserve the complete E003 declaration](language-assurance.md#1-preserve-the-complete-e003-declaration). Apply the fix to `let count = 0` followed by `count += 1`. Require `let mut count = 0`. Reject stale or foreign edits. Recheck cleanly.
- [ ] 48.2 [Respect code action ranges](language-assurance.md#2-respect-code-action-ranges). Create two faults. Request one fix. Apply it, preserve the other fault, then clear that fault independently.
- [ ] 48.3 [Resolve rename by binding](language-assurance.md#3-resolve-rename-by-binding). Rename x in two functions sharing that spelling. Preserve the unrelated function. Reject capture and invalid names. Retry with a fresh name.
- [ ] 48.4 [Include closed callers in symbol edits](language-assurance.md#4-include-closed-callers-in-symbol-edits). Close a caller and rename its function. Compare references against a fixture. Reject incomplete edits. Reopen and check the package.
- [ ] 48.5 [Refresh diagnostics after saving a sibling](language-assurance.md#5-refresh-diagnostics-after-saving-a-sibling). Save a field change from name to city. Require a caller diagnostic without editing it. Restore name, save and reopen cleanly.
- [ ] 48.6 [Bind diagnostics to document versions](language-assurance.md#6-bind-diagnostics-to-document-versions). Send full snapshots with emoji and multiple lines. Ignore late diagnostics after reopening. Verify new UTF-16 ranges and clearing.
- [ ] 48.7 [Enforce LSP request order](language-assurance.md#7-enforce-lsp-request-order). Check -32002 before initialize and -32600 after shutdown. Restart, initialize once and verify hover.
- [ ] 48.8 [Report malformed protocol input](language-assurance.md#8-report-malformed-protocol-input). Send malformed JSON with a valid frame length. Expect -32700. Follow with valid initialization and verify the response ID.
- [ ] 48.9 [Settle editor requests on transport failure](language-assurance.md#9-settle-editor-requests-on-transport-failure). Fail startup and pending requests promptly. Restart with the candidate. Confirm shutdown, response and exit in order.
- [ ] 48.10 [Align the editor and server versions](language-assurance.md#10-align-the-editor-and-server-versions). Compare reported identities with their release manifests. Reject stale pins. Reinstall and confirm the selected compiler in LSP and DAP.
- [ ] 48.11 [Exercise Vim and Neovim startup](language-assurance.md#11-exercise-vim-and-neovim-startup). Start both hosts headlessly. Reject a stale project compiler. Select the installed candidate, open a file and verify diagnostics clear.
- [ ] 48.12 [Check all knowledge base routes](language-assurance.md#12-check-all-knowledge-base-routes). Disable the main index. Follow every result and verify the lesson fingerprint. Restore the index and repeat.
- [ ] 48.13 [Prove knowledge base hover independently](language-assurance.md#13-prove-knowledge-base-hover-independently). Hover a unique lesson term. Remove its entry in a fixture and require detection. Restore the original summary. Keep builtin signatures.
- [ ] 48.14 [Preserve embedded documentation across working directories](language-assurance.md#14-preserve-embedded-documentation-across-working-directories). Launch the packaged server from empty and malformed projects. Require the embedded result in both. Restore a valid explicit catalog.
- [ ] 48.15 [Resolve levels consistently across consumers](language-assurance.md#15-resolve-levels-consistently-across-consumers). Compare absent, manifest and explicit levels 1–3 across CLI, editor and browser. Reject 0, 4 and malformed overrides. Restore valid settings.
- [ ] 48.16 [Enforce the configured specialization depth](language-assurance.md#16-enforce-the-configured-specialization-depth). Set a small limit. Reject deeper specialization and accept wide independent calls. Increase the limit and recheck.
- [ ] 48.17 [Implement documented service setting precedence](language-assurance.md#17-implement-documented-service-setting-precedence). Test Pages and IDE with four conflicting ports. Remove each higher priority source. Reject invalid values. Restore valid defaults.
- [ ] 48.18 [Check decorators on exported declarations](language-assurance.md#18-check-decorators-on-exported-declarations). Reject zero and three arguments on exported and ordinary contracts. Restore valid preconditions and require an actual proof verdict.
- [ ] 48.19 [Preserve a user decorator named retry](language-assurance.md#19-preserve-a-user-decorator-named-retry). Use a decorator that changes the result. Compare VM and native output. Remove the declaration and verify builtin retry still respects its budget.
- [ ] 48.20 [Check transitive purity](language-assurance.md#20-check-transitive-purity). Call an effect through two wrappers under pure. Reject it in either declaration order. Replace it with pure arithmetic and recheck.
- [ ] 48.21 [Prove optimizer claims on the actual transformation](language-assurance.md#21-prove-optimizer-claims-on-the-actual-transformation). Capture PIR before and after tiling. Reject dependent loops and altered results. Restore a valid nest and compare execution.
- [ ] 48.22 [Preserve checked integer arithmetic in direct LLVM](language-assurance.md#22-preserve-checked-integer-arithmetic-in-direct-llvm). Link and call the direct object. Require F002 or explicit unsupported lowering at overflow. Restore boundary values and compare VM results.
- [ ] 48.23 [Fail closed on unsupported solver obligations](language-assurance.md#23-fail-closed-on-unsupported-solver-obligations). Compare source and proof counts. Reject false, empty and unsupported domains. Restore a bounded true postcondition and record its verdict.
- [ ] 48.24 [Prove specialization in emitted float interpolation](language-assurance.md#24-prove-specialization-in-emitted-float-interpolation). Inspect the generated function and execute it. Force a boxed alternative. Require distinct evidence and identical output after restoration.
- [ ] 48.25 [Handle incomplete parallel sort startup](language-assurance.md#25-handle-incomplete-parallel-sort-startup). Inject failure at each worker index. Require bounded completion or an explicit fault. Restore capacity and compare sorted values.
- [ ] 48.26 [Preserve float argsort on scratch exhaustion](language-assurance.md#26-preserve-float-argsort-on-scratch-exhaustion). Force scratch failure on `[3.0,1.0,2.0]`. Require a fault or `[1,2,0]`. Restore memory and compare duplicate keys.
- [ ] 48.27 [Verify local package locks through real consumers](language-assurance.md#27-verify-local-package-locks-through-real-consumers). Remove a locked local source, then change its bytes. Require rejection in check and build. Restore the locked bytes and verify offline.
- [ ] 48.28 [Check sort and search declarations against execution](language-assurance.md#28-check-sort-and-search-declarations-against-execution). Check each declared signature, duplicates and empty inputs. Reject invalid types. Recheck valid results on all supported targets.
- [ ] 48.29 [Protect previous compiler acceptance and rejection](language-assurance.md#29-protect-previous-compiler-acceptance-and-rejection). Preserve all 2,280 comparisons. Reject unintended changes in either direction. Verify a reviewed migration and restore the pinned archive.
- [ ] 48.30 [Enforce tool versions and invocation status](language-assurance.md#30-enforce-tool-versions-and-invocation-status). Use a failing version probe and a wrong pin. Reject both before qualification. Restore the expected tool and record its digest.
- [ ] 48.31 [Reject incomplete formatter scans](language-assurance.md#31-reject-incomplete-formatter-scans). Hide one subtree while another remains readable. Require an error. Restore access and compare the entire file inventory.
- [ ] 48.32 [Distinguish absent and malformed spelling settings](language-assurance.md#32-distinguish-absent-and-malformed-spelling-settings). Reject malformed settings, missing explicit dictionaries and invalid depth. Restore valid policy and test native editor reload.
- [ ] 48.33 [Require spelling coverage and safe edits](language-assurance.md#33-require-spelling-coverage-and-safe-edits). Reject an empty required scan. Fail a multi-file edit and verify rollback. Restore inputs and check exact file and edit counts.
- [ ] 48.34 [Verify Docker rootless mode separately from image user](language-assurance.md#34-verify-docker-rootless-mode-separately-from-image-user). Reject a mismatched daemon claim with the same image user. Verify daemon mode, runtime UID and cleanup independently.
- [ ] 48.35 [Verify each OCI fixture against its own expectation](language-assurance.md#35-verify-each-oci-fixture-against-its-own-expectation). Fail both engines identically on a success fixture. Reject the pair. Restore all eight cases and check the intended F001 and denied write.
- [ ] 48.36 [Require every reference answer in gate 7](language-assurance.md#36-require-every-reference-answer-in-gate-7). Break one expected output. Require a failed gate naming its ID. Restore it and record 50 distinct successful checks and executions.
- [ ] 48.37 [Distinguish grammar decoding from reference replay](language-assurance.md#37-distinguish-grammar-decoding-from-reference-replay). Break a grammar rule. Require decoder rejection. Restore it and retain actual model, grammar, prompts and generated outputs separately.
- [ ] 48.38 [Prove an in-flight interruption in gate 9](language-assurance.md#38-prove-an-in-flight-interruption-in-gate-9). Wait for a stage start signal. Kill before completion. Reject a post-completion kill. Restore the cluster and verify partition healing.
- [ ] 48.39 [Prove computation resumes from saved state](language-assurance.md#39-prove-computation-resumes-from-saved-state). Resume a trusted worker-local continuation. Corrupt its partial sum and require detection. Restore state and obtain 140 without host reconstruction.
- [ ] 48.40 [Verify distribution manifest contents in gate 10](language-assurance.md#40-verify-distribution-manifest-contents-in-gate-10). Reject placeholders and unshipped targets. Regenerate supported manifests from verified assets. Validate each checksum and install route.
- [ ] 48.41 [Bind installer version and tools to the archive](language-assurance.md#41-bind-installer-version-and-tools-to-the-archive). Reject mixed versions or missing required tools before replacement. Inject a move failure. Verify rollback and clean installation of all four tools.
- [ ] 48.42 [Require clean-host native execution evidence](language-assurance.md#42-require-clean-host-native-execution-evidence). Remove Zig from the fixture. Require an explicit failed native check. Restore it and verify native run, build and VM output.
- [ ] 48.43 [Seal outcome details after cleanup](language-assurance.md#43-seal-outcome-details-after-cleanup). Remove a case or corrupt the saved result. Reject reuse. Restore verified evidence, cleanup and all eleven outcomes before sealing.

## 49. Runtime and target assurance

- [ ] 49.1 Check partial thread creation before parallel radix starts. Prove bounded recovery after each failed launch. [Proof](target-assurance.md#native-runtime)
- [ ] 49.2 Report float argsort allocation failure. Recover the exact stable permutation on retry. [Proof](target-assurance.md#native-runtime)
- [ ] 49.3 Distinguish interrupted reads, failed reads and EOF at shard boundaries. Verify exact replay. [Proof](target-assurance.md#native-runtime)
- [ ] 49.4 Prove sort and search call sites execute. Kill a changed call with unchanged helper declarations. [Proof](target-assurance.md#native-runtime)
- [ ] 49.5 Verify loop-carried ownership across arena rewinds with poisoned storage and fresh recovery. [Proof](target-assurance.md#native-runtime)
- [ ] 49.6 Measure native test bundling beyond the book harness. Prove isolation and matching per-trial results. [Proof](target-assurance.md#native-runtime)
- [ ] 49.7 Verify P2 sanitizer and output claims against executed binaries. Reject missing instrumentation and changed stderr. [Proof](target-assurance.md#native-runtime)
- [ ] 49.8 Run browser tests on both memory engines. Reject a missing backend or divergent result. [Proof](target-assurance.md#web-ide)
- [ ] 49.9 Honor selected browser test levels. Verify a level-dependent rejection and recovery. [Proof](target-assurance.md#web-ide)
- [ ] 49.10 Distinguish empty coverage and mutation populations from success. Require exact measured counts. [Proof](target-assurance.md#web-ide)
- [ ] 49.11 Preserve project edits or warn before discarding them. Verify switching away and back. [Proof](target-assurance.md#web-ide)
- [ ] 49.12 Discard obsolete worker replies. Verify delayed Run, Fix and Format cannot overwrite newer work. [Proof](target-assurance.md#web-ide)
- [ ] 49.13 Recover from worker initialization failure. Display the error and rerun without reloading. [Proof](target-assurance.md#web-ide)
- [ ] 49.14 Define Share as a snippet or project transfer. Test the actual button and reload. [Proof](target-assurance.md#web-ide)
- [ ] 49.15 Bind the packaged browser compiler to the candidate sources. Detect stale bytes and require fresh Playwright evidence. [Proof](target-assurance.md#web-ide)
- [ ] 49.16 Verify backend precedence and reject incompatible target combinations. Prove the emitted file type. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.17 Bind LLVM cache entries to compiler identity and profile bytes. Verify selective misses. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.18 Distinguish generated C through Zig from direct LLVM IR. Trace actual inputs for each target. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.19 Require WASI Preview 2 component encoding. Reject a Preview 1 substitution even when stdout matches. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.20 Identify browser JIT and CLI wasm-lite separately. Check supported results and explicit fallback. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.21 Verify each SIMD tier on real PRPL input. Separate assembly checks, emulation and host execution. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.22 Verify packaged native target selection. Separate cross-link success from target execution. [Proof](target-assurance.md#compiler-targets)
- [ ] 49.23 Verify GPU shader formats and architecture limits independently. Reject invalid output and repair it. [Proof](target-assurance.md#gpu-and-boards)
- [ ] 49.24 Qualify GPU dispatch and recovery per provider. Keep physical evidence separate from software execution. [Proof](target-assurance.md#gpu-and-boards)
- [ ] 49.25 Validate every MCU preset and board conflict. Distinguish objects, linked images and simulated reset. [Proof](target-assurance.md#gpu-and-boards)
- [ ] 49.26 Bind physical C61 UART claims to exact firmware. Reject altered captures and repeat verified replay. [Proof](target-assurance.md#gpu-and-boards)
- [ ] 49.27 Keep C61 panel and peripheral claims distinct from UART. Verify each physical observation independently. [Proof](target-assurance.md#gpu-and-boards)

## 50. Versioned comparison and public evidence

- [x] 50.1 [Test data-driven ranking](alpha86-pipeline.md#comparison-evidence). Compare every timing and memory row against raw samples, swap winners, then restore the original data.
- [ ] 50.2 [Ship reachable source links](alpha86-pipeline.md#comparison-evidence). Verify methodology links from a standalone site, detect missing sources and restore them.
- [ ] 50.3 [Verify the candidate comparison](alpha86-pipeline.md#comparison-evidence). Reject a different compiler digest, remeasure every configured language and confirm the published bytes.
- [ ] 50.4 [Align instructions with the roster](alpha86-pipeline.md#comparison-evidence). Prove the skill, README, generated portal and report agree. Reject a missing language or phase.
- [ ] 50.5 [Check actual public artifacts](alpha86-pipeline.md#comparison-evidence). Verify public downloads and fresh installations. Reject changed assets and recover the same revision.

## 51. Indexed 3-table UUID hypergraph for the whole codebase and query-driven gates

See [hypergraph-architecture.md](hypergraph-architecture.md) for the exact 3-table UUID schema, multi-language indexing and SQL gate query packs.

- [x] 51.1 Implement the exact 3-table UUIDv5 SQLite schema (`nodes(id TEXT, key BLOB)`, `edges(id TEXT, samples, total_ns)`, `incidence(edge_id, node_id, position)` + `incidence_by_node`) in `scripts/hypergraph_db.py` with zero extra columns.
- [x] 51.2 Index the entire multi-language codebase (Rust, C11, PRPL, JS/TS, Python, Shell, Docs/Markdown, Cargo.toml/Cargo.lock) directly into `idx:file`, `idx:fn`, `idx:dep`, `idx:call`, `idx:mut_site`, `idx:lint`, `idx:security`, `idx:env_read`, `idx:guide_prose` and `idx:license` hyperedges.
- [x] 51.3 Implement the SQL **Linting Query Pack** over the indexed hypergraph (forbidden `unsafe`, `todo!`/`unimplemented!`, TS `any`, `eval`/`innerHTML`, banned shell/Python patterns) with negative-control and recovery tests.
- [x] 51.4 Implement the SQL **Complexity & Coding Guides Query Pack** over the indexed hypergraph (`cc > 15`, `fn_lines > 80`, `file_lines > 1000`, ASD-STE100 doc sentences `> 20` words) across all languages.
- [x] 51.5 Implement the SQL **Security & AppSec Query Pack** over the indexed hypergraph (hardcoded secret patterns, weak crypto, unreviewed env/config reads vs `readers.csv`, copyleft license check, STRIDE threat→control completeness, Recursive CTE taint/call flow).
- [x] 51.6 Implement the SQL **Mutation Site Selection & Batch Plan Query Pack** over indexed `idx:mut_site` + `idx:dep` + test coverage hyperedges so mutation testing executes in batches driven directly by SQL queries and writes real `(samples, total_ns)` back.
- [x] 51.7 Generate one unified SQL-driven verification report (`target/delivery/unified-hypergraph-report.md` and `.json`) covering all five gate packs (lint, complexity/guides, security, mutation batch plan, language completeness) and verify via `tests/hooks/test_hypergraph_db.py`.
- [x] 51.8 Wire the hypergraph query packs and batched mutation execution into `Taskfile.yml` for ≤ 20-minute fast-lane release alongside full cold verification.

## 52. End-to-end iterative PRPL compiler and language hypergraph

See [hypergraph-architecture.md](hypergraph-architecture.md#5-layer-3-native-prpl-compiler--language-implementation) for the compiler-native 3-table UUID hypergraph, WASM isolation and query-driven checks.

- [x] 52.1a Add `crates/prpl-query` (`#![forbid(unsafe_code)]`) implementing the exact 3-table UUIDv7 hypergraph (`nodes`, `edges`, `incidence`) behind a pure-Rust `QueryStore` trait with an in-memory backend and red-green early-cutoff engine; verify `cargo check --target wasm32-unknown-unknown -p prpl-wasm-web` and `cargo deny check` pass.
- [x] 52.1b Add feature-gated native SQLite persistence (`#[cfg(not(target_arch = "wasm32"))]`) stored under `$XDG_CACHE_HOME/prpl/hypergraph.sqlite` (distinct from `prpl-pkg`'s `.prpl-cache/`) with fail-closed corruption recovery.
- [x] 52.2a Index `prpl-syntax` outputs as deterministic UUIDv7 `file_ast`, `decl_raw`, `branch`, `call`, `contract` and `mut_site` nodes; prove comment/whitespace edits cut off before expansion while token edits invalidate.
- [x] 52.2b Cache `prpl-expand` per `(decl_raw, decorator_set)` UUID hyperedge so editing a decorator body invalidates all decorated declarations and callers while unrelated declarations cut off.
- [x] 52.3a Run PRPL linting, complexity (`cc <= 15`, `lines <= 1000`), coding-guide rules and security/taint checks (`E016`, `E035`, `E036`, `E039`) as deterministic queries over the indexed PRPL hypergraph.
- [x] 52.3b Split `prpl-check` into `type_sig` (binding `pkg.toml`, `prpl.lock` and resolved `use` export digests) vs `type_body` and propagate `monomorph`/`shake` sets separately; prove body-only edits with unchanged `type_sig` keep callers green.
- [x] 52.4a Cache per-function `prpl-pir` lowering hyperedges keyed on `(type_body, callee_sigs, mono_keys, compiler_exe_sha256)`; verify hit on unchanged function and miss on callee signature change.
- [x] 52.4b Cache per-function `prpl-opt` hyperedges keyed on `(pir_fn, opt_level, compiler_exe_sha256)`; verify bitwise identical PIR vs `PRPL_NO_CACHE=1`.
- [x] 52.5 Cache `prpl-backend-smt` proof hyperedges per `(obligation, z3_version, compiler_exe_sha256)`; prove editing an unrelated function records 0 Z3 invocations while weakening a contract or changing Z3 version forces a cache miss.
- [x] 52.6a Unify existing `prpl-backend-c11::units` + `cas_cache` with `prpl-query` and split `emit_sync` into shared `runtime.o` + per-function CGU `.o` files with internal C header prototypes; verify a single-function edit recompiles only 1 `.o`.
- [x] 52.6b Split `prpl-backend-llvm` into per-module/per-function `.bc`/`.o` CGUs cached by `(pir_fn, target_triple, flags, compiler_exe_sha256)` and relink unchanged objects; verify identical binary behavior vs monolithic emission.
- [x] 52.7 Bind every `prpl-query` and `cas_cache` entry to `sha256(std::env::current_exe())` and bypass all cache reads/writes when `PRPL_NO_CACHE=1`; prove a 1-byte-modified compiler binary forces 100% cache miss.
- [x] 52.8 Expose `--profile-graph` on `prpl build`, `prpl check` and `prpl test` recording real per-pass and per-test `(samples, total_ns)` UUID hyperedges into the 3-table SQLite hypergraph; verify exact hit/miss transitions across cold, warm and single-edit runs.
- [x] 52.9 Run differential parity comparing iterative hypergraph builds vs `PRPL_NO_CACHE=1` across VM, C11, LLVM, Cranelift and WASM-lite (diagnostics, stdout, stderr, exit code); inject a corrupted cache object and verify fail-closed rebuild and recovery.
- [x] 52.10a Benchmark cold, warm and single-function-edit `prpl build`/`prpl check` on a multi-module workspace and record verified `(samples, total_ns)` profiles in the hypergraph.
- [x] 52.10b Benchmark `prpl-lsp` incremental keystroke diagnostics (body edit vs signature edit) and record verified p50/p95 latency in the hypergraph.

## 53. Alpha.8.6 release recovery

- [x] 53.1 Exercise typed JSON worker eligibility, checked compound indexing, dense payloads and numeric projection with baseline programs.
- [x] 53.2 Restore the browser hypergraph, ordered incidence data, editable example and links to the existing comparison.
- [x] 53.3 Verify all 84 Docker variants with the matching compiler and retain the standard report layout. Check ranks and comparable medians.
- [ ] 53.4 Pass the full local verification and release rehearsal, publish and check live bytes. See [recovery evidence](alpha86-recovery.md).

## 54. Alpha.8.6 production regression checks

Record measurements and failures in [recovery evidence](alpha86-recovery.md). Keep 53.3 and 53.4 open until the corresponding gates pass.

- [x] 54.1 Profile C11 and LLVM builds through SQLite. Fix the repeated compiler digest cost and verify cold, warm, changed executable, corrupt cache and bypass behavior against the same source.
- [x] 54.2 Remove unnecessary native dependencies. Verify runtime behavior and compare raw, stripped and compressed bytes for all baseline and optimized variants.
- [x] 54.3 Diagnose W3 and W6 on both native paths. Test backend changes with signed boundaries, duplicates, checksum and ordering controls and remeasure both modes.
- [x] 54.4 Independently audit affinity, input and compiler identity, samples, cache reuse, source links and first-chart ranks against alpha.8.5, 1618c1e0 and 72a8f075.
- [x] 54.5 Check W1, W2, W4 and W5 behavior and latency in both modes. Keep W4 out of cross-model ranks. Preserve ordinary baseline code.
- [x] 54.6 Protect SQLite profile data on write errors. Exercise lock, corruption, recovery and browser incidence. Reindex and run affected checks from the delivery graph.
- [x] 54.7 Run workspace unit and integration tests and backend parity for VM, C11, LLVM, Cranelift and WASM. Verify candidate examples and the language book.
- [ ] 54.8 Verify ownership, complexity, coverage, both mutation engines, STRIDE and candidate security. Run SMT, IR refinement and Quint and investigate all failures.
- [x] 54.9 Build reproducible candidate binaries. Collect the independent full Docker matrix without competing builds. Require every comparable optimized rank at most three. Compare all medians, baseline, builds, memory and sizes. Track misses in the [beta backlog](../deliver-prpl-beta/review/alpha86-performance.md) per the owner decision in the recovery log.
- [x] 54.10 Refresh compiler-bound evidence and regenerate the existing site. Check localhost report bytes, first chart, hypergraph, browser and links against this candidate.
- [ ] 54.11 Verify clean main through prpl-task verify-all and time the release rehearsal. Confirm Actions remain disabled, publish only on success and check tag, assets and live Pages against the candidate.
- [x] 54.12 Bind reusable benchmark rows to their payload. Reject altered RSS and build receipts. Record W1 verification workers and test invalidation and recovery.
- [x] 54.13 Emit SQLite timings for LLVM builds and bind LLVM cache entries to the running compiler and host tool. Test a one-byte compiler change and bypass.
- [ ] 54.14 Trace W5 startup and reduce avoidable work while retaining package capabilities, tracing and memory limits. Compare against 0.122 ms.
- [x] 54.15 Reduce W1 ingestion latency below 31.707 ms. Record the later miss in beta task 8.3. Verify generated records and variable timestamp widths against the reference.
- [x] 54.16 Apply package policy to optimized LLVM builds before lookup. Test a changed manifest and restoration on the same source, then requalify the compiler.
- [x] 54.17 Verify SQLite source, status, compiler, per-test counts and pass timings on separate check, build, VM and native profiles, including failures.
- [x] 54.18 Restore a verified single-unit C11 Zig cache hit before staging sources. Verify that a different valid program misses and preserves the previous output if scratch storage is unavailable.
- [x] 54.19 Extend scalar loop helper grouping to bounded branching bodies. Check cache invalidation, alias safety, backend parity and W2 on both variants.
- [x] 54.20 Repeat the release evidence, browser and graph checks after package policy and text slice corrections. Validate reviewed page hashes and the Pages dry run.
- [x] 54.21 Investigate W5 formatting and launch costs in both modes. Keep both package policies in force. Recheck dynamic payloads, size, rank and latency with any changes.
- [ ] 54.22 Resolve the remaining baseline cold build differences for W1, W4 and W6 and the W3 rebuild difference. Keep the existing harness and record independent results.
- [x] 54.23 Register the W1 timestamp case and require the declaration inventory and parser to agree.
- [x] 54.24 Bind proof cache keys to every lowered query and model name. Test renamed inputs, changed assertions, disablement and reversion.
- [x] 54.25 Repair stale LSP diagnostics and edits for dependency and package changes. Verify new and reopened documents, both cache modes and browser WASM.
- [x] 54.26 Report complete SQLite finding counts and test past the old limits. Reap failed drivers and retain their diagnostics, including failed writes and linked databases.
- [ ] 54.27 Strengthen C11, LLVM, query and optimizer tests for missed mutations. Repeat full qualification and preserve disqualifying results.
- [ ] 54.28 Rebuild and remeasure after the proof and editor corrections. Restore the release checklist only after the new candidate passes every applicable check.
- [x] 54.29 Verify C11 cache I/O failure and recovery, separate sanitizer selection and test unchanged LLVM image reuse. Require named mutation witnesses including timeouts.
- [x] 54.30 Test late driver errors and failed SQLite recovery. Exercise LSP level changes and fresh quick fixes. Recheck the browser hypergraph response with an executable mutation.
- [x] 54.31 Profile W1 and W4 cold and warm builds through SQLite. Omit unused frame code while retaining frame, plot, data and aliased imports. Verify generated C, executable behavior and size before updating the comparison.
- [x] 54.32 Isolate W5 policy and allocator startup time. Retain all policy checks and real inputs. Record both W5 ranks and transfer remaining timing misses to beta per the owner decision. Keep the release checks mandatory.
- [ ] 54.33 Start the CLI and C11 batches together, retain every mutation and both time limits. Verify complete evidence and reject an incomplete group.
- [x] 54.34 Exercise the browser graph result with all 23 mutations, confirm byte-identical browser output and verify the site bindings.
- [x] 54.35 Test CLI check, build and test profiles independently. Assert source indexing, status, sampling and timing units, including failures and recovery. Preserve all native and ordered test runs.
- [x] 54.36 Recheck both C11 mutation groups after cache owner error and native driver assertions. Retain all operators and require a named witness for every site.
- [x] 54.37 Fix SQLite recording for real mutation and release stages. Retain timings across reindex. Verify rollback, retry and isolation of test records.
- [x] 54.38 Restore the measurement command's reviewed base, bound concurrent package groups and isolate packaging clock exports. Verify the complete inventory, failure propagation and cache inputs.
- [x] 54.39 Rebuild the compiler after adding LLVM fixture coverage. Compare bytes, rerun five scalar paths and WebGPU, update reviewed evidence and check the Pages dry run.
- [ ] 54.40 Repeat all timed-out C11 cases in the full group without competing builds. Check SQLite timings, complete conventional mutation evidence and report actual elapsed times.
- [x] 54.41 Bundle the exact Cargo replacement spans. Compare both test inventories. Reject unmatched diagnostics, wrong activation markers, missing controls and changed receipts. Verify the rejection and recovery fixtures.
- [x] 54.42 Use the SQLite hypergraph for Cargo detector scheduling. Preserve timings across reindex. Check changed columns, dependencies, transaction rollback and recovery. Track signed reuse in 54.46.
- [x] 54.43 Check the graph iterators against standalone rustc and assert node order. Separate FRAME and PLOT feature checks. Compare the release compiler with the independent builds.
- [x] 54.44 Isolate nested Git test directories, assert server request counts and repeat generated parity. Measure the profile digest on the same input before and after dependency optimization.
- [ ] 54.45 Qualify the final Cargo bundle with the complete Mutastic inventory under the shared 20-minute timer. Require clean baseline results and confirmed individual witnesses before a rehearsal.
- [x] 54.46 Resume signed pristine test targets and individual confirmed Cargo replacements from SQLite after interruption. Check cold and warm runs, changed closures, binary changes, tampering, missing controls and recovery.
- [x] 54.47 Run both engines from the same deadline. Prove simultaneous startup and error propagation. Verify the complete final inventories on the release candidate in 54.45.
- [x] 54.48 Apply the owner's one-release exception for six exact C11 timeouts in 54.40. Reject changed IDs, sources, outcomes and versions. Keep all other checks mandatory.
- [x] 54.49 Bind test and build dependencies, test binaries and CLI companions to restart receipts. Check missing, altered and restored files on the cold and warm paths.
- [ ] 54.50 Capture Git output in package fixtures. Limit nested compilers and prepare the isolated Zig sysroot before parity. Require the complete pristine test inventory and both mutation reports.
- [x] 54.51 Record the owner-approved Rust mutation waiver for alpha.8.6 separately from verified results. Test scope, expiry, altered inventories, tampering and recovery. Preserve the remaining distribution gates.
- [x] 54.52 Replay both published installation recipes in separate homes. Verify each reported tool name and version against the Linux archive and run the installed starter.
- [ ] 54.53 Stream child stdout/stderr in `std/os` and `prpl-task` instead of full-output buffering to eliminate memory bloat and performance degradation.
- [ ] 54.54 Move all hardcoded paths, tool names, thresholds, and CLI output formatters from `prpl-query` and `commands_graph.rs` into `prpl-constants`, `prpl-config`, and `prpl-diag` factories; split `sqlite_store.rs` and `repo_index.rs` and flatten nested loops.
- [ ] 54.55 Extend `prpl graph gates` and `tooling/standards/ownership.toml` to enforce nesting depth (`<= 4`), Rust/C/JS `idx:fn` CC (`<= 15`) and function length (`<= 80`), `println!` factory ownership, and constant/path ownership directly inside the SQLite hypergraph.
- [ ] 54.56 Fold `Taskfile.yml` into 2 CPU-balanced waves and parallelize dirty crate bundles in `mutate_engine.rs` so cold runs stay strictly `<= 20 minutes`; clear the owner-approved alpha.8.6 tail-crate mutation exception after 1,071 mutants (1,060 killed, 99.0%) were verified across 10 crates.
