## ADDED Requirements

### Requirement: Executable 65-case Beta Acceptance Suite (`B01a`–`B23a`) and Surface Inventory Reconciliation (`Gap 18`)
Before cutting `v1.0.0-beta.1`, the project SHALL execute and archive machine-readable receipts for all 23 acceptance families (`B01a`–`B23a`, 65 cases defined in `openspec/changes/deliver-prpl-beta/review/acceptance-suite.md`) against the single installed release candidate binary identified by SHA-256:
- Refresh and reconcile the complete surface inventory (all CLI commands, decorators, imports, builtins, module members, and core members; 295+ entries) with zero unexplained missing, duplicated, or undocumented entries.
- Preserve separate positive, negative-control, and recovery receipts per case, engine, and target (never filling two engine cells from one run).
- Enforce coverage and mutation floors: frontend/checker/PIR `>= 85%` lines and `>= 80%` branches; critical Rust & Mull mutation floors `>= 80%`; HTTP/HTTPS service example `100%` mutation score; zero-eligible-mutant sets cannot pass.
- Enforce the **zero-averaging release rule**: any failed or missing mandatory row keeps `v1.0.0-beta.1` open; blocked hardware/lab runs stay explicitly `BLOCKED` and never pass silently.

#### Scenario: Candidate release manifest validates all 65 acceptance cases with zero missing mandatory rows (`B23a`)
- **WHEN** the integrated beta qualification runner generates the single-candidate evidence ledger across `B01a`–`B23a`
- **THEN** every mandatory case records candidate revision, binary SHA-256, selected vs observed engine/allocator, expected vs observed exit/stdout/stderr/side-effects, positive/negative/recovery status, and zero failed or unmeasured mandatory rows remain before tagging `v1.0.0-beta.1`.

### Requirement: Noise-calibrated performance regression policy (`Gap 14`, `Gap 28`)
Benchmark qualification SHALL establish host measurement noise using ten paired baseline repetitions per host class. For elapsed time (reversed for throughput), any candidate-to-baseline median change worse than `max(5%, 2 * median_absolute_baseline_pct_change)` SHALL trigger an investigation and a fresh full comparison on the same machine before release. A second host MAY help diagnose variation but SHALL NOT be a prerequisite for development, push or release. Hard budget violations (such as the 14 MiB scanner node cap, unbounded RSS/page slope, or correctness failures) SHALL fail the gate regardless of speed improvements.

#### Scenario: Paired baseline noise check gates performance publication (`B04a`, `B21a`, `B21b`)
- **WHEN** performance benchmarks run on a candidate release across 10 paired repetitions
- **THEN** timings are published ONLY for oracle-verified matching outputs, host noise thresholds are recorded alongside medians and tails, and any unbounded memory slope or correctness error fails the gate immediately.

#### Scenario: Local HTTP recovery after a failed comparison
- **WHEN** an investigation retains the failed result and repeats the full workload on the same machine with matching binary hashes
- **THEN** fresh trials and a fresh capped run meeting the original and reviewed limits SHALL satisfy the HTTP comparison without another host. Missing samples, copied trials, a reused capped run or a failing result SHALL block delivery.

### Requirement: Enforce regression checks throughout alpha delivery
Every source push and release SHALL run the same compatibility and performance checks. Every confirmed bug SHALL have a fix and a regression test. Failed or missing checks SHALL block delivery. Preserve the frozen fixtures, performance samples, limits, and previous release identities.

#### Scenario: An alpha candidate changes an existing behavior
- **WHEN** a candidate rejects a previously valid example, produces incorrect output, misses a hard budget, or falls below a required test floor
- **THEN** the local push and release paths stop until a reproducing test, fix, and clean verification establish recovery.
