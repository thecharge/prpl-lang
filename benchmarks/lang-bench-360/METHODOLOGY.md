# Language comparison method

## Repeating the comparison

Use the release compiler and the digest from the two independent builds.
Run this from the repository root.

```bash
export PRPL_BIN=/absolute/path/to/release/prpl
export PRPL_COMPILER_SHA256=... # Digest from the matching pair
./lang-bench-360/reproduce.sh
```

The script reuses the local Docker image and builds it only when missing.
Set `BENCH_IMAGE_TAG` to an existing image ID to reuse the recorded toolchains.
Set `LANG_BENCH_NO_CACHE=1` to rebuild and measure all 84 variants.
Otherwise each language can reuse its previous results when its compiler, image, hardware and source files match.
The harness checks a digest of the cached rows before reuse. Missing or altered records need fresh measurements.
Changes to the roster, harness, shared package, dataset or reference answers need new measurements for all languages.
The release binary and input sources mount read-only.
The test container runs offline and uses memory-backed storage for fixtures, binaries and caches.
The host stages the report in `/dev/shm` unless `TMPDIR` overrides that path.
Only the finished report goes into the benchmark directory.

The harness checks the compiler digest inside Docker and on the host.
It compares the version with `Cargo.toml` and reads the [roster](https://github.com/thecharge/prpl-lang/blob/v1.0.0-alpha.8.8/.agents/skills/lang-bench-360/languages.toml).
[Raw results](results.json) record the Docker image ID, compiler digest, toolchain versions, dataset digest, hardware and kernel.
The [tables](RESULTS_TABLE.md) and [report](VISUALIZATIONS/report.html) come from that file.

## What runs

The image supplies GCC, Rust, Zig, C3, Odin and Blood.
The host supplies PRPL.
Every measured language has a baseline build and an optimized build.
See [build recipes](https://github.com/thecharge/prpl-lang/blob/v1.0.0-alpha.8.8/lang-bench-360/harness/bench_runner.py) for exact flags.
Some pairs use the same source with different compiler flags.
PRPL uses default settings for the baseline and LLVM with AVX-512 and tree memory for optimized code.

The harness requires all seven languages, all six workloads and both phases.
It refuses incomplete runs and unavailable compilers.
A successful comparison contains 84 verified rows with 1,120 timed invocations.

## Verification

The [Python models](https://github.com/thecharge/prpl-lang/blob/v1.0.0-alpha.8.8/lang-bench-360/harness/reference.py) determine the expected output independently of each timed executable.
Each build must pass every input for its workload before any timing starts.
The RSS run checks the full output again.
The raw file stores the expected outputs and tested arguments.

| Workload | Test cases and timed input |
|---|---|
| W1 ingest | Read 7, 10,000 and 4,200,000 NDJSON rows. The timed file is 605.21 MiB. Check counts, latency, bytes and digest. |
| W2 signal | Process 1, 100,000 and 2,000,000 events. Compare transitions, alerts, suppression and filtered state across 16 sensors. |
| W3 ledger | Process 1, 100,000 and 1,000,000 requests. Check accepted and rejected counts, supply and chain digest. |
| W4 concurrent | Run eight workers with 500,000 operations each. Check totals, reads, writes and hits. |
| W5 edge | Hash one byte and a fixed 32-byte payload. Check the exact JSON response. |
| W6 radix | Sort 1, 65,535, 65,536, 65,537, 100,000 and 1,000,000 pixel values. Compare order, extrema, middle element and checksum against Python sorting. |

The last input in each row is timed.
W1 uses a fixed schema and field order. The test covers generated records only.
The W1 verification run records PRPL's worker limit, allowance, active count and worker IDs for both modes.
The optimized parser checks the delimiter after ten timestamp digits and scans other widths when needed.
W3 separately requires a successful PRPL proof for two transfer helpers.
The proof covers balances and total supply under the stated preconditions. It excludes the transaction loop.

W4 has different sharing models.
Each PRPL worker updates 512 private keys. Other implementations share tables and pay contention costs.
Equal counters cannot establish equivalent work. W4 timings carry no comparative ranking.
PRPL samples one operation per 64 iterations, sorts 7,812 samples per worker and prints the maximum worker p99.
Each worker sorts its own samples. Before timing each PRPL build, the harness checks the runtime trace
for an eight-worker pool and eight distinct worker starts. The timing runs omit tracing.
Alpha.8.5 reported a peak in its baseline and an average in its optimized version as p99.
These earlier W4 results cannot establish a change in latency for the current workload.
Some executables report zero. The harness omits latency from output equality and publishes no cross-language tail comparison.

## Timing

The container pins Hyperfine and its children to logical CPUs 0 through 7.
Hyperfine runs without a shell. W5 warms up five times and measures 30 launches.
Other workloads warm up twice and run ten times.
Results include raw wall times, median, nearest-rank p95 and sample variance.
The timing series uses warm file caches. Startup includes process launch.
CPU pinning does not reserve the cores. Other processes on the host can affect timings.
Use a quiet host for fine comparisons. Small differences can fall within run variation.

GNU time reports peak resident memory during a separate pinned invocation.
Resident pages from mapped files count toward RSS. Buffered filesystem cache can remain outside process RSS.
The harness strips a copy and compresses it with `zstd -19`.
First and repeat build times measure the same command twice without source edits.
Tools may reuse intermediate products. Those timings describe this build order.

## Interpreting the charts

Speed scores normalize optimized median times to each comparable workload's fastest time.
The scorecard weights resident memory by 15% for W1, 30% for W5 and 10% for W6.
W5 assigns another 25% to stripped size. Other weight goes to speed.
Editorial ratings describe assurance, ergonomics and readiness.
Source token counts come from all six workload directories (`workloads/*/<lang>/`).
Every language uses the same `round(chars / 4)` BPE estimator and lexical code-token counter.
Results are stored under `measured_tokens` in `results.json`.
The [original effort estimates](https://github.com/thecharge/prpl-lang/blob/v1.0.0-alpha.8.8/lang-bench-360/harness/historical_estimates.json) stay alongside `measured_tokens` for historical continuity.
