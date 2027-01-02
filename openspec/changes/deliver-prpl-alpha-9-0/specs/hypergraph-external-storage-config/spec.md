## ADDED Requirements

### Requirement: Typed TOML external storage configuration for the hypergraph
`crates/prpl-config` SHALL define a typed `[graph.storage]` configuration schema (loaded from `prpl.toml` or an explicit `--config` path, with CLI `--db` override taking explicit precedence) that configures the hypergraph storage backend (`sqlite-local`, `sqlite-external`, or pluggable remote snapshot/object-store adapters), storage path or endpoint URI, cache/WAL directory, retention/size budgets, and fail-closed credential reference rules (environment variable names only, never plaintext secrets in config).

#### Scenario: Configuring an external hypergraph storage path via `prpl.toml`
- **WHEN** a workspace declares `[graph.storage]` with `backend = "sqlite-external"` and `path = "/mnt/shared-cache/prpl-hypergraph.sqlite"` in `prpl.toml`
- **THEN** `prpl graph index`, `prpl graph query`, `prpl graph policy`, `prpl graph test-crates`, and `prpl graph mutate` resolve the configured external storage path via the typed `HypergraphStorageConfig` factory with zero hardcoded `target/qualification/prpl-hypergraph.sqlite` fallbacks

#### Scenario: Invalid or unsafe external storage config fails closed
- **WHEN** `[graph.storage]` specifies an unknown backend, a relative path escaping the workspace with `..`, an unwritable/missing external mount, or an inline secret token instead of an env-var reference
- **THEN** config parsing and storage initialization return a structured diagnostic and exit non-zero without silently falling back to a default local database

### Requirement: Pluggable `HypergraphStorage` backend trait and snapshot sync
`crates/prpl-query` SHALL place hypergraph persistence, migration, and snapshot/cache sync behind a `HypergraphStorage` trait constructed via a typed factory from `HypergraphStorageConfig`. Local SQLite WAL, external mounted-volume SQLite, and external object-store snapshot sync (pull-on-open / push-on-seal with SHA-256 integrity verification and atomic rename) SHALL implement the same trait and preserve all `X25` latency and query-plan guarantees.

#### Scenario: External snapshot store verifies SHA-256 before hydrating local cache
- **WHEN** an external storage backend hydrates or pushes a hypergraph snapshot and the payload digest does not match the recorded manifest SHA-256
- **THEN** the storage backend rejects the corrupted snapshot, preserves the previous clean state, and exits non-zero
