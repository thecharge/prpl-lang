# Station aggregation benchmark

From the repository root, run `./benchmarks/etl_1brc/run.sh` with the release compiler installed under `target/release`.
The runner prints the directory containing the generated input and results.

The generator cycles through 128 stations and computes expected results independently.
The runner compares every output byte for 100,000 rows on C11 and the VM.
It then checks ten million rows on C11 and samples live RSS every two milliseconds.
The memory ceiling is 64 MiB. A separate sanitizer run must produce the same checksum.

## About this benchmark

This independent workload credits Gunnar Morling’s One Billion Row Challenge (1BRC), licensed under Apache License 2.0.
The shorter input and quoted warning log differ from the original challenge.
