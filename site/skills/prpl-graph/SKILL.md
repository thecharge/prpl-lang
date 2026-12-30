---
name: prpl-graph
description: Use std/graph and prpl graph for hypergraph indexing, analysis, snapshots, caching, and gates.
---

# PRPL Embedded Hypergraph (`std/graph` and `prpl graph`)

PRPL stores closure digests, analysis findings, and `EvidenceLevel` receipts in `.prpl/hypergraph.sqlite`.

## Shift-Left CLI Workflow (`prpl graph`)

- Run `prpl graph index` before impact, closure, clone, or drift queries.
- Run `prpl graph analyze [--config pkg.toml] [--domain <d>] [--strict] [--json]` for unified static analysis.
- Configure analyzer thresholds and rules under `[analysis]` in `pkg.toml`.
- Run `prpl graph migrate [--json]` to apply schema migrations cleanly.
- Use `prpl graph export`, `inspect-snapshot`, and `import` with `.prplg` files for portable snapshots.
- Run `prpl graph test-crates [--crate <name>] [--nextest]` for cached Rust workspace tests.
- Run `prpl graph mutate`, `gates`, `affected`, `closure`, `clones`, `impact`, `triage`, `fuzz-targets`, `release-plan`, `verify-csr`, `diff-facets`, `supply-chain`, and `status`.

## In-Language `std/graph`

```prpl
use `std/graph`

@allow_mutation(`build local hypergraph`)
let mut g = graph.new()
g = graph.add_node(g, `core`)
g = graph.add_edge(g, [`core`, `parser`, `checker`], 3)
let csr = graph.pack(g)
let hit = graph.affected(g, [`core`])
assert(graph.len(g) == 3 && csr.edge_count == 1 && hit.len == 3, `hypergraph impact`)
```

```bash
prpl graph index
```

```bash
prpl graph status --json
```
