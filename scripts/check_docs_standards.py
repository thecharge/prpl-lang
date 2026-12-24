#!/usr/bin/env python3
"""Automated PRPL Documentation Standards & Portal Quality Gate.

Enforces:
  1. ASD-STE100 + ISO 24495-1 (<=20 words/sentence, <=6 sentences/paragraph, Vale clean)
     across README.md, docs/guides/*.md, docs/llms.txt, and generated site/ HTML prose.
  2. The README contains the executable starter. Required capability diagrams have valid headers.
  3. Zero broken links across built site/ HTML pages.
  4. Portal search_index.json covers all guides and reference pages.
  5. Required attribution and workspace version present.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

from site_sources import ROOT, workspace_version
from site_verification import SiteVerification
from published_prose import PublishedProse, check_html, published_html
from reviewed_pages import INVENTORY, review_errors
from check_prose import check_text

REQUIRED_GUIDES = [
    "building-from-source.md",
    "cli-reference.md",
    "decorators-and-quality.md",
    "distributed-stages.md",
    "ffi-and-interop.md",
    "gpu-and-embedded.md",
    "http-services.md",
    "typed-csv.md",
    "logging-and-observability.md",
    "memory-and-cluster.md",
    "observability-otel.md",
    "packages-and-deps.md",
    "packaging-install.md",
    "stdlib-reference.md",
    "targets-and-os.md",
]
MERMAID_REQUIRED = [
    ROOT / "docs" / "guides" / "building-from-source.md",
    ROOT / "docs" / "guides" / "cli-reference.md",
    ROOT / "docs" / "guides" / "decorators-and-quality.md",
    ROOT / "docs" / "guides" / "http-services.md",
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
    readme = (ROOT / "README.md").read_text()
    guide = (ROOT / "docs/generated/first-project.md").read_text()
    if readme.count(guide) != 1 or "#project=greeting" not in readme or "```mermaid" in readme:
        errors.append("README must show the tested browser and local starter without speculative diagrams")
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
    for path in published_html(ROOT / "site"):
        errors.extend(check_html(path))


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

    legacy = "guides/language-comparison.html"
    if not (site / legacy).is_file() or 'content="0;url=typed-csv.html"' not in (site / legacy).read_text():
        errors.append("Missing CSV guide redirect for older bookmarks")
    for path in [ROOT / "README.md", ROOT / "scripts/record_demos.mjs", site / "sitemap.xml",
                 idx_path, site / "ide/docs_data.json", *published_html(site)]:
        if path.is_file() and re.search(r"Choosing PRPL for a data tool|language-comparison\.(html|md)", path.read_text()):
            errors.append(f"Retired comparison article linked from {path}")
    for rel in ("README.md", "site/index.html", "site/ide/index.html"):
        p = ROOT / rel
        if not p.is_file():
            errors.append(f"Missing attribution target: {rel}")
            continue
        txt = p.read_text(encoding="utf-8")
        if "Radoslav Sandov" not in txt:
            errors.append(f"{rel} missing author attribution 'Radoslav Sandov'")
        if workspace_version() not in txt:
            errors.append(f"{rel} missing version '{workspace_version()}'")


class HelpTableProse(PublishedProse):
    """Keep Markdown sentence and paragraph checks for individual rendered cells."""

    def inspect(self, value, line):
        self.errors.extend(check_text(self.path, "\n" * (line - 1) + value))


def check_help_text(path, markdown):
    tables = HelpTableProse(path)
    remaining = []
    for line in markdown.splitlines():
        if line.startswith('<div class="table-scroll"') and line.endswith("</table></div>"):
            tables.feed(line)
            line = ""
        tables.feed("\n")
        remaining.append(line)
    tables.close()
    return tables.errors + check_text(path, "\n".join(remaining))


def check_ide_prose(errors: list[str]) -> None:
    ide = ROOT / "site" / "ide"
    bundle = json.loads((ide / "docs_data.json").read_text())
    for key in ("book", "syntax", "internals", "llms"):
        errors.extend(check_help_text(f"ide/docs_data.json#{key}", bundle[key]))
    for entry in json.loads(bundle["kb_json"]):
        errors.extend(check_text(f"ide/docs_data.json#{entry['id']}", entry["summary"]))
    for project in json.loads((ide / "projects.json").read_text()):
        errors.extend(check_text(f"ide/projects.json#{project['id']}", project["name"]))
        for file, text in project["files"].items():
            if file.endswith(".md"):
                errors.extend(check_text(f"ide/projects.json#{project['id']}/{file}", text))


def check_fresh_site(site_gate, errors):
    try:
        (site_gate or SiteVerification(ROOT)).run()
    except (ValueError, subprocess.CalledProcessError) as error:
        errors.append(str(getattr(error, "stderr", "") or getattr(error, "stdout", "") or error))


def main(site_gate: SiteVerification | None = None) -> int:
    errors: list[str] = []
    guides_dir = ROOT / "docs" / "guides"
    for g in REQUIRED_GUIDES:
        if not (guides_dir / g).is_file():
            errors.append(f"Missing required guide: docs/guides/{g}")

    md_targets = [ROOT / "README.md", ROOT / "docs" / "llms.txt"]
    md_targets.extend(sorted((ROOT / "docs").rglob("*.md")))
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
    errors.extend(review_errors(ROOT / "site", ROOT / INVENTORY))
    check_ide_prose(errors)
    scripts = subprocess.run(
        ["tooling/standards/run.sh", "scripts/published_script_prose.py", "site"],
        cwd=ROOT, capture_output=True, text=True, check=False,
    )
    if scripts.returncode:
        errors.append(scripts.stderr.strip() or scripts.stdout.strip() or "Published JavaScript check failed")
    check_site_and_attribution(errors)

    check_fresh_site(site_gate, errors)

    if errors:
        for e in errors:
            print(f"DOC-STANDARDS FAIL: {e}", file=sys.stderr)
        return 1
    print(f"Documentation standards passed ({len(md_targets)} markdown docs, site/ HTML, Mermaid, search index, attribution).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
