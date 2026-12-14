# Alpha exit evidence and beta decision

[Gap register](beta-readiness.md) · [Benchmark protocol](beta-benchmark.md) · [Requirement index](requirements.md)

**Alpha owns fixes and completion of the promised features. Beta owns polish, regression checks and publication of reproducible evidence.**
The existing [task numbers](../tasks.md) remain the tracking references.
The headings below assign proposed acceptance work to phases without editing the change.

## Conformance

I copied the [frozen fixtures](../../../../prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance) and [runner](../../../../scripts/run_conformance.py) into a temporary tree.
The runner expects `target/debug/prpl`. I pointed that path to the verified alpha CLI.
A copy matters because plain `fmt` can rewrite its inputs.

**160 of 167 passed.** The [verification spec](../../../specs/verification-testing-and-appsec-pipeline/spec.md) calls for full conformance.
Keep all seven results in the history. Assign each a current expected behavior before claiming closure.

| Fixture | Observed failure | Alpha action |
| --- | --- | --- |
| `pkgs/private/main.prpl` | Run succeeds despite E002 from check. | Repair the package boundary across commands. |
| `lvl_gate` | Level 1 accepts enum. | Reconcile the [earlier scenario](../../../specs/compiler-frontend-and-pir/spec.md#L24) with [explicit Level 1 support](../../../specs/compiler-frontend-and-pir/spec.md#L104). Preserve a negative Level 2 case. |
| `sec_scan` | E035 appears with different wording. | Pin the code and recovery behavior. Record the approved copy change separately. |
| `tool_fmt_bad` | Plain fmt exits 0. | The original input with `fmt --check` returned 1 and “not canonical”. Test both modes separately. |
| `tool_fmt_ok` | Plain fmt omits “canonical”. | The original input with `fmt --check` returned 0 and “canonical”. Verify idempotence too. |
| `settings_profile` | Expected two-span summary absent. | Check the actual trace, destinations, counts and drops before deciding whether wording alone changed. |
| `settings_stream` | Expected program span text absent. | Parse each record and check root, parent links and encoding. Preserve stderr contracts. |

I separately replayed all 127 `run` cases from another copy, preserving header levels, arguments and working directories.
All 127 matched on stdout bytes and exit status. Fifty pairs exited zero. Twelve pairs differed on stderr.
This includes the incorrect private call. Agreement alone cannot establish correctness.
The remaining 40 cases exercise other commands. They did not receive this differential replay.

## Service contracts

**Alpha tasks 1.1–1.4 and 2.1–2.4.** The [catalog](../../../../crates/prpl-stdlib/src/catalog.rs#L410) already advertises several HTTP methods.
The [native implementation](../../../../crates/prpl-backend-c11/c_src/std_system.c#L233) defaults GET to status 200 and body `ok`.
The adjacent database path constructs an ID row. These responses cannot establish connectivity or persistence.
Three route tests passed per engine. The workspace also includes a live plain HTTP server test.

Resolve these decisions before exposing stable APIs.

- Distinguish mock, live and unsupported modes. Refuse unavailable effects. Keep unit isolation and test unmocked calls explicitly.
- The [HTTP](../specs/http-and-tls/spec.md) and [SQL](../specs/sql-database-drivers/spec.md) deltas assign E040 to taint.
- The [catalog](../../../../docs/guides/diagnostics.md) assigns E016 to taint and E040 to coverage. The [runner](../../../../crates/prpl-test/src/runner.rs#L808) emits E040 for coverage.
- Keep existing diagnostic identities. Align direct calls, wrappers, editor guidance and machine-readable output.
- Choose one TLS configuration contract. The HTTP delta mixes PEM values and file paths.
- Define timeout scope, redirect policy, cancellation, body limits and error types. Separate variable headers from stable response bytes.
- Specify migration from connectionless SQL and `fs:write` to connection handles and `db = true`. Define file and network permissions separately.
- Pin row shape, nullability, integer width, decimals, blobs, duplicate columns, transaction failures and closure after errors.
- Make the live PostgreSQL run mandatory for a supported driver. Task 2.4 calls it optional while the delta specifies a live scenario.

Exercise VM and C11 against the same controlled local fixtures.
Capture server observations, persisted rows after reopen, rollback, disconnect and resource cleanup.
Benchmark construction, steady-state requests, rejected requests and shutdown separately. Repeat with sanitizers outside performance runs.

## Delivery and debugging

**Alpha tasks 3.1–3.3 and 5.1–5.3.** I tried the target guide’s hello program using Zig 0.14.0.
These single observations include compiler startup and whatever caches existed. They measure application builds only.

| Target | Observed result | Remaining proof |
| --- | --- | --- |
| Linux x86-64 | Local archive verified, VM and native hello worked. Static hello measured 58,832 bytes. | Clean local build directories and matching artifact hashes. |
| Linux AArch64 | 12.37 s, 63,224-byte static ELF. QEMU printed Hello, PRPL! | Install the actual compiler and both tools on target. |
| Windows x86-64 | 12.67 s, 183,296-byte PE32+ application. | Run it, then test PowerShell install and tool parity. |
| macOS AArch64 | Exit 3 in 0.35 s. Generated C called undeclared `strncasecmp` in header handling. A zero-byte output remained. | Fix the documented cross-build path. Verify native Apple Silicon installation and atomic output. |

Reproduce the macOS failure with `prpl build --target macos-aarch64 examples/01_hello.prpl -o hello-mac`.
Check why a hello program compiles HTTP parsing code. Keep TLS and SQLite out of unrelated artifacts.
The installer spells the platform `macos-aarch64`. The [release delta](../specs/multi-platform-releases/spec.md) uses `macos-arm64`.
Use an explicit mapping and give macOS a named build and smoke step.
Verify every archive contains all three executables, help, license, checksums, SBOM and provenance.
Test bad downloads against an existing working installation. Keep that installation intact.

For debugging, compare source lines, stacks, locals and stepping between VM and native sessions.
Use the [line 12 scenario](../specs/native-dap-and-registry/spec.md) plus a multi-file application and a generated-code fault.
Verify termination, restart and disconnection without leaving child processes.

For packages, record the trusted signing identity and key rotation procedure.
Exercise first fetch, conflicting versions, frozen offline rebuild, modified content, stale metadata and revoked signatures.
Repeat from an empty cache. Include a release rollback drill and a previous-alpha consumer.

## Hardware

**Alpha tasks 4.1–4.3.** The standalone Cortex-M4 build produced an ARM relocatable object.
The embedded suite passed symbol checks and ARM and RISC-V QEMU runs.
These checks do not establish boot, peripheral timing or physical resource use.

At Level 3, example 27 emitted `kernels_saxpy.spv` and `kernels_vec_mul.spv` from the requested `kernels.spv` path.
Both had SPIR-V 1.3 headers. No physical GPU execution was measured.
This session exposed no DRI, NVIDIA or conventional USB serial device paths.

The [hardware delta](../specs/hardware-hil-validation/spec.md) requests tolerance and exact parity in different places.
Specify exact integer results, the floating error formula, NaN handling and the existing 1e-6 threshold.
Record actual driver, adapter, firmware, kernel hash and readback. Flag software fallback explicitly.
The example directory has four board programs for seven declared presets. Publish the mapping and per-board evidence.

## External validation

**Alpha task 6 preparation and execution. Beta confirms the polished journey.**
The [existing model harness](../../../../benchmarks/constrained_decoding/run_benchmark.py) passed 50 of 50 authored references in oracle mode.
It checks VM stdout. Four template families produce the 50 tasks.
A constant-output solution can match a single expected line without building the requested function.

Keep the pinned 50 and report both models separately. Freeze prompts, grammar, model hashes, decoding parameters and timeouts.
Record first responses, failed generations, compiler diagnostics and latency. Score `check` and `test` as specified.
Add separate unseen inputs and application tasks. Keep the original denominator and the 80% target visible.

The [learner protocol](../../../../docs/studies/USABILITY_STUDY_PROTOCOL.md) still lists five pending sessions.
Repair Chapter 5 first. Record independent completion, time, interventions, wrong turns, diagnostic recovery and confidence.
Keep the four-of-five criteria at 15 minutes and two hours. Publish anonymized results and unresolved friction.
No human or model outcomes were inferred from this review.

## Release decision

Alpha should close the gap register and capture one baseline per supported target.
Beta should tune latency, diagnostics, accessibility, examples and presentation against those baselines.
For tasks 7.1–7.2, regenerate the site and demos from the exact candidate. Recheck all links and documented workflows.
Keep the original local release checks, including dependency review, mutations, sanitizer runs and publication dry run.
Use the [observed ledger](verification.md) to distinguish completed checks from outstanding evidence.
A failed or missing mandatory row keeps the candidate open. Never average failures into a readiness percentage.
