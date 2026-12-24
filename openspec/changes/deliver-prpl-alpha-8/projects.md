# Five projects to run and measure

These are proposed workflows for [tasks 40–44](tasks.md). See the [local results](implementation.md) for progress on embedded support.
Keep the existing homepage examples. Add five project pages under Examples with matching Performance entries.
Start each page with installation, one runnable command, expected output and an intentional failure the user can repair.
Link each chart to the exact program, invocation, data manifest, result and comparison method.
Give readers controls to change one parameter, rerun and compare against a pinned run.
Display the difference between recorded output, local execution and a physical device.

## 40. An agent workspace in the terminal

Build a native PRPL client around the existing [agent server](../../../examples/opencode_server/server/agent.prpl) and [terminal adapter](../../../examples/opentui_rune_adapter/main.prpl).
The current [adapter benchmark](../../../benchmarks/opentui_rune_receipt.json) measures frame computation. Measure terminal interaction separately.
Use [libghostty-vt](https://lib.ghostty.org/vt/index.html) behind a small C interface for the actual terminal pane.
PRPL owns layout, focus, history, approvals, job lifecycle and metrics. The emulator handles terminal sequences inside its pane.
Use a PTY on Unix and ConPTY on Windows. Keep ordinary messages, tool data and untrusted output out of host terminal controls.
Use the [Agent Client Protocol](https://agentclientprotocol.com/protocol/v1/overview) over standard streams and a separate native adapter for the existing server.
Negotiate capabilities per session. A saved transcript alone cannot restore a live agent.

### Try it from a clean installation

1. Open a disposable project containing a deliberately failing test. Choose a configured local agent and view its permissions.
2. Start a second agent in a separate workspace. Ask one to propose a fix and the other to explain the failure.
3. Switch between the session list, streaming conversation, review pane and interactive terminal without using a mouse.
4. Inspect the proposed diff. Deny the first edit and verify unchanged bytes. Accept the retry against the reviewed revision.
5. Approve the exact test command. Watch its terminal output and exit status. Undo only the accepted edit and reproduce the failure.
6. Cancel one session during generation. Restart the client, reconnect the other session when supported and search the transcript.

At wide widths show a session rail, active conversation, review pane and a bottom resource strip.
At narrow widths select one pane at a time. Preserve prompt text, cursor, scroll position and pending approval during resize.
Include a command palette, keyboard help, searchable timeline, context usage, model selection, branching and export with redaction.
Store provider references separately from transcripts. Use explicit permission for writes, external calls and process launches.
Restrict approval promises to operations the client can actually mediate. Label independently acting processes before launch.

### Measure the working client

Show CPU time deltas per wall interval, with 100% meaning one busy logical core.
Show current and peak resident memory for the client and each owned local process. Identify shared pages and platform counter differences.
Keep combined process RSS distinct from unique memory. Display unavailable for remote agent CPU and RAM.
Show time to first token, generation rate, tool duration, queue depth, retries and available provider token counts.
Use monotonic timing. Mark sampled, estimated and provider-reported values separately.
Compare samples to independent OS counters during a known allocation and a busy loop.
Measure key-to-render latency with a PTY observer. Record terminal paint separately when measurable.
Replay 100,000 lines at 80×24 and 160×50 with one and four agents. Record idle CPU and a 30-minute memory trace.
Compare logging and sampling on and off. Keep the final prompt editable and account for every event after scrollback eviction.

## 41. Financial reconciliation at a billion events

Extend [finance_ledger](../../../examples/finance_ledger/lib.prpl). Its [existing benchmark](../../../examples/finance_ledger/bench_finance.py) repeats four invoices 2,500 times.
Both balance totals receive the same computed value. Missing rates can default to one and some arithmetic failures become zero.
Keep the 12-place Decimal comparison as a regression. Independently validate the posting rules and every account.

### Real data with corrections

Use [HM Land Registry Price Paid Data](https://www.gov.uk/government/statistical-data-sets/price-paid-data-downloads) for sales and [change semantics](https://www.gov.uk/guidance/about-the-price-paid-data) for corrections.
Use transaction ID, amount, date, category and status. Exclude address fields from published fixtures and outputs.
Contains HM Land Registry data © Crown copyright and database right 2021.
This data is licensed under the [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).
Review third-party rights before redistribution. Preserve the release-specific attribution with each manifest.

I read the [monthly CSV](https://price-paid-data.publicdata.landregistry.gov.uk/pp-monthly-update-new-version.csv) linked by the [October 2026 release](https://www.gov.uk/government/statistical-data-sets/price-paid-data-october-2026).
Its 16,670,465 bytes had SHA-256 `3634c618234d1023fbb790feca7ddc3f537040e49f30aa84f78e51b94766fdd6`.
The URL changes over time. Cache by digest and reject a different edition against this fixture.
Python CSV parsing found 16 fields per row and 95,542 distinct IDs in 95,542 records.
Group field 2 as integer pounds by field 16 using one-based column numbers.

| Record status | Rows | Sum of reported prices in GBP |
| --- | ---: | ---: |
| Addition | 90,316 | 37,420,704,908 |
| Change | 3,818 | 2,107,487,931 |
| Deletion | 1,408 | 923,346,754 |

These are raw record totals. A changed price replaces its prior value. A deletion reverses the prior posted value.
Replay against a matching earlier snapshot. Quarantine changes without prior state. Keep a category replacement's new ID.
Separate actual sale values from the example's modeled accounting entries. No bank settlement is inferred.

Use [NYC yellow taxi records](https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page) as a second large source of actual fare observations.
Apply the [field dictionary](https://www.nyc.gov/assets/tlc/downloads/pdf/data_dictionary_trip_records_yellow.pdf) for each period and version the schema.
Keep unknown cash tips out of the computation. Report negative amounts, missing fields and reconciliation residuals separately.
Count distinct source files and row positions. Record overlaps separately. Never infer unique payments from row count.
Review usage terms before sharing. Only claim a billion source rows after counting the pinned partitions.

### A ledger that can be audited

Post a 100.00 payment as 97.00 cash and 3.00 fee expense against 100.00 receivable.
A replay changes nothing. A full reversal returns all three accounts to zero.
Swap the fee and cash accounts in a negative test. Aggregate balance stays zero while the independent account check fails.
Use checked minor units for fixed-scale postings and Decimal for FX. Freeze rounding per posting boundary.
Persist source revision, event identity, original amount and applied rate. Keep timestamps and random IDs outside the deterministic comparison.
Check overflow before commit. Use bounded batches, disk-backed state, sorted merges and a durable input cursor.
Commit the cursor with its effects. Restart after forced interruption and compare against an independent uninterrupted journal.

### Separate scale from source coverage

Run 1M, 10M, 100M, 1B and 2B generated events with deterministic new IDs, duplicates, reversals and corrections.
Freeze the generator, seed, expected counts and account truth before timing. Stream the rows without allocating a billion objects.
Run a separate billion-payment case with one billion distinct accepted IDs. Count duplicate submissions and rejected inputs outside that denominator.
Keep three measurements separate. Time decoded arithmetic alone, complete ingestion through reconciliation, and durable commit plus recovery.
Compare native PRPL against exact Decimal SQL in DuckDB for identical aggregation semantics and a checked compiled integer reference.
Use independent Python Decimal on small cases. Keep floating-point drift illustrative and outside exact rankings.
Sweep 64, 128 and 256 MiB worker budgets. Report actual peak RSS, spill, disk traffic, process CPU, elapsed time and committed events/s.
Select the fastest correct run at each memory ceiling. Include input preparation and durability costs in separate columns.
Report bytes per event on disk and peak working memory separately. Report failed budgets, with no silent scale reduction.
Use the [paired comparison protocol](qualification.md) and name the host, filesystem, synchronization policy and cache conditions.
Show a time versus memory chart with drill-down from a variance to the original event and independent posting.

## 42. Turn measurements into decisions

### Find recurring electricity loads

Use Hebrail and Berard's [Individual Household Electric Power Consumption](https://doi.org/10.24432/C58K54) from the [UCI archive](https://archive.ics.uci.edu/dataset/235/individual+household+electric+power+consumption).
The original data uses [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The following results derive from filtering and aggregating its measurements.
The [ZIP](https://archive.ics.uci.edu/static/public/235/individual+household+electric+power+consumption.zip) contained 20,640,916 bytes with SHA-256 `9f84b46ade8a2d8e1286ec4b2b6c2987a45a755c59f263be3b3b3d10dfbda3ff`.

I independently parsed the semicolon-separated measurements using Python Decimal and NumPy.
Exclude a row if any measurement is empty or marked with a question mark. Convert active kilowatts to integer watts.
Group by recorded calendar date and minute index. Reject duplicate minute indices. Use only 1,440 distinct valid minutes for a complete day.

| Observation | Independent result |
| --- | ---: |
| Rows read | 2,075,259 |
| Rows with missing values | 25,979 |
| Valid rows | 2,049,280 |
| Sum over valid minutes in watt-minutes | 2,237,024,862 |
| Complete days | 1,358 |
| Lowest and highest mean load by local clock | 03:55 and 20:51 |
| Sum of readings at the peak minute across complete days in watts | 2,683,270 |
| Five strongest bins after centering the mean day and taking a real FFT | 2, 1, 4, 3, 5 cycles per day |

Show a day-by-minute heatmap. Selecting an interval reveals source rows, missing data and contributions from each submeter.
Compare a causal sliding filter with a centered retrospective filter. Label which one can run live.
Let the user keep a chosen number of Fourier components and inspect reconstruction error and residual energy.
Restore every component and verify the original mean profile. Preserve DC separately and weight real FFT bins correctly.
Add an annotated step to a held-out segment. Measure detection delay, false alarms and sensitivity without labeling actual appliance use.
Replay identical data in small chunks, a full array, SIMD and supported GPU kernels. Compare end-to-end time, error and memory.

### Forecast demand from the same taxi input

Reuse §41 partitions. Aggregate pickups by zone and hour using only records with compatible zone fields.
Keep missing coverage distinct from zero trips. Freeze treatment of local clock gaps and repeated hours.
Build lagged features using only data available at the prediction time. Use a weekly seasonal baseline.
Fit a regularized linear model through augmented QR. Compare predictions with an independent least-squares reference.
Score rolling forecast windows by zone and horizon. Show mean absolute error and the worst observed misses.
Let a reader select one miss and inspect the source counts, coefficients and prediction time. Display a losing model honestly.
Export the prediction table to Parquet and figures to SVG and PNG. Replay the exported files independently.

## 43. Run an API through an upstream failure

Extend the [native server](../../../examples/gateway/server.prpl) and [existing runner](../../../benchmarks/gateway/measure.mjs).
Keep the [browser exercise](../../../examples/gateway/README.md) labeled as a routing simulation.
The current server forwards GET paths, sets a JSON content type and tries primary before backup.
The [earlier measurements](review.md) explain why the current benchmark cannot establish concurrent failover.

Start a local gateway and two independent backends from one packaged command. Bind to loopback by default.
Show upstream health, route revision, open requests, rates, retry count, queue depth, CPU and RSS in a live terminal.
Expose a typed API contract with sample requests, expected responses and a trace viewer.

| Example request | Behavior to observe |
| --- | --- |
| GET /v1/transactions/42 | Typed lookup, original query, correct content type and correlated request ID |
| POST /v1/transfers | Validate an exact amount and persist an idempotency key with the upstream effect |
| GET /v1/events | Receive an ordered stream, disconnect and resume after the last event ID |
| GET /v1/reports/daily | Stream a large report under a byte budget and cancel it midway |
| GET /health and GET /ready | Distinguish process health from traffic readiness |

Keep weighted distribution and priority failover as separate policies. Expose upstream evidence for each decision.
Use per-route deadlines, admission limits, request size limits, connection pools, cooldowns and bounded retries.
Preserve permitted request and response metadata. Check local TLS, access policy, tenant limits and redaction using test fixtures.
A valid live reload drains the old revision. A failed reload keeps every active connection on the last valid configuration.
Keep administration local and separate from public routes. Do not retry writes after uncertain completion without a durable upstream contract.

Trigger loss after the backend confirms in-flight requests. Keep issuing traffic throughout failure and recovery.
Use separate client, gateway and backend journals. Join individual upstream calls to original request IDs and verify response bytes.
For a transfer, confirm one upstream posting after reply loss. Return the stored result for a matching key and body.
Reject different payloads under the same key. Keep ambiguous ordinary writes visible and unreplayed.
Test both upstreams down, slow readers, overload and interrupted streams separately from healthy performance.
Measure throughput, p50, p95, p99, worst latency, outage duration, recovery time, CPU, peak RSS and retained connections.
Apply [the existing gateway targets](qualification.md) to their original workloads. Keep the expanded mixed API workload separate.
Compare matched routes against pinned NGINX and Envoy configurations. Include TLS state, worker limits, logs, buffers and retry settings.
Publish raw samples with independent verification. Refuse rankings where policies, payloads or failure modes differ.

## 44. ESP32-C61 and the embedded library

The existing [ESP32-C3 example](../../../examples/embedded_mcu/esp32c3_telemetry_node.prpl) computes a packet from constants.
The [target mapping](../../../crates/prpl-backend-c11/src/embedded.rs) now emits C61 objects. The [C6 board file](../../../boards/esp32c6_devkitc1.toml) cannot establish C61 wiring.
Start with the [bus inspector](../../../examples/embedded_mcu/bus_inspector/main.prpl) to try the portable package.
Track hardware controllers and their independent tests in [§45](tasks.md).
On this review host, USB showed Silicon Labs CP2102N, 10c4:ea60, with the cp210x driver and host node `/dev/ttyUSB0`.
The passive discovery command `python3 -B scripts/inspect_serial_bridges.py` reads Linux sysfs. It leaves board identity open.

On December 23 at 19:33 UTC the owner identified the USB test board as an ESP32-C61-DevKitC.
In a separate active check the host serial port was idle. The following command used esptool 5.2.0 and the chip ROM.

```sh
esptool --chip auto --port /dev/ttyUSB0 --baud 115200 --connect-attempts 2 --no-stub --after hard-reset flash-id
```

The tool identified an ESP32-C61 revision v1.0, single core at 160 MHz with a 40 MHz crystal.
It reported flash manufacturer `20`, device `4017` and 8 MB capacity. It returned status 0 after a hard reset via RTS.
The check left the installed flash contents unchanged. It did not load a stub or exercise a PRPL image.
The owner confirmed the physical marking DevKitC-1 v2.0 after the ROM check. Use Espressif's [v2.0 guide](https://docs.espressif.com/projects/esp-dev-kits/en/latest/esp32c61/esp32-c61-devkitc-1/user_guide.html).
Its ordering table lists ESP32-C61-DevKitC-1-N8R2 with an ESP32-C61-WROOM-1 module, 8 MB flash and 2 MB PSRAM. That is the expected configuration for this unit.
On December 24 the owner read `ESP32-C61-WROOM-1` on the fitted shield. The v1.0 silicon revision and v2.0 PCB revision refer to separate parts.
These markings and the ROM flash capacity agree with the N8R2 entry. Reserve the module's flash and PSRAM pins. The [authorized boot](c61.md) measured 2,097,152 bytes of initialized PSRAM. Keep the console allocation budget at zero external bytes.
The [v2.0 schematic](https://dl.espressif.com/dl/schematics/esp32-c61-devkitc-1-schematics_v2.0.pdf) shows the default serial console on TX GPIO11 and RX GPIO10.
Keep GPIO12 and GPIO13 for native USB. GPIO7, GPIO8 and GPIO9 are strapping pins. The onboard WS2812B D6 uses GPIO8 and BOOT uses GPIO9.
The [module datasheet](https://documentation.espressif.com/esp32-c61-wroom-1_wroom-1u_datasheet_en.pdf) and the board guide reserve GPIO14 for the PSRAM configuration.
Check module memory, flash layout, reserved and strapping pins, console wiring and the addressable RGB LED.
The [C61 SDK record](c61.md) provides the toolchain, link map, component digests and limits for 44.29–33. Keep this eighth target separate from the seven original presets. Avoid guessing the revision from a USB bridge.

Start with a small portable PRPL hardware interface and a versioned ESP-IDF adapter.
Use the [C61 peripheral inventory](https://docs.espressif.com/projects/esp-idf/en/latest/esp32c61/api-reference/peripherals/index.html) for the actual selected SDK.
Separate SDK-backed firmware from freestanding images. Report the full linked size including runtime, driver and SDK costs.
Expose capabilities, explicit resource ownership, caller-provided buffers, deadlines, cancellation and typed failures.
Share tests across simulated peripherals, target builds and measured board runs. A passing simulation leaves the physical case open.
Prioritize GPIO, monotonic timers, UART, interrupts, PWM, ADC, I²C, SPI, watchdog, settings and sleep.
Include explicit Wi-Fi and BLE profiles. Keep network credentials out of examples and captures. Use isolated test equipment.
Report unsupported peripherals on other boards before linking. Keep destructive flash, reset and electrical tests separately authorized.

### A bench project you can operate

Begin with a console-only firmware, a boot identity frame and a sequence counter. Send a host command to change the sampling interval.
Show an acknowledged command with its effective interval. Reject invalid intervals without changing the last good setting.
Drive the onboard LED only after matching its wiring and protocol. Show button events and a memory high-water mark.
Add an external sensor only with a documented fixture. Label generated samples separately from actual readings.
Stream sequence, uptime, sample, status and checksum to a host terminal. Detect gaps, duplicates and invalid frames.
Disconnect and reconnect the host. Resume at a known frame and distinguish a board reset from a host reconnect.
Feed measured data into the same transformation library as §42. Compare host replay with the embedded fixed-buffer filter.
Measure flash, static RAM, stack margin, heap peak, sample jitter, missed deadlines, UART throughput and frame loss.
Record physical timing only with matching firmware, board revision, transport settings and independent observations.
