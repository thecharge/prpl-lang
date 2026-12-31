# How the PRPL Hypergraph Works

PRPL stores your project structure, proofs, tests, and build history in one local SQLite file: `.prpl/hypergraph.sqlite`.
This guide explains how that graph is built, queried, and used by the compiler and by PRPL programs.

## 1. Two Layers: Durable SQLite + Fast Packed CSR

The hypergraph separates durable storage from fast memory queries.

```mermaid
flowchart LR
    Src["Source files (.prpl, .rs, .c, .py)"] --> Idx["prpl graph index"]
    Idx --> DB[".prpl/hypergraph.sqlite\n(nodes, edges, incidence)"]
    DB --> CSR["Packed CSR Projection\n(in-memory contiguous arrays)"]
    Delta["Sorted Delta Overlay\n(live edits, 23.7 us)"] --> CSR
    CSR --> Q1["Impact & Affected Gates"]
    CSR --> Q2["Risk Propagation & Fuzz Targets"]
    CSR --> Q3["Incremental Mutation Selection"]
```

- **SQLite is the source of truth.** It holds three simple tables: `nodes`, `edges`, and `incidence`. Each record has a `UUIDv7` key and a content hash.
- **Packed CSR is a disposable read view.** Heavy traversals project the SQLite incidence table into contiguous `u32` offset arrays in memory.
- **Exact parity by construction.** `prpl graph verify-csr --json` checks that the Packed CSR view and delta overlay match SQLite bit-for-bit. Warm sweeps on this 3,246-file repo run **5.71x faster** than SQLite (`47.23 ms` vs `269.44 ms`).

## 2. How Incremental Indexing & Red-Green Cutoffs Work

When you edit a file, PRPL does not rebuild or re-check the whole repository.

1. `prpl graph index` hashes each file and skips unchanged files immediately.
2. For each changed file, `prpl-query` extracts **six typed symbol facets**:
   - Signature (name, parameter types, return type)
   - Body hash (normalized implementation)
   - Proof contracts (`requires` / `ensures` / `proof` blocks)
   - Memory and capability effects (`mem.limit`, `cap`, I/O)
   - Taint and security sinks
   - Test coverage links (`idx:covers`)
3. **Red-green cutoff:** Body-only edits keep downstream callers green when signatures, contracts, and effects stay unchanged. If the signature or contract changes, downstream dependents mark dirty (red) and recompute through Tarjan strongly connected components.

Inspect facet changes at any time with:

```bash
prpl graph diff-facets --json
```

## 3. Five-State Evidence Lattice (`PROVED` to `FAILED`)

Every verification command emits a typed `EvidenceLevel` instead of an untyped pass/fail boolean:

| Level | Meaning | Can enable unsafe/unchecked optimizations? |
| :--- | :--- | :--- |
| `PROVED` | Mathematically verified by Z3/SMT (unsat) | Yes (via `PcoLedger`) |
| `BOUNDED` | Checked up to a finite bound or sample count | No |
| `TESTED` | Passed runtime unit/integration/e2e tests | No |
| `UNKNOWN` | Not checked or solver timed out | No (fails closed) |
| `FAILED` | Counterexample, fault, or test failure found | No (blocks release) |

`prpl prove --json`, `prpl test --json`, `prpl graph gates --json`, and the Browser WASM runner all report this lattice. A lower level can never be promoted to `PROVED`.

## 4. SQ8 Vector Interning & Clone Detection

Every indexed function also gets a compact quantized vector (`SQ8`) stored in a deduplicated vector dictionary:

- Identical or near-identical function bodies share dictionary slots.
- `prpl graph clones` scans only newly changed functions against the dictionary instead of re-running all-pairs comparisons. On 16,783 functions, incremental 1-function clone checks run in **`26.07 ms`** (**56.9x faster** than `1,482.3 ms` all-pairs) with exact parity.
- **Safety rule:** Vector similarity ranks candidates for review and fuzzing. It never skips required dependency or security checks.

## 5. Incremental Mutation Testing (`prpl graph mutate`)

Traditional mutation testing recompiles and runs the entire test suite for every mutant. PRPL avoids that in three steps:

1. **Function-scoped caching:** Untouched functions whose body hash and covering tests did not change reuse their cached SQLite mutation result.
2. **Reverse coverage lookup:** Packed CSR `idx:covers` edges select only the tests that actually reach the mutated function.
3. **Single-compile schemata (`PRPL_MUTANT_ID`):** Mutants in a function compile once and select the active mutant at runtime via `PRPL_MUTANT_ID`.

## 6. Proof-Carrying Optimization (`PcoLedger`)

During `prpl build`, verified facts feed directly into C11 and LLVM lowering:

- **`RegionRewind`:** Reclaims loop scratch memory at iteration boundaries. It only fires when the loop cannot leak heap references.
- **`BoundsCheckElision`:** Emits direct strided loads (`1 ns/read`) when loop bounds are proved within array length.
- **Stream fusion & buffer reuse:** Collapses chained `yield` loops and reuses unique buffers in place. It falls back to checked allocation when uniqueness is `UNKNOWN`.

Emit and verify the optimization receipt for any build:

```bash
prpl build --backend c11 --emit-pco pco.json examples/x_algorithm/main.prpl -o /tmp/x_algo
python3 -B scripts/verify_pco_receipt.py pco.json
```

## 7. Using `std/graph` Inside PRPL Programs

PRPL programs can build and query bounded in-memory hypergraphs directly using `std/graph`:

```prpl
use `std/graph`

let mut g = graph.new()
g = graph.add_node(g, `parse`)
g = graph.add_node(g, `check`)
g = graph.add_edge(g, [`parse`, `check`], 1)
let csr = graph.pack(g)
let hit = graph.affected(g, [`parse`])
assert(csr.node_count == 2 && hit.len == 2, `packed csr and impact match`)
```

- Works identically on the Tier-0 VM, native C11, and LLVM.
- Runs inside `mem.limit` arenas with flat memory usage.
- Programs that do not import `std/graph` link **zero** graph runtime code (`StdRuntimeFeatures::GRAPH`).
- See the complete runnable example in `examples/hypergraph_flow/`.

## 8. Unified Multi-Domain Analysis (`prpl graph analyze`)

PRPL turns the same hypergraph and `HyperVec` index into an extensible program analyzer.
One shared `AnalysisContext` loads SQLite, Packed CSR, and SQ8 vectors once.
Each registered `AnalysisStrategy` borrows that context without repeating traversals.

```bash
prpl graph analyze --json
prpl graph analyze --domain sast_cxast --strict
prpl graph analyze --config pkg.toml
```

| Strategy ID | Domain | What It Checks |
| :--- | :--- | :--- |
| `sast_cxast` | Security | Secret sinks, cross-crate env-to-sink paths, `unsafe` policy, and dynamic `STRIDE` test links |
| `memory_leaks` | Memory | Transitive non-rewinding loop leaks, allocation hotspots, and C11 memory sinks |
| `perf_clones` | Performance | High-complexity or high-fan-out functions and `HyperVec` Type-2/Type-3 clones |
| `mutant_test_gaps` | Quality | Production files with mutable sites and zero unit tests before mutation runs |
| `spec_traceability` | Specs | Requirement-to-code and test links across configured Markdown spec directories |

### Configure Without OpenSpec or Hardcoded Rules

Add an optional `[analysis]` section to `pkg.toml` to tune thresholds, sinks, or spec directories:

```toml
[analysis]
spec_dirs = ["specs", "docs/requirements"]
disabled_strategies = []
fail_on_severity = "High"
critical_c11_sinks = ["system", "popen", "dlopen"]
```

- Projects without spec folders emit zero false positives.
- Adding new `STRIDE` controls to `stride_controls.toml` works automatically after `prpl graph index`.
- Rust extensions implement `AnalysisStrategy` and register it with `AnalysisRegistry::with_builtins()`.

## 9. Rolling Migrations, `.prplg` Snapshots, and Cached Crate Tests

PRPL keeps local hypergraphs forward-compatible and fast across releases.

### Rolling Schema Migrations (`prpl graph migrate`)

`SqliteHyperGraph::open` runs idempotent rolling migrations in place on every open database.
Migrations preserve cached unit-test and mutation receipts across schema upgrades.
A cold-start database reaches the exact same schema as an upgraded database.
Opening a database with a newer unsupported schema version fails closed without mutating data.

```bash
prpl graph migrate --json
```

### Compact Portable Snapshots (`.prplg`)

Export the local SQLite hypergraph into a compact, deterministic `.prplg` archive.
Each archive stores a fixed header, Gzip-compressed graph payload, and SHA-256 digest.
`prpl graph import` verifies the magic header and checksum before modifying the target database.
Importing an older snapshot automatically migrates it to the current schema version.

```bash
prpl graph export graph.prplg --json
prpl graph inspect-snapshot graph.prplg --json
prpl graph import graph.prplg --json
```

### Closure-Cached Crate Unit Tests (`prpl graph test-crates`)

`prpl graph test-crates` shifts unit testing left by caching per-crate pass receipts in the hypergraph.
Each receipt binds a crate's transitive source closure digest to the active compiler digest.
Unchanged crates return cached pass results in zero milliseconds.
Any transitive source or dependency edit invalidates the cache and reruns that crate.
Omit `--crate` to test all crates changed since the release base revision.

```bash
prpl graph test-crates --json
prpl graph test-crates --crate prpl-query --nextest --json
```
