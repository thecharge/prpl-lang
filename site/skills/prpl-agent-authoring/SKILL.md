---
name: prpl-agent-authoring
description: Author, verify, prove, and repair PRPL packages using the closed-loop human-agent workflow.
---

# Author PRPL Code as an AI Agent

PRPL is co-designed for humans and AI coding agents.
Follow this loop to produce code that passes static, formal, security, and runtime checks on the first pass.

## 1. Inspect Context Under 2,000 Tokens

Read the package API and manifest before editing any file.

```bash
prpl sig .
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

Run these commands after every edit:

```bash
prpl fmt main.prpl
```

```bash
prpl check --json main.prpl
```

```bash
prpl fix main.prpl
```

```bash
prpl test --json main.prpl
```

```bash
prpl prove main.prpl
```

```bash
prpl sec --json main.prpl
```

When `prpl check --json` reports a diagnostic code, inspect its exact rule with `prpl diag <code>`.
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
