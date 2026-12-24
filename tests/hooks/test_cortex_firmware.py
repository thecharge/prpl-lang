"""Replay each Cortex-M lesson from its reset vector with dirty RAM and read-only flash."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import tomllib
import unittest

from elftools.elf.elffile import ELFFile
from unicorn import Uc, UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_MCLASS, UC_MODE_THUMB, UC_PROT_EXEC, UC_PROT_READ
from unicorn.arm_const import (UC_ARM_REG_R0, UC_ARM_REG_PC, UC_ARM_REG_SP, UC_ARM_REG_LR, UC_CPU_ARM_CORTEX_M0,
                               UC_CPU_ARM_CORTEX_M4, UC_CPU_ARM_CORTEX_M7)

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
from link_cortex_m import build, inspect, PARTS, regions, write_layout

CLI = Path(sys.argv.pop(1)).resolve()
# One bit per populated CMSIS vector word, starting with the initial SP.
MASKS = {"rp2040": 0x3ffffffc80f, "stm32f4": 0x1f8927fff9fffffffffffffffd87f,
         "stm32h7": 0x277fffb7ffffffffff7ff0fffffbffffffffffd87f}
DEVICES = {
    "rp2040": (UC_CPU_ARM_CORTEX_M0, 0x20000000, 262144, 0x10000000, 2097152),
    "stm32f4": (UC_CPU_ARM_CORTEX_M4, 0x20000000, 131072, 0x08000000, 524288),
    "stm32h7": (UC_CPU_ARM_CORTEX_M7, 0x24000000, 524288, 0x08000000, 2097152),
}


def preset(chip):
    source, = (ROOT/"boards").glob(chip+"_*.toml")
    return tomllib.loads(source.read_text())["board"]


def expected(chip):
    if chip == "rp2040":
        return b"rp2040_measured=510 last_pwm=184\n"
    if chip == "stm32f4":
        value = 100
        for sample in range(100, 201, 20):
            value = (3*value + sample)//4
        return f"stm32f4_filtered={value}\n".encode()
    samples = [120,120,120,124,132,160,148,120]
    total = sum((x+2*y+z)//4 for x,y,z in zip(samples, samples[1:], samples[2:]))
    return f"stm32h7_sum={total}\n".encode()


def boot2(cpu, entry, top):
    # Model ROM copying the reviewed block to scratch Y. SSI register writes
    # land in ordinary RAM. Flash reads use the preloaded XIP mapping.
    cpu.mem_map(0x20041000, 4096)
    cpu.mem_map(0x18000000, 4096)
    cpu.mem_map(0xe000e000, 4096)
    cpu.mem_write(0x20041f00, bytes(cpu.mem_read(0x10000000, 256)))
    cpu.reg_write(UC_ARM_REG_SP, 0x20041f00)
    cpu.reg_write(UC_ARM_REG_LR, 0)
    cpu.emu_start(0x20041f01, entry-1, timeout=1000000, count=200)
    if cpu.reg_read(UC_ARM_REG_SP) != top or cpu.reg_read(UC_ARM_REG_PC) != entry-1:
        raise ValueError("RP2040 second stage missed the reset vector")
    if int.from_bytes(cpu.mem_read(0xe000ed08, 4), "little") != 0x10000100:
        raise ValueError("wrong RP2040 vector base")


def boot(elf, chip, info):
    model, base, capacity, flash, limit = DEVICES[chip]
    top = base + capacity
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.ctl_set_cpu_model(model)
    cpu.mem_map(base, top-base)
    cpu.mem_write(base, b"\xa5"*(top-base))
    cpu.mem_map(flash, limit, UC_PROT_READ | UC_PROT_EXEC)
    for segment in elf.iter_segments(type="PT_LOAD"):
        if segment["p_filesz"]:
            cpu.mem_write(segment["p_paddr"], segment.data())
    syms = {s.name: s["st_value"] for s in elf.get_section_by_name(".symtab").iter_symbols()}
    addr = flash + (256 if chip == "rp2040" else 0)
    words = struct.unpack(f"<{info['vectors']}I", cpu.mem_read(addr, 4*info["vectors"]))
    if sum(1 << i for i,v in enumerate(words) if v) != MASKS[chip]:
        raise ValueError("reserved vector mask")
    if words[0] != top or words[1] != elf["e_entry"] or set(words[2:]) != {0,syms["halt"]}:
        raise ValueError("bad vector contents")
    if chip == "rp2040":
        boot2(cpu, words[1], top)
    else:
        cpu.reg_write(UC_ARM_REG_SP, top)
    verify_startup(cpu, elf, words[1], syms)
    return run(cpu, syms, top, info)


def verify_startup(cpu, elf, entry, syms):
    # Check startup before PRPL itself can reset any globals.
    cpu.emu_start(entry, syms["prpl_embedded_run"]-1, timeout=2000000, count=200000)
    if cpu.reg_read(UC_ARM_REG_PC) != syms["prpl_embedded_run"]-1:
        raise ValueError("missed entry")
    for section in (".data", ".bss"):
        region = elf.get_section_by_name(section)
        want = region.data() if section == ".data" else bytes(region["sh_size"])
        if cpu.mem_read(region["sh_addr"], len(want)) != want:
            raise ValueError("startup failed for " + section)


def run(cpu, syms, top, info):
    low = top

    def trace(machine, _address, _size, _context):
        nonlocal low
        sp = machine.reg_read(UC_ARM_REG_SP)
        if not top-info["stack"] <= sp <= top:
            raise ValueError("stack exceeded")
        low = min(low, sp)

    cpu.hook_add(UC_HOOK_CODE, trace)
    cpu.emu_start(syms["prpl_embedded_run"], syms["finished"], timeout=2000000, count=200000)
    if cpu.reg_read(UC_ARM_REG_PC) != syms["finished"] or cpu.reg_read(UC_ARM_REG_R0) != 0:
        raise ValueError("abnormal return")
    if cpu.mem_read(syms["__bss_end"], info["slack"]) != b"\xa5"*info["slack"]:
        raise ValueError("overwrote slack")
    if cpu.mem_read(syms["g_prpl_emb_err_len"], 4) != bytes(4):
        raise ValueError("unexpected error")
    count = int.from_bytes(cpu.mem_read(syms["prpl_ring_head"], 4), "little")
    if not 2 <= count <= 32:
        raise ValueError("missing telemetry")
    events = list(struct.iter_unpack("<III", cpu.mem_read(syms["prpl_telemetry_ring"], count*12)))
    if events[0][:2] != (1,0) or events[-1][:2] != (2,count-1):
        raise ValueError("missing entry or exit")
    if any(n != i or used > info["slab"] for i,(_,n,used) in enumerate(events)):
        raise ValueError("incorrect telemetry")
    size = int.from_bytes(cpu.mem_read(syms["g_prpl_emb_out_len"], 4), "little")
    print(info["board"], "stack depth", top-low, "events", count, "output bytes", size)
    return bytes(cpu.mem_read(syms["g_prpl_emb_out"], size))


class Firmware(unittest.TestCase):
    def test_pico_second_stage(self):
        import pico_boot
        code = pico_boot.generic_spi()
        with self.assertRaisesRegex(ValueError, "archive"):
            pico_boot.extract(b"truncated")
        for invalid in (code[:-1], bytes(256), code[:-1] + bytes([code[-1] ^ 1])):
            with self.assertRaisesRegex(ValueError, "second stage"):
                pico_boot.verify(invalid)
        self.assertEqual(pico_boot.verify(code), code)

    def test_identity(self):
        for chip in PARTS:
            board = preset(chip)
            for key, value in (("name", "other"), ("mcu", "esp32c6"), ("stack_bytes", 4095),
                               ("stack_bytes", 0), ("flash_bytes", board["flash_bytes"]+1)):
                with self.assertRaises(ValueError):
                    regions(chip, dict(board, **{key: value}))
            self.assertEqual(regions(chip, board)["STACK"], 4096)

    def test_reset(self):
        for chip, part in PARTS.items():
            with self.subTest(chip=chip), tempfile.TemporaryDirectory() as temp:
                work = Path(temp)
                info = build(CLI, chip, work)
                source = ROOT/f"examples/embedded_mcu/{part.example}.prpl"
                self.assertEqual(subprocess.check_output([CLI, "run", "--vm", source]), expected(chip))
                with (work/"firmware.elf").open("rb") as stream:
                    self.assertEqual(boot(ELFFile(stream), chip, info), expected(chip))
                self.assertEqual(info["ram"], info["static"] + info["slack"] + info["stack"])
                self.assertEqual(info["ring"] + info["stderr"] + info["stdout"], 5504)
                self.check_vectors(work, chip)

    def check_vectors(self, work, chip):
        board = preset(chip)
        layout = regions(chip, board)
        image = work/"firmware.elf"
        with image.open("rb") as stream:
            offset = ELFFile(stream).get_section_by_name(".vectors")["sh_offset"]
        broken = work/"bad.elf"
        for slot in (0,1,7,16,PARTS[chip].slots-1):
            payload = bytearray(image.read_bytes())
            payload[offset+slot*4] ^= 1
            broken.write_bytes(payload)
            with self.assertRaisesRegex(ValueError, "stack|vector"):
                inspect(broken, PARTS[chip], layout)
        self.assertEqual(inspect(image, PARTS[chip], layout)["board"], board["name"])

    def test_excess(self):
        from link_cortex_m import compile_image
        for chip, part in PARTS.items():
            with self.subTest(chip=chip), tempfile.TemporaryDirectory() as temp:
                work = Path(temp)
                info = compile_image(CLI, work, chip)
                board = tomllib.loads((work/"board.toml").read_text())["board"]
                layout = regions(chip, board)
                for key, limit in (("FLASH", info["flash"]-1), ("RAM", info["static"]+info["stack"]-8),
                                   ("FLASH", info["flash"])):
                    write_layout(work, part, dict(layout, **{key: limit}))
                    result = subprocess.run(["zig", "ld.lld", "-m", "armelf", "--gc-sections", "--no-undefined",
                                             "-T", "firmware.ld", "vectors.o", "boot.o", "linked.o", "-o", "test.elf"],
                                            cwd=work, capture_output=True, timeout=30)
                    if limit == info["flash"]:
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertEqual(inspect(work/"test.elf", part, dict(layout, FLASH=limit))["flash"], limit)
                    else:
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn(b"overflowed by 1 bytes" if key == "FLASH" else b"exceed SRAM", result.stderr)


if __name__ == "__main__":
    unittest.main()
