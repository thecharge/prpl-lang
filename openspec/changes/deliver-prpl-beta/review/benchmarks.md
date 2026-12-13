# Tool measurements and comparison notes

[Decision and priorities](beta-readiness.md) · 13 December 2026 · Local alpha.1 · Linux x86-64

**The specialized PRPL scan was fast. The packaged query interpreter took much longer on a compound filter.**
Publish both. They answer different questions about the language and its applications.

## Measurements

I measured end-to-end wall time in milliseconds. Each cell reports the median of seven warm process launches.
Smaller values are faster. Comparisons apply within each row only.

| Workload | PRPL ms | Peer ms | Result checked |
| --- | ---: | ---: | --- |
| Search this repository’s crates for a literal | 24.024 | rg 10.313 | Same 37 sorted file counts |
| Count lines containing checkout | 8.427 | rg 5.123 | 24,315 |
| Count lines matching a numeric regex | 247.294 | rg 9.114 | 24,313 |
| Extract nested host names | 462.871 | jq 398.439 | Same 773,215 output bytes by digest |
| Select errors above 500 ms and emit service | 4,865.325 | jq 418.956 | Same 12,160 output bytes by digest |
| Compiled typed scanner versus streaming jq reduction | 146.635 | jq 517.507 | 2,431 matches and latency sum 1,069,585 |

The first five rows use the installed standalone tools.
The last row compiles a fixed query with a known schema. It validates aggregate values, allowing different output formats.
It processes about 218 MiB/s here. The interpreter processes about 6.6 MiB/s on the different compound filter.
Those rates cannot establish a general language speedup.

The most promising profiling targets are regex execution and compound query evaluation.
Measure filter parsing frequency, allocations per row, field lookups and emitted bytes before selecting optimizations.
Keep a correctness corpus beside each speed test.

## Editing loop

| Command | Median ms | Range ms |
| --- | ---: | ---: |
| `prpl check hello/main.prpl` | 6.488 | 5.923–6.648 |
| `prpl run --vm hello/main.prpl` | 6.850 | 6.263–7.711 |
| `prpl build hello/main.prpl -o hello_bin` | 6.962 | 6.020–8.157 |
| `prpl run hello/main.prpl` | 6.763 | 6.432–7.389 |
| `prpl test hello/main_test.prpl` | 7.582 | 6.752–8.177 |
| `prpl test --vm docs/books_doc_test.prpl` | 7.377 | 6.639–7.623 |
| `prpl test docs/books_doc_test.prpl` | 23.606 | 21.523–26.496 |
| `prpl prove examples/12_prove_smt.prpl` | 31.403 | 28.520–33.643 |

These were unchanged inputs with populated caches. Timings include process startup and captured output.
A cached build measures repeated invocation. Report clean compilation, one-line rebuild and dependency invalidation separately in future comparisons.

## Reproduction

The machine used an AMD Ryzen 7 PRO 8840HS with 16 logical CPUs, Linux 6.17.0-1033-oem and Zig 0.14.0.
I used local alpha archives, system ripgrep 14.1.0 and jq 1.7.
Both PRPL tools were static ELF executables. The compiler and peer tools were dynamically linked.

Run from the [reviewed revision](beta-readiness.md) with the verified executables on PATH and a writable scratch directory in `$D`.
The local `dist/` archives are outside the tracked source tree.
Use the [generator](../../../../benchmarks/jq_1gb/gen_1gb.py) and [scanner](../../../../benchmarks/jq_1gb/prpl_jq.prpl).
The generator repeats a 100-row cycle. The repository search supplies a second, non-generated workload.

```bash
export LC_ALL=C
python3 benchmarks/jq_1gb/gen_1gb.py --out "$D/log" --size-mb 32
cp -r benchmarks/jq_1gb "$D/"
prpl-grep -F -c -- 'Diagnostic::error' crates
/usr/bin/rg -F -c -- 'Diagnostic::error' crates
cd "$D"
prpl build --level 3 jq_1gb/prpl_jq.prpl -o scan
prpl-grep -F -c checkout log
/usr/bin/rg -F -c checkout log
prpl-grep -c 'latency_ms":[5-6][0-9][0-9]' log
/usr/bin/rg -c 'latency_ms":[5-6][0-9][0-9]' log
prpl-jq -r '.meta.host' log
/usr/bin/jq -r '.meta.host' log
prpl-jq -r 'select(.level == "error" and .latency_ms > 500) | .service' log
/usr/bin/jq -r 'select(.level == "error" and .latency_ms > 500) | .service' log
./scan log
/usr/bin/jq -n 'reduce inputs as $e ([0,0]; if ($e.level == "error" and $e.service == "checkout" and $e.latency_ms > 250) then [.[0]+1,.[1]+$e.latency_ms] else . end)' log
```

The file contained 33,554,695 bytes and 121,575 lines.
I used Python subprocess launches and `perf_counter_ns` around each process. I required exit zero for timed commands.
For file filters, I compared SHA-256 output digests on the untimed first pass.
I alternated tool order for seven timed passes with stdout directed to `/dev/null`.
For repository search I captured each output and compared sorted lines outside the timer.
For aggregates and CLI commands I ran each tool in a separate block after one warm-up.
I captured output and checked both aggregate values after each run.

This was a shared host without CPU pinning, cache eviction or a container limit.
See the [full GiB follow-up](workloads.md) for RSS. GH Archive remains historical. See the [new distributed run](ingestion.md#distributed-execution-and-missing-work) for TCP evidence.
The small timing differences deserve replication. Preserve the slower runs.

### Raw comparison samples in milliseconds

| Workload | PRPL | Peer |
| --- | --- | --- |
| Repository | 24.128, 25.031, 22.802, 23.947, 24.776, 23.298, 24.024 | 10.504, 10.313, 9.764, 10.940, 9.929, 11.517, 9.869 |
| Literal | 9.719, 8.427, 8.541, 7.957, 8.611, 8.256, 8.268 | 5.034, 5.123, 4.992, 4.871, 5.958, 7.601, 5.753 |
| Regex | 225.645, 258.201, 249.215, 247.294, 280.057, 236.795, 239.414 | 8.138, 8.947, 9.114, 8.753, 9.201, 9.424, 9.201 |
| Host | 463.691, 505.837, 463.894, 443.838, 460.512, 430.829, 462.871 | 409.169, 407.103, 376.514, 398.439, 388.513, 370.545, 422.979 |
| Compound | 5165.457, 4781.655, 4670.063, 4825.447, 4865.325, 4902.030, 4986.390 | 393.433, 415.617, 418.898, 436.049, 440.271, 447.118, 418.956 |
| Aggregate | 141.008, 168.165, 144.647, 138.600, 154.412, 149.619, 146.635 | 517.507, 612.683, 580.132, 518.837, 459.633, 418.208, 442.028 |

### SHA-256 identities

```text
6ca4bed3babc63afed475e08db76e208144fd667511233f5c7024c4c9aa98db4  log
567848b2022624b54ceb2737ab83a1a0c81b5aaa0cde60b25c5c2ece5d2de05e  prpl
9e76cbe49da239c829d18dfc4cd36e58ee5815e7ea519a3fb58fb367924e1a4a  prpl-grep
d308c49cb3cecd2d34315d09eee945213abcf19e36a637f367edf72cfdf10948  prpl-jq
5eb7278dc24cd594050384869fba5400a7fede1081a754ce942f07349770f3d1  scan
be2fbcdd985161603bfa268c7647eec670b9e94374f0e972da708d7de670a8fb  /usr/bin/rg
db2438d431415bf932146d36a202e89a1d34650b383dfa86bd5a9e7189dfcdd5  /usr/bin/jq
```

## Compatibility

The [grep suite](../../../../benchmarks/grep_rg/test_parity.sh) reported 54 passes.
The [jq suite](../../../../benchmarks/jq_1gb/test_parity.sh) reported 40 passes.
These include selected cases and tool-specific checks. Extra stdin probes used `-c` with a trailing newline.

| Input | Query | prpl-jq | jq 1.7 |
| --- | --- | --- | --- |
| `{"x":3}` | `.x` | 3, exit 0 | 3, exit 0 |
| `{"x":3}` | `.x + 1` | null, exit 0 | 4, exit 0 |
| `{"x":"a"}` | `.missing // "n/a"` | null, exit 0 | "n/a", exit 0 |
| `{"x":false}` | `.x // 5` | null, exit 0 | 5, exit 0 |
| `{"x":` | `.x` | No output, exit 0 | Parse error, exit 5 |

The [query tool](../../../../examples/prpl_jq/main.prpl#L620) explicitly skips decode failures in several paths.
Recommend strict defaults, an explicit lossy mode with counts, and clear rejection of unsupported grammar.
Add mixed valid and invalid records, empty input, multiline JSON, Unicode and intermediate errors.
Check stderr and status alongside output. A successful empty result can hide a broken pipeline.

## Publication

- Separate the [typed scan](../../../../benchmarks/jq_1gb/run_benchmark.sh) from the general filter executable in every title and chart.
- Lead with equivalent streaming tasks. The [jq manual](https://jqlang.org/manual/v1.7/) explains why slurping changes storage requirements.
- Keep the historical [1 GiB report](../../../../benchmarks/jq_1gb/results/benchmark_report.json) dated. It includes a successful jq NDJSON run.
- Distinguish host, constrained container, distributed, extrapolated and measured rows. Label MiB consistently and give the exact byte limit.
- The [grep runner](../../../../benchmarks/grep_rg/run_benchmark.sh#L211) hardcodes 22,000 ms for a Rust release build. Exclude that value from measured rankings.
- The [comparison guide](../../../../docs/guides/language-comparison.md) says 165 KiB. The [saved report](../../../../benchmarks/grep_rg/grep_report.json) records 268,696 bytes.
- The tested grep executable measured 269,000 bytes. The query tool measured 291,192 bytes. Compute displayed sizes from the identified artifact.
- Record mmap policy and parallelism. The [ripgrep author’s comparison](https://burntsushi.net/ripgrep/) illustrates how search strategy affects measurements.

A useful portal addition would let readers select a workload, inspect the command and download samples.
Show output agreement first. Hide rankings when the compared results differ.
