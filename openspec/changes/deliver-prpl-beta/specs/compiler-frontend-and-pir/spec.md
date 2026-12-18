## ADDED Requirements

### Requirement: Sound mutable assignment and control-flow type/unit checking (`Gap 23`)
`prpl-check` (`stmt_check.rs`) SHALL enforce declared variable types, return types, and physical unit dimensions on every mutable reassignment (`=`) and compound assignment (`+=`, `-=`, `*=`, `/=`), including unreachable/dead branches and across all control-flow joins.

#### Scenario: Invalid mutable type or unit reassignment rejected before execution (`B02a`, `B02c`)
- **WHEN** a program contains `let mut x: int = 1; x = "no"`, a wrong-type return, or `let mut a: float<m> = 1.0<m>; a += 2.0<s>`
- **THEN** `prpl check` MUST reject compilation with `E010`/`E012` before VM or C11 execution, and valid typed mutations preserve their original type across all control-flow paths.

### Requirement: Uniform named/indirect refinement bounds and exact 64-bit checks (`Gap 01`)
`prpl-check`, `prpl-pir`, `prpl-vm`, and `prpl-backend-c11` SHALL resolve named/aliased refinement types (`type Port = int(1, 65535)`) uniformly across all eight entry paths (direct binding, named binding, reassignment, parameter, return, record field, cross-module import, and JSON `as` cast). Native C11 range checks (`c_src/std_data.c`) SHALL use exact 64-bit `int64_t` comparisons without IEEE-754 `double` precision loss.

#### Scenario: Named port bounds and `2^53 + 1` enforced identically on VM and C11 (`B02a`)
- **WHEN** values `0`, `1`, `65535`, `65536`, and `9007199254740993` (against max `9007199254740992`) pass through direct, aliased, mutable, parameter, return, record-field, imported, and `as`-cast paths
- **THEN** only `1` and `65535` succeed, out-of-range values are rejected identically across `check`, VM, and C11 (with exact `.prpl` source line numbers), and `9007199254740993` traps `F005` on C11 identically to VM.

### Requirement: Native physical unit arithmetic parity with zero-overhead `f64` erasure (`Gap 24`)
The PIR lowering and C11 backend (`emit_val/expr.rs`, `c_src/rt_collections.c`) SHALL evaluate same-unit addition, subtraction, compound updates (`+=`, `-=`), and reductions identically to `prpl-vm` (e.g., `6.0<m> + 2.0<m> == 8.0 m`, `6.0<m> - 2.0<m> == 4.0 m`, never returning `0`) while preserving zero-overhead `f64` unit erasure in compiled scalar hot loops.

#### Scenario: Quantity addition, subtraction, and compound updates agree across VM and C11 (`B02b`, `B04b`)
- **WHEN** `6.0<m> + 2.0<m>`, `6.0<m> - 2.0<m>`, and `let mut a: float<m> = 1.0<m>; a += 2.0<m>` execute on VM and native C11
- **THEN** both engines return `8.0 m`, `4.0 m`, and `3.0 m` respectively, unlike units fail with `E012`, and compiled unboxed arithmetic loops incur zero runtime unit-tag overhead.

### Requirement: Pre-bundle static package visibility, capability, and taint enforcement (`Gap 02`)
Every CLI entry point (`check`, `sec`, `run --vm`, `run`, `test`, `build`, `lsp`) SHALL run static visibility (`E002`), capability (`E015`), and taint (`E016`) checks on the full resolved module graph **before** bundling, caching, or executing any code.

#### Scenario: Private symbol import rejected across every command (`B03a`)
- **WHEN** `pkgs/private/main.prpl` imports a non-exported symbol and is invoked via `prpl check`, `prpl run --vm`, `prpl run`, `prpl test`, `prpl build`, or LSP
- **THEN** every command MUST fail with `E002` before executing any side effects or hitting a stale cache; exporting the symbol restores clean execution.

### Requirement: Full Unicode case-folding parity across VM and native C11 (`Gap 03`)
The C11 runtime (`rt_builtins.c`) and VM (`methods.rs`) SHALL implement one canonical Unicode case-folding contract for `.upper()` and `.lower()` (including full multi-codepoint mappings such as `"Straße".upper() == "STRASSE"`, `"ß".upper() == "SS"`, `"İ".lower()`, and `" Abé! ".upper() == " ABÉ! "`).

#### Scenario: Unicode case conversions produce identical UTF-8 bytes on VM and C11 (`B05a`, `B06a`)
- **WHEN** `"Straße".upper()`, `"ß".upper()`, `"İ".lower()`, and `" Abé! ".upper()` run on VM, C11, and Browser WASM
- **THEN** all engines emit identical UTF-8 byte sequences.

### Requirement: Complete 223-entry stdlib/builtin parity and single 24-module catalog (`Gap 20`, `Gap 26`)
`prpl-stdlib` SHALL serve as the single source of truth for all 24 standard library modules (including `map`, `set`, `buf`, `once`, and `pool`) across checker lookup, LSP completions, generated docs, VM dispatch, and C11 dispatch. All 223 declared builtins, module members, and core members SHALL produce matching results across VM and native C11 (or emit explicit documented unsupported-target diagnostics), including:
- All 13 `std/bits` ops (`and`, `or`, `xor`, `not`, `shl`, `shr`, `rotl`, `rotr`, `popcount`, `clz`, `ctz`, `add_carry`, `sub_borrow`, plus wrap ops),
- `std/text.contains`, `starts_with`, `ends_with`, `slice` module forms,
- `std/csv.parse` (returning structured rows, never opaque `Data` or raw string) and `std/csv.write`,
- `std/fs`, `std/os` (`args`, `env`), `std/probe` (`bytes`, `steps`), `std/mem` (`MemoryError`, `peak`, `rss_bytes`),
- `std/log` (consistent stderr JSON output with real timestamp and `trace_id` on both VM and C11),
- `std/regex.search_files` (zero stray stdout lines on C11),
- `std/meta.git_rev` and `std/meta.lock_sha256` (real build metadata instead of `"dev"` / 64 zeros),
- `std/testing.mock` (passing identically on C11 and VM) and `std/testing.run` (aligned `.exit` field documented in catalog),
- Standalone builtins (`round`, `floor`, `min`, `max`, `upper`, `lower`, `range`, `alloc_bytes`, `now`, `now_ms`, `now_ns`, `read_line`, `any`, `assume`, `open`, `create`, `close`, `write_csv`),
- `ring` and `board` examples compiling cleanly at Level 3 without spurious `E018`.

#### Scenario: All 24 modules and 223 surface members reconcile across catalog, docs, VM, and C11 (`B06a`, `B06b`)
- **WHEN** the surface parity suite imports all 24 modules and executes valid, boundary, and wrong-type probes across all 223 entries on VM and C11
- **THEN** catalog, lookup, LSP completions, and generated docs agree on all 24 modules with zero unexplained missing or extra symbols, and every supported operation matches between VM and C11.

### Requirement: Compiler fuzzing and sanitizer checks

Local push and release checks SHALL run bounded AST fuzzing and both libFuzzer targets.
Generated C11 SHALL run under AddressSanitizer and UndefinedBehaviorSanitizer with verified instrumentation.
The Tier-0 VM and both native optimization modes SHALL match independent results for generated typed programs.

#### Scenario: An invalid candidate fails closed

- **WHEN** a result differs, instrumentation disappears, verification fails, a sanitizer reports, or a program times out
- **THEN** delivery stops and identifies the failing seed or input
- **AND** recovery requires a passing replay against the selected candidate

### Requirement: Compiler-owned conformance and executable builtin documentation
The compiler SHALL own the conformance sources independently of the retired prototype.
Each registered builtin SHALL have executed examples covering every supported engine and an independent expected result.
Unsupported targets SHALL reject the call explicitly. Missing cases and skipped executions SHALL block delivery.
The reference SHALL derive signatures from the catalog and examples from passing tests.

#### Scenario: An incomplete builtin cannot pass delivery
- **WHEN** a builtin lacks an executed example or its documented result differs from the observed result
- **THEN** delivery fails and identifies the builtin and affected engine

#### Scenario: Verification rejects stale or replaced inputs
- **WHEN** the candidate changes or the conformance run uses a cached native artifact
- **THEN** the suite rejects the evidence and requires a fresh run

### Requirement: 100% reconciled frozen conformance suite (`Gap 10`)
All 167 frozen conformance fixtures SHALL be explicitly reconciled and passing (`167/167`) with pinned resolutions for all 7 historical failures:
1. `pkgs/private/main.prpl` — fix runtime visibility enforcement so `run`/`build` fail `E002` identically to `check`.
2. `lvl_gate` — keep `enum` supported at Level 1 per `specs/compiler-frontend-and-pir/spec.md#L104`, update `lvl_gate` to test a genuine Level 2-only feature (`@async` / physical units / capability gate), and preserve a negative Level 1 rejection test.
3. `sec_scan` — pin `E035` diagnostic code and recovery behavior while recording the approved diagnostic copy update in the conformance expectation.
4. `tool_fmt_bad` & 5. `tool_fmt_ok` — test `prpl fmt --check` (exit 1 `"not canonical"` / exit 0 `"canonical"`) and plain `prpl fmt` (canonical rewrite + idempotence) as distinct expectations.
6. `settings_profile` & 7. `settings_stream` — assert parsed OTLP root/child spans, destinations, drop counts, and stderr contracts rather than brittle legacy summary strings.

All 127 differential `run` replays SHALL also match across VM and native C11 on stdout, exit status, and stderr with zero unexplained divergences.

#### Scenario: Frozen conformance and differential replay pass 167/167 (`B01b`, `B05a`)
- **WHEN** `scripts/run_conformance.py` and the 127-case VM vs C11 differential replay execute against the installed candidate binary in an isolated temporary tree
- **THEN** 167 of 167 fixtures pass with zero silent skips and zero unexplained stdout or stderr divergences.

### Requirement: Type-only custom records in the alpha.3 example
The checker SHALL preserve ordered type arguments through field access, nested record fields and generic accessor calls for previously declared records.

#### Scenario: Payload type survives inference and rejects the wrong result
- **WHEN** a program uses `Route<text,int>` and an accessor with return type `V`
- **THEN** assigning its payload to an integer succeeds, assigning it to text fails with `E005`, and correcting the assignment restores acceptance

#### Scenario: Invalid parameter lists and generic accessor bodies
- **WHEN** a record declaration repeats a parameter, a type application has the wrong arity or kind, or a generic accessor returns a fixed integer for arbitrary `T`
- **THEN** the checker rejects the program with `E005` before execution

### Requirement: Ordered record composition in the alpha.4 preview
A named record SHALL support ordered spreads and `&` composition. Later fields SHALL replace earlier definitions.
An override SHALL preserve its declared type, optional marker and default.
`Omit<T, x | y>` SHALL copy T except for the listed keys.

#### Scenario: Compose and override fields
- **WHEN** a program uses `A & { ...B, name: null }`
- **THEN** the result requires a null name and preserves other fields from A and B
- **WHEN** a parameter requires a text name
- **THEN** the checker rejects the incompatible argument

#### Scenario: Omit fields from one source
- **WHEN** a later spread omits a field already supplied by an earlier record
- **THEN** the earlier definition survives
- **WHEN** a key names no field on the source
- **THEN** the compiler diagnoses the unknown key

#### Scenario: Edit contacts in the browser
- **WHEN** a program iterates postal and email contact records
- **THEN** the browser displays both contacts and permits a shared Boolean field
- **WHEN** the user reads a variant-specific field without narrowing
- **THEN** the checker diagnoses the access and accepts the corrected program
