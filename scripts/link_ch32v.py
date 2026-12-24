"""Link the WCH examples, verify the vector tables and account for every RAM region."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile
import tomllib

from elftools.elf.elffile import ELFFile

ROOT = Path(__file__).resolve().parents[1]
BOARD = ROOT / "boards/ch32v003_evt.toml"
SOURCE = ROOT / "examples/embedded_mcu/wch_ch32v_pwm_control.prpl"
RUNTIME = ROOT / "runtime/c11"
TARGET = ["-target", "riscv32-freestanding-none", "-mcpu=generic_rv32+e+c"]
RAM = 0x20000000


def verify_vectors(raw, symbols, chip="ch32v003"):
    large = chip == "ch32v307"
    jump, *slots = struct.unpack("<120I" if large else "<39I", raw)
    # JAL x0 uses the signed immediate fields 20, 10:1, 11, 19:12.
    dest = ((jump >> 21 & 1023) << 1) | ((jump >> 20 & 1) << 11) | (jump & 0xff000)
    if jump & 0x80000fff != 0x6f or dest != symbols["reset"]:
        raise ValueError("Invalid reset jump")
    if large:
        if symbols["vector_base"] != 64 or slots[15] != symbols["_start"]:
            raise ValueError("Invalid D8C vector base")
        for slot, pointer in enumerate(slots[16:], 1):
            reserved = slot in (1, 4, 6, 7, 10, 11, 13, 15, 64)
            if pointer != (0 if reserved else symbols["halt"]):
                raise ValueError(f"Invalid D8C vector {slot}")
        return
    for slot, pointer in enumerate(slots, 1):
        active = slot in (2, 3, 12, 14) or slot >= 16
        if pointer != (symbols["halt"] if active else 0):
            raise ValueError(f"Invalid interrupt vector {slot}")


def inspect_image(path, board, slab):
    chip = board["mcu"]
    with path.open("rb") as file:
        elf = ELFFile(file)
        flags = 9 if chip == "ch32v003" else 1
        if elf["e_machine"] != "EM_RISCV" or elf.elfclass != 32 or elf["e_flags"] & 15 != flags:
            raise ValueError("Unexpected RV32 ABI")
        table = elf.get_section_by_name(".symtab")
        symbols = {s.name: s["st_value"] for s in table.iter_symbols()}
        sizes = {s.name: s["st_size"] for s in table.iter_symbols()}
        vectors = elf.get_section_by_name(".vectors")
        text = elf.get_section_by_name(".text")
        if any((elf["e_entry"], symbols["_start"], vectors["sh_addr"])):
            raise ValueError("Entry and vectors must start at zero")
        verify_vectors(vectors.data(), symbols, chip)
        for label in ("reset", "halt", "prpl_embedded_run"):
            if not text["sh_addr"] <= symbols[label] < text["sh_addr"] + text["sh_size"]:
                raise ValueError(f"Invalid executable address for {label}")
        if subprocess.check_output(["nm", "-u", path]):
            raise ValueError("Unresolved symbols in firmware")
        verify_segments(elf, board)
    return account(symbols, sizes, board, slab)


def verify_segments(elf, board):
    for segment in elf.iter_segments(type="PT_LOAD"):
        if segment["p_filesz"] and segment["p_paddr"] + segment["p_filesz"] > board["flash_bytes"]:
            raise ValueError("Segment exceeds flash")
        start = segment["p_vaddr"]
        if segment["p_flags"] & 2 and not RAM <= start <= start + segment["p_memsz"] <= RAM + board["ram_bytes"]:
            raise ValueError("Writable segment outside SRAM")


def account(symbols, sizes, board, slab):
    static = symbols["__bss_end"] - RAM
    gap = symbols["__stack_bottom"] - RAM - static
    stack = symbols["__stack_top"] - symbols["__stack_bottom"]
    if gap < 0 or stack != board["stack_bytes"] or static + gap + stack != board["ram_bytes"]:
        raise ValueError("RAM layout or stack reserve is invalid")
    if sizes["prpl_fixed_slab"] != slab:
        raise ValueError("Missing or resized slab")
    return dict(flash=symbols["__flash_end"], static=static, stack=stack, slack=gap,
                slab=slab, stdout=sizes["g_prpl_emb_out"], stderr=sizes["g_prpl_emb_err"],
                ring=sizes["prpl_telemetry_ring"])


def check_board(board, chip):
    limit = {"ch32v003": (2048, 16384), "ch32v307": (65536, 262144)}
    if board["mcu"] != chip or board["name"] != chip+"-evt" or board["arch"] != "riscv32":
        raise ValueError("Wrong WCH board")
    if (board["ram_bytes"], board["flash_bytes"]) != limit[chip]:
        raise ValueError("Incorrect WCH flash and RAM split")
    if not 0 < board["stack_bytes"] < board["ram_bytes"] or board["stack_bytes"] % 16:
        raise ValueError("Stack reserve must be a positive multiple of 16 below RAM capacity")


def compile_image(cli, work, slab, source=None, chip="ch32v003"):
    def run(*args):
        subprocess.run(args, cwd=work, check=True, timeout=90)

    large = chip == "ch32v307"
    preset = ROOT/"boards/ch32v307_evt.toml" if large else BOARD
    (work / "board.toml").write_bytes(preset.read_bytes())
    if source is None:
        example = SOURCE.with_name("ch32v307_ring.prpl") if large else SOURCE
        (work / "main.prpl").write_bytes(example.read_bytes())
        source = "main.prpl"
    board = tomllib.loads((work / "board.toml").read_text())["board"]
    check_board(board, chip)
    run(cli, "build", "--mcu", board["mcu"], "--slab-bytes", str(slab), source, "-o", "main.o")
    layout = (RUNTIME / "ch32v.ld.in").read_text().replace("@VECTORS@", "480" if large else "156")
    for region in ("FLASH", "RAM", "STACK"):
        size = board[region.lower() + "_bytes"]
        layout = layout.replace("@" + region + "@", str(size))
    (work / "firmware.ld").write_text(layout)
    target = ["-target", "riscv32-freestanding-none", "-mcpu=generic_rv32+m+a+c"] if large else TARGET
    abi = ["-mabi=ilp32", "-DPRPL_CH32V307"] if large else ["-mabi=ilp32e"]
    run("zig", "cc", *target, *abi, "-ffreestanding", "-Os", "-c",
        RUNTIME / "ch32v.S", "-o", "boot.o")
    run("zig", "build-obj", *target, "-OReleaseSmall", "-fcompiler-rt", "main.o", "-femit-bin=runtime.o")
    run("zig", "ld.lld", "-m", "elf32lriscv", "--gc-sections", "--no-undefined", "-T", "firmware.ld",
        "-Map=firmware.map", "runtime.o", "boot.o", "-o", "firmware.elf")
    image = work / "firmware.elf"
    report = inspect_image(image, board, slab)
    report["sha256"] = hashlib.sha256(image.read_bytes()).hexdigest()
    report["board"] = board["name"]
    return report


def build(cli, output, slab, chip):
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as temp:
        work = Path(temp)
        report = compile_image(cli.resolve(), work, slab, chip=chip)
        (work / "memory.json").write_text(json.dumps(report, indent=2) + "\n")
        for name in ("firmware.ld", "firmware.map", "memory.json", "firmware.elf"):
            (work / name).replace(output / name)
        return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--mcu", choices=("ch32v003", "ch32v307"), default="ch32v003")
    parser.add_argument("--slab-bytes", type=int)
    args = parser.parse_args()
    default = 1024 if args.mcu == "ch32v003" else 32768
    print(json.dumps(build(args.cli, args.output, default if args.slab_bytes is None else args.slab_bytes, args.mcu),
                     sort_keys=True))
