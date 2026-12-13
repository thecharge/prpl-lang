## ADDED Requirements

### Requirement: Embedded zero-dependency SQLite driver in `std/db`
The `std/db` module SHALL replace synthetic `[{ id: 1 }]` stubs (`Gap 09`) with `db.open(dsn)`, `db.query(conn, sql)`, `db.query_with(conn, sql, params)`, `db.exec(conn, sql, params?)`, `db.begin(conn)`, `db.commit(conn)`, `db.rollback(conn)`, and `db.close(conn)` backed by real embedded SQLite (`sqlite://:memory:` and `sqlite:///path/to/file.db`) in both `prpl-vm` and native C11 binaries. Exported `DbError` SHALL compile cleanly in native C11 (`Gap 26`).

The API contract SHALL require `[capabilities] db = true` (explicitly separating database permission from `fs:write` / `net`) and pin deterministic row shapes, nullability, 64-bit integer width, decimal/float representation, binary blobs, duplicate column handling, transaction failure recovery, and `defer db.close(conn)` cleanup after early exits (`Gap 09`).

#### Scenario: Parameterized SQLite CRUD, rollback, persistence, and reopen (`B16a`)
- **WHEN** a PRPL program with `[capabilities] db = true` opens a file-backed SQLite database, inserts 1,000+ rows with Unicode, nulls, and bound parameters via `db.exec`, rolls back half a batch, exits, and reopens via both PRPL and an independent SQLite client
- **THEN** both `prpl run --vm` and native C11 return identical typed record lists matching the independent SQLite dump, uncommitted rows are absent, file handles are released via `defer db.close`, and ASan/LSan report zero leaks.

#### Scenario: Compile-time SQL injection taint gate enforced with `E016` (`Gap 09`, `B16a`)
- **WHEN** a program passes untrusted interpolated user input directly into `db.query(conn, "SELECT * FROM users WHERE name = '" + input + "'")` (directly or through a wrapper) instead of `db.query_with`
- **THEN** `prpl check` MUST reject compilation with **`E016`** (never colliding with coverage code `E040`) before any database effect runs.

### Requirement: Mandatory live PostgreSQL v3 wire-protocol driver in `std/db`
The `std/db` module SHALL support `postgres://` connections (credentials supplied via `env("DATABASE_URL")`, never hardcoded per `E035`/`E050`) using PostgreSQL v3 parameterized extended query protocol (`Parse`/`Bind`/`Execute` over TCP + optional TLS `SSLRequest`) so parameter values are never interpolated into SQL text. Live PostgreSQL verification SHALL be mandatory for beta sign-off (`Gap 09`).

#### Scenario: Live PostgreSQL extended queries, TLS, concurrency, and disconnect recovery (`B16b`)
- **WHEN** an `@integration` test opens `db.open(env("PRPL_TEST_POSTGRES_URL"))` against a live PostgreSQL server and runs parameterized queries, two concurrent readers, a canceled statement, and a mid-session disconnect followed by reconnect
- **THEN** both VM and native C11 return exact reference rows (`[{ total: 42 }]`) and transaction visibility, connection loss surfaces `DbError` instead of fabricating rows, and reconnection verifies the last committed transaction cleanly.
