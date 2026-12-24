#!/usr/bin/env bash
# Refresh Rust lockfile dependencies, audit advisories/licenses, and report
# latest upstream versions for pinned external CI toolchain binaries.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

CHECK_ONLY=0
if [[ "${1:-}" == "--check" ]]; then
    CHECK_ONLY=1
fi

echo "==> External CI toolchain version audit (docker/ci-toolchain.Dockerfile)"
python3 - <<'PY'
import json, pathlib, re, urllib.request

dockerfile = pathlib.Path("docker/ci-toolchain.Dockerfile").read_text(encoding="utf-8")
pinned = dict(re.findall(r"^ARG\s+([A-Z0-9_]+_VERSION)=([^\s]+)", dockerfile, re.M))
repos = {
    "Z3_VERSION": ("Z3Prover/z3", lambda t: t.removeprefix("z3-")),
    "CVC5_VERSION": ("cvc5/cvc5", lambda t: t.removeprefix("cvc5-")),
    "WASMTIME_VERSION": ("bytecodealliance/wasmtime", lambda t: t.removeprefix("v")),
    "MULL_VERSION": ("mull-project/mull", lambda t: t.removeprefix("v")),
    "MOLD_VERSION": ("rui314/mold", lambda t: t.removeprefix("v")),
}
for key, (repo, norm) in repos.items():
    cur = pinned.get(key, "unset")
    try:
        req = urllib.request.Request(
            f"https://api.github.com/repos/{repo}/releases/latest",
            headers={"User-Agent": "prpl-update-deps"},
        )
        with urllib.request.urlopen(req, timeout=8) as r:
            latest = norm(json.loads(r.read())["tag_name"])
    except Exception as exc:
        latest = f"unavailable ({exc})"
    status = "OK" if cur == latest else "UPDATE AVAILABLE"
    print(f"  {key:18s} pinned={cur:12s} latest={latest:16s} [{status}]")
PY

if [[ "$CHECK_ONLY" -eq 1 ]]; then
    echo "==> Auditing Cargo.lock advisories & licenses (check-only)"
    cargo deny check
    exit 0
fi

echo "==> Updating Cargo.lock to latest semver-compatible crates"
cargo update
if [[ -f fuzz/Cargo.toml ]]; then
    cargo update --workspace --manifest-path fuzz/Cargo.toml --offline || true
fi

echo "==> Verifying advisories, bans, licenses, and sources"
cargo deny check
echo "Dependency refresh complete."
