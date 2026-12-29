---
name: prpl-agent-authoring
description: Inspect pkg.toml and prpl sig, follow PRPL guardrails, and load only needed skills.
---

# Author PRPL Code as an AI Agent

Inspect `pkg.toml` first (`level`, `[capabilities]`, `[compliance]`, `[ui]`, `[spell]`).
Read the compact package API signature before editing any file:

```bash
prpl sig hello
```

```text
# package hello@0.1.0
[memory: preferred=auto supported=[tree,slab,auto] spill=allow isolation=shared_owner_table]
[capabilities: fs=none net=false exec=false env=false ffi=false gpu=false]
```

## Core Guardrails

- ALWAYS use backticks for text (`E001` rejects quotes); use `let`/`let mut` and `div(a, b)`.
- ALWAYS define strict `type`/`enum` schemas and decode via `std/data` + `as Type or ...`.
- ALWAYS load UI tokens/templates from `assets/ui/`; never hardcode HTML, `<style>`, or `#hex`.
- NEVER weaken types to `any`, add capabilities without approval, or delete `prove` checks.
- Inspect diagnostics with `prpl diag <code>` and auto-repair with `prpl fix <file.prpl>`.

## Load Only Needed Skills (`<= 500` Tokens Each)

- `prpl-agent-verify-loop`: live `fmt`, `check`, `test`, `prove`, `sec` loop outputs.
- `prpl-syntax-types`, `prpl-testing`, `prpl-pipes-and-data`, `prpl-concurrency-async`, `prpl-decorators`.
- `prpl-http-apis`, `prpl-distributed-cluster`, `prpl-verification-security`, `prpl-ffi-interop`, `prpl-packages-config`.
- `prpl-stdlib`, `prpl-design-ui`, `prpl-graph`, `prpl-cpu-native`, `prpl-gpu`, `prpl-wasm`, `prpl-embedded-mcu`, `prpl-cli-tooling`.

See [docs/DESIGN.md](../../DESIGN.md) and [docs/llms.txt](../../llms.txt).
