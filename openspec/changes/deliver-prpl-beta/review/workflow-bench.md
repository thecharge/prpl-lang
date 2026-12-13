# From installation to a second developer

[Review](beta-readiness.md) · [Acceptance suite](acceptance-suite.md) · [Fixtures and commands](replay.md)

The strongest demo starts with a working package, changes its behavior and catches the regression.
A second developer should then reproduce the fix from the archive and lockfile alone.
The following rehearsals used isolated directories, local archives and temporary registry folders.
No published registry or hosted release changed.

## Installation and identity

I installed the Linux x86-64 archive and ran the installed executable outside the repository.
The installer wrote `bin/prpl` and `share/man/man1/prpl.1`. The two companion tools have separate local archives.
Appending one byte to the archive caused exit 1. The previous binary digest remained unchanged.
The starter passed check, VM execution, its native test and a native build.
Both greetings matched. The test duplicates production code, so keep [gap 06](experience.md#first-program) open.

**Gap 32.** All eight local files matched the checksum list. Three of four provenance subjects matched.
The WASM bundle has SHA-256 starting `52fbb20a`. Its subject specifies `80868db8`.
The statement names revision `ad827d13`. The reviewed checkout starts at `491479d3`.
[Full digest comparison](subjects.csv) records the local files. It cannot establish when or where they changed.
[SLSA provenance](https://slsa.dev/spec/v1.1/provenance) identifies build outputs through subjects.
Bind every delivered artifact to the intended source and trusted builder. Verify subject bytes after the final packaging step.
Rebuild independently and install the candidate. Keep label, digest and authenticity checks separate.

## Package resolution

The [payments example](../../../../examples/21_payments_workspace/) is a strong starting point for package documentation.
It combines business rules, a dependency diamond, an allowlist and a project dictionary.
The [journey log](journeys.csv) includes commands, exits, timing, stdout digests and abbreviated output.

| Action | Observed outcome | What that establishes |
| --- | --- | --- |
| Regenerate offline, verify frozen, run strict audit and emit CycloneDX | Stable root lock with three packages. All four workspace packages appeared in the bill of materials. | Package counts and names agree with the workspace. Check dependency edges and artifact digests separately. |
| Execute app on VM and native | Both printed gross 125050, score 65, approved true, net 124737. | Identical output digests on this input. |
| Build frozen offline from root and member | Both returned E033. Creating a second lock inside app allowed a frozen build with the same result. | Gap 05 has a reproducible recovery. Use one authoritative lock for both paths. |
| Add one cent inside money | Frozen verification rejected the changed tree with E033. It preserved the lock. Restoration passed. | A real dependency edit was detected. Money is both direct and transitive here. |
| Replace MIT with GPL-3.0-only inside money | Strict audit returned E052 and exit 1. Restoring MIT passed. | The workspace policy has an observable effect. |

I also reran `cargo test --locked --offline -p prpl-pkg --tests -- --test-threads=1` in a separate target directory.
All **29** integration tests passed. These repeat part of the workspace run.

| Harness | Passed | Examples of covered behavior |
| --- | --- | --- |
| [Git hydration](../../../../crates/prpl-pkg/tests/pkg_git_hydration_e2e.rs) | 3 | Resolve local repositories, cache and lock, detect a newer release. |
| [Loader and manifest](../../../../crates/prpl-pkg/tests/pkg_loader_and_manifest.rs) | 5 | Visibility, cycles, licenses, metadata, memory contracts and capability attenuation. |
| [MVS, fetch, lock and version](../../../../crates/prpl-pkg/tests/pkg_mvs_fetch_lock_version.rs) | 10 | Minimal versions, parallel majors, mirrors, freezes, offline cache, release policy and change classification. |
| [Field coverage](../../../../crates/prpl-pkg/tests/pkg_unit_coverage.rs) | 11 | Exact diagnostics, invalid combinations, policy inheritance and public contract differences. |

These tests explain why package primitives deserve credit. CLI failures identify where to join those primitives together.
Repeat resolution using the packaged client and a disposable signed index before claiming consumer readiness.

## Package graph scale

I built four disposable workspaces with one app, N−2 direct dependencies and one shared leaf.
The app has no direct edge to the leaf. The manifests use local path dependencies.
Each package exports one small function. This isolates package graph and filesystem work from network and compilation costs.

The [108 observations](graphs.csv) include initial creation, verification, resolution, audit, SBOM, a leaf edit and recovery.
The table reports median [minimum–maximum] milliseconds from five repeated launches after one warm-up per cell.
The [fixture](replay.md#package-graph) pins CPU 10 and keeps the command order fixed. These are exploratory timings.

| Packages | Frozen offline | Resolve offline | Strict audit | CycloneDX |
| --- | --- | --- | --- | --- |
| 4 | 11.0 [9.3–14.7] | 11.4 [11.0–12.1] | 14.4 [14.0–16.3] | 14.9 [13.9–15.3] |
| 32 | 18.4 [17.5–19.8] | 19.4 [18.0–22.2] | 35.9 [34.2–36.9] | 37.1 [35.9–41.6] |
| 128 | 48.8 [48.2–52.8] | 51.3 [50.8–57.4] | 123.5 [115.0–133.4] | 122.5 [117.0–133.3] |
| 512 | 171.3 [145.5–181.8] | 196.6 [183.8–204.9] | 490.2 [434.0–508.6] | 485.5 [442.1–513.5] |

Every graph preserved its lock digest, including after a rejected edit.
Changing the shared function from 7 to 8 triggered E033 at all four sizes. Restoring it recovered verification.
Every bill listed the expected package names exactly once, including all 512 names at the largest size.
This supports a concrete claim about local path workspaces. It leaves network resolution, graph depth and simultaneous updates open.

## Package delivery

I used `prpl init journey` and the local form of `publish` with `--branch main`.
The first run requested author metadata with E050. After adding it, E054 identified duplicate `greet` declarations.
Renaming the copied test helper allowed packaging. That edit only unblocked the rehearsal.
The extracted archive ran and its copied test passed. It also included the previous local executable `hello`.

**Gap 33.** With no signing key, `--require-signature` returned E050 but left `journey/0.1.0/artifact.tar.gz` behind.
A separate local registry accepted the unsigned digest mode.
Changing `Hello,` to `Welcome,` and repeating version 0.1.0 succeeded. The tree digest changed from `043a552d5d92` to `3e22863f4492`.
The archive bytes changed too. This concerns the [local writer](../../../../crates/prpl-cli/src/commands_dev.rs#L486).
No evidence here establishes remote behavior.

Adopt immutable published versions per [SemVer rule 3](https://semver.org/).
Build from an extracted package in a clean directory, as [Cargo package verification](https://doc.rust-lang.org/cargo/commands/cargo-package.html) does.
Check the declared file list, source digest, signature, bill of materials and tests before exposing any version.
Stage into a temporary directory. Reject conflicting content and keep the last accepted version readable through interruption.
Exercise retry, concurrent writers, consumer cache refresh and rollback. Publish changed bytes under a new version.

## Spelling and safe edits

[Quality results](quality.csv) preserve line and column, file digests and the before-and-after values.
On two hand-written files, JSON located all eleven seeded occurrences at the correct byte offsets.
One fix corrected all eleven across Markdown prose, documentation comments, ordinary comments, snake case and camel case.
The second pass changed zero bytes. The VM printed 7 and the protected string `teh`.
Inline code and fenced code remained unchanged.

**Gap 34.** A second clean program printed 3. After `prpl spell --fix` it printed 4.
Both runs succeeded. The edited program also passed `prpl check`.

```prpl
let input = 1
let inpt = 2
print(input + inpt)
```

The [fix path](../../../../crates/prpl-cli/src/commands_audit.rs#L84) rewrote both occurrences of `inpt` to `input`.
The new binding shadowed the original. Use a resolved symbol rename that preserves every use and export.
Refuse ambiguous or colliding edits without touching any file. Keep safe prose edits and show the proposed identifier change.
Add a two-package caller, shadowed locals, Unicode and an interrupted write to the regression set.

**Gap 35.** A project dictionary accepted `calcluate`, extra words accepted `recieve` and ignore accepted `inpt`.
A generated path and an inline suppression also stayed silent.
The CLI reported the forbidden `user` and the misspelled `performace`.
The stdio language server reported `calcluate`, `recieve`, `inpt` and `performace`, with four quick fixes.
Replacing the buffer with `print(7)` cleared diagnostics. Both [diagnostics](../../../../crates/prpl-lsp/src/features.rs#L93) and [actions](../../../../crates/prpl-lsp/src/features.rs#L306) use defaults.
Resolve one effective configuration per document and compare exact ranges, edits and suppression decisions across surfaces.

I ran [six separate directory scans](spelling.csv) with `prpl spell --json .`. Subdirectories overlap.

| Directory | CLI files counted | Warnings | Files with warnings | Interpretation |
| --- | --- | --- | --- | --- |
| examples | 65 | 527 | 47 | Frequent tokens include res, acc and truthy. |
| docs | 42 | 159 | 32 | Built, division, KiB and concurrency appear repeatedly. |
| web | 0 | 0 | 0 | No evidence about rendered website text. |
| payments workspace | 4 | 0 | 0 | Project configuration gave a clean run. |
| HTTP service | 1 | 19 | 1 | All reports concern res, addr or Resp. |
| Memory demonstration | 1 | 2 | 1 | Both concern res. |

These counts measure review workload. They are not confirmed spelling errors.
A missing target also returned success with zero files. Use an expected file manifest for quality checks.
Review technical vocabulary once. Measure false alarms against human labels and missed errors against seeded changes.
Extract visible text for site checks. Keep the [visual and wording review](experience.md) separately.

## Test runner and docs

A three-tier fixture selected one unit, one integration and one E2E test separately.
Changing the snapshot produced F001 with a useful diff and preserved the original hash.
Removing its input failed integration. Restoring each input recovered the suite.
The formatter rejected noncanonical spacing, then converged. The diagnostic fixer repaired E003 by inserting `mut` exactly once.

The HTTP example passed three VM tests and three native tests. Coverage reported 5 of 11 statements.
Two eligible mutants died. Two exclusions named the socket entry point. The [live test](runtime-bench.md#live-http-server) independently exercised that path.
Fuzz mode reported zero crashes. [The command](../../../../crates/prpl-cli/src/commands_test_doc.rs#L52) passes seed 1 and count 50.
Repeated launches measure command costs. They do not increase the diversity of the corpus.

**Gap 36.** `test --ci --tier e2e` on the HTTP fixture exited zero with zero tests.
`test --vm --tier bad` on the three-tier fixture ran all three.
[Selection](../../../../crates/prpl-cli/src/commands_test_doc.rs#L40) falls through on unknown tier names.
[Reporting](../../../../crates/prpl-cli/src/commands_test_doc.rs#L114) prints both memory backends unconditionally in the VM path.
Enforce a nonempty named selection, explicit bad-flag failure and a separate receipt for each actual backend.

The documented test in [the replay notes](replay.md#tests-and-documentation) generated five files.
Breaking its assertion failed generation with E037. Editing the generated knowledge base failed drift checking.
Regeneration restored a clean check. A source containing only unannotated tests generated two files from zero doc tests.
Enforce the expected lesson IDs before accepting generation. Run the ordinary test suite separately.

## Debugging

Fourteen DAP requests completed, including breakpoint, stack, variable, evaluation, step, continue and disconnect requests.
The final output was `sum=42`.
**Gap 37.** At the line 2 breakpoint, the adapter already showed `total=42` and the line 4 record.
[Launch](../../../../crates/prpl-lsp/src/dap.rs#L166) runs the program and stores its globals before processing the stops.
Keep the working protocol. Verify live state with an input that changes after the first stop.
Keep later variables unavailable and later effects pending until execution resumes.
Repeat with native source maps, loops, error unwinding and a second file.

## Tool timings

[Raw samples](tools.csv) cover 22 cases, three warm-ups and 30 measured launches each.
The table reports process elapsed milliseconds, including output capture. Validation happens after timing.
Order changed each round with seed 384 on CPU 10. Caches remained warm. Each install used a fresh prefix.
This is one shared Linux machine. Use these values to design repeat runs.

| Operation | Median ms | Q1–Q3 ms |
| --- | --- | --- |
| Install local archive | 443.476 | 416.669–455.192 |
| Verify frozen lock offline | 10.595 | 9.702–11.657 |
| Strict audit | 15.876 | 14.323–17.572 |
| Emit four-component SBOM | 15.799 | 14.225–17.027 |
| Spell 100 clean files | 11.501 | 10.078–12.471 |
| Spell 100 files with one typo each | 11.668 | 10.167–12.977 |
| Spell 1,000 clean files | 24.986 | 23.083–26.558 |
| Spell 1,000 files with one typo each | 31.325 | 28.590–33.503 |
| VM unit tests | 10.583 | 9.700–11.869 |
| VM three tiers | 9.567 | 8.685–10.928 |
| Coverage | 11.097 | 10.341–12.098 |
| Mutation | 12.005 | 10.906–12.819 |
| Fuzz command | 9.572 | 8.683–10.324 |
| Profile slots | 10.393 | 9.573–11.480 |
| Format check | 9.596 | 9.281–10.485 |
| Security check | 10.079 | 8.882–11.052 |
| Signature | 9.619 | 8.898–10.469 |
| Reachability | 9.746 | 8.647–10.243 |
| AST JSON | 9.446 | 8.566–10.749 |
| Version JSON | 12.310 | 10.894–13.280 |
| Configuration JSON | 8.578 | 7.848–9.653 |
| Diagnostic catalog | 9.445 | 9.041–10.128 |

The clean spell cases returned zero. Seeded cases returned one and reported every intended span in every round.
All remaining commands returned zero. The measured install digest matched the tested executable every time.
