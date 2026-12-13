## MODIFIED Requirements

### Requirement: Unified Package Reviewer (`prpl audit`) & Production Multi-Package Example
The CLI SHALL provide `prpl audit [--json|--sbom|--licenses|--strict]` unifying SBOM generation, license policy (enforcing `allow_unlicensed = false`), escape-hatch auditing, capability checks, and security checks, demonstrated by a real multi-package production workspace example (`examples/21_payments_workspace/`).

#### Scenario: `prpl audit` rejects denied or unlicensed transitive dependencies unless scoped exception matches (`B12e`)
- **WHEN** `prpl audit --strict` runs on a workspace containing a denied or unlicensed transitive dependency, then with a matching scoped exception, then with an out-of-scope version bump
- **THEN** `E052` identifies the exact responsible dependency path, only the matching scoped exception permits the build, and `--sbom` / `--licenses` match every node and edge in the resolved lock graph.

### Requirement: Built-In Zero-CI Spell Checker (`prpl spell` + LSP) with Word Lists and Exclusions
The toolchain SHALL ship an offline built-in spell checker (`prpl-spell`, `prpl spell [--check|--fix|--json]`, and LSP `W010` quick-fix) covering PRPL comments, `///` doc comments, split identifiers (`snake_case`/`camelCase`), and Markdown prose with:
- Project word lists (`[spell] extra_words = [...]` and `dictionary_file = "prpl.dict"`),
- Explicit word and path exclusions (`[spell] ignore = [...]`, `exclude_paths = [...]`, and inline `// prpl-spell:ignore <words>`).

#### Scenario: CLI and LSP share `[spell]` lists, exclusions, and forbidden words (`B11d`, `B13a`)
- **WHEN** `prpl spell --check`, `prpl spell --json`, and `prpl-lsp` analyze a project with `dictionary_file`, `extra_words`, `ignore`, `forbidden_words`, and inline `// prpl-spell:ignore`
- **THEN** CLI and LSP report the exact same spans, protect strings/URLs/code tokens byte-for-byte, and fail non-zero on forbidden words or missing target paths.

### Requirement: `1.0.0-alpha.1` Versioning, Attribution, and `std/meta`
The workspace, CLI (`prpl --version`, `prpl about`, `prpl --help`, `man/prpl.1`), `LICENSE`, `README.md`, Docs Portal, Browser IDE, packaging manifests, and `std/meta` (`meta.version()`, `meta.author()`, `meta.about()`, `meta.license()`, `meta.git_rev()`, `meta.lock_sha256()`) SHALL report the exact candidate release version (`1.0.0-beta.1` for Beta) and attribute **PRPL by Radoslav Sandov (`sndv.xyz`)** under the MIT license.

#### Scenario: All CLI, docs, and `std/meta` surfaces agree on version, revision, and attribution (`B11a`, `B17b`)
- **WHEN** `prpl --version`, `prpl about`, `man/prpl.1`, and a program calling `meta.version()`, `meta.author()`, `meta.license()`, `meta.git_rev()`, and `meta.lock_sha256()` run from an installed release
- **THEN** every surface reports the exact candidate version, real build revision, non-zero lock digest when locked, MIT license, and `Radoslav Sandov (sndv.xyz)` attribution.

### Requirement: Modular Design Patterns, Sandboxed Custom `@decorator`, and Override Governance
1. `prpl-cli` and compiler backends SHALL use unified Factory (`BackendFactory`/`BackendSelection`), Command (`CliCommandSpec` dispatch), Pipeline (`CompilePipeline`), and Visitor/Strategy abstractions with zero duplicated command tables or divergent security scanners.
2. User-defined `@decorator` functions SHALL expand at compile time inside a capability-free sandbox (forbidding I/O and mutation inside decorator bodies), preserve parameter/argument handling across VM and C11, and honor strict non-overridable security invariants (`E035` secrets, `E036` weak crypto, `E015` capabilities, `E016` taint, `E049` `spill_policy = "forbid"`).
3. Language-level `[compliance]` gates (`format`, `max_fn_lines`, `max_file_lines`, `max_params`, `max_complexity`, `max_nesting`, `max_escape_hatches`) and `prpl profile` (native + VM wall time, OS RSS, real per-fn alloc bytes, folded call-stack flamegraph export) SHALL execute end-to-end without synthetic stubs.

#### Scenario: Custom `@decorator` expansion respects step budgets and non-overridable security policies (`B03b`, `B03c`)
- **WHEN** a project expands custom `@decorator` functions with valid overrides, an unreasoned policy exception, a forbidden effect inside a decorator, and an infinite expansion hitting the step budget
- **THEN** valid expansions preserve exact argument order and call counts across VM and C11, while forbidden effects, unreasoned overrides, and step-budget overruns are rejected statically before execution.

### Requirement: Cross-OS Interop, SIMD Acceleration, and 5-Domain Compliance
1. The C11 runtime SHALL provide a clean OS abstraction (`runtime/c11/prpl_os.h` + `prpl_sandbox.c`) supporting Linux, macOS, Windows, FreeBSD, and OpenBSD (proper mutexes, threads, sockets, clocks, RSS, atomic replace, and OS-native sandboxing: Landlock/seccomp, Seatbelt, `pledge`/`unveil`, Capsicum, Win32 Job Object + restricted token), exposed via `prpl build --target`.
2. SIMD acceleration SHALL cover AVX2, SSE2, horizontal NEON, and WASM-SIMD128 across slab probing and string/byte primitives (`prpl_memchr`, `prpl_memmem`), and `cap N` loops in C11 SHALL execute on a real bounded worker thread pool.
3. Multi-kernel `@gpu` CLI emission, embedded `no_std` arena rewind + hosted-API rejection, WASM target gates, and HMAC-SHA256 authenticated packed `@stage` transport + atomic JSON-escaped `@checkpoint` SHALL be enforced.

#### Scenario: Rootless sandbox, SIMD edge lengths, and 5-domain builds enforce boundaries (`B05b`, `B17d`)
- **WHEN** `examples/18_rootless_container` runs under minimal OS sandbox permissions (denied write vs permitted write) and SIMD primitives execute on lengths `0`, `1`, `lane-1`, `lane`, and `lane+1`
- **THEN** denied writes fail cleanly without filesystem changes, permitted writes succeed, and SIMD scalar tails match reference bytes across aligned and unaligned inputs.

### Requirement: Unison-Style Content-Addressed Incremental Compilation, JIT/REPL, Sound Refinements, and Zero Leaks
1. `prpl build` SHALL wire tree-shaking (`shake_program`), PIR optimization (`optimize_pir`), precompiled `libprpl_rt_<hash>.a`, and a content-addressed `.prpl-cache/` keyed on per-unit alpha-normalized PIR SHA-256 hashes.
2. Cranelift JIT SHALL guard `float` signatures and emit safe `Div`/`Rem` traps (`INT64_MIN / -1`, `/ 0`), and the REPL SHALL support function redefinition, mutable state updates, fault reporting, and `:type`/`:env`/`:ast`/`:load`.
3. Refinement types SHALL compute sound interval arithmetic, enforce refinements on `let`/`=`/`return`/aliases/fields/casts, apply flow-sensitive branch narrowing, and discharge provable `F004`/`F003` checks statically.
4. `mem.limit(...)`, loop/break/continue arena rewinds, pre-alloc `prpl_rt_alloc` accounting, and stream handle teardown (`read_lines`/`read_chunks`) SHALL prevent unbounded memory and file-descriptor leaks.

#### Scenario: REPL state preservation, corrupted-cache recovery, and `INT64_MIN / -1` trap (`B04a`, `B05b`, `B11b`)
- **WHEN** a REPL session defines `x = 7`, submits a type error, and prints `x`; a corrupted `.prpl-cache/` entry is encountered during incremental rebuild; and `INT64_MIN / -1` runs on Cranelift/VM/C11
- **THEN** REPL preserves `x = 7` after the error, the corrupted cache entry is rejected and recompiled to match a clean build, and `INT64_MIN / -1` traps deterministically without UB.

### Requirement: `prpl-grep` (`rungrep`) 1:1 `ripgrep` Clone, Benchmarks, Complete Docs, Demos, and Release
1. PRPL SHALL ship `std/fs` (`fs.exists`, `fs.is_dir`, `fs.walk` with `.gitignore`, `-g` globs, hidden & binary skip) and `std/regex` (linear-time Thompson NFA + bounded Lazy DFA + SIMD literal prefilter, zero catastrophic backtracking).
2. `examples/prpl_grep/` SHALL deliver a 1:1 `ripgrep` CLI clone (local + 2-container `@stage("grep")` with OTel tracing) benchmarked honestly against `/usr/bin/rg` and `GNU grep` on binary size, real measured compile speed, memory, throughput, and ReDoS regexes, visualized interactively in `site/benchmarks.html` and runnable in the Browser IDE.
3. All documentation (including `docs/llms.txt` and `site/` HTML) SHALL pass strict STE/Plain Language (<=20 words/sentence) and renderable Mermaid checks; local demo videos SHALL be recorded in `demos/`; and `scripts/package_release.sh` SHALL emit the complete candidate release bundle (`prpl`, WASM IDE bundle, `prpl-grep`, `prpl-jq`, SBOM, matching multi-subject SLSA provenance, `SHA256SUMS.txt`, and release notes).

#### Scenario: `prpl-grep` matches `rg` outputs and status across stdin, files, regex, and ReDoS cases (`B21a`)
- **WHEN** `prpl-grep` executes its 54-case parity suite plus ReDoS and 2-container `@stage("grep")` workloads against `rg`
- **THEN** stdout bytes and exit codes match `rg` across empty, rare, dense, regex, and no-trailing-newline inputs, linear-time regex completes without exponential blowup, and published benchmark reports bind every figure to the candidate binary SHA-256.
