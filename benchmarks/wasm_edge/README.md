# Repeated one MiB inputs and outputs

Run `./benchmarks/wasm_edge/run.sh` after building the release compiler and the browser package.
The script writes measurements into a new directory under `target`.
Use Linux with Chromium and the browser test dependencies installed.

## Large replies

[The program](replies.prpl) prints a three-digit ticket, 1,048,572 dots and one newline per reply.
The [checker](replies.py) reads all 100 replies from one process per engine and compares every byte.
It samples Linux RSS halfway through each reply and checks the process high-water mark against 64 MiB for the VM.
After warmup, nine ten-reply medians must avoid continuous growth. The last must stay within one MiB above the first.
The [Chromium test](replies.mjs) reuses one WebAssembly module and checks memory pages after every reply.
Replies ten through 100 must have identical page counts. See [measurements](replies.json) for the recorded samples.

## Large requests

[Recorded input results](edge.json) cover one local run.

The client builds one MiB of JSON containing 4,096 quoted CSV records.
Each station name contains a comma. The client calculates expected results separately.
Each engine handles 100 inputs in one process. Native and VM measurements include reading each file.
Node loads the browser interpreter once for 100 invocations. This measures the WebAssembly VM.
The harness checks every output and compares memory pages after each invocation from ten through 100.
It samples process RSS every two milliseconds. The first decile refers to elapsed samples, not request ten.

## About this example

This independent PRPL showcase uses W3C WebAssembly. WASI is the WebAssembly System Interface.
Names and trademarks belong to their respective owners.
