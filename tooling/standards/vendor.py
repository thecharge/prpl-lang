"""Verify the exact distribution before applying a vendor complexity exception."""

import hashlib
import re
from pathlib import Path
import subprocess


WEB_VENDOR = Path("web/vendor")
NATIVE_YAML = Path("crates/prpl-backend-c11/vendor/libyaml")


def fingerprint(paths, read):
    digest = hashlib.sha256()
    for path in sorted(paths):
        digest.update(path.encode() + b"\0")
        digest.update(hashlib.sha256(read(path)).digest())
    return digest.hexdigest()


def verified_files(packages, files, read, require_all=True):
    verified = set()
    for package in packages:
        scope = Path(package["scope"])
        allowed = scope == NATIVE_YAML or (scope.parent == WEB_VENDOR and scope.name != "..")
        if not allowed or not all(
            package.get(key, "").strip() for key in ("supplier", "version", "reason", "verification")
        ):
            raise ValueError(f"Incomplete vendor complexity decision for {scope}")
        if not re.fullmatch(r"[a-f0-9]{64}", package.get("sha256", "")):
            raise ValueError(f"Missing vendor fingerprint for {scope}")
        owned = {path for path in files if Path(path).is_relative_to(scope)}
        if (owned or require_all) and fingerprint(owned, read) != package["sha256"]:
            raise ValueError(f"Vendor contents changed. Review the complexity exception for {scope}.")
        verified.update(owned)
    return verified


def verified_git_files(packages, staged, require_all=True):
    options = ["--cached"] if staged else ["--cached", "--others", "--exclude-standard"]
    raw = subprocess.check_output(["git", "ls-files", "-z", *options, "--", WEB_VENDOR, NATIVE_YAML])
    paths = [path.decode() for path in raw.split(b"\0") if path]
    if staged:
        deleted = subprocess.check_output(
            ["git", "diff", "--cached", "--no-renames", "--diff-filter=D", "--name-only", "-z", "--", WEB_VENDOR, NATIVE_YAML]
        )
        removed = [Path(path.decode()) for path in deleted.split(b"\0") if path]
        for package in packages:
            scope = package["scope"]
            if any(path.is_relative_to(scope) for path in removed) and not any(
                Path(path).is_relative_to(scope) for path in paths
            ):
                raise ValueError(f"Vendor contents changed. Review the removal of {scope}.")

        def read(path):
            return subprocess.check_output(["git", "show", f":{path}"])
    else:
        def read(path):
            return Path(path).read_bytes()
    return verified_files(packages, paths, read, require_all=require_all and not staged)
