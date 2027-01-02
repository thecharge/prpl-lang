---
name: prpl-agent-orchestration
description: Enforce shift-left hypergraph caching, disjoint ownership, mutation gates, and clean handoffs for spawned agents.
---

## Trigger

Load when spawning subagents or running as a delegated worker in this repository.

## Ownership And Git Rules

1. **Strict 1-Agent-Per-Crate Rule (NON-NEGOTIABLE):** Assign exactly ONE dedicated agent per Rust crate for implementation, test, or mutation closure. Never bundle multiple crates under one worker when closing crate work.
2. Assign each worker disjoint crates or files.
3. Never edit files outside your assigned ownership list.
4. Stop and message the coordinator if a cross-crate change is required.
5. Never create linked Git worktrees without explicit user permission.
6. Never push or enable GitHub Actions without following `prpl-release-actions`.
7. Keep `/dev/shm` usage bounded and clean scratch directories on exit. Run `./scripts/clean.sh --disk && ./scripts/clean.sh --verify` after every agent or stage.

## Shift-Left Hypergraph Caching

Every developer and agent modifying a Rust crate MUST cache hypergraph receipts during that task before commit or handoff.
Run `prpl graph index`, `prpl graph test-crates --nextest`, and `prpl graph mutate --min-score 80` for every touched crate.
Never defer unit-test caching or 80% mutation-score remediation to an end-of-release gate.
Receipts stay cached in `target/qualification/prpl-hypergraph.sqlite`.

1. Before editing, run `prpl graph affected` and inspect the hypergraph blast radius.
2. Before commit or handoff, run `prpl graph index` to refresh the hypergraph.
3. Run `prpl graph test-crates --nextest` to cache unit and integration test receipts for every touched crate.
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

## Mandatory RLVR Verification & Anti-Reward-Hacking Gate

Every agent delivery touching a Rust crate MUST pass the machine-verifiable RLVR gate before handoff or commit:

```sh
python3 -B scripts/verify_agent_rlvr.py --crates <crate> --allowed-prefixes crates/<crate>/ --json
```

- **ACCEPT (`reward = +1.0`):** Requires all 6 rules to pass: ownership, zero reward hacking, standards, fresh `v_unit_tests`, and fresh `v_mutants >= 80%`.
- **REJECT_AND_PENALIZE (`reward = -1.0`):** Any reward hack, policy weakening, `#[ignore]`, `--no-verify`, scope breach, or skipped cache triggers full stop and rework.

## Handoff Receipt

Report modified files, exact verification commands, RLVR verdict JSON, mutation kill score, cached receipt status, and open blockers.
