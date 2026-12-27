## ADDED Requirements

### Requirement: Cross-engine correctness before release
Alpha.8 SHALL verify the December 23 resolution register on the same candidate as the distribution checks.

#### Scenario: Detect disagreement during review
- **WHEN** a generated program combines text, decimals, records, lists, cleanup or casts
- **THEN** the VM and native executables with PIR optimization enabled and disabled agree with an independent result
- **AND** an unexpected exit, missing effect, compilation failure or invalid diagnostic blocks review and delivery

#### Scenario: Compare a specialized query
- **WHEN** a result is compared with a scalar or vector prototype
- **THEN** both queries operate on identical inputs with independent expected counts and totals
- **AND** each timed sample separates construction, verification and execution and identifies its target and active optimizations

#### Scenario: Reject an unsafe optimization
- **WHEN** a proof, effect, ownership, range or last-use fact is absent or invalidated
- **THEN** the affected transformation is disabled until the fact is established again
- **AND** checked block execution preserves the earliest fault and produces each observable effect exactly once

#### Scenario: Retain data and recover
- **WHEN** a nested validator, assignment, cleanup, request, resource check or call encounters an error
- **THEN** the program reports the documented outcome and preserves unaffected data
- **AND** the repaired case succeeds without a memory error

#### Scenario: Qualify measured fixes
- **WHEN** a search, append or memory result is submitted for acceptance
- **THEN** the measurement includes correct output, workload, compiler, host, limits and all repeated observations
- **AND** stale package versions or unverified runtime paths block release

### Requirement: Alpha.8 compatibility evidence
The release SHALL compare the exact candidate against the pinned alpha.7 distribution.
The verifier SHALL account for changed Boolean behavior, syntax, standard data and observable effects.

#### Scenario: Detect a semantic change
- **WHEN** a previously accepted expression changes truth value, grouping or evaluated side effects
- **THEN** the report identifies the source span, old behavior, new behavior and verified migration
- **AND** an unexplained difference blocks qualification even when both programs compile

#### Scenario: Check type compatibility
- **WHEN** the strict TypeScript fixtures and corresponding PRPL programs run
- **THEN** the common cases agree on acceptance, rejection and projected field types
- **AND** the report describes differences in primitive representations, absence and PRPL runtime checks

#### Scenario: Exercise each consumer
- **WHEN** a feature changes or a documented target lacks support
- **THEN** the suite checks compiler diagnostics, formatter, execution, editor feedback and recovery on every advertised target
- **AND** missing tests, stale generated files or silent backend substitutions block delivery

### Requirement: Alpha.8 documentation and distribution evidence
The release SHALL bind passing lessons, visual inputs, portal tests and distribution results to the same clean revision.

#### Scenario: Break and repair published evidence
- **WHEN** a lesson, example dependency, table cell, navigation link or recorded event is damaged in a temporary copy
- **THEN** the responsible gate fails and identifies the broken source
- **AND** restoring the source reproduces the original verified output

#### Scenario: Prove orientation with readers
- **WHEN** a first-time reader uses only the published instructions
- **THEN** the study records how they start, find Web, correct a type, run a slice and inspect a compiled trace
- **AND** unresolved navigation failures have reproducible records and need correction before acceptance

#### Scenario: Qualify the candidate
- **WHEN** the local alpha.8 rehearsal completes
- **THEN** the report includes applicable formal checks, mutation, per-core coverage, compatibility, benchmarks, reproducible assets and all distribution gates
- **AND** verification rejects mismatched reports and preserves previous failure evidence
- **AND** publication remains a separate authorized operation

### Requirement: Comparable performance and coverage
Every named port and performance claim SHALL link to the tested operation, candidate, workload and actual provider.

#### Scenario: Reject unmeasured comparisons
- **WHEN** a runner omits failover throughput, silently substitutes a backend or changes the tokenizer model
- **THEN** the comparison fails or displays unavailable evidence and excludes any relative claim
- **AND** restoring matched receipts restores the chart

#### Scenario: Audit the work register
- **WHEN** a published operation lacks a fixture, target outcome, failure repair or source reference
- **THEN** qualification identifies the operation and leaves its task open
- **AND** a complete replay records evidence against the candidate

### Requirement: Observable optimization behavior
The compiler SHALL classify library and user calls conservatively, preserve first execution and validate all enabled optimization paths against independent expectations.

#### Scenario: Reuse safely
- **WHEN** a program repeats pure work, conditionally enters a loop or consumes the last reference to a list
- **THEN** reuse requires unchanged inputs and an executed first evaluation, and destructive reuse additionally requires exclusive ownership
- **AND** observable effects, diagnostics, line numbers and previously sufficient budgets survive every enabled pass

#### Scenario: Compare generated sizes
- **WHEN** a compiler compresses case data or builds in size mode
- **THEN** all Unicode scalar mappings and context-sensitive strings retain their semantics
- **AND** the release records linked sizes and paired search measurements with the default and optional settings for each compiler

### Requirement: Equivalent test plans across engines
PRPL SHALL apply the same discovery, tier, generation, snapshot, timeout and memory-backend rules in VM and native tests and identify the executor of every body.

#### Scenario: Exercise properties and tables
- **WHEN** a suite uses bounded values, record factories and table cases
- **THEN** each runner checks 100 samples for each generated property, preserves overrides and names every expanded table case
- **AND** a failing seed and row can be replayed and an empty or ambiguous plan is diagnosed

#### Scenario: Detect misleading results
- **WHEN** a unit test attempts a forbidden operation, lacks a snapshot or fails to terminate
- **THEN** the tier diagnostic, snapshot policy and timeout apply to both runners
- **AND** review fails if expected cases or required memory backends are missing

#### Scenario: Verify a package threshold
- **WHEN** a package suite invokes functions in a different source file
- **THEN** coverage attributes hits to that file and the configured coverage and mutation floors are enforced using actual measurements

### Requirement: Accurate proof outcomes
PRPL SHALL reserve complete proof verdicts for reachable obligations with sufficient bounds and supported expressions.

#### Scenario: Distinguish incomplete and unreachable proofs
- **WHEN** a loop can continue beyond its bound or the assumptions exclude all input
- **THEN** the verifier reports the bound or unreachable inputs and returns failure by default
- **AND** explicit acceptance of a bounded result retains that bound in output

#### Scenario: Separate missing obligations from unknowns
- **WHEN** a proof is empty or an expression cannot be encoded
- **THEN** the verifier reports nothing to prove or identifies the unsupported expression and source as unknown
- **AND** neither result counts as a verified assertion or a counterexample

### Requirement: Preserve taint across value transformations
The checker SHALL retain taint through method calls, receiver transformations and loop-carried assignments.

#### Scenario: Check data flowing into a query
- **WHEN** external data reaches a checked sink through a method or an accumulator
- **THEN** E016 identifies the unsafe use and a correct parameterized query is accepted

### Requirement: Ordered alpha.8 qualification
Local review SHALL preserve all nine gates in the combined report. Evidence SHALL identify the input, engine, compiler and expected result, including a failing released run and a passing candidate for every testing and proof defect.

#### Scenario: Reject incomplete Trust evidence
- **WHEN** a testing or proof finding lacks a matching before and after case, or a required engine or growth comparison is skipped
- **THEN** the Trust gate remains open and later stages cannot be accepted

#### Scenario: Isolate performance changes
- **WHEN** a memory or speed change is reviewed
- **THEN** local checks compare the change individually with its control and reject semantic or required growth differences
- **AND** a missing or slower benchmark prevents passage of the speed gate

### Requirement: Consistent release references
Local release verification SHALL check each current package, installer and documentation reference against one version owner while preserving historical evidence.

#### Scenario: Detect version drift
- **WHEN** any current version reference is changed to an older release
- **THEN** release verification identifies the stale output and fails until it is regenerated and checked against the candidate

### Requirement: Unified SQLite hypergraph verification and profiling
PRPL SHALL index the entire multi-language codebase (Rust, C11, PRPL, JS/TS, Python, Shell, documentation and manifests) into one exact 3-table UUID SQLite hypergraph (`nodes(id TEXT, key BLOB)`, `edges(id TEXT, samples, total_ns)`, `incidence(edge_id, node_id, position)` indexed by `incidence_by_node(node_id, edge_id)`). Linting, cyclomatic complexity, coding guidelines, security checks (secrets, weak crypto, env-reader ownership, copyleft licenses, STRIDE completeness, taint flow), mutation-site batch selection and release gate verdicts SHALL execute as deterministic SQL queries over that indexed hypergraph.

#### Scenario: Drive linting, complexity, security and mutation batching from SQL queries
- **WHEN** the repository is indexed into the 3-table UUID hypergraph
- **THEN** deterministic SQL queries over `incidence_by_node` report all lint, complexity, file-length, coding-guide, security and STRIDE findings across all languages in one unified report
- **AND** the mutation query selects the exact affected mutable sites and covering tests for batched execution, recording measured `(samples, total_ns)` back into `edges`

#### Scenario: Detect violations across any indexed language
- **WHEN** a Rust, C11, PRPL, JS/TS, Python or Shell function exceeds complexity 15, a file exceeds 1,000 lines, a copyleft dependency or secret pattern is introduced, or a STRIDE control is missing
- **THEN** the corresponding SQL gate query identifies the exact violating UUID node and fails verification until repaired
