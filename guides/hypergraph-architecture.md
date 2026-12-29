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

let g = graph.new()
let n1 = graph.add_node(g, `parse`)
let n2 = graph.add_node(g, `check`)
let _ = graph.add_edge(g, [n1, n2], 1)
let csr = graph.pack(g)
let hit = graph.affected(csr, [n1])
```

- Works identically on the Tier-0 VM, native C11, and LLVM.
- Runs inside `mem.limit` arenas with flat memory usage.
- Programs that do not import `std/graph` link **zero** graph runtime code (`StdRuntimeFeatures::GRAPH`).
- See the complete runnable example in `examples/hypergraph_flow/`.
