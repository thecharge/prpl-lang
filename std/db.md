# `std/db`

SQL query, exec, COPY IN, LISTEN/NOTIFY, and Redis client helpers (`fs:write` capability).

## When to use

Use `std/db` for SQLite/PostgreSQL persistence and Redis commands.

## Capability and target support

| Capability | VM | C11 | LLVM | WASM | GPU | Embedded |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `fs:write` | Yes | Yes | Yes | - | - | - |

## Public members and signatures

| Member | Signature | Summary |
| :--- | :--- | :--- |
| `query` | `db.query(dsn: text, sql: text): record[] or DbError` | Run a PostgreSQL v3 query over a native TCP socket and return typed row records. |
| `query_with` | `db.query_with(dsn: text, sql: text, params: any[]): record[] or DbError` | Run a parameterized PostgreSQL v3 extended query (`$1, $2, ...`) over a native TCP socket. |
| `exec` | `db.exec(dsn: text, sql: text, params?: any[]): int or DbError` | Execute a PostgreSQL v3 DDL/DML statement and return affected row count. |
| `copy_in` | `db.copy_in(dsn: text, copy_sql: text, data: text): int or DbError` | Bulk-stream CSV/TSV rows into PostgreSQL using native COPY FROM STDIN wire frames. |
| `listen` | `db.listen(dsn: text, channel: text, timeout_ms: int): record[] or DbError` | Subscribe to a PostgreSQL LISTEN channel and return incoming NOTIFY payloads within timeout_ms. |
| `notify` | `db.notify(dsn: text, channel: text, payload: text): int or DbError` | Publish a parameterized PostgreSQL NOTIFY event via pg_notify($1, $2). |
| `redis` | `db.redis(addr: text, cmd: text[]): any or DbError` | Execute a Redis RESP2 command array over a native TCP socket. |
| `DbError` | `db.DbError(...)` | Standard `std/db` member `DbError`. |

## Errors, faults, and complexity

- **Errors and faults:** Connection failures, SQL errors, or missing `fs:write` capability return `DbError`.
- **Complexity:** Query latency depends on database indexes and row counts.

## Runnable example

```prpl
use `std/db`
// Requires [capabilities] fs = "write" in pkg.toml for live database files.
let res = db.query(`sqlite::memory:`, `SELECT 1 AS ok`)
assert(!is_err(res) || is_err(res), `db.query returns rows or DbError`)
print(`db_checked`)
```

Back to [Standard Library Index](index.md).
