# PRPL web IDE

The IDE runs the real PRPL VM in a container. Nothing in the VM was changed for it.

## Start it

```text
docker compose up --build
```

Then open `http://localhost:8080`. Set `PRPL_IDE_PORT` to use another port.

## What you get

| Feature | How it works |
|---|---|
| Highlighting | A Monaco grammar for PRPL: keywords, types, units, decorators, `///` doc text, and text interpolation |
| Errors while you type | The language server runs the real checker on the unsaved text. Warnings such as W001 and W003 show too. |
| Quick fixes | The patches from `prpl check` become one-click fixes |
| Completion | Keywords, built-ins, `std` packages and their functions, enum choices, names from every file of the package, and snippets |
| Hover and go to definition | The signature and `///` text of a function, across the files of a package |
| Outline and Problems | Every declaration of the file, and every error of the package |
| Commands | Every command of `prpl`, except `lsp`. They are Run, Test, Coverage, Update snapshots, Check, Fix, Fmt, Prove, Doc, Mutate, Shake, Sec, Profile, AST, and Lock. |
| Settings | Level, memory backend, test tier, CI mode, and the `cap` trace. Also inputs for `main(args)`, and a Level 3 stage to fail. |
| Files | Any file of the project, such as `cluster.toml`, `pkg.toml`, snapshots, `prpl.lock`, and telemetry output |
| Book | `Doc` builds the book from passing tests. The Book panel shows it, with links to each test. |
| Reference | The syntax page and `llms.txt` |
| Projects | `book`, `examples`, and `scratch` to start with. New projects come from a template. |

Keys: Ctrl+S saves. Ctrl+Enter runs.

## How it is built

```mermaid
graph LR
    B["browser: Monaco editor"] -->|"HTTP /api"| I["ide service: static files and proxy"]
    B -->|"WebSocket /lsp"| I
    I --> V["vm service: HTTP API"]
    V -->|"one process per run"| P["prpl run, test, prove, ..."]
    V -->|"one process per editor"| L["prpl lsp"]
    V --> W[("workspaces volume")]
```

| Part | File |
|---|---|
| VM service: API, run sandbox, and the LSP bridge | `ide/vm-api/server.py` |
| Language server | `vm/prplvm/lsp.py`, started with `prpl lsp` |
| IDE service: static files and proxy | `ide/web/server.py` |
| Editor, LSP client, PRPL grammar | `ide/web/static/` |
| Images and stack | `docker/vm.Dockerfile`, `docker/ide.Dockerfile`, `compose.yaml` |

## Safety

- The VM container has no internet. Its network is internal to the stack.
- It runs as user 10001, with a read-only file system, no Linux capabilities, and no new privileges.
- Memory, CPU, and process counts have limits in `compose.yaml`.
- Each run has a time limit. A program that never ends is stopped, with exit code 124.
- Only the listed commands run. A path cannot leave its project.

## Tests

```text
ide/e2e/run.sh
```

It builds and starts the stack. Then it runs three groups of checks:

- the sandbox of the VM container: user, read-only files, and no internet,
- API and safety cases: paths, commands, project names, program inputs, and time limits,
- 22 browser steps in headless Chrome, from highlighting to memory limits, ring queues, Fix, Lock, Prove, and Doc.

Each browser step saves a screenshot in `ide/e2e/screenshots/`. The language server also has its own tests in `vm/tests/test_lsp.py`, and they write pages of the VM book.

## Without Docker Hub

Some networks block Docker Hub. `tools/local-base-images.sh` then builds stand-ins for `python:3.13-slim` and `node:22-slim` from the local Python and Node. With Docker Hub access, skip it.
