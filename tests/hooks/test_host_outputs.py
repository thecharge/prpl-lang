"""Inspect real targets and execute the host binary, with the PRPL cache disabled."""

from datetime import date
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import unittest


HELLO = "examples/01_hello.prpl"
CLI = Path(sys.argv.pop(1)).resolve()


def command(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE, timeout=180).stdout


def build(source, dest, *flags):
    command(CLI, "build", *flags, source, "-o", dest)
    return dest.read_bytes()


def filetime_vectors():
    epoch = date(1970, 1, 1)
    offset = (epoch - date(1601, 1, 1)).days * 86400 * 10_000_000
    millennial = (date(2000, 1, 1) - epoch).days * 86400 * 10_000_000
    maximum = 2**63 - 1
    for delta in [-1, 0, 1, millennial, time.time_ns() // 100, maximum // 100]:
        yield offset + delta, max(delta * 100, 0)
    yield offset + maximum // 100 + 1, maximum
    yield 2**64 - 1, maximum


class HostOutputs(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def test_selective_drivers(self):
        http = "tests/language/http_fields/main.prpl"
        db = "tests/language/conformance/cases/sec_taint_safe.prpl"
        for source in [HELLO, http, db]:
            with self.subTest(source=source):
                data = build(source, self.root / "source.c", "--emit-c")
                for symbol in [b"#define PRPL_ENABLE_HTTP", b"prpl_http_worker_count("]:
                    self.assertEqual(symbol in data, source == http)
                for symbol in [b"#define PRPL_ENABLE_DB", b"prpl_pg_parse_dsn("]:
                    self.assertEqual(symbol in data, source == db)

    def test_macos(self):
        def macho(arch, cpu):
            data = build(HELLO, self.root / arch, "--target", "macos-" + arch)
            self.assertEqual(data[:4], bytes.fromhex("cffaedfe"))
            self.assertEqual(int.from_bytes(data[4:8], "little"), cpu)
            self.assertEqual(int.from_bytes(data[12:16], "little"), 2)
            self.assertNotIn(b"/.cache/zig/", data)
            self.assertNotIn(os.fsencode(self.root), data)
            return data

        self.assertEqual(macho("aarch64", 0x100000C), macho("arm64", 0x100000C))
        macho("x86_64", 0x1000007)

    def test_linux(self):
        for arch, machine in [("aarch64", 183), ("x86_64", 62)]:
            out = self.root / arch
            data = build(HELLO, out, "--target", "linux-" + arch)
            self.assertEqual(data[:6], b"\x7fELF\x02\x01")
            self.assertEqual(int.from_bytes(data[18:20], "little"), machine)
            if platform.system() == "Linux" and platform.machine() == arch:
                self.assertEqual(command(out), b"Hello, PRPL!\n")

    def test_windows(self):
        source = self.root / "time.prpl"
        source.write_text("use `std/time`\nprint(time.utc_now_ms())\n")
        for arch, machine in [("aarch64", 0xAA64), ("x86_64", 0x8664)]:
            data = build(source, self.root / arch, "--target", "windows-" + arch)
            self.assertEqual(data[:2], b"MZ")
            start = int.from_bytes(data[60:64], "little")
            self.assertEqual(data[start:start + 4], b"PE\0\0")
            self.assertEqual(int.from_bytes(data[start + 4:start + 6], "little"), machine)
            self.assertIn(b"GetSystemTimeAsFileTime\0", data)

    def test_filetime(self):
        build(HELLO, self.root / "hello.c", "--emit-c")
        test = self.root / "epoch.c"
        lines = ['#define PRPL_TEST_FILETIME', '#define main hello_entry', '#include "hello.c"',
                 '#undef main', 'int main(void) {']
        for index, (ticks, expected) in enumerate(filetime_vectors(), start=1):
            high, low = divmod(ticks, 2**32)
            lines.append(f"if (pv_filetime_ns({high}u, {low}u) != {expected}LL) return {index};")
        test.write_text("\n".join([*lines, "return 0;", "}"]))
        out = self.root / "epoch"
        command("cc", "-std=c11", "-fsanitize=undefined", "-fno-sanitize-recover=all",
                test, "-lm", "-pthread", "-o", out)
        command(out)


if __name__ == "__main__":
    os.environ["PRPL_NO_CACHE"] = "1"
    unittest.main()
