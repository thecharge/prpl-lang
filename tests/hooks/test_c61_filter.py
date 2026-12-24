"""Compare captured UART data with the PRPL filter in a bounded RV32 emulator."""
import argparse
import gzip
from hashlib import sha256
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile

from elftools.elf.elffile import ELFFile
from unicorn.riscv_const import UC_RISCV_REG_RA, UC_RISCV_REG_SP

from test_mcu_math import CPUS, RAM, ROOT, STACK, STOP, board_for, execute, link, load_machine

HERE = Path(__file__).resolve().parent
DEMO = ROOT / "examples/embedded_mcu/telemetry_replay"
sys.path.insert(0, str(DEMO))
sys.path.insert(0, str(ROOT / "runtime/esp32c61"))
from board import require
from replay import oracle
import uart_replay
sys.path.insert(0, str(ROOT / "scripts"))
import c61_results


def compile_filter(cli, work):
    shutil.copyfile(HERE / "c61_filter.prpl.in", work / "main.prpl")
    shutil.copyfile(DEMO / "filter.prpl", work / "filter.prpl")
    (work / "pkg.toml").write_text(
        '[package]\nname="window_test"\nversion="0.1.0"\nlicense="MIT"\nlevel=3\n'
        '[capabilities]\nffi=true\n[memory]\nsupported=["fixed_slab"]\npreferred="fixed_slab"\n'
    )
    execute(work, cli, "build", "--mcu", "esp32c61", "main.prpl", "-o", "program.o")
    execute(work, "zig", "cc", "-target", "riscv32-freestanding-none", "-mcpu=" + CPUS["esp32c61"],
            "-Os", "-ffreestanding", "-c", HERE / "c61_filter.c", "-o", "window.o")
    board = board_for("esp32c61")
    link(work, board, ["window.o"])
    return board


def run_windows(elf, board, data):
    cpu, pc, result, symbols = load_machine(elf, board)
    end = symbols["__static_end"]
    top = RAM + board["ram_bytes"]
    gap = top - STACK - end
    require(gap > 0, "No guard space for the sample window")
    outputs = bytearray()
    for pos in range(0, len(data), 512):
        window = data[pos:pos + 512]
        cpu.mem_write(symbols["readings"], window.ljust(512, b"\xa5"))
        cpu.mem_write(symbols["received"], (len(window) // 2).to_bytes(4, "little"))
        cpu.reg_write(UC_RISCV_REG_RA, STOP)
        cpu.reg_write(UC_RISCV_REG_SP, top)
        cpu.emu_start(elf["e_entry"], STOP, timeout=3000000, count=5000000)
        require(cpu.reg_read(pc) == STOP and cpu.reg_read(result) == 0, "Filter run failed")
        require(not any(cpu.mem_read(symbols["g_prpl_emb_err_len"], 4)), "RV32 diagnostic")
        actual = cpu.mem_read(symbols["readings"], 512)
        require(actual[len(window):] == b"\xa5" * (512 - len(window)), "Write beyond input window")
        outputs.extend(actual[:len(window)])
    require(cpu.mem_read(end, gap) == b"\xa5" * gap, "Stack exceeded reserve")
    return bytes(outputs)


def validate_record(path, expected, length):
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt") as source:
        report = uart_replay.verify(source, expected, length)
    with opener(path, "rt") as source:
        rows = [list(bytes.fromhex(r[2])) for r in map(json.loads, source)
                if isinstance(r, list) and r[0] == "sample"]
    require(len(rows) == report["samples"], "Wrong window count")
    require(any(r[9:11] != rows[0][9:11] for r in rows), "No changing input to the filter")
    return rows, report


def compare(work, board, rows):
    _, reference = oracle(rows)
    require(len(reference) == len(rows), "Rejected host sample")
    data = b"".join(bytes(row[9:11]) for row in rows)
    with (work / "math.elf").open("rb") as stream:
        measured = run_windows(ELFFile(stream), board, data)
    require(measured == struct.pack(f"<{len(rows)}H", *reference), "RV32 filter differs from host")
    return sha256(measured).hexdigest()


def qualified(cli):
    results = c61_results.read(ROOT)
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        board = compile_filter(cli, work)
        for stats in results["runs"]:
            trace = ROOT / c61_results.DATA / stats["path"]
            rows, summary = validate_record(trace, stats["elf_sha256"], stats["samples"])
            require(all(stats[key] == value for key, value in summary.items()), "Inconsistent record")
            print(stats["path"], len(rows), "compared, filtered SHA-256", compare(work, board, rows))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("trace", nargs="?", type=Path)
    parser.add_argument("--elf")
    parser.add_argument("--samples", type=int)
    args = parser.parse_args()
    if args.trace is None:
        require(not args.elf and args.samples is None, "Select a trace or replay both recorded runs")
        qualified(args.cli.resolve())
        return
    require(args.elf and args.samples is not None, "A new trace needs an ELF digest and sample count")
    rows, report = validate_record(args.trace, args.elf, args.samples)
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        board = compile_filter(args.cli.resolve(), work)
        report["filtered_sha256"] = compare(work, board, rows)
        print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
