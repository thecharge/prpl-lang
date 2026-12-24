"""Exercise the compiled UART example on a private pair of raw POSIX terminals."""

import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import tty
import unittest

ROOT = Path(__file__).resolve().parents[2]
DEMO = ROOT / "examples/embedded_mcu/uart_console"


def build(cli, work):
    cmd = [cli, "build", "--mcu", "esp32c61"]
    source = DEMO / "main.prpl"
    subprocess.run([*cmd, source, "-o", "console.o"], cwd=work, check=True)
    with (work / "console.c").open("wb") as output:
        subprocess.run([*cmd, "--emit-c", source], cwd=work, stdout=output, check=True)
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Wconversion", "-Werror",
                    "-I.", "-c", DEMO / "host.c"], cwd=work, check=True)
    subprocess.run(["cc", "-std=c11", "-O1", "console.c", "host.o", "-lm",
                    "-o", "uart"], cwd=work, check=True)
    return work / "uart"


def frame(*payload):
    data = bytes([len(payload), *payload])
    return b"\x7e" + data + bytes([-sum(data) % 256])


class ConsoleTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        binary = build(self.cli, Path(work.name))
        self.port, slave = pty.openpty()
        self.addCleanup(os.close, self.port)
        try:
            tty.setraw(slave)
            self.device = subprocess.Popen([binary], stdin=slave, stdout=slave)
        finally:
            os.close(slave)
        self.addCleanup(self.stop)

    def stop(self):
        if self.device.poll() is None:
            self.device.terminate()
        self.device.wait(timeout=3)

    def send(self, data):
        self.assertEqual(os.write(self.port, data), len(data))

    def reply(self, status, period):
        expected = frame(129, status, *period.to_bytes(2, "little"))
        data = bytearray()
        while len(data) < len(expected):
            self.assertTrue(select.select([self.port], [], [], 2)[0], data)
            chunk = os.read(self.port, len(expected) - len(data))
            self.assertTrue(chunk)
            data.extend(chunk)
        self.assertEqual(data, expected)

    def test_commands(self):
        self.send(frame(0))
        self.reply(0, 1000)
        change = frame(1, 0, 1)
        self.send(change[:3])
        self.assertFalse(select.select([self.port], [], [], 0.02)[0])
        self.send(change[3:])
        self.reply(0, 256)
        self.send(frame(1, 9, 0) + frame(1, 97, 234) + frame(7))
        for _ in range(3):
            self.reply(1, 256)
        self.send(frame(1, 10, 0)[:-1] + b"\x00")
        self.reply(2, 256)
        self.send(frame(*frame(1, 10, 0), *bytes(249)))
        self.reply(2, 256)
        self.send(frame(1, 10, 0)[:3])
        self.reply(3, 256)
        self.send(frame(0) + frame(1, 10, 0) + frame(1, 96, 234))
        for period in (256, 10, 60000):
            self.reply(0, period)
        self.send(frame(0) * 256)
        for _ in range(256):
            self.reply(0, 60000)


if __name__ == "__main__":
    ConsoleTests.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
