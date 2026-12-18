"""Restrict recursive site collection to regular files in the Git index."""

from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
TRACKED = {
    ROOT / name
    for name in subprocess.check_output(
        ["git", "ls-files", "-z", "--", "examples", "docs", "web"], cwd=ROOT, text=True
    ).split("\0") if name
}


def workspace_version() -> str:
    return tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def public_file(path: Path) -> bool:
    if path not in TRACKED:
        return False
    if path.resolve() != path or not path.is_file():
        raise ValueError(f"Expected a regular tracked site input at {path}")
    return True
