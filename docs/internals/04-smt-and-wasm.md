# Separate test cases from proofs
A test evaluates the inputs you provide. A proof asks whether any input can violate an assertion.
The native solver checks supported integer expressions using bit vectors. Browser trials cover a bounded set of inputs.

The function limits each input to the range zero through 100.
These results cover a negative number, the upper endpoint and a number above the range.

```prpl
use `std/map` as limits

fn clamp_unit(x: int): int {
    if x < 0 {
        return 0
    }
    if x > 100 {
        return 100
    }
    return x
}

test `Check the limits of a function` {
    assert(clamp_unit(-100) == 0)
    assert(clamp_unit(100) == 100)
    assert(clamp_unit(101) == 100)
    print(`checked three inputs`)
}
```

Output:

```text
checked three inputs
```

Verified test: `Check the limits of a function` (`38779fbc5164`).
