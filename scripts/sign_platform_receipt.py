#!/usr/bin/env python3
"""Sign and verify a per-platform prpl-release-v3 dual-signature receipt (Ed25519 + ML-DSA-87)."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import release_receipts as rr  # noqa: E402


def resolve_prpl_bin(stage_dir: str, bin_ext: str) -> str:
    """Resolve the staged prpl binary path natively across Linux, macOS, and Windows."""
    candidate = (Path(stage_dir) / f"prpl{bin_ext}").resolve()
    if not candidate.is_file():
        raise FileNotFoundError(f"staged prpl binary not found: {candidate}")
    return str(candidate)


def collect_checksums(work_dir: Path, asset_target: str, tag: str, archive_name: str) -> dict[str, str]:
    """Compute SHA-256 digests for the release archive and companion metadata files."""
    files = [
        archive_name,
        f"prpl-{tag}-{asset_target}.sbom.cdx.json",
        f"prpl-{asset_target}.cbom.cdx.json",
        f"prpl-{asset_target}.evidence.json",
    ]
    checksums: dict[str, str] = {}
    for name in files:
        path = work_dir / name
        if not path.is_file():
            raise FileNotFoundError(f"required release artifact missing: {path}")
        checksums[name] = hashlib.sha256(path.read_bytes()).hexdigest()
    return checksums


def generate_ephemeral_keys(base: Path, prpl_bin: str) -> tuple[bytes, bytes, str, str]:
    """Generate an ephemeral Ed25519 keypair via openssl and ML-DSA-87 keypair via prpl VM."""
    openssl = rr._openssl_bin()
    ed_priv = base / "ed25519.key.pem"
    ed_pub = base / "ed25519.pub.pem"
    subprocess.run([openssl, "genpkey", "-algorithm", "ED25519", "-out", str(ed_priv)], check=True)
    subprocess.run([openssl, "pkey", "-in", str(ed_priv), "-pubout", "-out", str(ed_pub)], check=True)
    seed = secrets.token_hex(32)
    kg = base / "keygen.prpl"
    kg.write_text(
        f"use `std/pqc`\n"
        f"let k = pqc.mldsa87_keygen(`{seed}`) or {{ pk: ``, sk: `` }}\n"
        f"print(k.pk)\n"
        f"print(k.sk)\n",
        encoding="utf-8",
    )
    proc = subprocess.run([prpl_bin, "run", "--vm", str(kg)], check=True, capture_output=True, text=True)
    lines = [ln.strip().lower() for ln in proc.stdout.splitlines() if ln.strip()]
    if len(lines) < 2:
        raise RuntimeError(f"ML-DSA-87 keygen returned unexpected output: {proc.stdout!r}")
    return ed_priv.read_bytes(), ed_pub.read_bytes(), lines[0], lines[1]


def sign_and_verify_receipt(
    stage_dir: str,
    asset_target: str,
    tag: str,
    bin_ext: str,
    archive_path: str,
) -> Path:
    """Create, dual-sign, verify, and write prpl-{asset_target}.release-v3.sig.json."""
    prpl_bin = resolve_prpl_bin(stage_dir, bin_ext)
    archive = Path(archive_path)
    work_dir = archive.parent
    checksums = collect_checksums(work_dir, asset_target, tag, archive.name)
    receipt = {
        "format": "prpl-release-v3",
        "tag": tag,
        "target": asset_target,
        "checksums": checksums,
        "status": "passed",
        "exit_code": 0,
    }
    with tempfile.TemporaryDirectory(prefix="prpl_sign_") as td:
        ed_priv, ed_pub, pq_pk, pq_sk = generate_ephemeral_keys(Path(td), prpl_bin)
        signed = rr.sign_gate_receipt(
            receipt,
            auth_mode="portable-pqc",
            private_key_pem=ed_priv,
            pubkey_pem=ed_pub,
            pqc_pk_hex=pq_pk,
            pqc_sign_fn=lambda payload: rr._mldsa87_sign_with_prpl(payload, pq_sk, prpl_bin=prpl_bin),
        )
        ok, reason = rr.verify_gate_receipt_auth(
            signed,
            auth_mode="portable-pqc",
            pinned_pubkey_pem=ed_pub,
            pinned_pqc_pubkey_hex=pq_pk,
            pqc_verify_fn=lambda payload, sig, pk: rr._mldsa87_verify_with_prpl(
                payload, sig, pk, prpl_bin=prpl_bin
            ),
        )
        if not ok:
            raise RuntimeError(f"prpl-release-v3 dual-sig verification failed: {reason}")
    out_path = work_dir / f"prpl-{asset_target}.release-v3.sig.json"
    out_path.write_text(json.dumps(signed, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return out_path


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 5:
        print(
            "usage: sign_platform_receipt.py <stage_dir> <asset_target> <tag> <bin_ext> <archive_path>",
            file=sys.stderr,
        )
        return 2
    out_path = sign_and_verify_receipt(*args)
    print(f"Signed and verified {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
