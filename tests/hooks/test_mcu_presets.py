"""Check all MCU examples and regenerate their guides only from successful builds."""
from collections import deque
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).resolve()
WRITE = "--write-guides" in sys.argv
if WRITE:
    sys.argv.remove("--write-guides")
sys.path.insert(0, str(ROOT / "scripts"))
from mcu_guides import verify_guides
EXAMPLES = ROOT / "examples/embedded_mcu"
DRIVER = ROOT / "crates/prpl-cli/tests/support/embedded_builtin.c"


def pid():
    position = total = prior = 0
    for _ in range(8):
        error = 500 - position
        total += error
        pwm = min(1000, max(-1000, 4 * error + int(total / 8) + 2 * (error - prior)))
        position += int(pwm / 10)
        prior = error
    return f"rp2040_measured={position} last_pwm={pwm}"


def filter_sum():
    readings = [120, 120, 120, 124, 132, 160, 148, 120]
    return sum((a + 2 * b + c) // 4 for a, b, c in zip(readings, readings[1:], readings[2:]))


def computations():
    last_four = deque(range(1, 12), maxlen=4)
    code = int("".join(f"{n:02}" for n in last_four))
    yield "ch32v307", "ch32v307_ring", f"ch32v307_next=3 samples={code}"
    yield "ch32v003", "wch_ch32v_pwm_control", f"wch_ch32v_duty_sum={sum(range(0, 1001, 100))}"
    checksum = sum(x * w for x, w in zip([245, 610, 3312], [31, 17, 13])) % 65535
    yield "esp32c3", "esp32c3_telemetry_node", f"esp32c3_temp=245 mv=3312 crc={checksum}"
    missing = set(range(254, 263)) - {254, 255, 256, 259, 260, 262}
    yield "esp32c6", "esp32c6_packets", f"esp32c6_last=6 missing={len(missing)}"
    yield "esp32c61", "bus_inspector/main", ("CAN FD id=291 dlc=9 valid=true accepted=true\n"
                                            "USB request=6 value=256 length=18\n"
                                            "USB endpoint offset=9 address=129")
    yield "rp2040", "rp2040_pid_controller", pid()
    yield "stm32f4", "stm32f4_sensor_filter", "stm32f4_filtered=153"
    yield "stm32h7", "stm32h7_filter", f"stm32h7_sum={filter_sum()}"


def run(cli, *args):
    return subprocess.check_output([cli, *args], timeout=60, text=True)


class Presets(unittest.TestCase):
    def compare(self, chip, program, expected):
        with tempfile.TemporaryDirectory() as name:
            work = Path(name)
            board, = (ROOT / "boards").glob(chip + "_*.toml")
            local = work / "board.toml"
            local.write_bytes(board.read_bytes())
            report = json.loads(run(CLI, "config", "--board", local, "--json"))
            info = tomllib.loads(board.read_text())["board"]
            self.assertEqual(report["board"], info)
            self.assertEqual(report["physical"], "unverified")
            arch = info["arch"]
            if chip == "esp32c61":
                source = EXAMPLES / "bus_inspector/main.prpl"
                self.assertEqual(program, source.read_text())
                manifest = tomllib.loads(source.with_name("pkg.toml").read_text())
                self.assertEqual((source.parent / manifest["build"]["board"]).resolve(), board)
            else:
                source = work / "main.prpl"
                source.write_text(program)
            observed = run(CLI, "run", "--vm", source)
            self.assertEqual(observed, expected + "\n")
            build = ["build", "--mcu", chip]
            obj = work / "embedded.o"
            run(CLI, *build, source, "-o", obj)
            machine = int.from_bytes(obj.read_bytes()[18:20], "little")
            self.assertEqual(machine, {"riscv32": 243, "arm-cortex-m": 40}[arch])
            unit = work / "program.c"
            unit.write_text(run(CLI, *build, "--emit-c", source))
            output = work / "host"
            run("cc", "-O2", "-ffreestanding", "-fno-builtin", "-I", work, unit, DRIVER, "-lm", "-o", output)
            self.assertEqual(run(output), observed)
            sizes = list(map(int, run("size", obj).splitlines()[-1].split()[:3]))
            macros = {key: int(value) for line in obj.with_suffix(".h").read_text().splitlines()
                      if line.startswith(("#define PRPL_BOARD_", "#define PRPL_OBJECT_"))
                      for _, key, value in [line.split()]}
            self.assertEqual(macros["PRPL_BOARD_RAM_BYTES"], info["ram_bytes"])
            self.assertEqual(macros["PRPL_BOARD_FLASH_BYTES"], info["flash_bytes"])
            self.assertEqual(macros["PRPL_BOARD_STACK_BYTES"], info.get("stack_bytes", 0))
            self.assertEqual(macros["PRPL_OBJECT_STATIC_BYTES"], sum(sizes[1:]))
            self.assertEqual(macros["PRPL_OBJECT_LOAD_BYTES"], sum(sizes[:2]))
            print(chip, observed.strip(), sizes)
            return board, report, sizes, observed

    def test_examples(self):
        receipts = {}
        for chip, name, expected in computations():
            with self.subTest(chip=chip):
                source = EXAMPLES / f"{name}.prpl"
                receipts[chip] = (source, *self.compare(chip, source.read_text(), expected))
        verify_guides(receipts, WRITE)

    @unittest.skipUnless(os.name == "posix", "POSIX pipe semantics")
    def test_closed_report_pipe_and_recovery(self):
        for mode in ("--json", "--markdown"):
            command = [CLI, "config", "--board", ROOT / "boards/rp2040_pico.toml", mode]
            reader, writer = os.pipe()
            os.close(reader)
            with os.fdopen(writer, "wb") as stream:
                result = subprocess.run(command, stdout=stream, stderr=subprocess.PIPE, timeout=10)
            self.assertEqual((result.returncode, result.stderr), (0, b""))
            if Path("/dev/full").exists():
                with open("/dev/full", "wb") as full:
                    result = subprocess.run(command, stdout=full, stderr=subprocess.PIPE, timeout=10)
                self.assertEqual(result.returncode, 3)
                self.assertIn(b"Cannot write stdout", result.stderr)
            self.assertIn("rp2040", run(*command))

    def test_clamp_limits(self):
        filter_code = (EXAMPLES / "stm32f4_sensor_filter.prpl").read_text().split("fn main")[0]
        self.compare("stm32f4", filter_code + "print(ema_update(0, -8), ema_update(255, 800))\n", "0 255")
        pwm = (EXAMPLES / "wch_ch32v_pwm_control.prpl").read_text().split("fn main")[0]
        self.compare("ch32v003", pwm + "print(duty_cycle_permille(-1, 10), duty_cycle_permille(1, 0), "
                     "duty_cycle_permille(11, 10))\n", "0 0 1000")


if __name__ == "__main__":
    unittest.main()
