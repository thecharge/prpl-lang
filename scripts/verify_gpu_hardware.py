#!/usr/bin/env python3
"""Opt-in Tier-3 real-hardware GPU smoke runner (`Task 9.1e`).

Supports local NVIDIA CUDA, AMD ROCm, Apple Silicon Metal, and Modal T4 (`--provider modal`).
Never invoked on pull_request; fails closed when the requested hardware provider is absent,
when compilation or execution fails, or when GPU output diverges from the PRPL VM reference.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
from typing import Callable

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "benchmarks/gpu_compute/hardware_receipt.json"
DEFAULT_WORKLOAD = ROOT / "examples/13_gpu_kernel.prpl"
REQUIRED_KEYS = (
    "schema_version",
    "provider",
    "dry_run",
    "status",
    "device",
    "kernels",
    "vm_parity",
    "parity_verified",
    "vm_output_sha256",
    "gpu_output_sha256",
    "output_digest",
    "gpu_artifact_sha256",
    "generated_at",
)
PROVIDER_FORMATS = {
    "cuda": ("ptx", ".ptx"),
    "rocm": ("hip", ".hip"),
    "metal": ("wgsl", ".wgsl"),
    "modal": ("ptx", ".ptx"),
}
DISPATCH_TARGETS = {
    "cuda": ("cuda", "-DPRPL_ENABLE_CUDA"),
    "rocm": ("hip", "-DPRPL_ENABLE_HIP"),
}


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def detect_cuda() -> tuple[bool, str]:
    smi = shutil.which("nvidia-smi")
    if smi:
        res = subprocess.run(
            [smi, "--query-gpu=name", "--format=csv,noheader"],
            capture_output=True,
            text=True,
            timeout=10,
        )
        if res.returncode == 0 and res.stdout.strip():
            return True, res.stdout.strip().splitlines()[0]
    for candidate in ("/usr/lib/x86_64-linux-gnu/libcuda.so.1", "/usr/lib64/libcuda.so.1"):
        if Path(candidate).is_file():
            return True, f"cuda-driver ({candidate})"
    return False, "NVIDIA CUDA driver (nvidia-smi / libcuda.so.1) not found"


def detect_rocm() -> tuple[bool, str]:
    info = shutil.which("rocminfo")
    if info:
        res = subprocess.run([info], capture_output=True, text=True, timeout=10)
        if res.returncode == 0:
            return True, "rocm-device"
    for candidate in ("/opt/rocm/lib/libamdhip64.so", "/usr/lib/x86_64-linux-gnu/libamdhip64.so"):
        if Path(candidate).is_file():
            return True, f"rocm-hip ({candidate})"
    return False, "AMD ROCm runtime (rocminfo / libamdhip64.so) not found"


def detect_metal() -> tuple[bool, str]:
    if platform.system() == "Darwin" and platform.machine() == "arm64":
        return True, "apple-silicon-metal"
    return False, f"Apple Silicon Metal requires macOS arm64 (host={platform.system()}/{platform.machine()})"


def detect_modal() -> tuple[bool, str]:
    modal_bin = shutil.which("modal")
    has_creds = bool(os.environ.get("MODAL_TOKEN_ID") and os.environ.get("MODAL_TOKEN_SECRET"))
    if modal_bin and has_creds:
        return True, "modal-t4"
    return False, "Modal provider requires `modal` CLI plus MODAL_TOKEN_ID and MODAL_TOKEN_SECRET"


DETECTORS = {
    "cuda": detect_cuda,
    "rocm": detect_rocm,
    "metal": detect_metal,
    "modal": detect_modal,
}


def resolve_provider(requested: str) -> tuple[str, bool, str]:
    if requested != "auto":
        ok, detail = DETECTORS[requested]()
        return requested, ok, detail
    for name in ("cuda", "rocm", "metal", "modal"):
        ok, detail = DETECTORS[name]()
        if ok:
            return name, True, detail
    return "none", False, "no Tier-3 GPU hardware provider detected (cuda/rocm/metal/modal)"


def build_receipt(
    *,
    provider: str,
    dry_run: bool,
    status: str,
    device: str,
    vm_parity: str,
    parity_verified: bool,
    vm_output_sha256: str | None = None,
    gpu_output_sha256: str | None = None,
    output_digest: str | None = None,
    gpu_artifact_sha256: str | None = None,
    error: str | None = None,
) -> dict:
    receipt = {
        "schema_version": 1,
        "provider": provider,
        "dry_run": dry_run,
        "status": status,
        "device": device,
        "kernels": ["saxpy_f32"],
        "vm_parity": vm_parity,
        "parity_verified": parity_verified,
        "vm_output_sha256": vm_output_sha256,
        "gpu_output_sha256": gpu_output_sha256,
        "output_digest": output_digest,
        "gpu_artifact_sha256": gpu_artifact_sha256,
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }
    if error is not None:
        receipt["error"] = error
    validate_receipt(receipt)
    return receipt


def validate_receipt(receipt: dict) -> None:
    for key in REQUIRED_KEYS:
        if key not in receipt:
            raise ValueError(f"receipt missing required key: {key}")
    if receipt["schema_version"] != 1:
        raise ValueError("receipt schema_version must be 1")
    if not isinstance(receipt["kernels"], list) or not receipt["kernels"]:
        raise ValueError("receipt kernels must be a non-empty list")
    if not isinstance(receipt["parity_verified"], bool):
        raise ValueError("receipt parity_verified must be a boolean")
    if receipt["dry_run"] and receipt["parity_verified"]:
        raise ValueError("dry-run receipt cannot mark parity_verified=True")
    if receipt["parity_verified"]:
        digest = receipt["output_digest"]
        if receipt["vm_parity"] != "verified" or not isinstance(digest, str) or len(digest) != 64:
            raise ValueError("verified receipt must include vm_parity='verified' and 64-hex output_digest")
        if receipt["vm_output_sha256"] != digest or receipt["gpu_output_sha256"] != digest:
            raise ValueError("verified receipt digests must match bit-for-bit")


def run_vm_reference(prpl_bin: Path, workload: Path) -> bytes:
    if not prpl_bin.is_file():
        raise RuntimeError(f"PRPL compiler binary not found: {prpl_bin}")
    if not workload.is_file():
        raise RuntimeError(f"GPU workload file not found: {workload}")
    proc = subprocess.run(
        [str(prpl_bin), "run", "--level", "3", str(workload)],
        capture_output=True,
        timeout=60,
    )
    if proc.returncode != 0:
        detail = proc.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"PRPL VM reference execution failed (exit {proc.returncode}): {detail}")
    return proc.stdout


def compile_gpu_workload(prpl_bin: Path, workload: Path, provider: str, work_dir: Path) -> Path:
    if provider not in PROVIDER_FORMATS:
        raise RuntimeError(f"unsupported GPU provider for compilation: {provider}")
    gpu_format, ext = PROVIDER_FORMATS[provider]
    artifact = work_dir / f"{workload.stem}{ext}"
    proc = subprocess.run(
        [
            str(prpl_bin),
            "build",
            "--level",
            "3",
            "--backend",
            "gpu",
            "--gpu-format",
            gpu_format,
            str(workload),
            "-o",
            str(artifact),
        ],
        capture_output=True,
        timeout=60,
    )
    if proc.returncode != 0 or not artifact.is_file() or artifact.stat().st_size == 0:
        detail = proc.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"GPU artifact compilation failed ({gpu_format}): {detail}")
    return artifact


def execute_gpu_workload(
    provider: str,
    prpl_bin: Path,
    workload: Path,
    artifact: Path,
    work_dir: Path,
    gpu_runner: str | None = None,
) -> bytes:
    if gpu_runner:
        proc = subprocess.run(
            [gpu_runner, provider, str(artifact), str(workload)],
            capture_output=True,
            timeout=120,
        )
        if proc.returncode != 0:
            detail = proc.stderr.decode("utf-8", errors="replace").strip()
            raise RuntimeError(f"GPU runner failed (exit {proc.returncode}): {detail}")
        return proc.stdout

    if provider not in DISPATCH_TARGETS:
        raise RuntimeError(
            f"provider `{provider}` requires an executable hardware runner (--gpu-runner) "
            "to execute the compiled GPU kernel and verify bit-for-bit VM parity"
        )

    dispatch_name, enable_flag = DISPATCH_TARGETS[provider]
    source_text = workload.read_text(encoding="utf-8")
    dispatch_source = work_dir / f"{workload.stem}_{dispatch_name}.prpl"
    dispatch_source.write_text(
        source_text.replace("gpu.run(", f"gpu.dispatch(`{dispatch_name}`, "),
        encoding="utf-8",
    )
    c_path = work_dir / f"{workload.stem}_{dispatch_name}.c"
    bin_path = work_dir / f"{workload.stem}_{dispatch_name}"
    emit = subprocess.run(
        [str(prpl_bin), "build", "--level", "3", "--emit-c", str(dispatch_source), "-o", str(c_path)],
        capture_output=True,
        timeout=60,
    )
    if emit.returncode != 0 or not c_path.is_file():
        detail = emit.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"GPU native C11 emission failed: {detail}")

    cc = shutil.which("cc") or shutil.which("gcc") or shutil.which("clang")
    if not cc:
        raise RuntimeError("C11 compiler (cc/gcc/clang) not found for GPU dispatch binary")
    link = subprocess.run(
        [cc, "-std=c11", "-O2", enable_flag, str(c_path), "-lm", "-pthread", "-ldl", "-o", str(bin_path)],
        capture_output=True,
        timeout=60,
    )
    if link.returncode != 0 or not bin_path.is_file():
        detail = link.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"GPU native C11 link failed: {detail}")

    run = subprocess.run([str(bin_path)], capture_output=True, timeout=60)
    if run.returncode != 0:
        detail = run.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"GPU hardware dispatch failed (exit {run.returncode}): {detail}")
    return run.stdout


def verify_gpu_hardware(
    *,
    requested_provider: str,
    dry_run: bool,
    prpl_bin: Path,
    workload: Path = DEFAULT_WORKLOAD,
    gpu_runner: str | None = None,
    provider_resolver: Callable[[str], tuple[str, bool, str]] = resolve_provider,
    gpu_executor: Callable[[str, Path, Path, Path, Path], bytes] | None = None,
) -> tuple[int, dict]:
    provider, available, detail = provider_resolver(requested_provider)
    if dry_run:
        receipt = build_receipt(
            provider=provider,
            dry_run=True,
            status="dry_run_validated",
            device=detail,
            vm_parity="pending_dry_run",
            parity_verified=False,
        )
        return 0, receipt

    if not available:
        receipt = build_receipt(
            provider=provider,
            dry_run=False,
            status="unavailable",
            device=detail,
            vm_parity="unverified",
            parity_verified=False,
            error=f"provider `{requested_provider}` unavailable: {detail}",
        )
        return 2, receipt

    with tempfile.TemporaryDirectory(prefix="prpl_gpu_verify_") as tmp:
        work_dir = Path(tmp)
        vm_sha: str | None = None
        artifact_sha: str | None = None
        try:
            vm_output = run_vm_reference(prpl_bin, workload)
            vm_sha = sha256_hex(vm_output)
            artifact = compile_gpu_workload(prpl_bin, workload, provider, work_dir)
            artifact_sha = sha256_hex(artifact.read_bytes())
            if gpu_executor is not None:
                gpu_output = gpu_executor(provider, prpl_bin, workload, artifact, work_dir)
            else:
                gpu_output = execute_gpu_workload(provider, prpl_bin, workload, artifact, work_dir, gpu_runner)
        except Exception as exc:
            receipt = build_receipt(
                provider=provider,
                dry_run=False,
                status="execution_failed",
                device=detail,
                vm_parity="unverified",
                parity_verified=False,
                vm_output_sha256=vm_sha,
                gpu_artifact_sha256=artifact_sha,
                error=str(exc),
            )
            return 3, receipt

    gpu_sha = sha256_hex(gpu_output)
    if gpu_output != vm_output:
        receipt = build_receipt(
            provider=provider,
            dry_run=False,
            status="parity_mismatch",
            device=detail,
            vm_parity="unverified",
            parity_verified=False,
            vm_output_sha256=vm_sha,
            gpu_output_sha256=gpu_sha,
            output_digest=None,
            gpu_artifact_sha256=artifact_sha,
            error=f"GPU output digest {gpu_sha} != VM reference digest {vm_sha}",
        )
        return 4, receipt

    receipt = build_receipt(
        provider=provider,
        dry_run=False,
        status="passed",
        device=detail,
        vm_parity="verified",
        parity_verified=True,
        vm_output_sha256=vm_sha,
        gpu_output_sha256=gpu_sha,
        output_digest=vm_sha,
        gpu_artifact_sha256=artifact_sha,
    )
    return 0, receipt


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Opt-in Tier-3 real-hardware GPU smoke runner.")
    parser.add_argument(
        "--provider",
        choices=("auto", "cuda", "rocm", "metal", "modal"),
        default="auto",
        help="Hardware GPU provider to probe/execute.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Validate receipt schema and provider probe without requiring live GPU execution.",
    )
    parser.add_argument(
        "--prpl",
        "--prpl-bin",
        dest="prpl_bin",
        default=str(ROOT / "target/debug/prpl"),
        help="Path to prpl CLI binary.",
    )
    parser.add_argument(
        "--workload",
        default=str(DEFAULT_WORKLOAD),
        help="Path to PRPL @gpu smoke workload.",
    )
    parser.add_argument(
        "--gpu-runner",
        default=None,
        help="Optional executable runner invoked as `<runner> <provider> <artifact> <workload>`.",
    )
    parser.add_argument(
        "--out",
        default=None,
        help=f"Output path for hardware_receipt.json (default: {DEFAULT_OUT}).",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_arg_parser().parse_args(argv)
    code, receipt = verify_gpu_hardware(
        requested_provider=args.provider,
        dry_run=args.dry_run,
        prpl_bin=Path(args.prpl_bin),
        workload=Path(args.workload),
        gpu_runner=args.gpu_runner,
    )

    if args.dry_run:
        print(json.dumps(receipt, indent=2))
        return 0

    if args.out is not None or code == 0:
        out_path = Path(args.out) if args.out is not None else DEFAULT_OUT
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")

    if code != 0:
        print(f"FAIL-CLOSED: {receipt.get('error', receipt['status'])}", file=sys.stderr)
        return code

    out_path = Path(args.out) if args.out is not None else DEFAULT_OUT
    print(f"Wrote verified Tier-3 GPU hardware receipt to {out_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
