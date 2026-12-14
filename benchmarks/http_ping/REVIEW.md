# HTTP ping review for the next alpha

The example serves one fixed route on Linux loopback.
The browser and VM run the same PRPL route function without sockets.
Run a native build with a port argument to start the listener.

## Typed routes

The example uses a `Route<T>` record and a generic `payload<T>` accessor.
A text route supplies the native body.
The tests also construct an integer route.
Try replacing the body in `ping()` with the integer 42.
The checker reports `E005` before execution.
The candidate also checks two-parameter records, nested fields, duplicate parameters, argument count and argument kind.
The checks target type parameters on declared records.
The checker and VM now resolve a declared accessor before a builtin with the same name.
The regression test calls a user function named `read` on both engines without opening a file.
Forward references, value parameters and complete refinement checking remain separate work.

## Scope

PRPL selects the route and computes the reply once.
The C11 backend starts one peer thread alongside the main thread.
Each worker polls two client slots and owns its buffers.
The workers never enter the PRPL heap or run arbitrary PRPL callbacks.

The server accepts bodyless HTTP/1.1 GET requests with Host.
It accepts Connection, Accept and User-Agent.
It rejects other headers, bodies and oversized frames.
The input limit is 2,048 bytes and the output queue holds 8,192 bytes per client.
The route and reply limits are 256 and 384 bytes respectively.

Use ports 1024 through 65535.
The server stops when the process exits.
A worker closes stalled connections after roughly five seconds.
This experiment excludes TLS, remote traffic, independent route handlers, production hardening and general HTTP compliance.

## Reproduce

Use the repository toolchain with Zig, Go and rootless Podman.
The runner expects cgroup v2 with memory and CPU controls.
Cache the Ubuntu 24.04 image locally first.
The runner forbids image downloads.
Run from the repository root.

```sh
cargo build --locked --release -p prpl-cli
target/release/prpl check --level 2 examples/http_ping/main.prpl
python3 -B benchmarks/http_ping/verify_example.py target/release/prpl
bash scripts/verify_http_fixed.sh
target/release/prpl run --vm --level 2 examples/http_ping/main.prpl
python3 -B benchmarks/http_ping/run.py --prpl target/release/prpl
python3 -B benchmarks/http_ping/verify_report.py target/http-ping/report.json --prpl target/release/prpl
python3 -B benchmarks/http_ping/test_wire.py
target/http-ping/prpl-ping 18082
# In another terminal
curl --noproxy '*' http://127.0.0.1:18082/ping
```

The runner writes local results under `target/http-ping`.
The site reads the reviewed copy in `benchmarks/http_ping/report.json`.
Compare the hashes before replacing that copy.
The release compiler reports version 1.0.0-alpha.3.
The recorded compiler includes the assignment, generic accessor, and private import fixes.
The report records the compiler hash and a digest of the Rust checker sources.
Use `--compiler-source .` to compare with the current checkout.
The release check requires a fresh measurement whenever those sources change.
The build used release path remapping and disabled the linker build ID.
A standard local build may produce a different hash.

## Measurement

The client sends the identical request to both servers.
It checks each response against the expected status, headers and four body bytes before counting replies.
Go uses a standard net/http handler with GOMAXPROCS set to two.
Go may create more than two operating system threads.
The two implementations share the successful wire exchange and differ in supported features.

The server uses CPUs 2 and 4.
A separate client container shares its private loopback network and uses CPUs 6, 8, 10 and 12.
The client maintains four TCP connections.
Depth one waits for each reply.
Depth 32 sends 32 requests before reading the batch.

Each trial uses a fresh server, one warm-up second and three timed seconds.
Ten pairs alternate the order at each depth.
The median absolute deviation sets a noise threshold of twice its percentage or 5%, whichever is larger.
The delivery gate retains the original ten pairs at both depths in `baseline.json`.
Check each new measurement against that baseline and the reviewed replay.
The original thresholds are 10.07% at depth one and 5% at depth 32.
The reviewed replay had wider variation, especially at depth 32.
Both comparisons must pass.
These results describe one shared machine.
CPU affinity does not reserve the cores.

The separate 30-second PRPL run uses depth 32.
Its server cgroup caps memory at 999,424 bytes and disables swap.
The runner reads kernel peak memory and samples process RSS and thread counts.
Client memory and the container manager are outside that budget.
The checker requires at least one million verified replies per second in each measured interval.
The final interval includes the time to drain pending replies.
Thirty seconds cannot establish long-term memory stability.

## Check the runtime

The example verifier runs the candidate checker, security scan, unit tests, integration test, fuzzer and mutation engine.
It checks both memory backends and native C11.
Removing the network permission must cause `E015`.
Restoring it must allow the example again.
The wire suite covers eight cases including fragmentation, concurrent clients, invalid ports, ambiguous framing, recovery and idle timeouts.

PRPL proves the port range, Boolean status selection and integer payload identity.
Four negative controls produce counterexamples.
The port control rejects 1024 and the status controls change 200 and 404.
The payload control compares an arbitrary integer with zero.

The PRPL suite covers 23 of 28 statements and kills 18 of 19 mutations.
Removing the final print survives those tests.
The verifier compiles that deletion separately and checks the missing output.
Native tests exercise listener startup and failures outside the coverage counter.

Run `bash scripts/verify_http_fixed.sh` with GCC and the repository toolchain image.
ASan and UBSan exercise every split of two requests and both buffer boundaries.
Z3 and cvc5 check five arithmetic properties under explicit socket and parser assumptions.
The script also checks precondition reachability and a one-byte guard mutation.
CBMC checks successful writes with arbitrary queue lengths, send offsets and close flags.
The write harness starts with no pending input.
The route harness varies all four suffix bytes in one GET frame with a fixed Host header.
The parser returns 400 for invalid bytes.
Only the exact printable suffix `ping` produces 200.
It returns 404 for other valid suffixes.
It models CRLF lookup, byte search and the single header comparison.
CBMC checks status selection and the parser close flag for this family.
The caller closes invalid frames after parsing.
CBMC passed 556 write properties and 266 route properties with unwinding assertions enabled.
These proofs exclude arbitrary HTTP parsing, OS scheduling, transport security and throughput.

## Review the portal

Use the web dependencies and a local Chrome installation.
The HTTP and Levenshtein races start paused.
Select one request or a batch of 32, then press Play.
Drag the slider to pause and inspect the crossings.
Changing the batch resets the race.
The animation scales both median rates equally.
Its 12 seconds illustrate relative throughput across separate trials.
The capped replay below uses 30 measured intervals from a different run.

The site ships the HTTP report without posters or video.
The browser test checks the existing recording fixtures in `benchmarks/http_ping/media` separately.
The IDE needs a local web server.

```sh
python3 -B benchmarks/http_ping/verify_report.py
python3 scripts/build_pages.py --check-links
python3 scripts/build_pages.py --check-drift
node web/test_portal.mjs
node web/test_http_ping.mjs
node web/e2e_playwright.mjs
python3 -m http.server 8080 --bind 127.0.0.1 --directory site
# Open http://127.0.0.1:8080/benchmarks.html#http-ping
```

### Local social recordings

Run `node web/record_http.mjs --poster` to preview both frames and the offline race under `dist/alpha3-review/posters`.
For video, run `node web/record_http.mjs` with FFmpeg and libx264.
Set `FFMPEG` to the executable path when needed.
Keep both recordings under `dist/alpha3-review` for later social use.
When replacing the benchmark report, verify its hash and update the review manifest alongside the matching local fixtures.

## Local review results

The six local runs used identical server binaries.
The last run includes the fix for repeated generic diagnostics.
We repeated the comparison after lint fixes changed the compiler hash.
Other work shared the host during these measurements.

| Measurement | First typed build | Second typed build | Before lint fixes | After lint fixes | Repeat | Alpha.3 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Verified replies in 30 seconds | 136,735,872 | 101,988,800 | 73,385,728 | 99,433,952 | 98,245,088 | 138,393,728 |
| Capped average per second | 4,557,843 | 3,399,614 | 2,446,180 | 3,314,457 | 3,274,827 | 4,613,115 |
| Slowest interval per second | 3,625,525 | 2,101,791 | 1,460,578 | 2,694,556 | 2,796,777 | 3,422,169 |
| Capped server peak bytes | 868,352 | 860,160 | 860,160 | 868,352 | 864,256 | 860,160 |
| Capped process peak KiB | 184 | 180 | 180 | 184 | 180 | 176 |
| Uncapped PRPL median at depth one | 161,666.5 | 100,810.5 | 84,010.5 | 115,589.5 | 190,042.0 | 182,595.5 |
| Uncapped Go median at depth one | 77,956 | 49,207 | 39,612 | 50,471.5 | 87,682.0 | 85,979.0 |
| Uncapped PRPL median at depth 32 | 4,394,579 | 3,562,221.5 | 3,320,329 | 3,499,609.5 | 3,802,383.0 | 3,990,562.5 |
| Uncapped Go median at depth 32 | 178,130 | 123,776.5 | 152,176.5 | 128,077 | 127,595.5 | 170,501.5 |

The server needed pipelining for the million-reply target in these runs.
The uncapped alpha.3 container reached 1,859,584 bytes.
The capped average varied between runs despite the identical server hash.
The measurements do not establish the cause.
Limit performance claims to the tested machine and configuration.
The initial pre-typing measurements remain in the local review folder under `initial/`.

## Release status

The release check on `58e90a6` stopped at stage three.
See [the failed repeat](failed-repeat.json) and [the reviewed run](report.json).
Both used identical compiler, server, client and reference binaries.

| Median replies per second | Review | Release check | Change |
| --- | ---: | ---: | ---: |
| PRPL at depth one | 182,595.5 | 126,972.5 | −30.46% |
| Go at depth one | 85,979 | 59,816.5 | −30.43% |
| PRPL at depth 32 | 3,990,562.5 | 3,410,042 | −14.55% |
| Go at depth 32 | 170,501.5 | 137,342.5 | −19.45% |

Depth one exceeded the reviewed 12.98% limit.
The similar Go change suggests host variation but cannot establish the cause.
The capped test still verified 101,864,352 replies in 30 seconds with two threads.
Its slowest interval reached 2,666,218 replies per second.
The server cgroup peaked at 864,256 bytes.

## Recovery on the same machine

The [same-machine repeat](recovery.json) used the same binaries for 40 fresh trials and a new capped test.
At depth one, PRPL reached a median of 217,434 replies per second and Go reached 92,970.
At depth 32, PRPL reached a median of 6,120,025 replies per second.
The capped test averaged 6,007,710 replies per second with two workers and a peak of 978,944 bytes.
Its slowest interval reached 5,735,024 replies per second.
The failed run lacks load data, so the cause remains uncertain.

The saved recovery tests the verifier.
Each push and release still requires a fresh local comparison against both baselines.
Keep failed samples and investigate any slowdown beyond the limits.
A second host may help diagnose variation if available. It is optional.
Resolve any confirmed regression, add a reproducing test and rerun the full release gate.
