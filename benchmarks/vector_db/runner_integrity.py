"""Pin every Python source in the upstream benchmark before running its REST adapter."""

from hashlib import sha256
from pathlib import Path
import sys


def fingerprint(root):
    digest = sha256()
    sources = []
    for path in root.rglob("*.py"):
        name = path.relative_to(root)
        if name.parts[0] in {".venv", "client", ".git"}:
            continue
        if path.resolve() != path or not path.is_file():
            raise ValueError(f"Untrusted benchmark source: {name}")
        sources.append(name)
    for name in sorted(sources):
        digest.update(name.as_posix().encode() + b"\0")
        digest.update(sha256((root / name).read_bytes()).digest())
    return len(sources), digest.hexdigest()


def verify(root):
    count, actual = fingerprint(root)
    expected = Path(__file__).with_name("runner.sha256").read_text().strip()
    if count != 78 or actual != expected:
        raise ValueError(f"Upstream benchmark source mismatch: {count} files, SHA-256 {actual}")
    print(f"Verified {count} upstream benchmark sources, SHA-256 {actual}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
