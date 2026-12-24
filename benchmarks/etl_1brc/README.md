# Station aggregation benchmark

From the repository root, run `./benchmarks/etl_1brc/run.sh` with the release compiler installed under `target/release`.
The runner prints the directory containing the generated input and results.

The generator cycles through 128 stations and computes expected results independently.
The runner compares every output byte for 100,000 rows on C11 and the VM.
It then checks ten million rows at worker limits of 1, 8 and 16.
Each run must finish below two seconds and 16 MiB RSS. The runner samples live RSS every two milliseconds.
AddressSanitizer and UndefinedBehaviorSanitizer must reproduce the ten-million-row checksum.
ThreadSanitizer must reproduce the smaller checksum with 16 requested workers.
Worker limits respect available CPUs. Run with at least 16 available CPUs for the full comparison.

Run the following comparison from the repository root. Replace the input path with the file from the first run.

```sh
out=$(mktemp -d target/paired-fixed.XXXXXXXX)
PRPL_NO_CACHE=1 python3 -B benchmarks/etl_1brc/paired.py target/release/prpl path/to/stations.txt "$out"
```

Both programs use the same compiler, C flags, input, warning log and eight-worker limit.
The baseline runs the alpha.7 row parser with its log input declared as `Data`.
The candidate groups fixed-point readings from line-aligned byte windows. It merges worker results in file order.
The driver checks every checksum. It records ten randomized pairs in `paired.json` before applying the candidate limits.
The paired runs use the kernel's maximum RSS from GNU time.

## About this benchmark

This independent workload credits Gunnar Morling’s One Billion Row Challenge (1BRC), licensed under Apache License 2.0.
The shorter input and quoted warning log differ from the original challenge.
