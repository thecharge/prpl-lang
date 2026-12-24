"""Link ESP32 RAM applications and check the esptool image against the final ELF."""
import argparse
from dataclasses import dataclass
from functools import reduce
import hashlib
import json
from operator import xor
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib

from elftools.elf.elffile import ELFFile

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT/"runtime/c11"
CODE = 64 * 1024
WINDOW = 256 * 1024


@dataclass(frozen=True)
class Target:
    kit: str
    name: str
    source: str
    cpu: str
    chip_id: int
    flash_mb: int
    ram: int
    slab: int
    iram: int
    dram: int


# ESP-IDF v5.4.2 esp_system/ld/{esp32c3,esp32c6}/memory.ld.in.
# Keep the C3 instruction cache and both upper loader areas outside our window.
TARGETS = {
    "esp32c3": Target("devkitm1", "esp32c3-devkitm-1", "telemetry_node", "generic_rv32+m+c",
                     5, 4, 409600, 16384, 0x40380000, 0x3FC80000),
    "esp32c6": Target("devkitc1", "esp32c6-devkitc-1", "packets", "generic_rv32+m+a+c",
                     13, 8, 524288, 32768, 0x40800000, 0x40800000),
}


def layout(chip, board):
    target = TARGETS[chip]
    expected = dict(name=target.name, arch="riscv32", mcu=chip, ram_bytes=target.ram,
                    flash_bytes=target.flash_mb << 20)
    if any(board[key] != value for key, value in expected.items()):
        raise ValueError("ESP preset and linker target differ")
    stack = board["stack_bytes"]
    if not 0 < stack < WINDOW - CODE or stack % 16:
        raise ValueError("Invalid ESP stack reserve")
    script = (RUNTIME/"esp_rv32.ld.in").read_text()
    return script.replace("@IRAM@", hex(target.iram)).replace("@DRAM@", hex(target.dram)).replace("@STACK@", str(stack))


def vectors(table, base, trap):
    if len(table) != 128:
        raise ValueError("Incomplete ESP vector table")
    for slot, instruction in enumerate(struct.unpack("<32I", table)):
        distance = trap - base - slot * 4
        if not 0 < distance < CODE or distance % 2:
            raise ValueError("Invalid trap address")
        jump = 0x6f | (distance & 0x7fe) << 20 | (distance & 0x800) << 9 | (distance & 0xf000)
        if instruction != jump:
            raise ValueError(f"Invalid trap jump at slot {slot}")


def image_segments(data, target, entry):
    if len(data) > target.flash_mb << 20 or len(data) < 80:
        raise ValueError("ESP image size outside flash budget")
    magic, count, _, size, start, _, chip_id = struct.unpack_from("<4BIIH", data)
    expected_size = {4: 2, 8: 3}[target.flash_mb]
    if (magic, count, size >> 4, start, chip_id, data[23]) != (0xe9, 2, expected_size, entry, target.chip_id, 1):
        raise ValueError("Invalid ESP image header")
    cursor, checksum = 24, 0xef
    segments = {}
    for _ in range(count):
        address, size = struct.unpack_from("<II", data, cursor)
        cursor += 8
        if not size or size % 4 or cursor + size > len(data) - 33 or address in segments:
            raise ValueError("Invalid ESP load segment")
        segments[address] = data[cursor:cursor + size]
        checksum = reduce(xor, segments[address], checksum)
        cursor += size
    end = (cursor | 15) + 1
    if len(data) != end + 32 or any(data[cursor:end-1]) or data[end-1] != checksum:
        raise ValueError("Invalid ESP checksum or padding")
    if hashlib.sha256(data[:end]).digest() != data[end:]:
        raise ValueError("Invalid ESP image digest")
    return segments


def inspect_elf(elf, binary, target):
    if elf["e_machine"] != "EM_RISCV" or elf.elfclass != 32 or elf["e_flags"] & 15 != 1:
        raise ValueError("Unexpected ESP ABI")
    table = elf.get_section_by_name(".symtab")
    names = {s.name: s["st_value"] for s in table.iter_symbols()}
    sizes = {s.name: s["st_size"] for s in table.iter_symbols()}
    entry = target.iram + 128
    if (names["vector_base"], names["reset"], elf["e_entry"]) != (target.iram, entry, entry):
        raise ValueError("ESP image has an invalid entry point")
    data = image_segments(binary, target, entry)
    code = data[target.iram]
    if len(code) > CODE or target.dram + CODE + len(data[target.dram + CODE]) != names["__bss_start"]:
        raise ValueError("ESP load segments exceed their windows")
    for name in ("reset", "unexpected", "halt", "prpl_embedded_run"):
        if not entry <= names[name] < target.iram + len(code):
            raise ValueError(f"Missing ESP code for {name}")
    vectors(code[:128], target.iram, names["unexpected"])
    check_segments(elf, data, target)
    return names, sizes, len(code)


def check_segments(elf, data, target):
    segments = list(elf.iter_segments(type="PT_LOAD"))
    loaded = {s["p_vaddr"]: s.data() for s in segments if s["p_filesz"]}
    if loaded != data:
        raise ValueError("ESP loader contents differ from ELF")
    for segment in segments:
        base = segment["p_vaddr"]
        lo, hi = (target.iram, target.iram + CODE) if segment["p_flags"] & 1 else (target.dram + CODE, target.dram + WINDOW)
        if not lo <= base <= base + segment["p_memsz"] <= hi:
            raise ValueError("ESP segment outside application RAM")


def account(work, target, board):
    path = work/"firmware.elf"
    if subprocess.check_output(["nm", "-u", path]):
        raise ValueError("Unresolved ESP symbols")
    binary = (work/"firmware.bin").read_bytes()
    with path.open("rb") as file:
        symbols, sizes, code = inspect_elf(ELFFile(file), binary, target)
    stack = board["stack_bytes"]
    top = target.dram + WINDOW
    if symbols["__stack_top"] != top or symbols["__stack_bottom"] != top - stack:
        raise ValueError("ESP stack reserve does not match the board")
    static = symbols["__bss_end"] - target.dram - CODE
    slack = WINDOW - CODE - static - stack
    if slack < 0 or sizes["prpl_fixed_slab"] != target.slab:
        raise ValueError("Invalid ESP SRAM layout")
    return dict(board=board["name"], flash=len(binary), flash_limit=board["flash_bytes"],
                ram=WINDOW, code=code, code_slack=CODE-code, static=static, stack=stack,
                slack=slack, slab=target.slab, ring=sizes["prpl_telemetry_ring"],
                stdout=sizes["g_prpl_emb_out"], stderr=sizes["g_prpl_emb_err"],
                sha256=hashlib.sha256(binary).hexdigest(), elf=hashlib.sha256(path.read_bytes()).hexdigest())


def compile_image(cli, work, chip, preset):
    def run(*args):
        subprocess.run(args, cwd=work, check=True, timeout=90)

    target = TARGETS[chip]
    source = ROOT/f"examples/embedded_mcu/{chip}_{target.source}.prpl"
    (work/"main.prpl").write_bytes(source.read_bytes())
    (work/"board.toml").write_bytes(preset.read_bytes())
    board = tomllib.loads((work/"board.toml").read_text())["board"]
    (work/"firmware.ld").write_text(layout(chip, board))
    run(cli, "build", "--mcu", chip, "--slab-bytes", str(target.slab), "main.prpl", "-o", "main.o")
    flags = ["-target", "riscv32-freestanding-none", "-mcpu=" + target.cpu]
    run("zig", "cc", *flags, "-mabi=ilp32", "-ffreestanding", "-Os", "-c", RUNTIME/"esp_rv32.S", "-o", "boot.o")
    run("zig", "build-obj", *flags, "-OReleaseSmall", "-fcompiler-rt", "main.o", "-femit-bin=runtime.o")
    run("zig", "ld.lld", "-m", "elf32lriscv", "--gc-sections", "--no-undefined", "-T", "firmware.ld",
        "-Map=firmware.map", "runtime.o", "boot.o", "-o", "firmware.elf")
    run("esptool", "--chip", chip, "elf2image", "--flash-size", f"{target.flash_mb}MB",
        "--output", "firmware.bin", "firmware.elf")
    return account(work, target, board)


def build(cli, chip, output, preset=None):
    output.mkdir(parents=True, exist_ok=True)
    preset = preset or ROOT/f"boards/{chip}_{TARGETS[chip].kit}.toml"
    with tempfile.TemporaryDirectory(dir=output) as temp:
        work = Path(temp)
        report = compile_image(cli.resolve(), work, chip, preset)
        (work/"memory.json").write_text(json.dumps(report, indent=2) + "\n")
        for name in ("firmware.ld", "firmware.map", "firmware.bin", "firmware.elf", "memory.json"):
            (work/name).replace(output/name)
        return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("mcu", choices=TARGETS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(json.dumps(build(args.cli, args.mcu, args.output), sort_keys=True))
