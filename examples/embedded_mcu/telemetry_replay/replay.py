"""Repeat one synthetic UART capture on a Linux host. No physical device access."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import platform
import shutil
import struct
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
SLAB = 65536


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def require(value, message):
    if not value:
        raise ValueError(message)


def recording(program):
    return [json.loads(line.strip().rstrip(",")) for line in program.splitlines() if line.strip().startswith("[")]


def oracle(rows):
    boot = prior = filtered = None
    detached = False
    values = []
    checksum = missing = corrupt = duplicate = stale = resumed = resets = 0
    for row in rows:
        if not row:
            detached = True
            continue
        require(len(row) == 12 and row[:3] == [126, 9, 130], "Broken sample header")
        if sum(row[1:])%256:
            corrupt += 1
            continue
        generation, sequence, sample = struct.unpack("<IHH", bytes(row[3:-1]))
        if generation == boot:
            delta = (sequence-prior) & 65535
            if not delta:
                duplicate += 1
                continue
            if delta >= 32768:
                stale += 1
                continue
            resumed += int(detached)
            missing += delta-1
            filtered = (filtered*3+sample)//4
        else:
            resets += int(boot is not None)
            filtered = sample
        prior, boot, detached = sequence, generation, False
        values.append(filtered)
        checksum = (checksum*31+filtered)%1000000007
    text = (f"accepted={len(values)} missing={missing} corrupt={corrupt} duplicate={duplicate} stale={stale}\n"
            f"reconnected={resumed} reset={resets} last={filtered} checksum={checksum}\n")
    return "".join(f"filtered={value}\n" for value in values)+text, values


def run(cmd, cwd):
    return subprocess.run(cmd, check=True, cwd=cwd, stdout=subprocess.PIPE, timeout=120).stdout


def compile_replay(cli, work, source):
    vm = run([cli, "run", "--vm", source], work)
    flags = [cli, "build", "--mcu", "esp32c61", "--slab-bytes", str(SLAB)]
    run([*flags, source, "-o", "capture.o"], work)
    generated = run([*flags, "--emit-c", source], work)
    (work/"capture.c").write_bytes(generated)
    run(["gcc", "-O2", "-std=c11", "-I.", "capture.c", HERE/"measure.c", "-lm", "-o", "measure"], work)
    run(["zig", "build-obj", "-target", "riscv32-freestanding-none", "-mcpu=generic_rv32+m+a+c",
         "-OReleaseSmall", "-fcompiler-rt", "capture.o", "-femit-bin=runtime.o"], work)
    run(["zig", "ld.lld", "-m", "elf32lriscv", "--no-undefined", "--gc-sections", "-e",
         "prpl_embedded_run", "runtime.o", "-o", "fixture.elf"], work)
    return vm


def measure(cli, work, source):
    original = (HERE/"main.prpl").read_text()
    source.write_text(original)
    expected, values = oracle(recording(original))
    vm = compile_replay(cli, work, source)
    require(vm == expected.encode(), "Unexpected VM output")
    output = run([work/"measure"], work)
    require(output.startswith(vm), "Unexpected host output")
    samples = [list(map(int, row.split())) for row in output[len(vm):].splitlines()]
    require(len(samples) == 1000 and all(ns > 0 and 0 < used <= SLAB for ns, used in samples), "Invalid timing")
    print("Synthetic input with a bad checksum")
    print(expected, end="")
    repaired = original.replace("132, 3, 226]", "132, 3, 225]")
    require(repaired != original, "Missing damaged packet")
    source.write_text(repaired)
    fixed, corrected = oracle(recording(repaired))
    require(run([cli, "run", "--vm", source], work) == fixed.encode(), "VM repair failed")
    run([cli, "build", source, "-o", "repaired"], work)
    require(run([work/"repaired"], work) == fixed.encode(), "Native repair failed")
    print("After correcting one check byte in a temporary copy")
    print(fixed, end="")
    print("Host median ns", sorted(t[0] for t in samples)[499], "slab bytes at exit", max(t[1] for t in samples))
    return dict(kind="synthetic", target="esp32c61", host=platform.machine(), system=platform.system(),
                compiler=digest(cli), slab=SLAB, output=expected, repaired=fixed, filtered=values,
                corrected=corrected, samples=samples, gcc=run(["gcc", "-dumpfullversion"], work).decode().strip(),
                zig=run(["zig", "version"], work).decode().strip(),
                artifacts={name: [file.stat().st_size, digest(file)] for name in
                           ("capture.o", "capture.c", "fixture.elf", "measure") for file in [work/name]})


def simulate(elf, expected):
    from elftools.elf.elffile import ELFFile
    from unicorn import Uc, UC_ARCH_RISCV, UC_MODE_RISCV32, UC_PROT_READ, UC_PROT_WRITE, UC_PROT_EXEC
    from unicorn.riscv_const import UC_RISCV_REG_A0, UC_RISCV_REG_PC, UC_RISCV_REG_RA, UC_RISCV_REG_SP
    cpu = Uc(UC_ARCH_RISCV, UC_MODE_RISCV32)
    modes = {4: UC_PROT_READ, 5: UC_PROT_READ | UC_PROT_EXEC, 6: UC_PROT_READ | UC_PROT_WRITE}
    with elf.open("rb") as stream:
        image = ELFFile(stream)
        symbols = {s.name: s["st_value"] for s in image.get_section_by_name(".symtab").iter_symbols()}
        require(image["e_entry"] == symbols["prpl_embedded_run"], "Unexpected entry")
        for segment in image.iter_segments("PT_LOAD"):
            address = segment["p_vaddr"]
            start = address & ~4095
            end = (address+segment["p_memsz"]+4095) & ~4095
            cpu.mem_map(start, end-start, modes[segment["p_flags"]])
            cpu.mem_write(address, segment.data())
    cpu.mem_map(0x100000, 65536, modes[6])
    stop = 0x200000
    cpu.mem_map(stop, 4096, modes[5])
    records = []
    for _ in range(2):
        cpu.reg_write(UC_RISCV_REG_SP, 0x110000)
        cpu.reg_write(UC_RISCV_REG_RA, stop)
        cpu.emu_start(symbols["prpl_embedded_run"], stop, timeout=5000000, count=5000000)
        require(cpu.reg_read(UC_RISCV_REG_PC) == stop and not cpu.reg_read(UC_RISCV_REG_A0), "RV32 run failed")
        require(not any(cpu.mem_read(symbols["g_prpl_emb_err_len"], 4)), "RV32 stderr")
        length = int.from_bytes(cpu.mem_read(symbols["g_prpl_emb_out_len"], 4), "little")
        require(length == len(expected) and cpu.mem_read(symbols["g_prpl_emb_out"], length) == expected.encode(),
                "Unexpected RV32 output")
        events = struct.unpack("<6I", cpu.mem_read(symbols["prpl_telemetry_ring"], 24))
        require(events[:5] == (1, 0, 0, 2, 1) and 0 < events[5] <= SLAB, "RV32 telemetry failed")
        records.append(list(events))
    require(records[0] == records[1], "RV32 records changed on rerun")
    print("Two simulated RV32 runs matched. Slab bytes at exit", records[0][5])
    return records


def run_project(cli, work, emulate=False):
    project = work/"examples/embedded_mcu/telemetry_replay"
    project.mkdir(parents=True)
    shutil.copyfile(HERE/"pkg.toml", project/"pkg.toml")
    shutil.copyfile(HERE/"filter.prpl", project/"filter.prpl")
    library = work/"runtime/embedded"
    library.mkdir(parents=True)
    for path in (ROOT/"runtime/embedded").iterdir():
        if path.name == "pkg.toml" or (path.suffix == ".prpl" and not path.name.endswith("_test.prpl")):
            shutil.copyfile(path, library/path.name)
    result = measure(cli, work, project/"main.prpl")
    if emulate:
        result["rv32"] = simulate(work/"fixture.elf", result["output"])
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="prpl")
    parser.add_argument("--emulate", action="store_true", help="Also execute the linked RV32 code in Unicorn")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        run_project(Path(shutil.which(args.cli) or args.cli).resolve(strict=True), Path(temp), args.emulate)
