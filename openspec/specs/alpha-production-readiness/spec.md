# Specification: `v1.0.0-alpha.1` Production Readiness & Ecosystem Completeness

## Purpose

Define the package, tooling, and release requirements for public alpha versions.

## Requirements

### Requirement: Private Repositories, Enterprise Registries, and Safe Secrets / Env Design
The package manager (`prpl-pkg` + `prpl-cli`) and runtime SHALL support authenticated private Git repositories, private HTTPS registries, and environment-backed secrets without ever persisting, logging, or exposing credentials.

#### Scenario: Safe environment-variable authentication for private Git and registries
- **GIVEN** a `pkg.toml` declaring a private `git = "..."` dependency, `[registries]` endpoint, or `[auth]` env-var mapping (referencing env variable NAMES only, never secret values)
- **WHEN** `prpl lock` or `prpl build` runs with `PRPL_GIT_TOKEN` / `PRPL_SSH_KEY` / `PRPL_REGISTRY_TOKEN`
- **THEN** Git executes non-interactively (`GIT_TERMINAL_PROMPT=0`, ephemeral `0600` `GIT_ASKPASS` helper cleaned immediately after exit, `GIT_SSH_COMMAND` with `BatchMode=yes`, `-c protocol.file.allow=user`, `--no-recurse-submodules`), resolves MVS versions via `fetch_dependency`/`resolve_mvs`, and honors `--frozen`, `--offline`, and `[mirrors]`.

#### Scenario: Credential leak rejection and hygiene
- **GIVEN** a `pkg.toml`, `.prpl` file, or command containing embedded URL credentials (`https://user:token@host/...`) or hardcoded secret literals
- **WHEN** the manifest is validated, source is checked, or lockfile is written
- **THEN** the compiler rejects embedded credentials with `E035`/`E050`, scrubs any credential-like substrings from `prpl.lock` and stderr diagnostics, keeps `.env`/`.env.*`/`*.pem`/`*.key` in root and `prpl init` `.gitignore`, and never writes tokens to disk or command-line arguments.

---

### Requirement: Unified Package Reviewer (`prpl audit`) & Production Multi-Package Example
The CLI SHALL provide `prpl audit [--json|--sbom|--licenses|--strict]` unifying SBOM generation, license policy (enforcing `allow_unlicensed = false`), escape-hatch auditing, capability checks, and security checks, demonstrated by a real multi-package production workspace example (`examples/21_payments_workspace/`).

#### Scenario: Audit a workspace
- **WHEN** a developer audits the payments workspace
- **THEN** the report includes package licenses, capabilities, and security findings

---

### Requirement: Built-In Zero-CI Spell Checker (`prpl spell` + LSP) with Word Lists and Exclusions
The toolchain SHALL ship an offline built-in spell checker (`prpl-spell`, `prpl spell [--check|--fix|--json]`, and LSP `W010` quick-fix) covering PRPL comments, `///` doc comments, split identifiers (`snake_case`/`camelCase`), and Markdown prose with:
- Project word lists (`[spell] extra_words = [...]` and `dictionary_file = "prpl.dict"`),
- Explicit word and path exclusions (`[spell] ignore = [...]`, `exclude_paths = [...]`, and inline `// prpl-spell:ignore <words>`).

#### Scenario: Apply a project dictionary
- **WHEN** a project adds a term to its spelling dictionary
- **THEN** the CLI and editor accept that term

---

### Requirement: `1.0.0-alpha.1` Versioning, Attribution, and `std/meta`
The workspace, CLI (`prpl --version`, `prpl about`, `prpl --help`, `man/prpl.1`), `LICENSE`, `README.md`, Docs Portal, Browser IDE, packaging manifests, and `std/meta` (`meta.version()`, `meta.author()`, `meta.about()`, `meta.license()`) SHALL report version `1.0.0-alpha.1` and attribute **PRPL by Radoslav Sandov** under the MIT license.

#### Scenario: Read release metadata
- **WHEN** a program reads the alpha.1 release metadata
- **THEN** the version and author agree with the CLI

---

### Requirement: Modular Design Patterns, Sandboxed Custom `@decorator`, and Override Governance
1. `prpl-cli` and compiler backends SHALL use unified Factory (`BackendFactory`/`BackendSelection`), Command (`CliCommandSpec` dispatch), Pipeline (`CompilePipeline`), and Visitor/Strategy abstractions with zero duplicated command tables or divergent security scanners.
2. User-defined `@decorator` functions SHALL expand at compile time inside a capability-free sandbox (forbidding I/O and mutation inside decorator bodies), preserve parameter/argument handling across VM and C11, and honor strict non-overridable security invariants (`E035` secrets, `E036` weak crypto, `E015` capabilities, `E016` taint, `E049` `spill_policy = "forbid"`).
3. Language-level `[compliance]` gates (`format`, `max_fn_lines`, `max_file_lines`, `max_params`, `max_complexity`, `max_nesting`, `max_escape_hatches`) and `prpl profile` (native + VM wall time, OS RSS, real per-fn alloc bytes, folded call-stack flamegraph export) SHALL execute end-to-end without synthetic stubs.

#### Scenario: Reject decorator I/O
- **WHEN** a decorator requests file access during expansion
- **THEN** the compiler rejects the decorator

---

### Requirement: Cross-OS Interop, SIMD Acceleration, and 5-Domain Compliance
1. The C11 runtime SHALL provide a clean OS abstraction (`runtime/c11/prpl_os.h` + `prpl_sandbox.c`) supporting Linux, macOS, Windows, FreeBSD, and OpenBSD (proper mutexes, threads, sockets, clocks, RSS, atomic replace, and OS-native sandboxing: Landlock/seccomp, Seatbelt, `pledge`/`unveil`, Capsicum, Win32 Job Object + restricted token), exposed via `prpl build --target`.
2. SIMD acceleration SHALL cover AVX2, SSE2, horizontal NEON, and WASM-SIMD128 across slab probing and string/byte primitives (`prpl_memchr`, `prpl_memmem`), and `cap N` loops in C11 SHALL execute on a real bounded worker thread pool.
3. Multi-kernel `@gpu` CLI emission, embedded `no_std` arena rewind + hosted-API rejection, WASM target gates, and HMAC-SHA256 authenticated packed `@stage` transport + atomic JSON-escaped `@checkpoint` SHALL be enforced.

#### Scenario: Reject hosted APIs on embedded targets
- **WHEN** a program requests a hosted API during an embedded build
- **THEN** the compiler rejects that build

---

### Requirement: Unison-Style Content-Addressed Incremental Compilation, JIT/REPL, Sound Refinements, and Zero Leaks
1. `prpl build` SHALL wire tree-shaking (`shake_program`), PIR optimization (`optimize_pir`), precompiled `libprpl_rt_<hash>.a`, and a content-addressed `.prpl-cache/` keyed on alpha-normalized PIR SHA-256 hashes.
2. Cranelift JIT SHALL guard `float` signatures and emit safe `Div`/`Rem` traps (`INT64_MIN / -1`, `/ 0`), and the REPL SHALL support function redefinition, mutable state updates, fault reporting, and `:type`/`:env`/`:ast`/`:load`.
3. Refinement types SHALL compute sound interval arithmetic, enforce refinements on `let`/`=`/`return`, apply flow-sensitive branch narrowing, and discharge provable `F004`/`F003` checks statically.
4. `mem.limit(...)`, loop/break/continue arena rewinds, `prpl_rt_alloc` accounting, and stream handle teardown (`read_lines`/`read_chunks`) SHALL prevent unbounded memory and file-descriptor leaks.

#### Scenario: Reuse unchanged compiled code
- **WHEN** two builds use the same normalized PIR and compilation settings
- **THEN** the second build can reuse the cached artifact

---

### Requirement: `prpl-grep` (`rungrep`) 1:1 `ripgrep` Clone, Benchmarks, Complete Docs, Demos, and Alpha Release
1. PRPL SHALL ship `std/fs` (`fs.exists`, `fs.is_dir`, `fs.walk` with `.gitignore`, `-g` globs, hidden & binary skip) and `std/regex` (linear-time Thompson NFA + bounded Lazy DFA + SIMD literal prefilter, zero catastrophic backtracking).
2. `benchmarks/grep_rg/prpl_grep.prpl` SHALL deliver a 1:1 `ripgrep` CLI clone (local + 2-container `@stage("grep")` with OTel tracing) benchmarked honestly against `/usr/bin/rg` and `GNU grep` on binary size, compile speed, memory, throughput, and ReDoS regexes, visualized interactively in `site/benchmarks.html` and runnable in the Browser IDE.
3. All documentation (including `docs/llms.txt` and `site/` HTML) SHALL pass strict STE/Plain Language (≤20 words/sentence) and renderable Mermaid checks; local 1280×720 VP9 `.webm` demo videos SHALL be recorded in `demos/`; and `scripts/package_release.sh` SHALL emit the complete `v1.0.0-alpha.1` GitHub Release bundle (`prpl`, WASM IDE bundle, `prpl-grep`, `prpl-jq`, SBOM, multi-subject SLSA provenance, `SHA256SUMS.txt`, and `RELEASE_NOTES_v1.0.0-alpha.1.md`).

#### Scenario: Package the alpha.1 command line tools
- **WHEN** the release script packages alpha.1
- **THEN** the bundle includes the compiler, the grep tool, and their checksums

---

### Requirement: Runnable landing page projects
The portal SHALL publish tested programs for an HTTP service, quadratic equations and streaming JSONL.
Each project SHALL include an entry point, input data where needed, and success and failure cases.

#### Scenario: Open a showcase program
- **WHEN** a reader follows a landing page example into the browser IDE
- **THEN** the program matches its tracked source under `examples/site_showcase`
- **AND** the service handles invalid input, the calculator respects its memory budget, and the stream handles invalid rows

### Requirement: Language reference and guided chapters
The documentation SHALL provide a searchable language reference and twelve ordered chapters.
The reference SHALL cover keywords, operator precedence, types, decorators, tests, proofs and diagnostics.
The chapters SHALL use plain explanations, runnable programs and examples of error recovery.

#### Scenario: Learn a language feature
- **WHEN** a reader starts with installation and follows the chapter links
- **THEN** the lessons progress from bindings and text through data, memory, concurrency, streams, units, proofs and HTTP
- **AND** examples use the current compiler syntax
- **AND** the memory chapter illustrates allocation and spill behavior

### Requirement: Single source for guides and examples
The site SHALL provide one HTTP guide and dedicated guides for packages, tools, interop, GPU, embedded targets and observability.
The generator SHALL build navigation, search and example links from the tracked inputs.

#### Scenario: Verify the documentation before release
- **WHEN** the delivery checks rebuild the portal
- **THEN** stale pages, broken links and mismatched IDE projects fail validation
- **AND** prose checks enforce the twenty-word sentence limit
- **AND** browser tests exercise the published examples and navigation

### Requirement: Reuse authenticated release evidence
The release worker SHALL bind completed checks to the candidate revision and verified inputs.
The pre-push hook SHALL verify the same authenticated distribution evidence before reusing completed work.

#### Scenario: Resume an interrupted release
- **WHEN** the operator resumes a release after a completed stage
- **THEN** the worker verifies the saved revision, inputs and outputs before reusing that stage
- **AND** missing or changed evidence prevents reuse
- **AND** a pending upload cannot count as completed publication

---

### Requirement: Alpha language and documentation parity
The compiler SHALL preserve operator meaning across supported execution engines.
The documentation generator SHALL derive lessons from tested examples and compiler metadata.

#### Scenario: Exercise scalar and record expressions
- **WHEN** a program uses ternary choices, right-associative powers, Decimal arithmetic, record spreads or enum keys
- **THEN** supported backends agree on values and reject invalid operands with diagnostics

#### Scenario: Stream typed records
- **WHEN** a schema-checked writer emits delimited text, JSON or JSONL
- **THEN** the writer streams rows and reports an invalid row without silently changing its type

#### Scenario: Rebuild the language book
- **WHEN** a contributor changes a backtick string in a documented test
- **THEN** regeneration reflects its verified output and the book check detects stale pages

### Requirement: Indexed compound updates
The VM and native compiler SHALL evaluate each operand once and apply checked arithmetic to the original element.

#### Scenario: Update the last list element
- **GIVEN** a mutable list containing one integer with value 1
- **WHEN** a function returns index -1 and the program adds 2 in place
- **THEN** the function runs once and the element becomes 3

#### Scenario: Reject invalid updates
- **WHEN** an indexed update exceeds the signed integer range or addresses a missing element
- **THEN** the engine reports F002 or F003 respectively and a subsequent valid run succeeds

### Requirement: Interactive PRPL examples
The site SHALL execute the shipped examples locally in the browser and expose editable PRPL source.

#### Scenario: Compare typed angles across engines
- **WHEN** Hopf Loom scales radian quantities by floating-point values and converts angles to scalars
- **THEN** the VM, C11 and browser produce finite coordinates matching the scalar design
- **AND** the viewer reports frame rate and separates mesh size from peak VM allocation

#### Scenario: Keep playback after losing the GPU
- **WHEN** a physical WebGPU device is lost during Bloody Good playback
- **THEN** the CPU renderer finishes the animation without requiring a reload

#### Scenario: Replay interactive state
- **WHEN** a visitor reverses the Life replay, exports the terminal frame or rewinds the arena
- **THEN** Yesterday recovers an exact past, Event Horizon matches the terminal host and Echo Vault restores prior game state

### Requirement: Candidate evidence
Release qualification SHALL cover the full Rust increment from the previous release and the candidate's published examples.

#### Scenario: Reject stale qualification
- **WHEN** a candidate changes after verification
- **THEN** release checks require fresh evidence for that revision including mutation results, example checks and browser tests
