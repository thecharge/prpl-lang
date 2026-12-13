# Library effects and test assurance

[All declarations](surface.csv) · [Initial probes](contracts.md#library-surface) · [Follow-up commands](supplement.csv) · [Suite](acceptance-suite.md)

## Coverage of the pinned catalog

| Source | Entries | First pass | Follow-up programs | Live server |
| --- | ---: | ---: | ---: | ---: |
| Core methods and properties | 74 | 74 | 0 | 0 |
| Built-ins | 47 | 26 | 21 | 0 |
| Module members, including types | 102 | 51 | 50 | 1 |
| Total | 223 | 151 | 71 | 1 |

Every listed entry now points to a probe or exercise. This is breadth of investigation.
Some entries share a program. Some probes reference types without creating values.
Each engine still needs the boundary, failure, permission and recovery cases in B06.
Claims about all inputs or actual device dispatch would exceed this evidence.

I used 66 distinct sources for 71 further entries and ran check, VM and native paths separately.
All 71 checks exited zero. The [213 command rows](supplement.csv) preserve failures as well as successes.
The server entry uses the separate [HTTP traffic measurement](runtime-bench.md#live-http-server).

| VM exit | Native exit | Entries | Example |
| --- | --- | ---: | --- |
| 0 | 0 | 42 | Board, ring, layout, ordinary read and write, file walking and search. Some pairs disagree on effects. |
| 0 | 3 | 14 | Native compilation failed for clocks, byte probes, some type references and OS calls. |
| 1 | 3 | 11 | Several file, HTTP and database operations failed in both paths with different diagnostics. |
| 0 | 1 | 3 | The VM passed any, assume and the mocked 201 test. Native tests failed. |
| 1 | 1 | 1 | The catalog's testing.run result field failed in both engines. The corrected test appears below. |

These are fixture outcomes, not counts of distinct defects. A permissive check can hide invalid usage.
The [recorded command rows](supplement.csv) include type names, call shapes and error messages for adjudication.

## Useful behavior to keep

- Both engines returned 8 for the natural record size and 4 for the size field offset.
- Both returned 7 from the board factory, listed the expected file and wrote exactly `abc` through the built-in writer.
- Both matched one line and four bytes for the single-file regex query. The multi-file native run added an extra output line.
- Both produced [12, 24, 36, 48] for the GPU example. Device dispatch needs separate evidence.
- The VM reported 100 runs of the property test. Both test paths passed the snapshot and temporary-directory examples.

Check complete effects before calling a result equivalent. VM info logs went to stdout and native logs to stderr.
That matters when an application pipes its ordinary stdout into another program.
Define the stream contract and test a downstream JSON decoder. Normalize time and trace IDs only after validating their formats.

## The client and server differ

I started a recording HTTP server on a fresh loopback port. Its only response was status 201 with body `fine`.
Python GETs immediately before and after the PRPL calls both reached it and returned 201.
VM and native `http.get` printed 200. Neither request appeared in the [server ledger](paired.csv).
The server implementation passed its own [independent comparison](runtime-bench.md#live-http-server).
Keep that working example and show outbound calls separately until the client reaches the intended peer.

For `db.query("SELECT 7 AS x")` both engines printed `[{ id: 1 }]`.
The parameterized variant printed `[{ id: 7 }]`. Neither result matches the requested field name.
This is a contract check against known SQL semantics. It did not run a real database.
B15b and B16 must compare client results with independent server logs and durable rows.

## A child test that really catches an edit

The [catalog](../../../../crates/prpl-stdlib/src/catalog.rs#L603) names the result field `code`.
The [VM](../../../../crates/prpl-vm/src/builtins_rt/std_calls.rs#L605) writes `exit`.
The [paired trials](paired.csv) show both test paths accepting `exit` and failing the `code` assertion.

Save the following as `child.prpl` and `suite.prpl` in an empty directory.

```prpl
fn value(): int {
    return 7
}
print(value())
```

```prpl
use "std/testing"
@e2e
test "probe" {
    let r = testing.run("child.prpl")
    assert(r.exit == 0)
    assert(r.stdout.contains("7"))
}
```

Run `prpl test --vm`, `prpl test`, `prpl test --coverage` and `prpl mutate` on `suite.prpl`.
Change 7 to 8 in the child only, repeat, restore and repeat again.
For the control, place `value` and a unit test asserting `value() == 7` in the same file.
[All 24 observations](child.csv) include the complete input text.

| Program | VM and native across 7 → 8 → 7 | Coverage | Mutation |
| --- | --- | --- | --- |
| Same file | Pass → fail → pass | 1/1 | 1/1 killed |
| E2E child | Pass → fail → pass | 0/0 printed as 100% | 0/0 printed as 100% |

**Gap 38.** Mutation also exited zero on the already failing baseline in both layouts.
A test that fails before mutation cannot establish that the mutant caused the failure.
The [E2E scenario](../../../specs/package-and-toolchain-ecosystem/spec.md#L149) calls for child coverage and mutation propagation.
Separately, the VM passed the 100-run property case. Native compilation reported an undeclared `prpl_fn_any`.
Fix the result schema, verify a passing baseline, attribute statements by file and run the actual child mutant.
Reject an empty required denominator. Report unmeasured cases separately from complete ones.
Keep the working child behavior check as an example of a meaningful test.

## Replay details

Read [supplement.csv](supplement.csv) with a CSV reader. Replace `↵` with a newline and save `source` as `entry.prpl`.
Use a fresh directory per command. Use `prpl <operation> --level N entry.prpl` or omit the level for test commands.
Send `violet` followed by a newline via stdin. Set `REVIEW_FLAG=violet` and capture stdout and stderr separately.
Supply `tiny` and `files/one.txt` containing `abc` with one trailing newline. Supply `child.prpl` containing `print(7)`.
For snapshots use the header from the tier fixture with filename `entry.prpl`, key `probe / greeting` and value `hello`.
For HTTP replace the recorded port throughout each program with the temporary server's port.
Use a Python HTTPServer on 127.0.0.1. Record method, path and request body before returning 201 with four bytes.
Run a direct Python client without proxies before and after the two GETs. Expect exactly two recorded calls when reproducing this finding.
After a repair expect four and verify all statuses. For mocks, expect zero external requests.

The follow-up keeps the first 400 characters per stream and normalizes temporary build paths in diagnostics.
Command timings here are single observations. They are unsuitable for speed rankings.
The paired controls use the same source format, with separate assertions for status and output.
The initial combined assertion using `and` produced E001. The recorded paired run uses two valid statements.
