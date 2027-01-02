---
name: prpl-task
description: Run Taskfile v3 workflows with prpl-task, hypergraph caching, OTel JSONL traces, and live dashboards.
---

# prpl-task (Standalone Taskfile v3 Runner)

`prpl-task` (`examples/prpl_task/`) is a standalone Taskfile v3 runner written in PRPL Level 3.
It is decoupled from the core `prpl` compiler and loads its design system from `assets/ui/`.

## Key Flags

- `-t <Taskfile.yml>`: select Taskfile path (`Taskfile.yml` by default).
- `-C <jobs>`: bounded fail-fast parallel dependency waves.
- `--report <trace.jsonl>`: emit OpenTelemetry span JSONL with `EvidenceLevel` and closure digests.
- `--ui <dash.html>`: render live design-system HTML dashboard from real `--span-dir` spans.
- `--sla <seconds>`: enforce a hard wall-clock budget.
- `--status` / `--summary` / `--list`: inspect task freshness and metadata.

## Cache Methods

- `method: hypergraph`: closure + verifier + env + toolchain tamper-evident receipts.
- `method: checksum`: deterministic content digest caching.
- `method: timestamp`: modification-time caching.

## Build and Verify

```bash
prpl check --level 3 examples/prpl_task/main.prpl
```

```bash
prpl build --level 3 examples/prpl_task/main.prpl -o target/bin/prpl-task
```
