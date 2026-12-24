# Release review and open findings

The [implementation record](implementation.md) covers the first local alpha.8 changes. Release qualification remains open.
The baseline is tag `v1.0.0-alpha.7` at `058595f`.
The Linux archive matched its local SHA256SUMS entry.
Its extracted CLI matched the distribution receipt with SHA-256 `792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544`.
This review ran locally on 22 December 2026 on a Ryzen 7 PRO 8840HS.
See [language and lesson evidence](evidence.md) for more probes.
See [the integrated projects](projects.md) for the finance baseline, dataset checks, gateway findings and passive UART discovery.
The host later exposed a CP2102N bridge. A [ROM query](projects.md#44-esp32-c61-and-the-embedded-library) confirmed an ESP32-C61 and 8 MB flash. The owner confirmed v2.0 on the PCB and ESP32-C61-WROOM-1 on the module. The approved [PRPL console boot](c61.md) confirmed 2 MiB of PSRAM. External sensors and physical LED and button results remain open.

## Beta accounting

The [beta register](../deliver-prpl-beta/tasks.md) has 549 checked tasks and 241 open tasks.
The eight numbered phases account for 80 open items. Earlier increments and other workloads account for 161.
An earlier implementation can change the diagnosis. Only candidate evidence closes the corresponding acceptance case.
Keep the [original acceptance suite](../deliver-prpl-beta/review/acceptance-suite.md) intact.

| Beta items | Alpha.8 work | Separate beta evidence |
| --- | --- | --- |
| 1.1–1.17, A5-232 | Recheck type boundaries, private exports, catalog parity, bits, imports and units | Whole language differential suite |
| 2.1–2.14, A5-196–197 | Allocation accounting, pressure, cap, ingestion, trace export, Arrow | Multi-node loss and durable resume |
| 3.1–3.15 | Check proof labels, mutation baselines, tiers, locks and source faults | Full workspace, governance and publishing review |
| 4.1–4.8, A5-270–273 | HTTP/1.1, TLS reuse, concurrent failover and deadlines | Complete database and protocol matrix |
| 5.1–5.11 | Four host packages, installation, vectorization, regex and build measurements | Signed registry, full DAP and incremental rebuild acceptance |
| 6.1–6.5, A5-474, A5-481–483 | Browser lessons, mobile IDE, lab, navigation and learning paths | Independent nine-step settlement journey |
| 7.1–7.8 | Board images, GPU execution and separate physical receipts | Remaining physical studies, learner and model acceptance |
| 8.1–8.4 | Reuse paired measurement methods and candidate identity | All 65 cases on one beta candidate and beta publication |
| A5-277–283, A5-437–442, A5-479–480 | ETL, WASM and vector performance with unchanged correctness conditions | Full durability, 1M comparisons, Redis and suite order |
| A5-443–468, A5-476–478 | Typed routes, HTTP admission, flow control, metrics and lifecycle | HTTP/2, full WebSocket and WinterTC conformance |

See the [item-by-item crosswalk](beta.md) for all 241 open IDs. The full beta register remains authoritative for beta.

## What was measured

### HTTP

Used the build flags from [the gateway runner](../../../benchmarks/gateway/run.sh).
Ran [measure.mjs](../../../benchmarks/gateway/measure.mjs) without the save option in separate directories.
Each trial used 5,000 loopback requests and 50 clients. Default rates were 10,117, 10,791 and 11,252 requests per second.
Worker trials used `PRPL_THREADS` in ascending and descending order.

| Workers | First rate | Second rate |
| --- | ---: | ---: |
| 1 | 12,615 | 12,399 |
| 4 | 10,585 | 11,598 |
| 8 | 10,574 | 11,570 |
| 16 | 10,812 | 10,777 |

[Read admission](../../../crates/prpl-backend-c11/c_src/http_routes.c) matches literal characters and single-segment wildcards.
The [gateway](../../../examples/gateway/server.prpl) passes `GET /items/:int` unchanged into generated C.
Numeric paths miss that rule and select the writer lock in [http_pool.c](../../../crates/prpl-backend-c11/c_src/http_pool.c).
Measure the lock wait before attributing the throughput difference to this cause.
The test stops the primary before twelve sequential requests. The concurrent run follows recovery.
[The chart](../../../scripts/gauntlet_lab.py) substitutes normal throughput for missing outage throughput. Remove that substitution.
The [router comparison](../../../benchmarks/router/compare.mjs) stopped on Go shutdown. The shared harness expected a normal exit and observed SIGTERM.
No current comparative router ranking follows from that run.

### Memory and throughput

The [ETL runner](../../../benchmarks/etl_1brc/run.sh) passed its 100K VM comparison and sanitized 10M checksum.
The optimized 10M run took 11.97 seconds with 21,176 KiB sampled peak RSS.
A separate paired check compiled each tag's example with its packaged CLI and GCC `-O3`.
Both used identical generated inputs and the same output SHA-256 `a4438684c4d0c405cb9190618d4b547c29e9be66dead5a0027003f4ebffd030a`.

| Run order | Wall seconds | Maximum RSS in KiB |
| --- | ---: | ---: |
| Alpha.5 | 12.46 | 12,300 |
| Alpha.7 | 12.01 | 21,744 |
| Alpha.7 | 12.20 | 21,792 |
| Alpha.5 | 12.29 | 12,468 |

`nm --print-size --size-sort --radix=d` showed 394,912 versus 1,579,648 bytes for `g_prpl_rx_cache` per thread.
Eight lanes imply 9,477,888 extra reserved bytes. Test this hypothesis by changing only [cache storage](../../../crates/prpl-backend-c11/c_src/std_grep_exec.c).
[VM profiling](../../../crates/prpl-cli/src/commands_pkg_ops.rs) rounds peaks to 65,536 bytes and simulates slot counts.
Both the design demo and memory example showed one live slot. Actual allocation counters need independent checks.
The [edge runner](../../../benchmarks/wasm_edge/compare.mjs) matched 100 consecutive 1 MiB results including sanitized C11.
Native peaked at 10,196 KiB and VM at 45,776 KiB. The browser interpreter module stayed at 241 pages from request ten.
The runner loaded that module under Node. Its digest matched the local site module.
The [historical vector scoreboard](../../../benchmarks/vector_db/results/dbpedia-100k/scaled/scoreboard.json) shows 51.27 seconds including indexing and 99.214% recall at ef 64.
This review did not rerun DBpedia.

### Platform probes

Run the following from the root with the extracted compiler on PATH. Use a fresh output directory for each run.

```bash
prpl build --target macos-aarch64 examples/01_hello.prpl -o out/hello
prpl build --target windows-x86_64 examples/01_hello.prpl -o out/hello.exe
prpl build --profile embedded --mcu ch32v003 examples/17_embedded_no_std.prpl -o out/sensor.o
size out/sensor.o
readelf -Ws out/sensor.o
prpl build --level 3 --backend gpu --gpu-format ptx examples/13_gpu_kernel.prpl -o out/saxpy.ptx
head -3 out/saxpy.ptx
prpl test --vm examples/bpe_tokenizer/core/bpe_test.prpl
```

| Probe | Result and limit |
| --- | --- |
| Linux x86-64 and Arm64 | Both produced static ELF programs. Only x86-64 ran here and printed Hello, PRPL! |
| macOS Arm64 | Compilation failed on `O_NOFOLLOW` and left an empty file. |
| Windows x86-64 | Compilation failed on `FILETIME` and `GetSystemTimeAsFileTime`. |
| Seven MCU presets | Each emitted a relocatable object with unresolved references. No board image ran. |
| CH32V003 | The object reports 6,540 B of BSS against [2,048 B of RAM](../../../boards/ch32v003_evt.toml). Output alone reserves 4,096 B. Confirm final placement after linking. |
| SIMD | AVX2 and AVX-512 deterministic sums matched VM output. NEON emitted an Arm64 ELF. Instruction use and speed remain open. |
| GPU | VM SAXPY returned 12, 24, 36 and 48. PTX, SPIR-V and WGSL emitted. HIP was rejected. |
| PTX | CLI announced 8.0. The emitted header declared 7.0 and sm_52. The backend facade also names sm_80. |
| Devices | Host exposed AMD render and KFD nodes. No HIP tools, NVIDIA devices or USB serial boards appeared in the checks. |
| Python | Two existing PyO3 tests passed with the local debug library. JSON round trips cannot establish shared buffer ownership. |
| BPE | Native passed both core tests. VM accepted training and rejected filesystem access from the unit test with E043. |
| Design system | Two native tests and four proof claims passed. The lab displays Web CSS as text. Both compositor labels call the same function. |

The old [BPE receipt](../../../benchmarks/bpe_tokenizer_receipt.json) covers a 2,048-token model with 1,792 merges.
The [benchmark](../../../examples/bpe_tokenizer/bench_bpe.py) compares the full corpus with Hugging Face and reports a separate 108-example sample.
The [binding](../../../examples/bpe_tokenizer/python/prpl_bpe.py) uses a unit separator and C strings. Test embedded separators and NUL explicitly.
Use measured resource limits and compatible model profiles before describing this implementation as production ready.

### Native math and topology

The [builtin catalog](../../../crates/prpl-stdlib/src/builtins.rs) declares `sqrt`.
The [VM](../../../crates/prpl-vm/src/builtins_rt/collections.rs) evaluates it directly.
The [unboxed C emitter](../../../crates/prpl-backend-c11/src/emit_val/unboxed.rs) emits a call to `sqrt`.
The [GPU checker](../../../crates/prpl-check/src/compliance/gpu.rs) accepts names beginning with `math.` in its call filter.
This filter cannot establish which kernels execute. Test resolution, lowering, launch and readback independently.
The [LLVM backend](../../../crates/prpl-backend-llvm/src/lib.rs) already exposes ISA flags and assembly emission for inspection.
The review host reported 16 logical CPUs, eight cores, one socket and one NUMA node through `lscpu`.
This host alone cannot qualify multi-socket placement or independent GPU pairs.

### Independent arithmetic checks

NumPy 1.26.4 agreed with 26 comparisons covering 25 [proposed cases](cases.md).
The checks used relative tolerance 1e-14 and absolute tolerance 1e-15.
They covered 22.7–8, 22.13–14, 22.18, 22.24, 22.37, 22.39, 22.45, 22.47, 22.49 and the quartiles in 23.44.
They also covered 24.2–3, 24.5–6, 24.9–14, 24.16, 24.36 and 25.19. Both endpoint choices were checked for 22.8.
These comparisons check expected numbers only. The PRPL operations, generated artifacts and target results remain open.

### Subsequent implementation

See [embedded follow-up](progress.md) for compiler, fixed memory, packet and console regressions and their verification limits.
