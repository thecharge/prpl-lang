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
    (item,) = json.loads(result)
    if item["Config"]["Labels"].get(LABEL) != image.split(":")[1]:
        raise ValueError("Wrong toolchain content label")
    return {"image": image, "digest": item["Id"]}


def resolve(prepare=False):
    start = time.monotonic()
    image = image_name()
    receipt = CACHE / PURPOSE / f"{image.split(':')[1]}.json"
    if prepare:
        try:
            current = inspect(image)
        except (subprocess.CalledProcessError, ValueError):
            subprocess.run(
                [
                    "docker",
                    "build",
                    "--label",
                    f"{LABEL}={image.split(':')[1]}",
                    "-t",
                    image,
                    "-f",
                    str(DOCKER / "Dockerfile.ci"),
                    str(DOCKER),
                ],
                cwd=ROOT,
                check=True,
            )
            current = inspect(image)
        seal(receipt, PURPOSE, current)
        print(f"Prepared {image} in {time.monotonic() - start:.2f}s", file=sys.stderr)
        return image
    expected = load(receipt, PURPOSE)
    if expected != inspect(image):
        raise ValueError("Toolchain image changed after preparation")
    if time.monotonic() - start > 15.0:
        raise ValueError("Toolchain verification exceeded 15s budget")
    return image


if __name__ == "__main__":
    if sys.argv[1:] == ["prepare"]:
        print(resolve(prepare=True))
    elif sys.argv[1:] == ["verify"]:
        print(resolve(prepare=False))
    else:
        raise SystemExit("Expected prepare or verify")
