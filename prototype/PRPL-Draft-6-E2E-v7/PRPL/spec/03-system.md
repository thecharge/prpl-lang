---

## 9. Packages

### 9.1 Packages and files

**S-PKG-1** (R-PKG-1) A package is a folder. All `.prpl` files in it share one namespace. Order of files MUST NOT matter.

**S-PKG-2** (R-PKG-11) A file that ends in `_test.prpl` is a test file. It belongs to the package. Builds MUST leave it out. `prpl test` MUST include it.

**S-PKG-3** (R-PKG-3) Names are private to the package. `export` makes a name visible to other packages. Using a private name of another package MUST give error E002.

**S-PKG-4** Top-level statements MUST appear only in the entry file. The entry file is set by `entry` in `pkg.toml`, or is the file given to `prpl run`.

### 9.2 Names and imports

**S-PKG-5** (R-PKG-2, R-PKG-5) `use "p"` imports package `p`. In code, the package is then `p`. `use "p/sub"` imports a sub-folder package, named `sub` in code.

**S-PKG-6** (R-PKG-5) The first part of a `use` path MUST be one of these:

1. `std`, for the standard library
2. The `name` of this package in `pkg.toml`
3. A key in the `[dependencies]` table of `pkg.toml`

**S-PKG-7** (R-PKG-6) Two imports in one file that give the same name in code MUST give error E014. The message MUST say to rename one dependency key in `pkg.toml`.

**S-PKG-8** (R-PKG-6) A dependency key MUST NOT equal a folder name of this package. Otherwise `prpl` MUST give error E014 in `pkg.toml`.

**S-PKG-9** (R-PKG-5) The key renames a dependency: `geo = { package = "geometry", version = "1.2" }`. Code then writes `use "geo"`.

**S-PKG-10** (R-PKG-4) Circular imports MUST give error E013. The message MUST list the whole cycle.

**S-PKG-11** Wildcard imports MUST NOT exist. Every outside name MUST show its package, as in `http.get`.

### 9.3 Versions and resolution

**S-PKG-12** (R-PKG-7) A package identity is its name plus its major version. `json@1` and `json@2` are different packages.

**S-PKG-13** (R-PKG-7) One build MAY hold two major versions of one package. Each importer sees the major version it declared.

**S-PKG-14** (R-PKG-7) Types from different identities are different. Plain records still match by shape, under S-TYP-6.

**S-PKG-15** (R-PKG-8) Within one identity, `prpl` MUST pick a version with minimal version selection. That is the highest minimum that any importer asks for.

**S-PKG-16** (R-PKG-8) `prpl.lock` MUST record, for each package: identity, exact version, source, and SHA-256 hash of its files.

**S-PKG-17** (R-PKG-8) A build with a lock file MUST use exactly the locked versions. A hash mismatch MUST give error E033.

**S-PKG-18** (R-PKG-9) A dependency source is one of: a registry version, a git URL with `tag` or `rev`, or a local `path`.

**S-PKG-19** (R-PKG-9) `[registries]` names private registries. A dependency picks one with `registry = "name"`.

**S-PKG-20** `prpl publish` MUST compare the public signatures with the last version. A breaking change MUST need a new major version.

**S-PKG-21** Every exported symbol MUST be linked under a name made of: package, major version, name, and type hash. Two `extern` symbols with one C name MUST give a link error that names both packages.

### 9.4 Workspaces

**S-PKG-22** (R-PKG-10) A root `pkg.toml` with `[workspace]` lists member folders with `members = ["libs/*", "apps/*"]`.

**S-PKG-23** (R-PKG-10) A workspace MUST have one `prpl.lock` at its root. Members MUST share it.

**S-PKG-24** (R-PKG-10) `[workspace.dependencies]` declares shared versions. A member uses one with `name = { workspace = true }`.

**S-PKG-25** (R-PKG-10) `[workspace.compliance]` sets default gates for members. A member MAY make them stricter, not looser.

### 9.5 Capabilities

**S-PKG-26** (R-PKG-12) `[capabilities]` in `pkg.toml` declares what a package may touch: `net`, `fs`, `exec`, `ffi`, `gpu`.

**S-PKG-27** (R-PKG-12) Using a standard package that needs a capability not declared MUST give error E015.

| Package | Needs |
|---|---|
| `std/http` | `net = true` |
| `std/fs` writes | `fs = "write"` |
| `std/os` | `exec = true` |
| `extern fn` | `ffi = true` |
| `std/gpu` | `gpu = true` |

**S-PKG-28** (R-PKG-12) A dependency MUST NOT use more than its own declared capabilities. An importer MAY lower them: `csv = { version = "1.4", capabilities = { fs = "read" } }`.

**S-PKG-29** (R-PKG-12) A script without `pkg.toml` has every capability. Capabilities apply to packages.

---

## 10. Memory

### 10.0 Settings in `cluster.toml`

```toml
[memory]
backend = "slab"            # auto, tree, or slab
spill = "disk"              # disk or none
budget = "64MB"

[memory.packages]
geometry = "tree"           # this package uses another backend

[scheduler]
mode = "work_stealing"      # or pinned
cores = 4

[telemetry]
mode = "off"                # off, file, or stream
```

**S-SET-1** (R-SET-1) `cluster.toml` next to the program sets how it runs. Every section and key MUST be checked before the program runs. A wrong one is E045.

**S-SET-2** (R-MEM-7, R-SET-1) `[memory] backend` picks the backend for the program. `--memory` on the command line wins over it.

**S-SET-3** (R-MEM-7) `[memory.packages]` MAY give one package another backend. Values still cross packages without conversion, as in S-MEM-12.

**S-SET-4** (R-MEM-7) A library MAY only hint, with `[memory] hint` in its pkg.toml or `@memory` on a function. When the program does not follow a hint, the result is warning W002.

**S-SET-5** (R-DST-1) `[scheduler] mode` is `work_stealing` or `pinned`. With work stealing, the first free worker takes the next round. With pinned, round `i` always runs on worker `i mod n`. `cores` sets the number of workers for `cap auto`. The output MUST be the same in both modes.

**S-SET-6** (R-OBS-2) Telemetry is off by default. `mode = "file"` writes one span per line, in OpenTelemetry JSON, at the end of the run.

**S-SET-7** (R-OBS-2) `mode = "stream"` sends spans while the program runs, without blocking it. A full queue drops spans and counts them.

**S-SET-8** (R-MEM-12) `[memory] budget` sets a memory budget. `prpl profile` MUST say whether the peak stays within it.

**S-MEM-1** (R-MEM-1) Values live in three tiers: the stack, regions, and manual memory.

**S-MEM-2** (R-MEM-1) A value that never leaves its function and has a known size SHOULD live on the stack.

**S-MEM-3** (R-MEM-2) Every task owns a region. Every block inside a task owns a scope in that region.

**S-MEM-4** (R-MEM-2) When a block ends, its scope MUST free all of its memory in one step.

**S-MEM-5** (R-MEM-3) A reference MUST point into its own scope or an older one. It MUST NOT point into a younger scope. Proof P3 shows that this rule prevents use after free.

**S-MEM-6** (R-MEM-4) A returned value MUST go into the caller's scope. Or its pages MUST move to the caller in one step.

**S-MEM-7** (R-MEM-2) A round of a normal loop is a scope, not a task. A round of a `cap` loop runs in a task.

**S-MEM-8** (R-MEM-1) Manual memory comes from `std/pool` or from C. C memory MUST be `@pin` and MUST be freed by C code.

**S-MEM-9** (R-MEM-5) The runtime MUST offer three backends: `tree`, `slab`, and `auto`. All MUST follow S-MEM-3 to S-MEM-6.

**S-MEM-10** (R-MEM-5) Program output MUST NOT depend on the backend. Only time and peak memory MAY differ.

**S-MEM-11** (R-MEM-7) Memory settings belong to the whole program. Only the application's `cluster.toml` MAY set them. A library MAY only hint with `@memory`.

**S-MEM-12** (R-MEM-7) Values MUST cross package boundaries without conversion. All packages share one pointer format and one owner table.

**S-MEM-13** A pointer is a 32-bit slot number in one address space. Each number points to a 16-byte unit. `pointer_bits = 64` raises the limit.

**S-MEM-14** (R-MEM-6) The blackboard is a versioned map. A write makes a new version. A task MUST see one version for its whole life.

- A board keeps values of one type: `let cache: Board<int> = board.open("cache")`.
- `board.put` checks the value. `board.get` gives `T?`.
- Without the declared type, `board.open` is E047.

**S-MEM-15** (R-MEM-6) `board.get_or_make(b, key, make)` MUST run `make` at most once per key at a time. Other callers MUST wait for that result. A failed `make` MUST NOT be stored.

**S-MEM-16** (R-MEM-6, R-CON-5) When rounds of one `cap` loop write the same blackboard key, the write from the highest round number MUST win. So the result does not depend on timing.

### 10.1 Memory boundaries and zero storage

```prpl
use "std/mem"

let result = mem.limit(1_000_000, () => grow(50))
if result is MemoryError.Full(needed, limit) {
    print("out of memory: {needed} more bytes, limit {limit}")
}
```

**S-MEM-17** (R-MEM-11) `spill = "none"` in `cluster.toml` is zero-storage mode. Memory never goes to disk. The mode needs a `budget`, or the result is E045. The bytes alive in all tasks together MUST stay within the budget.

**S-MEM-18** (R-MEM-11) `mem.limit(bytes, f)` runs `f` inside a memory boundary. Its type is `T or MemoryError`, where `f` gives `T`.

- The boundary gives `MemoryError.Full(needed, limit)` when its bytes would pass `bytes`. It does the same when the program would pass its budget.
- The innermost boundary that is passed gives the error.
- The memory of the boundary is freed in one step. The `defer` lines inside it run.
- `mem.limit` also works outside zero-storage mode, as a limit for one task.

**S-MEM-19** (R-MEM-11) Each `cap` round and each generator runs inside the boundaries of the code that started it. Rounds that run at the same time hold their memory at the same time. When one round runs out, the loop stops as in S-CON-6, and the error goes to the boundary.

- A value that a round or a generator yields moves to the task that receives it. It stays counted.
- In a `for` loop over a generator, each item lives in the scope of its own round. It is freed when the round ends, unless the code keeps it.

**S-MEM-20** (R-MEM-11) In zero-storage mode, work that can grow MUST run inside a boundary. Such work is a `cap` loop, a call to a generator, or a recursive call, directly or through other functions. The checker looks at the top-level statements, `main`, and the tests. Growing work outside `mem.limit` there is E046.

**S-MEM-21** (R-MEM-11) An allocation outside every boundary that passes the budget is fault F008. By S-MEM-20, only work that cannot grow runs outside boundaries. So F008 means the budget is too small for that fixed part.

### 10.2 Ring queues and values that pile up in loops

```prpl
use "std/queue"

type Reading = { t: float, value: float }

let recent: Ring<Reading> = queue.ring(100)
for i in 0..1_000_000 {
    queue.push(recent, { t: float(i), value: 0.5 })
}
```

**S-MEM-22** (R-MEM-13) `queue.ring(n)` makes a ring queue with `n` slots. Its type comes from the declared type, as `Ring<T>`.

- `T` MUST have a fixed size: numbers, `bool`, enums without data, and records or sized arrays of them. Other types are E048.
- `queue.push(r, v)` copies `v` into a slot. When the ring is full, the oldest value is overwritten and given back as `T?`.
- `queue.pop(r)` gives the oldest value as `T?`. `queue.len(r)` gives the number of values. `queue.items(r)` gives a new list, oldest first.
- Each slot is counted once, when it is first filled. After that, a push MUST NOT use more memory.
- A size below 1 is fault F005.

**S-MEM-23** (R-MEM-13) A `let mut` made outside a loop can get a new list or record in each round. By S-MEM-5, the region keeps every old value. This is warning W003. The fix says to use a ring for fixed-size values, or `for ... yield` for the others.

---

## 11. Execution

**S-EXE-1** (R-EXE-1) A function that can wait MUST compile to a state machine. A function that never waits MUST use the machine stack.

**S-EXE-2** (R-EXE-1) A trampoline loop on each worker thread MUST run task state machines.

**S-EXE-3** (R-CON-1) The compiler MUST find which functions can wait. A function value stored in a variable counts as one that can wait.

**S-EXE-4** C functions MUST run on a borrowed thread stack. They MUST NOT pause a task.

**S-EXE-5** (R-EXE-2) The runtime MAY move a paused task to disk. `@checkpoint` MUST save a task on its schedule. `prpl resume` MUST continue it.

**S-EXE-6** (R-EXE-3) Code MUST NOT name cores, GPUs, or machines. Only `cluster.toml` places work. The grammar has no syntax for them.

---

## 12. Level 3

**S-L3-1** (R-TYP-1) The sized numbers are `i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32`, `u64`, `usize`, `f16`, `bf16`, `f32`, and `f64`.

**S-L3-2** `std/bits` gives `wrap_add`, `wrap_sub`, `wrap_mul`, `add_carry`, `sub_borrow`, and `mul_wide`. They MUST NOT fault on overflow.

**S-L3-3** (R-L3-1) `sizeof(T)` and `offsetof(T, field)` MUST be known at compile time. Every index MUST be checked. A bad index faults with F003.

**S-L3-4** (R-L3-2) `extern fn` declares a C function. It needs `@allow_unsafe` and the `ffi` capability.

**S-L3-9** (R-L3-2) A call to an `extern fn` MUST cost no more than a C call.

**S-L3-5** (R-L3-3) `@gpu fn` compiles to SPIR-V or PTX. Its body MUST NOT allocate, do I/O, call itself, or wait. Otherwise error E022.

**S-L3-6** (R-L3-3) `gpu.run(kernel, n, args...)` runs the kernel for `i` from 0 to `n - 1`. It pauses the calling task until the GPU finishes.

**S-L3-7** (R-L3-4) `@stage("name")` places a function on the nodes that `cluster.toml` names. A call from another stage MUST add `NodeError` to its error type.

**S-L3-8** (R-L3-4) The transport MUST prefer shared memory, then GPU links, then RDMA, then TCP.

---

## 13. Compliance and security

**S-CMP-1** (R-CMP-1) Every gate has the setting `"off"`, `"warn"`, or `"error"`.

**S-CMP-2** (R-CMP-2) The gates and their defaults per level:

| Gate | Level 1 | Level 2 | Level 3 |
|---|---|---|---|
| `format` | off | warn | error |
| `max_fn_lines` | off | 60 | 50 |
| `max_complexity` | off | 12 | 10 |
| `max_nesting` | off | 4 | 3 |
| `mutation` | off | warn | error |
| `taint` | warn | error | error |
| `secrets` | error | error | error |
| `weak_crypto` | error | error | error |
| `capabilities` | off | error | error |
| `max_escape_hatches` | none | 10 | 3 |

**S-CMP-3** (R-CMP-2) Complexity is 1, plus 1 for each `if`, `for`, `else if`, `&&`, `||`, and `or` action.

**S-CMP-4** (R-CMP-2) With `mutation = "error"`, every `let mut` and `mut` parameter MUST be inside a declaration with `@allow_mutation`. Otherwise error E018.

**S-CMP-5** (R-CMP-3) Every `@allow_mutation`, `@allow_unsafe`, and `@ignore_metric` counts as one escape hatch. Too many MUST give error E019.

**S-CMP-6** `secrets` and `weak_crypto` MUST NOT have escape hatches.

**S-SEC-1** (R-SEC-1) Values from these sources are tainted: `read`, `read_line`, `env`, program arguments, `http` requests and responses, database results.

**S-SEC-2** (R-SEC-1) Taint flows through fields, indexes, text interpolation, function results, and `as`.

**S-SEC-3** (R-SEC-1) The sinks are `db.query`, `os.exec`, file paths for writing, and HTML output. A tainted value at a sink MUST give error E016.

**S-SEC-4** (R-SEC-1) Taint clears only through safe functions: `db.query_with` parameters, `os.run` argument lists, `fs.safe_path`, `html.escape`.

**S-SEC-5** (R-SEC-2) `prpl sec` MUST find likely secrets in code. It MUST ban MD5, SHA-1, DES, RC4, and ECB mode.

---

## 14. Verification and tests

**S-VER-1** (R-VER-1) `prove "name" { }` states a property. `any()` gives any value of its type. `assume` limits the values. `assert` states the fact.

**S-VER-2** (R-VER-1) `prpl prove` MUST lower each block to SMT-LIB and solve it. The result is "proved", "counterexample", or "unknown".

**S-VER-3** (R-VER-1) `int` and sized numbers MUST map to bit-vectors of their exact width. So overflow is exact.

**S-VER-4** (R-VER-1) Loops MUST be unrolled up to a bound. The default bound is 8. `@bound(n)` changes it. A proof holds up to the bound.

**S-VER-5** (R-VER-1) A counterexample MUST be printed in plain English with the concrete values.

**S-VER-6** (R-VER-2) The core rules are proven in `proofs/`. P1 to P5 are listed in section 17.

**S-TST-1** (R-TST-1) `test "name" { }` runs on the real runtime. A failed `assert` fails the test.

**S-TST-2** (R-TST-2) In a `test`, `any()` gives random values that obey the type's limits and checks. The test MUST run 100 times with a fixed seed.

**S-TST-3** (R-MEM-5) `prpl test` MUST run every test in both memory backends. It MUST fail if their outputs differ.

**S-TST-4** (R-TST-3) A test file name ends with `_test.prpl`. A test is a unit test, unless `@integration` or `@e2e` marks it.

**S-TST-7** (R-TST-10) `test "name" for c in cases { }` runs the body once for each case. Each case is its own test, with its own name and result. The name MAY use the case, like `"apply {c.label}"`. Two cases with the same name are E042.

**S-TST-8** (R-TST-10) A factory makes test data. In a `let` with a type, `{ ...any(), name: "Tea" }` makes a valid random value of that type, then sets the named fields. The test runs 100 times, as in S-TST-2.

**S-TST-9** (R-TST-11) `testing.snapshot(value)` compares a value with its saved form in `__snapshots__/`.

- The first run saves it. A changed value fails the test and shows a diff.
- `prpl test --update` saves the new value. `--ci` fails when a snapshot is missing.
- Values are saved in PRPL's printed form, one file per test file.

**S-TST-10** (R-TST-12) `std/testing` also gives `tempdir()`, `mock(url, body, status)`, `mock_down(url)`, and `run(path, options)`.

- `tempdir()` makes an empty folder. It is deleted when the test ends.
- `mock` gives `http.get` a fixed answer in this test only.
- `run` runs a program of the package like a user does. It gives `exit`, `stdout`, and `stderr`.

**S-TST-11** (R-TST-12) A tier says what a test may touch.

- A unit test MUST NOT use files, databases, programs, or the network. A mocked network is allowed. A breach fails the test with fault F007.
- `@integration` allows files and services. `@e2e` also allows `testing.run`.
- A direct call that breaks the tier is E043 before the tests run.

**S-TST-12** (R-TST-12) `prpl test --tier unit|integration|e2e` runs one tier. The report counts the tests of each tier.

**S-TST-13** (R-TST-13) Mutation tests MAY skip a place, but only with a reason.

- `@mutate_skip("reason")` on a function skips its whole body.
- A `// mutate: skip "reason"` comment skips every change on its line. Alone on a line, it skips the next line.
- `[[mutation.exclude]]` in pkg.toml names a file, a line, and a reason.
- A skip without a reason is E044. The report lists each skipped change with its reason.

**S-TST-14** (R-TST-12, R-TST-5) A program that `testing.run` starts MUST use the active mutant of `prpl mutate`. It MUST also report the lines it ran to `prpl test --coverage`. So end-to-end tests count.

**S-TST-5** (R-TST-4) `prpl test --coverage` MUST print how many statements in the package ran. It MUST list each line that never ran. Test files do not count. When the share is below `min_coverage` in `[compliance]`, the result is E040.

**S-TST-6** (R-TST-5) `prpl mutate` MUST make small changes to the code under test, one at a time. It then runs every test against each change.

- A change swaps a comparison or a math sign. Or it flips `true` and `false`. Or it adds 1 to a whole number. Or it removes one statement.
- A change is killed when a test fails. A change that loops forever is killed by fault F006.
- `prpl mutate` MUST print each change that survived, with its file and line, and the score.
- When the score is below `--min` or `min_mutation_score`, the result is E041. E041 also applies when a test fails before any change.

A surviving change is a gap in the tests, or a change that gives the same result. People decide which one it is.

### 14.1 Docs from tests

These rules make the docs a product of passing tests. A page cannot claim what no test shows.

```mermaid
graph LR
    T["test with @doc and /// text"] --> R["prpl doc runs every test"]
    R -->|"all pass"| P["pages, indexes, book.md, kb.json"]
    R -->|"one fails"| N["no pages written"]
    K["kb.toml: section order"] --> P
```

**S-KB-1** (R-TST-6) A test becomes a page when it has `@doc("path")`. Each part of the path is two digits, a dash, and lowercase words, like `"03-loops/02-count"`. Otherwise the result is E038.

**S-KB-2** (R-TST-6, R-DOC-1, R-PER-1) The `///` lines right above the test are the page text, in Markdown. The first line MUST be a `#` heading, the page title. Each sentence MUST have at most 20 words. Otherwise the result is E039.

**S-KB-3** (R-TST-6) `prpl doc` MUST run every test of the package in both backends first. When one test fails, it MUST write no pages and exit with code 1.

**S-KB-4** (R-TST-6) A page MUST show, in this order: the title, the text, the recipe, the helpers, the output, and a footer.

- The recipe is the exact text of the test, without the `@doc` line.
- The helpers are the functions and types of the same file that the test uses, directly or not. Test data factories appear here.
- The output is the exact text that the test printed.
- The footer names the test, its file and line, and a fingerprint. The fingerprint is the first 12 hex digits of a SHA-256 over the recipe, the helpers, and the output.

**S-KB-5** (R-TST-6) `kb.toml` in the package folder MUST give a title to every folder of the book under `[sections]`. A missing title is E037. Two pages MUST NOT share a path, or a number in one folder. Otherwise the result is E038.

**S-KB-6** (R-TST-6, R-PER-2) `prpl doc` MUST write these files to `docs/`, or to the folder that `--out` names:

- one Markdown file per page, with links to the page before and after it,
- one `index.md` per folder, with its children in number order,
- `index.md` at the top, with a Mermaid diagram of the sections,
- `book.md`, the whole book in reading order, for people,
- `kb.json`, the same content as data, for tools and language models.

It MUST delete other `.md` and `.json` files in that folder.

**S-KB-7** (R-TST-6) `prpl doc --check` MUST exit with code 1 when a file on disk differs from what `prpl doc` would write. It MUST list each such file.

**S-KB-8** (R-TST-6) The same source MUST give the same bytes. The pages hold no dates and no times.

---

## 15. Tools and contracts

**S-TOOL-1** (R-TOOL-1, R-TOOL-4) One program, `prpl`, MUST provide every command below.

| Command | Contract |
|---|---|
| `prpl run file.prpl` | Runs the file. Exit code 0, 1 for `exit "msg"`, 2 for a fault, 3 for a compile error. |
| `prpl test` | Runs tests. Exit code 0 when all pass. |
| `prpl prove` | Runs `prove` blocks. Exit code 0 when all are proved. |
| `prpl check --json` | Prints a JSON list of diagnostics, as in S-TOOL-2 |
| `prpl fix` | Applies the patches from `check` |
| `prpl ast --json` | Prints the AST with metadata, as in S-TOOL-3 |
| `prpl fmt --check` | Exit code 0 when the file is canonical |
| `prpl sec` | Prints taint, secret, crypto, and escape-hatch findings |
| `prpl build --profile` | Prints tasks, region peaks, and time per function |
| `prpl test --coverage` | Also prints statement coverage, as in S-TST-5 |
| `prpl mutate` | Runs mutation tests, as in S-TST-6 |
| `prpl doc` | Writes the book from passing tests, as in section 14.1 |
| `prpl shake` | Lists the declarations that the build leaves out, as in S-TOOL-6 |

**S-TOOL-2** (R-TOOL-3) A diagnostic MUST have: `code`, `file`, `line`, `message`, `why`, and `fix`. `fix` MAY have `patch`, a list of `{ line, replace, with }`.

**S-TOOL-6** (R-TOOL-7) `prpl shake` MUST list each function and type that no root reaches. The roots are the top-level statements, `main`, and the tests of the entry package. For a library, the roots are its exported names. `--no-tests` leaves the tests out. The compiler MUST leave these declarations out of the build.

**S-TOOL-3** (R-TOOL-2, R-GEN-2) Each function node in `prpl ast --json` MUST have `meta` with: `lines`, `complexity`, `nesting`, `mutations`, `allocations`, `taint`, `errors`, `waits`, and `escape_hatches`.

**S-TOOL-4** (R-TOOL-5) `llms.txt` MUST teach Levels 1 and 2 in under 4,000 tokens.

