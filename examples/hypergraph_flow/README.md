# Hypergraph Flow (`std/graph`)

This example builds a typed hypergraph with `std/graph`.
It packs the graph into dual-orientation CSR offsets.
It then runs neighbor and transitive impact queries inside `mem.limit`.

## Run locally

```sh
prpl test examples/hypergraph_flow/main_test.prpl
prpl run --vm examples/hypergraph_flow/main.prpl
prpl run --backend c11 examples/hypergraph_flow/main.prpl
prpl run --backend llvm examples/hypergraph_flow/main.prpl
```

All three backends print the same summary line:
`nodes=7 edges=3 inc=8 nbrs=4 impact=5`.
