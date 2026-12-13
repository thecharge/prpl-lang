# Which language guarantees survive ordinary edits?

[Gap register](beta-readiness.md) · [All probes](probes.csv) · [Data pipeline](ingestion.md) · [Performance](comparisons.md)

A plausible application reads a device measurement, checks the port and totals distances.
The user could trust a rejected unit mismatch, then get a zero total from valid native code.
The next three examples show where the contract breaks and which layer should own the repair.

## Assignment

```prpl
fn bad(): int {
    let mut x: int = 1
    x = "no"
    return x
}
print(bad())
```

At Level 2 the checker exited zero. The VM printed `no` and exited zero.
Native execution stopped at the C compiler with an incompatible pointer-to-integer assignment.
The same assignment outside the function reproduced it. An integer replacement worked on both engines.

This goes beyond a poor error message. A function can return a value incompatible with its declared result.
The [assignment checker](../../../../crates/prpl-check/src/stmt_check.rs#L162) checks mutability and visits both expressions.
It discards their inferred types at the end of that routine. It does not compare the target with the new value there.

A second example assigned seconds to a mutable length. A new binding declared in metres then accepted the changed variable.
Both engines printed `2.0 s`. Ordinary mismatched addition, equality, direct function arguments and returns correctly produced E012.
A mismatched record field produced E005 and the matching control passed.
The issue concentrates around writes. See `unit-rebind`, `state-check` and `unit-*` in the ledger.

**Alpha decision.** Check writes against the destination type, including field, index and compound updates.
Use E005 for the incompatible scalar and E012 for units. Point to the assignment and original declaration.
Run the same negative cases in dead branches, closures, ordinary functions and imported code.
No accepted function should return a value that violates its checked signature.

## Unit arithmetic

```prpl
let out = 6.0<m> + 2.0<m>
print(out)
```

Every program in this table passed checking. Both engines exited zero.

| Expression | VM | Native |
| --- | --- | --- |
| 6 m plus 2 m | 8.0 m | **0** |
| 6 m minus 2 m | 4.0 m | **0** |
| 6 m times 2 s | 12.0 m*s | 12.0 m*s |
| 6 m divided by 2 s | 3.0 m/s | 3.0 m/s |
| Addition in a typed function | 8.0 m | **0** |
| Same addition on plain floats | 8.0 | 8.0 |
| Same addition on integers | 8 | 8 |

All four unit updates using explicit and compound addition or subtraction also returned zero natively.
The eight corresponding plain integer and float updates agreed.
The [emitter](../../../../crates/prpl-backend-c11/src/emit_val/expr.rs#L333) calls runtime arithmetic functions.
[Addition and subtraction](../../../../crates/prpl-backend-c11/c_src/rt_collections.c#L223) lack a quantity branch and fall through to integer zero.
Multiplication and division explicitly handle quantities. This explains why the speed example passes.

The [language scenario](../../../specs/compiler-frontend-and-pir/spec.md#L38) requires erasure to f64.
The observed value path carries a runtime quantity tag. That affects the zero-overhead claim independently of the wrong answer.
[F# units of measure](https://learn.microsoft.com/en-us/dotnet/fsharp/language-reference/units-of-measure) provide a useful separation between dimensional checking and runtime representation.
For PRPL, specify how printing recovers the unit after erasure. Test the lowered representation alongside numerical results.
A fallback zero for an unsupported operation must fail verification even when both inputs happen to sum to zero.

**Alpha exit.** Compare add, subtract, multiply, divide, negation, equality, ordering, sums and reductions against independent scalar answers.
Check signs, fractions, zero, mixed dimensions, ordinary writes, functions and arrays. Include source spans and invalid cases.
Keep the feature out of measurement-sensitive examples until the positive controls pass on every advertised backend.

## Refinements

I tested eight ways to introduce a port at 0, 1, 65535 and 65536.
All 32 passed checking. Both valid endpoints behaved as expected.
Each invalid value gave the same result as its counterpart in the table.

| Path | VM on invalid input | Native on invalid input |
| --- | --- | --- |
| Direct constrained binding | F005 | F005, line zero |
| Named binding | Accepts | Accepts |
| Reassignment after direct bound | Accepts | Accepts |
| Named function parameter | Accepts | Accepts |
| Named return value | Accepts | Accepts |
| Named field in typed record literal | Accepts | Accepts |
| Direct bound in JSON record cast | Rejects | Rejects |
| Named bound in JSON record cast | Rejects | **Accepts** |

The [lowering pass](../../../../crates/prpl-pir/src/lower/stmt.rs#L58) emits CheckRange for a literal limits annotation on a let binding.
It records line zero. The assignment branch lowers the new expression directly.
That explains why changing the spelling or moving the value can lose enforcement in generated code.
The VM needs a separate fix wherever it evaluates source directly.

A distinct failure survives the direct form. Set the integer maximum to 9007199254740992 and supply 9007199254740993.
The VM raised F005. Native accepted the value. Plain comparisons of those two integers worked on both engines.
The [range helper](../../../../crates/prpl-backend-c11/c_src/std_data.c#L24) converts integers to double, losing that distinction.
Keep integer bounds exact throughout parsing, checking, proof and code generation.

The [Rust book’s bounded value example](https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html#creating-custom-types-for-validation) protects the value behind a constructor.
PRPL can offer better ergonomics by making every entrance into a refined type enforce the same rule.
Specify whether constants fail early and which dynamic conversions return recoverable errors.
Include mutable updates, nested records, aliases and values beyond the exact integer range of binary64 in the release corpus.

## Library surface

This table covers the first 151 entries. The [follow-up](effects.md) accounts for the remaining 72 entries.

I exercised every [cataloged core member](../../../../crates/prpl-stdlib/src/catalog.rs#L701) once.
I also sampled module operations and built-ins. I issued check, VM and native commands separately.
The first Level 3 run rejected seven mutable queue and board examples with E018.
I preserved those results. All seven passed at Level 2, the level used by the existing example.
The table uses the Level 2 reruns for those seven rows. They provide no clearance for Level 3.

| Tested surface | Cases | Same displayed result | Different result | Native failure |
| --- | ---: | ---: | ---: | ---: |
| Six core types | 74 | 73 | 1 | 0 |
| Standard modules | 51 | 36 | 4 | 11 |
| Built-ins | 26 | 19 | 1 | 6 |
| Total | 151 | 128 | 6 | 17 |

Agreement means equal normalized output and successful status. It can include a shared mistake.
These are representative calls. They do not cover every overload, input type, effect or target.

- **Core.** The 29 list, nine integer, ten float, two boolean and seven record examples agreed.
  Sixteen of seventeen text examples agreed. Uppercasing an accented character differed.
- **Bits.** Only and, or and xor agreed among thirteen operations. VM shifts and not returned null.
  Native rejected rotl, rotr, popcount, clz, ctz and sub_borrow. VM returned null for those six.
- **Carry.** The [catalog](../../../../crates/prpl-stdlib/src/catalog.rs#L397) promises a two-argument call returning value and Boolean carry.
  VM returned sum and numeric carry. Native returned 0.
  With a third zero argument both returned sum 3 and carry 0.
  The [runtime](../../../../crates/prpl-backend-c11/c_src/std_data.c#L443) requires three arguments for that branch.
- **Text.** Module contains, starts_with, ends_with and slice returned null on VM and failed native lowering.
  Their receiver-method counterparts worked. Keep one spelling canonical or share the implementation.
- **Built-ins.** Standalone round, floor, min, max, upper and lower failed native compilation.
  A minimal `print(min(2, 3))` references undeclared `prpl_fn_min`. The VM returned null.
  Adding a typed ring changed the failure to an unsupported backend call. Both accepted source files need consistent diagnostics.
  Range returned null on the VM and [1, 2] natively.
- **Controls.** Stats returned mean and median 2.5, variance 1.25 and standard deviation near 1.118 for [1, 2, 3, 4].
  The file checks found a three-byte fixture. These are independently interpretable answers.

### CSV as a shared mistake

```prpl
use "std/csv"
let rows = csv.parse("a,b\n1,2\n")
print(len(rows))
print(rows[0].a)
```

The [signature](../../../../crates/prpl-stdlib/src/catalog.rs#L276) promises record rows.
Printing the direct call appeared identical. Inspecting the result gave length zero on VM and eight natively.
Both produced null for field a. A quoted comma in a name also yielded null.
The [VM](../../../../crates/prpl-vm/src/builtins_rt/std_calls.rs#L687) returns opaque Data.
The [C implementation](../../../../crates/prpl-backend-c11/c_src/std_data.c#L634) returns the input text.
This finding concerns the direct parse call. A typed load has a separate lowering path.

Choose between opaque input followed by schema validation and a public rows API.
Make the guide, type checker, IDE, runtime and examples agree on shape and error recovery.
Cover quoted delimiters, doubled quotes and embedded line breaks following [RFC 4180](https://www.rfc-editor.org/rfc/rfc4180#section-2).
Check successful field access and a round trip before accepting a parse test.

## Reading the evidence

[probes.csv](probes.csv) contains 262 program runs through three commands, including repeated sources and controls.
There are 254 distinct source texts. Each result starts with the exit status.
Replace ↵ with a newline in the source field, append a newline and save as `entry.prpl`.
The semantics series used `probe.prpl`. For filesystem cases create `tiny` containing exactly abc.
Use `prpl check --level N entry.prpl`, `prpl run --vm --level N entry.prpl` and `prpl run --level N entry.prpl`.
The recorded display joins stdout then stderr, strips outer whitespace and retains the first 170 characters.
Temporary compiler directories are normalized. Use fresh captures for byte comparisons.

The semantics series includes aliases, Unicode, arithmetic, input casts and lazy generators.
The surface series follows the catalog. More, follow and controls isolate level, type and operator effects.
I filtered even values and requested 0, 1, 3 and 7 results.
The generator consumed 0, 1, 5 and 10 inputs respectively.
Both engines stopped correctly. A separate assertion forbidding the sixth pull also passed for take(3).
Keep this positive control beside [Rust’s take semantics](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.take).

Use small equivalences as future regression tests. Renaming a constraint, moving a value or escaping JSON should preserve meaning.
[Hypothesis](https://hypothesis.readthedocs.io/en/latest/tutorial/introduction.html) illustrates how generated examples can test such properties.
Pair each with independent expected values. Two backends can agree on the wrong behavior.
