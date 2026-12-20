## ADDED Requirements

### Requirement: End-to-end `pkg.toml` and `cluster.toml` memory contract enforcement
All CLI commands (`check`, `run --vm`, `build`, `run`, `test`, `publish`, `profile`) SHALL wire declared `pkg.toml` and `cluster.toml` memory backend and spill contracts (`E045`, `E049`), enforce pre-allocation `mem.limit` accounting, and emit real observed owner instrumentation in `prpl profile`.

#### Scenario: Pre-allocation `mem.limit` catches oversized allocation before OOM
- **WHEN** a program requests an allocation exceeding its active `mem.limit` budget
- **THEN** both VM and C11 fail deterministically with `MemoryError` before committing host memory
