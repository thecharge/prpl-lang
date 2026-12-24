# HTTP and gateway checks

These are local Linux results on the alpha.8 working tree. The candidate still needs qualification.
The [gateway runner](../../../benchmarks/gateway/README.md) records how to repeat the checks.

## Request ownership and admission

The first reproduction blocked the second integer route behind a writer for 50,303,310 ns.
The wildcard reader list also admitted the literal writer at `/assets/write`.
The compiled dispatcher now supplies the selected route identity for admission.
Two gated integer reads overlap and see version zero. The literal writer waits and publishes version one.
The bounded server still counts the final valid request after a malformed one.
The router fixture also verifies static, typed and wildcard selection in the VM and both native optimization modes.

[Admission tests](../../../tests/hooks/test_http_admission.py) passed nine checks, including a suspended reader on one worker.
The writer waited 50,360,448 ns in the ordinary run and 50,806,022 ns with ThreadSanitizer.
ThreadSanitizer ran the eight socket checks. It disables the custom scheduler.
The separate [scheduler test](../../../tests/hooks/http_fibers.c) completed 3,000 requests per build with optimized GCC and ASan plus UBSan.
Each resume checks the scope, payload, memory charge, current span and trace context.

An earlier gateway run returned item 4736 for request 4735. Both upstream arrivals used 4736.
The local failure journal is under `target/gateway.A4tXZIyj`.
Suspended handlers shared thread-local allocation and span state. The scheduler now saves these values per fiber.
Read locks survive suspension to protect borrowed data. A waiting writer yields to reads on its own worker.

The native input buffer retains unread bytes across dispatch. Tests cover fragmented headers, small bodies and 200 ordered pipeline responses.
Three ambiguous lengths fail before admission. A new connection succeeds.
See the large upload, cancellation and pending write checks below.

## Client transport

The [connection probe](../../../tests/hooks/test_http_pool.py) recorded one physical connection across GET, POST, PUT, DELETE and PATCH.
Both the VM and native client sent the original HTTP/1.1 request target, including the escaped query.
Neither replayed POST or PATCH after a server closed without replying. Both rejected a truncated response and recovered.
The next responses included a false chunk marker, one UTF-8 character across two chunks, trailers and a bodyless 204.
The VM keeps up to eight idle connections for five seconds. Native worker shutdown closes idle sockets.
The [HTTPS probe](../../../tests/hooks/test_https_pool.py) passed locally on Linux x86-64.
It exercised the VM, static musl client and GCC ASan/UBSan client with an empty executable search path.
The latter used libssl. Static Linux used the existing OpenSSL command dependency with one socket pair per verified connection.
The initial VM implementation used rustls. The [December 24 check](#december-24-client-dependencies) covers its replacement.
The explicit PEM bundle replaces platform roots.
An IP outside the DNS certificate and a replacement bundle signed by another authority produced no HTTP requests.
Restoring trust started a new connection. Seven requests used four connections, including an explicit close and a stalled POST.
Changing the reused socket timeout to 150 ms let the next request succeed before the server released the POST.
Only one copy of the POST reached the server. These results cover local TLS on Linux.

## Proxy routing and traces

The [browser example](../../../examples/gateway/README.md) simulates routing. Its separate network server forwards the original query.
One hundred typed transaction lookups produced 70 primary and 30 backup hits.
A primary 502 triggered one alternate lookup. Connection refusal used the backup. Total loss returned 503.
The same gateway resumed primary service after restart. Its health endpoint measures process availability only.

The earlier file exporter could not open its output under the gateway's file permissions.
The runner now captures standard error from the standalone executable.
The first check found no parent header on the upstream request.
The native handler now accepts version 00 [trace context](https://www.w3.org/TR/trace-context/#traceparent-header).
Six malformed or duplicate inputs started new traces. The other 94 kept their supplied trace and parent.
Each traced trial checks 15,104 failover spans, unique span IDs and parent links through the forward call.
Synthetic authorization and cookie values stayed out of upstream requests and captured diagnostics.
These checks cover local spans. See the separate collector test below for delivery. General log filtering remains open.

[Traffic tests](../../../benchmarks/gateway/traffic.test.mjs) reject missing and duplicate replies, changed bytes, missing arrivals and excess attempts.
Gateway observations come from response headers. Client issue records and backend arrivals have independent sources.
The primary confirms receipt of item 2000 before termination. The replacement starts during the workload.
Each run records p50, p95, p99 and worst latency by phase, including failures.
Outage throughput counts completed successes wholly between primary exit and restart initiation.
The lab omits a missing outage value and retains a measured zero. Three chart checks passed.

## Measured worker sweep

Run [sweep.mjs](../../../benchmarks/gateway/sweep.mjs) on the same GCC C11 executable built with `-O3`.
The local directory `target/gateway-sweep.5OwBbn` preserves the order, hashes, individual trials, summary and all 80 journals.
The host used a Ryzen 7 PRO 8840HS with Node 24.14.1.
Binary SHA-256 was `e232c99468a618fb36cbcf3f127a323e4ff15220fff3c8638795668de8981ccb`.
Each worker count used ten pairs with randomized tracing order. Each trial verified 5,000 healthy and 10,000 outage-workload responses.
All 800,000 outage results matched. There were 81 repeated upstream arrivals and zero missing or duplicate client replies.
The input digest covers ordered request paths. The output digest covers returned paths after sorting.
Each response also passed the full body and selected backend checks.

| Workers | Trace | Healthy requests/s, median (range) | Outage requests/s, median | Healthy p99 ms, median | Maximum peak KiB |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | Off | 12009 (10908–13462) | 15063 | 30.61 | 5520 |
| 1 | Stream | 11504 (11018–12368) | 8940 | 31.20 | 5836 |
| 4 | Off | 11434 (9734–12271) | 14616 | 24.82 | 5932 |
| 4 | Stream | 11458 (9174–11847) | 13140 | 19.84 | 6152 |
| 8 | Off | 11815 (10122–12382) | 14443 | 18.76 | 6412 |
| 8 | Stream | 11263 (9313–11888) | 13511 | 18.70 | 6656 |
| 16 | Off | 11151 (10855–12021) | 13902 | 18.26 | 7340 |
| 16 | Stream | 11102 (9626–11631) | 13246 | 26.54 | 7600 |

The 50,000 requests/s target failed. The 50-client trial cannot qualify the 100-client gate.
Each trial used a fresh process. Peak memory alone cannot establish sustained stability.
The separate router harness ran 1,000 warmups and 10,000 checked lookups per implementation.
It verified 11,000 dispatch spans in stream mode. Only reference servers accept signal termination.
The original local router report is `target/router.H93owc0x/routers.json`.

## Teaching checks

The [trace lesson](../../../docs/guides/observability-otel.md) uses the compiler and an independent executable.
The [replay](../../../tests/hooks/test_trace_lesson.py) checks the exact published commands, three build phases and sum 6325.
It verifies four timed spans with parent IDs, three more VM events, profile output, disabled tracing and recovery.
The example table uses the actual standalone file capture from `target/lesson.IAK2ISif/process.jsonl`.

## Request extraction and dispatch

The [wire tests](../../../tests/hooks/test_http_fields.py) exercise the VM and a compiled standalone service.
Each listener rejected five malformed requests and handled eleven valid HTTP messages, including application errors.
Query fields now decode after splitting the raw pairs. Handlers can reject repeated singleton names via `req.query_duplicates`.
The [handler](../../../tests/language/http_fields/main.prpl) checks a Unicode name and converts the limit to a bounded integer.
Bad percent escapes, embedded zeros and invalid UTF-8 fail before dispatch.
The nullable note accepts text and null. It previously converted a JSON number into text.
The decorator checks declared scalar fields before conversion. Nested validation still needs independent coverage.

The six HTTP ergonomics tests passed, including middleware order, early return, TLS and a mismatched method.
Previously a guard for `/v1` also blocked `/v10`. The match now requires an exact segment boundary.
A wrong method on a known route returns 405 and an Allow header. Missing paths return 404.

The optimized [Tasks API](../../../examples/tasks_api/README.md) passed live authentication, validation, creation, cached reads, pagination and update checks.
The snapshot contained the update. The server still needs restart loading and strict LRU eviction.
The unit fixture passed both memory modes. One worker handled twenty 150 ms sleeps in 155.6 ms.
Twenty proxied reads took 158.5 ms. Forty mixed operations passed ASan and UBSan in 187.2 ms.

## HTTP scratch and body costs for §§11.14, 34.2 and 34.26

[Method and counters](../../../benchmarks/gateway/README.md) cover sequential requests on one worker.
Compiler `c510d82b552855076958e91a701bc9675423396e55ff14a752b23941dbe01750` produced [these results](../../../benchmarks/gateway/bodies.txt).
The [earlier run](../../../benchmarks/gateway/bodies-initial.txt) used `9ea4eebdbdc9d41fec1d23e7eaafdddf75e96338d740269726788d617aaa520d`.

All seven requests made 85 charges each. The last six reused a scratch page after response completion.
The 64-byte responses required 3,815 bytes each before and after the larger requests.
The 65,536-byte frame grew once to 65,697 bytes, down from five growths to 131,072 bytes.
Fixed bodies used one copy, and two chunks used two copies. Forwarding reused the parsed buffer.
The previous total frame limit rejected a 1 MiB body with status 503.
The new header allowance preserves the decoded body limit. VM and native passed exact, one-byte-over and recovery tests.
The checks cover fixed, chunked and close-delimited bodies in `tests/hooks/test_http_pool.py`.

Each of three paths processed the same 13,669 bytes three times with checksum 1,280.
Typed decoding used 323 charges and 74,659 bytes, reusing two records without copying fields.
Dynamic decoding used 846 charges and 118,277 bytes with two projected fields.
The raw path retained the input and used 1,093 charges and 130,740 bytes.
Starting numeric rows at 64 bytes reduced the dynamic cost from 626,181 bytes.

The large upload test caught a missing budget check on fast decimals.
Both numeric paths now reserve before conversion. Shared, package and nested limits all apply.
The VM and native passed the 26,740,759-byte upload, tight limits, one-byte reads and error recovery.
Native high water reached 13,132 KiB and VM high water reached 31,936 KiB.
The generated arena and decimal harnesses passed GCC ASan and UBSan, including recovery after exhausting package credit.

## Native request flow for §§11.12, 11.13 and 11.19

The [loopback suite](../../../tests/hooks/test_http_flow.py) runs on a single Linux x86-64 worker.
Compiler `c510d82b` timed out ready clients behind both raw and JSON uploads.
Compiler `abcfa468` fixed reads but timed out behind a partial response.
Compiler `6a2db4bf7be38b51c7fe1cef53dcc529475ebac3f512b5424b5856fd03c55a82` passed all four cases with GCC optimization and ASan plus UBSan.
The delivery script runs both configurations.

The first request byte starts a five-second deadline. Trickle writes do not restart it.
Large bodies suspend before acquiring state locks. Small buffered requests retain their direct path.
Twelve interrupted JSON uploads allowed concurrent reads. The next complete upload resumed and produced checksum three.
The test checks the shared balance whenever the last client leaves and again at shutdown.

The response hook forces a short write on 786,432-byte echoes.
Each connection can retain one unsent suffix up to the larger of 1 MiB and the configured body limit.
Reservation also requires shared credit. Exhaustion closes the connection and prevents another response on a truncated stream.
The arena test checks exact, excess and repeated release. The socket test checks ordered replies alongside repeated disconnects.
SIGTERM drained a committed response while a blocked peer expired within the shutdown bound.
Draining queued, uncommitted work and service readiness remain open under §§11.20–21.

Initial scheduling grew retained memory from 10,688 to 11,596 KiB across ten matrix requests, exceeding the five percent limit.
Preferring the last idle worker held all ten readings at 10,576 KiB. Peak memory reached 23,364 KiB.
The nine admission checks passed. The separate GCC ThreadSanitizer run passed eight applicable checks with fibers disabled.
The interrupted-read test covers ordinary and fortified libc receive calls. Other platforms still require qualification.

## Shutdown, packaging and transfers for §§11.20–21 and 43

The [gateway probe](../../../tests/hooks/test_gateway_lifecycle.py) ran all six cases against the installed compiler and installed workspace.
Two independent local builds matched at `69e01e70abd57711aed71cf286a3851fddb587cde4911996f2c1f802f9985232`.
Both Linux archives matched at `325c78bef436f7b68f8844c851ec8d25fb18dcf15af587bca565edda58579a69`.
The development version still reads alpha.7. These artifacts are local qualification inputs only.
The installed example built a gateway and two independent PRPL services. Transaction 27 retained its query after losing the backup.
The probe verified teardown, health during total loss, readiness on each backend and the 503 notice before admission closed.
One lookup already at the primary completed exactly once after the listener closed.

The request flow probe passed five cases on GCC and ASan/UBSan, including recovery of the original request credit.
One partial header and one 768 KiB partial upload completed after admission closed. A blocked response expired within the five-second network window.
This timer cannot preempt arbitrary synchronous application code. The optional 500 ms notice precedes the shared deadline.
The initial pooled GET timeout took 4.003 s. Retrying only a stale transport met the 3.5 s test bound.
The primary saw one slow GET, the backup delivered the result, and a later lookup got its own reply.

The gateway rejected invalid amounts, keys and accounts without contacting either backend.
The single-writer [journal](../../../examples/gateway/lookup/main.prpl) commits the key and both signed amounts in one atomic file.
Sixteen concurrent submissions produced one file and identical replies. Changed amount and source returned 409.
An independent relay discarded replies after reading committed receipts for both ordinary and keyed writes.
Both returned uncertain. No write reached the backup. The client retried the keyed transfer explicitly after a writer restart.
The response matched the original bytes. Corrupting the receipt caused a 500 and restoring it recovered the original response.
The files represent example postings, without balance enforcement, authentication or multi-process coordination.

## Collector and allocation checks for §§11.23–24

The [compiler and runtime lesson](../../../docs/guides/observability-otel.md) feeds timed JSON lines to `prpl otlp 4318`.
The [probe](../../../tests/hooks/test_otlp_export.py) connects to a real OpenTelemetry Collector 0.123.0 on loopback.
It used the Linux x86-64 archive checked against the [upstream digest](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/download/v0.123.0/opentelemetry-collector-releases_otelcol_checksums.txt).
After three retries, the collector wrote all three compiler stages and four executable spans.
The test compared their identities, names, parent relationships and timestamps against the input.
An independent partial rejection received one request and no retries. Oversized lines were discarded before parsing.
With a closed receiver, 10,000 spans filled one batch of 32 and 256 queue slots. The remaining 9712 were dropped.
The command returned failure after the drain window. Lost acknowledgements may cause duplicates.

The gateway health probe issued ten requests on one worker per mode.
Each request made 45 PRPL allocation charges totaling 1839 bytes with tracing off, enabled and exporting to a closed port.
The live collector received all ten handler spans. These are request arena charges only.
They exclude the 512 KiB trace buffer at startup, system allocations, observer CLI and collector.

## Binary assets, priority and local identity

Sections 43.5 and 43.16–19 used debug compiler `39aae4404f9902663b2c5e7522d238e847fbabf5845b9b6bdac4339a9030b485`.
All 11 [lifecycle checks](../../../tests/hooks/test_gateway_lifecycle.py) passed against local ZIP `0e4bac0f133a557fc086133b0634ea992a4954d284ae115006b03cb9b9aa46de`.
The [binary test](../../../tests/hooks/test_http_binary.py) compared all 66309 asset bytes, empty data and recovery after an invalid reply.
It passed in the VM, native Zig and GCC with AddressSanitizer and UndefinedBehaviorSanitizer.
The previous native sender used string length and the VM required UTF-8.
Opting into Base64 on fetch and returning `body_base64` carries exact bytes in a text field.
Both fixed and chunked upstream bodies reached the client with the correct length.
The gateway preserved media type, cache policy and request ID while dropping cookies and replacing the upstream label.
This is buffered delivery up to the existing one MiB client limit.

The priority test logged primary attempts at 1831130672360783 and 1831131765388219 monotonic nanoseconds.
Backup answered at 1831130672995866 and 1831130673518476. The second request used backup alone.
Primary resumed after 1.093 seconds. The independent weighted transaction route kept its original policy.
The quota fixture admitted four of twelve concurrent blue requests. Eight returned 429 and green retained all four slots.
Missing or ambiguous identities returned 401, a mismatched tenant returned 403 and a new window admitted blue again.
Only the fixture route applies this policy. Its exclusive admission and priority probes can delay concurrent traffic.

The packaged static build correctly denied child execution. The OpenSSL listener previously looped after that failure.
It now returns an HTTP error. The package keeps child execution and filesystem writes disabled.
GCC compiled the same emitted C with those controls intact. The direct libssl test ran with an empty executable directory.
Missing keys or certificates failed. An untrusted authority and mismatched host consumed none of the five application requests.
The local TLS listener served quota checks only. The fixture token was absent from captured output.
The separate six HTTP ergonomics cases, TLS client rotation and two connection pool tests also passed during this change.
Repeat on the release artifact after the remaining API changes.

## OpenAPI and resumable selections

Sections 43.3 and 43.12 used debug compiler `e9e259fb7e6657f85615fe3f4453e9aa9d6a3e3c784003bf89b5a5ca7dd0b051`.
Local gateway ZIP `a88bfc81e7d1e2a6de49f8d6ac5a99f4188e9e2f6e781ac9ba70bbefb0064cf4` passed all 13 lifecycle tests.
The [contract test](../../../tests/hooks/test_gateway_contract.py) compared all ten paths on the actual VM and native listeners.
OpenAPI Spec Validator 0.7.2 accepted each document. JSON Schema checked missing fields, wrong types, exact limits and outliers.
Recompiling a temporary source with amount capped at 99 rejected 100. Restoring the source restored the original contract.
The compiler emits scalar record fields and their direct numeric constraints. The application adds upstream response policies.
Nested types and arbitrary validation predicates do not yet have equivalent generated schemas.

The event feed records priority selections without copying queries or identity headers.
The first attempt discarded the list returned by `push` and sent no events. A suffix slice now starts after the acknowledged ID.
After reading one of three events, the client disconnected. One further lookup completed before reconnection.
The client received exactly events two through four, then an empty page on acknowledging four.
After 33 selections the oldest ID returned 409. The retained snapshot contained two through 33.
This is finite in-memory SSE replay. It provides neither durable subscriptions nor an indefinitely open connection.

## Streaming, route changes and operator view

Sections 43.13, 43.20–24 and 43.36 used two clean local Linux builds with digest
`75d02faa658088030ca9559bf788b075033a356de2e140e3f5a05a32738a1836`.
They still identify as alpha.7. Both local archives matched at `e94540d4a93ecc6e0b45ec12e795eef3dbd57fd2c70105f0f35ff6208b719270`.
The installed example ZIP was `12dbc32358cd67b26e6e2c7a7db922557dfd6cf84dfefbe19927311e7433085a` before three wording edits.
The [lifecycle suite](../../../tests/hooks/test_gateway_lifecycle.py) passed all 18 tests from this installation.
The [contract suite](../../../tests/hooks/test_gateway_contract.py) compared all eleven paths on live VM and native servers.

The binary relay takes an index into an immutable list of plain HTTP destinations with numeric IPv4 addresses.
The native worker releases the route lock before copying at most 16 KiB per read.
The test paused a 2,129,920 byte download after two blocks and changed servers by replacing a private route file.
Revision two served the next request while revision one remained open. Seven invalid changes kept revision two.
The old request finished with the original bytes. Revision three restored the primary.
The VM serves sequentially. Both paths rejected duplicate lengths, duplicate media types, signed lengths and encoded bodies.
Both exposed short replies as incomplete and then served the next valid file.
The real PRPL upstream also delivered an empty file and a two MiB binary file.

The installed native test cancelled after two MiB of a 256 MiB transfer.
The upstream observed a disconnect after 6,864,896 bytes. Gateway high water rose from 844 to 872 KiB.
Health still succeeded. No backup request was issued.
GCC with AddressSanitizer and UndefinedBehaviorSanitizer passed the switch, framing and cancellation tests with the observer enabled.

The [operator test](../../../tests/hooks/test_gateway_monitor.py) extracted the installed ZIP to a fresh directory.
The launcher built all three services, stopped the primary, recorded one retry and returned to primary after restart.
It switched reports, rejected a bad rule, repaired the route and observed a slow client before cancellation.
All three ports closed on quit. The terminal reads worker channels and numeric snapshots through a local nonblocking pipe.
Queue depth counts pending descriptor transfers. The display samples accepted clients, handlers and completed calls independently.
The display recovered the exact count of 22,114 health calls from its rates within half a request.
Process ticks gave 29.89% of one core against 29.45% from per-thread scheduler time. Both RSS readings were 3,104 KiB.
The monitor exercises a GCC build with instrumentation. Use an uninstrumented binary for comparisons.

After the wording edits, both clean local archives matched again at
`c58d56658ffc6f805932c3a5b5a0ae7e6e1866639c52f2d7e1a0c08c98c35d80`.
Installed gateway ZIP `ced705fbee483ee9ae12d1f8dc5be080fe1728f6912cd326a4ab94d1ea860250` passed the same 18 lifecycle and two terminal tests.
The cancellation test saw 6,537,216 bytes written upstream and an increase of 28 KiB in high water memory.
The display recovered 25,892 calls, 28.34% CPU against 28.03% from Linux and matching RSS of 3,072 KiB.
The complete offline Linux installation script passed, including C/C++, starter tools, vector replay and station analysis.

## Comparable routes and separate workload records

Sections 43.32–35 and 43.37 used two matching local Linux CLI builds after four spelling corrections.
The SHA-256 digest is `98695135665db0d88dbd1dd8fa516e128ca81804bc617d8330582a3c8c1e432c`.
PRPL still reports alpha.7. Publication remains outside this change.
See [repeat commands](../../../benchmarks/gateway/README.md) and [the local page](../../../site/benchmarks.html#gateway-api).

The [binary report comparison](../../../benchmarks/gateway/comparison.json) ran three rotations with one worker on one CPU.
Ubuntu NGINX 1.24.0-2ubuntu7.23 and Envoy 1.40.2 passed their own configuration checks.
Both pinned executable digests matched. Each listener used a limit of 128, without TLS, retries or access logs.
NGINX measures active requests, Envoy counts downstream connections and PRPL counts worker sockets.
Eight clients stayed below those limits. No conclusion extends to saturation, different failure policies or TLS.
Each run validated 16 warmup and 512 measured 8 KiB replies. A separate process counted every connection and close.
PRPL rates ranged from 4,865 to 6,722 per second, NGINX from 6,829 to 7,398 and Envoy from 4,849 to 5,636.
The data includes setup of each connection. Three short runs do not establish a general ranking.

The first four-worker run during other compilation reached 8,982 healthy requests per second.
It returned all 10,000 outage lookups and reached 1,989 mixed calls per second.
After the other builds finished, `PRPL_THREADS=4` with the same compiler reached 14,830 healthy requests per second.
The separate [raw recordings](../../../benchmarks/gateway/samples.zip) preserve both workloads from that second run.
In 300.771 ms offline, 4,820 lookups started and finished on backup. Every outage request had one correct reply.
The gateway retried 5,586 requests. Both backends saw item 2000.
Healthy p99 was 15.463 ms. During the stop transition it rose to 63.006 ms. Peak gateway RSS was 6,488 KiB.
The instrumented pass under GCC ASan and UBSan verified all 50,737 spans and clean shutdown.

Eight clients completed 320 mixed calls at 1,954 per second with both PRPL backends available.
Peak RSS reached 4,160 KiB. All 64 postings matched their stored effects and every 32 KiB report matched.
The mixed clients opened one connection per call. The original lookup clients reused connections.
The Examples link and separate performance tables are in the local site only.
Ten chart checks and two traffic tests passed. Changed policy, input digest, journal effect, samples or response counts failed verification.

## Reuse after a destination change

The [nine-listener test](../../../tests/hooks/test_http_pool.py) filled eight idle slots and reused the first.
The native client then opened two connections to the ninth listener. It discarded every new origin at capacity.
The VM evicted the second listener, which had waited longest. Native now follows the same policy.
The expected accept counts are 1, 2, 1, 1, 1, 1, 1, 1 and 1.
All three client pool tests passed on the repaired development compiler.
The HTTP flow, admission, binary and HTTPS tests also passed. All five flow cases passed under ASan and UBSan.
The change preserves the eight-slot bound. It only replaces idle connections.

The [parallel harness](../../../benchmarks/gateway/pressure/run.sh) first used the prior GCC executable
`b524e477fdbec56e7ff3a3e6f16f353100698362de2222241381df03c48952e3`.
It matched the binary in the Node run. Each pair issued 860,000 calls including warmups.
The driver reconciled every body, returned ID, selected origin, attempt count and backend arrival.
The first pair under `target/pressure.TNJf1gzx` passed. At four workers one outage reached 30.861 ms p99.
The repeat under `target/pressure.HIqUx8T1` failed the strict flat-memory test by 4 KiB at eight workers.
All 60-round and 96-round follow-ups passed post-batch memory, descriptor and response checks.
See `target/gateway-soak.w1JrW1E2` and `target/gateway-soak.MGRIQabc`.

After the idle-slot repair, `target/pressure.QpmTq4Qd` recorded worst outage p99 of 2.669 ms at four workers.
It also recorded a 1,038.583 ms call during primary termination. All calls succeeded.
The four-worker median rose 4 KiB within the last six rounds. The longer run under `target/gateway-soak.uzErzoEw`
reconciled another 1,940,000 calls. Four-worker RSS fell from 9,280 to 8,896 KiB during a one-second stall.
It finished at 9,208 KiB. That failed equality across the last twenty post-batch readings.
Keep both failures visible. Short runs cannot establish the absence of leaks.

The JSON lookup now requests a 750 ms timeout per wait, leaving room for the 500 ms drain notice.
Asset reads and transfer writes keep their own budgets. The timeout test now requires recovery between 700 and 1,500 ms.
All 18 lifecycle checks passed, including a stalled primary, its recovery and graceful shutdown with a pending lookup.

## Gateway throughput, latency and live memory (34.4–6)

The [raw replay](../../../benchmarks/gateway/pressure/receipt.py) checked all 860,000 requests against both upstream logs.
The [measurements](../../../benchmarks/gateway/pressure/pressure.json) bind compiler, generated code, gateway, load generator, sources and raw archive.
Both client implementations exercised the same GCC executable `f749544671a3145e656bda19e6d042599d67e94780759de2040c9316bd2e8404`.
These are local Linux x86-64 loopback results. The parallel client and origins use Go. Each socket has one outstanding request.

| Workers | Healthy requests/s, 50 clients | Worst p99, 100 clients | Offline requests/s | Peak live KiB | Last six live medians, KiB |
| --- | --- | --- | --- | --- | --- |
| 4 | 106,491–116,257 | 2.089 ms | 57,549–80,260 | 10,136 | 9,756 |
| 8 | 144,338–146,363 | 3.321 ms | 87,545–100,796 | 10,880 | 10,528 |

Each worker count served a warmup and three 50,000-request trials at each concurrency.
Each then served twelve 10,000-request batches at concurrency 50. The primary died with request 2000 outstanding each time.
All 240,000 requests received exactly one matching reply. The gateway retried 124,985 times.
Both origins saw 32 requests. These are reads. This test gives no exactly-once guarantee for writes.
The original [Node workload](../../../benchmarks/gateway/gateway.json) still missed the target at 14,585 requests/s.
It served 4,846 requests wholly offline in 309.976 ms and lost none across the 10,000 calls.
The client and origins changed together. Neither rate isolates gateway service time.

The [extended run](../../../benchmarks/gateway/pressure/soak.json) reconciled another 1,940,000 requests including warmups and 192 primary terminations.
The last twenty idle samples held at 9,832 and 10,640 KiB for four and eight workers respectively.
Descriptor counts held at 48 and 92. A four-worker request took 752.646 ms. The p99 target bounds a percentile.
The sampler checks anonymous and private dirty pages against RSS independently.
See the [Linux mapping counters](https://docs.kernel.org/filesystems/proc.html). A dirty private file mapping can have zero anonymous pages.

## Remaining work

Recheck both workloads on the final candidate. The original Node client and upstream pair still needs separate investigation.

## December 24 client dependencies

The local dependency gate rejected five transitive licenses on the original HTTPS path.
The VM now uses the [native TLS connector](https://docs.rs/native-tls/latest/native_tls/struct.TlsConnectorBuilder.html)
with TLS 1.2 as the minimum. The default connector uses the platform trust store.
An explicit [PEM bundle](https://docs.rs/native-tls/latest/native_tls/struct.Certificate.html) replaces the default roots.
The client still verifies the destination name. A reused connection receives the current request timeout.
Linux linked the vendored provider. `ldd` listed neither libssl nor libcrypto for this CLI.

The Linux CLI `955c7bfc9adaaba87d8614a1d2fe8908db714e31031ead39b390b78f8a37b2f6` passed
`tests/hooks/test_http_pool.py` (3), `test_https_pool.py` (1) and `test_gateway_lifecycle.py` (18).
The log `target/review.TsZHX7m9/g4-tlsrecheck1.log` has SHA-256 `1a2a6c0111d2ee9d414d1fef6efa785f53f07594fdfa4b92ac5c1f0c227d86e2`.
After the [taxi input change](taxi.md#december-24-projection-replay), `cargo deny check` passed advisories,
bans, licenses and sources with duplicate-version warnings. The deny policy was unchanged.
Platform trust and installed artifacts still require release qualification.
