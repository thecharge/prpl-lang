"""Require the actual public site to match the tested Pages files before declaring success."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import time

from release_receipts import ROOT, digest

ORIGIN = "https://prpl.sndv.xyz/"
PATHS = ("index.html", "docs.html", "benchmarks.html", "ide/index.html",
         "guides/incremental-native-builds.html", "assets/hypergraph.js", "ide/pkg/prpl_wasm_web.js",
         "ide/pkg/prpl_wasm_web_bg.wasm", "benchmarks/lang-bench-360/results.json",
         "benchmarks/lang-bench-360/VISUALIZATIONS/report.html")


def download(url):
    return subprocess.check_output(
        ["curl", "--silent", "--show-error", "--fail", "--proto", "=https",
         "--max-time", "8", "--header", "Cache-Control: no-cache", url], timeout=10)


def compare(paths, expected, fetch):
    def check(name):
        route = "" if name == "index.html" else name
        try:
            content = fetch(ORIGIN + route + "?prpl=" + expected[name][:16])
            return sha256(content).hexdigest() == expected[name]
        except (OSError, subprocess.SubprocessError):
            return False

    with ThreadPoolExecutor(max_workers=4) as pool:
        return [p for p, ok in zip(paths, pool.map(check, paths), strict=True) if not ok]


def verify(site, fetch=download, attempts=8, pause=time.sleep):
    expected = {name: digest(site / name) for name in PATHS}
    pending = list(expected)
    for index in range(attempts):
        if index:
            pause(2)
        pending = compare(pending, expected, fetch)
        if not pending:
            if expected != {name: digest(site / name) for name in PATHS}:
                raise ValueError("Site changed during public verification")
            return expected
    raise ValueError(f"Public site has missing or stale files: {pending}")


if __name__ == "__main__":
    hashes = verify(ROOT / "site")
    Path(sys.argv[1]).write_text(json.dumps(hashes, indent=2) + "\n")
    print(f"Verified {len(hashes)} public pages and assets on {ORIGIN}")
