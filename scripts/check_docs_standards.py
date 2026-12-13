#!/usr/bin/env python3
"""Automated PRPL Documentation Standards & Portal Quality Gate.

Enforces:
  1. ASD-STE100 + ISO 24495-1 (<=20 words/sentence, <=6 sentences/paragraph, Vale clean)
     across README.md, docs/guides/*.md, docs/llms.txt, and generated site/ HTML prose.
  2. Valid Mermaid diagrams present in README.md and all required capability guides.
  3. Zero broken links across built site/ HTML pages.
  4. Portal search_index.json covers all guides and reference pages.
  5. Required attribution ("Radoslav Sandov") and version ("1.0.0-alpha.2") present.
"""

from __future__ import annotations

import html
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REQUIRED_GUIDES = [
    "building-from-source.md",
    "cli-reference.md",
    "decorators-and-quality.md",
    "distributed-stages.md",
    "glossary.md",
    "language-comparison.md",
    "memory-and-cluster.md",
    "observability-otel.md",
    "packages-and-deps.md",
    "packaging-install.md",
    "stdlib-reference.md",
    "targets-and-os.md",
]
MERMAID_REQUIRED = [
    ROOT / "README.md",
    ROOT / "docs" / "guides" / "building-from-source.md",
    ROOT / "docs" / "guides" / "cli-reference.md",
    ROOT / "docs" / "guides" / "decorators-and-quality.md",
    ROOT / "docs" / "guides" / "language-comparison.md",
    ROOT / "docs" / "guides" / "packages-and-deps.md",
    ROOT / "docs" / "guides" / "packaging-install.md",
    ROOT / "docs" / "guides" / "stdlib-reference.md",
    ROOT / "docs" / "guides" / "targets-and-os.md",
]
VALID_MERMAID_PREFIXES = (
    "flowchart ",
    "graph ",
    "sequenceDiagram",
    "stateDiagram",
    "classDiagram",
    "erDiagram",
    "xychart-beta",
)


def check_mermaid_blocks(errors: list[str]) -> None:
    fence_re = re.compile(r"```mermaid\n(.*?)```", re.S)
    for path in MERMAID_REQUIRED:
        if not path.is_file():
            errors.append(f"Missing required doc with Mermaid diagram: {path.relative_to(ROOT)}")
            continue
        blocks = fence_re.findall(path.read_text(encoding="utf-8"))
        if not blocks:
            errors.append(f"No Mermaid diagram found in {path.relative_to(ROOT)}")
            continue
        for idx, blk in enumerate(blocks, 1):
            first_line = next((ln.strip() for ln in blk.splitlines() if ln.strip()), "")
            if not first_line.startswith(VALID_MERMAID_PREFIXES):
                errors.append(
                    f"{path.relative_to(ROOT)} mermaid block #{idx} has unsupported header: '{first_line}'"
                )


def check_html_prose(errors: list[str]) -> None:
    p_re = re.compile(r"<p(?:\s+[^>]*)?>(.*?)</p>", re.S)
    tag_re = re.compile(r"<[^>]+>")
    for rel in ("site/index.html", "site/benchmarks.html"):
        p = ROOT / rel
        if not p.is_file():
            errors.append(f"Missing built portal page: {rel}")
            continue
        raw = p.read_text(encoding="utf-8")
        for m in p_re.finditer(raw):
            inner = m.group(1)
            if "btn-primary" in inner or "btn-secondary" in inner or "bench-status" in m.group(0):
                continue
            cleaned = re.sub(r"<code>.*?</code>", "CODE", inner, flags=re.S)
            cleaned = html.unescape(tag_re.sub(" ", cleaned))
            cleaned = re.sub(r"\s+", " ", cleaned).strip()
            if not cleaned:
                continue
            cleaned = re.sub(r"(?<=\d)\.(?=\d)", "_", cleaned)
            for sent in re.split(r"(?<=[.!?])\s+", cleaned):
                words = re.findall(r"[A-Za-z0-9_'-]+", sent)
                if len(words) > 20:
                    errors.append(f"{rel}: HTML sentence has {len(words)} words (max 20): \"{sent[:80]}\"")


def check_site_and_attribution(errors: list[str]) -> None:
    site = ROOT / "site"
    if not site.is_dir():
        errors.append("site/ directory missing; run python3 scripts/build_pages.py")
        return
    idx_path = site / "assets" / "search_index.json"
    if not idx_path.is_file():
        errors.append("site/assets/search_index.json missing")
    else:
        entries = json.loads(idx_path.read_text(encoding="utf-8"))
        hrefs = {e.get("href", "") for e in entries}
        for g in REQUIRED_GUIDES:
            expected = f"guides/{g[:-3]}.html"
            if expected not in hrefs:
                errors.append(f"search_index.json missing guide: {expected}")

    for rel in ("README.md", "site/index.html", "site/ide/index.html"):
        p = ROOT / rel
        if not p.is_file():
            errors.append(f"Missing attribution target: {rel}")
            continue
        txt = p.read_text(encoding="utf-8")
        if "Radoslav Sandov" not in txt:
            errors.append(f"{rel} missing author attribution 'Radoslav Sandov'")
        if "1.0.0-alpha.2" not in txt:
            errors.append(f"{rel} missing version '1.0.0-alpha.2'")


def main() -> int:
    errors: list[str] = []
    guides_dir = ROOT / "docs" / "guides"
    for g in REQUIRED_GUIDES:
        if not (guides_dir / g).is_file():
            errors.append(f"Missing required guide: docs/guides/{g}")

    md_targets = [ROOT / "README.md", ROOT / "docs" / "llms.txt"]
    md_targets.extend(sorted(guides_dir.glob("*.md")))
    res = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "check_prose.py"), *[str(p) for p in md_targets]],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode != 0:
        if res.stdout.strip():
            errors.append(res.stdout.strip())
        if res.stderr.strip():
            errors.append(res.stderr.strip())

    check_mermaid_blocks(errors)
    check_html_prose(errors)
    check_site_and_attribution(errors)

    link_res = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "build_pages.py"), "--check-drift"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if link_res.returncode != 0:
        errors.append(link_res.stderr.strip() or link_res.stdout.strip())

    if errors:
        for e in errors:
            print(f"DOC-STANDARDS FAIL: {e}", file=sys.stderr)
        return 1
    print(f"Documentation standards passed ({len(md_targets)} markdown docs, site/ HTML, Mermaid, search index, attribution).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
