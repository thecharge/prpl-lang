## ADDED Requirements

### Requirement: Multi-provider incremental HTTPS streaming and tool calling
`examples/titan_cli/` SHALL support incremental SSE streaming, thinking/reasoning blocks, and structured tool calling over both plain HTTP and HTTPS (`std/http` incremental TLS streaming) across OpenAI Chat/Responses, Anthropic Messages, Google Gemini, and local OpenAI-compatible servers (e.g., Ollama), with exponential backoff on `429`/`5xx`, cancellable requests, and zero secret leakage in logs or session files.

#### Scenario: Incremental HTTPS streaming renders tokens before response completion
- **WHEN** `titan` sends a prompt to an `https://` provider endpoint streaming SSE chunks
- **THEN** assistant text deltas and tool-call argument chunks appear in the UI incrementally as frames arrive, and `Esc` cancels the in-flight HTTPS stream cleanly without leaking `TITAN_KEY`

### Requirement: Context-window telemetry, cost metering, and `/compact`
`titan` SHALL track prompt, completion, and cached token usage per turn and per session, display context-window utilization and estimated USD cost in the status bar, and provide `/compact` (plus automatic threshold compaction) to summarize older conversation turns without losing active file state or tool-call invariants.

#### Scenario: Approaching context limit triggers safe compaction
- **WHEN** a session reaches the configured context-window threshold or the user invokes `/compact`
- **THEN** older turns are summarized into a structured compaction block while preserving recent turns, active files, and valid tool-call pairing, reducing token count below the target watermark

### Requirement: Granular permission modes, root jail, and shell-safe execution
`titan` SHALL enforce configurable permission modes (`plan`, `ask`, `auto-edit`, `yolo`) with per-command allowlists/denylists, confine all file read/write/edit/search tools inside the canonical workspace root (rejecting symlink escapes and `..` traversal), parse `run` arguments with proper shell-quoting semantics (no naive space splitting), and guard `read_file`/`read_page` against binary dumps, oversized outputs, and SSRF.

#### Scenario: Path traversal and unapproved commands fail closed
- **WHEN** a model issues a `write_file` targeting `../outside.txt` or a `run` command outside the active allowlist in `ask` mode
- **THEN** the path escape is rejected immediately without modifying the filesystem and the unapproved command blocks until explicit user approval or denial

### Requirement: Content-addressed checkpoints and deterministic `/undo` rollback
Before mutating any workspace file via `write_file` or `change`, `titan` SHALL record an atomic content-addressed pre-edit snapshot under `.titan/checkpoints/` indexed by turn ID, enabling `/undo` and `/rewind <turn>` to restore exact prior file contents and remove newly created files cleanly.

#### Scenario: Rewinding a turn restores prior workspace state bit-for-bit
- **WHEN** an agent edits an existing file and creates a new file in turn `N`, and the user runs `/undo`
- **THEN** the edited file is restored to its exact pre-turn SHA-256 digest and the newly created file is removed

### Requirement: Live unified diffs, collapsible tool cards, and Design System TUI polish
`titan` SHALL render live unified diffs for file edits, collapsible tool output cards, markdown code blocks, and `@file`/`@symbol` completion using shared PRPL Design System DTCG tokens (`assets/ui/`), with zero `W003` loop-allocation warnings, bounded per-frame arena memory, bracketed paste (`?2004h`), and cross-platform terminal/resize handling.

#### Scenario: File edit renders unified diff with zero arena leak
- **WHEN** `change` modifies a workspace file during an interactive session
- **THEN** the Diff/Files drawer displays a syntax-colored unified diff with hunk headers and line numbers while each frame stays within its `mem.limit` budget and `prpl check examples/titan_cli/` reports zero errors and zero `W003` warnings

### Requirement: Crash-safe persistent sessions, multi-thread sidebar, and subagent orchestration
`titan` SHALL persist sessions atomically (temp-file + rename / WAL-backed `.titan/sessions/`) without wiping history on startup, support `/new`, `/sessions`, `/resume <id>`, `/fork`, and T3-Code-style multi-thread switching (including isolated git worktrees), and allow bounded parallel subagent execution (`for ... cap N`) with aggregated progress and results.

#### Scenario: Restarting Titan resumes prior session history intact
- **WHEN** a user exits `titan` mid-project and relaunches with `--resume`
- **THEN** the full message history, modified-file list, token counters, and checkpoint index reload intact with zero corrupted JSON or truncated writes

### Requirement: Titan independent falsifier/verifier loop with receipts
`titan` SHALL support an optional/configurable independent verifier phase (`/verify` or post-edit gate) that runs deterministic checks (`prpl check`, `prpl test`, `prpl prove`, `prpl graph gates`, or configured project verification commands) in a clean step, surfaces failures back to the agent loop, and emits a SHA-256-authenticated verification receipt under `.titan/receipts/` before marking a task complete.

#### Scenario: Failing verifier check blocks completion and emits failure receipt
- **WHEN** the agent finishes editing code and `/verify` runs a failing test suite
- **THEN** `titan` records a failing verification receipt with command exit code and output SHA-256, feeds the diagnostic back into the turn loop, and refuses to mark the run verified until checks pass

### Requirement: Native PRPL hypergraph, `prpl mcp`, and LSP context integration
`titan` SHALL integrate directly with `prpl mcp --root <dir>` (and `prpl check`/`prpl test`/`prpl prove`/`prpl graph`/`prpl lsp`) so the agent can query compiler diagnostics, hypergraph impact/debt, SMT proofs, and symbol definitions as first-class tools without shelling out ad hoc.

#### Scenario: Agent queries hypergraph impact via integrated PRPL MCP tool
- **WHEN** the model calls the integrated `prpl_graph_triage` or `prpl_check` tool inside a PRPL workspace
- **THEN** `titan` routes the call over JSON-RPC stdio to `prpl mcp --root <workspace>` and returns structured diagnostics or affected targets within the configured timeout and payload cap

### Requirement: Headless CI JSON/NDJSON mode, extensibility, and deterministic E2E tests
`titan` SHALL provide a non-interactive headless mode (`titan -p <prompt> --output-format json|stream-json --max-turns N --max-budget-usd X --mode <mode>`) that never touches `/dev/tty`, load hierarchical `AGENTS.md`/`TITAN.md` instructions, `agentskills.io` `SKILL.md` skills, `titan.toml` config, slash commands, and `PreToolUse`/`PostToolUse`/`Stop` hooks, and ship a passing deterministic PRPL E2E test suite (`prpl test examples/titan_cli/`) using `recording/tape/` fixtures.

#### Scenario: Headless CI run executes deterministically against recorded tape
- **WHEN** `titan -p "fix bug" --output-format stream-json --mode auto-edit` runs against `recording/tape/` without a TTY
- **THEN** it streams valid NDJSON events to stdout, applies and verifies edits, writes a final summary JSON object with token/cost/receipt metadata, and exits `0`

### Requirement: Multi-language LSP registry and verifier-integrated diagnostics
`titan` SHALL support a declarative `[lsp.<lang>]` registry in `titan.toml` (and layered settings) with built-in auto-detection of project root markers and file extensions for `prpl lsp`, `rust-analyzer`, `typescript-language-server`, `pyright`, `gopls`, `clangd`, `zls`, `ocamllsp`, and user-defined servers. `titan` SHALL manage lazy JSON-RPC stdio LSP lifecycles confined to the canonical workspace root with crash backoff and clean shutdown, expose unified agent tools (`lsp_diagnostics`, `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_symbols`, `lsp_code_actions`), and feed live post-edit LSP error diagnostics directly into Titan's verifier/falsifier loop.

#### Scenario: Auto-detected language server serves unified LSP tools
- **WHEN** `titan` opens a workspace containing a language root marker (such as `pkg.toml`, `Cargo.toml`, `tsconfig.json`, or `pyproject.toml`) and the model calls `lsp_definition`, `lsp_references`, `lsp_hover`, `lsp_symbols`, `lsp_code_actions`, or `lsp_diagnostics`
- **THEN** `titan` lazily starts the matching `[lsp.<lang>]` server over stdio JSON-RPC inside the workspace root jail and returns structured, payload-bounded results without requiring manual per-repo wiring

#### Scenario: Live LSP error diagnostics fail the verifier loop
- **WHEN** an agent edit introduces a type or syntax error reported by an active `[lsp.<lang>]` server and `/verify` or the post-edit gate runs
- **THEN** `titan` ingests the live `lsp_diagnostics` errors into the verifier/falsifier phase, records them in the verification receipt, and feeds them back into the agent loop instead of marking the task verified

### Requirement: PRPL-native and stdio JSON-RPC plugin and hook runtime
`titan` SHALL support a declarative `plugin.toml` manifest for registering custom tools, slash commands, `[lsp.<lang>]` entries, lifecycle hooks (`PreToolUse`, `PostToolUse`, `OnDiagnostic`, `Stop`), `agentskills.io` skills, and DTCG themes without embedding a secondary scripting VM such as Lua. Plugins and hooks SHALL execute either as **PRPL-native** modules (`prpl run` or compiled native / `prpl-backend-wasm-lite` artifacts bounded by `mem.limit` and `pkg.toml` capabilities) or via a **language-agnostic stdio JSON-RPC / subprocess protocol** (allowing Lua, Python, Rust, Go, or shell extensions externally). Every plugin and hook SHALL enforce explicit capability grants (`fs`, `exec`, `env`, `net`, `lsp`), timeout and payload caps, workspace-trust gating for project-local extensions, and `--safe-mode` / `--disable-plugins` kill-switches.

#### Scenario: Trusted PRPL-native or stdio JSON-RPC plugin registers and runs a custom tool
- **WHEN** a user loads a trusted plugin declaring a custom tool in `plugin.toml` backed by either a PRPL-native module or an external stdio JSON-RPC executable with explicit capability grants
- **THEN** `titan` exposes the tool in the agent's tool catalog, executes calls within the configured capability, `mem.limit`, timeout, and payload bounds, and returns structured tool output

#### Scenario: Untrusted workspace plugins or `--safe-mode` fail closed
- **WHEN** `titan` opens an untrusted workspace containing project-local `plugin.toml` or hook definitions, or is launched with `--safe-mode` or `--disable-plugins`
- **THEN** `titan` refuses to load or execute project-local plugins and hooks, surfaces their disabled/untrusted state clearly, and continues safely with built-in tools only

### Requirement: Layered settings with schema validation and `/config` inspection
`titan` SHALL load and merge settings in deterministic precedence order: built-in defaults `<` `~/.config/titan/settings.toml` `<` `.titan/settings.toml` `<` `.titan/settings.local.toml` `<` environment variables `<` CLI flags. `titan` SHALL validate merged settings against a strict schema at startup (failing closed on unknown keys, invalid types, or out-of-range budgets/timeouts with exact file path and key diagnostics), redact secrets in all views/logs, and provide `/config` to display effective settings, per-key layer provenance, active `[lsp.<lang>]` servers, loaded plugins/hooks, and workspace trust status.

#### Scenario: Layered overrides merge deterministically and `/config` reports provenance
- **WHEN** a setting is defined in `~/.config/titan/settings.toml`, overridden in `.titan/settings.toml` and `.titan/settings.local.toml`, and further overridden by a CLI flag
- **THEN** the highest-precedence value takes effect, `/config` displays the effective value alongside its winning source layer with secrets redacted, and any malformed key or type in any layer fails closed with the offending file path and key name
