# Taskfile v3 Runner (`prpl-task`)

PRPL ships `prpl-task`, a native `Taskfile.yml` v3 task runner written in pure PRPL.
It reads standard `Taskfile.yml` files and runs parallel dependencies with checksum caching.

## 1. Run Your First `Taskfile.yml`

List available tasks or run the default target and check elapsed time.

```bash
prpl-task -t examples/prpl_task/Taskfile.yml --list
prpl-task -t examples/prpl_task/Taskfile.yml --sla 5
```

Plain dependency names can start separate processes. Structured dependencies use PRPL's bounded scheduler.
The general `--sla` flag checks elapsed time after commands finish.
The runner checks dependencies first. It checks each declared output in `generates:`.
Missing or changed files cause a new run.
Unchanged tasks with `sources:` and `method: checksum` skip execution via SHA-256 receipts.

## 2. Supported `Taskfile.yml` v3 Features

| Area | Supported Keys and Flags |
| :--- | :--- |
| Root schema | `version: '3'`, `method` (`hypergraph`, `checksum`, `timestamp`, `none`), `silent`, `output`, `run`, `includes`, `vars`, `env`, `dotenv`, `tasks` |
| Task keys | `desc`, `summary`, `aliases`, `dir`, `env`, `vars`, `preconditions`, `status`, `sources`, `generates`, `deps`, `cmds`, `defer`, `for`, `run`, `platforms`, `prompt`, `ignore_error`, `interactive`, `internal` |
| Templating | `{{.VAR}}` interpolation, `{{.ITEM}}` loop items, dynamic `sh:` variables, `ref:` references, CLI `KEY=VALUE` overrides |
| CLI flags | `-t/--taskfile`, `-d/--dir`, `-l/--list`, `-a/--list-all`, `-f/--force`, `-n/--dry`, `-s/--silent`, `-y/--yes`, `-C/--concurrency`, `-p/--parallel`, `-x/--exit-code`, `-o/--output`, `-w/--watch`, `--summary`, `--status`, `-V/--version`, `--report FILE`, `--ui FILE`, `--sla` |

## 3. Read a task report

Save the trace and send it to a local OpenTelemetry collector.

~~~bash
prpl-task -t examples/prpl_task/Taskfile.yml --report trace.jsonl
prpl otlp 4318 < trace.jsonl
~~~

Each line describes one step. The parent ID links a command to its task.
Read the duration in nanoseconds and check the exit code.
A cache hit records the original duration in seconds.
The report omits command arguments and output.
The runner writes an open record before starting work. It records each step in private scratch space.
Use `prpl-task release-status` to see unfinished steps. Set `PRPL_TASK_REPORT` for a custom report path.
A normal exit replaces the open record with completed spans. A forced stop leaves an incomplete report.
Only send completed reports to the collector.

The `verify-all`, `release` and `release-publish` tasks save reports in `target/delivery` by default.

## 4. Compare task runners

The [performance lab](../benchmarks.html#taskfile-bench) shows median times from the [raw samples](../benchmarks/prpl_task/taskfile_bench.json).
The comparison uses a stripped PRPL binary and the installed Go Task v3.42.1 binary on Linux x86-64.
Each runner uses a separate directory. Both concurrent fixtures group output to keep worker lines intact. Both must list the same three tasks and produce all 16 worker messages.
The cache test requires 50 initial outputs and no repeated work on a hit.
Changing one file must rerun just its task. The next invocation must hit the cache again.
Memory shows peak RSS from `/usr/bin/time -v`. It does not sum concurrent child processes.
These measurements depend on machine load.

Run `python3 -B benchmarks/prpl_task/run_bench.py` with the candidate in `target/bin/prpl-task` and Go Task on PATH.

## 5. Release checks

Run `prpl-task release-doctor` to check host tools, the desktop session, rootless Docker and its prepared images.
Run `prpl-task graph-index` to index the whole codebase into `target/qualification/prpl-hypergraph.sqlite`.
Run `prpl-task graph-gates` to inspect unified lint, complexity, security, formal and mutation batch reports.
This check does not compile code. The complete run includes this check and both Rust mutation engines.
Run it from clean main.

```bash
prpl-task verify-all
```

After the preflight build, use `prpl-task release-plan` to preview the schedule.
PRPL selects ready jobs. Jobs on one line can run together under the current resource limits.
The preview shows rehearsal steps, distribution jobs and live publication order. It does not publish.

Inspect the last local run from the project root.

```bash
prpl-task release-status
```

Read each stage name, elapsed time and exit code. An open stage has no recorded finish.
Set `PRPL_RELEASE_EVIDENCE` and `PRPL_TASK_REPORT` to inspect a specific run and its trace.
In `checks.jsonl`, `elapsed_ns` measures this run and `seconds` records the original completed check when available.
The `resources` fields show CPU milliseconds and Linux block input and output counts.
These include the check process and children it waited for.
A cache hit reports its own cost. The counters exclude work by separate services such as the Docker daemon.
They cannot tell you how many bytes reached a specific drive.

A status report cannot authorize publication. The release verifier checks the signed local evidence, source revision, policy and package bytes.

A successful rehearsal records the exact candidate. Keep every check and measure testing separately.
Only publish after approval for the release and temporary Pages worktree.

```bash
PRPL_ALLOW_PAGES_WORKTREE=1 prpl-task release-publish --sla 120
```

The release supervisor stops late work and reserves time for cleanup within the 120-second limit.
