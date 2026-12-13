# Can I trust the result of a log scan?

[Decision](beta-readiness.md) · [Sources](fixtures.md#input-and-aggregation) · [Timing samples](timings.csv) · [Container runs](containers.csv) · [Paired spans](stages.csv)

**Only for a restricted input format with independent totals.** The same compiled scanner succeeded on three different journeys.
One returned the correct result. Another lost every match. A third lost all rows after a worker failure.
All three exited zero.

## Equivalent JSON

I generated 100,000 rows using a fixed seed, mixed services, variable lengths, shuffled keys and nested metadata.
I counted matches and latency before serialization. The predicate requires checkout, error and latency above 250.
I wrote a second file replacing only `checkout` with `check\u006fut`.
Both decode to the same string under [RFC 8259 sections 7 and 8](https://datatracker.ietf.org/doc/html/rfc8259#section-7).

The plain file has 24,320,906 bytes. The escaped file has 24,488,211.
The [appendix](fixtures.md#sha-256-of-more-executables-and-data) preserves both digests.
Each tool must return 100,000 rows, 8,324 matches and a latency sum of 5,190,985.

| Tool | Plain matches / sum | Escaped matches / sum | Plain median ms [Q1–Q3] | Median peak KiB |
| --- | ---: | ---: | ---: | ---: |
| PRPL fixed scanner | 8,324 / 5,190,985 | **0 / 0** | 147.1 [145.6–151.3] | 1,088 |
| Go typed decoding | 8,324 / 5,190,985 | 8,324 / 5,190,985 | 387.2 [384.9–397.3] | 7,428 |
| Python json.loads | 8,324 / 5,190,985 | 8,324 / 5,190,985 | 412.6 [402.5–417.1] | 10,532 |
| jq streaming reduction | 8,324 / 5,190,985 | 8,324 / 5,190,985 | 863.0 [842.8–878.9] | 3,316 |

All tools counted 100,000 lines in both files. The escaped case was a correctness check, excluded from speed rankings.
I excluded two warm-ups and timed eleven plain-file runs per tool on CPU 4.
PRPL projects selected fields. Go decodes to a struct. Python and jq parse complete values.
These numbers compare the specific programs on a compatible subset. They cannot establish general parser superiority.

**The loss occurs below the application.** I reduced the input to one typed cast.
Use the [probe rows](probes.csv) named `cast-escaped`, `cast-surrogate`, `cast-key`, `cast-extra` and `required`.

| Test | VM | Native |
| --- | --- | --- |
| Escaped service value | checkout | checku006fut |
| Escaped surrogate pair | 🙂 | ud83dude42 |
| Required key s written as `\u0073` | checkout | null |
| Missing required text field | Takes error branch | Equals the literal string "null" |
| Valid object followed by x | Takes error branch | Returns checkout |

The [native decoder](../../../../crates/prpl-backend-c11/c_src/std_data.c#L76) handles simple escapes and copies an unrecognized escape letter.
Its escaped key path uses that decoder too. The [projector](../../../../crates/prpl-backend-c11/c_src/std_data.c#L247) returns on the closing brace.
The [record check](../../../../crates/prpl-backend-c11/src/emit_val_ext.rs#L130) then casts the field.
The [text conversion](../../../../crates/prpl-backend-c11/c_src/rt_ops.c#L359) stringifies the missing value.
Check presence and defaults before conversion. Check the entire syntax even when skipping unused fields.

Duplicate keys need an explicit policy. Both engines returned the last of two s values.
[RFC 8259 section 4](https://datatracker.ietf.org/doc/html/rfc8259#section-4) warns that duplicate names harm interoperability.
[Python](https://docs.python.org/3/library/json.html#repeated-names-within-an-object) accepts the final value.
[Go’s JSON documentation](https://pkg.go.dev/encoding/json) describes differing policies across versions.
I recommend rejection for schema validation, with explicit compatibility behavior for general queries.

## Record boundaries

Use the following ASCII record as a control. Append a padding field containing only x characters before the closing brace.
Adjust its length to reach the listed first-row size, including one LF. Follow with the unmodified record and LF.

```json
{"service":"checkout","level":"error","latency_ms":251}
```

| First row bytes | Reported lines | Matches | Sum |
| ---: | ---: | ---: | ---: |
| 262,144 | 2 | 2 | 502 |
| 262,145 | 2 | 2 | 502 |
| 262,146 | 3 | 1 | 251 |
| 524,288 | 3 | 1 | 251 |
| 1,048,576 | 5 | 1 | 251 |

Byte totals stayed correct. A one-byte change can still corrupt the record count.
The [reader](../../../../crates/prpl-backend-c11/c_src/rt_ops.c#L548) emits a full buffer when no newline fits.
The [scanner](../../../../benchmarks/jq_1gb/prpl_jq.prpl#L24) splits each chunk independently and skips invalid fragments.
Define who owns record framing. Carry partial records across buffers or report a bounded record-size error with its offset.
Retest at every boundary with multibyte characters and without the final LF.

Control cases included two CRLF rows and two records without the last LF. Both returned two matches.
An absent path printed zero bytes and zero records with exit zero. An empty file also succeeded.
The [reader](../../../../crates/prpl-backend-c11/c_src/rt_ops.c#L589) constructs an I/O error for a failed open.
Trace error handling through the loop before blaming the filesystem implementation.

## One GiB under equal limits

I repeated the original [aggregate](benchmarks.md#reproduction) in six new local containers using the same input and algorithm.
I kept jq in streaming mode. Both programs finished under the same kernel limit on every run.
This changes how the site should present the earlier out-of-memory comparison.

| Tool | End-to-end seconds in run order | Median seconds | Cgroup peaks in bytes |
| --- | --- | ---: | --- |
| Compiled PRPL | 3.57, 3.60, 3.32 | 3.57 | 4,997,120 / 2,969,600 / 2,457,600 |
| jq 1.7 | 11.35, 12.86, 16.98 | 12.86 | 2,441,216 / 2,256,896 / 1,662,976 |

The file contained 1,073,741,839 bytes. Both returned 77,807 matches and 34,235,025 total latency.
This compares numerical answers. The [existing scenario](../../../specs/memory-and-execution-runtime/spec.md#L106) also requests identical output bytes.
The two display formats differ. Define the canonical answer separately from progress and memory output.

For replay, use the [1 GiB generator and digest](workloads.md#full-gib-streaming-comparison) and the [pinned scanner](fixtures.md#sha-256-of-more-executables-and-data).
Use Ubuntu 24.04 image `sha256:0b1ebe5dd42682bb8eda97ecf10a09f70f18d2d4af35f82b9271badac5dbeb27`.
Mount both binaries, libjq, libonig and input read-only. Use no network, no capabilities and UID/GID 65534.
Apply `--memory=14m --memory-swap=14m`. Read memory.max and memory.swap.max inside each container.
They reported 14,680,064 and zero. Read memory.peak and memory.events immediately after the command.
Every oom_kill count was zero. [Linux cgroup documentation](https://docs.kernel.org/admin-guide/cgroup-v2.html#memory) defines these counters.
Cgroup usage includes more than application RSS. Existing file-cache charges can sit outside the new cgroup.

The [six samples](containers.csv) include container startup and exit. I used scan, jq, jq, scan, scan, jq, without cache eviction.
This was a separate run from the [uncapped experiment](workloads.md). Host load differed.
Faster results here do not imply a benefit from memory limits.

## Distributed execution and missing work

I ran the same executable through the [two-container topology](../../../../benchmarks/jq_1gb/compose.yaml) with an internal network.
I used a read-only binary mount on local Alpine and the existing 14 MiB settings per node.
The coordinator and worker ran on one physical host. Neither exposed a host port.
Both exited zero. Wall time was 9.97 seconds including Compose startup. The pipeline reported 9,451 ms.
Do not infer horizontal scaling from one traced run.

I parsed 8,202 records with one trace ID and distinct span IDs.
All 4,100 worker spans matched a coordinator parent exactly once. Two other spans covered the pipeline and program.
Every pair agreed on bytes and matches. Each side totaled 1,073,741,839 bytes and 77,807 matches.
The final latency sum and 3,890,369 input lines matched the generator.
The [paired observations](stages.csv) preserve duration, bytes, matches and sampled RSS in worker log order.
Median RPC duration was 1.860 ms versus 0.918 ms inside the worker.
The difference can include serialization, scheduling, transport and instrumentation. It cannot isolate network latency.

**Negative control.** I reran the varied file with TCP selected and no worker listening on loopback.
The container had no external network. The scanner reported 24,320,906 bytes after 177,078 ms.
It returned zero lines, zero matches and exit zero. The [client](../../../../crates/prpl-backend-c11/c_src/std_system.c#L774) retries connections per call.
The [application](../../../../benchmarks/jq_1gb/prpl_jq.prpl#L51) substitutes an empty summary after stage failure.
A successful healthy trace does not protect the user from a false empty report.

**Alpha exit test.** Repeat with a missing file, unavailable worker, mid-run interruption and successful recovery.
Keep independent counts for accepted, rejected and unprocessed records. Return a nonzero exit for incomplete default runs.
Only publish complete results after validating line accounting and the aggregate against the independent reference.
