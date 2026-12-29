"""Authenticate local preparation results outside the source and artifact trees."""

import argparse
import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import stat
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "qualification"
TRUST = Path.home() / ".local/state/prpl/qualification"
PREPUSH_SEAL_PURPOSE = "local-qualification-seal"
PREPUSH_SEAL_NAME = "prepush-seal.json"


def digest(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected regular file: {path}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def fingerprint(value):
    return hashlib.sha256(encode(value)).hexdigest()


def private_key(create):
    path = TRUST / "local.key"
    if create:
        TRUST.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = TRUST.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise PermissionError("Unsafe release trust directory")
    if create and not path.exists():
        with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb") as stream:
            stream.write(secrets.token_bytes(32))
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077 or info.st_size != 32:
        raise PermissionError("Unsafe release authentication key")
    return path.read_bytes()


def authenticate(key, purpose, payload):
    return hmac.digest(key, encode([purpose, payload]), "sha256").hex()


def seal(path, purpose, payload):
    tag = authenticate(private_key(True), purpose, payload)
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as stream:
        stream.write(encode({"payload": payload, "mac": tag}))
    os.replace(stream.name, path)


def load(path, purpose):
    if path.is_symlink():
        raise ValueError("Unexpected qualification symlink")
    receipt = json.loads(path.read_bytes())
    payload = receipt["payload"]
    expected = authenticate(private_key(False), purpose, payload)
    if not hmac.compare_digest(receipt["mac"], expected):
        raise ValueError("Invalid local qualification signature")
    return payload


def _git_output(root: Path, *args: str) -> str:
    proc = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, check=True)
    return proc.stdout.strip()


def default_seal_path(root: Path) -> Path:
    override = os.environ.get("PRPL_QUALIFICATION_SEAL", "").strip()
    return Path(override) if override else root / "target" / "qualification" / PREPUSH_SEAL_NAME


def _assert_clean_commit(root: Path, expected_commit: str) -> str:
    status = _git_output(root, "status", "--porcelain")
    if status:
        raise ValueError("Local qualification requires a clean working tree")
    head = _git_output(root, "rev-parse", "HEAD")
    if expected_commit and head != expected_commit:
        raise ValueError(f"Commit mismatch: expected {expected_commit}, got {head}")
    return head


def qualification_payload(root: Path, commit: str, candidate: Path) -> dict:
    head = _assert_clean_commit(root, commit)
    tree = _git_output(root, "rev-parse", "HEAD^{tree}")
    version_file = root / "VERSION"
    version = version_file.read_text(encoding="utf-8").strip() if version_file.is_file() else ""
    return {
        "commit": head,
        "tree": tree,
        "candidate_sha256": digest(candidate),
        "version": version,
    }


def write_qualification_seal(root: Path, commit: str, candidate: Path, seal_path: Path | None = None) -> Path:
    target = seal_path or default_seal_path(root)
    payload = qualification_payload(root, commit, candidate)
    seal(target, PREPUSH_SEAL_PURPOSE, payload)
    return target


def verify_qualification_seal(root: Path, commit: str, candidate: Path, seal_path: Path | None = None) -> dict:
    target = seal_path or default_seal_path(root)
    if not target.is_file():
        raise ValueError(f"Missing local qualification seal: {target}")
    expected = qualification_payload(root, commit, candidate)
    actual = load(target, PREPUSH_SEAL_PURPOSE)
    if actual != expected:
        raise ValueError("Local qualification seal does not match proposed commit or candidate")
    return actual


def _parse_cli(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Seal or verify authenticated local qualification receipts.")
    parser.add_argument("action", choices=("seal", "verify"))
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--commit", default="")
    parser.add_argument("--candidate", type=Path, default=None)
    parser.add_argument("--seal", type=Path, default=None)
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_cli(argv)
    root = args.root.resolve()
    candidate = (args.candidate or (root / "target" / "release" / "prpl")).resolve()
    try:
        if args.action == "seal":
            path = write_qualification_seal(root, args.commit, candidate, args.seal)
            print(f"Sealed qualification receipt: {path}")
            return 0
        payload = verify_qualification_seal(root, args.commit, candidate, args.seal)
        print(f"Verified qualification seal for {payload['commit']}")
        return 0
    except (ValueError, PermissionError, OSError, KeyError, json.JSONDecodeError, subprocess.CalledProcessError) as exc:
        print(f"Qualification seal {args.action} failed: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
