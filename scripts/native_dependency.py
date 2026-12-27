"""Locate the verified static vendored Z3 archive directory without external release modules."""

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
VENDORED_Z3_ROOT = ROOT / "target" / "qualification" / "vendored-z3"


def find_z3_dir() -> Path:
    if VENDORED_Z3_ROOT.is_dir():
        for entry in sorted(VENDORED_Z3_ROOT.iterdir(), reverse=True):
            if (entry / "libz3.a").is_file():
                return entry
    for profile in ("release", "debug"):
        build_dir = ROOT / "target" / profile / "build"
        if build_dir.is_dir():
            for match in sorted(build_dir.glob("z3-sys-*/out/lib/libz3.a"), reverse=True):
                return match.parent
    raise SystemExit("Missing verified static libz3.a under target/")


def main() -> None:
    if len(sys.argv) >= 2 and sys.argv[1] in ("verify", "prepare"):
        print(find_z3_dir())
        return
    raise SystemExit("Usage: native_dependency.py <verify|prepare>")


if __name__ == "__main__":
    main()
