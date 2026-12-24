# Taxi fares and demand

## Source identity and coverage for 41.9, 41.17–20 and 42.19–21

[NYC TLC](https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page) publishes monthly trip records and disclaims accuracy.
Read the [field definitions](https://www.nyc.gov/assets/tlc/downloads/pdf/data_dictionary_trip_records_yellow.pdf) before comparing charges.
Review [NYC Open Data guidance](https://opendata.cityofnewyork.us/wp-content/uploads/NYC_OpenData_TechnicalStandardsManual.pdf).
The [walkthrough](../../../examples/taxi_demand/README.md) includes calculated aggregates. Keep original files local.
See the separate [sales edition](finance.md) for the other public financial input.

The [manifest](../../../examples/finance_ledger/taxi/partitions.json) freezes each URL, schema, size, row count, wall hours and SHA-256.
The [Arrow reader](../../../crates/prpl-interop/examples/yellow_taxi.rs) verifies both open files before creating the destination.
It decompresses selected columns in batches of 8,192 rows. Reject fractional cents beyond a millionth of a cent.
A missing component remains unknown. December has no central business district field. January includes it.
The [PRPL reader](../../../examples/finance_ledger/taxi/main.prpl) compares only complete component sets. It never estimates tips.

| Count or amount | December 2024 | January 2025 |
| --- | ---: | ---: |
| Rows | 3,668,371 | 3,475,226 |
| Reported cents | 10,388,978,646 | 8,900,502,680 |
| Negative totals | 70,496 | 63,037 |
| Missing component | 326,291 | 540,149 |
| Below component sum | 693,837 | 632,981 |
| Above component sum | 6,243 | 4,062 |
| Matched | 2,642,000 | 2,298,034 |
| Net residual cents | −175,120,915 | −184,810,610 |
| Pickup outside file month | 34 | 22 |

Negative totals and outside dates can overlap the four reconciliation classes.
Keep all 7,143,597 rows for fares. Exclude outside dates from pickup counts. No distinct payment count follows from this.
Do not infer why complete totals differ. Report the signed differences.
The [independent SQL tests](../../../tests/hooks/test_taxi_fares.py) used DuckDB 1.4.3 decimal amounts on the original files.
Both month reports and all 1,488 hours matched byte for byte.
The tests rejected missing, repeated and reversed inputs. VM and native covered an empty interval and a measured zero.

A first optimized run peaked at 7,723,776 KiB. Passing mutable lists across calls prevented the compiler from reclaiming block temporaries.
Keep writes inside the file loop and return a classification from the helper.
The revised run peaked at 3,060 KiB. All three tests passed including the full run under a 32 MiB address limit.
The [output](../../../benchmarks/taxi_demand/pickups.hours) had SHA-256 `2c2e237bd528a0742cb9c474ec7aa329ae6a8730a6232daa3cccd3e439ca9831`.

## Rolling predictions for 42.21–29

Resolve each New York wall hour with the reject policy. Check consecutive instants and coverage across the city.
The [forecast](../../../examples/taxi_demand/main.prpl) refused 02:00 on 9 March and 01:00 on 2 November 2025.
For 41 midnight issues, fit the preceding 336 hours. The first 168 hours provide lag history.
Forecast the hours beginning 0, 5 and 23 hours after issue. Compare to the same hour seven days earlier.
Add two penalty rows to the design matrix. Solve with reduced QR. Leave the intercept free.

The [four forecast tests](../../../tests/hooks/test_taxi_demand.py) used NumPy 2.2.6, PyArrow 19.0.1 and Pillow 11.1.0.
All 369 predictions matched least squares. Check the coefficient vector at the largest miss in each series.
A repeating week yielded exact baseline counts. Replacing later observations preserved earlier predictions.
Check the local label and instant after both PRPL and independent Parquet reads.
Compare SVG coordinates and PNG ink to the observed and predicted points.
The weekly baseline won at horizon six in zones 138 and 161. Ridge won the other seven comparisons.

Run from the root after following the source walkthrough. Keep the two binaries and `native.hours` in the same directory.
Use the [collector](../../../benchmarks/taxi_demand/record.py) only for an intentional new measurement.
The [observations](../../../benchmarks/taxi_demand/runs.json) include one local run per setting. They cannot establish a speedup.

```sh
python3 -B tests/hooks/test_taxi_fares.py target/debug/prpl "$work" "$work/projection" -v
python3 -B tests/hooks/test_taxi_demand.py "$work" native.hours -v
python3 -B tests/hooks/test_demand_results.py
node web/test_demand.mjs
```

## Project identity for 42.32

The [Examples walkthrough](../../../examples/README.md#measurements) links to the [measurements](../../../site/benchmarks.html#taxi-demand) and back.
Test all 18 bars and nine keyboard disclosures at 320, 390 and 1440 pixels.
The [page builder](../../../scripts/demand_results.py) checks the source, manifest, derived data and results before showing scores or packaging projects.
Changing any one fails both operations. The two identity tests also checked every unpacked file.

## Installed replay for 42.30 and 42.31

The locked dependency update invalidated the previous Z3 receipt. Rebuild and verify it before two clean compiler builds.
Both local builds in `target/demand-install.XnRMY4tb` matched `f0722de3c6ef4a81c756f39f31c078d6f3b429e11d0f9a1024ce74105b4c3c8c`.
Both Linux archives matched `f9993faec62d68e12d8f1d46f1a624c2ec6f0b598364fa29f2a85c068f06ac66`.
The offline installation passed. This development compiler still identifies itself as alpha.7.

The [shell replay](../../../scripts/verify_demand_install.sh) uses a fresh home and the [project ZIP](../../../site/benchmarks/measurements.zip).
Its ZIP digest was `cc8aa2421f544bbde244c5e68dead62f33b4078224ab0ed82d55a8de2ff52f64`.
Run `bash scripts/verify_demand_install.sh target/linux-install.AEJieyLn/prefix/bin/prpl target/household.qtpulzpA/uci.zip` from the checkout.
Both analyses rejected a truncated file and ran without Python on the repaired inputs.

The first extractor appended a newline to the SVG. Write only the original bytes.
The [household report](energy.md) differed on line 2,075,278. Two residuals now use fixed decimal notation.
Compare all 2,075,279 lines. The two values matched exactly under Decimal. Every other byte matched.
The corrected check passed in `target/demand-check.WrGYRtmS`. It included byte checks on the chart and Parquet file.
The full meter report digest was `3ccfe0cba2dbc482e6510deb0c8da75e3cfb5e528018e737d00204f01f8a54dd`.
Repeat installation against the final versioned candidate.

## December 24 projection replay

The Arrow development dependency's Zstandard feature pulled three packages rejected by the license check.
The projection example now uses the [Parquet page format](https://parquet.apache.org/docs/file-format/data-pages/compression/)
and a [Rust streaming decoder](https://docs.rs/ruzstd/latest/ruzstd/decoding/struct.StreamingDecoder.html).
It decodes selected columns one row group at a time for the two pinned sources. The page adapter accepts
their dictionary and v1 data pages. It rejects unexpected encodings or lengths. Arrow still decodes the column values.

Two example tests, Clippy and byte comparisons with the original projections passed. All 7,143,597 rows
and hourly counts matched the independent DuckDB 1.4.3 checks. The three fare tests include missing and repeated inputs.
The candidate `d837d4e55242c7b114f2994638df1c1309b3216ee0d624a9e7b4de1fee52b04b` rebuilt the native fare and forecast programs.
The hourly SHA-256 stayed `2c2e237bd528a0742cb9c474ec7aa329ae6a8730a6232daa3cccd3e439ca9831`.
All four forecast tests passed. Each of the nine fresh runs retained the earlier report and SVG digests.
The source list now covers the page decoder. The [new receipt](../../../benchmarks/taxi_demand/runs.json) has SHA-256
`9d43e7ada70028a79f6dd0ded5826de5f086c35837fa7ed1e9df252e3846fe60`.

The old receipt check rejected the new observations. After updating the archive, the new panel check still
failed against the old timings. Regenerating the nine timing and RSS lines restored all three checks.
Chromium verified the scores, timing and memory labels, navigation and keyboard controls at 320, 390 and 1440 pixels.
Local logs under `target/review.TsZHX7m9` are `g4-projection1.log`, `g4-duckdb1.log`, `g4-forecast1.log`,
`g4-txrecord.log`, `g4-txpanel-before2.log` and `g4-txpanel2.log`.
