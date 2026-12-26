"""Verify docs and their IDE bundle with one site generation per delivery."""

import json
import subprocess
import sys
from pathlib import Path

from check_docs_standards import main as verify_docs
from site_sources import ROOT
from site_verification import SiteVerification


PAGES_FILES = (".nojekyll", "CNAME", "_headers", "robots.txt", "sitemap.xml", "benchmarks.html", "ide/index.html")


def check_publication(site):
    for name in PAGES_FILES:
        path = site / name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"Missing regular publication file: {name}")
    if (site / "CNAME").read_text().strip() != "prpl.sndv.xyz":
        raise ValueError("Unexpected Pages domain")


def main(destination):
    gate = SiteVerification(ROOT)
    if verify_docs(gate):
        raise SystemExit(1)
    subprocess.run([sys.executable, "-B", "scripts/generate_web_bundle_data.py", "--check"], cwd=ROOT, check=True)
    gate.reuse()
    check_publication(ROOT / "site")
    if destination:
        destination.write_text(json.dumps({"executions": gate.executions, **gate.receipt}, indent=2) + "\n")
    print("Verified the IDE bundle against the same source, tools, policy, and published site.")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1] != "--check" else None)
