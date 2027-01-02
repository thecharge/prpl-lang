#!/usr/bin/env python3
"""Bind a package crypto inventory and a separate TLS build probe to staged PRPL tools."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

TOOLS = ("prpl", "prpl-task", "prpl-jq", "prpl-grep")
TLS_SOURCE = "assets/prpl/crates/prpl-backend-c11/tls_target_https_client.prpl"


def sha256(path):
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        raise ValueError(f"Missing staged executable {path}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compiler_libraries(target, version):
    cmd = ["cargo", "tree", "--locked", "--target", target, "-p", "prpl-cli",
           "--edges", "normal", "--prefix", "none", "--format", "{p}"]
    lines = subprocess.check_output(cmd, text=True).splitlines()
    if not lines or lines[0].split()[:2] != ["prpl-cli", f"v{version}"]:
        raise ValueError("Compiler dependency root differs from release tag")
    packages = {tuple(line.split()[:2]) for line in lines if line.split() and
                line.split()[0] in {"openssl", "openssl-sys", "sha2", "sha3", "blake3", "rustls", "ring"}}
    if not packages:
        raise ValueError("Missing cryptography dependencies for prpl-cli")
    return [dict(type="library", name=name, version=v[1:], purl=f"pkg:cargo/{name}@{v[1:]}")
            for name, v in sorted(packages)]


def bind_inventory(doc, binary, target, version, libraries):
    if doc.get("bomFormat") != "CycloneDX" or doc.get("specVersion") != "1.6":
        raise ValueError("Expected CycloneDX 1.6")
    source = doc["metadata"]["component"]
    if source.get("name") != "prpl-task" or source.get("version") != version:
        raise ValueError("Wrong tool source or version")
    assets = doc["components"]
    if not assets or not all(a.get("bom-ref") and a.get("type") == "cryptographic-asset" for a in assets):
        raise ValueError("Invalid prpl-task cryptographic assets")
    tools = []
    for name in TOOLS:
        digest = sha256(binary.with_name(name + binary.suffix))
        tools.append({"type": "application", "name": name, "version": version,
                      "bom-ref": f"{target}/{name}", "hashes": [{"alg": "SHA-256", "content": digest}]})
    doc["metadata"]["component"] = tools[0]
    doc["metadata"].setdefault("properties", []).extend([
        {"name": "prpl:target", "value": target},
        {"name": "prpl:inventory-scope",
         "value": "Staged tool hashes, selected compiler crypto dependencies and prpl-task source assets"},
    ])
    doc["components"] = tools[1:] + libraries + assets
    doc["dependencies"] = [{"ref": tools[1]["bom-ref"], "dependsOn": [a["bom-ref"] for a in assets]}]


def probe_tls(binary):
    """Compile the HTTPS fixture locally. Never execute its external request."""
    with tempfile.TemporaryDirectory() as td:
        out = Path(td) / ("https-probe" + binary.suffix)
        subprocess.run([binary, "build", "--level", "3", TLS_SOURCE, "-o", out], check=True)
        sha256(out)
        receipt = json.loads(Path(str(out) + ".capabilities.json").read_text())
        capabilities = set(receipt["tls_capabilities"])
        if receipt["tls_provider"] in ("", "none") or not {"tls1.3", "client", "cert-verify"} <= capabilities:
            raise ValueError("Staged compiler failed TLS capability probe")
        return receipt


def verify_platform(doc, binary, target):
    component = doc["metadata"]["component"]
    if component["name"] != "prpl" or component["bom-ref"] != f"{target}/prpl":
        raise ValueError("CBOM release subject mismatch")
    if component["hashes"] != [{"alg": "SHA-256", "content": sha256(binary)}]:
        raise ValueError("Staged compiler differs from CBOM")
    return probe_tls(binary)


if __name__ == "__main__":
    path, cli, target, rust_target, tag = sys.argv[1:]
    document = json.loads(Path(path).read_text(encoding="utf-8"))
    version = tag.removeprefix("v")
    bind_inventory(document, Path(cli), target, version, compiler_libraries(rust_target, version))
    Path(path).write_text(json.dumps(document, indent=2, sort_keys=True) + "\n", encoding="utf-8")
