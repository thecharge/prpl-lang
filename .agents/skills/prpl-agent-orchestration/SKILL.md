---
name: prpl-agent-orchestration
description: Enforce shift-left hypergraph caching, disjoint ownership, mutation gates, and clean handoffs for spawned agents.
---

## Trigger

Load when spawning subagents or running as a delegated worker in this repository.

## Ownership And Git Rules

1. Assign each worker disjoint crates or files.
2. Never edit files outside your assigned ownership list.
3. Stop and message the coordinator if a cross-crate change is required.
4. Never create linked Git worktrees without explicit user permission.
5. Never push or enable GitHub Actions without following `prpl-release-actions`.
6. Keep `/dev/shm` usage bounded and clean scratch directories on exit. Run `./scripts/clean.sh --disk && ./scripts/clean.sh --verify` after every agent or stage.

## Shift-Left Hypergraph Caching

Run these steps on every spawned agent so receipts stay cached in `target/qualification/prpl-hypergraph.sqlite`.

1. Before editing, run `prpl graph affected` and inspect the hypergraph blast radius.
2. After editing and committing, run `prpl graph index` to refresh the hypergraph.
3. Run `prpl graph test-crates --nextest` to cache unit and integration test receipts.
4. Run `prpl graph mutate --min-score 80` to cache mutation receipts with at least 80% kill score.
5. Run `prpl graph gates --strict` to verify all static and quality gates pass.

```sh
target/debug/prpl graph affected
target/debug/prpl graph index
target/debug/prpl graph test-crates --nextest
target/debug/prpl graph mutate --min-score 80
target/debug/prpl graph gates --strict
```

## Pre-Return Static Gate

```sh
cargo fmt --all -- --check
cargo clippy -p <crate> --all-targets -- -D warnings
tooling/standards/run.sh tooling/standards/check.py
tooling/standards/run.sh tooling/standards/hygiene.py
tooling/standards/run.sh tooling/standards/complexity.py
tooling/standards/run.sh tooling/standards/native_format.py
```

## Handoff Receipt

Report modified files, exact verification commands, mutation kill score, cached receipt status, and open blockers.
