"""Run the fixed-slab button program on the host. Never open a serial port."""
import ctypes as c
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).absolute()
SDK = ROOT / "runtime/esp32c61"
sys.path.insert(0, str(SDK))
import panel_trace
import panel_capture


class State(c.Structure):
    _fields_ = [("last", c.c_uint32), ("stable", c.c_uint8), ("candidate", c.c_uint8),
                ("remaining", c.c_uint8), ("lamp", c.c_uint8)]


def compile_host(work):
    cmd = [CLI, "build", "--mcu", "esp32c61"]
    source = SDK / "panel/main.prpl"
    subprocess.run([*cmd, source, "-o", "console.o"], cwd=work, check=True, timeout=60)
    with (work / "console.c").open("wb") as target:
        subprocess.run([*cmd, "--emit-c", source], cwd=work, stdout=target, check=True, timeout=60)
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Wconversion", "-Werror", "-fPIC",
                    "-I.", "-c", SDK / "main/panel.c"], cwd=work, check=True, timeout=30)
    subprocess.run(["cc", "-std=c11", "-O2", "-fPIC", "-shared", "panel.o", "console.c",
                    "-Wl,--no-undefined", "-lm", "-o", "panel.so"], cwd=work, check=True, timeout=90)
    lib = c.CDLL(str(work / "panel.so"))
    lib.panel_encode.argtypes = [c.c_uint8, c.POINTER(c.c_uint8)]
    lib.panel_encode.restype = c.c_bool
    lib.panel_sample.argtypes = [c.POINTER(State), c.c_bool, c.c_uint32, c.c_uint32]
    lib.panel_sample.restype = c.c_bool
    return lib


class Panel(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.lib = compile_host(Path(temp.name))

    def test_arm_only_the_panel_image(self):
        class Console:
            def __init__(self):
                self.sent = []

            def read_until(self, sep, size):
                return b"PRPL_PANEL elf=" + b"b" * 64 + b"\r\n"

            def write(self, data):
                self.sent.append(data)
                return len(data)

        port = Console()
        with self.assertRaisesRegex(ValueError, "Unexpected panel image"):
            panel_capture.arm(port, "a" * 64)
        self.assertEqual(port.sent, [])
        panel_capture.arm(port, "b" * 64)
        self.assertEqual(port.sent, [b"S"])

    def test_wire_order_and_reset(self):
        for lamp, grb in enumerate((0, 0x004000, 0x400000, 0x000040, 0x404040)):
            wire = (c.c_uint8 * 268)(*([255] * 268))
            self.assertTrue(self.lib.panel_encode(lamp, wire))
            bits = "".join(f"{n:08b}" for n in wire)
            code = "".join("1110" if bit == "1" else "1000" for bit in f"{grb:024b}")
            self.assertEqual(bits, "0" * 1024 + code + "0" * 1024)
        self.assertFalse(self.lib.panel_encode(5, wire))
        self.assertTrue(self.lib.panel_encode(0, wire))

    def test_stale_clock_leaves_state_unchanged(self):
        state = State(last=100)
        self.assertFalse(self.lib.panel_sample(c.byref(state), True, 99, 0))
        self.assertEqual(bytes(state), bytes(State(last=100)))
        self.assertTrue(self.lib.panel_sample(c.byref(state), True, 101, 0))
        self.assertEqual((state.candidate, state.remaining), (1, 30))

    def trace(self, physical_input):
        start = 2**32 - 5015
        state = State(last=start)
        rows = ["PRPL_PANEL elf=" + "a" * 64]
        for i in range(6000):
            raw = int(physical_input(i))
            self.assertTrue(self.lib.panel_sample(c.byref(state), raw, start + i * 10, i * 10))
            rows.append(f"P {i} {i*10} {raw} {state.stable} {state.candidate} {state.remaining} {state.lamp}")
        return [*rows, "PANEL_DONE"]

    def test_bounce_across_tick_wrap(self):
        rows = self.trace(lambda i: i in (499, 545) or 501 <= i < 544)
        for pos, entry in [(0, "PRPL_PANEL elf=" + "b" * 64), (1, "P 0 0 0 0 0 0 4"),
                           (503, "P 502 5020 1 1 1 0 4"), (-1, "PANEL_FAILED")]:
            with self.subTest(pos=pos), self.assertRaises(ValueError):
                bad = rows.copy()
                bad[pos] = entry
                panel_trace.verify(bad, "a" * 64)
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            panel_trace.verify(rows[1:], "a" * 64)
        result = panel_trace.verify(rows, "a" * 64)
        self.assertEqual(result["button_edges"], [{"ms": 5040, "pressed": True},
                                                  {"ms": 5490, "pressed": False}])
        self.assertEqual([r["lamp"] for r in result["lamp_requests"]], [1, 2, 3, 0, 4, 0])

    def test_requires_observed_press_and_release(self):
        for sample in (lambda i: False, lambda i: i > 500):
            with self.assertRaisesRegex(ValueError, "press and release"):
                panel_trace.verify(self.trace(sample), "a" * 64)


if __name__ == "__main__":
    unittest.main()
