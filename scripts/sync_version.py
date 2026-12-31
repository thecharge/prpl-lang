#!/usr/bin/env python3
"""Single-source-of-truth PRPL language version synchronizer and drift checker.

Reads the canonical release version from the repository root `VERSION` file
and verifies or synchronizes every version-bearing manifest, packaging recipe,
installer, editor extension, guide, and tool package across the repository.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION_FILE = ROOT / "VERSION"
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?$")
PRPL_VER_RE = r"[0-9]+\.[0-9]+\.[0-9]+(?:-(?:alpha|beta|rc)\.[0-9]+(?:\.[0-9]+)*)?"


def _next_bump_version(ver: str) -> str:
    m = re.match(r"^(.*?)([0-9]+)$", ver)
    if not m:
        return f"{ver}.1"
    return f"{m.group(1)}{int(m.group(2)) + 1}"


def read_version(root: Path = ROOT) -> str:
    raw = (root / "VERSION").read_text(encoding="utf-8").strip()
    if not SEMVER_RE.match(raw):
        raise ValueError(f"Invalid semantic version in VERSION: {raw!r}")
    return raw


def _sub_all(text: str, pattern: str, repl: str) -> str:
    return re.sub(pattern, repl, text)


def _sync_rules(ver: str) -> list[tuple[str, list[tuple[str, str]]]]:
    tag = f"v{ver}"
    next_ver = _next_bump_version(ver)
    return [
        (
            "Cargo.toml",
            [
                (r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>"),
                (
                    r'(?m)^(prpl-[a-z0-9-]+ = \{ path = "crates/[^"]+", version = ")[^"]+(" \})$',
                    rf"\g<1>{ver}\g<2>",
                ),
            ],
        ),
        (
            "web/index.html",
            [
                (rf"v{PRPL_VER_RE}", tag),
            ],
        ),
        (
            "editors/vscode-prpl/package.json",
            [
                (r'(?m)^(\s*"version":\s*")[^"]+(")', rf"\g<1>{ver}\g<2>"),
            ],
        ),
        (
            "packaging/apt/control",
            [
                (r"(?m)^(Version:\s*).*$", rf"\g<1>{ver}"),
            ],
        ),
        (
            "packaging/Dockerfile.toolchain",
            [
                (rf"PRPL v{PRPL_VER_RE}", f"PRPL {tag}"),
                (r'(org\.opencontainers\.image\.version=")[^"]+(")', rf"\g<1>{ver}\g<2>"),
            ],
        ),
        (
            "scripts/install.sh",
            [
                (rf'\$\{{PRPL_VERSION:-v{PRPL_VER_RE}\}}', f"${{PRPL_VERSION:-{tag}}}"),
                (rf"\[--version v{PRPL_VER_RE}\]", f"[--version {tag}]"),
            ],
        ),
        (
            "docs/guarantee_ledger.json",
            [
                (r'(?m)^(\s*"release":\s*")[^"]+(")', rf"\g<1>{tag}\g<2>"),
            ],
        ),
        (
            "docs/guides/config-manifest.md",
            [
                (rf"\| `version` \| `{PRPL_VER_RE}` \|", f"| `version` | `{ver}` |"),
            ],
        ),
        (
            "docs/guides/packaging-install.md",
            [
                (rf"prpl-v{PRPL_VER_RE}-", f"prpl-{tag}-"),
                (rf"prpl-(task|jq|grep)-v{PRPL_VER_RE}-", rf"prpl-\1-{tag}-"),
                (rf"prpl-toolchain:{PRPL_VER_RE}", f"prpl-toolchain:{ver}"),
            ],
        ),
        (
            "docs/guides/production-readiness.md",
            [
                (rf"PRPL `v{PRPL_VER_RE}`", f"PRPL `{tag}`"),
            ],
        ),
        (
            "examples/prpl_task/pkg.toml",
            [(r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>")],
        ),
        (
            "examples/prpl_jq/pkg.toml",
            [(r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>")],
        ),
        (
            "examples/prpl_grep/pkg.toml",
            [(r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>")],
        ),
        (
            "examples/hypergraph_flow/pkg.toml",
            [(r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>")],
        ),
        (
            "examples/prpl_lsd/pkg.toml",
            [(r'(?m)^(version = ")[^"]+(")$', rf"\g<1>{ver}\g<2>")],
        ),
        (
            "editors/emacs/prpl-mode.el",
            [(r"(?m)^(;; Version:\s*).*$", rf"\g<1>{ver}")],
        ),
        (
            "tests/hooks/test_native_dependency.py",
            [
                (
                    rf"(self\.assertIn\('version = \"){PRPL_VER_RE}(\"', original_toml\))",
                    rf"\g<1>{ver}\g<2>",
                ),
                (
                    rf'(original_toml\.replace\("){PRPL_VER_RE}(", "){PRPL_VER_RE}("\))',
                    rf"\g<1>{ver}\g<2>{next_ver}\g<3>",
                ),
                (
                    rf"(\.replace\(\s*'version = \"){PRPL_VER_RE}(\"',\s*'version = \"){PRPL_VER_RE}(\"',)",
                    rf"\g<1>{ver}\g<2>{next_ver}\g<3>",
                ),
            ],
        ),
        (
            "man/prpl.1",
            [(rf'"prpl {PRPL_VER_RE}"', f'"prpl {ver}"')],
        ),
        (
            ".github/ISSUE_TEMPLATE/bug_report.yml",
            [(rf'"prpl {PRPL_VER_RE},', f'"prpl {ver},')],
        ),
    ]


def sync_all(ver: str, apply: bool, root: Path = ROOT) -> list[str]:
    drifted: list[str] = []
    for rel, patterns in _sync_rules(ver):
        path = root / rel
        if not path.is_file():
            drifted.append(f"{rel} (missing)")
            continue
        original = path.read_text(encoding="utf-8")
        updated = original
        for pat, repl in patterns:
            updated = _sub_all(updated, pat, repl)
        if updated != original:
            drifted.append(rel)
            if apply:
                path.write_text(updated, encoding="utf-8")
    return drifted


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="Fail if any file differs from VERSION.")
    mode.add_argument("--apply", action="store_true", help="Synchronize all managed files to VERSION.")
    mode.add_argument("--set", metavar="VER", help="Write VER to VERSION and synchronize all managed files.")
    mode.add_argument("--print", dest="do_print", action="store_true", help="Print canonical VERSION.")
    args = parser.parse_args(argv)

    if args.set:
        if not SEMVER_RE.match(args.set.strip()):
            raise SystemExit(f"Invalid semantic version: {args.set!r}")
        VERSION_FILE.write_text(args.set.strip() + "\n", encoding="utf-8")
        ver = args.set.strip()
        changed = sync_all(ver, apply=True)
        print(f"Set VERSION={ver}; updated {len(changed)} files: {', '.join(changed) if changed else 'none'}")
        return 0

    ver = read_version()
    if args.do_print:
        print(ver)
        return 0

    drifted = sync_all(ver, apply=args.apply)
    if args.check:
        if drifted:
            print(f"VERSION drift detected (canonical VERSION={ver}) in {len(drifted)} file(s):", file=sys.stderr)
            for rel in drifted:
                print(f"  - {rel}", file=sys.stderr)
            print("Run: python3 -B scripts/sync_version.py --apply", file=sys.stderr)
            return 1
        print(f"VERSION sync OK ({ver}) across {len(_sync_rules(ver))} managed files.")
        return 0

    print(f"Synchronized VERSION={ver}; updated {len(drifted)} file(s).")
    for rel in drifted:
        print(f"  updated {rel}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
