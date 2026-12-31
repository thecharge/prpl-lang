"""Publish only missing release assets after checking every existing digest."""

import argparse
import json
from pathlib import Path
import subprocess

from verify_release_assets import digest


def inventory(directory):
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError(f"Expected a release directory at {directory}")
    files = sorted(directory.iterdir())
    if not files or any(path.is_symlink() or not path.is_file() for path in files):
        raise ValueError(f"Unexpected release contents in {directory}")
    return {path.name: "sha256:" + digest(path) for path in files}


def retain(verified, destination):
    destination.parent.mkdir(exist_ok=True, parents=True)
    try:
        verified.rename(destination)
    except OSError:
        if not destination.exists() or inventory(destination) != inventory(verified):
            raise ValueError(f"Existing release files differ at {destination}") from None


def missing(release, tag, local):
    if release["tag_name"] != tag or release["draft"] or release["prerelease"] != ("-" in tag):
        raise ValueError("Existing release has a different tag or publication state")
    seen = set()
    for asset in release["assets"]:
        name = asset["name"]
        if name in seen or name not in local or asset.get("digest") != local[name]:
            raise ValueError(f"Existing release asset differs: {name}")
        seen.add(name)
    return sorted(local.keys() - seen)


def fetch_release(tag):
    response = subprocess.run(["gh", "api", f"repos/thecharge/prpl-lang/releases/tags/{tag}"],
                              capture_output=True, text=True, timeout=60)
    if response.returncode:
        # GitHub returns structured error JSON. Authentication or network failures must stop the release.
        try:
            status = json.loads(response.stdout).get("status")
        except (ValueError, AttributeError):
            status = None
        if status in ("404", 404):
            return None
        raise RuntimeError(f"Cannot read release {tag}: {response.stderr.strip()}")
    return json.loads(response.stdout)


def verify_tag_provenance(directory, tag, root=None):
    slsa_files = sorted(directory.glob("*.slsa.intoto.jsonl"))
    if not slsa_files:
        return
    repo_root = root or Path(__file__).resolve().parents[1]
    tag_probe = subprocess.run(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if tag_probe.returncode != 0:
        raise ValueError(f"Release tag {tag} does not resolve to a commit")
    tag_commit = tag_probe.stdout.strip()
    for slsa_path in slsa_files:
        statement = json.loads(slsa_path.read_text(encoding="utf-8"))
        slsa_commit = (
            statement.get("predicate", {})
            .get("buildDefinition", {})
            .get("externalParameters", {})
            .get("gitCommit", "")
        )
        if slsa_commit != tag_commit:
            raise ValueError(
                f"Tag {tag} commit {tag_commit} does not match SLSA gitCommit {slsa_commit} in {slsa_path.name}"
            )


def publish(directory, tag, notes, fetch=fetch_release, execute=subprocess.check_call):
    local = inventory(directory)
    verify_tag_provenance(directory, tag)
    existing = fetch(tag)
    if existing is None:
        args = ["gh", "release", "create", tag, "--verify-tag", "--title", f"PRPL {tag}", "--notes-file", notes]
        if "-" in tag:
            args.append("--prerelease")
        execute([*args, *(directory / name for name in sorted(local))])
    else:
        absent = missing(existing, tag, local)
        if absent:
            execute(["gh", "release", "upload", tag, *(directory / name for name in absent)])
    result = fetch(tag)
    if result is None or missing(result, tag, local):
        raise ValueError("Uploaded asset inventory is incomplete")
    print(f"Verified all {len(local)} release asset digests")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    local = sub.add_parser("retain")
    local.add_argument("verified", type=Path)
    local.add_argument("destination", type=Path)
    remote = sub.add_parser("publish")
    remote.add_argument("directory", type=Path)
    remote.add_argument("tag")
    remote.add_argument("notes", type=Path)
    args = parser.parse_args()
    if args.action == "retain":
        retain(args.verified, args.destination)
    else:
        publish(args.directory, args.tag, args.notes)
