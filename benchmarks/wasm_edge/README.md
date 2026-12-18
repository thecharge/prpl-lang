# Repeated JSON and CSV validation

Run `./benchmarks/wasm_edge/run.sh` after building the release compiler and the browser package.
The script writes measurements into a new directory under `target`.
[Recorded results](edge.json) cover one local run.

The client builds one MiB of JSON containing 4,096 quoted CSV records.
Each station name contains a comma. The client calculates expected results separately.
Each engine handles 100 inputs in one process. Native and VM measurements include reading each file.
The browser test keeps one WebAssembly module alive across 100 invocations of the PRPL interpreter.
It measures the browser interpreter, not standalone compiled WebAssembly or WASI.
The harness checks every output and compares memory pages after each invocation from ten through 100.
It samples process RSS every two milliseconds. The first decile refers to elapsed samples, not request ten.

## About this example

This independent PRPL showcase uses W3C WebAssembly. WASI is the WebAssembly System Interface.
Names and trademarks belong to their respective owners.
