"""Link and execute the fixed scalar example in CPU-only memory maps."""
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest

from elftools.elf.elffile import ELFFile
from unicorn import UC_ARCH_ARM, UC_ARCH_RISCV, UC_MODE_MCLASS, UC_MODE_RISCV32, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_SP
from unicorn.riscv_const import UC_RISCV_REG_A0, UC_RISCV_REG_GP, UC_RISCV_REG_PC, UC_RISCV_REG_RA, UC_RISCV_REG_SP

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).resolve() if __name__ == "__main__" else None
SOURCE = ROOT / "examples/embedded_mcu/fixed_math/main.prpl"
CPUS = {
    "ch32v307": "generic_rv32+m+a+c",
    "esp32c3": "generic_rv32+m+c",
    "esp32c6": "generic_rv32+m+a+c",
    "esp32c61": "generic_rv32+m+a+c",
    "rp2040": "cortex_m0plus",
    "stm32f4": "cortex_m4",
    "stm32h7": "cortex_m7",
}
RAM = 0x20000000
CODE = 0x100000
STACK = 4096
STOP = CODE - 4
# Only a resource envelope. The small CH32V003 uses its own reset and vector image.
LINK = """
ENTRY(prpl_embedded_run)
MEMORY {
    FLASH (rx) : ORIGIN = @CODE@, LENGTH = @FLASH@
    RAM (rw) : ORIGIN = @BASE@, LENGTH = @RAM@
}
SECTIONS {
    .text : { *(.text .text.*) } > FLASH
    .rodata : { *(.rodata .rodata.* .srodata .srodata.*) } > FLASH
    .ARM.exidx : { *(.ARM.exidx*) } > FLASH
    .data : {
        __global_pointer$ = . + 0x800;
        *(.data .data.* .sdata .sdata.*)
    } > RAM AT> FLASH
    __flash_end = LOADADDR(.data) + SIZEOF(.data);
    .bss (NOLOAD) : ALIGN(8) {
        KEEP(*(.bss.prpl_fixed_slab))
        *(.bss .bss.* .sbss .sbss.* COMMON)
        . = ALIGN(8);
        __static_end = .;
    } > RAM
    ASSERT(__static_end + @STACK@ <= ORIGIN(RAM) + LENGTH(RAM), "insufficient stack reserve")
}
"""


def expected():
    samples = [-128, 127, 2, -3]
    weights = [1, -1, 3, 5]
    mixed = sum(x * y for x, y in zip(samples, weights, strict=True))
    energy = sum(x * x for x in samples)
    return f"{mixed} {energy} {max(-128, mixed)} {min(127, energy)}\n".encode()


def execute(work, *args):
    return subprocess.check_output(args, cwd=work, timeout=90)


def board_for(chip):
    source, = (ROOT / "boards").glob(chip + "_*.toml")
    info = tomllib.loads(source.read_text())["board"]
    if info["mcu"] != chip:
        raise ValueError(chip)
    return info


def link(work, board, support=()):
    layout = LINK
    for key, n in {"CODE": CODE, "BASE": RAM, "RAM": board["ram_bytes"],
                   "FLASH": board["flash_bytes"], "STACK": STACK}.items():
        layout = layout.replace(f"@{key}@", str(n))
    (work / "budget.ld").write_text(layout)
    arm = board["arch"] == "arm-cortex-m"
    triple = "thumb-freestanding-eabi" if arm else "riscv32-freestanding-none"
    cpu = CPUS[board["mcu"]]
    execute(work, "zig", "build-obj", "-target", triple, "-mcpu=" + cpu, "-OReleaseSmall",
            "-fcompiler-rt", "program.o", *support, "-femit-bin=linked.o")
    execute(work, "zig", "ld.lld", "-m", "armelf" if arm else "elf32lriscv", "--gc-sections",
            "--no-undefined", "-T", "budget.ld", "linked.o", "-o", "math.elf")
    if execute(work, "nm", "-u", "math.elf"):
        raise ValueError("unresolved symbols")


def machine(arm, top, symbols):
    if arm:
        cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        cpu.reg_write(UC_ARM_REG_SP, top)
        cpu.reg_write(UC_ARM_REG_LR, STOP | 1)
        return cpu, UC_ARM_REG_PC, UC_ARM_REG_R0
    cpu = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
    cpu.reg_write(UC_RISCV_REG_SP, top)
    cpu.reg_write(UC_RISCV_REG_RA, STOP)
    cpu.reg_write(UC_RISCV_REG_GP, symbols["__global_pointer$"])
    return cpu, UC_RISCV_REG_PC, UC_RISCV_REG_A0


def load_machine(elf, board):
    ram = board["ram_bytes"]
    flash = board["flash_bytes"]
    table = elf.get_section_by_name(".symtab")
    symbols = {s.name: s["st_value"] for s in table.iter_symbols()}
    cpu, pc, result = machine(board["arch"] == "arm-cortex-m", RAM + ram, symbols)
    cpu.mem_map(CODE - 4096, flash + 4096)
    cpu.mem_map(RAM, ram)
    cpu.mem_write(RAM, b"\xa5" * ram)
    for segment in elf.iter_segments(type="PT_LOAD"):
        size = segment["p_filesz"]
        if size and not CODE <= segment["p_paddr"] <= CODE + flash - size:
            raise ValueError("load segment exceeds flash")
        if segment["p_flags"] & 2 and not RAM <= segment["p_vaddr"] <= RAM + ram - STACK - segment["p_memsz"]:
            raise ValueError("writable segment exceeds RAM")
        cpu.mem_write(segment["p_vaddr"], segment.data() + bytes(segment["p_memsz"] - size))
    return cpu, pc, result, symbols


def replay(elf, board):
    ram = board["ram_bytes"]
    cpu, pc, result, symbols = load_machine(elf, board)
    cpu.emu_start(elf["e_entry"], STOP, timeout=2000000, count=200000)
    if cpu.reg_read(pc) != STOP or cpu.reg_read(result) != 0:
        raise ValueError(f"unexpected stop at {cpu.reg_read(pc):#x}")
    end = symbols["__static_end"]
    gap = RAM + ram - STACK - end
    if gap < 0 or cpu.mem_read(end, gap) != b"\xa5" * gap:
        raise ValueError("writes outside reserved stack and static storage")
    n = int.from_bytes(cpu.mem_read(symbols["g_prpl_emb_out_len"], 4), "little")
    print(board["mcu"], "flash", symbols["__flash_end"] - CODE, "static", end - RAM, "stack reserve", STACK)
    return bytes(cpu.mem_read(symbols["g_prpl_emb_out"], n))


class FixedMath(unittest.TestCase):
    def test_sizes_and_results(self):
        self.assertEqual(subprocess.check_output([CLI, "run", "--vm", SOURCE]), expected())
        for chip in CPUS:
            with self.subTest(chip=chip), tempfile.TemporaryDirectory() as temp:
                work = Path(temp)
                board = board_for(chip)
                execute(work, CLI, "build", "--mcu", chip, SOURCE, "-o", "program.o")
                link(work, board)
                with (work / "math.elf").open("rb") as stream:
                    self.assertEqual(replay(ELFFile(stream), board), expected())

    def test_hosted_math_refusals(self):
        for chip in (*CPUS, "ch32v003"):
            with self.subTest(chip=chip), tempfile.TemporaryDirectory() as temp:
                src = Path(temp) / "main.prpl"
                obj = Path(temp) / "math.o"
                for name in ("sqrt_f32", "abs_f32"):
                    src.write_text(f"use `std/math` as m\nprint(m.{name}(9.0))\n")
                    result = subprocess.run([CLI, "build", "--mcu", chip, src, "-o", obj],
                                            capture_output=True, timeout=30)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f"math.{name}".encode(), result.stderr)
                    self.assertFalse(obj.exists())
                fs_src = Path(temp) / "hosted_fs.prpl"
                fs_src.write_text("use `std/fs`\nprint(fs.exists(`a`))\n")
                fs_res = subprocess.run([CLI, "build", "--mcu", chip, fs_src, "-o", obj],
                                        capture_output=True, timeout=30)
                self.assertEqual(fs_res.returncode, 3)
                self.assertIn(b"E015: module 'std/fs'", fs_res.stderr)
                self.assertIn(b"line 1", fs_res.stderr)
                self.assertFalse(obj.exists())
                execute(temp, CLI, "build", "--mcu", chip, SOURCE, "-o", obj)
                self.assertEqual(obj.read_bytes()[:4], b"\x7fELF")


if __name__ == "__main__":
    unittest.main()
