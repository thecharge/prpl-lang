# When does the household use most power?

Find the busiest minute of a typical day. Inspect the original readings to see what the three submeters account for.

Use Hebrail and Berard's [Individual Household Electric Power Consumption](https://doi.org/10.24432/C58K54) from [UCI](https://archive.ics.uci.edu/dataset/235/individual+household+electric+power+consumption).
The original measurements use [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). This example filters, converts and aggregates them.

## Check the data

Run these commands from the repository root with the alpha.8 candidate.
The independent check uses Python 3.11 or later. The compiled reader and local viewer run without Python.

```sh
work=$(mktemp -d)
target/debug/prpl build --level 3 --optimize examples/household_power/main.prpl -o "$work/power"
curl -fL 'https://archive.ics.uci.edu/static/public/235/individual+household+electric+power+consumption.zip' -o "$work/uci.zip"
python3 examples/household_power/verify.py "$work/uci.zip" "$work/power" --keep "$work/readings.txt"
```

The check verifies both SHA-256 digests and compares every minute with a decimal calculation.
It checks two different block sizes. An incomplete download fails before extraction. Download the file again to repair it.

## Read the results

```sh
(cd "$work" && ./power readings.txt 4093 0)
```

Of 2,075,259 rows, 25,979 lacked at least one measurement. The remaining 2,049,280 minutes contributed 2,237,024,862 watt-minutes.
The three submeters contributed 137,948,100, 159,661,860 and 794,110,020 watt-minutes. Other loads and rounding account for 1,145,304,882.

Only 1,358 days contained every minute. The profile sums watts by recorded clock minute across these complete days.
Divide each sum by 1,358 to get the mean in watts. The lowest mean occurred at 03:55.
The highest came at 20:51, when the sum was 2,683,270 watts.

## Inspect a reading

```sh
(cd "$work" && ./power readings.txt 65536 20061216)
(cd "$work" && ./power readings.txt 65536 all 15 > household.meter)
echo "$work/household.meter"
```

Open [the viewer](index.html) locally and choose the printed file. The report stays in your browser.
Each point selects one source minute. Use the date and time controls to select an exact minute on a small screen.
Select five minutes starting at 11:23 on 21 December 2006. Rows 6,840 and 6,841 have missing measurements.
The next three rows contribute 246, 246 and 244 watt-minutes. The viewer shows 12.27 Wh for those three minutes.
Data row numbers start at one after the header. Each selection stops at midnight.

## What repeats each day?

The last argument sets an odd window length between 1 and 1,439 minutes. Change 15 to 61 and reopen the new report.
The live average uses the latest readings. The retrospective average also looks ahead. Both windows shrink where the data ends.
The mean curve uses the complete days. The two strongest frequencies repeat twice and once a day.
Choose five frequencies, then zero, then all 720. The yellow curve shows the reconstruction.
Zero keeps only the mean. All 720 restore every minute within one microwatt on this dataset.
Residual energy sums the squared differences at one-minute intervals. The largest error reports the worst individual minute.

The final morning contains a separate detection exercise. The example injects a sustained step at 03:00 into six hours of readings.
It compares the latest five minutes with the preceding fifteen. An increase reaching 600 watts triggers an alert.
The exercise counts new alerts within fifteen minutes and false alarms on the original segment.
The injected steps describe synthetic changes. The measurements alone cannot identify which appliance caused a change.
