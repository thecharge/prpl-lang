"""Bind a complete local rehearsal to the distribution that passed it."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

from compare_release_stages import read_run
from release_publication import inventory
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal
from site_verification import identity
from verify_release_assets import verify

PURPOSE = "release-rehearsal"
LIVE_PURPOSE = "release-live"
REPORTS = ("stages.json", "distribution.json", "cleanup.json", "candidate.json")
EPHEMERAL = {
    "PRPL_RELEASE_ID",
    "PRPL_RELEASE_EVIDENCE",
    "PRPL_RELEASE_VERIFIED_VERSION",
    "INSTA_PENDING_DIR",
    "PATH",
    "TMPDIR",
    "_",
    "SHLVL",
    "OLDPWD",
}
TOOLS = (
    "cargo", "cargo-mutants", "cargo-nextest", "cargo-deny", "rustc", "rustfmt",
    "clippy-driver", "rustdoc", "cc", "c++", "zig", "clang", "node", "npm", "python3",
    "bash", "git", "tar", "gzip", "sha256sum", "docker", "gitleaks", "vale", "uv",
    "wasm-bindgen", "wasm-opt", "z3", "cvc5", "carcara", "quint", "cbmc", "mull-runner",
    "openspec", "wasmtime", "google-chrome", "chromium", "qemu-aarch64", "qemu-riscv64",
)


def tools():
    result = {}
    for name in TOOLS:
        location = shutil.which(name)
        result[name] = [digest(Path(location).resolve(strict=True))] if location else None
    for name in ("cargo", "rustc"):
        result[name].append(subprocess.check_output([name, "-vV"], text=True))
    return result


def inputs(version):
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=all"], cwd=ROOT):
        raise ValueError("Rehearsal requires a clean checkout")
    source = identity(ROOT)
    revision = source["commit"]
    environment = {
        key: value
        for key, value in os.environ.items()
        if key not in EPHEMERAL
        and not key.startswith("ANTIGRAVITY_")
        and not key.startswith("GIT_")
    }
    return {
        "commit": revision, "version": version, "source": fingerprint(source),
        "tools": fingerprint(tools()), "environment": fingerprint(environment),
        "mutations": digest(CACHE / "rust-mutations" / revision / "verified.json"),
    }


def retained(candidate):
    return ROOT / "dist/rehearsals" / ("v" + candidate["version"]) / candidate["commit"]


def report_hashes(folder):
    return {name: digest(folder / name) for name in REPORTS}


def record(folder, candidate, compiler):
    initial = json.loads((folder / "inputs.json").read_text())
    if initial != candidate:
        raise ValueError("Distribution inputs changed during verification")
    path = retained(candidate)
    assets = inventory(path)
    verify(path, candidate["version"], candidate["commit"], compiler)
    if inventory(path) != assets:
        raise ValueError("Distribution changed during verification")
    result = dict(inputs=candidate, compiler=compiler, assets=assets)
    (folder / "candidate.json").write_text(json.dumps(result, sort_keys=True))


def finish(folder):
    """Called by the supervisor only after its own successful cleanup."""
    revision, _, _ = read_run(folder)
    candidate = json.loads((folder / "candidate.json").read_text())
    if candidate["inputs"]["commit"] != revision:
        raise ValueError("Distribution report has a different revision")
    payload = dict(folder=folder.name, reports=report_hashes(folder), candidate=candidate)
    seal(CACHE / PURPOSE / (revision + ".json"), PURPOSE, payload)


def validated(candidate):
    revision = candidate["commit"]
    signed = load(CACHE / PURPOSE / (revision + ".json"), PURPOSE)
    folder = ROOT / "target/delivery" / signed["folder"]
    if folder.is_symlink() or signed["reports"] != report_hashes(folder):
        raise ValueError("Rehearsal evidence changed")
    observed, _, _ = read_run(folder)
    evidence = signed["candidate"]
    if observed != revision or evidence["inputs"] != candidate:
        raise ValueError("Rehearsal does not match these release inputs")
    path = retained(candidate)
    if inventory(path) != evidence["assets"]:
        raise ValueError("Retained rehearsal bytes changed")
    verify(path, candidate["version"], revision, evidence["compiler"])
    return evidence


def reuse(candidate, output, compiler):
    evidence = verify_any(candidate)
    src = Path(evidence["dist"]) if "dist" in evidence else retained(candidate)
    shutil.copytree(src, output, symlinks=True)
    if inventory(output) != evidence["assets"]:
        raise ValueError("Distribution changed while copying")
    compiler.write_text(evidence["compiler"] + "\n")
    print("Reused the authenticated eleven-stage distribution receipt for", candidate["commit"])


def seal_live(folder, candidate, compiler, dist_dir):
    """Seal an authenticated live Stage 3-4 distribution receipt for pre-push verification."""
    initial = json.loads((folder / "inputs.json").read_text())
    if initial != candidate:
        raise ValueError("Distribution inputs changed during live verification")
    assets = inventory(dist_dir)
    verify(dist_dir, candidate["version"], candidate["commit"], compiler)
    if inventory(dist_dir) != assets:
        raise ValueError("Distribution changed during live verification")
    payload = dict(inputs=candidate, compiler=compiler, assets=assets, dist=str(dist_dir))
    seal(CACHE / LIVE_PURPOSE / (candidate["commit"] + ".json"), LIVE_PURPOSE, payload)


def validated_live(candidate):
    revision = candidate["commit"]
    signed = load(CACHE / LIVE_PURPOSE / (revision + ".json"), LIVE_PURPOSE)
    if signed["inputs"] != candidate:
        raise ValueError("Live distribution receipt does not match these release inputs")
    dist_dir = Path(signed["dist"])
    if inventory(dist_dir) != signed["assets"]:
        raise ValueError("Live distribution bytes changed")
    verify(dist_dir, candidate["version"], revision, signed["compiler"])
    return signed


def verify_any(candidate):
    """Accept either a sealed dry-run rehearsal or a sealed live Stage 3-4 receipt."""
    try:
        return validated(candidate)
    except (FileNotFoundError, ValueError):
        return validated_live(candidate)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("start", "record", "seal-live", "verify", "reuse"))
    parser.add_argument("version")
    parser.add_argument("--folder", type=Path)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--dist", type=Path)
    args = parser.parse_args()
    current = inputs(args.version)
    if args.action == "start":
        (args.folder / "inputs.json").write_text(json.dumps(current))
    elif args.action == "record":
        record(args.folder, current, args.compiler.read_text().strip())
    elif args.action == "seal-live":
        seal_live(args.folder, current, args.compiler.read_text().strip(), args.dist)
    elif args.action == "verify":
        verify_any(current)
    else:
        reuse(current, args.folder, args.compiler)
