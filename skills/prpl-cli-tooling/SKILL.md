---
name: prpl-cli-tooling
description: Interactive PRPL CLI tools for REPL, LSP, DAP, learn, OTLP, AST, shake, doc, and help.
---

# PRPL CLI Tooling and Editor Integration

PRPL ships a single self-contained CLI binary with interactive, editor, profiling, and documentation subcommands.

## Interactive and Editor Commands

- `prpl repl` — interactive stateful PRPL REPL.
- `prpl lsp` — stdio JSON-RPC Language Server (VS Code, Neovim, and editors).
- `prpl dap` — stdio Debug Adapter Protocol debugger.
- `prpl learn [topic]` — interactive quick lessons with verified snippets.

## Inspection, Telemetry, and Docs

- `prpl ast --json <file.prpl>` — inspect AST structure and compliance metrics.
- `prpl shake <file.prpl>` — report reachable and pruned symbols.
- `prpl otlp <port>` — forward JSON trace lines from stdin to an OTLP HTTP receiver.
- `prpl doc [--readme] [--check] [file]` — regenerate or drift-check E2E-verified docs.
- `prpl about`, `prpl completions <bash|zsh|fish|powershell>`, `prpl help [--man]`.

```bash
prpl about
```

```bash
prpl shake examples/01_hello.prpl
```
