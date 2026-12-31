# Measurements

Open a terminal at the project root containing the examples and benchmarks directories.
Use the alpha.8 candidate with Bash, GNU core utilities, unzip, xxd and Zig on Linux.
Both analyses run locally without Python. Each prints a new results directory first.

### Which forecast missed the most pickups?

```sh
bash examples/taxi_demand/replay.sh taxi 132 1 worst
```

PRPL fits a model from the previous 14 days. It compares its prediction with the same hour last week.
On 20 January, the model predicted 117.08 pickups at midnight. The observed count was 444.
Open `forecast.svg` or `forecast.png` in the results directory. Load `forecast.parquet` to inspect all 41 predictions.
Try zone 138 at horizon 6. Last week wins there. Replace `worst` with a day from 0 to 40.

```sh
head -n 10 benchmarks/taxi_demand/pickups.hours > incomplete.hours
bash examples/taxi_demand/replay.sh taxi 132 1 worst incomplete.hours
```

Expect a failed checksum. Omit `incomplete.hours` to restore the verified input.

### Which minute uses the most electricity?

```sh
curl -fL 'https://archive.ics.uci.edu/static/public/235/individual+household+electric+power+consumption.zip' -o uci.zip
bash examples/taxi_demand/replay.sh power uci.zip
```

Open `examples/household_power/index.html` locally. Choose `household.meter` from the new directory.
The average complete day peaks at 20:51. The reader found 25,979 incomplete rows.
An incomplete ZIP fails its checksum. Download the original archive again to repair it.

See `benchmarks/taxi_demand/runs.json` for the scores, timings and source digests.

## Where the counts come from

Use the [NYC TLC yellow taxi data](https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page) for December 2024 and January 2025.
See the [field dictionary](https://www.nyc.gov/assets/tlc/downloads/pdf/data_dictionary_trip_records_yellow.pdf).
The project includes computed aggregates only. TLC does not guarantee source accuracy.
The total counts describe rows. They cannot establish unique payments or cash tips.

In a full PRPL checkout, download the two URLs from `examples/finance_ledger/taxi/partitions.json` into a fresh directory.
Keep their original filenames. Point `inputs` at that directory and run these commands from the repository root.

```sh
work=$(mktemp -d)
cargo build --locked -p prpl-interop --example yellow_taxi
target/debug/examples/yellow_taxi "$inputs" "$work/projection"
prpl build --level 3 --optimize --tree-shake examples/finance_ledger/taxi/main.prpl -o "$work/fares"
"$work/fares" "$work/projection/2024-12.psv" "$work/projection/2025-01.psv" > "$work/data.hours"
cmp "$work/data.hours" benchmarks/taxi_demand/pickups.hours
bash examples/taxi_demand/replay.sh taxi 132 1 worst "$work/data.hours"
```

Each `fares` line gives the month start, rows, reported cents, negative totals and rows missing a component.
Next come counts below, above and equal to the component sum, the signed difference in cents and out-of-month pickups.
The later edition adds the central business district fee. Rows with incomplete components contribute to reported totals only.
Every `hour` gives a local hour since 1970, all pickups and counts for zones 132, 138 and 161.
An empty hour across all zones stops the forecast. Repeated and skipped New York hours also stop it.

Day zero is 22 December 2024. The forecast runs at midnight. Horizons 1, 6 and 24 predict 00:00, 05:00 and 23:00.
The model uses yesterday and last week at the target hour. Divide counts by 100 before applying the two slopes.
The fit penalizes each squared slope with weight one and leaves the intercept free.
The first score is last week's mean absolute error in pickups. The second is the model's.
Each trace gives the day, time, actual count, daily lag, weekly lag, prediction, intercept and slopes.

## Household credit

Hebrail and Berard, [Individual Household Electric Power Consumption](https://doi.org/10.24432/C58K54), UCI, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The reader filters, converts and aggregates the original measurements.
