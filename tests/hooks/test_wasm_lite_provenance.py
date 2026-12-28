"""Verify independent wasm-lite lowering provenance vs LLVM WASI output (Task 10.2)."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def read_uleb128(data: bytes, offset: int):
    value, shift = 0, 0
    while True:
        byte = data[offset]
        offset += 1
        value |= (byte & 0x7F) << shift
        if (byte & 0x80) == 0:
            return value, offset
        shift += 7


def parse_custom_sections(wasm: bytes):
    sections = {}
    offset = 8
    while offset < len(wasm):
        sec_id = wasm[offset]
        offset += 1
        sec_len, offset = read_uleb128(wasm, offset)
        end = offset + sec_len
        if sec_id == 0:
            name_len, pos = read_uleb128(wasm, offset)
            name = wasm[pos : pos + name_len].decode("utf-8", errors="replace")
            sections[name] = wasm[pos + name_len : end]
        offset = end
    return sections


class WasmLiteProvenanceTests(unittest.TestCase):
    def test_wasm_lite_emits_distinct_small_binary_with_provenance(self):
        src = asset_text("hooks/test_wasm_lite_provenance/scalar.prpl")
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            prog = work_p / "scalar.prpl"
            prog.write_text(src, encoding="utf-8")

            lite_out = work_p / "lite.wasm"
            lite_target_out = work_p / "lite_target.wasm"
            llvm_out = work_p / "llvm.wasm"

            res_lite = subprocess.run(
                [str(CLI), "build", "--backend", "wasm-lite", str(prog), "-o", str(lite_out)],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(res_lite.returncode, 0, res_lite.stderr)

            res_lite_target = subprocess.run(
                [
                    str(CLI),
                    "build",
                    "--target",
                    "wasm32-wasip1",
                    "--backend",
                    "wasm-lite",
                    str(prog),
                    "-o",
                    str(lite_target_out),
                ],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(res_lite_target.returncode, 0, res_lite_target.stderr)

            res_llvm = subprocess.run(
                [str(CLI), "build", "--target", "wasm32-wasip1", str(prog), "-o", str(llvm_out)],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(res_llvm.returncode, 0, res_llvm.stderr)

            lite_bytes = lite_out.read_bytes()
            lite_target_bytes = lite_target_out.read_bytes()
            llvm_bytes = llvm_out.read_bytes()

            self.assertTrue(lite_bytes.startswith(b"\x00asm\x01\x00\x00\x00"))
            self.assertLess(len(lite_bytes), 2048, f"wasm-lite too large: {len(lite_bytes)} bytes")
            self.assertEqual(lite_bytes, lite_target_bytes)
            self.assertNotEqual(lite_bytes, llvm_bytes)
            self.assertLess(len(lite_bytes), len(llvm_bytes))

            custom = parse_custom_sections(lite_bytes)
            self.assertEqual(custom.get("prpl.backend"), b"wasm-lite")


if __name__ == "__main__":
    unittest.main()
