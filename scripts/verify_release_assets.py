"""Check the exact alpha release inventory, provenance, source revision and packaged bytes."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
REPO = "https://github.com/thecharge/prpl-lang"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_compiler_digest(bundle, member, trusted_sha256):
    with bundle.extractfile(member) as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    require(actual == trusted_sha256, "Packaged compiler differs from the independent release build")


def verify(out, version, revision, compiler_sha256, tag=None):
    base = f"prpl-v{version}"
    cli = f"{base}-linux-x86_64.tar.gz"
    wasm = f"{base}-wasm-bundle.tar.gz"
    tools = {f"{name}-v{version}-linux-x86_64.tar.gz" for name in ("prpl-jq", "prpl-grep", "prpl-task")}
    archives = {cli, wasm, *tools}
    sbom = f"{base}.sbom.cdx.json"
    provenance = f"{base}.slsa.intoto.jsonl"
    assets = {*archives, sbom, provenance, "install.sh", f"RELEASE_NOTES_v{version}.md"}
    sums = {}
    for line in (out / "SHA256SUMS.txt").read_text().splitlines():
        sha, name = line.split("  ", 1)
        require(name in assets and name not in sums, f"Unexpected or repeated asset {name}")
        require(not (out / name).is_symlink() and digest(out / name) == sha, f"Checksum mismatch: {name}")
        sums[name] = sha
    require(sums.keys() == assets, f"Missing checksums: {assets - sums.keys()}")
    statement = json.loads((out / provenance).read_text())
    require(statement["_type"] == "https://in-toto.io/Statement/v1", "Unexpected statement")
    require(statement["predicateType"] == "https://slsa.dev/provenance/v1", "Unexpected provenance")
    predicate = statement["predicate"]
    builder = predicate["runDetails"]["builder"]["id"]
    require(builder == f"{REPO}/scripts/package_release.sh", "Unexpected builder")
    definition = predicate["buildDefinition"]
    require(definition["buildType"] == f"{REPO}/release/v1", "Unexpected build type")
    params = definition["externalParameters"]
    require(params["sourceRepo"] == REPO and params["gitCommit"] == revision, "Source revision mismatch")
    check_tag = tag or f"v{version}"
    tag_probe = subprocess.run(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{check_tag}^{{commit}}"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if tag_probe.returncode == 0:
        tag_commit = tag_probe.stdout.strip()
        require(
            params["gitCommit"] == tag_commit,
            f"Tag {check_tag} commit {tag_commit} does not match SLSA gitCommit {params['gitCommit']}",
        )
    elif tag is not None:
        raise ValueError(f"Expected release tag {check_tag} does not exist")
    subjects = statement["subject"]
    require(len(subjects) == len(archives) and {s["name"] for s in subjects} == archives, "Subject inventory mismatch")
    for subject in subjects:
        name = subject["name"]
        require(sums[name] == subject["digest"]["sha256"], f"Provenance mismatch: {name}")
    component = json.loads((out / sbom).read_text())["metadata"]["component"]
    require(component["version"] == version, "SBOM version mismatch")
    require({"alg": "SHA-256", "content": sums[cli]} in component["hashes"], "SBOM digest mismatch")
    def inventory(bundle, folder, files):
        required = {f"{folder}/{name}" for name in files}
        for entry in bundle:
            if entry.isdir() and entry.name in {folder, f"{folder}/man"}:
                continue
            require(entry.isfile() and entry.size > 0 and entry.name in required, f"Unexpected member {entry.name}")
            required.remove(entry.name)
        require(not required, f"Missing members: {required}")

    with tarfile.open(out / cli) as bundle:
        inventory(bundle, base, ("prpl", "prpl-grep", "prpl-jq", "prpl-task", "LICENSE", "libyaml-LICENSE", "UNICODE-LICENSE",
                                 "man/prpl.1", "install.sh", "vector_db.zip", "gateway.zip", "peripherals.zip"))
        require(bundle.extractfile(f"{base}/UNICODE-LICENSE").read()
                == (ROOT / "crates/prpl-stdlib/src/iso/UNICODE-LICENSE").read_bytes(), "Unicode notice mismatch")
        for project in ("vector_db", "gateway", "peripherals"):
            source = subprocess.check_output(["git", "show", f"{revision}:site/benchmarks/{project}.zip"], cwd=ROOT)
            require(bundle.extractfile(f"{base}/{project}.zip").read() == source, f"{project} workspace mismatch")
        check_compiler_digest(bundle, f"{base}/prpl", compiler_sha256)
        for name in ("prpl-jq", "prpl-grep", "prpl-task"):
            with tarfile.open(out / f"{name}-v{version}-linux-x86_64.tar.gz") as tool:
                inventory(tool, f"{name}-v{version}", (name, "LICENSE"))
                require(tool.extractfile(f"{name}-v{version}/{name}").read() == bundle.extractfile(f"{base}/{name}").read(),
                        f"Different {name} in primary bundle")
        require(bundle.extractfile(f"{base}/install.sh").read() == (out / "install.sh").read_bytes()
                == (ROOT / "scripts/install.sh").read_bytes(), "Installer mismatch")
        require(str(Path.home()).encode() + b"/" not in bundle.extractfile(f"{base}/prpl").read(), "Home path in CLI")
    verify_wasm_bundle(out / wasm, version, revision)
    print(f"Verified {len(assets)} checksums and {len(archives)} subjects at {revision}")


def verify_wasm_bundle(archive, version, revision):
    with tarfile.open(archive) as bundle:
        prefix = f"prpl-wasm-v{version}/"
        tracked = subprocess.check_output(
            ["git", "ls-tree", "-r", "--name-only", "-z", revision + ":site/ide"], cwd=ROOT, text=True
        )
        expected = {name: ROOT / "site/ide" / name for name in tracked.split("\0") if name}
        require("pkg/prpl_wasm_web_bg.wasm" in expected, "Missing committed WASM module")
        subprocess.run(["git", "diff", "--exit-code", "--quiet", revision, "--", "site/ide"], cwd=ROOT, check=True)
        expected["LICENSE"] = ROOT / "LICENSE"
        expected["libyaml-LICENSE"] = ROOT / "crates/prpl-backend-c11/vendor/libyaml/License"
        expected["UNICODE-LICENSE"] = ROOT / "crates/prpl-stdlib/src/iso/UNICODE-LICENSE"
        for entry in bundle:
            if entry.isdir():
                continue
            name = entry.name.removeprefix(prefix)
            require(entry.isfile() and entry.name.startswith(prefix) and name in expected, f"Unexpected WASM file {name}")
            data = bundle.extractfile(entry).read()
            require(data == expected.pop(name).read_bytes(), f"Stale WASM file {name}")
            if name.endswith(".wasm"):
                require(str(Path.home()).encode() + b"/" not in data, "Home path in WASM")
        require(not expected, f"Missing WASM entries: {list(expected)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("version")
    parser.add_argument("--compiler-sha256", required=True, help="Digest from the independent local compiler build")
    parser.add_argument("--tag", default=None, help="Optional release tag to verify against SLSA gitCommit")
    args = parser.parse_args()
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    verify(args.out, args.version, revision, args.compiler_sha256, tag=args.tag)
