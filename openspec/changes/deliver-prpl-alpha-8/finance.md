# Finance replay for alpha.8

## 41.1–8 · invoices and payments

The starting [ledger](../../../examples/finance_ledger/lib.prpl) accepted a broken price as zero.
It added the same computed total to both sides. A swap between expense and cash would still balance.
Use [currency precision](registry.md) before posting. Round each invoice line, discount, tax and conversion to twelve places.
Compute the credit from subtotal plus tax less discount. Report a failure before printing any balance.

Run from the repository root with the local compiler recorded in [plot checks](plot.md).

```sh
target/debug/prpl test --vm examples/finance_ledger/finance_test.prpl
target/debug/prpl test examples/finance_ledger/finance_test.prpl
python3 -B tests/hooks/test_finance.py target/debug/prpl -v
FINANCE_RECEIPT_PATH=target/finance-repeat.json python3 -B examples/finance_ledger/bench_finance.py
```

All five [fixture tests](../../../examples/finance_ledger/finance_test.prpl) passed with both VM allocators and native C.
All three [process tests](../../../tests/hooks/test_finance.py) passed. They cover VM, C, optimized C, LLVM and sanitized C.
Each rejected the missing GBP rate and accepted the original rate of 0.854312907641.
Each rejected a bad price on line two of the second invoice. Recovery matched Python Decimal separately for all four invoices.

The fixture yielded 29381.318534244553 EUR. Repeating four invoices 2500 times gave 73453296.335611382500 EUR with zero variance.
The local receipt is `target/peripheral-check.nQ4EGfwS/finance/repeated.json`. This single run establishes exact arithmetic only.
The signed payment in cents gave cash 9700, expense 300 and receivable −10000.
A swapped posting still summed to zero and failed reconciliation.
Reversal restored all opening balances. Repeating that reversal preserved the same three values.

Reject a fractional yen, subcent EUR, unknown currency, undefined scale and one cent above the signed limit.
Accept exact trailing zeros, three Kuwaiti dinar decimals and the largest signed cent amount.
Refuse overflow on each account before returning a changed record. Reverse the successful boundary entry at both signed limits.
The single payment fixture keeps its own reversal state. It does not provide durable replay for arbitrary streams.

| File | SHA-256 |
| --- | --- |
| invoices.json | `4e530b5a26cf91ac33c2b66b894b209f665cb0a6e828249a6b19f957c6eb0bea` |
| ecb_fx_rates.json | `11fc07af9726cb1180e44fb61f5ad7528f184cec1d52d3e757360df44401abba` |
| lib.prpl | `19ed8ea7b96e990b1b243110abfde4c2726f56ac42226aa691db5d39de4c0b44` |
| finance_test.prpl | `4bb8e971bbbc977b898ffd8c7c702fe11d6aa07ceadb2cfe2d7265ff85d2573e` |
| test_finance.py | `c84a5555981de0019256554b1e728abe02c58911fe8b8fc07d30d7000264f560` |

## 41.9–16 · sales and changes

Start with the [monthly source and attribution](projects.md) and [edition manifest](../../../examples/finance_ledger/sales/october.json).
The [importer](../../../examples/finance_ledger/sales/replay.py) checks the source size and SHA-256 before parsing.
It joins ID, date, price, category and status to the opening ledger. Only these fields and prior values reach PRPL.
The [native program](../../../examples/finance_ledger/sales/main.prpl) computes signed effects and separate raw totals.
SQLite commits each edition, journal and current sale set together after independent checks.

```sh
python3 -B tests/hooks/test_price_paid.py target/debug/prpl -v
work=$(mktemp -d)
curl -fLsS https://price-paid-data.publicdata.landregistry.gov.uk/pp-monthly-update-new-version.csv -o "$work/monthly.download"
target/debug/prpl build --optimize --level 3 examples/finance_ledger/sales/main.prpl -o "$work/sales"
python3 -B examples/finance_ledger/sales/replay.py "$work/monthly.download" "$work/oct.db" "$work/sales"
python3 -B examples/finance_ledger/sales/replay.py "$work/monthly.download" "$work/oct.db" "$work/sales"
```

The [five tests](../../../tests/hooks/test_price_paid.py) passed. Both VM and optimized C started with three synthetic sales totaling 700 pounds.
A replacement added 25. Deletion reversed 200 despite a reported 222. A category replacement kept only its new ID.
Two unknown originals stayed in quarantine. Closing prices were 125, 400 and 55.
An incorrect second effect rolled back the first effect too. A corrected retry committed.
An altered byte failed before storage. The same revision with different content also failed.

The [October release](https://www.gov.uk/government/statistical-data-sets/price-paid-data-october-2026) matched the manifest and all six expected raw values.
The 90316 additions totaled 37420704908 pounds. The 3818 changes reported 2107487931 pounds.
The 1408 deletions reported 923346754 pounds. A new process reported replay and preserved the original balance.
The input and database remain under `target/peripheral-check.nQ4EGfwS/finance`. Neither is distributed.

**41.12 remains open.** Both monthly download pages point at the same rotating URL.
Starting empty left 5226 changes and deletions without originals. Keep those entries in quarantine until a matching earlier snapshot is available.
Use a fresh database to replay from that snapshot. The synthetic opening balance cannot establish the historical one.
Keep 41.9 open until the taxi partitions also carry verified manifests.

| File | SHA-256 |
| --- | --- |
| sales/main.prpl | `2c9dd26994c3c67d0cae732632c725b34cb30a9189af0f048695bbf271848758` |
| sales/replay.py | `58dfa9a187d0b4b152cd6433cc19ce9b77d81f2b7f83ee87e24480f38e056bca` |
| test_price_paid.py | `9e5d860638684932a93d852334ea09c854efdb70940851310f6effb5906fe197` |
| sales executable | `713d51af762072cdc30ac161037adf377819892f88c54a5dfd7f833e90ce2c87` |

## 41.21–22, 24–27, 30–41, 43 and 45–46 · generated event replay

Start with the exact cent and account tests above. Use the [generator](../../../examples/finance_ledger/scale/main.prpl) at seed 1729.
Event IDs are zero-based. Each mixed block starts with 90 new payments.
Two retries target IDs 2 and 89 within the block. Reject a negative payment and an excessive fee.
Reverse 5 and 21. Add 37 cents to 1, 3, 44 and 80. Recompute the fee on each correction.
The separate unique run accepts every sequence number exactly once.

Use integer cents. Gross is 100 plus the remainder of ID times 7919 plus seed divided by 99991.
The fee is one plus gross modulo 97. Use ID modulo 16 to assign accounts.
Even two billion postings of 100127 cents fit the signed accumulator.
Block ownership lets the worker retire original IDs after every hundred events.
The journal persists five counts and 48 signed balances per batch together with the cursor, seed, mode and generator identity.
It represents generated input by sequence ranges. There is no materialized row file or per-event byte offset in this path.

### Commands and identity

```sh
src=examples/finance_ledger/scale
work=$(mktemp -d)
target/debug/prpl build --level 3 --optimize --tree-shake "$src/main.prpl" -o "$work/scale"
target/debug/prpl build --level 3 "$src/main.prpl" -o "$work/default"
gcc -O3 -std=c11 -Wall -Wextra -Werror "$src/truth.c" -o "$work/oracle"
for n in 1000000 10000000 100000000 1000000000 2000000000
do
  python3 -B "$src/run.py" "$work/scale" "$work/oracle" "$work/mixed$n-64.db" "$n"
done
python3 -B "$src/run.py" "$work/scale" "$work/oracle" "$work/unique1000000000-64.db" 1000000000 --mode unique
python3 -B "$src/restart.py" "$work/scale" "$work/oracle" "$work/restart.db" 1000000000
taskset -c 4 python3 -B "$src/compare.py" "$work" "$work/pairs.csv"
python3 -B benchmarks/ledger_scale/evidence.py "$work" "$work/report"
uv run --no-project --with duckdb==1.4.3 python -B tests/hooks/test_ledger_scale.py target/debug/prpl -v
python3 -B tests/hooks/test_ledger_results.py
node web/test_ledger.mjs
```

All five [scale tests](../../../tests/hooks/test_ledger_scale.py) passed. The arithmetic reference reconstructs active IDs independently with checked C additions.
The first C build passed arithmetic checks but exceeded the branch limit in main.
Extracting the reconstruction loop changed the executable digest. The [evidence checker](../../../benchmarks/ledger_scale/evidence.py) rechecked all 512 batches with that rebuild.
The original reference digest remains in the SQLite specifications. The rebuild digest appears under binaries in [runs](../../../benchmarks/ledger_scale/runs.json).
Fresh replays use the rebuilt reference throughout.

Small Decimal checks covered seeds 0, 1729 and 2147483647 at both ends of the range.
VM, native and checked C agreed. Sanitized C covered the final 400 mixed events.
DuckDB decimal aggregation matched all 48 amounts for one million events in each mode.
The invalid range tests covered unaligned starts, oversized ends, negative starts and seeds, and unknown modes.

### Scale results

[Raw batch measurements](../../../benchmarks/ledger_scale/batches.csv) include process CPU and Linux peak RSS. The full database files remain in `target/peripheral-check.nQ4EGfwS/finance`.
The table reports summed worker wall time, including generation, process startup and formatting.
Reference reconstruction and SQLite commits are excluded. The single scale runs overlapped on separate CPU cores.
They check counts and resource limits. Use the paired measurements for comparisons.

| Mode | Events | Accepted | Worker seconds | Peak KiB | SQLite bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Mixed | 1000000 | 900000 | 0.104 | 2052 | 16384 |
| Mixed | 10000000 | 9000000 | 1.288 | 2192 | 16384 |
| Mixed | 100000000 | 90000000 | 13.028 | 2192 | 24576 |
| Mixed | 1000000000 | 900000000 | 140.213 | 2272 | 86016 |
| Unique | 1000000000 | 1000000000 | 101.075 | 2276 | 86016 |
| Mixed | 2000000000 | 1800000000 | 242.407 | 2276 | 155648 |

The [interruption test](../../../examples/finance_ledger/scale/restart.py) exited before committing 20 million and after committing 30 million.
The journal recovered at 10 million and 30 million respectively. SQLite integrity checks passed at each boundary.
The resumed billion-event run matched every closing balance and the original ordered journal digest
`5b0abeb9784ef40f869f5cf71857609205187bbe3c8cc64c5018767a362c5f77`.
It excluded discarded work from the recorded successful batches. One billion generated payments are distinct from one billion taxi records.

### Paired runs and the result view

The [60 raw trials](../../../benchmarks/ledger_scale/pairs.csv) used ten randomized pairs per budget.
Use one pinned logical CPU on the Ryzen 7 PRO 8840HS, Linux x86-64, ext4 and warm executable caches.
A two-billion run shared the machine on another core. Use a fresh database and prepared reference for each comparison.
Start before the worker launches and stop after committing the checked account summary.
Each trial used SQLite DELETE journaling with synchronous FULL. The schema and job identity were already committed.
GNU time records the launcher and worker high-water RSS independently of the PRPL allocator. Enforce address space with prlimit.

| MiB | Default min / median / max ms | Optimized min / median / max ms | Median default commit ms | Default events/s at median |
| --- | --- | --- | ---: | ---: |
| 64 | 106.090 / 111.229 / 123.907 | 111.417 / 117.669 / 172.450 | 1.582 | 8990440 |
| 128 | 105.598 / 111.217 / 116.886 | 111.572 / 116.954 / 127.052 | 1.603 | 8991402 |
| 256 | 108.101 / 110.593 / 127.590 | 111.506 / 114.991 / 121.892 | 1.580 | 9042157 |

No limit refused a run. Every journal occupied 16384 bytes per million generated events. Bounded ID lifetimes required zero spill bytes.
The maximum is the nearest-rank p99 of ten runs. The default build had the lower median in every group.
Each run matched the prepared journal. Use a separate input path to measure parsing and external spill in 41.23 and 41.29.

The [performance view](../../../site/benchmarks.html#ledger-scale) plots all 60 runs, the fastest under each budget and both medians.
Account zero starts with payment zero for 18.29 EUR. Swapping the fee and cash creates a simulated 16.61 EUR discrepancy.
The table reports each signed difference against the independently checked close.
Two [identity tests](../../../tests/hooks/test_ledger_results.py) passed, including altered generator and sample digests.
Chromium followed both links and checked all 60 points, keyboard disclosure and table widths at 320, 390 and 1440 pixels.

## 41.42 · installed Linux walkthrough

Run the [clean compiler build](../../../scripts/build_release_cli.sh) twice with independent target directories.
Use [archive verification](../../../scripts/verify_linux_archive.sh) on both resulting paths.
The first archive check encountered a read-only Zig cache. Replaying with writable cache access passed.
Both clean builds in `target/finance-install.ig2Rkjt0` matched SHA-256 `f0722de3c6ef4a81c756f39f31c078d6f3b429e11d0f9a1024ce74105b4c3c8c`.
Both archives matched `f9993faec62d68e12d8f1d46f1a624c2ec6f0b598364fa29f2a85c068f06ac66`.
The development build retains the alpha.7 version. Repeat this check against the eventual release candidate.

```sh
bash scripts/verify_ledger_install.sh target/linux-install.ZouI965u/prefix/bin/prpl
```

The [installation replay](../../../scripts/verify_ledger_install.sh) unpacked the [example](../../../site/benchmarks/ledger_scale.zip) with a fresh home directory.
The project ZIP digest was `32508d3aaccbd98184488615083190ba6107ff23026ce93683a5d5026c528550`.
One million events matched the expected journal. Seed 17 failed against the existing job.
Restoring seed 1729 resumed at one million without changing the digest.
The local replay receipt is in `target/journal-install.0VWMHUB6`.

## 41.23, 41.28 and 41.29 · external ordering

Use the [generator](../../../examples/finance_ledger/spill/postings.py) to reverse one million submissions from the same mixed case.
This materializes a 22,473,804 byte file with seed 1729.
The [shell driver](../../../examples/finance_ledger/spill/merge.sh) sorts partitions on disk with GNU coreutils 9.4.
Limit each sort to one thread. Use one merge with at most 64 sorted files.
The [reader](../../../examples/finance_ledger/spill/main.prpl) processes line-aligned blocks and retains 100 amounts plus 16 account triples.
Only the external driver writes temporary files. The reader has no spill privileges.

The pilot with 25,000 rows per run exhausted its 32 MiB address limit after 0.44 seconds.
The time and length expressions prevented scoped reclamation. Store them in explicitly typed scalar locals first.
The next pilot finished in 1.31 seconds. The paired trials retained that fix.
All [three regression tests](../../../tests/hooks/test_posting_spill.py) passed. Compare one, three and 38 partitions.
Check refusals and repairs in VM and native modes. A wrong reference must fail even when the accounts balance.

From the repository root, use a fresh directory and the local compiler.

```sh
work=$(mktemp -d)
src=examples/finance_ledger/spill
target/debug/prpl build --level 3 --optimize --tree-shake "$src/main.prpl" -o "$work/post"
gcc -Wall -Wextra -Werror -O3 -std=c11 examples/finance_ledger/scale/truth.c -o "$work/truth"
python3 -B tests/hooks/test_posting_spill.py target/debug/prpl "$work/post" "$work/truth"
python3 -B "$src/postings.py" "$work/unordered" 1000000 1729
"$work/truth" 0 1000000 1729 mixed > "$work/closing"
python3 -B "$src/measure.py" "$work/post" "$work"
```

The [measurement](../../../examples/finance_ledger/spill/measure.py) checks the source, ordered file and closing digests.
The [twenty trials](../../../benchmarks/ledger_scale/spill.csv) used logical CPU 4 on the Ryzen 7 PRO 8840HS with local ext4.
Check the source before each run. This warms the page cache. Shuffle the first size in ten pairs with seed 4129.
Use 64 MiB per process and 32 MiB for the reader. RSS reports the largest process, excluding simultaneous siblings.
The timing excludes fixture preparation, independent oracle creation, subsequent digest checks and cleanup.
It includes file input, sorting, spill, merge, integer parsing, reconciliation and comparison against prepared account balances.
Temporary writes total 44,947,608 logical bytes for runs and merged input. No durable commit occurs in this measurement.

The inner monotonic clock sums only the decoded loops. Include classification, validation, posting and counter updates.
Exclude file operations, sorting, integer decoding, final balance checks and report output from the inner measurement.
The maximum is the nearest-rank p99 in each ten-run group.

| Rows per run | Files | Decoded ms min / median / max | Total ms min / median / max | Peak KiB |
| ---: | ---: | ---: | ---: | ---: |
| 25,000 | 40 | 239.48 / 245.75 / 300.96 | 1,076.94 / 1,102.14 / 1,153.12 | 19,720 |
| 125,000 | 8 | 239.69 / 242.95 / 251.69 | 1,031.09 / 1,068.49 / 1,086.55 | 19,464 |

The worker SHA-256 was `0b18088314130a294550f07fddfcf15c7eb8d6398b5564a662b290901e434458`.
The trial file SHA-256 was `436bd842da7dd8ed388322d6e05557ac871e658cef3fe00fa8cff68771e9179d`.
All 20 comparisons matched the same independent C closing report.
