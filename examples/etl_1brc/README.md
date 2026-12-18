# Station temperatures

Edit `small.txt`, then run `main.prpl` with `small.txt log.csv`.
Each line holds a station name and one temperature in degrees Celsius.
Use one decimal place and separate the fields with a semicolon.

The output shows station, minimum, mean, maximum, sum and count.
Temperatures use tenths of a degree. The mean rounds toward zero.
For example, Port has readings of −0.1 and 0.4 degrees.
Its output is `Port;-1;1;4;3;2`.

The reader splits input at line boundaries within 64 KiB windows.
Four workers parse each window. A Board keeps one summary per station.
The final warning comes from a second CSV file with a quoted station name.

## About this example

This independent example adapts Gunnar Morling’s One Billion Row Challenge (1BRC), licensed under Apache License 2.0.
The [benchmark](../../benchmarks/etl_1brc/README.md) uses ten million rows.
