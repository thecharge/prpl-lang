"""Reject stale archives even after someone refreshes their local checksum entry."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def main():
    source, version = Path(sys.argv[1]), sys.argv[2]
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
                [sys.executable, "scripts/verify_release_assets.py", str(out), version],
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
        check(None)
        print("Rejected stale WASM, builder, revision and inventory. Restored release passes.")


if __name__ == "__main__":
    main()
