# PRPL Language (`1.0.0-alpha.4`)

> **PRPL** — Intuition follows form. Form follows function.

## What Is PRPL?

PRPL is a compiled programming language that reads like Python and runs like C.
It has no garbage collector, no hidden pauses, and strict compile-time safety.
You can build CLI tools, streaming data pipelines, web apps, and embedded firmware.
Every example below comes from a passing end-to-end test.

```mermaid
flowchart LR
    SRC["PRPL Source"] --> CHK["Type + Safety + Spell Checks"]
    CHK --> PIR["PIR + Unison CAS Cache"]
    PIR --> NAT["Native C11 / LLVM / SIMD"]
    PIR --> WASM["WASM + Browser IDE"]
    PIR --> SMT["Z3 Formal Proofs"]
```

## Try PRPL Now

- **Browser IDE (zero install)**: Open the [PRPL Browser IDE](https://thecharge.github.io/prpl-lang/ide/) or run `./scripts/dev_pages.sh`.
- **Interactive 1 GB Benchmark & OTel Explorer**: View [live 14 MB streaming results](https://thecharge.github.io/prpl-lang/benchmarks.html).
- **Language Book & Guides**: Read the [PRPL Language Book](docs/language/index.md) and [20 runnable examples](examples/README.md).

## Install and Hello World

Install PRPL on Linux or macOS without Rust, Python, or system Z3:

```bash
# Quick install script (or use Homebrew, APT, WinGet, or Docker)
./scripts/install.sh

# Or run in a clean rootless container
docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain .

# Create and run your first program
prpl init hello
prpl run examples/01_hello.prpl
prpl build examples/01_hello.prpl -o ./hello_bin && ./hello_bin
```

## Verified Native Math and Functions
PRPL compiles typed functions directly to native machine code through strict ISO C11.
Every integer operation checks overflow automatically and traps `F002` instead of wrapping.
You can run the same source file on the VM or as a standalone native binary.

```prpl
fn double(n: int): int {
    return n * 2
}

test "compiled native functions" {
    let mut total = 0
    for i in 1..5 {
        total += double(i)
    }
    assert(total == 20, "sum of doubles is 20")
    print("total = {total}")
}
```

Output:

```text
total = 20
```

Verified native test: `compiled native functions` (fingerprint `5d0c2c22371e`).

## Verified CSV Validation at Native Speed
External files return opaque `Data` that cannot be used until validated with `as`.
A single `type` declaration defines field bounds, text lengths, and default values.
Invalid rows return a typed error that you handle explicitly with `or`.

```prpl
type Person = {
    name: text(1, 50)
    age: int(0, 150)
    city: text = "unknown"
}

test "native csv validation matches oracle" {
    let people = read("data/people.csv") as Person[] or exit "Cannot read people.csv"
    let mut adults = 0
    for p in people {
        if p.age >= 18 {
            adults += 1
            print("{p.name} from {p.city} is an adult")
        }
    }
    assert(adults == 2, "two adults in sample")
    print("{adults} adults out of {len(people)} people")
}
```

Output:

```text
Ada from London is an adult
Chen from Taipei is an adult
2 adults out of 4 people
```

Verified native test: `native csv validation matches oracle` (fingerprint `5bee5181a208`).

## Documentation and Capability Guides

- Language Book: [docs/language/index.md](docs/language/index.md).
- Compiler Internals Book: [docs/internals/index.md](docs/internals/index.md).
- Syntax Reference: [docs/PRPL-Syntax.md](docs/PRPL-Syntax.md).
- Full CLI Reference: [docs/guides/cli-reference.md](docs/guides/cli-reference.md).
- Building From Source: [docs/guides/building-from-source.md](docs/guides/building-from-source.md).
- Packages, Private Repos & Secrets: [docs/guides/packages-and-deps.md](docs/guides/packages-and-deps.md).
- Built-Ins & Standard Library: [docs/guides/stdlib-reference.md](docs/guides/stdlib-reference.md).
- Decorators, Quality, Spell & Profiling: [docs/guides/decorators-and-quality.md](docs/guides/decorators-and-quality.md).
- Cross-OS, SIMD, GPU & Embedded MCUs: [docs/guides/targets-and-os.md](docs/guides/targets-and-os.md).
- Honest Language Comparison: [docs/guides/language-comparison.md](docs/guides/language-comparison.md).
- Memory Backends and `cluster.toml`: [docs/guides/memory-and-cluster.md](docs/guides/memory-and-cluster.md).
- OpenTelemetry Observability: [docs/guides/observability-otel.md](docs/guides/observability-otel.md).
- Distributed `@stage` and Checkpoints: [docs/guides/distributed-stages.md](docs/guides/distributed-stages.md).
- Packaging and Clean-Host Install: [docs/guides/packaging-install.md](docs/guides/packaging-install.md).
- Plain-English Glossary: [docs/guides/glossary.md](docs/guides/glossary.md).
- Runnable Examples: [examples/README.md](examples/README.md).
- Coding Guidelines: [docs/guidelines/CODING_GUIDELINES.md](docs/guidelines/CODING_GUIDELINES.md).
- STRIDE Threat Model: [docs/guidelines/THREAT_MODEL.md](docs/guidelines/THREAT_MODEL.md).
- Local Setup and Workflow: [docs/dev/LOCAL_SETUP.md](docs/dev/LOCAL_SETUP.md) and [docs/dev/WORKFLOW.md](docs/dev/WORKFLOW.md).

## About and License

PRPL (`1.0.0-alpha.4`), created by Radoslav Sandov ([sndv.xyz](https://sndv.xyz)), is licensed under the MIT License.
Source code and binaries ship under the [MIT License](LICENSE).
