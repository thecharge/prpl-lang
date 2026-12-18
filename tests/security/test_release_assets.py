"""Reject stale archives even after someone refreshes their local checksum entry."""

import hashlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile


def substitute_compiler(out, base, check):
    """Keep every public digest consistent when replacing the compiler with inert bytes."""
    cli = out / f"{base}-linux-x86_64.tar.gz"
    provenance = out / f"{base}.slsa.intoto.jsonl"
    sbom = out / f"{base}.sbom.cdx.json"
    sums = out / "SHA256SUMS.txt"
    with tempfile.TemporaryDirectory() as work:
        backup = Path(work)
        for item in (cli, provenance, sbom, sums):
            shutil.copyfile(item, backup / item.name)
        with tarfile.open(backup / cli.name) as src, tarfile.open(cli, "w:gz") as dst:
            for entry in src:
                body = src.extractfile(entry) if entry.isfile() else None
                if entry.name == f"{base}/prpl":
                    replacement = b"inert replacement"
                    entry.size = len(replacement)
                    body = io.BytesIO(replacement)
                dst.addfile(entry, body)
        compiler_digest = hashlib.sha256(cli.read_bytes()).hexdigest()
        statement = json.loads(provenance.read_text())
        subject = next(subject for subject in statement["subject"] if subject["name"] == cli.name)
        subject["digest"]["sha256"] = compiler_digest
        provenance.write_text(json.dumps(statement))
        document = json.loads(sbom.read_text())
        hashes = document["metadata"]["component"]["hashes"]
        next(item for item in hashes if item["alg"] == "SHA-256")["content"] = compiler_digest
        sbom.write_text(json.dumps(document))
        lines = []
        for line in sums.read_text().splitlines():
            _, name = line.split("  ", 1)
            lines.append(f"{hashlib.sha256((out / name).read_bytes()).hexdigest()}  {name}\n")
        sums.write_text("".join(lines))
        check("Packaged compiler differs")
        for item in (cli, provenance, sbom, sums):
            shutil.copyfile(backup / item.name, item)


def main():
    source, version, compiler_sha256 = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    base = f"prpl-v{version}"
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        for file in source.iterdir():
            if file.is_file():
                shutil.copyfile(file, out / file.name)
        sums = out / "SHA256SUMS.txt"
        before = sums.read_text()
        statement = out / f"{base}.slsa.intoto.jsonl"
        wasm = out / f"{base}-wasm-bundle.tar.gz"

        def check(expected):
            result = subprocess.run(
                [sys.executable, "scripts/verify_release_assets.py", str(out), version, "--compiler-sha256", compiler_sha256],
                capture_output=True, text=True, check=False,
            )
            if expected:
                assert result.returncode != 0 and expected in result.stderr, result.stderr
            else:
                assert result.returncode == 0, result.stderr

        def substitute(path, new, error):
            original = path.read_bytes()
            path.write_bytes(new)
            sums.write_text(before.replace(hashlib.sha256(original).hexdigest(), hashlib.sha256(new).hexdigest()))
            check(error)
            path.write_bytes(original)
            sums.write_text(before)

        substitute(wasm, b"stale", "Provenance mismatch")
        for field, error in [("builder", "Unexpected builder"), ("revision", "Source revision mismatch"),
                             ("inventory", "Subject inventory mismatch")]:
            data = json.loads(statement.read_text())
            if field == "builder":
                data["predicate"]["runDetails"]["builder"]["id"] = "different"
            elif field == "revision":
                data["predicate"]["buildDefinition"]["externalParameters"]["gitCommit"] = "0" * 40
            else:
                data["subject"].pop()
            substitute(statement, json.dumps(data).encode(), error)
        substitute_compiler(out, base, check)
        check(None)
        print("Rejected stale WASM, builder, revision, inventory and compiler identity. Restored release passes.")


if __name__ == "__main__":
    main()
