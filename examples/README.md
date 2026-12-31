# PRPL Examples

Run any single file with `prpl run <file>`.
Run package tests with `prpl test <file>`.
Every track below includes a short summary, a local command, and a Browser IDE link.

## Getting Started

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `01_hello.prpl` | Print a greeting with functions and string interpolation. | `prpl run examples/01_hello.prpl` | [Open in IDE](../site/ide/index.html#project=greeting) |
| `02_types_strings_slices.prpl` | Use core types, template strings, slices, and destructuring. | `prpl run examples/02_types_strings_slices.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `02b_custom_types.prpl` | Define custom records, unions, and typed helpers. | `prpl run examples/02b_custom_types.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `03_errors_enum_is.prpl` | Narrow enum variants with `if ... is` and `T or E` errors. | `prpl run examples/03_errors_enum_is.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `04_validation_as.prpl` | Validate incoming data against typed schemas with `as T`. | `prpl run examples/04_validation_as.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `account_types/` | Compose records with spreads, `Omit`, and checked validation rules. | `prpl test examples/account_types/main.prpl` | [Open in IDE](../site/ide/index.html#project=account_types) |
| `09_defer_cleanup.prpl` | Release local resources in deterministic LIFO order with `defer`. | `prpl run examples/09_defer_cleanup.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `11_physical_units.prpl` | Check SI physical units like `float<m/s>` at compile time. | `prpl run examples/11_physical_units.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `12_prove_smt.prpl` | Prove numeric invariants at compile time with vendored Z3. | `prpl prove examples/12_prove_smt.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `25_pattern_pipeline_builder.prpl` | Build immutable server settings and chain a lazy stream pipeline. | `prpl run examples/25_pattern_pipeline_builder.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `26_pattern_decorator.prpl` | Wrap functions with custom retry, tracing, and idempotency decorators. | `prpl run examples/26_pattern_decorator.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |

## CLI & Systems

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `prpl_lsd/` | List directories with native `std/fs` and zero subprocesses. | `prpl test examples/prpl_lsd/main.prpl` | [Open in IDE](../site/ide/index.html#project=prpl_task) |
| `prpl_task/` | Run parallel Taskfile v3 workflows with cached outputs. | `prpl test examples/prpl_task/main.prpl` | [Open in IDE](../site/ide/index.html#project=prpl_task) |
| `prpl_grep/` | Search text fast with SIMD prefiltering and linear-time NFA regex. | `prpl test examples/prpl_grep/cli/main.prpl` | [Open in IDE](../site/ide/index.html#project=prpl_grep) |
| `05_mem_limit.prpl` | Enforce a strict `mem.limit(14<MB>)` arena boundary. | `prpl run examples/05_mem_limit.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `06_memory_backends/` | Configure tree or slab arenas with `spill_policy = "forbid"`. | `prpl run examples/06_memory_backends/main.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `07_ring_and_board.prpl` | Share flat `Ring<T>` queues and MVCC `Board<T>` snapshots. | `prpl run examples/07_ring_and_board.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `levenshtein/` | Compute unboxed Wagner-Fischer edit distance across memory engines. | `prpl test examples/levenshtein/main.prpl` | [Open in IDE](../site/ide/index.html#project=levenshtein) |
| `levenshtein_myers/` | Run bit-parallel Myers64 edit distance with `for ... cap 16`. | `prpl test examples/levenshtein_myers/main.prpl` | [Open in IDE](../site/ide/index.html#project=levenshtein) |
| `hypergraph_flow/` | Pack a typed `std/graph` CSR index and run impact queries. | `prpl test examples/hypergraph_flow/main_test.prpl` | [Open in IDE](../site/ide/index.html#project=hypergraph_flow) |
| `classical_mechanics/` | Solve SI-unit kinematics, energy, and orbital physics in native LLVM. | `prpl test examples/classical_mechanics/mechanics_test.prpl` | [Open in IDE](../site/ide/index.html#project=quadratic_math) |
| `bpe_tokenizer/` | Compile a shared BPE tokenizer library for Python `ctypes` FFI. | `prpl test examples/bpe_tokenizer/lib/lib_test.prpl` | [Open in IDE](../site/ide/index.html#project=examples) |
| `verified_systems_primitives/` | Prove allocation caps, strided views, and signed byte math with Z3. | `prpl test examples/verified_systems_primitives/` | [Open in IDE](../site/ide/index.html#project=examples) |
| `hypergraph_compiler_kernels/` | Run matched stream fusion and CSR graph query compiler kernels. | `prpl test examples/hypergraph_compiler_kernels/` | [Open in IDE](../site/ide/index.html#project=hypergraph_flow) |
| `mobile_ffi/` | Export checked `prpl_view` FFI and mobile safe-area helpers for Android/iOS. | `prpl test examples/mobile_ffi/` | [Open in IDE](../site/ide/index.html#project=examples) |
| `16_wasm_target.prpl` | Compile a standalone PRPL module to `wasm32-wasip1`. | `prpl run examples/16_wasm_target.prpl` | [Open in IDE](../site/ide/index.html#project=wasm_jit) |

## HTTP/APIs & Auth

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `http_api_service/` | Serve typed JSON endpoints with `std/http` and structured logging. | `prpl test examples/http_api_service/main.prpl` | [Open in IDE](../site/ide/index.html#project=http_api_service) |
| `http_ping/` | Route typed `Route<T>` requests across two native loopback workers. | `prpl test examples/http_ping/main.prpl` | [Open in IDE](../site/ide/index.html#project=http_ping) |
| `opencode_server/` | Run an OpenCode HTTP/SSE server with RBAC and AEAD vault. | `prpl test examples/opencode_server/server/server_test.prpl` | [Open in IDE](../site/ide/index.html#project=api_crud_metrics) |
| `web_multi_session/` | Isolate concurrent HTTP tenants in per-session 2 MB arenas. | `prpl test examples/web_multi_session/main.prpl` | [Open in IDE](../site/ide/index.html#project=web_multi_session) |
| `gateway/` | Proxy live HTTP traffic with health checks and primary failover. | `prpl test examples/gateway/main.prpl` | [Open in IDE](../site/ide/index.html#project=gateway) |
| `site_showcase/` | Test CRUD HTTP handlers, quadratic roots, and lazy JSONL totals. | `prpl test examples/site_showcase/api_crud_metrics/api_crud_metrics.prpl` | [Open in IDE](../site/ide/index.html#project=api_crud_metrics) |
| `wasm_edge/` | Execute zero-drift HTTP edge handlers inside the WASM VM. | `prpl test examples/wasm_edge/main.prpl` | [Open in IDE](../site/ide/index.html#project=wasm_edge) |

### Gateway

[Download the gateway](../site/benchmarks/gateway.zip) and extract it into a new directory.
Run `python3 watch.py` to start both upstream services and the proxy.
[Compare lookup latency during an outage with a separate mixed API run](../site/benchmarks.html#gateway-api).

## Data/Streaming

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `10_streams_and_pipelines.prpl` | Transform lazy `yield` generators through `\|>` stream pipelines. | `prpl run examples/10_streams_and_pipelines.prpl` | [Open in IDE](../site/ide/index.html#project=lazy_jsonl_data) |
| `19_jq_streaming_json.prpl` | Filter gigabyte NDJSON streams in a bounded 14 MB arena. | `prpl run examples/19_jq_streaming_json.prpl` | [Open in IDE](../site/ide/index.html#project=jq_streaming) |
| `prpl_jq/` | Query JSON and NDJSON streams with a native `jq` clone. | `prpl test examples/prpl_jq/main.prpl` | [Open in IDE](../site/ide/index.html#project=prpl_jq) |
| `typed_files/` | Round-trip typed records across CSV, PSV, TSV, JSON, and YAML. | `prpl run --vm examples/typed_files/main.prpl` | [Open in IDE](../site/ide/index.html#project=typed_files) |
| `etl_1brc/` | Aggregate ten million temperature rows inside a 16 MiB budget. | `prpl test examples/etl_1brc/main.prpl` | [Open in IDE](../site/ide/index.html#project=etl_1brc) |
| `vector_db/` | Index 100K embeddings with SQ8 HNSW and Qdrant REST parity. | `prpl test examples/vector_db/kernel/lib_test.prpl` | [Open in IDE](../site/ide/index.html#project=vector_db) |
| `x_algorithm/` | Rank one million posts across 22 scoring heads with `cap 8`. | `prpl test examples/x_algorithm/feed_test.prpl` | [Open in IDE](../site/ide/index.html#project=x_algorithm) |
| `x_feed_prpl/` | Stream X's Home feed over 1M posts in 2.1 ms/page and 60 MB RAM. | `prpl test examples/x_feed_prpl/feed_test.prpl` | [Open in IDE](../site/ide/index.html#project=x_algorithm) |
| `finance_ledger/` | Reconcile exact 12-decimal invoices with zero rounding drift. | `prpl test examples/finance_ledger/finance_test.prpl` | [Open in IDE](../site/ide/index.html#project=shop) |
| `taxi_demand/` | Forecast hourly zone pickups from binary time-series data. | `prpl test examples/taxi_demand/main.prpl` | [Open in IDE](../site/ide/index.html#project=station_analysis) |
| `20_python_arrow_interop/` | Validate Arrow and Parquet schemas across Python interop. | `prpl run examples/20_python_arrow_interop/main.prpl` | [Open in IDE](../site/ide/index.html#project=csv_rows) |

### Generated payments

[Download the project](../site/benchmarks/ledger_scale.zip) and unzip it into an empty directory.
Run one million events and check every account against the independent C reference.
[Inspect memory, timing and a simulated posting error](../site/benchmarks.html#ledger-scale).

### Measurements

[Download the two projects](../site/benchmarks/measurements.zip) and run `bash examples/taxi_demand/replay.sh taxi 132 1 worst`.
Check hourly taxi demand forecasts and household electricity peaks locally.
[Compare forecast errors, time and memory](../site/benchmarks.html#taxi-demand).

## GPU

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `13_gpu_kernel.prpl` | Run a pure `@gpu` SAXPY compute kernel across backends. | `prpl run examples/13_gpu_kernel.prpl` | [Open in IDE](../site/ide/index.html#project=gpu_kernels) |
| `27_gpu_multi_kernel.prpl` | Chain multiple `@gpu` kernels with an automatic CPU fallback. | `prpl run examples/27_gpu_multi_kernel.prpl` | [Open in IDE](../site/ide/index.html#project=gpu_kernels) |
| `fireflies_sync/` | Simulate coupled Kuramoto oscillators on a parallel grid. | `prpl run examples/fireflies_sync/main.prpl` | [Open in IDE](../site/ide/index.html#project=fireflies_sync) |
| `mandelbulb/` | Compute a Gray-Scott reaction-diffusion surface in native code. | `prpl run examples/mandelbulb/main.prpl` | [Open in IDE](../site/ide/index.html#project=mandelbulb) |
| `chaos_attractors/` | Integrate Galaxy and Halvorsen chaotic trajectories. | `prpl run examples/chaos_attractors/main.prpl` | [Open in IDE](../site/ide/index.html#project=chaos_attractors) |

## Embedded/MCU & FPGA/HDL

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `17_embedded_no_std.prpl` | Compile bare-metal `no_std` code with a static slab arena. | `prpl run examples/17_embedded_no_std.prpl` | [Open in IDE](../site/ide/index.html#project=esp32c61_neopixel) |
| `embedded_mcu/` | Replay UART sensor telemetry and repair damaged frames offline. | `python3 -B examples/embedded_mcu/telemetry_replay/replay.py` | [Open in IDE](../site/ide/index.html#project=esp32c61_neopixel) |
| `site_showcase/esp32c61_neopixel/` | Drive ESP32-C61 NeoPixel frames from GPIO9 button state. | `prpl test examples/site_showcase/esp32c61_neopixel/esp32c61_neopixel.prpl` | [Open in IDE](../site/ide/index.html#project=esp32c61_neopixel) |
| `fpga_hdl/` | Simulate a decorator-free PRPL hardware FSM with iCE40/Sky130 manifests. | `prpl test examples/fpga_hdl/` | [Open in IDE](../site/ide/index.html#project=examples) |

### Embedded replay

[Download the workspace](../site/benchmarks/peripherals.zip) and extract it into an empty directory.
Replay a sensor disconnect and verify repaired frames without hardware.
[Compare host timings and simulated memory use](../site/benchmarks.html#embedded-replay).

## TUI & Design System

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `design_tokens_tui/` | Render a thermostat TUI and emit cross-platform DTCG tokens. | `prpl test examples/design_tokens_tui/main.prpl` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `prpl_design/` | Prove WCAG contrast, focus reachability, and safe-area layouts with Z3. | `prpl test examples/prpl_design/` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `pulse/` | Monitor devices and run three checksum-verified lab workloads. | `prpl test examples/pulse/main.prpl` | [Open in IDE](../site/ide/index.html#project=pulse) |
| `opentui_rune_adapter/` | Lay out virtual rows with dirty-cell diffing at 57K FPS. | `prpl test examples/opentui_rune_adapter/main.prpl` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `event_horizon/` | Render live ANSI light curves using shared design tokens. | `prpl run examples/event_horizon/main.prpl` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `agent_workspace/` | Connect an interactive terminal client to scripted protocol peers. | `bash examples/agent_workspace/build.sh "$(command -v prpl)"` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `titan_cli/` | Run a terminal coding assistant with live SSE streaming and tool calls. | `prpl test examples/titan_cli/` | [Open in IDE](../site/ide/index.html#project=design_tokens_tui) |
| `echo_vault/` | Cast rays through a 3D maze with tick-by-tick rewind. | `prpl test examples/echo_vault/main.prpl` | [Open in IDE](../site/ide/index.html#project=missing_link_studio) |
| `hopf_loom/` | Rotate 1,128 linked geometry pairs and export an STL mesh. | `prpl run examples/hopf_loom/main.prpl` | [Open in IDE](../site/ide/index.html#project=missing_link_studio) |
| `yesterday/` | Search 60-bit Conway Life boards to match the PRPL logo. | `prpl run examples/yesterday/main.prpl` | [Open in IDE](../site/ide/index.html#project=heartbeat_wave) |
| `bloody_good/` | Reverse 616 falling drop trajectories into packed JSON coordinates. | `prpl run examples/bloody_good/main.prpl` | [Open in IDE](../site/ide/index.html#project=fireflies_sync) |

### Agent workspace

[Download the terminal source](../site/benchmarks/agent_workspace/source.zip) and extract it into an empty directory.
Build the client and measure keystroke latency across one and four peers.
[Compare all four recorded terminal runs](../site/benchmarks.html#agent-terminal).

## Distributed/Cluster

| Example | Description | Local Command | Browser IDE |
| :--- | :--- | :--- | :--- |
| `08_cap_concurrency.prpl` | Run ordered parallel loops with `for ... cap 4`. | `prpl run examples/08_cap_concurrency.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `14_distributed_stage_checkpoint.prpl` | Split work across `@stage` workers with resumable `@checkpoint` state. | `prpl run examples/14_distributed_stage_checkpoint.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `15_otel_observability.prpl` | Emit linked OpenTelemetry spans with `@span` and `--otel file`. | `prpl run examples/15_otel_observability.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `cluster_pipeline/` | Combine `cap` workers, structured `std/log`, and OTel spans. | `prpl test examples/cluster_pipeline/main.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `durable_orchestrator/` | Coordinate PostgreSQL workflows with Saga rollback and SIGKILL replay. | `prpl test examples/durable_orchestrator/engine/engine_test.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `observability_otlp/` | Ingest OTLP protobuf telemetry and serve PromQL in 64 MB RAM. | `prpl test examples/observability_otlp/promql/promql_test.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
| `redis_lite/` | Serve pipelined RESP2 commands and PUB/SUB over native TCP. | `prpl test examples/redis_lite/main.prpl` | [Open in IDE](../site/ide/index.html#project=redis_lite) |
| `18_rootless_container/` | Package a minimal rootless `FROM scratch` OCI container. | `prpl run examples/18_rootless_container/main.prpl` | [Open in IDE](../site/ide/index.html#project=cluster_pipeline) |
