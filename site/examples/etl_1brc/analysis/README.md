# Which changes are real?

A temperature reading drops at the port. Is the station cooling or did you catch a short cycle?
Start in this folder with the two CSV files. The readings are synthetic.
The first command prints the calculations. The second saves a chart you can open in a browser.

```sh
prpl run --level 3 main.prpl -- stations.csv temperatures.csv
prpl build --level 3 main.prpl -o station
./station stations.csv temperatures.csv "Port, East" > port.svg
```

## Reconstruct a reading

Open `stations.csv`. The quotes keep the comma inside the name `Port, East`.
The program joins each reading to its station by name and reports the altitude in metres.
Look for `row Hill|422|4|36|115|3`. Hill sits at 422 metres. At minute four it recorded 3.6 °C.

The last two fields give the sum in tenths of a degree and the count.
They cover the latest three accepted readings, including this one.
The temperatures at minutes zero, one and four add up to 115 tenths. Divide by 30 for the mean in degrees.
A missing reading leaves a gap. It never contributes a zero.

## Read the fitted line

The port reports `fit Port, East|120.0|2.0`.
The line starts at 12 °C and rises by 0.2 °C each minute.
Subtract that line from the observations to get the residuals.
The strongest nonzero frequency is `peak Port, East|4|16`, or four cycles in sixteen one-minute samples.
Open `port.svg`. The orange marks alternate above and below zero even as the fitted line rises.

The direct Fourier calculation checks at most 256 evenly spaced samples.
Hill reports a gap. Ridge has only one reading, so the program reports an insufficient sample for its fit.
Try adding `Ridge,3,2` to the readings and run again.

## Check the input

Seven rows fail validation. The first rejection names CSV record seven, counting the header.
Station names must be unique in the metadata. Minutes must increase within each station.
Use nonnegative minutes up to six digits and temperatures from −999 through 999 tenths.
The example loads a small file into memory. For larger inputs, see the streaming example in the parent folder.

## Keep an audit trail

The IDE can print the summary, SVG markup and JSON records.
Open **Tools & Options** and find **Inputs**. Append `Port, East` to the two filenames for SVG or `--rows` for JSON.
The `--parquet` option explains how to export locally. The IDE cannot run a native helper.
Build the helper from the repository root with `cargo build --locked -p prpl-interop --example station_archive`.
Return to this folder after building the helper.

```sh
./station stations.csv temperatures.csv --rows | ../../../target/debug/examples/station_archive readings.parquet
```

The helper checks the record sequence and final count before replacing a file.
It writes 30 records, then reads them back. It checks every field and projects the measurement and record number.
It preserves the original temperature text. The seven rejected rows carry a reason and a null measurement.
The 23 accepted temperatures sum to 2364 tenths. Selecting those rows copies their values once.
The helper borrows the resulting column to compute the sum.
