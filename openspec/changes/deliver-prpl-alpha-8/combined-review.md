# December 23 combined review

The combined report replaces the four earlier reports as the order of work. Its measurements and reproductions refer to the alpha.7 Linux build at `058595f`. Use the [task register](tasks.md) for current status. Existing evidence stays attributable to the tested build and must be repeated after changes to its inputs. Keep all stage 2 findings in local review until fixes ship. Keep the work local. The owner separately provided one USB ESP32-C61-DevKitC for testing. See the [physical device record](projects.md#44-esp32-c61-and-the-embedded-library) for observed identity and outstanding checks.

## Stage order and acceptance

All findings belong to alpha.8. The nine stages below supersede earlier sequencing, including suggestions within individual reports. Start each stage only after recording the preceding gate on the tested inputs. The existing 45 sections remain in scope. Prior implementation and measurements predate these gates. A checked component or a comparison harness alone cannot close a stage. Keep all stage 2 details and evidence out of public issues until a fixed release ships. Run continuous integration through the local review and delivery commands. GitHub Actions and publication remain outside this authorization. Access to the designated test board covers identification and testing. Preserve its recoverable state and obtain image approval before writing firmware as specified in 44.34 and 44.35.

| Stage | Report IDs | Required evidence before advancing |
| --- | --- | --- |
| 1 Trust | TST1 TST2 TST3 TST4 TST5 TST6 TST7 TST8 TST9 TST10 TST11 TST12 TST13 PRF1 PRF2 PRF3 PRF4 R1 R21 | 1.51, 1.226–246 and 1.282–283. Show each testing and proof defect failing on the pinned release and passing after correction. Exercise the local review command on both engines, generated programs and actual collection growth. Demonstrate that it detects failures. |
| 2 Security | SEC1 SEC2 SEC3 SEC4 SEC5 SEC6 B1 R2 B12 R14 OBS2 T1.1 | 1.218–225, 1.259, 1.269–270 and 1.284. Reproduce each failure privately, verify enforcement, recovery, nested validation and the compiled request. Check the documented permission boundary. |
| 3 Decisions | T1.2 T4.12 MIS6 MIS7 PKG8 | 1.285–286. Write the four language rules, optional call-site marker and remaining choices in [SPEC.md](../../../tests/grammar/SPEC.md) before relying on them. |
| 4 Correct results | B2 B3 B4 B5 B6 B7 B8 B9 B10 B11 B13 R3 R4 R5 R6 R7 R8 R13 R15 R16 R18 T1.1 T1.2 T1.3 T1.4 T1.5 T1.6 T1.7 T1.8 T1.9 T1.10 T1.11 T2.1 T2.2 T2.3 T2.4 T2.5 T2.6 T2.7 T2.8 T2.9 C1 MIS2 MIS3 MIS4 MIS5 MIS9 | 1.287 and the [engine register](resolution.md). Require zero R1 differences, including independent fault expectations, cleanup, source location, value updates and cross-backend checks. |
| 5 Checker | T3.1 T3.2 T3.3 T3.4 T4.1 T4.2 T4.3 T4.4 T4.5 T4.6 T4.7 T4.8 T4.9 T4.10 T4.11 T4.12 T5.1 T5.2 T5.3 T6 C2 C3 C4 C5 C6 C7 C8 C9 MIS1 | 1.288, [types](types-review.md) and [cycles](cycles.md). Verify the reports' valid and invalid programs, editor recovery and every example. Recheck the safety of the formatter. |
| 6 Projects | PKG1 PKG2 PKG3 PKG4 PKG5 PKG6 PKG7 PKG8 PKG9 PKG10 PKG11 OBS1 OBS3 OBS4 OBS5 OBS6 OBS7 OBS8 OBS9 OBS10 OBS11 | 1.247–268 and 1.289. Execute a multi-package build, tests, lock and request trace in one fixture. Verify inherited grants and configuration, fault recovery and trace correlation. |
| 7 Memory | R31 R25 R20 R11 R24 R17 R22 R23 R32 R28 R33 R9 MIS8 | 1.290–291 and the [storage register](optimizations.md). Require R1 and R21 with each change off and on. Retain all targets and apply the final cost model after layout changes. |
| 8 Speed | R26 R27 R34 R35 R10 R12 C10 | 1.292–293 and the [matched lab](orders-lab.md). Require R1, every speed target and no benchmark regression, one change at a time. |
| 9 Size and release | R29 R30 R36 R19 | 1.294–300 and section 39. Require matching Unicode mappings, measured compiler choices, the shared stack with a fixed bound, one current version and documentation matching executed behavior. Finish local qualification last. |

Stages 7 and 8 require distinct comparisons for individual changes, even when two decisions share a pass. Track each input, compiler identity, selected path and output. Correct a regression before accepting another change. In stage 1 the R1 and R21 guards must detect discrepancies. Preserve any observed language or storage failures for correction at their assigned gates. A detected failure never counts as passing that workload.

### What overlaps

- SEC3 extends 1.37 beyond the existing local capability type checks to malformed or unreadable roots and imports on all command paths. SEC1 and SEC4 require per-edge information. The alias checks in 7.14–7.15 alone do not establish this.
- TST8 measures PRPL statement coverage by source file. Task 39.18 measures implementation coverage. A green result in either cannot establish the other.
- PRF2 uses 1.51. A satisfiable input domain does not establish a loop bound, and a valid bound does not establish a reachable assertion.
- OBS6 and OBS10 extend 11.22–11.23. A successful export to a collector does not establish the format of a local file or stream. Compare unrelated requests as well as continued traces.
- MIS3–MIS4 are semantic requirements alongside R10. A faster search must pass Unicode, invalid input and fallback checks. MIS8 belongs in the R9 charge comparison after layout changes.
- The [engine register](resolution.md) maps all R IDs and B findings. B11 includes repeated generator reads, the maximum inclusive endpoint, record key reads, deferred return faults, error printing, float formatting, CSV BOM, memory counts and source lines. Tasks 1.19, 1.21, 1.23, 1.50 and 1.52 retain the additional loop, cleanup, provider and HTTP probes.
- R25 is part of R31. R36 requires working shared stacks and compiler-reported worst-case bounds in alpha.8. Task 1.115 covers the initial research only. Retain the tighter storage and speed thresholds, the paired native reference and the requested compiler comparisons. No Blood run is required.

## Binding language decisions

Use elementwise arithmetic on lists and arrays. Join by spread. Guard an optional against null before comparing its value. Require explicit `any` for heterogeneous lists. Require an error fallback to match the successful type. Allow `inc(r)` and `inc(mut r)` only for a mutable binding passed to a mutable parameter. The December 23 clarification forbids naming one binding in two mutable positions in the same call. These decisions govern the examples and migration checks.

## Evidence

Use independent positive, negative and recovery observations for each task. Preserve source, input, engine, compiler mode, expected result and observed outcome. An unchecked task remains a requirement even when an alpha.7 probe passes on one newer path. Record later receipts here or in the linked registers. Keep distribution qualification in section 39.

See [Trust evidence](trust.md) for the scope checks, proof controls and test runner findings.

On December 23 the local Trust gate passed at 18:31 UTC. [Trust evidence](trust.md#inventory-and-growth-replay)
records compiler identities, the full comparison and its retries. The register
then had 1,104 of 1,501 tasks checked.

On December 23 the [private Stage 2 gate](security-review.md#combined-stage-2-gate-on-december-23)
passed together with the Trust replay. The register then had 1,118 of 1,501
tasks checked. Stage 3 records the language choices in the normative grammar.
Qualification requires the subsequent gates and section 39.

## Stage 3 decision record on December 23

The local specification gate passed for 1.285 and 1.286. This records the
rules and runs examples against them. The implementation failures below
remain open under their own tasks. [SPEC.md](../../../tests/grammar/SPEC.md)
is normative. All ten choices reflect the user's answers. The last five
were confirmed on December 23. The owner chose locked member sources in
place of the provisional live-edit rule.

| Decision | Rule | Boundary and check |
| --- | --- | --- |
| T1.2 arithmetic | S-TYP-33, S-TYP-35, S-VAL-9 | Pairwise arithmetic, shape checks and spread joins on dynamic lists and fixed arrays |
| T5.1 comparisons | S-TYP-12 | A null test guards an optional. A value comparison alone cannot narrow it. |
| Mixed lists | S-TYP-8 | A typed binding or parameter supplies `any`. Reject an untyped mixed literal. |
| T7.7 fallbacks | S-ERR-3 | A fallback fits the successful type. A terminating handler leaves the path. |
| T2.2 arguments | S-VAL-5 | Both spellings take mutable bindings. A marker cannot turn a literal or fixed binding into one. |
| T4.12 local names | S-VAL-1, S-DIA-2 | E014 on a second binding in one block. An inner block can shadow a name. |
| MIS6 zero | S-TYP-25 | Preserve the escaped character through the following text. Reject unescaped controls. |
| MIS6 numbers | S-TYP-25 | Reject a JSON string as an integer while preserving explicit conversion from plain text. |
| MIS7 keys | S-MEM-14 | Ascending UTF-8 bytes for visible text keys, including after replacement and reinsertion. |
| PKG8 edits | S-PKG-17, S-PKG-23 | Verify members and external dependencies from both root and member commands. E033 persists until the source is restored or the root lock is refreshed. |

[JSON values](https://www.rfc-editor.org/rfc/rfc8259#section-3) distinguish
numbers from strings. [Section 7](https://www.rfc-editor.org/rfc/rfc8259#section-7)
allows escaped control characters in strings. The conversion and workspace
policies are PRPL decisions.

Under `target/review.TsZHX7m9`, `decisions-final.log` records 30 code blocks
with both grammar checkers, 25 negative examples, the new value fixtures,
262 rules against 134 requirements, and a passing scope and OpenSpec check.
`decisions-digest.log` verifies successful writes, failures and preserved file
contents on the VM and instrumented C after replacing the void/text fallback.
`decisions-api.log` and `decisions-live.log` record both engines and nine HTTP
responses for the guarded Tasks API. Its shipped copy matches. The four
native scope tests passed both engines and both memory backends, plus
sanitized execution in `decisions-scopes2.log`. The previous shell excerpt
included an incomplete trailing GCC invocation. The corrected replay passed.

`tests/hooks/test_types_review.py` now has `ValueRules` and `DataRules`.
The initial `decisions-contract.log` and `decisions-data.log` show 16 and
six failing subcases. These include the literal list addition, the optional
guard, the mutable call example from S-VAL-5 and the new JSON rules.
`decisions-remaining.log` also shows nested shadowing returning the expected
2 then 1 on all three paths. Use these cases for implementation acceptance.

`tests/hooks/test_project_rules.py` tests PKG8 and PKG9. A workspace member
and an external path dependency were edited separately. `decisions-lock.log`
shows E033 for both with `lock --frozen`. Ordinary root and member runs
executed both edits. The member also wrote a second lock. The initial four
failed checks in `decisions-project.log` remain project work. The register
has 1,120 of 1,501 tasks checked at this gate.

At 21:04 UTC the owner confirmed T4.12, both MIS6 choices and MIS7,
and required a root lock refresh for member edits too. The new S-PKG-23
and project tests cover the entry package, another member and an external
path. `decisions-locked.log` passed both grammar checks, traceability, gate
wiring, scope, strict validation and both diff checks, then reported 25
failed checks in the project suite. This is the baseline for 1.254 and
1.255. Implementation stays open under stage 6.
