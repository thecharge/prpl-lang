# Trace a build and its executable

How much time goes into compiling a program? How long does each call take when you run it?
A span records a named interval. The compiler and your program record separate intervals.

Use a fresh directory, a POSIX shell and a local PRPL installation.
Start in the source checkout. The sample adds the numbers through 50, then through 100.

## Build the executable

```sh
mkdir trace-demo
cp examples/15_otel_observability.prpl trace-demo/lesson.prpl
cd trace-demo
prpl build --otel file --otel-out build.jsonl lesson.prpl -o lesson
```

Open `build.jsonl`. Each line contains a JSON object. Read `name` and `duration_ns` together.

| Name in order | Work measured |
| --- | --- |
| `build.parse_check_lower` | Read the program, check types and lower the code for execution. |
| `build.emit_c11` | Generate C source. |
| `build.compile_native` | Compile and link the native executable at `./lesson`. |

The compiler has finished. The two sums still await execution.

## Read the program trace

```sh
PRPL_OTEL_MODE=file PRPL_OTEL_OUT=runtime.jsonl ./lesson
```

The executable prints `otel_traced_sum=6325` on standard output. Open `runtime.jsonl` to see the calls.
In `lesson.prpl`, `` @span(`compute_step`) `` names both calls to `compute_step`.
The annotation `` @span(`pipeline_root`) `` names their caller, `run_traced`.

Here is the first [recorded run](#replay). All four records share trace ID `ba6792fa4df37059cfcb17eb37b6a859`.
Your IDs and timings will vary. A child finishes before its parent, so it appears earlier.

| Name | Span ID | Parent span ID | Duration in ns |
| --- | --- | --- | ---: |
| `compute_step` | `41b9721599d7ee74` | `7892fafbf45e96d1` | 1202 |
| `compute_step` | `7950c8669dfbb9ad` | `7892fafbf45e96d1` | 1774 |
| `pipeline_root` | `7892fafbf45e96d1` | `96fb7ce083f14d73` | 105880 |
| `program` | `96fb7ce083f14d73` | `0000000000000000` | 138231 |

Match each `parent_span_id` to a `span_id` within the same `trace_id`.
Both sums belong to the pipeline. The zero parent marks the root in this capture.
Divide `duration_ns` by one million for milliseconds. The pipeline duration already includes both calls.

Change the second upper bound in the recording to 5 or 0.
Summing through 50 always contributes 1,275. Summing through 5 adds 15. Zero adds nothing.
Both calls still run and share a parent. Each recording uses a fresh trace.
The recordings use GCC and stream output for the same program. Your local build may use a different compiler.

## Compare output modes

Run these commands from `trace-demo`. Each uses the same source and prints the same sum.

```sh
PRPL_OTEL_MODE=stream ./lesson 2>standalone.jsonl
prpl run --otel stream lesson.prpl 2>native.jsonl
prpl run --vm --otel stream lesson.prpl 2>vm.jsonl
prpl profile --otel file --otel-out profile.jsonl lesson.prpl
```

| File | What to look for |
| --- | --- |
| `standalone.jsonl` | The executable emits four timed spans on standard error. The shell saves them. |
| `native.jsonl` | The CLI runs native code. Look for the same four span names. |
| `vm.jsonl` | The virtual machine adds three function events to the four timed records. |
| `profile.jsonl` | The profiler writes four timed records and separately reports time and memory in the terminal. |

For example, the VM emits `{"name": "fn run_traced", "kind": "span"}` before the first sum.
It has no duration. Filter for records with `duration_ns` before computing totals.
A value of zero would mean a measured zero, so keep that value.

## Recover missing traces

```sh
PRPL_OTEL_MODE=off ./lesson 2>disabled.jsonl
PRPL_OTEL_MODE=stream ./lesson 2>restored.jsonl
```

The first command still prints the sum. Its trace file stays empty.
The second command captures four spans without rebuilding. Check the process environment and write permissions if a file remains empty.
Use stream mode when the application lacks file access. The shell opens the destination before starting the process.

## Send measured spans to a collector

The local files contain JSON lines. A collector accepts batches of spans through the OpenTelemetry Protocol (OTLP).
The CLI can read those lines and send the measured spans to a receiver on your computer.

Start an OpenTelemetry Collector with an HTTP receiver on `127.0.0.1:4318`.
For example, save this configuration as `collector.yaml` in the same directory.
The [Collector release](https://github.com/open-telemetry/opentelemetry-collector-releases/releases/tag/v0.123.0) used for this example includes the file exporter.

```yaml
receivers:
  otlp:
    protocols:
      http:
        endpoint: 127.0.0.1:4318
exporters:
  file:
    path: received.jsonl
service:
  telemetry:
    metrics:
      level: none
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [file]
```

In another terminal, run `otelcol --config collector.yaml` from that directory.
Send the build and program records together.

```bash
cat build.jsonl runtime.jsonl | prpl otlp 4318
```

Look for `"sent":7` and zero failures. Stop the collector and open `received.jsonl`.
Find `build.compile_native` and `pipeline_root` under `resourceSpans`, then `scopeSpans`, then `spans`.
Compare each `traceId` and `spanId` with its input line. Child spans keep their `parentSpanId`.
The compiler and program have separate traces.

The command queues 256 spans and sends up to 32 at once.
It counts lines over 4,096 bytes as invalid and skips untimed VM events.
If the receiver stops, the sender retries while input continues.
After input ends it allows three seconds for recovery before giving up on pending batches.
Full queues drop new spans. Check `failed`, `invalid` and `dropped` before using the results.
If a reply disappears, the receiver may see a batch twice.
See [HTTP services](http-services.md) for a request example.
