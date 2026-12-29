# Specification: Vector DB And Gauntlet Parity

## Purpose

Define the vector db and gauntlet parity requirements for PRPL.

## Requirements

### Requirement: Unified examples and test gauntlet codebase and surface end-to-end
All PRPL examples and gauntlet benchmarks SHALL share one unified codebase structure, manifest schema, verification harness (`run_gauntlet.sh`), and Performance Lab publishing pipeline so every example is continuously tested, benchmarked, and rendered from the exact same source of truth.

#### Scenario: Single unified runner verifies all examples and gauntlet suites
- **WHEN** `run_gauntlet.sh` executes on a candidate build
- **THEN** every registered example and gauntlet benchmark (Vector DB, HTTP Ping/Router, `etl_1brc`, Gateway Failover, Redis-lite, WASM Edge, OTLP/PromQL 64 MB, Durable Orchestrator vs Temporal 64 MB, and BPE Tokenizer + Python Bindings vs Hugging Face `tokenizers` / `tiktoken`) is built, verified (cold, hot, chaos, DR/restore), and published through the same manifest and site pipeline with zero ad-hoc duplicate scripts

### Requirement: Vector DB 100K/1M DBpedia Qdrant total parity
`examples/vector_db` SHALL achieve Qdrant 1.16.0 parity or better across all 100K DBpedia (`dbpedia-openai-100K-1536-angular`, `ef=64`) dimensions—upload+index time (`<= 39.6 s`), Recall@10 (`>= 99.6%`), serial RPS (`>= 360`), parallel RPS (`>= 1,450`), and Peak RSS (`<= 1,700 MiB`)—via segmented HNSW, AVX-512 VNNI SQ8 quantization, and runtime CPUID dispatch.

#### Scenario: 100K DBpedia head-to-head sweep beats or matches Qdrant on every metric
- **WHEN** the 100K DBpedia head-to-head benchmark runs against Qdrant 1.16.0 over the same REST API
- **THEN** PRPL meets or beats Qdrant on upload+index latency, Recall@10 at `ef=64`, serial and parallel search RPS, and Peak RSS, with all qualification, churn, memory, and read-scaling gates passing
