---
name: prpl-testing
description: Author PRPL @unit, @integration, @e2e, @property, table-driven, and cached test suites.
---

# PRPL Testing Tiers and Cached Runs

PRPL runs tests on both `tree` and `slab` memory engines to catch lifetime and arena bugs.
Run suites with `prpl test --vm --json --tier unit <file.prpl>` or add `--coverage` and `--fuzz --seed 42`.

## Hypergraph Test Cache

- Pass `--cached` to reuse verified receipts across `--vm`, C11, LLVM, and Cranelift backends.
- PRPL keys receipts on source files, `pkg.toml`, execution profile, flags, and compiler digest.
- Bypass the cache with `--no-cache`, `--update`, or `PRPL_NO_CACHE=1`.

## Test Forms

- **`@unit`**, **`@integration`**, **`@e2e`**: assign test tier decorators (default is `@unit`).
- **`@property`**: express randomized property invariants checked with `--seed` and `--fuzz`.
- **Table tests (`for ... in [...]`)**: test each row in one declaration without duplicating assertions.

```prpl
fn double(x: int): int {
    return x * 2
}

@unit
test `double handles zero and negatives` {
    assert(double(0) == 0, `zero`)
    assert(double(-3) == -6, `negative`)
}

// Narrow enum results with `if r is Enum.Variant(var_name)` — bind a variable name, then assert:
// let r = classify(8080)
// if r is Status.Ok(port) { assert(port == 8080, `ok`) } else { assert(false, `expected Ok`) }

@unit
test `double({row.x}) == {row.want}` for row in [{ x: 1, want: 2 }, { x: 5, want: 10 }] {
    assert(double(row.x) == row.want, `each row matches`)
}
```

## Rules

- ALWAYS run `prpl test --vm` before native builds to verify memory-backend parity.
- Use `--ci` in automation and `--update` only when intentionally refreshing snapshots.
