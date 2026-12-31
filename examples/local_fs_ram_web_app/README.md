# Local FS + RAM + Web API Full-Stack App

This example connects local disk storage, an in-memory RAM cache, and an HTTP Web API.

## Architecture

- **`store.prpl`:** Uses `std/fs` for atomic write-then-rename JSON snapshots and `std/ram` for aligned slab budgeting.
- **`api.prpl`:** Uses `std/http` to serve `/health`, `/items`, and `/sync` plus a guarded `http.fetch` client.
- **`main.prpl`:** Runs an end-to-end local demo or binds a live HTTP/1.1 server.
- **`app_test.prpl`:** Verifies RAM cache hits, atomic FS reload, SHA-256 integrity, router status codes, and client recovery.

## Run and verify

```bash
prpl fmt --check examples/local_fs_ram_web_app/
prpl check examples/local_fs_ram_web_app/main.prpl
prpl test examples/local_fs_ram_web_app/
prpl run examples/local_fs_ram_web_app/main.prpl -- --demo
```

## Live server mode

```bash
prpl run examples/local_fs_ram_web_app/main.prpl -- --serve 127.0.0.1:18082
```
