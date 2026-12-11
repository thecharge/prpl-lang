# PRPL, end to end

This package holds the whole PRPL language. It has the requirements, the normative spec, the grammar, a working VM, tests, proofs, and a traceability report. Two books come from passing tests.

> Intuition follows form. Form follows function.

## Start here

| File | What it is |
|---|---|
| `BACKLOG.md` | The verdict, what is missing, the delivery phases, and decisions for you |
| `PRPL-Syntax.md` | The whole syntax on one page, with every keyword and symbol |
| `book/docs/index.md` | PRPL by Example: 33 pages from 42 passing test cases |
| `docs/vm/index.md` | Inside the PRPL VM: 39 pages from the VM's own tests |
| `ide/README.md` | The web IDE: Docker Compose, language server, editor, and its tests |
| `SPEC.md` | The normative spec: 254 numbered rules |
| `REQUIREMENTS.md` | Your requirements from v0.1, v0.2, and this chat, each with an ID |
| `TRACEABILITY.md` | Each requirement, its rules, and the tests and proofs behind it |
| `quality/REPORT.md` | Lint, format, SAST, dead code, coverage, and mutation results for the VM |
| `EXAMPLES-OUTPUT.txt` | Real output of the example programs on the VM |
| `llms.txt` | The short reference for AI models |
| `prpl.gbnf` | The grammar for constrained decoding |

## Web IDE

```text
docker compose up --build        # then open http://localhost:8080
ide/e2e/run.sh                   # build, start, and test the stack in a real browser
```

The IDE runs the real VM in a container, with a language server. `ide/README.md` describes it.

## Run it

You need Python 3.11 or later. `pip install z3-solver` adds the prover. `pip install ruff bandit vulture coverage` adds the quality gates.

```text
./check_all.sh                               # every check below, in order
vm/prpl run examples/01_adults.prpl          # run a program
vm/prpl test book --coverage                 # tests, and the lines that never ran
vm/prpl mutate book                          # do the tests catch small bugs?
vm/prpl doc book                             # write the book from passing tests
vm/prpl shake --level 2 examples/05_science.prpl  # code the build leaves out
vm/prpl prove --level 3 examples/06_proofs.prpl
python3 vm/tests/run.py                      # the VM's own tests, and the VM book
python3 quality/vm_quality.py                # quality gates for the VM code
python3 quality/mutate_vm.py --sample 40     # mutation tests for the VM, about 4 minutes
```

## What the VM checks before it runs

The static type checker gives every expression a type. It finds type errors in functions that never run. An error found only while running exits with code 4, because it is a checker bug.

## Memory limits

`mem.limit(bytes, f)` gives the value of `f`, or `MemoryError.Full`. In zero-storage mode (`spill = "none"` in `cluster.toml`), `cap` loops, generators, and recursion must run inside it. Rounds that run at the same time hold their memory at the same time.

## Testing in PRPL

`test "apply {c.label}" for c in cases { }` gives one test per case. `{ ...any(), name: "Tea" }` is a factory. `std/testing` has snapshots, temp folders, web mocks, and `run` for end-to-end tests. `@integration` and `@e2e` are tiers. `prpl test --tier`, `--update`, and `--ci` work. Coverage and mutation tests count end-to-end tests too.

## Docs that tests write

A test with `@doc("path")` and `///` text above it becomes a page. `prpl doc` runs every test first. If one fails, it writes no pages. So each page shows real code and real output.

```prpl
/// # Count
/// `0..3` means 0, 1, and 2. The last number is not part of it.
@doc("04-loops/02-count")
test "count" {
    for i in 0..3 {
        print(i)
    }
}
```

`kb.toml` gives the order and titles of the sections. Each page also lists the helpers and factories that the test uses. `book.md` holds the whole book for people. `kb.json` holds it for tools and models.

## Layout

| Folder | Contents |
|---|---|
| `spec/` | The parts of `SPEC.md` |
| `vm/` | The PRPL VM: lexer, parser, checker, interpreter, prover, package manager, and the `prpl` command |
| `vm/tests/` | The VM's own unit, integration, and e2e tests, written as doc tests with factories |
| `book/` | The PRPL book: a small shop module and its tests |
| `conformance/` | 145 tests. Each names the spec rules it covers. |
| `proofs/` | P1 to P5, checked with Z3 |
| `quality/` | Quality gates and mutation tests for the VM |
| `ide/` | The web IDE: VM service, IDE service, editor, and browser tests |
| `docker/` | The images for the two services |
| `examples/` | Seven programs, from Level 1 to Level 3 |

## What is checked by machine

- **Grammar:** every code block in the spec, the syntax file, `llms.txt`, and both books parses on two grammar engines.
- **Plain English:** every sentence has 20 words or fewer.
- **Conformance:** all tests pass on the VM. Each static error must also come from `prpl check`, which runs nothing.
- **Books:** each page matches a passing test. `--check` fails on any drift.
- **Proofs:** 54 lemmas proved and 5 negative controls refuted.
- **VM quality:** lint, format, SAST, and dead-code scans are clean. Coverage is at least 80%.
- **Traceability:** every requirement maps to at least one spec rule.

## What is not done yet

`BACKLOG.md` has the full list, with phases and acceptance checks. In short:

- **A compiler.** The VM is an interpreter. No native, WASM, embedded, or GPU build exists yet.
- **A real memory runtime.** The VM counts bytes. Spill, cold memory, zero storage, and compaction are backlog items.
- **Distribution.** Only a node failure is simulated.
- **Speed.** No SIMD, optimizer, or JIT.
- **Tools.** The language server has no rename or formatting yet. No man pages or tree-sitter grammar.
- **Lean.** The proofs use Z3, because Lean's download server was blocked here.
- **People studies.** The learner study and the 1B-model benchmark need people and a model.
