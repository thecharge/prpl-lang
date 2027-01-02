"""Authenticate local preparation results outside the source and artifact trees."""

import argparse
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import secrets
import stat
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "qualification"
TRUST = Path.home() / ".local/state/prpl/qualification"
PREPUSH_SEAL_PURPOSE = "local-qualification-seal"
RECEIPT_AUTH_PURPOSE = "release-gate-receipt-v1"
RECEIPT_AUTH_PURPOSE_V3 = "prpl-release-v3"
PREPUSH_SEAL_NAME = "prepush-seal.json"
DEFAULT_RECEIPTS_REL = Path("target") / "delivery" / "release-receipts.jsonl"
EMPTY_EVIDENCE_ROOT = hashlib.sha256(b"").hexdigest()
PASSING_STATUSES = frozenset({"passed", "ok", "up-to-date"})
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
HEX128_RE = re.compile(r"^[0-9a-f]{128}$")
ZERO_TEST_KEYS = ("tests_executed", "executed_tests", "test_count", "cases_executed")


def _trust_dir() -> Path:
    return Path.home() / ".local/state/prpl/qualification"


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
    trust = _trust_dir()
    path = trust / "local.key"
    if create:
        trust.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = trust.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise PermissionError("Unsafe release trust directory")
    if create and not path.exists():
        with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "wb") as stream:
            stream.write(secrets.token_bytes(32))
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077 or info.st_size != 32:
        raise PermissionError("Unsafe release authentication key")
    return path.read_bytes()


def _receipt_body_for_auth(receipt: dict) -> dict:
    return {k: v for k, v in receipt.items() if k not in ("auth", "mac", "signature")}


def _openssl_bin() -> str:
    """Prefer Homebrew OpenSSL 3 on macOS (system /usr/bin/openssl is LibreSSL without -rawin)."""
    for candidate in (
        "/opt/homebrew/opt/openssl@3/bin/openssl",
        "/usr/local/opt/openssl@3/bin/openssl",
        "/opt/homebrew/opt/openssl/bin/openssl",
        "/usr/local/opt/openssl/bin/openssl",
    ):
        if Path(candidate).is_file():
            return candidate
    return "openssl"


def _ed25519_sign(message: bytes, private_key_pem: bytes) -> str:
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        key_path = base / "ed25519.key.pem"
        msg_path = base / "msg.bin"
        sig_path = base / "msg.sig"
        key_path.write_bytes(private_key_pem)
        msg_path.write_bytes(message)
        subprocess.run(
            [_openssl_bin(), "pkeyutl", "-sign", "-inkey", str(key_path), "-rawin", "-in", str(msg_path), "-out", str(sig_path)],
            check=True,
            capture_output=True,
        )
        return sig_path.read_bytes().hex()


def _ed25519_verify(message: bytes, signature_hex: str, pubkey_pem: bytes) -> bool:
    if not HEX128_RE.match(signature_hex):
        return False
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pub_path = base / "ed25519.pub.pem"
        msg_path = base / "msg.bin"
        sig_path = base / "msg.sig"
        pub_path.write_bytes(pubkey_pem)
        msg_path.write_bytes(message)
        sig_path.write_bytes(bytes.fromhex(signature_hex))
        proc = subprocess.run(
            [_openssl_bin(), "pkeyutl", "-verify", "-pubin", "-inkey", str(pub_path), "-rawin", "-in", str(msg_path), "-sigfile", str(sig_path)],
            capture_output=True,
        )
        return proc.returncode == 0


def _resolve_pinned_pubkey(pinned_pubkey_pem: bytes | None) -> bytes | None:
    if pinned_pubkey_pem is not None:
        return pinned_pubkey_pem
    env_path = os.environ.get("PRPL_RELEASE_ED25519_PUBKEY_PATH", "").strip()
    if env_path and Path(env_path).is_file():
        return Path(env_path).read_bytes()
    default_pub = _trust_dir() / "release-ed25519.pub.pem"
    if default_pub.is_file():
        return default_pub.read_bytes()
    return None


def _mldsa87_sign_with_prpl(message: bytes, sk_hex: str, prpl_bin: str | None = None) -> str:
    bin_path = prpl_bin or str(ROOT / "target" / "debug" / "prpl")
    if not Path(bin_path).is_file():
        bin_path = str(ROOT / "target" / "release" / "prpl")
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "sign.prpl"
        msg_hex = message.hex()
        src.write_text(
            f'use `std/pqc`\nlet s = pqc.mldsa87_sign(`{sk_hex}`, `{msg_hex}`, `prpl-release-v3`) or ``\nprint(s)\n',
            encoding="utf-8",
        )
        proc = subprocess.run([bin_path, "run", "--vm", str(src)], check=True, capture_output=True, text=True)
        return proc.stdout.strip().lower()


def _mldsa87_verify_with_prpl(
    message: bytes, signature_hex: str, pk_hex: str, prpl_bin: str | None = None
) -> bool:
    if len(signature_hex) != 4627 * 2 or len(pk_hex) != 2592 * 2:
        return False
    bin_path = prpl_bin or str(ROOT / "target" / "debug" / "prpl")
    if not Path(bin_path).is_file():
        bin_path = str(ROOT / "target" / "release" / "prpl")
    if not Path(bin_path).is_file():
        return False
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "verify.prpl"
        msg_hex = message.hex()
        src.write_text(
            f'use `std/pqc`\nlet ok = pqc.mldsa87_verify(`{pk_hex}`, `{msg_hex}`, `{signature_hex}`, `prpl-release-v3`) or false\nprint(ok)\n',
            encoding="utf-8",
        )
        proc = subprocess.run([bin_path, "run", "--vm", str(src)], capture_output=True, text=True)
        return proc.returncode == 0 and proc.stdout.strip().lower() == "true"


def sign_gate_receipt(
    receipt: dict,
    *,
    auth_mode: str = "local",
    key: bytes | None = None,
    private_key_pem: bytes | None = None,
    pubkey_pem: bytes | None = None,
    pqc_sk_hex: str | None = None,
    pqc_pk_hex: str | None = None,
    pqc_sign_fn=None,
) -> dict:
    body = _receipt_body_for_auth(receipt)
    signed = dict(body)
    if auth_mode == "local":
        mac = authenticate(key if key is not None else private_key(True), RECEIPT_AUTH_PURPOSE, body)
        signed["auth"] = {"mode": "local", "algorithm": "local-hmac-sha256", "mac": mac}
        return signed
    if auth_mode == "portable":
        if private_key_pem is None or pubkey_pem is None:
            raise ValueError("Portable ed25519 signing requires private_key_pem and pubkey_pem")
        sig = _ed25519_sign(encode([RECEIPT_AUTH_PURPOSE, body]), private_key_pem)
        signed["auth"] = {
            "mode": "portable",
            "algorithm": "ed25519",
            "pubkey_sha256": hashlib.sha256(pubkey_pem).hexdigest(),
            "signature": sig,
        }
        return signed
    if auth_mode == "portable-pqc":
        if private_key_pem is None or pubkey_pem is None or not pqc_pk_hex:
            raise ValueError("Portable PQC dual signing requires Ed25519 PEMs and pqc_pk_hex")
        payload = encode([RECEIPT_AUTH_PURPOSE_V3, body])
        ed_sig = _ed25519_sign(payload, private_key_pem)
        if pqc_sign_fn is not None:
            pq_sig = str(pqc_sign_fn(payload)).strip().lower()
        elif pqc_sk_hex:
            pq_sig = _mldsa87_sign_with_prpl(payload, pqc_sk_hex)
        else:
            raise ValueError("Portable PQC dual signing requires pqc_sk_hex or pqc_sign_fn")
        signed["auth"] = {
            "mode": "portable-pqc",
            "format_version": RECEIPT_AUTH_PURPOSE_V3,
            "algorithm": "ed25519+mldsa87",
            "pubkey_sha256": hashlib.sha256(pubkey_pem).hexdigest(),
            "signature": ed_sig,
            "pqc_algorithm": "ml-dsa-87",
            "pqc_pubkey_sha256": hashlib.sha256(pqc_pk_hex.strip().lower().encode("ascii")).hexdigest(),
            "pqc_public_key": pqc_pk_hex.strip().lower(),
            "pqc_signature": pq_sig,
        }
        return signed
    raise ValueError(f"Unsupported receipt auth_mode: {auth_mode}")


def _verify_local_hmac(auth: dict, body: dict, key: bytes | None) -> tuple[bool, str]:
    mac = str(auth.get("mac") or "").strip().lower()
    if not SHA256_RE.match(mac):
        return False, "invalid local-hmac-sha256 mac format"
    try:
        secret = key if key is not None else private_key(False)
    except (OSError, PermissionError) as exc:
        return False, f"cannot load local trust key: {exc}"
    expected = authenticate(secret, RECEIPT_AUTH_PURPOSE, body)
    if not hmac.compare_digest(mac, expected):
        return False, "local-hmac-sha256 verification failed"
    return True, ""


def _verify_portable_ed25519(auth: dict, body: dict, pinned_pubkey_pem: bytes | None) -> tuple[bool, str]:
    pub = _resolve_pinned_pubkey(pinned_pubkey_pem)
    if pub is None:
        return False, "missing pinned ed25519 public key"
    expected_pub_sha = hashlib.sha256(pub).hexdigest()
    if str(auth.get("pubkey_sha256") or "").strip().lower() != expected_pub_sha:
        return False, "ed25519 pubkey_sha256 does not match pinned key"
    sig = str(auth.get("signature") or "").strip().lower()
    if not _ed25519_verify(encode([RECEIPT_AUTH_PURPOSE, body]), sig, pub):
        return False, "ed25519 signature verification failed"
    return True, ""


def _verify_pqc_half(
    auth: dict, payload: bytes, pinned_pqc_pubkey_hex: str | None, pqc_verify_fn
) -> tuple[bool, str]:
    pq_pk = str(auth.get("pqc_public_key") or "").strip().lower()
    pq_sig = str(auth.get("pqc_signature") or "").strip().lower()
    if not pq_pk or not pq_sig:
        return False, "missing ML-DSA-87 public key or signature in dual-sig"
    if pinned_pqc_pubkey_hex is not None and pq_pk != pinned_pqc_pubkey_hex.strip().lower():
        return False, "ML-DSA-87 public key does not match pinned PQC key"
    if str(auth.get("pqc_pubkey_sha256") or "").strip().lower() != hashlib.sha256(pq_pk.encode("ascii")).hexdigest():
        return False, "ML-DSA-87 pqc_pubkey_sha256 mismatch"
    verifier = pqc_verify_fn or _mldsa87_verify_with_prpl
    if not bool(verifier(payload, pq_sig, pq_pk)):
        return False, "ML-DSA-87 signature verification failed in dual-sig"
    return True, ""


def _verify_portable_pqc(
    auth: dict,
    body: dict,
    pinned_pubkey_pem: bytes | None,
    pinned_pqc_pubkey_hex: str | None = None,
    pqc_verify_fn=None,
) -> tuple[bool, str]:
    pub = _resolve_pinned_pubkey(pinned_pubkey_pem)
    if pub is None:
        return False, "missing pinned ed25519 public key"
    if str(auth.get("pubkey_sha256") or "").strip().lower() != hashlib.sha256(pub).hexdigest():
        return False, "ed25519 pubkey_sha256 does not match pinned key"
    payload = encode([RECEIPT_AUTH_PURPOSE_V3, body])
    ed_sig = str(auth.get("signature") or "").strip().lower()
    if not _ed25519_verify(payload, ed_sig, pub):
        return False, "ed25519 signature verification failed in dual-sig"
    return _verify_pqc_half(auth, payload, pinned_pqc_pubkey_hex, pqc_verify_fn)


def verify_gate_receipt_auth(
    receipt: dict,
    *,
    auth_mode: str | None = None,
    key: bytes | None = None,
    pinned_pubkey_pem: bytes | None = None,
    pinned_pqc_pubkey_hex: str | None = None,
    pqc_verify_fn=None,
) -> tuple[bool, str]:
    auth = receipt.get("auth")
    if not isinstance(auth, dict):
        return False, "missing cryptographic auth envelope"
    mode = str(auth.get("mode") or "").strip().lower()
    alg = str(auth.get("algorithm") or "").strip().lower()
    if auth_mode is not None and mode != auth_mode:
        return False, f"unexpected auth_mode '{mode}' (expected '{auth_mode}')"
    body = _receipt_body_for_auth(receipt)
    if mode == "local" and alg == "local-hmac-sha256":
        return _verify_local_hmac(auth, body, key)
    if mode == "portable" and alg == "ed25519":
        return _verify_portable_ed25519(auth, body, pinned_pubkey_pem)
    if mode == "portable-pqc" and alg == "ed25519+mldsa87":
        return _verify_portable_pqc(auth, body, pinned_pubkey_pem, pinned_pqc_pubkey_hex, pqc_verify_fn)
    return False, f"unsupported receipt auth mode/algorithm '{mode}/{alg}'"


def _validate_single_seal_receipt(
    rec: dict,
    task: str,
    seen_verifiers: dict[str, str],
) -> list[str]:
    errors: list[str] = []
    code = rec.get("exit_code")
    if isinstance(code, bool) or not isinstance(code, int) or code != 0:
        errors.append(f"{task}: missing or non-zero exit_code ({code!r})")
    status = str(rec.get("status") or rec.get("task_status") or "").strip().lower()
    if status not in PASSING_STATUSES:
        errors.append(f"{task}: missing or non-passing status '{status}'")
    out_sha = str(rec.get("output_sha256") or "").strip()
    if not SHA256_RE.match(out_sha):
        errors.append(f"{task}: missing or invalid 64-hex output_sha256")
    verifier = str(rec.get("verifier_digest") or "").strip()
    if not SHA256_RE.match(verifier):
        errors.append(f"{task}: missing or invalid 64-hex verifier_digest")
    elif verifier in seen_verifiers and seen_verifiers[verifier] != task:
        errors.append(f"{task}: duplicate verifier_digest shared with '{seen_verifiers[verifier]}'")
    else:
        seen_verifiers[verifier] = task
    return errors


def _validate_seal_zero_tests(rec: dict, task: str) -> list[str]:
    errors: list[str] = []
    for zkey in ZERO_TEST_KEYS:
        if zkey not in rec or rec[zkey] is None:
            continue
        val = rec[zkey]
        if isinstance(val, bool) or not isinstance(val, int) or val <= 0:
            errors.append(f"{task}: zero or invalid executed tests ({zkey}={val!r})")
    return errors


def validate_receipts_for_seal(
    receipts: list[dict],
    *,
    require_auth: bool = True,
    auth_mode: str | None = None,
    key: bytes | None = None,
    pinned_pubkey_pem: bytes | None = None,
) -> list[str]:
    errors: list[str] = []
    seen_verifiers: dict[str, str] = {}
    for idx, rec in enumerate(receipts):
        if not isinstance(rec, dict):
            errors.append(f"receipt[{idx}]: expected JSON object")
            continue
        task = str(rec.get("task") or rec.get("kind") or f"receipt[{idx}]").strip()
        errors.extend(_validate_single_seal_receipt(rec, task, seen_verifiers))
        errors.extend(_validate_seal_zero_tests(rec, task))
        if require_auth:
            ok, reason = verify_gate_receipt_auth(rec, auth_mode=auth_mode, key=key, pinned_pubkey_pem=pinned_pubkey_pem)
            if not ok:
                errors.append(f"{task}: {reason}")
    return errors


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


def _extract_receipt_rows(parsed: object) -> list[dict]:
    if isinstance(parsed, list):
        return [r for r in parsed if isinstance(r, dict)]
    if isinstance(parsed, dict) and isinstance(parsed.get("receipts"), list):
        return [r for r in parsed["receipts"] if isinstance(r, dict)]
    return [parsed] if isinstance(parsed, dict) else []


def _load_receipt_entries(path: Path) -> list[dict]:
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Expected regular evidence receipts file: {path}")
    raw = path.read_text(encoding="utf-8").strip()
    if not raw:
        return []
    try:
        return _extract_receipt_rows(json.loads(raw))
    except json.JSONDecodeError:
        rows = [json.loads(line) for line in raw.splitlines() if line.strip()]
        return [r for r in rows if isinstance(r, dict)]


def compute_evidence_root(receipts: list[dict]) -> tuple[str, int]:
    if not receipts:
        return EMPTY_EVIDENCE_ROOT, 0
    leaves = sorted(fingerprint(item) for item in receipts)
    level = [hashlib.sha256(f"leaf:{leaf}".encode("utf-8")).hexdigest() for leaf in leaves]
    while len(level) > 1:
        if len(level) % 2 == 1:
            level.append(level[-1])
        level = [
            hashlib.sha256(f"node:{level[i]}:{level[i + 1]}".encode("utf-8")).hexdigest()
            for i in range(0, len(level), 2)
        ]
    return level[0], len(leaves)


def _resolve_evidence_binding(root: Path, receipts_path: Path | None) -> tuple[str, int]:
    target = receipts_path
    if target is None:
        default_path = root / DEFAULT_RECEIPTS_REL
        if default_path.is_file() and not default_path.is_symlink():
            target = default_path
    if target is None:
        return EMPTY_EVIDENCE_ROOT, 0
    receipts = _load_receipt_entries(target)
    if receipts:
        errors = validate_receipts_for_seal(receipts, require_auth=True)
        if errors:
            raise ValueError("Invalid or unauthenticated release gate receipts: " + "; ".join(errors))
    return compute_evidence_root(receipts)


def qualification_payload(
    root: Path,
    commit: str,
    candidate: Path,
    receipts_path: Path | None = None,
) -> dict:
    head = _assert_clean_commit(root, commit)
    tree = _git_output(root, "rev-parse", "HEAD^{tree}")
    version_file = root / "VERSION"
    version = version_file.read_text(encoding="utf-8").strip() if version_file.is_file() else ""
    evidence_root, gate_count = _resolve_evidence_binding(root, receipts_path)
    return {
        "commit": head,
        "tree": tree,
        "candidate_sha256": digest(candidate),
        "version": version,
        "evidence_root_sha256": evidence_root,
        "evidence_gate_count": gate_count,
    }


def write_qualification_seal(
    root: Path,
    commit: str,
    candidate: Path,
    seal_path: Path | None = None,
    receipts_path: Path | None = None,
) -> Path:
    target = seal_path or default_seal_path(root)
    payload = qualification_payload(root, commit, candidate, receipts_path=receipts_path)
    seal(target, PREPUSH_SEAL_PURPOSE, payload)
    return target


def verify_qualification_seal(
    root: Path,
    commit: str,
    candidate: Path,
    seal_path: Path | None = None,
    receipts_path: Path | None = None,
) -> dict:
    target = seal_path or default_seal_path(root)
    if not target.is_file():
        raise ValueError(f"Missing local qualification seal: {target}")
    expected = qualification_payload(root, commit, candidate, receipts_path=receipts_path)
    actual = load(target, PREPUSH_SEAL_PURPOSE)
    if actual != expected:
        raise ValueError("Local qualification seal does not match proposed commit, candidate, or evidence root")
    return actual


def _parse_cli(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Seal or verify authenticated local qualification receipts.")
    parser.add_argument("action", choices=("seal", "verify"))
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--commit", default="")
    parser.add_argument("--candidate", type=Path, default=None)
    parser.add_argument("--seal", type=Path, default=None)
    parser.add_argument("--receipts", type=Path, default=None)
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_cli(argv)
    root = args.root.resolve()
    candidate = (args.candidate or (root / "target" / "release" / "prpl")).resolve()
    receipts_path = args.receipts.resolve() if args.receipts is not None else None
    try:
        if args.action == "seal":
            path = write_qualification_seal(root, args.commit, candidate, args.seal, receipts_path=receipts_path)
            print(f"Sealed qualification receipt: {path}")
            return 0
        payload = verify_qualification_seal(root, args.commit, candidate, args.seal, receipts_path=receipts_path)
        print(f"Verified qualification seal for {payload['commit']}")
        return 0
    except (ValueError, PermissionError, OSError, KeyError, json.JSONDecodeError, subprocess.CalledProcessError) as exc:
        print(f"Qualification seal {args.action} failed: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
