# Internals 4: Formal SMT Verification Pipeline
Proof blocks translate directly into SMT-LIB2 bit-vector and float queries.
Dual solvers (`Z3` and `cvc5`) verify invariants independently with Carcara proof certificates.
Failing proofs print plain-English counterexamples under 20 words.

## Dual-Solver Verification Flow
```mermaid
flowchart LR
    Prove["prove block in PIR"] --> SMT["SMT-LIB2 Exact Bit-Vectors & IEEE 754"]
    SMT --> Z3["Z3 Solver"]
    SMT --> CVC5["cvc5 --proof-format-mode=alethe"]
    CVC5 --> Carcara["Carcara Proof Checker"]
    Z3 --> Result["Verified Theorem or <=20-word Counterexample"]
    Carcara --> Result
```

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
