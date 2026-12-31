## ADDED Requirements

### Requirement: Hermetic environment isolation by default in prpl-task
`prpl-task` SHALL execute tasks with `hermetic: true` by default using `env -i` over a minimal safe baseline (`PATH`, `HOME`, `TMPDIR`, `TERM`, `LANG`, `LC_ALL`) overlaid with declared `dotenv:` and `env:` entries, and SHALL hash the exact effective permitted environment in `compute_env_digest`.

#### Scenario: Undeclared ambient environment variable cannot leak or poison task cache
- **WHEN** a hermetic task runs `echo "$AUDIT_SWITCH" > output.txt` with ambient `AUDIT_SWITCH=A` and then `AUDIT_SWITCH=B`
- **THEN** `AUDIT_SWITCH` is stripped by `env -i`, `output.txt` remains deterministic, and changing a declared `env:` or `dotenv:` entry invalidates both `checksum` and `hypergraph` caches

### Requirement: Explicit non-hermetic opt-out is uncacheable and non-authorizing
When a Taskfile or task sets `hermetic: false`, `prpl-task` SHALL execute with inherited ambient environment, MUST NOT record cache entries or authorizing receipts, and SHALL emit `evidence: unknown`.

#### Scenario: Non-hermetic task always re-executes without authorizing release gates
- **WHEN** a task declares `hermetic: false`
- **THEN** subsequent runs report `uncacheable_non_hermetic`, write no `.task/checksum` or `.task/receipts` cache hits, and emit `evidence: unknown`

### Requirement: Full Go Task v3 ergonomics, glob sources, fast zero-subprocess caching, hardware SHA-256, and live parallel streaming
`prpl-task` SHALL:
- expand glob patterns (`*`, `?`, `**`) in `sources:` and `generates:` instead of treating them as missing literal paths,
- cache host metadata once per invocation and use native `std/fs` calls (zero per-task `mkdir`/`uname`/`nproc`/`wc`/`readlink` subprocesses and coalesced `fsync`) so 50 unchanged tasks complete in `<= 50 ms` (beating Go Task 3.55),
- accelerate `fs.sha256` with hardware SHA-NI / ARMv8 Crypto + large buffered reads (`>= 800 MB/s`),
- report `sources_changed` (not `receipt_tampered`) when a valid receipt's checksum differs after a normal file edit,
- embed default `--ui FILE` dashboard templates/tokens so `--ui` works cleanly outside the PRPL repo without writing an empty file,
- parse `-- <args...>` into `CLI_ARGS` and support core template functions (`default`, `upper`, `lower`, `trim`, `if eq ...`), and
- stream parallel job stdout/stderr live with task prefixes instead of buffering until wave completion.

#### Scenario: Glob sources cache cleanly and normal edits report sources_changed
- **WHEN** a task declares `sources: ['src/**/*.txt']`, runs once, runs unchanged a second time, and then has a matched file edited
- **THEN** the second run is `UP-TO-DATE`, and the third run reports `sources_changed` (not `receipt_tampered`) and re-executes
