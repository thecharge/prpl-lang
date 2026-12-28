"""Audit MCU ELF symbol tables for zero compiler DB/CSR symbols (Task 6.7)."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from elftools.elf.elffile import ELFFile
from elftools.elf.sections import SymbolTableSection
from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
FORBIDDEN_PATTERNS = ("prpl_query", "sqlite3", "packedcsr", "packed_csr", "hypergraph")


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


def extract_elf_symbols(obj_path: Path):
    symbols = []
    with obj_path.open("rb") as handle:
        elf = ELFFile(handle)
        for section in elf.iter_sections():
            if isinstance(section, SymbolTableSection):
                for sym in section.iter_symbols():
                    if sym.name:
                        symbols.append(sym.name)
    return symbols


class McuZeroDbSymbolsTests(unittest.TestCase):
    def test_mcu_elf_objects_exclude_db_and_csr_symbols(self):
        src = asset_text("hooks/test_embedded_hardening/arena_rewind.prpl")
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            prog = work_p / "firmware.prpl"
            prog.write_text(src, encoding="utf-8")

            for mcu in ("stm32f4", "ch32v003"):
                with self.subTest(mcu=mcu):
                    obj = work_p / f"firmware_{mcu}.o"
                    build = subprocess.run(
                        [
                            str(CLI),
                            "build",
                            "--mcu",
                            mcu,
                            "--slab-bytes",
                            "1024",
                            str(prog),
                            "-o",
                            str(obj),
                        ],
                        capture_output=True,
                        text=True,
                        timeout=60,
                    )
                    self.assertEqual(build.returncode, 0, build.stderr)
                    self.assertTrue(obj.is_file() and obj.stat().st_size > 0)
                    self.assertTrue(obj.read_bytes().startswith(b"\x7fELF"))

                    symbols = extract_elf_symbols(obj)
                    self.assertGreater(len(symbols), 0, f"expected symbols in {mcu} ELF")

                    offending = [
                        sym
                        for sym in symbols
                        if any(pat in sym.lower() for pat in FORBIDDEN_PATTERNS)
                    ]
                    self.assertEqual(
                        offending,
                        [],
                        f"forbidden DB/CSR symbols in {mcu} ELF: {offending}",
                    )


if __name__ == "__main__":
    unittest.main()
