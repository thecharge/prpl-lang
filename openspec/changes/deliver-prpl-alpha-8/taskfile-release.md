# Pure-PRPL Taskfile v3 Runner & <= 120s E2E Release Pipeline

## 1. Objective

Dogfood PRPL to build, verify, package, benchmark, and publish PRPL releases with a **1:1 interoperable `Taskfile.yml` v3 runner (`prpl-task`)** written in pure PRPL, zero external helper languages for orchestration, zero skipped quality gates, zero leaked temporary files, and a **hard <= 120-second (2-minute) E2E Release + Publish SLA**.

## 2. 1:1 Taskfile v3 Feature Parity & Interop (`examples/prpl_task/`)

`prpl-task` parses standard `Taskfile.yml` v3 files directly via PRPL's native YAML loader (`read("Taskfile.yml")`) and supports:

- **Root schema:** `version: '3'`, `method` (`checksum` | `timestamp` | `none`), `silent`, `output` (`interleaved` | `group` | `prefixed`), `vars` (static, `sh:`, `ref:`), `env` (static, `sh:`), `dotenv`, `includes` (local paths, namespaces `ns:task`, `dir`, `vars`, `optional`, `internal`, `aliases`), `tasks`.
- **Task schema:** `desc`, `summary`, `aliases`, `dir`, `env`, `vars`, `preconditions` (`sh` + `msg`), `status`, `if`, `sources`, `generates`, `method`, `run` (`always` | `once` | `when_changed`), `deps` (parallel by default via PRPL `for ... cap N`), `cmds` (commands, nested `task:` calls, `defer:` LIFO cleanup), `platforms`, `internal`.
- **Templating:** `{{.VAR}}` interpolation across `cmds`, `env`, `vars`, `dir`, `sources`, `generates`, `dotenv`.
- **CLI flags:** `-t/--taskfile`, `-d/--dir`, `-l/--list`, `-a/--list-all`, `-s/--summary`, `-f/--force`, `-n/--dry`, `-p/--parallel`, `--silent`, `--status`, `--version`, `KEY=VALUE` CLI vars, plus `--sla <seconds>` hard wall-clock enforcement.
- **Release & Site Delivery:**
  - Shipped in every release as `prpl-task-v<VER>-linux-x86_64.tar.gz` alongside `prpl`, `prpl-jq`, and `prpl-grep` (included in `SHA256SUMS.txt`, CycloneDX SBOM, SLSA provenance).
  - Documented on the site in `docs/guides/taskfile-runner.md`, linked from `site/docs.html`, and runnable in the Browser IDE.

## 3. Head-to-Head Benchmark (`prpl-task` vs. Real `go-task`)

Benchmark `prpl-task` against the official `go-task` (`task`) binary on identical `Taskfile.yml` v3 workloads using `hyperfine`, `/usr/bin/time -v`, and output parity verification:

1. **B1 — Cold-Start CLI (`--list` and no-op task, 30 runs):** latency (`ms`), stripped binary size (`KiB`), Peak RSS (`MiB`).
2. **B2 — 50-Task Checksum Up-to-Date Cache (`sources:` SHA-256):** total latency (`ms`), Peak RSS (`MiB`).
3. **B3 — 16-Way Parallel DAG Fan-Out (`deps:`):** wall-clock latency (`ms`), Peak RSS (`MiB`).

Verified JSON receipts saved to `benchmarks/prpl_task/taskfile_bench.json` and published in the Performance Lab (`site/benchmarks.html`) and `docs/guides/taskfile-runner.md`.

## 4. Dogfooded Root `Taskfile.yml` & Hard <= 120s E2E SLA

- **Zero skipped quality gates:** All 12 quality gates (`standards`, `rust`, `docs-site`, `replays`, `mcu-embedded`, `gpu`, `http-gateway`, `math-signal-json`, `frames-npy`, `wasm-browser`, `cluster-sanitizers-oracle`, `security-assets`) run in parallel via `deps:` (`cap 16`) with `method: checksum` content-addressed receipts.
- **Fast reproducible dual build:** Uses host `mold` linker + warm third-party dependency cache (`target/qualification/release-deps/`) while cleanly recompiling PRPL workspace crates twice independently (`sha256(build1) == sha256(build2)`).
- **Zero duplicate push tax:** Seals `distribution_reuse.py seal-live` HMAC receipt so `.githooks/pre-push` authenticates in `< 1 s`.
- **Hard SLA & Zero Slop:** `time.monotonic_ns()` fails non-zero if E2E Release + Publish exceeds `120,000 ms`; `defer: cleanup` unconditionally removes `/dev/shm/prpl-*` and temp packaging dirs (`0 B` leaked).
