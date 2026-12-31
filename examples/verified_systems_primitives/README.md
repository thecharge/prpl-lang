# Verified Systems Primitives

This package shows verified scalar contracts for systems primitives in PRPL.
Each function checks bounds before arithmetic to prevent overflow.
Proof blocks verify allocation caps, signed byte products, and candidate pruning.

## Run Tests

```sh
prpl test examples/verified_systems_primitives/
```

## Included Contracts

- `reserve_ok`: checks subtraction-first allocation budgets without integer wrap.
- `view_span_ok`: validates strided byte views and empty slices.
- `signed_byte_product`: multiplies bounded signed bytes inside an `i32` range.
- `skip_candidate`: prunes lower-scored candidates with deterministic ID tie-breaking.
