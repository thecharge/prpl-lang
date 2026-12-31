"""Each published guide diagram has a reviewed question and reproducible source files."""
from hashlib import sha256
from html import escape, unescape
import json
from pathlib import Path
import re

from release_receipts import ROOT, digest, fingerprint

INDEX = ROOT / "scripts/guide_figures.json"
GUIDES = {
    "building-from-source": ("Which build creates each tool?", "scripts/package_release.sh",
                             "scripts/pack_cli_archive.sh", "examples/prpl_jq/main.prpl",
                             "examples/prpl_task/main.prpl", "benchmarks/grep_rg/prpl_grep.prpl"),
    "cli-reference": ("Which command prints the total?", "examples/14_distributed_stage_checkpoint.prpl",
                      "scripts/stage_capture.py"),
    "decorators-and-quality": ("Which check reports each problem?", "tests/hooks/test_candidate_cli.py",
                               "scripts/verify_spelling.py"),
    "http-services": ("What changes after you correct the limit?", "tests/language/http_fields/main.prpl",
                      "web/test_search_form.mjs"),
    "hypergraph-architecture": ("How do SQLite, Packed CSR, and delta overlays stay in sync?",
                                "crates/prpl-query/src/packed_csr.rs",
                                "crates/prpl-query/src/red_green.rs",
                                "crates/prpl-query/src/evidence.rs"),
    "packages-and-deps": ("Which file records the resolved versions?", "examples/21_payments_workspace/pkg.toml",
                          "examples/21_payments_workspace/app/main.prpl", "tests/hooks/test_candidate_cli.py"),
    "packaging-install": ("What does the installer check before running the compiler?", "scripts/install.sh",
                          "scripts/verify_linux_archive.sh"),
    "release-pipeline": ("How does the hypergraph skip unchanged gates while failing fast?",
                         "crates/prpl-query/src/release_plan.rs",
                         "scripts/release_pipeline.py",
                         "Taskfile.yml"),
    "stdlib-reference": ("Why does the order round up to six metres?", "crates/prpl-config/templates/builtin-guide.md.in",
                         "crates/prpl-cli/tests/builtin_reference.rs"),
    "targets-and-os": ("Which output needs a firmware linker?", "crates/prpl-cli/tests/cli_options.rs"),
}
BLOCK = re.compile(r'<div class="mermaid-wrap"><div class="mermaid">(.*?)</div></div>', re.S)
ART = re.compile(r"<(?:svg|img|object|video|picture|canvas)\b|<!--\s*ANIM:", re.I)


def entry(key, diagram):
    question, *sources = GUIDES[key]
    return {"question": question, "diagram": sha256(diagram.encode()).hexdigest(),
            "sources": {name: digest(ROOT/name) for name in sources}}


def inventory():
    records = {}
    for key in GUIDES:
        content = (ROOT/f"docs/guides/{key}.md").read_text()
        block, = re.findall(r"^```mermaid\n(.*?)\n```", content, re.M | re.S)
        records[key] = entry(key, block)
    return records


def is_fresh(rel, body):
    key = Path(rel).stem
    blocks = BLOCK.findall(body)
    if ART.search(body) or body.count('class="mermaid"') != len(blocks):
        return False
    if rel != f"guides/{key}.html" or key not in GUIDES:
        return not blocks
    if len(blocks) != 1:
        return False
    record = entry(key, unescape(blocks[0]))
    return record == json.loads(INDEX.read_bytes())[key]


def render(rel, body):
    key = Path(rel).stem
    blocks = BLOCK.findall(body)
    if ART.search(body) or body.count('class="mermaid"') != len(blocks):
        raise ValueError(f"Unreviewed artwork in {rel}")
    if rel != f"guides/{key}.html" or key not in GUIDES:
        if blocks:
            raise ValueError(f"Unexpected diagram in {rel}")
        return body
    if len(blocks) != 1:
        raise ValueError(f"Expected one diagram in {rel}")
    record = entry(key, unescape(blocks[0]))
    if record != json.loads(INDEX.read_bytes())[key]:
        raise ValueError(f"Stale guide figure in {rel}")
    revision = fingerprint(record["sources"])
    files = "".join(f"<li><code>{escape(name)}</code></li>" for name in record["sources"])
    caption = f'<figcaption>{escape(record["question"])}</figcaption>'
    evidence = f"""<details><summary>Check the source</summary>
      <ul>{files}</ul><p>Input revision SHA-256 <code>{revision}</code></p></details>"""
    return BLOCK.sub(lambda block: f"""<figure class="guide-figure" data-diagram="{record['diagram']}">
      {caption}{block[0]}{evidence}</figure>""", body)
