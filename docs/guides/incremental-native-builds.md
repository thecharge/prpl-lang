# Rebuild a native workspace

Open the payments workspace in `examples/21_payments_workspace`.
Create the lockfile and compile the application.

```sh
prpl lock --offline .
prpl build --frozen --offline app/main.prpl -o payment
./payment
```

You can also build from the application directory.

```sh
cd app
prpl build --frozen --offline main.prpl -o ../payment
cd ..
```

Both commands use the workspace lockfile.
The second build reuses all six objects.

Change the starting score from 5 to 6 in `risk/lib.prpl`.
Refresh the lockfile after editing the dependency.

```sh
prpl lock --offline .
prpl build --frozen --offline --otel file --otel-out build.jsonl app/main.prpl -o payment
./payment
```

The settlement now reports `score=66`.
Read `app/build.jsonl` to see which functions changed.

| Function | Build result |
| --- | --- |
| `__m1__risk_score` | Compiled |
| `__m2__net_settlement` | Reused |

## Profile builds with the SQLite hypergraph

Pass `--profile-graph` to `prpl check`, `prpl build`, or `prpl test`.
The compiler writes timed `UUIDv7` hyperedges to `$XDG_CACHE_HOME/prpl/hypergraph.sqlite`.
Pass `--profile-graph=/path/to/file.sqlite` to select a custom database path.

```sh
prpl check --profile-graph app/main.prpl
prpl build --profile-graph app/main.prpl -o payment
prpl test --vm --profile-graph app/main.prpl
```

The database uses three tables: `nodes(id, key)`, `edges(id, samples, total_ns)`, and `incidence(edge_id, node_id, position)`.
Every cached object binds to `sha256(current_exe())`, so a new compiler binary forces a clean rebuild.
Set `PRPL_NO_CACHE=1` to bypass all cache reads and default hypergraph writes.
If a database file is corrupted, the compiler deletes it and rebuilds a clean schema automatically.

Open the profile database in SQLite and group recorded samples by compiler pass.

```sql
SELECT CAST(n.key AS TEXT) AS pass, SUM(e.samples) AS samples, SUM(e.total_ns) AS total_ns
FROM nodes n
JOIN incidence i ON i.node_id = n.id
JOIN edges e ON e.id = i.edge_id
WHERE CAST(n.key AS TEXT) LIKE 'pass:%'
GROUP BY n.key
ORDER BY total_ns DESC;
```

## Inspect source dependencies

The browser explorer below indexes one source file locally. Its relations describe code structure and carry no timing data.

From a PRPL repository checkout, run `target/bin/prpl-task graph-index` to index the workspace.
Read `target/delivery/unified-hypergraph-report.md` or query `target/qualification/prpl-hypergraph.sqlite`.
Run `python3 scripts/hypergraph_db.py affected crate:prpl-query` to trace related work.
Use these links to choose tests. Run those tests separately to verify behavior.
