# Hypergraph Policy Engine Guide

PRPL decouples security, quality, and performance gates from the compiler binary.
Teams author declarative TOML policy packs outside the codebase.
You can add, tune, or disable unlocked rules without recompiling `prpl`.

## How Policy Discovery Works

The engine loads policy packs in four ordered tiers:

1. Root packs from `--root-policy-dir`, `PRPL_ROOT_POLICY_DIR`, or the local `policies/` folder.
2. External shared packs from `--policy-dir` or `PRPL_POLICY_DIR`.
3. Project packs and overlays declared under `[policy]` in `pkg.toml`.
4. Experiment overlays passed via `--overlay` or `PRPL_POLICY_OVERLAY`.

Later tiers override unlocked rules from earlier tiers.
Locked rules resist downgrade, unlocking, or removal across every downstream overlay.

## Authoring a Policy Pack

Each pack file uses TOML with `schema_version = 1`.
A pack declares one `[pack]` header and one or more `[[policy]]` rules.

```toml
[pack]
pack_id = "org.example.quality"
version = "1.0.0"
schema_version = 1
languages = ["prpl", "rust", "python", "*"]
description = "Cross-language static checks."

[[policy]]
id = "QUAL-001"
domain = "quality"
threat_ids = []
languages = ["python"]
evaluator = "static_invariant"
mode = "warn"
stoppable = false
locked = false
params = { check = "forbid_pattern", paths = ["scripts"], extensions = ["py"], forbid = "eval(" }
```

## Supported Evaluators

The engine includes four built-in evaluators:

- `graph_query`: runs named checks against the SQLite hypergraph.
- `metric_ratchet`: checks integer basis-point bounds against `security/release_baseline.json`.
- `static_invariant`: validates repository invariants or custom `forbid_pattern` and `require_file` rules.
- `external_plugin`: runs an external command with a timeout and fails closed on error.

## Running Policy Commands

List active rules and inspect their lock status:

```sh
prpl graph policy list
prpl graph policy list --lang rust --json
```

Evaluate all active packs and print a JSON decision receipt:

```sh
prpl graph policy check --strict --json
```

Inspect one policy rule and its overlay history:

```sh
prpl graph policy explain SEC-001
```

Toggle an unlocked rule inside an external overlay file:

```sh
prpl graph policy disable EXP-001 --overlay policies/example-experiment-overlay.toml
prpl graph policy enable EXP-001 --overlay policies/example-experiment-overlay.toml
```

Attempting to disable a locked policy fails closed with a non-zero exit code.

## Project Configuration in `pkg.toml`

Add a `[policy]` table to bind external packs and baselines to a repository:

```toml
[policy]
dir = "../org-policies"
overlays = ["policies/example-experiment-overlay.toml"]
strict_ratchet = true
baseline_file = "security/release_baseline.json"
```

## Formal Guarantees

Z3 verifies six safety obligations in `formal/smt/policy_engine_proofs.smt2`.
Quint verifies the full policy lifecycle in `formal/quint/policy_engine.qnt`.
Any failing or erroring locked STRIDE control always produces a global `halt` decision.
