"""Check both PRPL engines against independent geometry and a polygon crossing count."""

from itertools import combinations
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile

SOURCE = Path(__file__).resolve().parents[1] / "examples/hopf_loom/main.prpl"
CASES = [(48, 5, 80, 0), (48, 5, 80, 500), (2, 1, 0, 0), (80, 12, 100, 0), (11, 3, 62, 187)]


def model(index, design):
    n, waves, depth, split = design
    angle = math.tau * index / n
    c, s = math.cos(angle), math.sin(angle)
    a = 1.35 + depth / 100 * math.cos(angle * waves)
    height = (-1) ** index * split / 200
    radius = math.hypot(1, a)
    return c, s, a, height, radius


def expected_point(ring, j):
    c, s, a, height, radius = ring
    phase = math.tau * j / 128
    radial, side = a + radius * math.cos(phase), math.sin(phase)
    return radial * c - side * s, radial * s + side * c, height + a * side


def pierces(ring, path):
    """Count segment crossings of the disk, with opposite directions cancelling."""
    c, s, a, height, radius = ring
    coords = [(v["x"]-a*c, v["y"]-a*s, v["z"]-height) for v in path]
    heights = [z + a*(s*x - c*y) for x, y, z in coords]
    winding = 0
    for i, current in enumerate(heights):
        last = heights[i-1]
        if (last > 0) == (current > 0):
            continue
        fraction = last / (last-current)
        point = [p + (q-p)*fraction for p, q in zip(coords[i-1], coords[i])]
        if math.hypot(*point) < radius:
            winding += 1 if current > 0 else -1
    return abs(winding)


def validate(result, case):
    n = case[0]
    paths = result["paths"]
    if len(paths) != n or any(len(path) != 128 for path in paths):
        raise ValueError(f"Bad path count for {case}")
    rings = [model(i, case) for i in range(n)]
    for ring, path in zip(rings, paths):
        for j, p in enumerate(path):
            point = (p["x"], p["y"], p["z"])
            if not all(map(math.isfinite, point)) or math.dist(expected_point(ring, j), point) > 1e-9:
                raise ValueError(f"Wrong point {j} on {ring}")
    linked = sum(pierces(rings[i], paths[j]) for i, j in combinations(range(n), 2))
    expected = {"linked": linked, "uncertain": 0, "pairs": math.comb(n, 2)}
    if expected != result["stats"]:
        raise ValueError(f"{case} expected {expected}, got {result['stats']}")


def verify(compiler):
    with tempfile.TemporaryDirectory(prefix="prpl-loom-") as work:
        scalar = Path(work) / "scalar.prpl"
        original = SOURCE.read_text()
        untyped = original.replace("6.283185307179586<rad>", "6.283185307179586")
        if untyped == original:
            raise ValueError("Missing typed angle sweep")
        scalar.write_text(untyped)
        native = Path(work) / "loom"
        subprocess.run([compiler, "build", "--optimize", SOURCE, "-o", native], check=True)
        for flags in ([], ["--vm"]):
            def render(path):
                return subprocess.check_output([compiler, "run", "--level", "2", *flags, path], cwd=work)
            if render(scalar) != render(SOURCE):
                raise ValueError(f"Typed and scalar sweeps differ for {flags}")
        for case in CASES:
            args = list(map(str, case))
            for cmd in ([native], [compiler, "run", "--vm", SOURCE, "--"]):
                validate(json.loads(subprocess.check_output([*cmd, *args], cwd=work)), case)
            print(f"Verified VM and C11 geometry for {case}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(strict=True))
