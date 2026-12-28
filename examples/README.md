# PRPL Examples

Run a single file with `prpl run <file>`. Use the project commands below for packages and tests.
PRPL strings use backticks for one line or many. Insert an expression with `{...}`.

## Live WebAssembly examples

### Echo Vault

[Play the arena](../site/echo-vault.html). The PRPL integer kernel compiles directly to WASM in the browser.
Run `prpl run examples/echo_vault/main.prpl` for the distance and material at the crosshair, or `prpl test examples/echo_vault/main.prpl`
to check cover, movement and the exit. Hold R to rewind.

### Hopf Loom

[Open the 3D sculpture](../site/hopf-loom.html) or run `prpl run examples/hopf_loom/main.prpl` to generate its paths.
Explore 1,128 linked pairs, turn the sculpture through four dimensions and export an STL.

### Yesterday

Can a single tick of Conway's Life draw the PRPL logo?
[Draw a target in the browser](../site/yesterday.html).
Run `prpl run examples/yesterday/main.prpl` to search 2⁶⁰ possible starting boards and replay the closest match.
See `examples/yesterday/README.md` to reverse the result or supply your own image.

### Bloody Good

[Reverse the falling drops](../site/bloody-good.html). Run `prpl run examples/bloody_good/main.prpl`
to emit the 616 drop trajectories as JSON. Supply a seed from 0 to 999 after `--`.
Each sample packs decipixel coordinates as `(x + 10000) * 10000 + y`.
Run `node web/render_experiments.mjs` after building the site to regenerate the posters and the FFmpeg video.
Rebuild the site to copy the new assets.

### Event Horizon

[Operate the design system terminal](../site/event-horizon.html). Run `prpl run examples/event_horizon/main.prpl`
for a plain text frame. Pass `-- --json 8` for the cell map and all 32 phases of its light curves.
Run `node examples/event_horizon/terminal.mjs` for live ANSI playback. Use 1–3 to change inclination.
Press P to pause, the arrows to step and R to reverse.
Press T for theme, C for contrast and Q to exit.
The host runs the local release CLI or `prpl` on PATH. Set `PRPL_BIN` to select another CLI.

## Agent workspace

[Download the terminal source](../site/benchmarks/agent_workspace/source.zip) and extract it into an empty directory.
Use a local alpha.8 compiler on Linux x86-64 with GCC, curl, tar and Python 3.11 or newer.
The first build downloads and checks the terminal library and its build tools.

```bash
bash examples/agent_workspace/build.sh "$(command -v prpl)"
client=target/agent-workspace/prpl-workspace
peer=examples/agent_workspace/fixture.py
"$client" --hold --replay -- python3 -B "$peer" wrong-version
```

The scripted peer picks an incompatible protocol. Press Enter to leave, then remove `wrong-version`.
Type `hello` to see `Fixture > 世界 hello`. Enter `/quit` to close the session.
Replay the keystroke measurements with one peer, then repeat with four.

```bash
observer=benchmarks/agent_workspace/latency.py
python3 -B "$observer" "$client" one.json --width 80 --peers 1
python3 -B "$observer" "$client" four.json --width 80 --peers 4
```

The observer prints the width, peer count, p99 in milliseconds and event counters before and after typing.
[Compare all four recorded terminal runs](../site/benchmarks.html#agent-terminal).

## Gateway

[Download the gateway](../site/benchmarks/gateway.zip) and extract it into a new directory.
On Linux with PRPL, GCC and Python 3.10 or later, start both services and the gateway.

```sh
python3 watch.py
```

In another terminal, run `curl -i http://127.0.0.1:8080/v1/priority/42`.
Press `p` and Enter in the monitor to stop the primary. Repeat the request and check for `x-gateway-upstream: backup`.
Press `p` and Enter again, wait one second and try again. Press `q` and Enter to quit.

[Compare lookup latency during an outage with a separate mixed API run](../site/benchmarks.html#gateway-api).
The browser exercise simulates routing without starting a server.

## Embedded replay

Find the missing readings after a sensor reconnects.
[Download the workspace](../site/benchmarks/peripherals.zip) or use `share/prpl/examples/peripherals.zip` under your Linux installation prefix.
Extract the archive into an empty directory and start there.
Use PRPL, Python 3.10 or later, GCC with sanitizers and Zig 0.14.0.
No board is required.

```sh
python3 -B examples/embedded_mcu/telemetry_replay/replay.py
python3 -B tests/hooks/test_embedded_uart.py "$(command -v prpl)"
python3 -B tests/hooks/test_embedded_streams.py "$(command -v prpl)"
```

The first command finds a damaged frame. It changes the last byte from 226 to 225 in a temporary copy.
Check for six accepted readings after repair, one more than before. One gap remains.
The next commands exercise a private serial connection, a microphone signal and a panel pattern on your computer.

[Compare host timings and simulated memory use](../site/benchmarks.html#embedded-replay).
[Inspect two physical C61 UART captures](../site/benchmarks.html#c61-uart).
The board measured uptime. A simulated RV32 CPU replayed the readings through the filter.
[Follow the filter through a reset](../site/guides/gpu-and-embedded.html#replay-a-disconnect-and-a-reset).

## Generated payments

[Download the project](../site/benchmarks/ledger_scale.zip) and unzip it into an empty directory.
Open a terminal there with PRPL installed.
Run one million events with seed 1729. Compare each signed account with an independently compiled calculation.
Use a fresh directory for a new run. Reuse its database to resume the same workload.

```sh
work=$(mktemp -d)
src=examples/finance_ledger/scale
prpl build --level 3 --tree-shake --optimize "$src/main.prpl" -o "$work/scale"
gcc -std=c11 -O3 "$src/truth.c" -o "$work/truth"
python3 "$src/run.py" "$work/scale" "$work/truth" "$work/test.db" 1000000
```

The Linux runner needs Python 3.10 or later, GCC, GNU time and prlimit.
Expect 900,000 accepted payments, 20,000 retries, 20,000 refusals, 20,000 reversals and 40,000 corrections.
Change the seed on the same database with `--seed 17`. The runner rejects the mismatched job.
Remove that option to verify the original totals. Use `--mode unique` with a separate database for distinct payments.
[Inspect memory, timing and a simulated posting error](../site/benchmarks.html#ledger-scale).

## Measurements

[Download the two projects](../site/benchmarks/measurements.zip). Unzip them in an empty directory and open a terminal there.
Use the alpha.8 candidate with Bash, GNU core utilities, unzip, xxd and Zig on Linux.
Both analyses run locally without Python. Each prints a new results directory first.

### Which forecast missed the most pickups?

```sh
bash examples/taxi_demand/replay.sh taxi 132 1 worst
```

PRPL fits a model from the previous 14 days. It compares its prediction with the same hour last week.
On 20 January, the model predicted 117.08 pickups at midnight. The observed count was 444.
Open `forecast.svg` or `forecast.png` in the results directory. Load `forecast.parquet` to inspect all 41 predictions.
Try zone 138 at horizon 6. Last week wins there. Replace `worst` with a day from 0 to 40.

```sh
head -n 10 benchmarks/taxi_demand/pickups.hours > incomplete.hours
bash examples/taxi_demand/replay.sh taxi 132 1 worst incomplete.hours
```

Expect a failed checksum. Omit `incomplete.hours` to restore the verified input.

### Which minute uses the most electricity?

```sh
curl -fL 'https://archive.ics.uci.edu/static/public/235/individual+household+electric+power+consumption.zip' -o uci.zip
bash examples/taxi_demand/replay.sh power uci.zip
```

Open `examples/household_power/index.html` locally. Choose `household.meter` from the new directory.
The average complete day peaks at 20:51. The reader found 25,979 incomplete rows.
An incomplete ZIP fails its checksum. Download the original archive again to repair it.

[Compare forecast errors, time and memory](../site/benchmarks.html#taxi-demand).

## Production Monorepos & Benchmarks

| Project | Packages | What It Demonstrates | Verify Command |
| :--- | :--- | :--- | :--- |
| `site_showcase/` | 3 | HTTP handlers, quadratic roots and lazy JSONL totals | `prpl test examples/site_showcase/api_crud_metrics/api_crud_metrics.prpl` |
| `opencode_server/` | 5 | 1:1 OpenCode HTTP/SSE server in 4 MB RAM, RBAC, MCP, AEAD vault | `prpl test examples/opencode_server/server/server_test.prpl` |
| `observability_otlp/` | 3 | 64 MB OTLP protobuf + PromQL observability engine with DR restore | `prpl test examples/observability_otlp/promql/promql_test.prpl` |
| `durable_orchestrator/` | 2 | 64 MB PostgreSQL durable workflow engine (`FOR UPDATE SKIP LOCKED`, Saga) | `prpl test examples/durable_orchestrator/engine/engine_test.prpl` |
| `bpe_tokenizer/` | 2 | Byte-level BPE tokenizer compiled via `prpl build --shared` + Python `ctypes` | `python3 examples/bpe_tokenizer/bench_bpe.py` |
| `finance_ledger/` | 3 | Four invoices repeated 2,500 times with 12-place rounding and exact journal checks | `prpl test examples/finance_ledger/finance_test.prpl` |
| `classical_mechanics/` | 1 | SI-unit kinematics, energy & orbital solver (`float<m/s>`, LLVM `-O3`) | `prpl test examples/classical_mechanics/mechanics_test.prpl` |
| `vector_db/` | 4 | 100K/1M HNSW SQ8 vector search engine with Qdrant REST API parity | `prpl test examples/vector_db/kernel/lib_test.prpl` |

## Language & Capability Examples (`01`–`27`)

| # | Example | Capability |
| --- | --- | --- |
| 01 | `01_hello.prpl` | Level 1 Hello World, functions, string interpolation |
| 02 | `02_types_strings_slices.prpl` | Core Day-1 types, templated `` `...` `` strings, iterable/streamable `text`, unified `..`/`..=` slices, nested destructuring |
| 03 | `03_errors_enum_is.prpl` | Level 1 `enum`, `if ... is` flow narrowing, `T or E` error handling |
| 04 | `04_validation_as.prpl` | `type` constraints and streaming `as T` schema validation |
| 05 | `05_mem_limit.prpl` | Unit-typed `mem.limit(14<MB>) { ... }` zero-storage boundary |
| 06 | `06_memory_backends/` | `tree`/`slab`, `spill_policy = "forbid"`, `isolation = "isolated_arena"` via `pkg.toml` + `cluster.toml` |
| 07 | `07_ring_and_board.prpl` | Flat-memory `queue.ring(cap)` (`Ring<T>`) and MVCC `board.open()` (`Board<T>`) |
| 08 | `08_cap_concurrency.prpl` | Structured `for ... cap 4` parallel loops with ordered `yield` |
| 09 | `09_defer_cleanup.prpl` | Deterministic LIFO `defer` cleanup |
| 10 | `10_streams_and_pipelines.prpl` | Lazy `yield` generators and `|>` stream pipelines |
| 11 | `11_physical_units.prpl` | Compile-time dimensional unit algebra (`float<m/s>`) |
| 12 | `12_prove_smt.prpl` | Formal SMT verification (`prpl prove` with vendored Z3) |
| 13 | `13_gpu_kernel.prpl` | Pure `@gpu` SAXPY compute kernel (`--backend gpu` SPIR-V & PTX) |
| 14 | `14_distributed_stage_checkpoint.prpl` | Distributed `` @stage(`scan`) `` + `@checkpoint` / `prpl resume` |
| 15 | `15_otel_observability.prpl` | End-to-end OpenTelemetry (`@span`, `--otel file`) |
| 16 | `16_wasm_target.prpl` | WebAssembly compilation (`--target wasm32-wasip1`) |
| 17 | `17_embedded_no_std.prpl` | Bare-metal `no_std` embedded target (`--profile embedded`) |
| 18 | `18_rootless_container/` | Minimal rootless `FROM scratch` OCI container (`--container`) |
| 19 | `19_jq_streaming_json.prpl` | Bounded-memory zero-DOM streaming JSON (`jq` alternative) |
| 20 | `20_python_arrow_interop/` | PyO3 + Arrow/Parquet zero-copy schema validation |
| 21 | `levenshtein/` | Pure PRPL unboxed 2-row Wagner-Fischer (`text.byte_at`, `fill`, `tree`/`slab`/`heap`) |
| 22 | `levenshtein_myers/` | Pure PRPL 64-bit `std/bits` Myers bit-parallel + `for ... cap 16` (`0.66 ms`, `0.50 MB` RSS) |
| 23 | `http_ping/` | Typed routes, offline preview and a two-thread Linux loopback server |
| 24 | `account_types/` | Record spreads, field overrides, Omit and union lists |
| 25 | `25_pattern_pipeline_builder.prpl` | An immutable server configuration and a lazy stream pipeline |
| 26 | `26_pattern_decorator.prpl` | Custom decorators with retries, tracing and idempotency |
| 27 | `27_gpu_multi_kernel.prpl` | Multiple GPU kernels with a CPU fallback |

## Account types

Open **Account types** in the Web IDE or run `prpl run --vm examples/account_types/main.prpl`.
`Account` copies fields with `...UserAccount` and `...Human`.
Record composition reads left to right. The last definition supplies the field type, default and optional marker.
Use `UserAccount & { ...Human, name: null }` to give the name field the type `null`.
Use `...Omit<DirectoryEntry, id | phone>` to skip two fields from one source.
An account with an incompatible override cannot serve as its original record type.
Try changing `phone` to an unknown key. The checker identifies the misspelling.
Both contact variants expose `verified`. Guard `city` with `if entry is Address`.

In the IDE, select **Run** to import the JSON in `sample_batch()`.
The first row receives the default tier and keeps both contact variants.
A second import reports `[0].window: finish must follow start`.
Select **Test** to run seven named tests, including malformed JSON and a missing field in the second row.
The optional account email and each email contact use the same `EmailAddress` type.
Edit the `email` literal in `let mail` while the editor is open.
Try `` `a@b.c` `` for the length message and `` `broken.example` `` for the format message.
Restore `` `hello@example.org` `` to clear the diagnostic.
The example accepts an ASCII address with a dotted domain. Length limits count Unicode scalar values.

Change the upper seat limit from 100 to 101 and select **Test** again.
The boundary test identifies the changed behavior.

| Type | Rule exercised by the demo |
| --- | --- |
| `Registration` | Extends `Account`, requires a 3–24 character username and supplies a default tier. |
| `EmailAddress` | Uses `text(6, 254, message)` and a regex predicate with its own message. |
| `SeatCount` | Accepts 1 through 100 inclusive. |
| `AccessWindow` | Bounds each hour and uses `check` to reject a finish time at or before the start. |
| `ContactAddress[]` | Each list element must match the postal or email schema. |
| `PrivateAccount` | Accepts explicit null in the overridden name field. |
| `Receipt<T>` | Its accessor returns the same type as its payload. |

Run the native tests, VM coverage and two Z3 proofs locally.

```sh
prpl test examples/account_types/main.prpl
prpl test --coverage examples/account_types/main.prpl
prpl prove examples/account_types/main.prpl
```

## Hypergraph flow

Build a typed hypergraph with `std/graph`, pack CSR offsets and run impact queries.

```sh
prpl test examples/hypergraph_flow/main_test.prpl
prpl run --vm examples/hypergraph_flow/main.prpl
prpl run --backend c11 examples/hypergraph_flow/main.prpl
prpl run --backend llvm examples/hypergraph_flow/main.prpl
```

## HTTP ping → pong

The example uses a custom `Route<T>` record.
Its type argument fixes the payload type.
The compiler infers the return type of `payload(route)` from the route.
Use `Route<text>` for the HTTP body or `Route<int>` for a status code.
Passing a number as the body of a text route produces `E005`.

```prpl
type Route<T> = { path: text, payload: T }
fn payload<T>(route: Route<T>): T { return route.payload }
let route: Route<text> = { path: `/ping`, payload: `pong` }
print(payload(route))
```

Open HTTP ping in the browser IDE.
Run the preview without arguments to see a hit and a miss.
Change the payload in `ping()` and run again.
Use the native Linux build to listen on loopback.

```sh
prpl test --coverage examples/http_ping/main.prpl
prpl prove examples/http_ping/main.prpl
prpl build --level 2 examples/http_ping/main.prpl -o ping-server
./ping-server 18082
# From another terminal
curl --noproxy '*' http://127.0.0.1:18082/ping
```

The benchmark uses a fixed C11 reply and four persistent connections.
The server accepts a limited set of bodyless GET requests.
Use this example for local experiments only.
The Performance lab includes the replay, videos, measurements and source.

### Typed data files

Run `prpl run --vm examples/typed_files/main.prpl` or compile the example with `prpl build`. The program writes one file per format. In the browser IDE, select **Typed file round trips**, run the program and open the generated files.

Use `data.format(rows, format)` to serialize records and `write(path, document)` to save them. Pass the contents of `read(path)` to `data.parse(contents, format)`, then validate with `as Reading[]`. Each step supports the ordinary PRPL `or` handler. CSV, PSV and TSV use a header row and scalar cells. JSONL stores one value per line. JSON and YAML also support nested lists and records.

The native YAML writer emits flow notation. The VM writer can emit block notation. Compare decoded values when testing across engines. Native text values cannot contain an embedded NUL.

Native builds accept independent `--tree-shake` and `--optimize` flags. For example, run `prpl build examples/typed_files/main.prpl --tree-shake --optimize -o readings`. Tree shaking keeps reachable package declarations. Optimization runs the PIR passes before native code generation.
