# Learning and using PRPL

[Decision and priorities](beta-readiness.md) · [Measurements](benchmarks.md) · [Lessons and website](experience.md)

## The mental model

I would start by finding checkout errors that took longer than 250 milliseconds.
The language earns its place when a reader can see the data contract, calculation and failure policy together.

1. Declare the required fields with `type`. Validate incoming records with `as`. Decide whether invalid rows stop processing or count as rejects.
2. Keep the transformation in a typed function. Use immutable bindings for inputs and local `let mut` counters for results.
3. Return `T or E` when the caller must decide. Use `is` to unpack a particular failure and `or return` to propagate it.
4. Keep units inside the calculation. Define how plain JSON numbers become durations at the boundary.
5. Start with a sequential scan. Introduce `yield`, `|>` and `take` when a consumer can stop early.
6. Apply `mem.limit` around measured work. Track kept values separately from discarded scratch data.
7. Test a malformed row, a boundary value and a valid batch. Prove a small pure invariant where the solver supports it.
8. Compare VM and native results, then package the executable. Add concurrency or distribution only after observing a bottleneck.

Today I would start with [validation](../../../../examples/04_validation_as.prpl), then [the sample scan](../../../../examples/19_jq_streaming_json.prpl).
The [compiled scanner](../../../../benchmarks/jq_1gb/prpl_jq.prpl) shows actual file processing.
Example 19 scans four in-memory strings despite its `read_lines` comment.
The compiled scanner uses `read_chunks` and substitutes zero totals on stage failure.
That fallback can make a failed batch resemble a quiet interval.
A serious example should report complete, partial and failed runs separately.

## What to preserve

- The small vocabulary carries far. Immutable bindings, half-open ranges, explicit errors and local mutation compose well.
- The level system lets the same author approach units, bounded loops and hardware gradually.
- Constraints beside field names make review easier. Preserve that clarity when values cross functions or packages.
- `is` narrowing and `or return` keep recovery local. Example 03 demonstrates both with an invalid port.
- The strongest diagnostics explain the cause and offer a next move. W001 on example 22 identifies a discarded typed error.
- The CLI makes checking, formatting, testing and proving discoverable together. Repeated local commands were fast enough for short feedback loops.

## Observed coverage

I copied the examples outside the checkout. For each top-level file I ran `check`, `run --vm` and native `run`.
All 24 succeeded with the explicit levels below. I compared stdout bytes. These levels describe the run, not minimum requirements.

| Level | Example identifiers |
| --- | --- |
| 1 | 01, 03, 04, 15, 16, 17, 22, 23, 24 |
| 2 | 02, 02b, 05, 07, 08, 09, 10, 11, 12, 19, 25, 26 |
| 3 | 13, 14, 27 |

I also checked and ran the 23 pattern entry files. Each printed matching VM and native results.
Example 06 returned `memory_backends_ok=2870` natively. The Python interop schema printed `interop_schema_ok=rack-a1` on the VM.
That last check covers the schema alone. GPU examples here used host execution.

## Named constraints

The most important language defect appeared when giving a valid constraint a reusable name.
Feed each fragment separately to `prpl check --level 2 /dev/stdin`, then repeat with `run --vm` and `run` on Linux.

```prpl
let a: int(1, 65535) = 70000
print(a)
```

```prpl
type Port = int(1, 65535)
let p: Port = 70000
print(p)
```

Both fragments passed checking. The direct bound raised F005 and exited 2 on both engines.
The named form printed `70000` and exited 0 on both. The named form also accepted zero in the default-level probe.
The [custom types example](../../../../examples/02b_custom_types.prpl) advertises refined scalar checks but exercises a valid port.

**Recommendation.** Define exactly when a refinement becomes an invariant.
Resolve aliases before checking and preserve constraints through lowering.
Reject known invalid constants early or document a consistent runtime rule.
Test 0, 1, 65535 and 65536 through literals, computed values, nested records, returns, generic wrappers and imports.
Keep recoverable `as` failures distinguishable from unchecked assignment faults.

## Package boundaries

Use the [private import fixture](../../../../prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance/pkgs/private/main.prpl) in a temporary copy.
The imported function has no `export`.

| Command in the fixture directory | Observed result |
| --- | --- |
| `prpl check main.prpl` | E002 at line 3, exit 3, with an export suggestion |
| `prpl run --vm main.prpl` | Prints 3, exit 0 |
| `prpl run main.prpl` | Prints 3, exit 0 |
| `prpl build main.prpl -o out`, then `./out` | Builds and prints 3, exit 0 |

Compare [package graph checks](../../../../crates/prpl-pkg/src/graph_check.rs) with [native run](../../../../crates/prpl-cli/src/commands_build.rs#L639).
Native run bundles before static checks. Inspect which import identities survive that step.
This is a debugging lead. I did not isolate the precise cause.
Use a shared decision before bundling. Cover private values and types, re-exports, nested imports and editor diagnostics.

The [payments workspace](../../../../examples/21_payments_workspace/pkg.toml) exposes a separate issue.
From its root, `prpl lock --offline` generated three locked packages and `prpl lock --frozen` verified them.
Strict audit reported four packages and zero findings. Both runners printed `net=124737`.
Yet `prpl build --frozen --offline app/main.prpl -o payments` failed with E033 and exit 3.
It looked for a lock inside `app`. The workspace root held the verified lock.

[Build lock verification](../../../../crates/prpl-cli/src/commands_build.rs#L86) starts with the entry file’s directory.
Define a single workspace root discovery rule for build, lock, audit, LSP and signatures.
Test invocation from both directories and a stale transitive dependency.
The [package specification](../../../specs/package-and-toolchain-ecosystem/spec.md) already requires a shared workspace lock.

## Text and arithmetic

| Input or operation | VM | Native C11 | Decision |
| --- | --- | --- | --- |
| `"hé🙂".len`, `.byte_len`, `[::-1]` | 3, 7, 🙂éh | Same | Teach scalars versus bytes. |
| Decomposed e plus U+0301 | Length 2 | Same | Document combining marks and normalization. |
| `print("Straße".upper())` | STRASSE | STRAßE | Specify case conversion and test expansions. |
| `div(-5, 2)` | −2 | −2 | Document rounding toward zero for this case. |
| `print(5 / 2)` | E009 | E009 | Show the rejected form beside `div`. |
| Assign seconds to `float<m>` | E012 | E012 | Keep compile-time dimensions visible. |
| Change an immutable integer | E003 | E003 | Keep the explanation about `let`. |
| `print(9223372036854775807 + 1)` | F002, line 1 | F002, line 0 | Preserve original spans through native lowering. |
| Index 2 on a two-item list at line 2 | F003, line 2 | F003, line 0 | Test release diagnostics without a debugger. |

The [VM](../../../../crates/prpl-vm/src/methods.rs#L392) uses Unicode case mapping.
The [C11 method](../../../../crates/prpl-backend-c11/c_src/rt_builtins.c#L446) changes ASCII letters only.
For general text I recommend Unicode defaults with a declared version.
Expose explicit ASCII operations for constrained targets. Check trimming, case expansion and slicing together.

## Execution and resources

The frozen `mem_limit`, `mem_limit_nested` and `mem_result_moves` examples produced matching VM and native output at Level 2.
The inner failure allowed outer work to continue. Keep this recovery lesson alongside example 05.
Clarify accounting for arena pages, retained values, worker stacks and foreign allocations.
An allocation budget, process RSS and a container limit answer different questions.

Chapter 8 shows ordered results. The [C11 range emitter](../../../../crates/prpl-backend-c11/src/emit_val/stmt.rs#L475) nests loops over waves and elements.
I saw no concurrent dispatch in that path. This observation covers that emitter only.
The [loop expression](../../../../crates/prpl-backend-c11/src/emit_val/expr.rs#L185) also creates a result list.
A worker bound alone cannot bound the size of a collected result.

Define whether `cap` promises an upper limit or actual overlap.
Trace simultaneously active workers for range and collection inputs.
Test order, first failure, cancellation, deferred cleanup and peak memory as input grows.
For streams, show how many source elements `take(3)` actually pulls. Identify which operations keep the entire input.

Example 15 emitted four local JSON lines. Fields included `trace_id`, `span_id` and `start_time_unix_nano`.
The [guide](../../../../docs/guides/observability-otel.md) calls this OTLP JSON.
The [OTLP specification](https://opentelemetry.io/docs/specs/otlp/) uses lowerCamelCase JSON keys and a trace export request.
Label the local format precisely. Verify a collector receives the expected trace tree before promising direct interchange.
Example 14 returned 12 locally. Separately show remote timeout, partial failure, checkpoint creation and resumed output without double counting.

## Verification

I ran [example 12](../../../../examples/12_prove_smt.prpl) through local `prpl prove`. The original clamp obligation passed.
I tightened the upper bound to 99 in memory. The CLI returned a counterexample at 100.

For a harder case, keep the same function and replace the assertion condition with the following expression.

```prpl
y >= 0 && y <= 100 && x != 1234567
```

I renamed the obligation to `excluded input`. The CLI found `x = 1234567`.
The public IDE reported `PROVED excluded input`, disclosed 32 bounded trials, then summarized `1 proved, 0 not proved`.
The [browser implementation](../../../../crates/prpl-wasm-web/src/lib.rs#L665) runs seeded VM trials.
The [browser suite](../../../../web/e2e_playwright.mjs#L292) expects the word `PROVED`.

Reserve proof language for discharged obligations. Show “32 checks passed. Run prpl prove locally for a proof.”

Expose method, trial count, solver status, unsupported constructs and counterexample inputs in structured results.
A false property that escapes sampling must never produce a proof certificate or increment the proof count.

The [mutation scorer](../../../../crates/prpl-test/src/mutate.rs#L56) assigns 100 to an empty mutant set.
The generated starter reproduced this result. Report counts, exclusions, survivors and a separate “no applicable mutations” status.
For task 1.4 verify actual eligible mutants and an independently failing negative control.
