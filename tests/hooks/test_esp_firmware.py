"""Replay both esptool images from the application entry without touching a board."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_RISCV, UC_MODE_RISCV32, UC_HOOK_CODE, UC_PROT_EXEC, UC_PROT_READ, UC_PROT_WRITE
from unicorn.riscv_const import (
    UC_RISCV_REG_A0, UC_RISCV_REG_MSTATUS, UC_RISCV_REG_MTVEC, UC_RISCV_REG_PC, UC_RISCV_REG_SP,
)

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
from link_esp import TARGETS, build, image_segments, vectors

CLI = Path(sys.argv.pop(1)).resolve()
CASES = {
    "esp32c3": (0x40380000, 0x3fc90000, "esp32c3_telemetry_node", b"esp32c3_temp=245 mv=3312 crc=61021\n"),
    "esp32c6": (0x40800000, 0x40810000, "esp32c6_packets", b"esp32c6_last=6 missing=3\n"),
}


def boot(work, chip):
    code, data, _, _ = CASES[chip]
    with (work/"firmware.elf").open("rb") as stream:
        table = ELFFile(stream).get_section_by_name(".symtab")
        names = {s.name: s["st_value"] for s in table.iter_symbols()}
    binary = (work/"firmware.bin").read_bytes()
    entry = int.from_bytes(binary[4:8], "little")
    if entry != code + 128:
        raise ValueError("Wrong loader entry")
    sections = image_segments(binary, TARGETS[chip], entry)
    cpu = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
    cpu.mem_map(code, 65536, UC_PROT_EXEC | UC_PROT_READ)
    cpu.mem_map(data, 196608, UC_PROT_WRITE | UC_PROT_READ)
    cpu.mem_write(data, b"\xa5" * 196608)
    for address, payload in sections.items():
        cpu.mem_write(address, payload)
    cpu.reg_write(UC_RISCV_REG_MSTATUS, 8)
    top = data + 196608
    lowest = top
    ready = started = False

    def trace(machine, pc, _length, _context):
        nonlocal lowest, ready, started
        ready |= pc == names["stack_ready"]
        if ready:
            sp = machine.reg_read(UC_RISCV_REG_SP)
            if not top - 4096 <= sp <= top:
                raise ValueError(f"Bad SP at {pc:#x}")
            lowest = min(lowest, sp)
        if pc == names["prpl_embedded_run"]:
            verify_entry(machine, names, code, data, sections[data])
            started = True

    cpu.hook_add(UC_HOOK_CODE, trace)
    cpu.emu_start(entry, names["halt"], timeout=3000000, count=400000)
    if not started or not ready or cpu.reg_read(UC_RISCV_REG_PC) != names["halt"] or cpu.reg_read(UC_RISCV_REG_A0):
        raise ValueError("Application did not return success")
    gap = names["__bss_end"]
    if cpu.mem_read(gap, lowest-gap) != b"\xa5" * (lowest-gap):
        raise ValueError("Write outside static RAM or observed stack")
    n = int.from_bytes(cpu.mem_read(names["g_prpl_emb_out_len"], 4), "little")
    events = struct.unpack("<6I", cpu.mem_read(names["prpl_telemetry_ring"], 24))
    for slot in range(32):
        cpu.emu_start(code + 4*slot, names["unexpected"], count=2)
        if cpu.reg_read(UC_RISCV_REG_PC) != names["unexpected"]:
            raise ValueError("Invalid interrupt target")
    return bytes(cpu.mem_read(names["g_prpl_emb_out"], n)), events, top - lowest, names


def verify_entry(cpu, names, code, data, initial):
    if cpu.reg_read(UC_RISCV_REG_MTVEC) != code | 1 or cpu.reg_read(UC_RISCV_REG_MSTATUS) & 8:
        raise ValueError("Interrupts or trap table incorrect")
    if cpu.mem_read(data, len(initial)) != initial:
        raise ValueError("Initialized data changed before entry")
    start = names["__bss_start"]
    if any(cpu.mem_read(start, names["__bss_end"] - start)):
        raise ValueError("Uninitialized BSS")


class Firmware(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_reset(self):
        for chip, (code, _, example, expected) in CASES.items():
            with self.subTest(chip=chip):
                work = self.root/chip
                report = build(CLI, chip, work)
                source = ROOT/f"examples/embedded_mcu/{example}.prpl"
                self.assertEqual(subprocess.check_output([CLI, "run", "--vm", source], timeout=30), expected)
                output, events, depth, names = boot(work, chip)
                self.assertEqual(output, expected)
                self.assertEqual(events[:5], (1, 0, 0, 2, 1))
                self.assertLessEqual(events[5], report["slab"])
                self.assertEqual(report["slab"], 16384 if chip == "esp32c3" else 32768)
                self.assertEqual((report["ring"], report["stdout"], report["stderr"]), (384, 4096, 1024))
                self.assertEqual(report["code"] + report["code_slack"], 65536)
                self.assertEqual(report["stack"] + report["static"] + report["slack"], 196608)
                self.assertEqual(report["stack"], 4096)
                self.assertTrue(0 < depth < 4096)
                print(chip, "observed stack", depth, output, report["sha256"])
                self.damage(work, chip, code, names["unexpected"])

    def damage(self, work, chip, code, trap):
        target = TARGETS[chip]
        image = (work/"firmware.bin").read_bytes()
        for offset in (0, 1, 3, 4, 12, 23, 28, 32, -33, -1):
            damaged = bytearray(image)
            damaged[offset] ^= 0x10 if offset == 3 else 8
            with self.assertRaises(ValueError):
                image_segments(damaged, target, code + 128)
        table = image_segments(image, target, code + 128)[code][:128]
        for offset in range(0, 128, 4):
            damaged = bytearray(table)
            damaged[offset] ^= 4
            with self.assertRaises(ValueError):
                vectors(damaged, code, trap)
        vectors(table, code, trap)

    def test_recover(self):
        for chip, target in TARGETS.items():
            work = self.root/chip
            saved = build(CLI, chip, work)
            previous = {p.name: p.read_bytes() for p in work.iterdir()}
            text = (ROOT/f"boards/{chip}_{target.kit}.toml").read_text()
            bad = self.root/"invalid.toml"
            for replacement in (text.replace(chip, "other"), text.replace("stack_bytes = 4096", "stack_bytes = 1")):
                bad.write_text(replacement)
                with self.assertRaises(ValueError):
                    build(CLI, chip, work, bad)
            bad.write_text(text.replace("stack_bytes = 4096", "stack_bytes = 180224"))
            with self.assertRaises(subprocess.CalledProcessError) as failure:
                build(CLI, chip, work, bad)
            self.assertIn("ld.lld", failure.exception.cmd)
            self.assertEqual(previous, {p.name: p.read_bytes() for p in work.iterdir()})
            self.assertEqual(build(CLI, chip, work), saved)
            self.assertEqual(boot(work, chip)[0], CASES[chip][3])


if __name__ == "__main__":
    unittest.main()
