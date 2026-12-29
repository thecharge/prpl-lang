# Specification: Durable Orchestrator Benchmark

## Purpose

Define the durable orchestrator benchmark requirements for PRPL.

## Requirements

### Requirement: Production PRPL monorepo Durable Execution and AI Agent Orchestrator backed by PostgreSQL
The repository SHALL include a production-grade PRPL monorepo (`examples/durable_orchestrator`) implementing a 1:1 interoperable **Durable Execution & AI Agent Orchestrator** backed by **PostgreSQL** over PRPL's native `std/db` PostgreSQL v3 socket driver (`[capabilities] db = true`, `E016` taint safety, pooled transactions), featuring file-based configuration (`pkg.toml`, `cluster.toml`, validated `config.json`), well-stacked layered architecture using documented design patterns (Event Sourcing, State Machine, Saga/Compensation, Strategy, Circuit Breaker, Repository), deterministic workflow replay, timers, signals, queries, retries, idempotency keys, and AI agent tool-call checkpointing.

#### Scenario: Durable workflow survives mid-flight SIGKILL and rolls back or resumes deterministically
- **WHEN** a multi-step AI agent / Saga workflow executes activities persisted to PostgreSQL and the worker process is killed (`SIGKILL`) mid-flight
- **THEN** upon restart the orchestrator deterministically replays event history from PostgreSQL, resumes or executes Saga compensations without duplicating completed side effects, and completes cleanly

### Requirement: Clean 64 MB RAM cgroup head-to-head benchmark against Temporal with DR, restore, and cold/hot tests
The unified gauntlet SHALL benchmark `examples/durable_orchestrator` head-to-head against the **Temporal** durable execution engine on identical **64 MB RAM cgroup-pinned containers** backed by identical PostgreSQL instances, covering **cold-start**, **hot steady-state**, **failure/rollback chaos**, and **DR backup & restore** drills, and SHALL publish verified throughput, latency, Peak RSS, and recovery receipts to `site/benchmarks.html`.

#### Scenario: PRPL orchestrator sustains durable workflow load inside 64 MB RAM with DR verification
- **WHEN** the unified gauntlet executes identical durable workflow and AI agent orchestration workloads (cold start, hot steady-state, worker crash/rollback chaos, and PostgreSQL/checkpoint backup + restore) against PRPL and Temporal in 64 MB cgroup-pinned containers
- **THEN** PRPL completes all workflows, crash recoveries, and DR restores cleanly inside the 64 MB RAM budget with zero lost events and verified 1:1 API interoperability
