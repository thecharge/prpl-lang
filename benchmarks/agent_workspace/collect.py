"""Join the four PTY runs only when they use identical programs and inputs."""
from hashlib import sha256
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
BENCH = Path("benchmarks/agent_workspace")
PROJECT = Path("examples/agent_workspace")
SOURCES = """acp.prpl workspace.prpl build.sh package.sh pkg.toml connect.h editor.h journal.h
meter.h pane.h protocol.c review.h terminal.c timeline.h fixture.py review_fixture.py local/buffer.c
local/main.prpl local/pkg.toml README.md WALKTHROUGH.md""".split()


def inputs(root):
    paths = [PROJECT/name for name in SOURCES]
    paths.extend(BENCH/name for name in ("burst.py", "latency.py", "run.py", "collect.py"))
    paths.append(Path("LICENSE"))
    return {str(p): sha256((root/p).read_bytes()).hexdigest() for p in paths}


def collect(directory, installed, destination):
    sources = inputs(ROOT)
    binaries = ("prpl-workspace", "prpl-chat", "libworkspace.so", "vt/lib/libghostty-vt.so.1")
    expected = {Path(p).name: sha256((installed/p).read_bytes()).hexdigest() for p in binaries}
    for path in [PROJECT/"fixture.py", BENCH/"burst.py", BENCH/"latency.py", BENCH/"run.py"]:
        expected[path.name] = sources[str(path)]
    runs = []
    for cols in (80, 160):
        for peers in (1, 4):
            run = json.loads((directory/f"packaged-{cols}-{peers}.json").read_bytes())
            if run["inputs"] != expected or (run["width"], run["peers"]) != (cols, peers):
                raise ValueError("Mismatched installed terminal or replay input")
            runs.append(run)
    with destination.open("x") as output:
        json.dump({"files": sources, "runs": runs}, output, separators=(",", ":"), sort_keys=True)
        output.write("\n")


if __name__ == "__main__":
    collect(*map(Path, sys.argv[1:]))
