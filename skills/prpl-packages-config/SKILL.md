---
name: prpl-packages-config
description: Manage pkg.toml manifests, capabilities, workspaces, prpl.lock, export visibility, and release commands.
---

# PRPL Packages, Config, and Workspaces

Every package starts with `pkg.toml`. Check it before editing code or adding dependencies.

## Manifest Sections (`pkg.toml`)

- `[package]`: `name`, `version`, `level` (`1` Script, `2` App, `3` System), `license`.
- `[capabilities]`: least-privilege `fs`, `net`, `exec`, `env`, `ffi`, `gpu`, `stage`.
- `[dependencies]` / `[workspace]`: path, Git, or registry deps and multi-package `members`.
- `[ui]`, `[spell]`, `[ntp]`, `[compliance]`, `[auth.<name>]`: design assets, offline spell dict, NTP drift, and env-var-only secrets (`E035`).

## Visibility and Package Commands

- Top-level `let` bindings are file-private; use `export fn` / `export type` for public APIs (Level 2+).
- `prpl lock [--check|--frozen|--offline]` syncs `prpl.lock` (`source_sha256`).
- `prpl version --explain`, `prpl publish --registry <dir>`, `prpl config --json`, `prpl audit --sbom`, `prpl quality --gate --format sarif`, `prpl update --verify <manifest.json>`, `prpl mcp --root <dir>`.

```prpl
export type Money = { cents: int }

let tax_bps = 500

export fn with_tax(m: Money): int {
    return m.cents + div(m.cents * tax_bps, 10000)
}

assert(with_tax({ cents: 2000 }) == 2100, `export uses private let`)
```
