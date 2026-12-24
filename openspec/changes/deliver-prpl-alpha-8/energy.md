# Household electricity

## Input and recovery for 42.1 to 42.8

Follow the [reader walkthrough](../../../examples/household_power/README.md) with the [pinned UCI source](projects.md#find-recurring-electricity-loads).
The [independent verifier](../../../examples/household_power/verify.py) identifies the source and license before extraction.
Check the exact archive length and SHA-256, then extract the named member only.
Its SHA-256 is `4259c9d7ece5dbee9ab8d53682baac68d791c864f0f64a52b4043cb3b90894b7`.
The [offline tests](../../../tests/hooks/test_household.py) reject a same-size substitute and recover after malformed readings.
Cover each missing column twice. Reject repeated slots, bad dates, bad clock times and invalid submeter precision.

The first native generator stalled on a header skip. The [jump fixture](../../../tests/language/generator_jumps.prpl) reproduced this in two seconds.
A jump must change coroutine state before dispatching. Restore the enclosing targets after lowering an inner loop.
The second reader used 199,356 KiB for 100,000 rows. File iteration now reclaims temporary storage after in-place scalar stores.
Move the arena boundary when detaching an owner or retaining a pointer. Exercise skip, stop, snapshots and retained text under sanitizers.

## Local Linux observations

The optimized [reader](../../../examples/household_power/main.prpl) used the following inputs.

| Item | SHA-256 |
| --- | --- |
| Candidate CLI | `7b8d28cfb5ac145a9e4c0a1e4a6b5bddc70d886b564924b0f6dba8d876b02c6a` |
| PRPL source | `ca975e97599c6ae47d9c04802a4597b9f71110805c9b4fd86451bf46063cef7a` |
| Native program | `bc1aa39b27b35b187ce8a5718bcb80cdb1760a70a0a9880780cd1c4973dab1aa` |
| Summary with minute sums | `13545cd07264ef754e4ed17253a4c3c733458f0b7c468a9da2877d8dffc1dea5` |
| Report with source positions | `407c0c3d689357a6badcf3d312d919b6d7c6b5b6d11dd6fa7d46bce6b075b1f9` |

Both 65,536 and 4,093 byte reads matched the Decimal reader on every minute and every aggregate.
GNU time observed 9.60 seconds and 5,932 KiB, then 7.82 seconds and 2,056 KiB. These are individual runs during development.
The separate Python verifier keeps every day. Exclude its cost from those native measurements.

The reader found 25,979 incomplete rows among 2,075,259. The 2,049,280 valid readings contributed 2,237,024,862 watt-minutes.
Submeters contributed 137,948,100, 159,661,860 and 794,110,020. The signed difference was 1,145,304,882 watt-minutes.
Across 1,358 complete days the minimum occurred at minute 235. The peak at minute 1,251 summed to 2,683,270 watts.

The [viewer test](../../../web/test_household.mjs) accepts the CLI and an optional full report path.
Chromium verified row one at 17:24. The missing pixel at 11:23 on 21 December 2006 matched row 6,840.
The five-minute interval included three measured minutes totaling 736 watt-minutes.
The small replay checks three viewport widths, mouse, keyboard, interval bounds and recovery from three corrupt files.
The browser renders PRPL output with Canvas. Packaged installation and general plotting support remain separate checks.

## Filter and injection protocol before replay

Use trailing windows for live operation. Compare irregular groups of 1, 13, 144, 7 and 65 minutes to one group.
Truncate at the start. The retrospective window also truncates at the end. Use odd widths without wrapping around midnight.
Change later samples and insist on identical earlier live output.

Hold out the first 360 minutes of 26 November 2010. The final day is partial and never enters the mean profile.
Insert 300, 600, 1,200 and 2,400 watt steps at minute 180. Keep each offset until minute 360.
Compare the latest five-minute mean against the immediately preceding fifteen-minute mean.
Count rising crossings of a 600 watt difference after twenty observations. Count every crossing on the unchanged segment as a false alarm.
Report the first new crossing within fifteen minutes of injection. Use −1 for a miss. Make no claims about appliance identity.

## Results for 42.9 through 42.17

The [independent signal tests](../../../tests/hooks/test_household_signal.py) use NumPy 2.2.6. Pass the CLI and optionally the verified text file.
Both block sizes gave identical output. Test widths 1, 15 and 1,439 against direct averages at every minute.
Changing values from minute 750 left earlier live outputs identical. The centered value at 749 changed.
The first artificial detection fixture placed 2024 before 2010. The order check rejected it. Repair the fixture chronology.
One artificial surge verified false alarm counting. The unchanged UCI segment gave zero false alarms.
The 300 watt step went undetected. The larger steps triggered after four, two and one minutes respectively.

Mean power was 1,082.369980 watts. The strongest five bins were 2, 1, 4, 3 and 5 cycles per day.
Time and spectral energies were 1,968,847,623.9223754 and 1,968,847,623.9223769 watt²-minutes.
All eleven reconstruction levels agreed with independent inverse transforms. Five bins left 9,080,043.06223642 watt²-minutes of residual energy.
All 720 plus DC restored the mean curve within 1.82e-12 watt. Browser checks selected zero, five and all bins.
Five significant digits hid changes in the displayed residual. The viewer now prints ten and checks the parsed report against the measurements.

The expanded PRPL source had SHA-256 `90ffd68e9a31055cc5a57f7010479f69ae536a1bf0fc65acffd1fcbaa568d20e`.
The 15-minute report had SHA-256 `b61ea93040a801629f4d3ec407377034e8c05de9f8a8a4a60dc811154fe86193`.
Its optimized run took 9.93 seconds and peaked at 6,748 KiB. This includes writing the report.

### Paired FFT comparison

Use the [plan probe](transforms.md) compiler flags on the emitted reader. Keep 4,093 byte reads, summary mode and width 15.
The generated C had SHA-256 `67f1f8d1bea051061c5f4e0634f88ddc73cb36f78e626577cc5ce64bd32407f3`.
The four complete summary outputs had SHA-256 `caf7a331370b5736dc0dbba6a236b5e6c6f8e6ed0543e1874712f1a5b1578c5a`.
The maximum reconstruction error was 1.94e-12 watt or less. GNU time measured each whole process.

| Execution order | Seconds | Peak KiB |
| --- | ---: | ---: |
| Portable | 17.33 | 3,668 |
| AVX2 | 16.29 | 4,072 |
| AVX2 | 16.54 | 3,908 |
| Portable | 16.51 | 3,936 |

These runs overlap in time range. Keep the candidate opt-in. No device transform ran.

## Ten paired runs

Run `python3 examples/household_power/compare.py target/debug/prpl household_power_consumption.txt` with the extracted input above.
All twenty runs exited successfully and produced the same summary digest as above.
The compiler digest was `9e8c0e5cbd18e8d8e54ba54067c9a3543e0f75f6bfc3066f41ac43ec464c18c3`.
Generated C had digest `d5fb5b7ba95a6fc136caf7e63392cdcab63c1e0ae8808a2350d03e241e7a7cb8`.
The portable executable had digest `6179af21fbb7bd464a86efa13af0ed21fee016b21512cb513d4b14c4e82b3c38`.
The AVX2 executable had digest `e0c39f0aa65a3bbe3f91c0a89c4ef87a269516de984e3126024f43150529f7f9`.

| Pair | Implementation in execution order | Seconds | Peak KiB |
| ---: | --- | ---: | ---: |
| 1 | portable | 17.57 | 4200 |
| 1 | wide | 17.71 | 3976 |
| 2 | wide | 18.43 | 4056 |
| 2 | portable | 20.16 | 3944 |
| 3 | wide | 19.52 | 3928 |
| 3 | portable | 18.01 | 4096 |
| 4 | portable | 16.63 | 4036 |
| 4 | wide | 18.11 | 4092 |
| 5 | wide | 16.84 | 3924 |
| 5 | portable | 17.00 | 4080 |
| 6 | portable | 16.01 | 4088 |
| 6 | wide | 17.24 | 3968 |
| 7 | portable | 21.08 | 3912 |
| 7 | wide | 17.14 | 3788 |
| 8 | portable | 15.79 | 4052 |
| 8 | wide | 15.73 | 4136 |
| 9 | wide | 15.61 | 3792 |
| 9 | portable | 15.58 | 4044 |
| 10 | wide | 16.43 | 3976 |
| 10 | portable | 15.62 | 4048 |

Portable median was 16.815 seconds with a peak of 4,200 KiB.
AVX2 median was 17.190 seconds with a peak of 4,136 KiB.
The workload includes file input and parsing. These measurements do not establish an end-to-end speedup.
