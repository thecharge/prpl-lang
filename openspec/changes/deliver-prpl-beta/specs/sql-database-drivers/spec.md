## ADDED Requirements

### Requirement: Embedded zero-dependency SQLite driver in `std/db`
The `std/db` module SHALL provide `db.open(dsn)`, `db.query(conn, sql)`, `db.query_with(conn, sql, params)`, `db.exec(conn, sql, params?)`, `db.begin(conn)`, `db.commit(conn)`, `db.rollback(conn)`, and `db.close(conn)` backed by real embedded SQLite (`sqlite://:memory:` and `sqlite:///path/to/file.db`) in both `prpl-vm` and native C11 binaries.

#### Scenario: Parameterized SQLite CRUD and transaction rollback parity
- **WHEN** a PRPL program with `[capabilities] db = true` opens `sqlite://:memory:`, creates a table, inserts rows with `db.exec(conn, "INSERT INTO items VALUES (?, ?)", [1, "alpha"])`, rolls back an uncommitted transaction, and queries with `db.query_with`
- **THEN** both `prpl run --vm` and compiled native C11 return identical typed record lists with committed rows only and zero memory leaks under ASan/LSan.

#### Scenario: Compile-time SQL injection taint gate remains enforced
- **WHEN** a program passes untrusted interpolated user input directly into `db.query(conn, "SELECT * FROM users WHERE name = '" + input + "'")` instead of `db.query_with`
- **THEN** `prpl check` MUST reject compilation with `E040` before execution.

### Requirement: Live PostgreSQL wire-protocol driver in `std/db`
The `std/db` module SHALL support `postgres://user:pass@host:port/dbname` (credentials supplied via `env("DATABASE_URL")`, never hardcoded per `E035`/`E050`) using PostgreSQL v3 parameterized extended query protocol (`Parse`/`Bind`/`Execute`) so parameter values are never interpolated into SQL text.

#### Scenario: Parameterized PostgreSQL query against local Postgres instance
- **WHEN** an `@integration` test opens `db.open(env("PRPL_TEST_POSTGRES_URL"))` and executes `db.query_with(conn, "SELECT $1::int + $2::int AS total", [19, 23])`
- **THEN** both VM and native C11 binaries return `[{ total: 42 }]` and cleanly close the connection via `defer db.close(conn)`.
