# Check gateway delivery during an outage

Run from the checkout on Linux with Node.js, GCC and a local PRPL compiler.
The browser example simulates routing. These checks use the compiled `examples/gateway/server.prpl` and two independent HTTP processes.

```sh
PRPL_THREADS=4 PRPL=target/debug/prpl ./benchmarks/gateway/run.sh
```

The runner prints the receipt directory under `target`. It keeps partial results on failure.
After both builds pass, it verifies the logs and writes `samples.zip` in the receipt directory.
The performance page uses the reviewed archive and its exact `gateway.json`. A local run preserves those files.
The second build enables AddressSanitizer, UndefinedBehaviorSanitizer and trace capture. Compare memory only within the same build mode.

## Apply parallel load and repeat the outage

Use Linux, Go 1.26, Python 3.10 or later, GCC and a local compiler.
Run on an idle host. The scripts use loopback addresses and create new output directories under `target`.

```sh
PRPL=target/release/prpl bash benchmarks/gateway/pressure/run.sh
```

The Go client uses one socket per worker, one outstanding request per socket and no client retries.
Two separate Go processes record each arrival before replying. PRPL handles every forwarded request.
The gateway keeps running during all batches for one worker setting. The next setting starts a fresh process.
The driver and each upstream have `GOMAXPROCS=4`. Tracing is off.

1. Warm up with 10,000 calls. Run three 50,000-call batches each at 50 and 100 clients.
2. Stop the primary while it holds request 2,000 within each 10,000-call batch. Repeat twelve times at 50 clients.
3. Begin recovery at 7,000. Delay requests from 9,000 onward until the primary listens again.
4. Count responses that started and finished during downtime. Report this rate separately.
5. Match every response body, status, gateway header, try count and origin arrival against the issued ID.

The checks need 50,000 healthy calls per second at 50 clients and healthy p99 below 25 ms at 100.
They need zero lost replies. Live RSS must stay below 32 MiB.
The last six outage batches must have equal median RSS. The sampler reads `VmRSS` every ten milliseconds.
The archived workload includes the warmup and every outlier. Check it without starting any listeners.

```sh
python3 -B benchmarks/gateway/pressure/receipt.py
python3 -B benchmarks/gateway/pressure/test_pressure.py
```

For a longer check, supply the gateway path from the new pressure directory.

```sh
bash benchmarks/gateway/pressure/soak.sh "$work/gateway"
```

Set `work` to the directory printed by the first command.
The longer run checks 96 outages at each worker count. It also reads Linux memory mappings and counts open descriptors.
The final twenty snapshots must agree on resident, anonymous and private dirty memory and the descriptor count.
These checks preserve the original Node client and upstream workload below. Keep its measurements separate.

## Check three workloads separately

The original run measures 5,000 healthy calls followed by a separate 10,000 call failure exercise.
The mixed run sends weighted lookups, journal writes, priority lookups, event reads and 32 KiB downloads.
Eight clients repeat this sequence eight times. The independent check reads each stored posting and verifies both amounts.
It also checks query strings, event order and response bytes. The mixed clients open one connection per call.

For the third workload, use Linux x86-64 with Node, Python 3.10 or later, curl, taskset and dpkg-deb.

```sh
PRPL=target/release/prpl bash benchmarks/gateway/proxies.sh
```

The script downloads two pinned binaries under `target` and checks their digests before use.
It compares PRPL with Ubuntu NGINX 1.24.0-2ubuntu7.23 and Envoy 1.40.2 on loopback.
Read [the NGINX settings](report.nginx) and [the Envoy settings](report.envoy.yaml).
Each proxy has one worker on the same core. Eight clients send 512 requests after 16 warmup calls.
Every GET opens a new connection and returns the same 8 KiB report. The backend counts every connection and close.
The servers use plain HTTP/1.1 with no access logs, compression or retries. Read windows are set to 16 KiB.
The configured limit is 128. PRPL counts worker sockets, Envoy counts downstream connections and NGINX counts active requests.
NGINX allows 512 internal descriptors to cover both sides. The workload stays below all three limits.
The comparison excludes saturation, malformed input, slow clients and failover. Each server handles those cases differently.
Inspect `comparison.json` for every sample and the executable and configuration digests.

## What happens to request 2000?

1. Check 100 transaction IDs with a repeated query parameter. Seventy use primary and thirty use backup.
2. Check 5,000 healthy item responses. Start another 10,000 lookups with 50 clients.
3. Wait until primary confirms it has received `/items/2000`. It holds the response while the runner stops that process.
4. Verify backup returns the same item. Start primary again during the load and check recovery.
5. Stop both servers and expect 503. Restore backup first, then primary. Keep the gateway running throughout.

Inspect `issued.jsonl` for client requests and `results.jsonl` for the actual response bodies.
`admissions.jsonl` records gateway headers observed by the client. `upstreams.jsonl` records arrivals independently in each backend.
A second arrival for one ID can occur when the first reply disappears.
Two client replies for that ID fail verification. Retry counts measure route choices, excluding transport reconnects.

`phases.json` includes the loss and restart transitions. The outage rate counts successes entirely between primary exit and restart initiation.
Healthy throughput uses its own interval. The gateway retries the alternate once on a failed lookup or upstream 5xx.
It has no cooldown. The health endpoint reports the running process, even during total upstream loss.

## Compare tracing at fixed worker counts

Use the optimized binary from the receipt directory. Substitute its actual path for `$work`.

```sh
node benchmarks/gateway/sweep.mjs "$work/gateway"
```

The runner records ten randomized pairs per worker count at 1, 4, 8 and 16 workers.
Read `plan.json` for order and binary digest, `trials.json` for individual results and `summary.json` for ranges.
Trace mode captures standard error. It checks every forwarded item against the handler and parent spans.
The runner also checks that test credentials stay out of captured spans and upstream requests.

## Count body allocations and copies

Run `python3 -B benchmarks/gateway/body_cost.py "$cli"` from the repository root.
The runner instruments generated C, builds with GCC at `-O2` and uses one server worker.
It checks each response against a local origin and compares three JSON decoding paths.
Read [the measurements](bodies.txt) alongside [the earlier run](bodies-initial.txt).

Each row covers one request. `charges` counts runtime allocation requests and `bytes` sums requested sizes before rounding.
Use separate process measurements for resident memory. `frame_allocs` and `frame_growth` count frame allocations and reallocations.
`copies` counts explicit payload copies during parsing. `same_buffer` checks whether forwarding uses the parsed buffer.
`spare` records reuse of a page returned after the previous response finished.

The matrix tests send identical JSON with an unused field.
`raw` counts retained input bytes, `projected` counts copied fields and `reused` counts reused wire records.
`decode_ns` times the decoder alone. Handler casts run outside that interval.

This independent PRPL example has no affiliation with NGINX, Envoy or Caddy.
