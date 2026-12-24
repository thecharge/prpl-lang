"""Boot both WCH polling examples in an RV32 CPU emulator and check their memory boundaries."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_RISCV, UC_MODE_RISCV32, UC_HOOK_CODE, UC_PROT_EXEC, UC_PROT_READ
from unicorn.riscv_const import UC_RISCV_REG_A0, UC_RISCV_REG_PC, UC_RISCV_REG_SP

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from link_ch32v import RAM, SOURCE, check_board, compile_image, verify_vectors

CLI = Path(sys.argv.pop(1)).resolve()
EXPECTED = b"wch_ch32v_duty_sum=5500\n"


def load_image(file):
    elf = ELFFile(file)
    cpu = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
    symbols = {s.name: s["st_value"] for s in elf.get_section_by_name(".symtab").iter_symbols()}
    large = "vector_base" in symbols
    cpu.mem_map(0, 262144 if large else 16384, UC_PROT_READ | UC_PROT_EXEC)
    size = 65536 if large else 4096
    cpu.mem_map(RAM, size)
    cpu.mem_write(RAM, b"\xa5" * size)
    for segment in elf.iter_segments(type="PT_LOAD"):
        if segment["p_filesz"]:
            cpu.mem_write(segment["p_paddr"], segment.data())
    return cpu, symbols


def run_image(path):
    with path.open("rb") as file:
        cpu, table = load_image(file)
    top = table["__stack_top"]
    lowest = top
    visited = set()

    def trace(machine, pc, _length, _context):
        nonlocal lowest
        visited.add(pc)
        sp = machine.reg_read(UC_RISCV_REG_SP)
        if table["stack_ready"] in visited:
            if not table["__stack_bottom"] <= sp <= top:
                raise ValueError(f"Bad stack {sp:#x} at {pc:#x}")
            lowest = min(lowest, sp)

    cpu.hook_add(UC_HOOK_CODE, trace)
    cpu.emu_start(0, table["halt"], timeout=2000000, count=200000)
    if cpu.reg_read(UC_RISCV_REG_PC) != table["halt"] or cpu.reg_read(UC_RISCV_REG_A0) != 0:
        raise ValueError("Firmware did not return success")
    if not {0, table["reset"], table["stack_ready"], table["prpl_embedded_run"]} <= visited:
        raise ValueError("Missing reset or program entry")
    if "vector_base" not in table and cpu.mem_read(top, 2048) != b"\xa5" * 2048:
        raise ValueError("Write beyond physical RAM")
    if cpu.mem_read(table["__bss_end"], lowest - table["__bss_end"]) != b"\xa5" * (lowest - table["__bss_end"]):
        raise ValueError("Write outside static or observed stack allocation")
    n = int.from_bytes(cpu.mem_read(table["g_prpl_emb_out_len"], 4), "little")
    events = struct.unpack("<6I", cpu.mem_read(table["prpl_telemetry_ring"], 24))
    return bytes(cpu.mem_read(table["g_prpl_emb_out"], n)), events, top - lowest


class Firmware(unittest.TestCase):
    def test_ring_board(self):
        source = SOURCE.with_name("ch32v307_ring.prpl")
        expected = b"ch32v307_next=3 samples=8091011\n"
        self.assertEqual(subprocess.check_output([CLI, "run", "--vm", source]), expected)
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            report = compile_image(CLI, work, 32768, chip="ch32v307")
            path = work/"firmware.elf"
            self.assertEqual(report["slab"], 32768)
            self.assertEqual(report["ring"], 384)
            self.assertEqual(report["stderr"] + report["stdout"], 5120)
            self.assertEqual(report["stack"] + report["static"] + report["slack"], 65536)
            self.assertLessEqual(report["flash"], 262144)
            with path.open("rb") as stream:
                cpu, symbols = load_image(stream)
            self.assertEqual(symbols["__stack_top"], RAM + 65536)
            table = cpu.mem_read(0, 480)
            for offset in (0, 64, 64+5*4, 64+64*4, 64+103*4):
                bad = table.copy()
                bad[offset] ^= 4
                with self.assertRaises(ValueError):
                    verify_vectors(bad, symbols, "ch32v307")
            verify_vectors(table, symbols, "ch32v307")
            output, events, deepest = run_image(path)
            self.assertEqual(output, expected)
            self.assertEqual(events[:5], (1, 0, 0, 2, 1))
            self.assertLessEqual(events[5], report["slab"])
            self.assertTrue(0 < deepest < report["stack"])
            print("D8C ring", report, "stack depth", deepest)

    def test_ring_split(self):
        board = dict(name="ch32v307-evt", mcu="ch32v307", arch="riscv32", ram_bytes=65536,
                     flash_bytes=262144, stack_bytes=4096)
        for error in (dict(mcu="ch32v003"), dict(stack_bytes=15), dict(ram_bytes=32768, flash_bytes=294912)):
            with self.assertRaises(ValueError):
                check_board(dict(board, **error), "ch32v307")
        check_board(board, "ch32v307")

    def test_linker_checks_the_final_layout(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            compile_image(CLI, work, 1024)
            layout = (work / "firmware.ld").read_text()
            self.assertEqual(layout.count("768"), 2)
            # Force an overlap after the valid object has passed the input budget.
            (work / "overflow.ld").write_text(layout.replace("768", "896"))
            link = ["zig", "ld.lld", "-m", "elf32lriscv", "--gc-sections", "--no-undefined",
                    "runtime.o", "boot.o", "-o", "retry.elf", "-T"]
            rejected = subprocess.run([*link, "overflow.ld"], cwd=work, capture_output=True, timeout=60)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn(b".data + .bss + stack exceed 2048 bytes RAM", rejected.stderr)
            subprocess.run([*link, "firmware.ld"], cwd=work, check=True, timeout=60)
            self.assertEqual(run_image(work / "retry.elf")[0], EXPECTED)

    def test_fixed_math(self):
        source = ROOT / "examples/embedded_mcu/fixed_math/main.prpl"
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            report = compile_image(CLI, work, 1024, source)
            output, events, deepest = run_image(work / "firmware.elf")
            self.assertEqual(output, b"-264 32526 -128 127\n")
            self.assertEqual(events, (1, 0, 0, 2, 1, 0))
            self.assertLessEqual(deepest, report["stack"])
            print("fixed math", report, "stack depth", deepest)

    def test_build(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "firmware.elf"
            build = [sys.executable, "-B", ROOT / "scripts/link_ch32v.py", CLI, temp]
            subprocess.run(build, check=True, timeout=100)
            previous = {p: p.read_bytes() for p in path.parent.iterdir()}
            error = subprocess.run([*build, "--slab-bytes", "1152"], capture_output=True, timeout=100)
            self.assertNotEqual(error.returncode, 0)
            self.assertIn(b".data + .bss + stack exceed 2048 bytes RAM", error.stderr)
            for artifact, original in previous.items():
                self.assertEqual(artifact.read_bytes(), original)
            subprocess.run(build, check=True, timeout=100)
            self.assertEqual(path.read_bytes(), previous[path])
            with path.open("rb") as file:
                cpu, symbols = load_image(file)
            for slot, label in [(0, "reset jump"), (2, "interrupt vector 2"), (38, "interrupt vector 38")]:
                vector = cpu.mem_read(0, 156)
                vector[slot * 4] ^= 4
                with self.assertRaisesRegex(ValueError, label):
                    verify_vectors(vector, symbols)
            self.assertEqual(subprocess.check_output([CLI, "run", "--vm", SOURCE]), EXPECTED)
            line, events, deepest = run_image(path)
            self.assertEqual(line, EXPECTED)
            self.assertEqual(events, (1, 0, 0, 2, 1, 0))
            self.assertGreater(deepest, 0)
            print(f"RV32 execution from reset, deepest observed stack {deepest} B, {line.decode().strip()}")


if __name__ == "__main__":
    unittest.main()
