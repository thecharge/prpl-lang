---
name: prpl-standards
description: Apply PRPL ownership and verification standards when changing compiler, runtime, editor, configuration, tooling, or release code.
---

Read the coding guide and local workflow before editing.
Trace each shared message, replacement, setting, and fixture to its owner.
Use prpl-diag for language diagnostics and prpl-constants for shared names.
Use prpl-config for package schemas and defaults. Use prpl-test-support for reusable Rust fixtures.
Check VM error values, validation helpers, and typed-file errors when moving diagnostics.
Use diagnostic factories for dynamic messages and catalog constants for fault codes.
Keep C diagnostic text in the shared catalog. Preserve the native binary's independent runtime.
Use structured edits when changing source. Keep literal test expectations independent of production messages.
Apply the same ownership rules to each runtime, editor, service, and delivery language.

Run the ownership check from the repository root.

```sh
tooling/standards/run.sh tooling/standards/check.py
```

Add a regression and a recovery test for each violation.
Verify the real consumer and the negative control through the local delivery chain.
Record open findings in the active OpenSpec change.
Pass ownership, formatting, coverage, mutation and formal checks before publication.
Keep these rules active after archiving a change.

Use the configuration factory for starter files and release text.
Use the diagnostic catalog for codes and message factories for dynamic data.
Read service settings from their configuration modules.
Check function complexity and physical file length across compiler, runtime, editor, test, and delivery code.

```sh
tooling/standards/run.sh tooling/standards/complexity.py
```

Generate language examples from executed tests. Compare output on every documented backend.
List required book lessons in the curriculum. Execute the exact published recipe with its test tier.
Run scripts/verify_language_book.py with the candidate CLI. Reject missing lessons, extra pages, and changed output.
Run tests/hooks/test_language_book.py with that CLI. It replays the published syntax examples natively and verifies staged changes.
Remove a required lesson and restore it. Verify the syntax reference regenerates byte for byte.
Keep security test identifiers in security/stride.toml. Regenerate its reference after the tests pass.

Give each delivery finding an OpenSpec task and an observable acceptance check.
Close the task after the candidate passes that check. Link the evidence in the change.
Run tests/hooks/test_candidate_cli.py with the candidate CLI. Check every shipped example with its formatter.
Record vendor scope, supplier, version, digest, justification, and replacement test before allowing a complexity exception.
Keep secret scanning active for vendor files. Run the package's replacement test through delivery.

Use the compiler catalog to inventory every builtin and its supported targets.
Run end-to-end tests for valid, boundary, invalid, and recovery cases.
Compare each result with independent expectations and verify unsupported target diagnostics.
Generate documentation from passing tests and replay the published examples.
Fail delivery for missing coverage, stale examples, or skipped operations.
Run the compiler-owned language cases with native caching disabled.
Verify compiler identity, cache bypass, and recovery after tampering.
Keep the requirements active after archiving the change.

Refresh Rust and CI dependencies with scripts/update_deps.sh before each polish or release cycle.
Keep dev, test, and mutation builds lean with mold, sccache, stripped profiles, and RAM-backed scratch directories.
Run scripts/clean.sh to prune stale caches and temp directories so disk usage stays bounded.
Use root Taskfile.yml and pure-PRPL prpl-task (`prpl-task release-publish --sla 120`) for every release and pre-push gate.
Check host and container prerequisites with `prpl-task release-doctor` when setting up a host.
Run `prpl-task verify-all` from clean main for preflight, both Rust mutation engines and the rehearsal.
Time the full rehearsal separately and keep every quality gate.
Run gate-security with PRPL_BIN set to the candidate. Verify STRIDE, IDE, publication and site results separately.
Check runtime-mutations.json against its exact compiler and task output digest. Verify both baseline and recovery.
Reject failed tools even when their reports print passing scores. Never count unobserved, crashed or missing mutations as named detections.
Follow the release job workflow in docs/dev/WORKFLOW.md when changing any gate.
Review required outcomes independently of scripts/release_graph.txt. Preserve stable IDs across versions.
Test additions, replacements, omissions, dependency order, stale reports and recovery before qualifying a new graph.
Allow concurrent gates only after checking resource limits, independent outputs and failure handling.
Match instrumented tests to the Cargo inventory and keep the separate documentation and language checks.
Run fresh scan and search measurements with the extracted compiler. Preserve historical site data separately.
Publish the verified release within 120 seconds. Record the total elapsed time through live verification.
Spawn the `lang-bench-360` agent on every new release.
Publish complete results for every configured language on the site.
