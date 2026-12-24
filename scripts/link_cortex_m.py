"""Link and inspect the Cortex-M lessons. No programmer or serial port is opened."""
import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib

from elftools.elf.elffile import ELFFile
from release_receipts import ROOT, digest
import pico_boot

RUNTIME = ROOT/"runtime/c11"
CORE_RESERVED = {7, 8, 9, 10, 13}


@dataclass(frozen=True)
class Part:
    board: str
    cpu: str
    example: str
    ram_base: int
    ram_limit: int
    flash_limit: int
    slab: int
    slots: int
    reserved: tuple
    flash_base: int = 0x08000000
    boot: int = 0


# Slot numbers include the initial stack pointer. Derived from ST's CMSIS startup
# tables for F446xx and H743xx. Use only the H743 D1 AXI SRAM bank.
PARTS = {
    "rp2040": Part("rp2040-pico", "cortex_m0plus", "rp2040_pid_controller",
                   0x20000000, 256*1024, 2048*1024, 16384, 48, (4,5,6,12,42,43,44,45,46,47),
                   0x10000000, 256),
    "stm32f4": Part("stm32f4-nucleo-f446re", "cortex_m4", "stm32f4_sensor_filter",
                    0x20000000, 128*1024, 512*1024, 32768, 113, (77,78,95,96,98,99,101,102,104,105,106)),
    "stm32h7": Part("stm32h7-nucleo-h743zi", "cortex_m7", "stm32h7_filter",
                    0x24000000, 512*1024, 2048*1024, 65536, 166, (58,80,81,82,83,95,139,142,159,163,164)),
}


def regions(chip, board):
    part = PARTS[chip]
    if (board["name"], board["mcu"], board["arch"]) != (part.board, chip, "arm-cortex-m"):
        raise ValueError("Wrong Cortex-M board")
    stack = board["stack_bytes"]
    ram = min(part.ram_limit, board["ram_bytes"])
    flash = board["flash_bytes"]
    if not 0 < stack < ram or stack % 8 or ram % 8 or not 0 < flash <= part.flash_limit:
        raise ValueError("Invalid Cortex-M memory limits")
    return dict(CODE=part.flash_base, BASE=part.ram_base, RAM=ram, FLASH=flash,
                STACK=stack, VECTORS=part.slots*4, BOOT=part.boot)


def write_layout(folder, part, layout):
    linker = (RUNTIME/"cortex_m.ld.in").read_text()
    for name, value in layout.items():
        linker = linker.replace(f"@{name}@", str(value))
    (folder/"firmware.ld").write_text(linker)
    reserved = CORE_RESERVED.union(part.reserved)
    vectors = ["__stack_top", "reset"] + ["0" if i in reserved else "halt" for i in range(2, part.slots)]
    prefix = ""
    if part.boot:
        (folder/"boot2.bin").write_bytes(pico_boot.generic_spi())
        prefix = '.section .boot2,"a",%progbits\n.incbin "boot2.bin"\n'
    (folder/"vectors.S").write_text(prefix + '.section .vectors,"a",%progbits\n' +
                                    "".join(f".word {symbol}\n" for symbol in vectors))


def check_vectors(elf, part, symbols):
    section = elf.get_section_by_name(".vectors")
    if part.boot:
        pico_boot.verify(elf.get_section_by_name(".boot2").data())
    if section["sh_addr"] != part.flash_base + part.boot or section["sh_size"] != part.slots*4:
        raise ValueError("Bad Cortex-M vector location or size")
    stack, reset, *handlers = struct.unpack(f"<{part.slots}I", section.data())
    if stack != symbols["__stack_top"] or reset != elf["e_entry"] or reset != symbols["reset"]:
        raise ValueError("Wrong initial stack or reset entry")
    text = elf.get_section_by_name(".text")
    for addr in [reset, symbols["halt"], symbols["prpl_embedded_run"]]:
        if not addr & 1 or not text["sh_addr"] <= addr-1 < text["sh_addr"] + text["sh_size"]:
            raise ValueError("Invalid Thumb entry")
    for i, pointer in enumerate(handlers, 2):
        if pointer != (0 if i in CORE_RESERVED or i in part.reserved else symbols["halt"]):
            raise ValueError(f"Incorrect interrupt vector {i}")


def check_loads(elf, layout):
    base = layout["BASE"]
    end = layout["CODE"]
    for segment in elf.iter_segments(type="PT_LOAD"):
        size = segment["p_filesz"]
        if size and not layout["CODE"] <= segment["p_paddr"] <= layout["CODE"] + layout["FLASH"] - size:
            raise ValueError("Cortex-M load outside flash")
        if size:
            end = max(end, segment["p_paddr"] + size)
        if segment["p_flags"] & 2:
            if not base <= segment["p_vaddr"] <= base + layout["RAM"] - segment["p_memsz"]:
                raise ValueError("Cortex-M writes outside RAM")
    return end


def inspect(image, part, layout):
    with image.open("rb") as stream:
        elf = ELFFile(stream)
        if elf.elfclass != 32 or elf["e_machine"] != "EM_ARM" or elf["e_type"] != "ET_EXEC":
            raise ValueError("Expected ARM firmware")
        table = elf.get_section_by_name(".symtab")
        symbols = {s.name: s["st_value"] for s in table.iter_symbols()}
        sizes = {s.name: s["st_size"] for s in table.iter_symbols()}
        check_vectors(elf, part, symbols)
        if check_loads(elf, layout) != symbols["__flash_end"]:
            raise ValueError("Flash total differs from loaded bytes")
    if subprocess.check_output(["nm", "-u", image]):
        raise ValueError("Unresolved firmware symbol")
    static = symbols["__bss_end"] - part.ram_base
    stack = symbols["__stack_top"] - symbols["__stack_bottom"]
    gap = symbols["__stack_bottom"] - symbols["__bss_end"]
    if gap < 0 or stack != layout["STACK"] or static + gap + stack != layout["RAM"]:
        raise ValueError("Invalid Cortex-M RAM budget")
    buffers = dict(slab=sizes["prpl_fixed_slab"], ring=sizes["prpl_telemetry_ring"],
                   stdout=sizes["g_prpl_emb_out"], stderr=sizes["g_prpl_emb_err"])
    if buffers != dict(slab=part.slab, ring=384, stdout=4096, stderr=1024) or sum(buffers.values()) > static:
        raise ValueError("Unexpected Cortex-M buffers")
    return dict(board=part.board, vectors=part.slots, boot=part.boot, flash=symbols["__flash_end"]-part.flash_base,
                static=static, stack=stack, ram=layout["RAM"], slack=gap, **buffers)


def compile_image(cli, work, chip):
    def run(*args):
        subprocess.run(args, cwd=work, check=True, timeout=90)

    part = PARTS[chip]
    board, = (ROOT/"boards").glob(chip+"_*.toml")
    source = ROOT/f"examples/embedded_mcu/{part.example}.prpl"
    (work/"board.toml").write_bytes(board.read_bytes())
    (work/"main.prpl").write_bytes(source.read_bytes())
    layout = regions(chip, tomllib.loads((work/"board.toml").read_text())["board"])
    write_layout(work, part, layout)
    run(cli, "build", "--mcu", chip, "main.prpl", "-o", "main.o")
    flags = ["-target", "thumb-freestanding-eabi", "-mcpu="+part.cpu]
    run("zig", "cc", *flags, "-ffreestanding", "-c", RUNTIME/"cortex_m_reset.S", "-o", "boot.o")
    run("zig", "cc", *flags, "-ffreestanding", "-c", "vectors.S", "-o", "vectors.o")
    run("zig", "build-obj", *flags, "-OReleaseSmall", "-fcompiler-rt", "main.o", "-femit-bin=linked.o")
    run("zig", "ld.lld", "-m", "armelf", "--gc-sections", "--no-undefined", "-T", "firmware.ld",
        "-Map=firmware.map", "vectors.o", "boot.o", "linked.o", "-o", "firmware.elf")
    image = work/"firmware.elf"
    return dict(**inspect(image, part, layout), sha256=digest(image), source=digest(work/"main.prpl"),
                preset=digest(work/"board.toml"), compiler=digest(cli))


def build(cli, chip, output):
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as temp:
        work = Path(temp)
        report = compile_image(cli.resolve(), work, chip)
        (work/"memory.json").write_text(json.dumps(report, indent=2)+"\n")
        for name in ("firmware.ld", "vectors.S", "firmware.map", "memory.json", "firmware.elf"):
            (work/name).replace(output/name)
        return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("chip", choices=PARTS)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(json.dumps(build(args.cli, args.chip, args.output)))
