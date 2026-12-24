# What the formal checks cover

Run these commands from the repository root with the project toolchain installed.
Each result applies to the inputs and assumptions listed below.
These checks cannot establish correctness for all programs or all hardware.

## Compiler and language models

```sh
bash scripts/verify_formal.sh
```

The arithmetic test checks that queries include the possible faults.
`Z3` and `cvc5` check each formula. A result of `unsat` rules out a counterexample under the stated assumptions.
A negative control expects `sat`. It shows that the changed assumptions allow a counterexample.
Carcara checks a proof certificate for each `unsat` result in the language suite.

The models cover region lifetimes, generation checks, memory limits, wait effects, and both orders of two indexed writes.
The core models cover local assignments, record offsets, loop indices, cleanup on exit, and page eviction.
The formulas describe these operations separately. They do not model an entire application.

| Formula | Logic | Required result |
| --- | --- | --- |
| `core/core_01_functions_and_mut.smt2` | `QF_LIA` | `unsat` |
| `core/core_02_packed_records.smt2` | `QF_LIA` | `unsat` |
| `core/core_03_for_cap_bounds.smt2` | `QF_LIA` | `unsat` |
| `core/core_04_mem_limit_early_exit.smt2` | `QF_LIA` | `unsat` |
| `core/core_05_clock_spill_safety.smt2` | `QF_LIA` | `unsat` |
| `core/neg_core_05_clock_spill.smt2` | `QF_LIA` | `sat` |
| `neg_p1_region_escape.smt2` | `QF_LIA` | `sat` |
| `neg_p2_no_use_after_free.smt2` | `QF_LIA` | `sat` |
| `neg_p3_mem_limit_isolation.smt2` | `QF_LIA` | `sat` |
| `neg_p4_wait_effect.smt2` | `QF_LIA` | `sat` |
| `neg_p5_cap_commutativity.smt2` | `QF_LIA` | `sat` |
| `p1_region_escape.smt2` | `QF_LIA` | `unsat` |
| `p2_no_use_after_free.smt2` | `QF_LIA` | `unsat` |
| `p3_mem_limit_isolation.smt2` | `QF_LIA` | `unsat` |
| `p4_wait_effect_monotonicity.smt2` | `QF_LIA` | `unsat` |
| `p5_cap_commutativity.smt2` | `QF_LIA` | `unsat` |

## Compiler rewrites

```sh
python3 -B formal/ir-val/validate_refinement.py
```

`Alive2` compares each listed input and output pair. The check excludes undefined inputs.
The two negative controls must give a concrete counterexample.
The checks cover the listed transformations, including integer overflow and array bounds.
They cannot verify unrelated rewrites or every binary that the compiler emits.

- `neg_unsound_f002_overflow.opt` checks `neg_unsound_drop_f002_overflow`.
- `neg_unsound_f003_bounds.opt` checks `neg_unsound_drop_f003_off_by_one`.
- `prpl_opt_const_fold.opt` checks `prpl_add_zero_value_and_f002`.
- `prpl_opt_const_fold.opt` checks `prpl_sub_zero_value_and_f002`.
- `prpl_opt_const_fold.opt` checks `prpl_mul_one_value_and_f002`.
- `prpl_opt_const_fold.opt` checks `prpl_const_add_inbounds_folds_safely`.
- `prpl_opt_const_fold.opt` checks `prpl_const_add_overflow_retains_f002`.
- `prpl_opt_const_fold.opt` checks `prpl_dead_branch_true`.
- `prpl_opt_const_fold.opt` checks `prpl_dead_branch_false`.
- `prpl_opt_const_fold.opt` checks `prpl_double_not_bool`.
- `prpl_opt_inline_bounds_stream.opt` checks `prpl_inline_leaf_sync`.
- `prpl_opt_inline_bounds_stream.opt` checks `prpl_bounds_elim_preserves_f003`.
- `prpl_opt_inline_bounds_stream.opt` checks `prpl_stream_take_fusion`.

`Z3` and `cvc5` also check these formulas.
`QF_LIA` uses mathematical integers. `QF_BV` uses fixed widths declared in the formula.

| Formula | Logic | Required result |
| --- | --- | --- |
| `bounds_elim_preserves_f003.smt2` | `QF_LIA` | `unsat` |
| `bv64_checked_arith_f002.smt2` | `QF_BV` | `unsat` |
| `const_fold_overflow_safe.smt2` | `QF_LIA` | `unsat` |
| `dead_branch_prune_refines.smt2` | `QF_BV` | `unsat` |
| `inline_pure_refines.smt2` | `QF_LIA` | `unsat` |
| `neg_unsound_f003_off_by_one.smt2` | `QF_BV` | `sat` |
| `neg_unsound_overflow_fold.smt2` | `QF_LIA` | `sat` |
| `stream_fusion_equiv.smt2` | `QF_LIA` | `unsat` |

## Runtime memory

```sh
bash scripts/verify_runtime_c11.sh
```

CBMC checks the C assertions, pointer access, array bounds, arithmetic overflow, and division by zero.
Each harness limits the number of loop iterations. The check fails if a loop needs more iterations.

| Harness | Loop limit | Properties |
| --- | --- | --- |
| `harness_owner.c` | 10 | Pointer fields, owner records, and clearing secrets |
| `harness_tree.c` | 4 | Allocation errors and region cleanup |
| `harness_slab.c` | 18 | Slot sizes, lookup results, and memory use |
| `harness_mem.c` | 8 with `strncpy.0:33` | Memory limits, ring order, and board snapshots |
| `harness_embedded_slab.c` | 10 with `prpl_slot_free_end.0:6,prpl_slot_alloc.0:6` | Four slots, hole reuse, scratch rewind, full arena and reset |
| `harness_embedded_irq.c` | 10 | Interrupt queue overflow, cancellation, stale tokens and replacement |
| `harness_embedded_dma.c` | 10 | Buffer handoff, cancellation, failed cache maintenance and stale tokens |

For the signed range check, run this command.

```sh
tooling/standards/run.sh formal/cbmc/verify_integer_range.py
```

The harness checks all signed 64-bit values and endpoints with each combination of optional bounds.
It compares the runtime answer with the definition of an inclusive interval.

## Concurrent programs

```sh
python3 -B formal/quint/verify_quint.py
```

The [model reference](../guides/concurrency-models.md) lists the exact invariants and step limits.
The models cover scheduled work, board updates, and checkpoint recovery.
Longer executions and actual operating system schedules remain outside those bounds.
