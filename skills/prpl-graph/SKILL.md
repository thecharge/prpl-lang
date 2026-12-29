---
name: prpl-graph
description: Use std/graph and prpl graph for hypergraph indexing, impact analysis, receipts, and gates.
---

# PRPL Embedded Hypergraph (`std/graph` and `prpl graph`)

PRPL includes an embedded SQLite hypergraph (`.prpl/graph.db`) for closure digests, impact analysis, and tamper-evident `EvidenceLevel` receipts.

## CLI Subcommands (`prpl graph`)

- `index`, `gates`, `affected`, `closure`, `clones`, `impact`, `triage`, `fuzz-targets`, `mutate`, `release-plan`, `verify-csr`, `diff-facets`, `supply-chain`, `status`.
- ALWAYS run `prpl graph index` before impact, closure, or drift queries.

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
