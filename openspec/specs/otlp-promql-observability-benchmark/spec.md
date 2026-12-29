# Specification: OTLP PROMQL Observability Benchmark

## Purpose

Define the otlp promql observability benchmark requirements for PRPL.

## Requirements

### Requirement: Production PRPL monorepo OTLP and PromQL observability engine
The repository SHALL include a production-grade PRPL monorepo (`examples/observability_otlp`) implementing a 1:1 interoperable **OTLP/HTTP (Metrics, Logs, and Traces) + Prometheus Remote Write + PromQL HTTP API** (`/api/v1/query`, `/api/v1/query_range`, `/api/v1/series`, `/api/v1/labels`) observability engine controllable via REST API, featuring file-based configuration (`pkg.toml`, `cluster.toml`, validated `config.json`), well-stacked modular architecture using documented design patterns (Repository, Strategy, Pipeline/Chain, Ring/Board MVCC, Adapter), bounded `FixedSlab` time-series chunks, and full DR snapshot/WAL backup & restore.

#### Scenario: 1:1 OTLP and PromQL API interoperability under REST control and DR restore
- **WHEN** standard OpenTelemetry collectors (`telemetrygen`) and PromQL clients send metrics, logs, traces, and queries to `examples/observability_otlp`, followed by a snapshot backup, wipe, and restore
- **THEN** the engine ingests all three telemetry signals, returns spec-compliant PromQL query results before and after DR restore, and exposes retention/compaction/status controls via REST

### Requirement: Clean 64 MB RAM cgroup head-to-head benchmark against Prometheus and VictoriaMetrics (cold and hot)
The unified gauntlet SHALL run the standard **Time Series Benchmark Suite (TSBS)** and **OpenTelemetry Load Generator (`telemetrygen`)** directly against PRPL, **Prometheus**, and **VictoriaMetrics** in identical cgroup-pinned containers capped at **64 MB RAM** across both **cold-start** and **hot steady-state** runs (plus crash/DR recovery), using real non-synthesized workloads and publishing verified throughput, query latency, Peak RSS, and stability receipts to `site/benchmarks.html`.

#### Scenario: PRPL sustains TSBS and telemetrygen load inside 64 MB RAM across cold and hot runs
- **WHEN** TSBS and `telemetrygen` run identical cold-start and hot steady-state ingestion and PromQL query suites against PRPL, Prometheus, and VictoriaMetrics in 64 MB cgroup-pinned containers
- **THEN** PRPL completes both cold and hot workloads cleanly within 64 MB RAM with zero OOM kills and competitive or superior ingest/query throughput and tail latency, with all raw logs and container receipts archived in the Performance Lab
