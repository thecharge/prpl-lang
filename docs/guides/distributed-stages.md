# Distributed `@stage`, Multi-Core Scaling, and Checkpoints Guide

Six sensor packets need checksums. The slowest one can hold up the whole list.
Use `cap` to let independent calculations overlap on one computer.
Use a stage when another process might do the work.

## 1. Same Machine: From 1 Thread to All CPU Cores (`cap`)

A worker processes one input at a time. A lane is its numbered position in this calculation.
The limit controls how many workers can run at once. It never promises that many physical cores.

```prpl
let results = for id in 0..6 cap 2 {
    yield checksum(id)
}
print(results)
```

The loop passes IDs zero through five to `checksum`. Each call adds 50,000 numbered samples and keeps the remainder modulo 65,521.
Each `yield` contributes one value. The list preserves input order even if a later call finishes first.

From the checkout on Linux, build the compiler and run the complete program.

```bash
cargo build --locked -p prpl-cli
target/debug/prpl run --level 2 --vm benchmarks/workers/overlap.prpl
PRPL_THREADS=3 target/debug/prpl run --level 2 benchmarks/workers/overlap.prpl
python3 -B scripts/execution_capture.py target/debug/prpl
```

Both program runs print the same list.

```text
[30883, 15362, 65362, 49841, 34320, 18799]
```

The last command needs GCC and three available CPUs. It records starts, finishes and faults around the compiled loop.
It also checks the returned list against the VM and a separate calculation.
Times in the table are microseconds since the first start. Logging itself takes time. Shorter examples can finish before the next worker starts.

| Request | Capacity in this run | Most inputs active together | What to look for |
| --- | ---: | ---: | --- |
| `cap 1` | 1 | 1 | Each call finished before the next started. |
| `cap 2` | 2 | 2 | Compare the first two starts with the first finish. |
| `cap 0` | 3 | 3 | Compare the three active inputs with the order of the final list. |

The operating system and `PRPL_THREADS` can lower the available capacity.
The compiler can run loops with side effects sequentially. The VM also preserves order without promising worker overlap.

### Follow a failed input

Choose **Fail input 0**. The assertion on line seven now rejects zero.
Look for the fault in the first lane. Follow the other lane to its last finish.
No partial list reaches `print`.
The scheduler can start other work before it sees the fault, so the exact sequence can change.

Choose **Retry with cap 2**. The program accepts zero again and prints all six checksums.
This retry starts a new process. It cannot establish recovery inside a running service.

## 2. Send a batch to a second process

A coordinator starts with ten errors on file. A worker counts new errors in three log lines.
The [complete example](../../examples/14_distributed_stage_checkpoint.prpl) names that work `scan` with `@stage`.
The coordinator calls `count_errors` and adds the result to ten.
The fallback `or 0` counts a failed call as zero. The assertion catches that mistake for these inputs.

Run these commands from the checkout on Linux with GCC installed. Keep the terminal open.

```bash
cli="$PWD/target/debug/prpl"
work=$(mktemp -d)
cp examples/14_distributed_stage_checkpoint.prpl "$work/main.prpl"
cd "$work"
"$cli" build --level 3 --emit-c main.prpl -o main.c
gcc -O2 -std=c11 main.c -lm -pthread -o app
export PRPL_TRANSPORT=tcp PRPL_OTEL_MODE=file
PRPL_NODE_ID=worker PRPL_OTEL_OUT=worker.jsonl PRPL_STAGE_ONCE=1 \
  ./app --serve-stage scan --listen 127.0.0.1:9001 &
```

Wait for the listening message. Run the coordinator in the same terminal.
The address points to a single worker on this computer. The worker exits after one connection.

```bash
PRPL_NODE_ID=coordinator PRPL_OTEL_OUT=coord.jsonl \
  PRPL_STAGE_SCAN_ADDR=127.0.0.1:9001 \
  PRPL_CHECKPOINT_PROGRAM=main.prpl PRPL_CHECKPOINT_OUT=state.json \
  PRPL_CHECKPOINT_SHA256=$(sha256sum main.prpl | cut -d' ' -f1) ./app
cat coord.jsonl worker.jsonl
```

Look for `stage_checkpoint_total=12`. A span records the time spent on one operation.
The coordinator's `stage.scan.rpc` span measures the call. The worker's `stage.scan.exec` span measures its part.
The worker uses the call's span ID as its parent. Both record 28 input bytes under the same trace ID.

## 3. Read the checkpoint

The `@checkpoint` on `run_job` saves the return value when you set `PRPL_CHECKPOINT_OUT`.
Inspect the saved value and resume this example from the same directory.

```bash
cat state.json
"$cli" resume state.json
```

The VM checks the source digest and runs the top-level code again. It prints `stage_checkpoint_total=12`.
Then it passes the saved 12 to `run_job`. Counting the two lines again gives 14.
Keep writes and other effects out of top-level code if repeating them could cause harm.

In the second recording, `INFO net` replaces `ERROR net`. That removes one byte and one match.
The checkpoint now holds 11. Resuming adds one and prints 12.
Both recordings use two native processes on one host. The subsequent resume runs locally in the VM.
