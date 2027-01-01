---
name: prpl-agent-verify-loop
description: Run the live-verified PRPL agent check loop (fmt, check, test, prove, sec) after every edit.
---

# PRPL Closed-Loop Verification Protocol

Create `hello` with `prpl init hello`, set `level = 2` in `hello/pkg.toml`, and add `hello/verify.prpl`:

```prpl
fn clamp_nonneg(x: int): int {
    if x < 0 {
        return 0
    }
    return x
}

test `clamp keeps negative inputs at zero` {
    assert(clamp_nonneg(-5) == 0, `negative clamps to zero`)
    assert(clamp_nonneg(7) == 7, `positive passes through`)
}

prove `clamp_nonneg is never negative` {
    let x: int = any()
    assert(clamp_nonneg(x) >= 0, `result is non-negative`)
}
```

Run these commands after every edit (outputs captured live from `prpl`):

```bash
prpl fmt --check hello/verify.prpl
```

```text
canonical
```

```bash
prpl check --json hello/verify.prpl
```

```text
[]
```

```bash
prpl test --vm --json hello/verify.prpl
```

```text
{"evidence":"TESTED","executions":{"vm":{"slab":1,"tree":1}},"cases":[{"name":"clamp keeps negative inputs at zero","tier":"Unit","passed":true,"runs":1,"stdout":"","stderr":"","error":null,"fault_code":null,"fault_line":null}],"coverage":{"covered_lines":0,"total_lines":0,"percent":null,"missed_by_file":{}},"drift":[],"diagnostics":[],"filter":null}
```

```bash
prpl prove hello/verify.prpl
```

```text
PROVED clamp_nonneg is never negative: 1 obligation(s)
1 proved, 0 not proved
```

```bash
prpl sec --json hello/verify.prpl
```

```text
{
  "findings": [],
  "hatches": [],
  "freezes": [],
  "license_exceptions": [],
  "capabilities": "fs=none net=false exec=false env=false ffi=false gpu=false stage=false",
  "spill_policy": "allow"
}
```

For fast shift-left loops, run `prpl test --cached`, `prpl graph analyze`, and `prpl graph test-crates` to skip unchanged work.
Run `prpl mutate`, `prpl spell --check`, and `prpl graph gates` before release; keep `prpl.lock` synced.
