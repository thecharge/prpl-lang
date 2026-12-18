"""Verify the exact upstream registry entries and files used by the local runner."""

import json

from release_receipts import digest


def registry_entry(size):
    name = f"dbpedia-openai-{size}-1536-angular"
    stem = f"dbpedia_openai_{size}"
    return dict(name=name, vector_size=1536, distance="cosine", type="tar",
                path=f"{name}/{stem}", link=f"https://storage.googleapis.com/ann-filtered-benchmark/datasets/{stem}.tgz")


def verify_inputs(root, required):
    directory = root / "datasets"
    registry = directory / "datasets.json"
    if registry.resolve() != registry:
        raise ValueError("Redirected dataset registry")
    rows = json.loads(registry.read_bytes())
    for size, files in required.items():
        expected = registry_entry(size)
        if [row for row in rows if row["name"] == expected["name"]] != [expected]:
            raise ValueError(f"Incorrect DBpedia registry entry: {size}")
        folder = directory / expected["path"]
        if folder.resolve() != folder:
            raise ValueError(f"Redirected DBpedia folder: {size}")
        for name, checksum in files.items():
            if digest(folder / name) != checksum:
                raise ValueError(f"Incorrect DBpedia data: {size}/{name}")
