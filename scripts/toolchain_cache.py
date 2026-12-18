"""Prepare the content-tagged Docker toolchain or verify its immutable local ID."""

import json
from pathlib import Path
import subprocess
import sys
import time

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

DOCKER = ROOT / "docker"
PURPOSE = "verification-image"
LABEL = "io.prpl.toolchain"


def image_name():
    inputs = {path.name: digest(path) for path in sorted(DOCKER.iterdir()) if path.is_file()}
    repository = json.loads((DOCKER / "ci-toolchain.json").read_bytes())["x-repository"]
    return repository + ":" + fingerprint(inputs)


def inspect(image):
    result = subprocess.check_output(["docker", "image", "inspect", image], timeout=10)
    item, = json.loads(result)
    if item["Config"]["Labels"].get(LABEL) != image.split(":")[1]:
        raise ValueError("Wrong toolchain content label")
    return {"image": image, "digest": item["Id"]}


def resolve(prepare=False):
    start = time.monotonic()
    image = image_name()
    key = image.split(":")[1]
    path = CACHE / PURPOSE / (key + ".json")
    if prepare:
        subprocess.run(["docker", "build", "--load", "--label", f"{LABEL}={key}", "-t", image,
                        "-f", DOCKER / "ci-toolchain.Dockerfile", DOCKER], check=True)
        if image_name() != image:
            raise ValueError("Toolchain inputs changed during preparation")
        seal(path, PURPOSE, inspect(image))
    approved = load(path, PURPOSE)
    if approved != inspect(image):
        raise ValueError("Cached verification image changed")
    elapsed = time.monotonic() - start
    if not prepare and elapsed >= 15:
        raise TimeoutError("Warm toolchain lookup exceeded its budget")
    print(f"{image} verified in {elapsed:.3f}s", file=sys.stderr)
    return approved["digest"]


if __name__ == "__main__":
    if sys.argv[1:] not in (["prepare"], ["verify"]):
        raise SystemExit("Expected prepare or verify")
    print(resolve(sys.argv[1] == "prepare"))
