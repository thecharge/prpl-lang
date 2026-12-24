# Type system and call review

The December 23 report used alpha.7 at `058595f`. Its 199 programs, 634-file corpus, 23.0% and 6.6% rates, 90 changed checks and timing estimates describe the reviewer's experiment. They are not measurements of this candidate. Only the pasted patch and examples accompanied the report. Never apply the patch over current checks. It drops some array and mutable-container constraints, suppresses diagnostics during speculative inference and can leave stale refinements after a nested write.

Track each observation and each repair separately in [tasks 1.118–1.193](tasks.md). Keep [the previous correctness and performance gates](resolution.md) in effect.

## Language decisions

- Apply numeric operators element by element on ordinary lists and fixed arrays. Use shape rules for arrays and check bounds before the first invalid operation. `[1, 2] + [3, 4]` produces `[4, 6]`. Join with `[...left, ...right]`. Text addition still joins text.
- Require a null guard before comparing an optional with a value, including equality. A comparison with null is itself a permitted guard. Forget facts about a path whenever a write can invalidate it.
- Allow heterogeneous elements only with an explicit `any` element type. This includes a parameter whose declared type supplies the context.
- A value fallback after `or` must fit the success type. Handle a failed effect explicitly when its successful result is void. Keep terminating recovery paths valid.
- Both `inc(r)` and `inc(mut r)` may pass a mutable binding to a mutable parameter. Reject a marker on a value parameter. Verify writeback through forwarding and leave independent copies unchanged.

## Implementation and evidence

Use one authoritative check for each expression and retain its resolved type for PIR. Distinguish dynamic `any`, a declared type variable and a compiler inference gap. A runtime type test must succeed before a dynamic value enters typed code. Do not treat unknown information as a proof of slot width, arithmetic safety or ownership. Preserve unconstrained data until the boundary. Run catalog and source inventory checks locally through the review command.

In the first 18 probes on local main, an unhandled failed cast reached the numeric reducer and produced F003 in all three modes. Static rejection was missing. A handled cast returned 3. Integer overflow produced F002. Direct and compound mutable record writes reached the caller. Text joins worked. Both engines incorrectly accepted immutable list arguments. Both joined lists on addition. C11 missed a stop in a wave, VM missed nested yields and missing-key arithmetic returned 0 only in C11. The initial local trace is `target/review.TsZHX7m9/t-baseline.log`. Replay with fresh compiler builds and independent expected results before closing tasks.

## Design references

Use [Ranger](https://arxiv.org/html/2607.00824v1) to inform inference at procedure boundaries. Keep PRPL's existing annotations, overflow semantics and runtime enforcement. Treat the [SwapD study](https://arxiv.org/abs/2009.09117) as motivation for a diagnostic. Measure local false positives and never reorder arguments from a warning. [Zig's handling of errors](https://ziglang.org/documentation/master/#Errors) and [the error-code discussion](https://matklad.github.io/2025/11/06/error-codes-for-control-flow.html) inform the decision to make dropped errors visible. Preserve PRPL's own error representation and recovery syntax.

### T1.3 and T1.4 · Ordered iteration and nested yield

The C11 fallback unlinks its wave guard before a loop jump and checks whether the inner counter reached the wave end. An early stop now leaves the entire capped loop. The VM owns a fresh collection only for a loop used as an expression. A statement loop yields directly into its enclosing destination. Generator frames only refer to bindings that survive a suspension.

`tests/hooks/test_types_review.py` (Collectors) passed on the VM and both C11 modes. It checks stops at 0, 4, 5 and 7 with cap widths 1, 2 and 4, skips, cleanup order, a later index fault on line 11, empty outer ranges, nested list and while loops, and an isolated result inside a generator. The guarded cleanup program also passed ASan and UBSan. `tests/hooks/test_engine_contracts.py` (Cleanup) passed all three tests including optimized frames. See `target/review.TsZHX7m9/c1-rebuild.log`. Repeat against the final candidate.

### T1.2 · Element arithmetic and spread

The December 23 local replay covers 1.120–122. The shared syntax predicate
identifies arithmetic. The checker uses the trailing-axis rule, reports
E005 on a known mismatch, and leaves uncertain dimensions to F009 at run
time. VM and C11 evaluate one scalar operation per output element in order.
This includes integer quotient, remainder and power, checks at the signed
limit, singleton expansion and empty axes. Concatenation uses spread.
The VM regression oracle, typed language example, array checker, generated
fault input and grammar examples now distinguish these operations. The
search of literal list additions and current examples found no further
intended joins. The separate example audit is still required.

The initial `operators-before.log` under `target/review.TsZHX7m9` had 48
failures. The final focused run `operators-current2.log` used
`3f46a36de5bc00d62ecfe43efc89f9ce7ac6818d87c537fdc72e4642c7fe4e3d`.
It passed all eight groups in `tests/hooks/test_list_operators.py` in the
VM, C11 and optimized C11, including an independent sanitizer run and
first-fault order, plus six type review and ten engine contract tests.
The first sanitizer oracle omitted the quotes in text lists. It now checks
the documented representation across all three engines. The local review
and delivery scripts require both arithmetic and spread checks.

`operators-arrays.log` passed all 24 typed array groups including sanitized
C on `c7d30accd919363888579189e772d63e18afb36c017d1ec273a2f5c540578212`
before a VM helper split and the frame changes. `operators-rust.log`
passed 358 Rust tests. `operators-gen.log` passed both generated parity
tests. `operators-c11-frame2.log` passed the selection and native frame
tests, Clippy, ownership, length, complexity and C formatting checks. The
frame test steps a branch and two nested loops in generated C and checks
termination and one reverse-order cleanup. These runs do not establish the
whole stage 4 gate.

## Scalar operands, returns, map lookups and totals

T1.5–8 and T1.10–11 use `Operands`, `ReturnValues`, `MapReads`, `Totals`
and `ValueRules.test_present` in `tests/hooks/test_types_review.py`.
Both review and delivery require these cases. The initial runs recorded
24 failures in `types-operands-before.log` and seven accepted disjoint
comparisons in `types-disjoint-before.log` in `target/review.TsZHX7m9`.

On compiler SHA-256 `ff5e925d35ec85087dd0e15e30d9b12f114447cd169429d9707e9a0c86bb438c`
all 12 methods passed (`types-scan6.log`). Checks cover both operand orders,
narrowings, explicit conversions, text joins, nullable branches, incomplete
returns, checked map defaults, dynamic F003 and exact and overflowing sums.
Execution checks compare VM, C11 and optimized C11, with instrumentation
and selected host MCU ABI, V8 and LLVM cases. Return completeness uses the
resolved enum and all paths through each arm. Checked names and field paths
retain their declared type across guards. Loss of a known dictionary key
or optional value on mutation restores the original check.

The scan of 740 repository sources retained 592 clean files and introduced
no new diagnostics against `types-scan0.json` after migrating map reads.
This includes rejected fixtures and is not the stage 5 examples gate.
The tokenizer tests passed on tree and slab in both engines
(`types-bpe1.log`). A terminal integration failure exposed a quoted count
being read as zero. After requiring integer counts and integer edit IDs,
`types-agent2.log` passed three server tests on both memory backends,
21 terminal tests and five installed-client tests. `types-check6.log`
passed 127 checker tests and both generated parity tests.
`types-style7.log` and `types-hooks.log` passed the standards checks,
workspace Clippy, hook guards, report mapping, OpenSpec and both diff checks.
Callback typing and the complete stage 4 replay remain separate gates.

## Callbacks and parameter binding

T1.9 and T2.3–8 are covered by `Callbacks`, `CallableValues` and
`Parameters` in `tests/hooks/test_types_review.py` in both local workflows.
The initial callback run had 18 failures including one malformed source
that was corrected before the replay. Six additional collection method
cases, three calls with the type-determining argument last and four
spreads into fixed lambda positions also failed before repair
(`types-callbacks-before.log`, `types-extra7.log`, `types-order8.log` and
`types-spread10.log`). `types-defaults-before.log` and `types-patterns11.log`
record 31 failures and 12 further C11 failures respectively. An unhandled
fallible default is E006, while a value of the wrong type is E005.

`types-scan12.log` passed all 19 groups on compiler SHA-256
`5eac0952eaae5ab0de384f54838e68491a1ef30edb391adf879b62df6a4fb0dd`.
The 740-source scan had no new diagnostics against `types-scan0.json`.
`types-check12.log` passed 256 Rust tests across checker, syntax, PIR
and diagnostics plus the workflow hooks, scope mapping, OpenSpec and
diff checks. `types-style14.log` passed workspace Clippy and standards.
These receipts are in `target/review.TsZHX7m9`.

Lambda bodies bind parameters individually. Inert callbacks can use type
constraints from later arguments. Calling an unannotated local lambda
checks each input specialization in its saved lexical scope. Ordinary
callback types exclude mutable and rest parameter modes. GPU kernel
operands still use their dedicated declaration checks. The checks include
named functions, short functions, block completeness, fallible results,
variance, records, shadowing and the six list methods taking functions.
The declaration tests cover omission, explicit null, prior names in
defaults, destructuring, nested shadowing and wildcard collisions. PIR
unpacks patterns on entry for both functions and short functions. Caller
write-back, the catalog-wide pass and stage 4 qualification are independent.


### Mutable calls in the December 23 working tree

`types-mut-before.log` recorded 29 failing checks. Once the marker was
parsed, `types-scan13.log` isolated both remaining C11 failures on omitted
arguments. `types-scan16.log` passed all 11 methods in
`ValueRules.test_marker Mutable` with the VM and both native modes.
`types-check16.log` also passed the checker, PIR, syntax, diagnostics,
14 editor tests, stage inventory, OpenSpec and standards checks. The CLI
digest was `9bd539d080e23ddbec36cb4b87c7a4d327f05c4c6e80d3a5e79596a385a5a2f7`.
The 740-file scan added no new diagnostics against `types-scan0.json`.

The two spellings survive formatting and package resolution. A mutable
record forwarded through a second function updates the caller and leaves a
copy intact. The direct and nested record cases ran under ASan and UBSan.
The first also ran through the MCU host ABI, browser Wasm and LLVM checks.
The direct native calling convention passes the supplied count for default
arguments and packs rest arguments. A guard may refine a value for reading
without changing the declared type of its writable slot. Passing one
binding in two writable positions still needs a rule and a regression.


### Text parameter ranges

`types-text-before.log` recorded 18 missed faults. Optional, discarded
and mutable arguments had additional failures in `types-text-scopes17.log`
and `types-text-scopes17b.log`. All seven `TextParameters` tests passed in
`types-scan18.log` with CLI digest
`287d57d48c89b9a272716fcf338abd429803629877f9d1c38b2d77cfaf68c01c`.
The checker and syntax tests, standards and hook checks passed in
`types-check18.log`. The 740-file scan added no new diagnostics.

The same alias resolver supplies VM validation and the PIR entry guard.
Bounds count Unicode scalar values. Absent optionals are allowed, supplied
values and defaults are checked and a discarded value still has to fit.
The tests require F005 on the parameter line before body output and on
the actual assignment line for later writes. Both endpoints ran on VM,
C11 with optimization on and off, LLVM, browser Wasm and the host MCU ABI.
A writable parameter cannot widen a bounded text variable. Return bounds
have their own gate.


### Multiple mutable positions

The user chose distinct writable bindings. The original two-output call
printed 4 in the VM and 6 in C11. `types-dup-before.log` recorded five
accepted invalid calls. With CLI
`26d5b0cc8ed20b83e7024dd5831397ebf6cc183087068e141680194d093e8f46`,
`types-scan19.log` passed the 13 mutable and marker tests, both grammar
checks and traceability. `types-check19.log` passed the extra kernel test
for `gpu.run` and `gpu.dispatch`, duplicate and snapshot replays, checker,
PIR, syntax and diagnostics tests, hook, standards and OpenSpec checks.
S-VAL-5 now requires E003 at the second writable use. One writable use
together with a by-value snapshot remains valid. The 740-file scan added
no new errors. These kernel checks cover argument validation before
dispatch. They do not establish device execution.
