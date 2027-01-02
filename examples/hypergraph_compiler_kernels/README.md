# Hypergraph Compiler Kernels

This package implements the Annex H compiler benchmark kernels in PRPL.
It compares eager pipeline staging against fused loop reduction.
It also compares dense topological scans against CSR reachability traversal.

## Run Tests

```sh
prpl test examples/hypergraph_compiler_kernels/
```

## Included Kernels

- `stream_eager` and `stream_fused`: exact filter-map-sum parity with zero intermediate arrays in the fused form.
- `graph_scan` and `graph_csr`: exact reachability parity over 32-node directed components.
