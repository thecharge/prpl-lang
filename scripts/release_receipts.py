"""Authenticate local preparation results outside the source and artifact trees."""

import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import stat
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "qualification"
TRUST = Path.home() / ".local/state/prpl/qualification"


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
