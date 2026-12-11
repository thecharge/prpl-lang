# Internals 4: Formal SMT Verification
Proof blocks translate directly to SMT-LIB2 queries for Z3 and cvc5.
Failing proofs print short plain-English counterexamples under 20 words.

```prpl
test "Formal SMT Verification" {
    let x = clamp_zero(-100)
    assert(x >= 0, "postcondition holds")
    print("smt invariant ok: {x}")
}
```

Output:

```text
smt invariant ok: 0
```

Verified test: `Formal SMT Verification` (`8e03a848a98c`).
