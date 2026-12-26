# Alpha.8.6 code and test audit

26 December 2026. Local main `5d5bfd996e06990961491dbe8f7983312b26a21e`, 34 commits ahead
of the published alpha.8.5 baseline `a14217e3f2a97c76f2ee4f853632e85025eaa3da`.
The [delivery plan](alpha86-delivery.md) and [open checks](tasks.md#alpha86-recovery-and-delivery) carry the findings forward.

**Release decision — blocked.** A supported input gives different answers depending on how a stream is consumed.
A direct LLVM object silently returns zero. A claimed mutation detector survives the deletion.
There are also valid results worth preserving. None of these observations establishes intent.

## Scope and evidence

The inventory covers 25 Cargo packages, 139 integration-test targets, 616 operation rows in
`tests/language/provider_matrix.tsv`, 141 tracked Python hook files and 52 browser test modules.
Counts describe inventory, not results. The diff changes 54 files in 11 crates, including 26 in C11,
and 117 files under site. The initial register had 1,318 checks marked done and 199 open.
Section 46 was already marked complete in alpha.8. Do not assign all older defects to the latest changes.

The audit examined the release diff, key compiler paths, claims in section 46, test oracles,
execution witnesses, packaging and public delivery. It is not a line-by-line sign-off of every file.
All crate library tests ran. Only selected integration tests, generated code and service journeys ran.
The complete target matrix, developer review, mutation campaign, coverage, formal suite, physical targets,
original comparison and public installation remain unqualified. The owner later removed the two incomplete languages.
See [recovery](alpha86-recovery.md) for the seven-language rerun and subsequent checks.

| Artifact | SHA-256 |
|---|---|
| Debug CLI | `70dd6abb80e8c191a7989909b3cd7aa8861ca903142ecc7dd5ca349a661a8025` |
| Clean release CLI A and B | `88a6c74eee1dc75152550f4363d8c18ad2ed3151a42a6e46329c5cb6e9d11053` |

Both release binaries came from `build_clean_release` in `scripts/build_release_cli.sh` with
separate empty target directories and a verified native dependency. SHA-256 and `cmp` agreed.
The diagnostic pair lives under `target/alpha86-measure.AvpVag9u/{A,B}/release/prpl`.
This exercise generated neither an archive nor an authorized release receipt.
The audit's local companion directory is `../prpl-alpha-8-6-audit-5d5bfd99/` relative to the repository.
It contains the earlier `assessment.md`, `campaigns.csv`, isolated reproductions and test logs.
Compiler sources remained unchanged. Native cache bypass was requested with `PRPL_NO_CACHE=1`.

## Findings from executing the product

### 39.45 and 39.57 — row duplication and inconsistent boundaries

Create `input.txt` with four newline-terminated rows `a`, `b`, `c`, `d` and grant read access in a Level 3 package.
Count rows by looping directly over `read_lines(path, s, 2)`. Then bind the result to
`` let parts = read_lines(path, s, 2) or exit `read failed` `` and loop over `parts`.
Both partitions together must give the original ordered rows exactly once. A byte boundary already
at the start of row three should split this input evenly under the native direct-loop convention.

| Release CLI run | Direct shards 0 and 1 | Saved stream shards 0 and 1 | Direct invalid (2,2), (-1,2), (0,0) |
|---|---|---|---|
| VM | 3, 1 | 3, 1 | 4, 4, 4 |
| Native with `--no-optimize` | 2, 2 | 4, 4 | 0, 0, 0 |
| Native with `--optimize` | 2, 2 | 4, 4 | 0, 0, 0 |

The saved native stream counts **eight rows for a four-row file**. This changes aggregation results.
[`pv_builtin_read_lines`](../../../crates/prpl-backend-c11/c_src/file_window.c#L47) reads only the path.
The specialized loop uses shard bounds. [VM slicing](../../../crates/prpl-vm/src/builtins_rt/io.rs#L245)
advances past a newline even at an aligned start. Invalid triples fall back to an unsharded VM read.
The public signature leaves the invalid-input contract unclear. Specify one policy, then test exact records
with aligned and split boundaries, CRLF, UTF-8, no final newline, empty input, missing file and recovery.
The probe establishes current behavior, not the revision that introduced every discrepancy.

### 39.42–43 — a passing proof test and a compiling object can both mislead

* Use the two `inc` fixtures in [validate.rs](../../../crates/prpl-backend-smt/src/validate.rs#L271).
  For `0 <= x <= 1000`, `inc(x) = x + 1` satisfies `result >= x` and violates `result < x`.
  Both debug and release `check` exited 0 for each. Both `prove` commands exited 1 saying there was nothing to prove.
  The library's contract and refinement tests passed. I found no production call to `verify_fn_contracts`
  or `validate_fn_refinement` in crates. This is a missing user-facing route. The CLI did not report a false proof.
* Pass `fn get(xs: int[]): int { return xs[0] }` and `fn inc(x: int): int { return x + 1 }`
  through parsing, checking, lowering and `prpl_backend_llvm::emit_llvm_ir`.
  The first body emitted `ret i64 0`. After `zig cc -c` and linking a C caller, `inc(41)` returned 42
  and `get([42])` returned 0. [Eligibility](../../../crates/prpl-backend-llvm/src/ir_emit.rs#L34)
  checks signatures. Unsupported expressions can fall through to a default return. Reject the unsupported
  body or implement it and compare full results. The existing test checks a scalar IR string and conditionally
  compiles an object. It never calls that object. The CLI's C-to-LLVM path is separate.
* The optimizer tests returned 34 for a dependent two-cell recurrence and 12 for an inclusive nest
  on all three CLI modes. This small sample does not demonstrate that tiling fired.
  Require a transformation witness and a negative dependence case for every pass.

### 39.40 — the last commit's claimed detector did not detect the fault

`cargo mutants --list -p prpl-vm` identifies deletion of the `Value::FloatList` arm at
[`algo.rs:25`](../../../crates/prpl-vm/src/builtins_rt/algo.rs#L25).
I deleted that exact arm in a private source copy, recompiled, ran the tests and restored the source.
No checkout or release gate was edited.

| Detector | Original | Deleted arm | Restored |
|---|---|---|---|
| All four tests in `vm_algo_mutants` | 4 pass | **4 pass** | 4 pass |
| `packed_float_list_runs_through_std_sort` | Pass | **Pass** | Pass |
| Independent test passing `Value::FloatList([3.5, 1.5, 2.5])` directly to `sort_ordered` | Pass | **Failed assertion**, 1.529 s including rebuild | Pass, 1.598 s including rebuild |

The isolated assertion expected the exact ascending float values and received no successful result after deletion.
The retained campaign had a 6.05 s timeout. The earlier recommendation to rely on the existing packed-list test
is withdrawn. The new detector was demonstrated outside the checkout. Verify reachability from a real producer
and the representation at dispatch separately. Do not claim a complete mutation score from this experiment.

### 39.35, 39.48 and 39.56 — the tests can fail before testing their intended behavior

* `bash scripts/verify_review.sh` exited 1 after 175.368 s. In `Runner.test_tst12_timeout`,
  the debug VM reported F006 wall timeout for tree and F006 step limit for slab. The resulting drift status
  was 2 instead of the expected 1. A separate release-binary retry passed. These runs differ in build and load.
  Repeat with the same digest at idle and under contention. Require the following case to run. Retain the failure.
* `examples/prpl_task/pkg.toml` omits level. The package defaults to Level 1 while the build script forces 3.
  VM and native `test --ci main.prpl` both rejected it with E030 in under 20 ms.
  In temporary copies, explicit levels 2 and 3 passed both tests on both memory engines.
  With level 3 the VM took 0.028 s and native took 11.562 s under load.
  The SLA test checks only three numbers around 120,000 ms. It cannot catch execution after a deadline.
  Check a real child and an observable local write scheduled after expiration.
* The inventory verifier compares declared names, tiers, expected outcomes, engine and memory witnesses.
  The release CLI ran the full `scripts/verify_test_inventory.py` command in 347.203 s.
  Of 129 suites, 128 passed and the task package failed before native execution.
  Its ledger covers 142 sources, 290 unit cases, 42 integration cases and 38 end-to-end cases.
  The 1,061 expected trials per engine and memory policy were not all verified.
  A separate direct native invocation reproduced E030. The level correction was only tested in isolation.
  A matching ledger alone cannot detect an incorrect shared answer. Use independent semantic oracles alongside it.

### 39.44, 39.46 and 39.58 — gaps in native arithmetic and algorithm evidence

* The [range helper](../../../crates/prpl-backend-c11/src/emit_val/unboxed/bounds.rs#L133) uses the OR
  of nonnegative upper endpoints. For two inputs in [0,2] the helper gives 2, but 1 OR 2 equals 3.
  This invalidates the interval rule. Check the actual emitted guard and test conservative fallback.
* With `[0,8,8,8,10]` and target 8, `search.interp` returned index 1 on VM and 3 in both native modes.
  Both are hits. Lower and upper bounds agreed at 1 and 4. Specify duplicate policy before counting the index
  difference as a wrong answer. Rust interpolation delegates to binary search. The native helper uses interpolation.
* Sixteen new sort/search rows advertise native, WASM and embedded support. A catalog Boolean is insufficient.
  Test each operation and supported type on the actual providers. The eight-element native parallel test
  cannot exercise the 65,536-element threshold. The W6 independent check below crosses that threshold.
  Validate worker selection separately from numerical output.

## Fidelity review of section 46

| Claims | Evidence boundary and required test |
|---|---|
| 46.1–2 | Parsing or linting a marker cannot establish target semantics. Check canonical format, invalid arguments, emitted attributes, contracts and observable behavior for each declared target. |
| 46.3–4 | `0dffcc62` removed the public arena and ART modules and the structural scan API. Across syntax files the diff removes 1,017 lines and adds eight. The lexer already used span scanners at alpha.8.5. I found no external in-tree use of the old ART/arena in crates. Preserve compatibility or explicitly account for removal. A performance loss was not measured. |
| 46.5–6 | Require an end-to-end fact consumer and allocation accounting for every representation, including packed rows, last-use reuse, memory limits and fallbacks. No fresh cross-target memory qualification here. |
| 46.7–9 | The tiler checks variable mentions. The stack and bounds counters in `prpl-opt/src/lib.rs` read immutable statements. Counters alone cannot establish transformed instructions. Compare pre/post IR, object code and output with illegal nests and optimization-disabled controls. |
| 46.10 | The superoptimizer enum exposes abs, min and max. Clamp and general bit operations are outside that enum. Calls located in crates were tests. Require real selection, proof and disassembly under the stated cost model. |
| 46.11–12 | Native fast paths exist. The sharding and direct-object failures above invalidate blanket parity claims. Assert the selected backend, fallback status, ABI and values. |
| 46.13–14 | Library proofs passed for the selected examples. Verify CLI integration and refutation, timeout and unsupported states through the production pipeline. |
| 46.15 | `tests/hooks/test_diff_fuzz.py` hardcodes the debug binary and compares VM, default native and explicit optimization. `commands_build.rs:647` already optimizes ordinary native runs. This script uses 12 seeds and a small GEMM. Pin the candidate, compare explicit modes and prove the other promised targets and reduction in the combined suite. Other fuzzers exist. |
| 46.16 | Full review failed. There is no fresh final-candidate evidence here for all vector, grep and collection targets. Repeat the required paired workloads and audit any example-specific changes. |

## Other delivery controls and results

The earlier public audit matched the release, Pages tree and five live asset responses to alpha.8.5.
The local alpha.8.6 installer omitted prpl-task in an empty prefix. Local distribution and cache archives
belonged to earlier commits. The ordinary hook accepted a failing runner in a fixture.
Cached compiler copies, missing gate coverage and late evidence capture prevent trusting the current seal.
Static site drift checks passed while portal navigation, the interactive vector comparison and chapters 13 and 15
failed browser checks. Treat these as separate from the successful native book checks below.

The HTTP drain change permits a reset as evidence of admission closure. Verify continued closure after a transient reset.
The embedded cleanup test now tolerates an absent trap hook, but still verifies final PC, status and output.
Test both intentional symbol absence and a real trap. Neither change alone proves deliberate weakening.

| Observed command or check | Outcome |
|---|---|
| `cargo fmt --all -- --check` | Passed. The base-to-HEAD whitespace check separately flagged 88 CRLF lines in reviewed_pages.csv. |
| `cargo test --workspace --locked --lib --no-fail-fast --timings -- --test-threads=6` | 370 passed, zero ignored across 24 library targets in 96.432 s including 46.83 s build. |
| `sort_search_unit`, `sort_and_search`, `check_mutation_killers`, `vm_algo_mutants` | 35 passed. Initial Zig cache writes were blocked. Rerun with writable cache passed in 3.537 s with warm Rust binaries. |
| Release CLI, regex and language book hook suites | 14, 14 and 9 passed respectively. 191 tracked example files passed formatting. Book verification generated 30 files from 25 passing doc cases. |
| W6 baseline and optimized variants | 12 outputs matched independent Python sorting and checksum at sizes 1, 65,535, 65,536, 65,537, 100,000 and 1,000,000. Full-size checksum `8ae31920008c185e`. No speed ranking inferred. |
| Mutation history, distribution reuse, stage cache, release filters and mutation unit cache | 19 passed. The separate package scheduler failed at 2, 8 and 16 CPUs. Test the real process budget and cancellation before changing mock expectations. |

The 370 Rust library results and the 370 PRPL ledger entries are separate populations.
The public release, site and hardware were left unchanged.

## Reproduction index

Run from the audited repository root. The companion directory holds plain source and logs.
The CLI probes print observations for comparison with the tables above. The direct object probe
returns a failing exit status when the named scalar or list answer is wrong. The mutation probes
compile fresh private source copies. They never edit the originals.

```bash
evidence=../prpl-alpha-8-6-audit-5d5bfd99
export PRPL_BIN="$PWD/target/alpha86-measure.AvpVag9u/A/release/prpl"
export PRPL_COMPILER_SHA256=88a6c74eee1dc75152550f4363d8c18ad2ed3151a42a6e46329c5cb6e9d11053
export PRPL_NO_CACHE=1 ZIG_GLOBAL_CACHE_DIR="$PWD/target/audit-zig"
printf '%s  %s\n' "$PRPL_COMPILER_SHA256" "$PRPL_BIN" | sha256sum --check -
python3 -B "$evidence/probe.py" "$PRPL_BIN"
python3 -B "$evidence/extra.py"
python3 -B "$evidence/task.py"
python3 -B "$evidence/radix.py"
python3 -B "$evidence/float.py"
python3 -B "$evidence/direct.py"
bash "$evidence/ir.sh"
```

Use the reviewed release build helper and verify identity if the temporary target is gone.
For W6 the optimized binary requires this host's x86-64-v4 instruction set.
Run the inventory separately with the pinned CLI. Compare `inventory.log`, `review.log` and
`retry.log` independently. A passing retry never removes the original failed run.
