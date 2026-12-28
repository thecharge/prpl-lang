---
name: prpl-agent-authoring
description: Author, verify, prove, and repair PRPL packages using the closed-loop human-agent workflow.
---

# Author PRPL Code as an AI Agent

PRPL is co-designed for humans and AI coding agents.
Follow this loop to produce code that passes static, formal, security, and runtime checks on the first pass.

## 1. Inspect Context Under 2,000 Tokens

Create a package with `prpl init hello`, set `level = 2` in `hello/pkg.toml`, and add `hello/verify.prpl`.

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

Read the package API and manifest before editing any file.

```bash
prpl sig hello
```

```text
# package hello@0.1.0
[memory: preferred=auto supported=[tree,slab,auto] spill=allow isolation=shared_owner_table]
[capabilities: fs=none net=false exec=false env=false ffi=false gpu=false]
```

Check `[capabilities]` and `[compliance]` in `pkg.toml`.
Do not add capabilities or weaken schemas without human approval.

## 2. Core Syntax Rules

- Use backticks for all text literals: `` `hello {name}` ``. Double quotes cause `E001`.
- Use `let x = 1` for immutable bindings and `let mut x = 1` for mutable bindings.
- Use `div(a, b)` for integer division. The `/` operator always returns `float`.
- Use `for` for every loop (`for x in xs`, `for cond`, `for`, or `for x in xs cap 8`).
- Handle fallible operations explicitly with `or` (`or return`, `or exit`, or a fallback value).
- Validate external data at the boundary with `as Type or ...`.
- Bound memory on untrusted or large workloads with `mem.limit(bytes, () => { ... })`.
- Follow canonical `tests/grammar/prpl.gbnf` formatting.

## 3. Closed-Loop Verification Protocol

Run these commands after every edit. Each output below is captured live from `prpl`.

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
{"evidence":"TESTED","executions":{"vm":{"slab":1,"tree":1}},"cases":[{"name":"clamp keeps negative inputs at zero","tier":"Unit","passed":true,"runs":1,"stdout":"","stderr":"","error":null,"fault_code":null,"fault_line":null}],"coverage":{"covered_lines":0,"total_lines":0,"percent":100,"missed_by_file":{}},"drift":[],"diagnostics":[],"filter":null}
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

When `prpl check --json` reports a diagnostic code, inspect its exact rule with `prpl diag <code>`.
Apply automated diagnostic repairs with `prpl fix hello/verify.prpl`.
Never silence errors by broadening types to `any` or removing `prove` assertions.

## 4. Repository-Scale Verification

Before committing or releasing in a multi-package workspace, run the embedded hypergraph gates:

```bash
prpl graph index
```

```bash
prpl graph gates
```

```bash
prpl graph triage --limit 10 --json
```

Use [docs/DESIGN.md](../../DESIGN.md) for the full human–agent contract model and [docs/llms.txt](../../llms.txt) for the complete CLI reference.
