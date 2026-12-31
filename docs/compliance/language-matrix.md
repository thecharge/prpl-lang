# PRPL Language Compliance Matrix

This matrix tracks 100% compliance across syntax, levels, CLI commands, diagnostics, and all 66 `std/*` modules.
Verify this matrix automatically with `python3 scripts/verify_language_compliance.py --prpl-bin target/release/prpl`.

## 1. Core Syntax Forms Across 8 Backends

All eight backends (`vm-tree`, `vm-slab`, `c11-o0`, `c11-o3`, `llvm`, `cranelift`, `wasm`, `embedded-rv32`) share one semantic specification.

| Syntax Form | GBNF Rule | `vm-tree` | `vm-slab` | `c11-o0` | `c11-o3` | `llvm` | `cranelift` | `wasm` | `embedded-rv32` |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Module imports (`use ... as ...`) | `use-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Public exports (`export ...`) | `export-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Decorators (`@unit`, `@gpu`, `@pure`) | `decorator` | Y | Y | Y | Y | Y | Y | Y | Y |
| Immutable and mutable bindings | `let-stmt` | Y | Y | Y | Y | Y | Y | Y | Y |
| Functions, defaults, variadics | `fn-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Foreign C declarations (`extern fn`) | `extern-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Refined types and `check(...)` | `type-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Algebraic `enum` and `is` narrowing | `enum-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Physical SI units (`<m>`, `<s>`) | `unit-expr` | Y | Y | Y | Y | Y | Y | Y | Y |
| Checked math, `div`, bitwise, power | `expr` | Y | Y | Y | Y | Y | Y | Y | Y |
| Backtick strings and `{expr}` templates | `string-lit` | Y | Y | Y | Y | Y | Y | Y | Y |
| Slices, spreads, destructuring | `bind-pat` | Y | Y | Y | Y | Y | Y | Y | Y |
| Explicit `or` error handling | `or-expr` | Y | Y | Y | Y | Y | Y | Y | Y |
| Pipe chains (`\|>`) and lambdas | `pipe-expr` | Y | Y | Y | Y | Y | Y | Y | Y |
| Loops (`for`, `skip`, `stop`, `cap N`) | `for-expr` | Y | Y | Y | Y | Y | Y | Y | Y |
| Generators (`: yield T`, `yield`) | `yield-stmt` | Y | Y | Y | Y | Y | Y | Y | Y |
| Scoped `defer` and `mem.limit` | `defer-stmt` | Y | Y | Y | Y | Y | Y | Y | Y |
| Tests (`test`, table `for ... in`) | `test-decl` | Y | Y | Y | Y | Y | Y | Y | Y |
| Formal Z3 `prove` blocks | `prove-decl` | Y | Y | Y | Y | Y | Y | Y | Y |

## 2. Language Compliance Levels (1, 2, and 3)

| Level | Rule Set | Enforcement |
| :--- | :--- | :--- |
| Level 1 | Static typing, explicit `or`, checked integer math, canonical GBNF syntax | Enforced by `prpl check --level 1` |
| Level 2 | Level 1 plus `[capabilities]`, taint analysis (`E016`), secret scan (`E035`), weak crypto ban (`E036`), test tiers (`E043`) | Enforced by `prpl check --level 2` |
| Level 3 | Level 2 plus Z3 `prove`, mutation gates (`E041`, `E044`), zero-storage `mem.limit` (`E046`), GPU purity (`E022`), strict taint (`E050`) | Enforced by `prpl check --level 3` |

## 3. Complete CLI Commands and Flags (`prpl --help`)

| Command | Canonical Usage | Category |
| :--- | :--- | :--- |
| `init` | `prpl init [--force] [dir]` | Develop |
| `run` | `prpl run [--vm \| --backend c11\|llvm] [--optimize] [--tree-shake] [--otel <mode>] [--otel-out <path>] [--level N] <file.prpl>` | Develop |
| `build` | `prpl build <file.prpl> [--level N] [--tree-shake] [--optimize] [--target T] [--mcu M] [--backend B] [--gpu-format F] [--container] [-o <out>]` | Develop |
| `fmt` | `prpl fmt [--check\|--stdout] [--max-depth N] <path>` | Develop |
| `fix` | `prpl fix <file.prpl>` | Develop |
| `repl` | `prpl repl` | Develop |
| `lsp` | `prpl lsp` | Develop |
| `mcp` | `prpl mcp [--root <dir>] [--timeout-ms <n>]` | Develop |
| `dap` | `prpl dap` | Develop |
| `learn` | `prpl learn [topic]` | Develop |
| `resume` | `prpl resume <checkpoint.json>` | Develop |
| `check` | `prpl check [--json] [--level N] <file\|directory>` | Verify |
| `test` | `prpl test [--vm] [--json] [--tier unit\|integration\|e2e] [--filter name] [--seed n] [--timeout-ms n] [--fuzz] [--coverage] [--ci\|--update] <file\|directory>` | Verify |
| `config` | `prpl config [--json\|--markdown] [--board <file.toml>]` | Verify |
| `diag` | `prpl diag [code\|--json\|--markdown]` | Verify |
| `prove` | `prpl prove <file.prpl> [--accept-bounded]` | Verify |
| `graph` | `prpl graph <index\|gates\|mutate\|release-plan\|clones\|supply-chain\|triage\|propagate\|fuzz-targets\|fuzz-ingest\|snapshot\|drift\|impact\|affected\|closure\|cache-check\|cache-record\|gc\|status> [--db <path>] [--json]` | Verify |
| `mutate` | `prpl mutate <file.prpl>` | Verify |
| `quality` | `prpl quality [--gate] [--format text\|json\|sarif\|html] [--profile standard\|strict\|enterprise\|safety] [--semver-baseline <surface.json>] [--output <file>] [dir]` | Verify |
| `sec` | `prpl sec <file.prpl>` | Verify |
| `otlp` | `prpl otlp <port>` | Verify |
| `profile` | `prpl profile [--native] [--flamegraph <out>] [--slots] [--otel <mode>] [--otel-out <path>] [--json] <file>` | Verify |
| `ast` | `prpl ast [--json] <file.prpl>` | Verify |
| `shake` | `prpl shake <file.prpl>` | Verify |
| `audit` | `prpl audit [--json\|--sbom\|--licenses\|--strict]` | Verify |
| `spell` | `prpl spell [--check\|--fix\|--json] [--dict <file>] [--exclude <pattern>] [path]` | Verify |
| `doc` | `prpl doc [--readme] [--check] [file]` | Package & Tooling |
| `sig` | `prpl sig [dir]` | Package & Tooling |
| `lock` | `prpl lock [--check\|--frozen\|--upgrade\|--offline]` | Package & Tooling |
| `about` | `prpl about` | Package & Tooling |
| `version` | `prpl version [--explain] [--auto] [--pre <channel>] [--set <bump>] [--json]` | Package & Tooling |
| `publish` | `prpl publish [--registry dir] [--branch b]` | Package & Tooling |
| `update` | `prpl update [--verify <manifest.json>] [--host <host.json>] [--json]` | Package & Tooling |
| `completions` | `prpl completions <bash\|zsh\|fish\|powershell>` | Package & Tooling |
| `help` | `prpl help [--man]` | Package & Tooling |

## 4. Diagnostic Code Coverage (62 Codes)

All 62 codes from `prpl diag --json` are cataloged in [docs/manual/diagnostics.md](../manual/diagnostics.md).

| Group | Count | Codes |
| :--- | :---: | :--- |
| Compile errors (core) | `15` | `E001`, `E002`, `E003`, `E004`, `E005`, `E006`, `E007`, `E008`, `E009`, `E010`, `E012`, `E013`, `E014`, `E015`, `E016` |
| Compile errors (quality & levels) | `15` | `E017`, `E018`, `E019`, `E021`, `E022`, `E030`, `E031`, `E032`, `E033`, `E034`, `E035`, `E036`, `E037`, `E038`, `E039` |
| Compile errors (tests, memory, pkg) | `15` | `E040`, `E041`, `E042`, `E043`, `E044`, `E045`, `E046`, `E047`, `E048`, `E049`, `E050`, `E051`, `E052`, `E053`, `E054` |
| Warnings | `6` | `W001`, `W002`, `W003`, `W004`, `W005`, `W010` |
| Runtime faults | `11` | `F001`, `F002`, `F003`, `F004`, `F005`, `F006`, `F007`, `F008`, `F009`, `F010`, `F011` |

## 5. Standard Library 66-Module Backend Coverage

Every module below matches `STD_MODULES` in `crates/prpl-stdlib/src/effect_modules.rs` and [stdlib-decision-matrix.md](../guides/stdlib-decision-matrix.md).

| Target Profile | Backends | Count | Modules |
| :--- | :--- | :---: | :--- |
| `TargetSupport::ALL` (1/3) | All 8 backends | `14` | `std/bits`, `std/ble`, `std/buf`, `std/bytes`, `std/coap`, `std/compress`, `std/crypto`, `std/csv`, `std/decimal`, `std/encoding`, `std/fixed`, `std/graph`, `std/grpc`, `std/hid` |
| `TargetSupport::ALL` (2/3) | All 8 backends | `14` | `std/html`, `std/iso`, `std/json`, `std/map`, `std/math`, `std/mem`, `std/meta`, `std/mqtt`, `std/once`, `std/path`, `std/pool`, `std/pqc`, `std/probe`, `std/queue` |
| `TargetSupport::ALL` (3/3) | All 8 backends | `13` | `std/quic`, `std/ram`, `std/rpc`, `std/sdio`, `std/search`, `std/set`, `std/sort`, `std/stats`, `std/text`, `std/time`, `std/ui`, `std/usb`, `std/wifi` |
| `TargetSupport::HOSTED` (1/2) | 7 hosted backends | `11` | `std/array`, `std/board`, `std/bpe`, `std/cert`, `std/data`, `std/fft`, `std/frame`, `std/fs`, `std/http`, `std/integrate`, `std/interpolate` |
| `TargetSupport::HOSTED` (2/2) | 7 hosted backends | `10` | `std/linalg`, `std/log`, `std/ndimage`, `std/optimize`, `std/plot`, `std/regex`, `std/signal`, `std/sparse`, `std/spatial`, `std/testing` |
| `TargetSupport::NATIVE_ONLY` | 6 native/VM backends | `4` | `std/db`, `std/gpu`, `std/net`, `std/os` |
