"""Resolve the content-tagged Docker toolchain image without external release modules."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
DOCKER = ROOT / "docker"
LABEL = "io.prpl.toolchain"


def _digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _fingerprint(obj: dict) -> str:
    raw = json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(raw).hexdigest()


def image_name() -> str:
    inputs = {p.name: _digest(p) for p in sorted(DOCKER.iterdir()) if p.is_file()}
    repository = json.loads((DOCKER / "ci-toolchain.json").read_bytes())["x-repository"]
    return repository + ":" + _fingerprint(inputs)


def resolve(prepare: bool = False) -> str:
    image = image_name()
    key = image.split(":")[1]
    if prepare:
        subprocess.run(
            ["docker", "build", "--load", "--label", f"{LABEL}={key}", "-t", image,
             "-f", DOCKER / "ci-toolchain.Dockerfile", DOCKER],
            check=True,
        )
    result = subprocess.check_output(["docker", "image", "inspect", image], timeout=10)
    (item,) = json.loads(result)
    return item["Id"]


if __name__ == "__main__":
    if sys.argv[1:] not in (["prepare"], ["verify"]):
        raise SystemExit("Expected prepare or verify")
    print(resolve(sys.argv[1] == "prepare"))
