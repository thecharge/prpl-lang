# Summarize a CSV file inside JSON

Run `prpl run --vm examples/wasm_edge/main.prpl -- readings.json` from the repository root.
The output contains the sequence number, row count and total value.
The sample prints `1,2,12`. The comma inside the quoted station name stays inside that field.

Each input gets a separate 32 MB scratch budget. The handler validates every row before summing its value.
The [benchmark](../../benchmarks/wasm_edge/README.md) compares C11, the native VM and the browser interpreter.

## About this example

This independent PRPL showcase uses W3C WebAssembly. WASI is the WebAssembly System Interface.
Names and trademarks belong to their respective owners.
