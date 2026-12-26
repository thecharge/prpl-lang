# Taskfile v3 Runner (`prpl-task`)

PRPL ships `prpl-task`, a native `Taskfile.yml` v3 task runner written in pure PRPL.
It reads standard `Taskfile.yml` files and runs parallel dependencies with checksum caching.

## 1. Run Your First `Taskfile.yml`

List available tasks or run the default target with a hard time limit.

```bash
prpl-task -t examples/prpl_task/Taskfile.yml --list
prpl-task -t examples/prpl_task/Taskfile.yml --sla 5
```

Every `deps:` list runs concurrently across CPU cores using PRPL's bounded `cap` scheduler.
Unchanged tasks with `sources:` and `method: checksum` skip execution via SHA-256 receipts.

## 2. Supported `Taskfile.yml` v3 Features

| Area | Supported Keys and Flags |
| :--- | :--- |
| Root schema | `version: '3'`, `method` (`checksum`, `timestamp`, `none`), `silent`, `vars`, `env`, `dotenv`, `tasks` |
| Task keys | `desc`, `aliases`, `dir`, `env`, `vars`, `preconditions`, `status`, `sources`, `generates`, `deps`, `cmds`, `defer` |
| Templating | `{{.VAR}}` interpolation, dynamic `sh:` variables, `ref:` references, CLI `KEY=VALUE` overrides |
| CLI flags | `-t/--taskfile`, `-d/--dir`, `-l/--list`, `-a/--list-all`, `-f/--force`, `-n/--dry`, `-y/--silent`, `-V/--version`, `--sla` |

## 3. Benchmark: `prpl-task` vs. Official `go-task` v3.42.1

Both binaries ran on identical `Taskfile.yml` v3 workloads on Linux x86-64.
Timings measure median wall-clock time. Memory measures Peak RSS via `/usr/bin/time -v`.

| Workload | `prpl-task` (PRPL) | `go-task` v3.42.1 | Advantage |
| :--- | ---: | ---: | :--- |
| Stripped binary size | **504 KiB** | 15.94 MiB | **32.4× smaller** |
| Cold-start CLI (`--list`, 30 runs) | **0.52 ms** · **0.31 MiB** | 13.09 ms · 19.34 MiB | **25.2× faster · 62.4× less RAM** |
| 50-task checksum cache hit | **3.13 ms** · **0.69 MiB** | 50.77 ms · 26.44 MiB | **16.2× faster · 38.3× less RAM** |
| 16-way parallel DAG fan-out | **10.83 ms** · **1.77 MiB** | 57.63 ms · 22.78 MiB | **5.3× faster · 12.9× less RAM** |

Inspect the raw JSON receipt at [taskfile_bench.json](../benchmarks/prpl_task/taskfile_bench.json).
Reproduce locally with `python3 -B benchmarks/prpl_task/run_bench.py`.

## 4. Dogfooding PRPL Releases

PRPL releases itself using the root `Taskfile.yml` and `prpl-task`.
Run the full idempotent release pipeline with a hard 120-second SLA:

```bash
prpl-task release --sla 120
prpl-task release-publish --sla 120
```

All quality gates run in parallel with checksum caching.
Deferred cleanup removes transient `/dev/shm/prpl-*` directories on both pass and fail.
