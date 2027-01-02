# Station temperatures

Edit `small.txt`, then run `main.prpl` with `small.txt log.csv`.
Each line holds a station name and one temperature in degrees Celsius.
Use one decimal place and separate the fields with a semicolon.

The output shows station, minimum, mean, maximum, sum and count.
Temperatures use tenths of a degree. The mean rounds toward zero.
For example, Port has readings of −0.1 and 0.4 degrees.
Its output is `Port;-1;1;4;3;2`.

The reader splits input at line boundaries within 64 KiB windows.
The native pool divides a window into at most 16 runs, each ending at a row boundary.
Each worker reads unquoted station names and signed amounts directly from the block.
The final decimal digit becomes part of a whole number. No floating-point conversion is needed.
Workers combine equal keys locally. The caller merges the runs in file order.
A Board keeps one summary per station across windows.
Use `PRPL_THREADS=1` to run with one worker. Set `PRPL_TRACE_WORKERS=1` to see the startup CPU assignments.
The final warning comes from a second CSV file with a quoted station name.

Try the [station analysis](analysis/README.md) to follow individual readings through a rolling window and a fitted trend.

## About this example

This independent example adapts Gunnar Morling’s One Billion Row Challenge (1BRC), licensed under Apache License 2.0.
The [benchmark](../../benchmarks/etl_1brc/README.md) uses ten million rows.
