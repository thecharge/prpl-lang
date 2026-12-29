#!/usr/bin/env python3
"""E2E verification for embedded MMIO, WCET stack bounds, DMA ring, drop-in boards, and chip-assurance.json."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

DROP_IN_BOARDS = [
    ("boards/st/stm32f4.toml", "stm32f4"),
    ("boards/raspberrypi/rp2040.toml", "rp2040"),
    ("boards/raspberrypi/rp2350.toml", "rp2350"),
    ("boards/nordic/nrf52840.toml", "nrf52840"),
    ("boards/wch/ch32v003.toml", "ch32v003"),
    ("boards/espressif/esp32c6.toml", "esp32c6"),
]


def find_prpl_bin() -> Path:
    env_bin = os.environ.get("PRPL_BIN")
    if env_bin and Path(env_bin).is_file():
        return Path(env_bin)
    for rel in ("target/debug/prpl", "target/release/prpl"):
        cand = ROOT / rel
        if cand.is_file():
            return cand
    subprocess.run(
        ["cargo", "build", "--locked", "--bin", "prpl"],
        cwd=ROOT,
        check=True,
    )
    return ROOT / "target/debug/prpl"


def run_checked(cmd: list[str], cwd: Path = ROOT) -> subprocess.CompletedProcess[str]:
    proc = subprocess.run(cmd, cwd=cwd, text=True, capture_output=True)
    if proc.returncode != 0:
        raise AssertionError(
            f"command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    return proc


def test_dma_ring_and_mmio_harness() -> None:
    harness = ROOT / "formal/cbmc/harness_embedded_dma_ring.c"
    assert harness.is_file(), f"missing {harness}"
    with tempfile.TemporaryDirectory() as tmp:
        exe = Path(tmp) / "harness_dma_ring"
        run_checked(
            [
                "cc",
                "-std=c11",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fsanitize=address,undefined",
                str(harness),
                "-o",
                str(exe),
            ]
        )
        run_checked([str(exe)])
    cbmc = shutil.which("cbmc")
    if cbmc:
        run_checked([cbmc, "--bounds-check", "--pointer-check", "--unwind", "8", str(harness)])


def test_drop_in_boards(prpl: Path) -> None:
    for rel_path, expected_mcu in DROP_IN_BOARDS:
        board_file = ROOT / rel_path
        assert board_file.is_file(), f"missing drop-in board {board_file}"
        res = run_checked([str(prpl), "config", "--board", str(board_file)])
        data = json.loads(res.stdout)
        assert data["board"]["mcu"] == expected_mcu, (rel_path, data["board"])

    with tempfile.TemporaryDirectory() as tmp:
        bad = Path(tmp) / "conflict.toml"
        bad.write_text(
            (ROOT / "boards/st/stm32f4.toml").read_text().replace("pin = 45", "pin = 5"),
            encoding="utf-8",
        )
        proc = subprocess.run(
            [str(prpl), "config", "--board", str(bad)],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        assert proc.returncode != 0, "pin conflict board must fail closed"


def test_runtime_mmio_prpl(prpl: Path) -> None:
    mmio = ROOT / "runtime/embedded/mmio.prpl"
    assert mmio.is_file(), f"missing {mmio}"
    run_checked([str(prpl), "check", str(mmio)])


def test_embedded_build_header_and_assurance(prpl: Path) -> None:
    with tempfile.TemporaryDirectory() as tmp:
        tmp_dir = Path(tmp)
        src = tmp_dir / "sensor.prpl"
        obj = tmp_dir / "sensor.o"
        src.write_text("fn step(x: int): int { return x + 1 }\nprint(step(41))\n", encoding="utf-8")
        run_checked([str(prpl), "build", "--profile", "embedded", "--mcu", "stm32f4", str(src), "-o", str(obj)])
        hdr = obj.with_suffix(".h").read_text(encoding="utf-8")
        assert "PRPL_WORST_CASE_STACK_BYTES" in hdr
        assert "prpl_mmio_read32" in hdr
        assert "prpl_dma_ring_submit" in hdr
        cert_path = tmp_dir / "chip-assurance.json"
        assert cert_path.is_file(), "chip-assurance.json not emitted alongside .o"
        cert = json.loads(cert_path.read_text(encoding="utf-8"))
        assert cert["evidence"] == "PROVED"
        assert cert["worst_case_stack_bytes"] > 0
        expected_sha = hashlib.sha256(obj.read_bytes()).hexdigest()
        assert cert["object_sha256"] == expected_sha


def main() -> int:
    test_dma_ring_and_mmio_harness()
    prpl = find_prpl_bin()
    test_drop_in_boards(prpl)
    test_runtime_mmio_prpl(prpl)
    test_embedded_build_header_and_assurance(prpl)
    print("EMBEDDED_ASSURANCE_E2E_OK (6 drop-in boards, MMIO, DMA ring ASan+UBSan, WCET stack, chip-assurance.json)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
