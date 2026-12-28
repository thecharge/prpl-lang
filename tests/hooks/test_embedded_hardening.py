"""Embedded arena-rewind safety and board-pin conflict rejection tests (Task 10.7)."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
CONFLICT_BOARD = """[board]
name = "conflict-board"
mcu = "ch32v003"
arch = "riscv32"
clock_hz = 48_000_000
ram_bytes = 2048
flash_bytes = 16384
stack_bytes = 768

[pins]
led = { pin = 2, mode = "output", active_low = true }
button = { pin = 2, mode = "input_pullup", active_low = true }
"""


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


class EmbeddedHardeningTests(unittest.TestCase):
    def test_arena_rewind_and_mcu_object_build(self):
        src = asset_text("hooks/test_embedded_hardening/arena_rewind.prpl")
        expected = f"{sum((r + i) * 3 for r in range(20) for i in range(8))}\n"
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            prog = work_p / "main.prpl"
            prog.write_text(src, encoding="utf-8")
            for flags in (("--vm",), ()):
                res = subprocess.run(
                    [str(CLI), "run", "--level", "2", *flags, str(prog)],
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                self.assertEqual(res.returncode, 0, res.stderr)
                self.assertEqual(res.stdout, expected)

            obj = work_p / "main.o"
            build = subprocess.run(
                [str(CLI), "build", "--mcu", "ch32v003", "--slab-bytes", "1024", str(prog), "-o", str(obj)],
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertEqual(build.returncode, 0, build.stderr)
            self.assertTrue(obj.is_file() and obj.stat().st_size > 0)

    def test_board_pin_conflict_rejected(self):
        src = asset_text("hooks/test_embedded_hardening/arena_rewind.prpl")
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            (work_p / "board.toml").write_text(CONFLICT_BOARD, encoding="utf-8")
            prog = work_p / "main.prpl"
            prog.write_text(src, encoding="utf-8")
            res = subprocess.run(
                [str(CLI), "build", "--mcu", "ch32v003", str(prog), "-o", str(work_p / "out.o")],
                cwd=work,
                capture_output=True,
                text=True,
                timeout=60,
            )
            self.assertNotEqual(res.returncode, 0, res.stdout + res.stderr)
            self.assertIn("pin conflict", (res.stdout + res.stderr).lower())


if __name__ == "__main__":
    unittest.main()
