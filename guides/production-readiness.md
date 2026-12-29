# Production Readiness: Resilient, Idempotent, and Continuous Services

PRPL `v1.0.0-alpha.8.8` ships with verified production boundaries for streaming tools, HTTP services, and WebAssembly workers.

Every guarantee on this page maps directly to automated tests in the release pipeline.

---

## 1. Resilient Services

PRPL services isolate failures and bound memory, CPU, and socket resources before work enters a handler.

- **Colorless M:N async runtime (`S-EXE-3`):** Per-core `epoll_wait` reactors run fibers for `MayWait` handlers and native stacks for `Sync` handlers.
- **Non-blocking `epoll` HTTP I/O:** Slow headers, `sleep`, and outbound `http.get` suspend fibers instead of blocking worker threads.
- **Connection and memory caps:** Each worker bounds open connections, header bytes, body bytes, and per-request scratch memory.
- **Verified HTTP framing:** RFC 9112 request parsing and error handling pass `277/277` CBMC formal checks.
- **Automatic upstream failover:** The `gateway` suite detects dead upstreams under load and routes traffic to active backups.
- **Strict memory ceilings:** Streaming pipelines process `1.00 GiB` of JSON at `1.28 MiB` peak RSS without OOM kills.

---

## 2. Idempotent Operations

Retries and deployments are safe to repeat without duplicating side effects or corrupting state.

- **Compile-time retry safety (`E021`):** The built-in `@retry` requires `@idempotent`. A user decorator named `retry` overrides this policy.
- **Durable atomic file updates:** `write(path, text, "atomic")` writes a temporary file, calls `fsync`, renames atomically, and syncs the directory.
- **Idempotent release receipts:** `scripts/stage_cache.py` seals each verification stage with an HMAC-SHA256 digest of its exact inputs and compiler binary.
- **Automatic delta cache checks:** Adding, editing, or removing any input file changes the Merkle key and forces a fresh run.
- **Zero duplicate release work:** `.githooks/pre-push` verifies the sealed 11-stage rehearsal receipt instead of re-running identical gates twice.

---

## 3. Continuous Recovery

Services recover clean state after sudden process crashes, power loss, or network partitions.

- **Crash recovery under `SIGKILL`:** The `vector_db` journal recovers `511/511` acknowledged points with exact `Recall@10 = 1.0`.
- **Cold restore drills:** Snapshots reload `10,000` indexed points from disk into a fresh process with zero secret leakage.
- **Distributed cluster recovery:** Three-node Docker chaos tests inject real `SIGKILL`, network partitions, and slow links.
- **Epoch guards and resume:** The coordinator rejects stale worker epochs, and `prpl resume` finishes with bit-identical output (`total=140`).

---

## 4. Efficient Compiler and Tree-Shaking

Native builds strip unreachable user code and unused runtime helpers by default.

- **Default whole-program tree-shaking:** `prpl build` runs `shake_program` automatically unless `--no-tree-shake` is passed.
- **Linker dead-section garbage collection:** Linux native and musl builds enable `-ffunction-sections`, `-fdata-sections`, and `-Wl,--gc-sections`.
- **Conditional runtime output:** The code generator omits unused HTTP, regex, grep, and RPC runtime blocks from generated C11 units.
- **Parallel incremental units:** Independent functions compile in parallel and reuse content-addressed object caches (`4.9x` faster edited builds).

---

## 5. Production Boundaries

Use PRPL `v1.0.0-alpha.8.8` with confidence for:

- Memory-bounded CLI and ETL pipelines (`prpl-jq`, `prpl-grep`, `etl_1brc`).
- Internal HTTP microservices, CRUD APIs (`tasks_api`), and failover proxies (`gateway`) behind a TLS edge proxy.
- Sandboxed WASI (`wasm32-wasip2`) and freestanding browser (`wasm32-unknown-unknown`) compute modules.
- Formally verified pure business rules using `prove`, `@pure`, and physical units.

Place a dedicated TLS reverse proxy (Nginx, Caddy, Envoy, or Cloudflare) in front of public internet traffic.
