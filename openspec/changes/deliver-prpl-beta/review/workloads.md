# Program and tool measurements

[Benchmark method and executable hashes](benchmarks.md) · [Verification ledger](verification.md) · [Beta protocol](beta-benchmark.md)

## Full GiB streaming comparison

I repeated the [aggregate comparison](benchmarks.md#reproduction) with `--size-mb 1024` and input file `gib`.
The generator produced 1,073,741,839 bytes across 3,890,369 rows.
SHA-256 was `e0f7573ac7903e4e7c6404b7cf8c44ddbee1e4f54e997cb77e3ea326014f6ec4`.

Each run returned **77,807 matches and 34,235,025 total latency**. All six commands exited zero.
I timed three paired runs after hashing the file. I reversed the order for the middle pair.
External wall time includes launching GNU time. Peak RSS uses its `%M` value.
These measurements used a busy shared host without a container cap or a distributed worker.

| Tool | Wall time in seconds | Median | Peak RSS samples in KiB |
| --- | --- | ---: | --- |
| PRPL fixed-schema scanner | 4.673, 5.764, 9.168 | 5.764 | 1,060, 1,056, 1,024 |
| jq 1.7 streaming reduction | 21.094, 23.341, 17.173 | 21.094 | 3,264, 3,264, 3,276 |

The compiled scan showed a substantial advantage on this task, with nearly twofold variation between its fastest and slowest runs.
Do not transfer that ratio to arbitrary filters. The [general query tool](benchmarks.md#measurements) lost both timed filter comparisons.

## Program matrix

Each row shows the median wall time in milliseconds over five measured rounds after one warm-up.
I used the verified release CLI in an isolated copy with populated caches.
Each round rotated the first command between `check`, `run --vm` and `run`.
I passed `--level N` where listed. Pattern projects used their manifests.
Each cell includes process startup and captured output. All commands exited zero.
I compared VM and native stdout bytes on every round. All 282 pairs matched.

Small examples largely measure tool overhead. Host execution of a GPU example does not time the device.

| Source | Level | Check ms | VM ms | Native run ms |
| --- | --- | ---: | ---: | ---: |
| [01_hello](../../../../examples/01_hello.prpl) | 1 | 4.010 | 4.956 | 4.919 |
| [02_types_strings_slices](../../../../examples/02_types_strings_slices.prpl) | 2 | 4.442 | 4.723 | 5.376 |
| [02b_custom_types](../../../../examples/02b_custom_types.prpl) | 2 | 4.203 | 5.050 | 5.433 |
| [03_errors_enum_is](../../../../examples/03_errors_enum_is.prpl) | 1 | 5.566 | 5.087 | 6.884 |
| [04_validation_as](../../../../examples/04_validation_as.prpl) | 1 | 4.862 | 5.738 | 6.122 |
| [05_mem_limit](../../../../examples/05_mem_limit.prpl) | 2 | 4.633 | 5.508 | 5.927 |
| [07_ring_and_board](../../../../examples/07_ring_and_board.prpl) | 2 | 4.572 | 4.746 | 5.734 |
| [08_cap_concurrency](../../../../examples/08_cap_concurrency.prpl) | 2 | 4.087 | 4.635 | 4.932 |
| [09_defer_cleanup](../../../../examples/09_defer_cleanup.prpl) | 2 | 3.755 | 4.475 | 4.756 |
| [10_streams_and_pipelines](../../../../examples/10_streams_and_pipelines.prpl) | 2 | 4.171 | 4.149 | 5.905 |
| [11_physical_units](../../../../examples/11_physical_units.prpl) | 2 | 4.176 | 4.319 | 5.251 |
| [12_prove_smt](../../../../examples/12_prove_smt.prpl) | 2 | 3.976 | 4.322 | 4.347 |
| [13_gpu_kernel](../../../../examples/13_gpu_kernel.prpl) | 3 | 4.325 | 4.314 | 5.206 |
| [14_distributed_stage_checkpoint](../../../../examples/14_distributed_stage_checkpoint.prpl) | 3 | 4.419 | 4.036 | 5.316 |
| [15_otel_observability](../../../../examples/15_otel_observability.prpl) | 1 | 4.814 | 4.650 | 5.225 |
| [16_wasm_target](../../../../examples/16_wasm_target.prpl) | 1 | 4.721 | 4.498 | 4.526 |
| [17_embedded_no_std](../../../../examples/17_embedded_no_std.prpl) | 1 | 4.481 | 3.937 | 5.132 |
| [19_jq_streaming_json](../../../../examples/19_jq_streaming_json.prpl) | 2 | 3.797 | 4.043 | 5.363 |
| [22_pattern_factory](../../../../examples/22_pattern_factory.prpl) | 1 | 4.456 | 4.521 | 5.311 |
| [23_pattern_strategy](../../../../examples/23_pattern_strategy.prpl) | 1 | 4.701 | 4.561 | 5.191 |
| [24_pattern_command](../../../../examples/24_pattern_command.prpl) | 1 | 4.804 | 4.563 | 5.349 |
| [25_pattern_pipeline_builder](../../../../examples/25_pattern_pipeline_builder.prpl) | 2 | 4.143 | 4.499 | 5.363 |
| [26_pattern_decorator](../../../../examples/26_pattern_decorator.prpl) | 2 | 4.077 | 4.149 | 5.168 |
| [27_gpu_multi_kernel](../../../../examples/27_gpu_multi_kernel.prpl) | 3 | 4.164 | 4.195 | 5.510 |
| [01_factory_method](../../../../examples/patterns/01_factory_method/main.prpl) | package | 4.033 | 4.857 | 5.534 |
| [02_abstract_factory](../../../../examples/patterns/02_abstract_factory/main.prpl) | package | 4.412 | 4.860 | 6.513 |
| [03_builder](../../../../examples/patterns/03_builder/main.prpl) | package | 5.053 | 5.204 | 7.131 |
| [04_prototype](../../../../examples/patterns/04_prototype/main.prpl) | package | 4.417 | 4.517 | 6.272 |
| [05_singleton](../../../../examples/patterns/05_singleton/main.prpl) | package | 5.115 | 5.102 | 6.173 |
| [06_adapter](../../../../examples/patterns/06_adapter/main.prpl) | package | 4.143 | 4.559 | 5.574 |
| [07_bridge](../../../../examples/patterns/07_bridge/main.prpl) | package | 4.634 | 5.038 | 5.499 |
| [08_composite](../../../../examples/patterns/08_composite/main.prpl) | package | 4.752 | 5.706 | 6.080 |
| [09_decorator](../../../../examples/patterns/09_decorator/main.prpl) | package | 4.391 | 5.161 | 5.425 |
| [10_facade](../../../../examples/patterns/10_facade/main.prpl) | package | 4.645 | 5.467 | 6.632 |
| [11_flyweight](../../../../examples/patterns/11_flyweight/main.prpl) | package | 4.855 | 5.285 | 5.918 |
| [12_proxy](../../../../examples/patterns/12_proxy/main.prpl) | package | 4.840 | 4.983 | 6.027 |
| [13_chain_of_responsibility](../../../../examples/patterns/13_chain_of_responsibility/main.prpl) | package | 5.309 | 5.567 | 6.553 |
| [14_command](../../../../examples/patterns/14_command/main.prpl) | package | 3.679 | 4.586 | 5.472 |
| [15_interpreter](../../../../examples/patterns/15_interpreter/main.prpl) | package | 4.276 | 5.255 | 5.857 |
| [16_iterator](../../../../examples/patterns/16_iterator/main.prpl) | package | 5.066 | 5.898 | 5.959 |
| [17_mediator](../../../../examples/patterns/17_mediator/main.prpl) | package | 6.530 | 6.125 | 7.582 |
| [18_memento](../../../../examples/patterns/18_memento/main.prpl) | package | 5.192 | 5.637 | 7.906 |
| [19_observer](../../../../examples/patterns/19_observer/main.prpl) | package | 5.401 | 5.928 | 7.048 |
| [20_state](../../../../examples/patterns/20_state/main.prpl) | package | 5.829 | 6.942 | 7.754 |
| [21_strategy](../../../../examples/patterns/21_strategy/main.prpl) | package | 8.460 | 7.725 | 9.014 |
| [22_template_method](../../../../examples/patterns/22_template_method/main.prpl) | package | 7.725 | 8.516 | 8.907 |
| [23_visitor](../../../../examples/patterns/23_visitor/main.prpl) | package | 7.157 | 6.976 | 7.957 |

## Other tool paths

The following medians use seven fresh launches after one warm-up, with stdout and stderr captured.
These measurements overlapped local checks. Use them for orientation only.
The starter paths use `hello/main.prpl` or `hello/main_test.prpl`. Package checks use the payments workspace.
The [first table](benchmarks.md#editing-loop) covers the common editing commands under a different host load.

| Operation | Median ms | Scope |
| --- | ---: | --- |
| init | 10.718 | Fresh project directory per run |
| help / about | 9.854 / 9.844 | CLI startup and response |
| learn basics / completions bash | 12.592 / 12.099 | Text generation |
| REPL | 9.790 | Immediate quit |
| LSP / DAP | 11.910 / 12.433 | Framed initialize and shutdown or disconnect |
| fmt --check / fix | 11.585 / 12.662 | Canonical starter, no edit needed |
| ast --json / shake | 22.661 / 20.999 | Small function |
| sec / spell --check | 11.768 / 14.265 | Clean starter |
| profile | 9.678 | CLI wall time including profiled program |
| test --coverage / mutate | 8.997 / 10.917 | Zero production coverage and zero mutants |
| sig / version --json | 9.950 / 12.295 | Starter package |
| lock --frozen --offline / audit --strict | 11.643 / 17.244 | Local workspace |
| doc --check / doc --readme --check | 15.041 / 22.444 | Temporary tree with matching generated copies |
| resume | 11.453 | Missing-file diagnostic, exit 3 |

The [README mismatch](verification.md#what-green-checks-missed) remained in the real checkout.
No successful publication was attempted. Measure that workflow against a disposable local index during alpha qualification.

## Compiler and runtime

The existing [Criterion workload](../../../../crates/prpl-backend-llvm/benches/tier2_simd_bench.rs) sums 20,000 transformed integers.
Its quick run reported a central estimate of 4.3775 ms for the in-process VM.
The LLVM executable took 590.34 microseconds including process launch.
The benchmark verifies matching output. It does not isolate vectorization from optimization or execution mode.

The release C runtime test reported 0.51 ns per span with tracing off and 11.12 ns on the hot path.
These are single harness observations. Test exporter saturation and dropped spans before estimating application overhead.
See [target builds](release.md#delivery-and-debugging) for ARM, Windows and the failed macOS command.
