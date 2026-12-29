# `std/graph`

In-memory directed dependency graph with neighbor queries, transitive impact, and packing.

## When to use

Use `std/graph` for task DAGs, build dependency graphs, and impact analysis.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `None` | Yes | Yes | Yes | Yes | - | Yes |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `new` | `graph.new(): record` | Create an empty hypergraph `{ nodes: [], edges: [] }`. |
| `add_node` | `graph.add_node(g: record, key: text): record` | Return an updated hypergraph with deduplicated node `key`. |
| `add_edge` | `graph.add_edge(g: record, nodes: text[], weight: int): record` | Add an ordered hyperedge over node keys, interning any new nodes. |
| `neighbors` | `graph.neighbors(g: record, node: text): text[]` | Return sorted unique neighbor node keys incident via any hyperedge. |
| `affected` | `graph.affected(g: record, seeds: text[]): text[]` | Return sorted transitive reachability closure from `seeds`. |
| `pack` | `graph.pack(g: record): record` | Return dual-orientation CSR view `{ node_count, edge_count, incidence_count, node_offsets, edge_offsets }`. |
| `len` | `graph.len(g: record): int` | Return the number of nodes in `g`. |

## Errors, faults, and complexity

- **Errors and faults:** Missing nodes return empty neighbor lists.
- **Complexity:** Adding nodes or edges is `O(1)`. Impact traversal is `O(V + E)`.

## Runnable example

```prpl
use `std/graph`
let g0 = graph.add_node(graph.add_node(graph.new(), `a`), `b`)
let g1 = graph.add_edge(g0, [`a`, `b`], 1)
let hit = graph.affected(g1, [`a`])
assert(graph.len(g1) == 2 && hit.len >= 1, `graph tracks nodes and impact`)
print(graph.len(g1))
```

Back to [Standard Library Index](index.md).
