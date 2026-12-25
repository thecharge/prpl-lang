"""Execute linked RV32 and Cortex-M cleanup paths without attaching a board."""
from pathlib import Path
import sys
import tempfile
import unittest

from elftools.elf.elffile import ELFFile

from cleanup_cases import CASES, expected_error
from test_mcu_math import STOP, board_for, execute, link, load_machine

CLI = Path(sys.argv.pop(1)).resolve() if __name__ == "__main__" else None


def output(cpu, symbols, field):
    base = "g_prpl_emb_" + field
    count = int.from_bytes(cpu.mem_read(symbols[base + "_len"], 4), "little")
    if count > 4096:
        raise ValueError(f"{field} length {count} exceeds fixture budget")
    return bytes(cpu.mem_read(symbols[base], count)).decode()


def replay(work, board):
    link(work, board)
    with (work / "math.elf").open("rb") as stream:
        elf = ELFFile(stream)
        cpu, pc, result, symbols = load_machine(elf, board)
        # Both a trap hook and normal return deliver the status in the ABI result register.
        hook = STOP | int(board["arch"] == "arm-cortex-m")
        if "g_prpl_emb_trap_hook" in symbols:
            cpu.mem_write(symbols["g_prpl_emb_trap_hook"], hook.to_bytes(4, "little"))
        cpu.emu_start(elf["e_entry"], STOP, timeout=5000000, count=5000000)
        if cpu.reg_read(pc) != STOP:
            raise ValueError(f"unexpected stop at {cpu.reg_read(pc):#x}")
        return cpu.reg_read(result), output(cpu, symbols, "out"), output(cpu, symbols, "err")


class EmbeddedCleanup(unittest.TestCase):
    def test_scopes(self):
        for chip in ("esp32c6", "rp2040"):
            board = board_for(chip)
            for name, (program, text, line) in CASES.items():
                with self.subTest(chip=chip, case=name), tempfile.TemporaryDirectory() as temp:
                    work = Path(temp)
                    (work / "case.prpl").write_text(program)
                    execute(work, CLI, "build", "--level", "2", "--mcu", chip, "--slab-bytes",
                            "32768", "case.prpl", "-o", "program.o")
                    self.assertEqual(replay(work, board), (2 if line else 0, text, expected_error(line)))


if __name__ == "__main__":
    unittest.main()
