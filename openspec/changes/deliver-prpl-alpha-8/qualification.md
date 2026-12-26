# Alpha.8 work order and acceptance

## Active delivery goal

Implement and qualify the complete PRPL alpha.8 change across all 46 sections of the [register](tasks.md).
Keep the beta register independent. Keep every acceptance criterion through final verification.
Passing a component check closes only its corresponding task. Follow the [nine-stage gates](combined-review.md#stage-order-and-acceptance). Continue with independent work within the current stage when a task needs external evidence.
Record regressions, repairs and remaining dependencies here before handoff.
Finish with a clean alpha.8 candidate, complete local rehearsal, verified distribution and matching documentation.
Publication and physical changes need separate authorization.

The [alpha.8.6 delivery plan](alpha86-delivery.md) and [code and test audit](alpha86-audit.md)
record the December 26 findings. Treat the conflicting completion claims in section 46 as
unqualified until the checks in the audit pass. Keep the original scope and the history of those claims.

The [register](tasks.md) tracks work in progress. See [local checks](implementation.md) for the first embedded results.
See the [December 23 review](resolution.md) for the new regression checks, actual differences and recovery evidence.
See [frontend checks](frontend.md) for the released compiler, portal and strict TypeScript comparisons.
See [registry checks](registry.md) for snapshot provenance, editor parity, typed lookups and invoice validation.
See [finance checks](finance.md) for journal entries, rounding, edition checks and sales replay.
See [provider checks](providers.md) for the frozen target matrix, delivery identities and executable math results.
Check the [numerical limits](../../../tests/language/NUMERIC_CONTRACTS.md) before changing any implementation.
See [taxi checks](taxi.md) for fee reconciliation, hourly coverage and forecast errors.
See [time checks](temporal.md) for exact milliseconds, zone data, clock transitions and the Sofia round trip.
See [memory checks](memory.md) for the matrix, native allocation probes, line framing and recovery.
See [worker checks](workers.md) for CPU limits, topology, pool lifetime and deterministic array sums.
See [vector checks](vectors.md) for concurrent reads, durable updates, backup recovery and performance limits.
See [HTTP checks](http.md) for client reuse, reader admission, tracing and the failed throughput target.
See [host checks](hosts.md) for executable inspection, compiler recovery and offline installer tests.
See [buffer checks](buffers.md) for C, C++, Python, Arrow, Parquet and CPU DLPack evidence.
See [tokenizer checks](bpe.md) for the model fixtures, native reloads and measured conversion costs.
See [math checks](math.md) for the precision contract, exact counterexamples and supported host runs.
See [array checks](arrays.md) for symbolic dimensions, layout metadata, empty axes and arithmetic across host and browser runtimes.
See [firmware checks](firmware.md) for the seven MCU computations and the CH32V003 reset image.
See [embedded recovery](recovery.md) for stream processing, a linked RV32 replay and the offline failure and repair.
See [shader checks](shaders.md) for NVIDIA assembly and Vulkan and WebGPU software runs.
See [device groups](groups.md) for host threads, synthetic device failures and pending physical routes.
See [station checks](stations.md) for quoted readings, rolling statistics, spectral analysis, charts and Parquet readback.
See [frame checks](frames.md) for labeled columns, missing values and ordered operations.
See [electricity checks](energy.md) for exact meter totals and [transform checks](transforms.md) for numerical limits.
See [linear algebra checks](linear.md) for solver residuals and matrix reconstruction limits.
See [statistics](statistics.md) for medians, probabilities, standardized samples and fitted lines.
See [interpolation](interpolation.md) for ordered knots, endpoint slopes and range checks.
See [sparse systems](sparse.md) for compressed rows, matrix products and conjugate gradients.
See [spatial queries and images](grids.md) for distances, nearest neighbors, smoothing and connected components.
See [integration](integration.md) for quadrature estimates and scalar differential equations.
See [optimization](optimization.md) for root bracketing, bounded minimization and residual methods.
See [plot checks](plot.md) for scene contracts, decoded PNG pixels and rendering limits.
See [driver checks](drivers.md) for port requirements, ARM and RISC-V linkage and scoped access.
See [control checks](controls.md) for the climate example, keyboard replay, generated tokens and browser measurements.
See [navigation checks](navigation.md) for installation, the browser form, lesson links and JIT limits.
The [review](review.md) records alpha.7 behavior. No release date follows from the number of tasks.

## What to do first

1. Establish §1 identities, fixtures and supported providers. Reproduce the broken operator rows and finish §2.
2. Run the independent failure cases below before building broader features. Give each case its own regression test.
3. Build the language contracts in §3–9 and shared storage in §10, §14 and §16.
   Freeze scalar math semantics in 35.1–6 before writing the corresponding array forms.
4. Prove one full native station analysis in §32 using only its necessary operations. Then cover the remaining §22–25 operations individually.
5. Compare SIMD, CUDA and HIP against the portable baseline. Exercise each eligible host and board separately.
6. Verify §35 math before §36 CPU placement, §37 device groups and §38 assembly decisions. Keep unsupported combinations visible.
7. Build the [five integrated projects](projects.md) in §40–44 alongside their dependencies. Verify the small walkthrough before scaling each workload.
8. Generate guides alongside passing results. Run §39 last, including evidence from §40–45.

Group dependencies identify inputs. A task can start as soon as its specific inputs exist.
A standalone reproduction can start earlier. It leaves the corresponding repair open.
The first analysis is a checkpoint. Every other registered operation still needs its own result.

| Early task | What would resolve the uncertainty |
| --- | --- |
| 10.1 and 11.1 | Compare reported memory with observed allocations. Measure reader overlap and admission wait for the typed route. |
| 12.1–3 | Produce valid Mach-O and PE files. Force a failed rebuild and verify the prior output survives. |
| 13.5 and 20.11 | Account for every RAM section and reserved stack byte in a linked CH32V003 image. |
| 15.1–4 | Isolate the E043 failure. Freeze independently readable models and redistribution terms before compatibility work. |
| 18.1 | Check actual PTX bytes against the exact advertised architecture and version. |
| 28 and 29 | Render working controls and verify navigation with a keyboard and a narrow screen. |
| 34.8 | Change only cache storage in the paired ETL run. Measure the effect on eight workers. |

## First native math program

Use the same seven-element input throughout. Compute twice each x plus y, then take the square root.
Use x = [0,1,2,3,4,5,6] and y = [1,2,5,10,17,26,37].
The intermediate vector is [1,4,9,16,25,36,49]. The final output is [1,2,3,4,5,6,7].
These exact values expose missing tails and misplaced chunks without trigonometric rounding differences.

1. Use 22.22, 22.24, 22.28 and 35.13 for the portable reference. Inspect the linked binary with 35.48–49.
2. Compare the same program on §19 hosts. Record f32 and f64 separately and inspect SIMD loops with §21.
3. Use §36 to vary worker count. Preserve the same answer when only one core is available.
4. Use 26.5 and 27.7 for the intermediate vector. Check square roots on the selected device through 35.55–56.
5. Split after four elements in §37. Confirm both physical devices contributed before accepting a multi-device result.
6. Measure a separate large batch for throughput. Keep seven-element correctness independent from the §38 optimization decision.

## When a task can close

Use the numbered ID, owner scope, linked scenario and one observable result as the unit of work.
Record its prerequisite IDs, changed source, exact command, input digest, expected answer, observed answer and artifact location.
For a product change, first reproduce the failure or missing behavior. Verify the repair and a boundary or rejection case.
After a rejected action, check a valid operation in the same process where applicable.
For a measurement, keep the raw sample set, comparison method and failure threshold.
For a lesson, execute the listed commands from a fresh project. Check copied text, expected output and recovery.
Record each independent blocker under a new ID with a reproducer and owner. Keep its parent open.

For each operation in §22–25, freeze its signature, dtype, allocation rules and support matrix first.
Use a minimal PRPL program with an independent expected value and a generated usage example.
Check compiler metadata, diagnostics, lowering and actual results separately for every promised provider.
If providers need independent changes, split them into linked entries before implementation. Keep the original operation as the acceptance case.
Test unsupported targets explicitly. A successful CPU fallback cannot qualify a requested GPU.
Start with the [individual input and output cases](cases.md). Use the [algorithm comparisons](research.md) to select providers by workload.

## Small independent fixtures

| Case | Expected observation |
| --- | --- |
| 15.15 | In a raw byte model, assign ID 256 to the only merge `a a`. Leftmost merging of `aaa` yields IDs 256 and 97 with spans [0,2) and [2,3). |
| 20.11 | A linked RAM footprint of 2,049 bytes fails the 2,048-byte board budget even if the object compiled. |
| 22.24 | A column [2,3] times a row [4,5] gives rows [8,10] and [12,15]. |
| 23.39 | Two left rows and three right rows sharing one key yield six inner matches. Check all six original row pairs. |
| 24.2 | Rows [0,2] and [1,3] with right side [4,7] give [1,2]. Replacing the second row with [0,1] reports singularity. |
| 24.10 | An unscaled forward transform of [1,0,0,0,0] gives five complex ones. |
| 25 and 32.7 | Map x from 0–10 to 0–100 and y from 0–10 to 100–0. Point (2,3) lands at (20,70). Break the path at a null. |
| 26.5 and 27.7 | With scale 2, x=[1,2,3] and y=[10,20,30], read back [12,24,36]. Verify the guard element past the tail. |

Keep exact results bitwise where specified. For approximate results, freeze tolerances per operation before tuning.
For the small nonsingular f64 fixture, cap the infinity norm of the residual at 32 machine epsilons times the scale.
Use `norm(A) * norm(x) + norm(b)` as the scale with infinity norms. Check zero scale separately.
Keep conditioning, convergence and workspace tests independent. Never loosen a failed bound to admit a faster algorithm.

## Performance gates

Run ten randomized pairs on one host with identical inputs and fixed compiler flags and thread counts.
Keep slow runs and failures. Report individual values, median, spread, tail latency, memory and output identity.
Preserve each [original beta workload](beta.md) and its own scoring rule. These figures are goals.

| Workload | Acceptance |
| --- | --- |
| Gateway | At least 50,000 requests/s. Zero lost requests when the primary fails during 10,000 requests at concurrency 50. Report outage throughput separately. |
| Native HTTP | p99 below 25 ms at 100 clients. Stable gateway live RSS below 32 MiB during repeated outages. |
| Station ETL | 10M rows below 2 s and 16 MiB RSS. Match independent output and the sanitized checksum. |
| Edge | 100 consecutive 1 MiB results. Stable WASM pages from request ten and steady VM RSS below 64 MiB. |
| DBpedia 10K | Under 4 s total and 1.5 s active indexing. At least 360 serial requests/s and 99% recall at ef 64. |
| DBpedia 100K | Upload within 14 s and total within 39.6 s. Peak RSS at most 1.6 GiB. At least 99.7% recall@10 and 360/1,270 requests/s at one/100 clients. |

The combined 100K target takes the strictest limits from A5-403, A5-405, A5-442 and A5-479.
The existing local gate also requires upload below ten seconds. Keep both checks active.
Preserve the nine upload stage timings. Compare against Qdrant 1.16.0 at ef 64 and 128 using the unchanged runner.
Report the ef 64 gate independently. Keep the head-to-head comparison, CPU limits, durability and exact neighbor checks.

## Dependencies that still need proof

- Pin registry and time-zone data, model licenses, numerical library versions and redistribution terms before packaging.
- §19 needs real host installations. §20 needs each board and authorization for physical flashing.
- §21 needs instruction inspection and execution on a compatible CPU or browser.
- §26 and §27 need supported hardware, drivers and toolchains. AMD device nodes alone establish no ROCm compatibility.
- §31.11–14 depends on the corresponding §20 link maps. Label missing physical results.
- §31.17–18 needs §26 and §27 device captures respectively. §31.20 needs §21 instruction evidence.
- §31.21–25 needs the relevant §14–15 consumer and model results. Device stream examples need actual stream completion.
- §33 needs real observers for learner evidence. Keep unavailable studies open.
- §36 needs a real two-socket host. §37 needs distinct device pairs and a mixed-vendor system for their respective claims.
- §38 needs target ABI checks and paired comparisons. Keep assembly disabled when the evidence falls short.
- §40 needs two actual agent sessions and a user-configured provider. A recorded exchange only qualifies replay.
- §41–42 need pinned public data and checked reuse terms. Separate generated scale tests from public record counts.
- §43 needs independent client and backend observations. Keep the existing §11 and §34 service gates.
- §44 needs confirmed board and module variants before electrical tests. Physical changes need separate authorization.
- §45 needs independent bus and host measurements for each physical claim. Record the controller, pins, driver, transceiver and fixture.
  Keep packet validation, object inspection, linked firmware and observed operation separate.

Repeat affected checks after changes to compiler, provider, data, model, board or workload.
Stop at local qualification. This plan authorizes no release or hardware changes. The owner separately designated one [USB C61 board](projects.md#44-esp32-c61-and-the-embedded-library) for testing on December 23. Its ROM answered on the host. The owner confirmed the DevKitC-1 v2.0 and ESP32-C61-WROOM-1 markings. The [console record](c61.md) covers the verified recovery copy and approved UART build. Its boot reported 2 MiB of initialized PSRAM. Restore the original firmware after this test.

The [alpha.8.6 recovery record](alpha86-recovery.md) tracks the later release authorization, tests and remaining blockers.
