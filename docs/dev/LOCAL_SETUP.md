# Local Development Setup

This guide prepares a clean local environment for PRPL compiler and runtime work.
All quality gates run locally without cloud GitHub Actions.

## 1. Required Local Tools

Install these MIT or permissive tools on your machine:

1. Rust toolchain (`rustc`, `cargo`, `rustfmt`, `clippy`).
2. `zig` (`zig cc`) for deterministic MIT C11 native and cross builds.
3. `clang-format` for C11 runtime formatting.
4. `vale` for ASD-STE100 and ISO 24495-1 plain-English checks.
5. `gitleaks` for staged secret scanning.
6. `cargo-deny`, `cargo-nextest`, and `cargo-mutants` for license, test, and mutation gates.
7. Python 3.11 or later for prose and P0 oracle parity scripts.
8. Install Rust LLVM counters with `rustup component add llvm-tools-preview`.
9. Run `npm ci` in `web/` for the IDE tests and StrykerJS.
10. Prepare Linux, Go, Zig, rootless Podman and cgroup v2 as described in `benchmarks/http_ping/REVIEW.md`.
11. Fetch release tags and keep the previous Linux archive under `dist/<tag>/` for offline comparisons.
12. Install GCC, `clang-format` and `git clang-format` for the C11 gates.

## 2. First-Time Setup

Run these commands from the repository root:

```bash
./scripts/install_hooks.sh
./scripts/clean.sh --verify
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
```

## 3. Preview Docs and the Web IDE Locally

1. Run `./scripts/dev_pages.sh` to preview the GitHub Pages docs and WASM web IDE locally.
2. Set `PRPL_PAGES_PORT`, `PRPL_IDE_PORT`, or copy `.env.example` to `.env` to pick custom ports.
3. Pass `--port 8090` if port `8080` is busy, or let the script pick the next free port automatically.
4. Run `./scripts/dev_ide.sh` to start the hardened Docker Compose web IDE locally.
5. Run `./scripts/clean.sh` to remove transient caches and temporary files at any time.
