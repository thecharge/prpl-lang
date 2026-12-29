# How the Hypergraph Release Pipeline Works

PRPL uses one root `VERSION` file, one SQLite hypergraph, and `prpl-task`.
Together they plan, qualify, cache, and publish every release without repeating unchanged work.

## 1. End-to-End Release Flow

```mermaid
flowchart TD
    V["Root VERSION file\n(scripts/sync_version.py)"] --> Plan["prpl graph release-plan\n(computes dirty vs cached gates)"]
    Plan --> Pre["preflight\n(build prpl, graph index, graph gates, spell)"]
    Pre --> Pkg["package\n(dual /dev/shm bit-for-bit build -> dist/vTAG)"]
    Pkg --> W1["verify-wave-1 (parallel, fail-fast)\nstandards | security | formal | docs-site | wasm-browser"]
    W1 --> W2["verify-wave-2 (parallel, fail-fast)\nrust | runtime-c11 | conformance | gpu-mcu | coverage | mutations"]
    W2 --> Site["site-verify + graph-status"]
    Site --> Pub["scripts/release_pipeline.py\nGitHub Release + gh-pages + Zenodo"]
```

## 2. Single Source of Truth for Versions

The repository version lives in one file: `VERSION` at the repo root.

- Run `python3 -B scripts/sync_version.py` after changing `VERSION` to update all 18 managed manifests, scripts, and metadata files.
- `python3 -B scripts/sync_version.py --check` and `prpl graph gates` fail immediately if any managed file drifts from `VERSION`.

## 3. How `prpl-task` Caching & Invalidation Work

Every gate in `Taskfile.yml` runs under `method: hypergraph`. Before executing a gate, `prpl-task` computes a composite digest from five inputs:

1. **Hypergraph source closure:** `prpl graph closure <sources...>` hashes every declared input file and directory.
2. **Command scripts:** Local scripts referenced in `cmds:` or `status:` (like `sh check.sh`) are hashed automatically. Shell redirect targets (`> out.txt`) and `generates:` outputs are excluded.
3. **Environment and `.env` files:** All task `env:` values, `vars:`, and `dotenv:` files are hashed.
4. **Toolchain binary:** The active `prpl` binary SHA-256 is included so rebuilding the compiler invalidates stale gate receipts.
5. **Declared outputs (`generates:`):** Missing or modified outputs force a rebuild even when sources are unchanged.

When a gate passes, `prpl-task` atomically writes a signed `EvidenceReceipt` to `.task/receipts/`. On the next run:
- Unchanged gates print `[UP-TO-DATE]` and finish in milliseconds.
- Editing only docs skips `package` (the dual release build) and all Rust/C11 gates.
- Passing `--cold` or `PRPL_NO_CACHE=1` ignores cached reads so every gate runs fresh. Each passing gate still writes a fresh receipt.

## 4. Fail-Fast Parallel Waves & Live Dashboard

`verify-wave-1` and `verify-wave-2` run independent gates in parallel up to `PRPL_TASK_JOBS` (default 4):

- **Fail-fast abort:** If any parallel gate exits non-zero, `prpl-task` stops immediately. It sends `SIGTERM` to all remaining sibling gates in that wave.
- **Resume where you stopped:** Any sibling gate that already finished before the failure keeps its receipt in `.task/receipts/`. After you fix the failing gate and re-run, already-passed gates report `[UP-TO-DATE]` and only the failed/affected gate runs.
- **Observability:** Pass `--report trace.jsonl` to record OpenTelemetry JSONL spans. Pass `--ui dashboard.html` to view live task states, elapsed times, and logs in a browser.

## 5. Bit-for-Bit Reproducible Packaging (`package`)

`scripts/package_release.sh --verify dist/v<VERSION>` proves reproducibility before any artifact is shipped:

1. Compiles two completely independent release binaries (`build1` and `build2`) concurrently in `/dev/shm` using the pre-built vendored Z3 static archive.
2. Asserts that `build1/release/prpl` and `build2/release/prpl` have the exact same SHA-256 hash.
3. Packages static musl `prpl-jq`, `prpl-grep`, and `prpl-task`, plus the Browser WASM IDE bundle. It also writes the CycloneDX 1.5 SBOM and 5-subject SLSA v1.0 provenance.
4. Verifies installation and execution inside a clean offline Docker container with zero Rust, Python, or Z3 installed.

## 6. Inspecting, Qualifying, and Publishing

| Goal | Command |
| :--- | :--- |
| See what is cached vs dirty | `target/debug/prpl graph release-plan --json` |
| Run incremental qualification | `target/bin/prpl-task verify-all --sla 1200` |
| Run cold (no-cache) qualification | `PRPL_NO_CACHE=1 target/bin/prpl-task verify-all --sla 1200` |
| Dry-run full publication plan | `python3 -B scripts/release_pipeline.py --dry-run` |
| Publish (cached gates) | `python3 -B scripts/release_pipeline.py --publish --zenodo` |
| Publish (cold re-verify) | `python3 -B scripts/release_pipeline.py --cold --publish --zenodo` |
| Direct override (commit/push/release) | `python3 -B scripts/release_pipeline.py --direct --publish --zenodo` |

`scripts/release_pipeline.py` verifies evidence receipts before publishing to GitHub Releases, `gh-pages` (`https://prpl.sndv.xyz/`), and Zenodo.
It reads the Zenodo token from `ZENODO_TOKEN` or `--zenodo-token-file` without ever printing or committing credentials.
