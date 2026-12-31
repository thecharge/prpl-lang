---
name: prpl-sqlite-hypergraph
description: Enforce SQLite hypergraph standards for QueryFactory SQL, materialized CTEs, prefix bounds, and query plans.
---

## Trigger

Load before editing `crates/prpl-query/**` or any SQLite schema, query, gate, vector, cache, or CSR code.

## SQLite And Hypergraph Rules

1. Keep SQL templates inside `QueryFactory` and execute them with `conn.prepare_cached(...)`.
2. Never use `CAST(... AS TEXT) LIKE` on BLOB keys.
3. Use `QueryFactory::prefix_bounds(prefix)` for `O(log N)` BLOB B-tree range seeks.
4. Mark every `WITH RECURSIVE` CTE with `AS MATERIALIZED` and bound traversal depth.
5. Use keyset pagination (`WHERE oid > ? ORDER BY oid ASC LIMIT ?`) with zero `OFFSET`.
6. Never load unbounded `edges`, `incidence`, or `node_vectors` scans into memory.
7. Never join `edges` unless the query selects a column from `edges`.
8. Prefer `PackedCsrGraph` for in-memory reachability and sync deltas incrementally.
9. Wrap multi-edge writes in `BEGIN IMMEDIATE ... COMMIT` transactions.
10. Route migrations and snapshots through `MigrationBackend` and `GraphSnapshotBackend` traits.

## Verification Commands

```sh
sqlite3 "file:target/qualification/prpl-hypergraph.sqlite?mode=ro" \
  "EXPLAIN QUERY PLAN <your_query>;"
target/debug/prpl graph gates --strict
target/debug/prpl graph status
```

Reject hot-path plans with `SCAN incidence`, `SCAN nodes`, or `USE TEMP B-TREE FOR ORDER BY`.
