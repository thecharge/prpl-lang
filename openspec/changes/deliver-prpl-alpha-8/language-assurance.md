# Language and editor assurance

I inspected local revision `e8763bfa`. These are open findings and proposed tests.
None of these rows establishes a passing release.
The check numbers match section 48 of the [delivery tasks](tasks.md).

## Evidence required for each task

Record a failing witness before changing behavior. Include both streams, exit status, source location and exact edit or result.
Restore the valid fixture and verify recovery through the packaged consumer.
Keep the source revision, compiler and fixture hashes, commands, targets and raw results together.
Link fresh evidence beside the corresponding task before marking it complete.
Run each case in the affected unit, integration and end-to-end suites. Keep existing independent gates.
Use isolated copies for mutations. Keep the candidate unchanged and disable native caching for language cases.
Keep the CLI, browser and direct library paths separate when reporting results.

## Reproduction paths

- Use [native protocol tests](../../../crates/prpl-lsp/tests/lsp_jsonrpc.rs) and [the extension host](../../../editors/vscode-prpl/tests/extension-host.cjs) for edits. Apply returned edits and compare complete sources.
- Verify [LSP synchronization](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_didSave), [rename](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_rename), [initialization](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#initialize) and [shutdown](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#shutdown) against recorded frames.
- Compare [the knowledge base](../../../docs/kb.json) with [its curriculum](../../../docs/books_doc_test.lessons.toml) and the [published lesson](../../../site/PRPL-Syntax.html).
- Use [the retry witness](../../../crates/prpl-expand/tests/decorator_witness.rs), [solver witnesses](../../../crates/prpl-backend-smt/tests/proof_witness.rs) and [LLVM witnesses](../../../crates/prpl-backend-llvm/tests/ir_witness.rs). Record generated code and executed results.
- Run [the spelling inventory](../../../scripts/spelling_inventory.py) and [package spelling checks](../../../scripts/verify_spelling.py) against the extracted compiler.
- Compare [Docker rootless requirements](https://docs.docker.com/engine/security/rootless/) with runtime evidence. Keep the separate image-user check.
- [Package selection](../../../scripts/package_stage.sh#L12) exports the compiler for [oracle replay](../../../benchmarks/constrained_decoding/run_benchmark.py#L121) and [chaos workers](../../../cluster/chaos_test.py#L87).
- Verify [the actual continuation](../../../crates/prpl-cli/src/checkpoint.rs#L147) without relaxing [worker path restrictions](../../../cluster/node_worker.py#L66). Retain [cleanup evidence](../../../scripts/release_scope.py#L172).

## Open findings

### 1. Preserve the complete E003 declaration

[crates/prpl-lsp/src/features.rs:407](../../../crates/prpl-lsp/src/features.rs#L407)

The edit writes the old fragment over columns 0–200. The test only checks whether an action exists.

Apply the fix to `let count = 0` followed by `count += 1`. Require `let mut count = 0`. Reject stale or foreign edits. Recheck cleanly.

### 2. Respect code action ranges

[crates/prpl-lsp/src/server.rs:133](../../../crates/prpl-lsp/src/server.rs#L133)

The server selects every diagnostic in the file.

Create two faults. Request one fix. Apply it, preserve the other fault, then clear that fault independently.

### 3. Resolve rename by binding

[crates/prpl-lsp/src/features.rs:448](../../../crates/prpl-lsp/src/features.rs#L448)

Generic rename matches tokens by spelling. Import aliases already have a separate resolver.

Rename x in two functions sharing that spelling. Preserve the unrelated function. Reject capture and invalid names. Retry with a fresh name.

### 4. Include closed callers in symbol edits

[crates/prpl-lsp/src/server.rs:323](../../../crates/prpl-lsp/src/server.rs#L323)

The server discards closed sources before rename. It advertises no references provider.

Close a caller and rename its function. Compare references against a fixture. Reject incomplete edits. Reopen and check the package.

### 5. Refresh diagnostics after saving a sibling

[editors/vscode-prpl/extension.js:207](../../../editors/vscode-prpl/extension.js#L207)

Only other languages trigger save notifications. PRPL dependents await save, open or close.

Save a field change from name to city. Require a caller diagnostic without editing it. Restore name, save and reopen cleanly.

### 6. Bind diagnostics to document versions

[crates/prpl-lsp/src/server.rs:243](../../../crates/prpl-lsp/src/server.rs#L243)

The server omits the document version. Full synchronization is advertised.

Send full snapshots with emoji and multiple lines. Ignore late diagnostics after reopening. Verify new UTF-16 ranges and clearing.

### 7. Enforce LSP request order

[crates/prpl-lsp/src/server.rs:64](../../../crates/prpl-lsp/src/server.rs#L64)

Requests can run before initialization and after shutdown.

Check -32002 before initialize and -32600 after shutdown. Restart, initialize once and verify hover.

### 8. Report malformed protocol input

[crates/prpl-lsp/src/server.rs:405](../../../crates/prpl-lsp/src/server.rs#L405)

Invalid JSON becomes null.

Send malformed JSON with a valid frame length. Expect -32700. Follow with valid initialization and verify the response ID.

### 9. Settle editor requests on transport failure

[editors/vscode-prpl/extension.js:21](../../../editors/vscode-prpl/extension.js#L21)

Startup errors only log. Stop sends exit without shutdown.

Fail startup and pending requests promptly. Restart with the candidate. Confirm shutdown, response and exit in order.

### 10. Align the editor and server versions

[crates/prpl-lsp/src/server.rs:443](../../../crates/prpl-lsp/src/server.rs#L443)

Server metadata says 0.1.0. The extension declares alpha.5.

Compare reported identities with their release manifests. Reject stale pins. Reinstall and confirm the selected compiler in LSP and DAP.

### 11. Exercise Vim and Neovim startup

[crates/prpl-cli/tests/doc_gen_e2e.rs:164](../../../crates/prpl-cli/tests/doc_gen_e2e.rs#L164)

The guide test checks file existence. Neovim prefers local build outputs.

Start both hosts headlessly. Reject a stale project compiler. Select the installed candidate, open a file and verify diagnostics clear.

### 12. Check all knowledge base routes

[scripts/pages_assets/site.js:115](../../../scripts/pages_assets/site.js#L115)

Fallback builds paths from IDs. Entry `syntax/replace-reading` belongs to `PRPL-Syntax.html`. The current inventory has 25 entries.

Disable the main index. Follow every result and verify the lesson fingerprint. Restore the index and repeat.

### 13. Prove knowledge base hover independently

[crates/prpl-lsp/src/features.rs:283](../../../crates/prpl-lsp/src/features.rs#L283)

Builtins such as print resolve before knowledge base entries.

Hover a unique lesson term. Remove its entry in a fixture and require detection. Restore the original summary. Keep builtin signatures.

### 14. Preserve embedded documentation across working directories

[crates/prpl-cli/src/commands_dev.rs:20](../../../crates/prpl-cli/src/commands_dev.rs#L20)

An invalid local `docs/kb.json` can replace the embedded catalog with zero entries.

Launch the packaged server from empty and malformed projects. Require the embedded result in both. Restore a valid explicit catalog.

### 15. Resolve levels consistently across consumers

[crates/prpl-config/src/manifest.rs:230](../../../crates/prpl-config/src/manifest.rs#L230)

CLI defaults to 1. LSP and browser default to 2. CLI level parsing accepts any byte here.

Compare absent, manifest and explicit levels 1–3 across CLI, editor and browser. Reject 0, 4 and malformed overrides. Restore valid settings.

### 16. Enforce the configured specialization depth

[crates/prpl-expand/src/monomorph.rs:75](../../../crates/prpl-expand/src/monomorph.rs#L75)

A constant limits request count. Configuration describes recursion depth.

Set a small limit. Reject deeper specialization and accept wide independent calls. Increase the limit and recheck.

### 17. Implement documented service setting precedence

[scripts/dev_pages.sh:104](../../../scripts/dev_pages.sh#L104)

The launcher documents `.env` but resolves flags, environment and defaults here.

Test Pages and IDE with four conflicting ports. Remove each higher priority source. Reject invalid values. Restore valid defaults.

### 18. Check decorators on exported declarations

[crates/prpl-check/src/lint.rs:97](../../../crates/prpl-check/src/lint.rs#L97)

The export branch visits only its inner item. PIR ignores malformed verify arity.

Reject zero and three arguments on exported and ordinary contracts. Restore valid preconditions and require an actual proof verdict.

### 19. Preserve a user decorator named retry

[crates/prpl-pir/src/lower/decl.rs:716](../../../crates/prpl-pir/src/lower/decl.rs#L716)

PIR filters retry by spelling. The expansion test preserves a user declaration.

Use a decorator that changes the result. Compare VM and native output. Remove the declaration and verify builtin retry still respects its budget.

### 20. Check transitive purity

[crates/prpl-check/src/lint.rs:73](../../../crates/prpl-check/src/lint.rs#L73)

Collection checks direct effects against an empty set.

Call an effect through two wrappers under pure. Reject it in either declaration order. Replace it with pure arithmetic and recheck.

### 21. Prove optimizer claims on the actual transformation

[crates/prpl-opt/src/polyhedral.rs:73](../../../crates/prpl-opt/src/polyhedral.rs#L73)

Standalone refinement examples do not establish production optimizer coverage.

Capture PIR before and after tiling. Reject dependent loops and altered results. Restore a valid nest and compare execution.

### 22. Preserve checked integer arithmetic in direct LLVM

[crates/prpl-backend-llvm/src/ir_emit.rs:289](../../../crates/prpl-backend-llvm/src/ir_emit.rs#L289)

Direct i64 operations use plain add, sub and mul. The CLI C route differs.

Link and call the direct object. Require F002 or explicit unsupported lowering at overflow. Restore boundary values and compare VM results.

### 23. Fail closed on unsupported solver obligations

[crates/prpl-backend-smt/src/solver.rs:75](../../../crates/prpl-backend-smt/src/solver.rs#L75)

The solver consumes lowered contracts. A count of zero cannot certify a declared contract.

Compare source and proof counts. Reject false, empty and unsupported domains. Restore a bounded true postcondition and record its verdict.

### 24. Prove specialization in emitted float interpolation

[crates/prpl-backend-c11/src/emit_val/unboxed/unboxed_tests.rs:776](../../../crates/prpl-backend-c11/src/emit_val/unboxed/unboxed_tests.rs#L776)

The displayed scalar matrix lacks a float. Shared runtime text cannot identify a call site.

Inspect the generated function and execute it. Force a boxed alternative. Require distinct evidence and identical output after restoration.

### 25. Handle incomplete parallel sort startup

[crates/prpl-backend-c11/c_src/std_sort.c:362](../../../crates/prpl-backend-c11/c_src/std_sort.c#L362)

The barrier expects every worker. Thread creation can fail.

Inject failure at each worker index. Require bounded completion or an explicit fault. Restore capacity and compare sorted values.

### 26. Preserve float argsort on scratch exhaustion

[crates/prpl-backend-c11/c_src/std_sort.c:890](../../../crates/prpl-backend-c11/c_src/std_sort.c#L890)

The null scratch branch returns the initial index order.

Force scratch failure on `[3.0,1.0,2.0]`. Require a fault or `[1,2,0]`. Restore memory and compare duplicate keys.

### 27. Verify local package locks through real consumers

[crates/prpl-pkg/src/graph_check.rs:275](../../../crates/prpl-pkg/src/graph_check.rs#L275)

Tree comparisons here depend on available identity, path and directory fields.

Remove a locked local source, then change its bytes. Require rejection in check and build. Restore the locked bytes and verify offline.

### 28. Check sort and search declarations against execution

[crates/prpl-stdlib/src/search.rs:79](../../../crates/prpl-stdlib/src/search.rs#L79)

Library helper tests alone cannot establish catalog and backend parity.

Check each declared signature, duplicates and empty inputs. Reject invalid types. Recheck valid results on all supported targets.

### 29. Protect previous compiler acceptance and rejection

[scripts/verify_compatibility.py:145](../../../scripts/verify_compatibility.py#L145)

The alpha.8.5 matrix has 190 paths, three levels and four combinations. Previously rejected inputs may become accepted.

Preserve all 2,280 comparisons. Reject unintended changes in either direction. Verify a reviewed migration and restore the pinned archive.

### 30. Enforce tool versions and invocation status

[scripts/verify_toolchain.sh:14](../../../scripts/verify_toolchain.sh#L14)

The listing prints a version even after a failed probe.

Use a failing version probe and a wrong pin. Reject both before qualification. Restore the expected tool and record its digest.

### 31. Reject incomplete formatter scans

[crates/prpl-cli/src/commands_core.rs:401](../../../crates/prpl-cli/src/commands_core.rs#L401)

Unreadable directories and entry failures disappear from the walk.

Hide one subtree while another remains readable. Require an error. Restore access and compare the entire file inventory.

### 32. Distinguish absent and malformed spelling settings

[crates/prpl-config/src/spell.rs:79](../../../crates/prpl-config/src/spell.rs#L79)

A malformed manifest falls back to defaults. Explicit unreadable dictionaries disappear.

Reject malformed settings, missing explicit dictionaries and invalid depth. Restore valid policy and test native editor reload.

### 33. Require spelling coverage and safe edits

[crates/prpl-cli/src/commands_spell.rs:222](../../../crates/prpl-cli/src/commands_spell.rs#L222)

Zero issues can include zero files. The existing collision test checks unchanged source.

Reject an empty required scan. Fail a multi-file edit and verify rollback. Restore inputs and check exact file and edit counts.

### 34. Verify Docker rootless mode separately from image user

[scripts/verify_container_oci.sh:68](../../../scripts/verify_container_oci.sh#L68)

The gate verifies UID 10001, image metadata and restrictions. It does not establish daemon mode.

Reject a mismatched daemon claim with the same image user. Verify daemon mode, runtime UID and cleanup independently.

### 35. Verify each OCI fixture against its own expectation

[scripts/verify_container_oci.sh:99](../../../scripts/verify_container_oci.sh#L99)

The eight comparisons discard stderr and allow matching failures.

Fail both engines identically on a success fixture. Reject the pair. Restore all eight cases and check the intended F001 and denied write.

### 36. Require every reference answer in gate 7

[benchmarks/constrained_decoding/run_benchmark.py:158](../../../benchmarks/constrained_decoding/run_benchmark.py#L158)

The release chooses oracle mode. The threshold allows 40 of 50 although the Taskfile promises 50.

Break one expected output. Require a failed gate naming its ID. Restore it and record 50 distinct successful checks and executions.

### 37. Distinguish grammar decoding from reference replay

[scripts/verify_release.sh:100](../../../scripts/verify_release.sh#L100)

Oracle mode checks grammar file existence and runs references. It never invokes a decoder.

Break a grammar rule. Require decoder rejection. Restore it and retain actual model, grammar, prompts and generated outputs separately.

### 38. Prove an in-flight interruption in gate 9

[cluster/chaos_test.py:115](../../../cluster/chaos_test.py#L115)

The first node answers before the kill.

Wait for a stage start signal. Kill before completion. Reject a post-completion kill. Restore the cluster and verify partition healing.

### 39. Prove computation resumes from saved state

[cluster/chaos_test.py:138](../../../cluster/chaos_test.py#L138)

The harness creates the checkpoint and adds independent outputs. The worker forbids remote program paths.

Resume a trusted worker-local continuation. Corrupt its partial sum and require detection. Restore state and obtain 140 without host reconstruction.

### 40. Verify distribution manifest contents in gate 10

[scripts/verify_release.sh:111](../../../scripts/verify_release.sh#L111)

Homebrew, apt and winget still reference alpha.5. Existence checks allow placeholder hashes.

Reject placeholders and unshipped targets. Regenerate supported manifests from verified assets. Validate each checksum and install route.

### 41. Bind installer version and tools to the archive

[scripts/install.sh:166](../../../scripts/install.sh#L166)

The installer accepts optional tools and checks only the version shape.

Reject mixed versions or missing required tools before replacement. Inject a move failure. Verify rollback and clean installation of all four tools.

### 42. Require clean-host native execution evidence

[scripts/package_release.sh:283](../../../scripts/package_release.sh#L283)

The clean Ubuntu run skips native assertions when Zig is absent.

Remove Zig from the fixture. Require an explicit failed native check. Restore it and verify native run, build and VM output.

### 43. Seal outcome details after cleanup

[scripts/distribution_reuse.py:17](../../../scripts/distribution_reuse.py#L17)

The seal includes ordinal stage summaries. It lacks per-case decoding and resumed-state evidence.

Remove a case or corrupt the saved result. Reject reuse. Restore verified evidence, cleanup and all eleven outcomes before sealing.

## Local checks on 27 December 2026

These results cover the working tree during development. Rerun against the sealed candidate before closing tasks.

- **48.1–6**. The first E003 test returned `let count` instead of `let mut count`. A closed caller test received one edit file instead of two. Both regressions now pass. The [LSP tests](../../../crates/prpl-lsp/tests/lsp_jsonrpc.rs) and [package cases](../../../crates/prpl-lsp/tests/package_fields.rs) passed with the library tests, 33 total. Run `cargo test --locked --offline -p prpl-lsp --lib --test lsp_jsonrpc --test package_fields`.
- **48.5**. The [VS Code host](../../../editors/vscode-prpl/tests/extension-host.cjs) applied the E003 action and observed a sibling save followed by recovery. Run `scripts/verify_vscode.sh target/debug/prpl`. The local sandbox required a writable temporary `XDG_RUNTIME_DIR` and an absolute Wayland socket path.
- **48.12–14**. The [browser journey](../../../web/test_sections.mjs) checked 25 destinations and the corrected fragment. Local Chromium used the updated source asset with a missing index. Search recovered after restoring the index. Retest the generated site and deployed version. The [CLI test](../../../crates/prpl-cli/tests/cli_p4_dev_e2e.rs) read the embedded Eytzinger lesson from empty and malformed projects.
- **48.18–20, 48.23**. The checker previously accepted an empty exported contract. PIR dropped the user decorator. The [CLI regressions](../../../crates/prpl-cli/tests/cli_p4_dev_e2e.rs) now require E014 for malformed contracts. The solver returned FAILED for a false claim, UNKNOWN for an empty domain and PROVED after repair. User-defined retry produced 6 in both VM and C11. The checker tests cover effects through two helpers.
- **48.27**. A missing locked directory originally produced no diagnostic. The [package tests](../../../crates/prpl-pkg/tests/graph_boundaries.rs) and CLI now assert E033 for missing and changed sources. Both check and build recovered after restoring the original bytes. The two [workspace lock tests](../../../crates/prpl-cli/src/commands_pkg_ops/lock_tests.rs) also checked persisted roots, stale input, unreadable input and recovery.

### Mutation follow-up

Historical bundled reports for `c8d9b425` identify the following witnesses. Fresh mutation results remain required.

| Component | Historical cases | Targeted checks |
| --- | --- | --- |
| Expand | 7 survived and 1 uncovered | [Forwarding, custom names and import aliases](../../../crates/prpl-expand/tests/decorator_witness.rs) |
| Package | 8 survived and 1 uncovered | [Source ordering, missing members, stale roots and errors](../../../crates/prpl-pkg/tests/lock_witness.rs) |
| CLI | `m9498b39d`, `m345b4340` uncovered | [Compare persisted roots and reject unreadable members without replacing the lock](../../../crates/prpl-cli/src/commands_pkg_ops/lock_tests.rs) |
| Search | `m48437e7f`, `mc5ca1fb5` survived | [Linear upper bound](../../../crates/prpl-stdlib/tests/search_witness.rs) and [trailer exclusion](../../../crates/prpl-stdlib/tests/sort_search_unit.rs) |

Ten other search changes need separate assessment. Eight add an iteration after the search has terminated for valid addressable slices.
Two replace `len <= 1` with `len < 1`. At length one, the extra iterations compute a zero step.
Output assertions cannot distinguish those extra comparisons. Keep those cases visible until measured separately.
No historical result establishes a mutation kill for this checkout.

General references, protocol order, malformed frames, level consistency and specialization depth still need independent evidence.
Rename supports unambiguous local bindings and package functions. It declines unsupported forms and conflicting names.

## Bundled mutation scheduling

The historical C11 package alone exceeded the [20-minute qualification limit](../../../docs/dev/WORKFLOW.md).
The local record is `../prpl-alpha-8-6-audit-5d5bfd99/recovery/bundle7-prpl-backend-c11.log`.
It reported 25m15s, including 12.2s building, 13m04s measuring coverage, 9m54s running mutations and 2m03s confirming catches.
Line 9 shows 185 isolated tests finished by 3m00s and zero of 13 ordered groups finished.
The [ordered pass](https://github.com/mutastic/mutastic-rs/blob/80b631c93bf001d90a8faad7f93cc83fb7503855/crates/mutastic-core/src/order.rs#L1-L49) checks shared state and false catches across test orders.
More mutation workers cannot parallelize that serial pass.
The [timing cache](https://github.com/mutastic/mutastic-rs/blob/80b631c93bf001d90a8faad7f93cc83fb7503855/crates/mutastic-core/src/test_times.rs#L1-L15) estimates cost. It supplies no reusable coverage proof.

The [bundle runner](../../../scripts/mutation_bundles.py) locks each candidate's evidence directory before looking for reusable receipts.
Concurrent requests wait within the same deadline. Successful readers require no build scratch directory.
The first cache miss prepares settings once. Each package still verifies the signed native dependency and its expected digest.
Both test thread settings respect each worker's CPU share. The [driver](../../../scripts/verify_rust_mutations_schemata.sh) preserves the caller's tool selection.
The verifier requires a completed test, a named covering witness and matching test source for every kill.
Four historical standard library crashes lacked a named killer in `bundle7-prpl-stdlib.json`.
Those IDs are `me4c3af4a`, `m37c76568`, `me7558df3` and `m67992008`. They remain blockers.

Mutastic [groups equivalent mutations](https://github.com/mutastic/mutastic-rs/pull/121) in its [shared engine](https://github.com/mutastic/mutastic-rs/pull/254).
Version 1.5.4 [discovers all operators for `--only`](https://github.com/mutastic/mutastic-rs/blob/80b631c93bf001d90a8faad7f93cc83fb7503855/crates/mutastic-core/src/engine.rs#L1110-L1135).
The [twin rule](https://github.com/mutastic/mutastic-rs/blob/80b631c93bf001d90a8faad7f93cc83fb7503855/crates/mutastic-core/src/twins.rs#L1-L13) permits execution when the selected operators exclude the partner.
The following inventory checks run without compiling or executing tests.

```sh
mutastic mutants crates/prpl-vm --at=crates/prpl-vm/src/value.rs:276
mutastic mutants crates/prpl-vm --at=crates/prpl-vm/src/value.rs:276 --operators=mutastic/remove-conditional
mutastic mutants crates/prpl-vm --at=crates/prpl-vm/src/value.rs:276 --operators=defaults,-mutastic/remove-conditional
```

The second listing returned `mb0ef50d6` and `m7a66ff3e`. The third returned `m9dbe8f11` and `m2f6b610a`.
Together they match the four original IDs. These listings establish selection only.
Two independent runs would require the same release diff, disjoint IDs, an exact inventory union and confirmed catches.
That approach repeats the expensive ordered pass. It remains unimplemented.
The durable alternative needs an engine mode that runs each equivalent mutation independently within one instrumented build.
Measure fresh coverage, order, mutation and confirmation times together with the separate conventional check.
Report cold and reused timings separately. Keep ignored IDs and unnamed crashes blocking until independently witnessed.

The [bundle tests](../../../tests/hooks/test_mutation_bundles.py) exercised two concurrent requests with one simulated worker launch.
They also covered stale evidence, recovery, timeout, tool precedence and invented test names.
Six bundle tests and thirteen qualification tests passed locally. The latter used a temporary 12-mutation fixture.
No new candidate campaign ran for this investigation. The cold deadline remains unproven.
