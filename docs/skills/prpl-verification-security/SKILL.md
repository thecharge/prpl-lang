---
name: prpl-verification-security
description: Discharge Z3 formal prove blocks, @verify contracts, EvidenceLevel receipts, AppSec sec, mutate, and spell checks.
---

# PRPL Formal Proofs and Security Gates

PRPL links vendored Z3 for compile-time formal `proof` obligations and ships offline AppSec, mutation, and spell gates.

## Formal Verification and Contracts

- **`prove \`name\` { ... }`**: quantify inputs with `any()` and discharge assertions with `prpl prove <file.prpl>`.
- **Contracts (`@verify`)**: attach `requires` / `ensures` preconditions and postconditions via `@verify(pre, post)`.
- **5-State `EvidenceLevel`**: receipts record `PROVED`, `BOUNDED`, `TESTED`, `UNKNOWN`, or `FAILED` (`--accept-bounded` for bounded loops).

```prpl
fn clamp_unit(x: int): int {
    if x < 0 {
        return 0
    }
    if x > 100 {
        return 100
    }
    return x
}

prove `clamp_unit stays in [0, 100]` {
    let x: int = any()
    let y = clamp_unit(x)
    assert(y >= 0 && y <= 100, `in bounds`)
}

assert(clamp_unit(150) == 100 && clamp_unit(-5) == 0, `clamped`)
```

## Security and Quality CLI

- `prpl sec --json <file>` — AppSec taint, secret (`E035`), crypto, freeze, and license audit.
- `prpl mutate <file>` — mutation score with `E044` exclusion audit.
- `prpl spell --check <path>` — offline spell check for code and docs.
