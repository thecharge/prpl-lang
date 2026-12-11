# PRPL proofs

Run `python3 prpl_proofs.py`. It checks 54 lemmas and 5 negative controls with the Z3 SMT solver in about one second. `RESULTS.md` holds the last result.

## What is proven

| ID | Theorem | Spec rules |
|---|---|---|
| P1 | Type safety of PRPL Core: progress and preservation, for all programs, with no size limit. | S-TYP-12, S-ERR-5, S-VAL-3 |
| P2 | A `cap` loop body that obeys the frame rule gives the same results in every order. The outside store also stays the same. | S-CON-4, S-CON-5 |
| P3 | The outward-reference rule keeps every reference pointing to live memory through allocation, stores, block entry, block exit, and adoption. | S-MEM-4, S-MEM-5, S-MEM-6 |
| P4 | A chunked whole-number sum equals the sequential sum, for any chunk size and length. A tree level keeps the total. | S-CON-9 |
| P5 | A well-typed core program never uses an unchecked error and never sends tainted data to a sink. | S-SEC-3, S-ERR-5 |

## How the proofs work

- Each theorem is split into lemmas. Z3 gets the hypotheses and the negated goal. "Unsat" means the lemma holds for all values.
- Induction is written out by hand. The script proves the base case and the step case as separate lemmas.
- P1 uses structural induction over the 12 constructors of PRPL Core. The script checks that its case list equals the datatype's constructors.
- Every proof with hypotheses also checks that the hypotheses are consistent. Where Z3 cannot decide that alone, an explicit model is substituted and checked.
- Five negative controls state wrong claims. Each one must get a counterexample. This shows the encoding can fail.

## What PRPL Core covers

PRPL Core is the expression core of the language:

- Numbers with a taint label, booleans, `+`, `<`, and `if`
- The result type `T or E`, with `ok`, `err`, `or` with a default, and `is_ok`
- A taint source, a cleaner, and a sink

Two stuck states model the two forbidden behaviors. One is an unchecked error used as a value (E006). The other is a tainted value at a sink (E016). P1 says well-typed terms never get stuck. So P5 follows.

## Limits

- **Trusted base.** The proofs trust Z3, this encoding, and the hand-written induction structure. A proof in Lean or Coq would trust only a small kernel.
- **Core, not the whole language.** P1 and P5 cover the expression core. Functions, records, loops, and packages are not in PRPL Core yet.
- **Models, not the compiler.** P2 and P3 prove rules about abstract models of stores and scopes. The checker enforces the rules (E004 for P2). No proof yet shows that the C11 backend follows them.
- **Floats.** P4 proves whole-number sums. For floats, the spec fixes the tree shape, so the result depends only on the ordered list. P2 shows that order does not depend on the schedule.

## Next steps

1. Allow `release.lean-lang.org`, then port P1 to P5 to Lean 4 with a checked kernel.
2. Grow PRPL Core: functions, records, `let mut`, and `for`.
3. Prove that the VM's evaluator matches PRPL Core, by testing the two against each other.
