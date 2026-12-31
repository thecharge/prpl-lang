---
name: prpl-proof-first-engineering
description: Enforce proof-first engineering from research and formal verification through code, tests, and mutation checks.
---

## Trigger

Load before designing compiler passes, type rules, runtime primitives, sync invariants, WCET bounds, or research claims.

## Seven-Stage Pipeline

1. Research primary literature, RFCs, and existing baselines in `formal/` and `docs/research/`.
2. Record exact file paths, line numbers, RFC sections, or DOIs with zero fabricated claims.
3. Encode safety, termination, or equivalence invariants in `formal/smt/`, `formal/quint/`, or `formal/cbmc/`.
4. Verify `unsat` on positive obligations and a failing negative control on unsound mutations.
5. Document exact bounds and acceptance checks in `openspec/` or `docs/research/` before coding.
6. Implement minimal modular Rust or C11 code that matches the proved state machine.
7. Run valid, boundary, invalid, and recovery tests across VM and native backends.
8. Record candidate-bound timing receipts and pass at least 80% mutation kill score.

## Verification Commands

```sh
bash scripts/verify_formal.sh
z3 -smt2 formal/smt/<new_proof>.smt2
quint verify formal/quint/<new_model>.qnt
```
