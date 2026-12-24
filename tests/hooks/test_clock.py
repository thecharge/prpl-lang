"""Candidate VM and independent binaries against a loopback-only time responder."""

from pathlib import Path
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest


PROGRAM = """use `std/time`
let reading = time.sample()
print(reading.source, reading.quality, reading.synchronized, reading.attempts)
print(reading.host_ms, reading.epoch_ms, reading.stratum)
print(reading.offset_us, reading.delay_us, reading.uncertainty_us)
print(reading.reason)
if !reading.synchronized {
    print(`clock rejected`)
}
"""

OFFLINE = """use `std/time`
let reading = time.sample()
assert(reading.host_ms == reading.epoch_ms)
assert(time.utc_now_ms() > 0)
assert(time.utc_now_ns() > 0)
print(reading.source, reading.quality, reading.attempts)
"""

CONFIG = """[package]
name = "clock-reader"
version = "0.1.0"
license = "MIT"
level = 2

[capabilities]
net = {permit}
"""

SERVER = """[ntp]
host = "{host}"
port = {port}
deadline_ms = {deadline}
retries = {retries}
"""

SECOND = 1 << 32
EPOCH = 2208988800


def wire(value):
    return (value % (1 << 64)).to_bytes(8, "big")


def answer(query, kind):
    reply = bytearray(48)
    reply[0] = 0x24
    reply[1] = 3
    reply[8:12] = (8192).to_bytes(4, "big")
    sent = int.from_bytes(query[40:48], "big")
    reply[16:24] = wire(sent - SECOND)
    reply[24:32] = wire(sent)
    reply[32:40] = reply[40:48] = wire(sent + SECOND // 4)
    if kind == "mismatch":
        reply[31] ^= 1
    elif kind == "stale":
        reply[16:24] = wire(sent - SECOND * 100000)
    elif kind == "stratum":
        reply[1] = 16
    elif kind == "leap":
        reply[0] |= 0xC0
    elif kind == "mode":
        reply[0] = 0x23
    elif kind == "short":
        return reply[:32]
    return reply


class Loopback:
    def __init__(self):
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.socket.bind(("127.0.0.1", 0))
        self.port = self.socket.getsockname()[1]
        self.socket.settimeout(0.02)
        self.stop = threading.Event()
        self.requests = []
        self.actions = []
        self.worker = threading.Thread(target=self.respond)
        self.worker.start()

    def respond(self):
        while not self.stop.is_set():
            try:
                packet, peer = self.socket.recvfrom(1024)
            except TimeoutError:
                continue
            self.requests.append((packet, time.time_ns(), peer))
            if self.actions:
                for kind in self.actions.pop(0):
                    self.socket.sendto(answer(packet, kind), peer)

    def close(self):
        self.stop.set()
        self.worker.join()
        self.socket.close()


class Clock(unittest.TestCase):
    def setUp(self):
        self.work = tempfile.TemporaryDirectory()
        self.addCleanup(self.work.cleanup)
        self.directory = Path(self.work.name)
        self.server = Loopback()
        self.addCleanup(self.server.close)
        self.source = self.directory / "main.prpl"
        self.manifest = self.directory / "pkg.toml"
        self.source.write_text(PROGRAM)
        self.configure()

    def configure(self, permit=True, host="127.0.0.1", deadline=180, retries=1):
        self.manifest.write_text(CONFIG.format(permit=str(permit).lower()) +
                                 SERVER.format(port=self.server.port, host=host,
                                               deadline=deadline, retries=retries))

    def command(self, *args, status=0):
        result = subprocess.run(args, cwd=self.directory, text=True, capture_output=True,
                                env=dict(os.environ, PRPL_NO_CACHE="1"), timeout=60)
        self.assertEqual(result.returncode, status, result.stderr)
        return result.stdout.splitlines() if not status else result.stderr

    def consumers(self):
        self.command(self.cli, "check", "main.prpl")
        self.command(self.cli, "build", "main.prpl", "-o", "reader")
        self.assertEqual(self.server.requests, [])
        return [[self.cli, "run", "--vm", "main.prpl"], ["./reader"]]

    def test_invalid_manifest_and_recovery(self):
        original = self.manifest.read_text()
        for key, value in [("port", 0), ("port", 65536), ("deadline_ms", 0),
                           ("deadline_ms", 10001), ("retries", -1), ("retries", 4)]:
            config = [f"{key} = {value}" if s.startswith(key + " =") else s
                      for s in original.splitlines()]
            self.manifest.write_text("\n".join(config))
            self.assertIn("E050", self.command(self.cli, "check", "main.prpl", status=3))
        self.manifest.write_text(original)
        self.command(self.cli, "check", "main.prpl")
        self.assertEqual(self.server.requests, [])

    def test_offline(self):
        self.manifest.write_text(CONFIG.format(permit="true"))
        self.source.write_text(OFFLINE)
        for args in self.consumers():
            self.assertEqual(self.command(*args), ["host local 0"])
        self.assertEqual(self.server.requests, [])

    def test_format_and_monotonic(self):
        self.source.write_text("""use `std/time`
let start = time.monotonic_ns()
print(time.format(0, `UTC`, `%Y`) or exit)
assert(time.monotonic_ns() >= start)
""")
        for args in self.consumers():
            self.assertEqual(self.command(*args), ["1970"])
        self.assertEqual(self.server.requests, [])

    def fallback(self, lines, attempts, reason):
        self.assertEqual(lines[0], f"host fallback false {attempts}")
        host, selected, stratum = map(int, lines[1].split())
        self.assertGreater(host, 0)
        self.assertEqual((selected, stratum), (host, 0))
        self.assertEqual(lines[2:], ["0 0 0", reason, "clock rejected"])

    def test_denial(self):
        self.configure(permit=False, host="unresolved.invalid")
        for args in self.consumers():
            self.fallback(self.command(*args), 0, "network time requires the net capability")
        self.assertEqual(self.server.requests, [])

    def check_request(self, host, packet, received, peer):
        self.assertEqual(peer[0], "127.0.0.1")
        self.assertEqual(packet[:40], bytes([35]) + bytes(39))
        self.assertEqual(len(packet), 48)
        sent = int.from_bytes(packet[40:], "big")
        sent_ms = sent * 1000 // SECOND - EPOCH * 1000
        self.assertLessEqual(host - 1, sent_ms)
        self.assertLessEqual(sent_ms, received // 1_000_000 + 1)
        self.assertLess(received // 1_000_000 - sent_ms, 200)

    def accepted(self, lines, attempts):
        self.assertEqual(lines[0], f"ntp unauthenticated true {attempts}")
        host, epoch, stratum = map(int, lines[1].split())
        offset, delay, uncertainty = map(int, lines[2].split())
        self.assertEqual(stratum, 3)
        self.assertGreaterEqual(delay, 0)
        self.assertLessEqual(abs(offset * 2 + delay - 500000), 3)
        self.assertEqual(uncertainty, (delay + 1) // 2 + 125001)
        self.assertGreaterEqual(epoch, host + offset // 1000)
        self.assertEqual(len(self.server.requests), attempts)
        for request in self.server.requests:
            self.check_request(host, *request)

    def test_recover(self):
        for args in self.consumers():
            for actions in [[["valid"]], [[], ["valid"]],
                            [["mismatch", "stale", "stratum", "leap", "short", "mode", "valid"]]]:
                self.server.requests.clear()
                self.server.actions = list(actions)
                self.accepted(self.command(*args), len(actions))

    def test_reject_and_recover_without_restart(self):
        self.configure(retries=0, deadline=60)
        self.source.write_text("use `std/time`\nfor i in [1, 2, 3, 4] {\n" +
                               "\n".join("    " + line for line in PROGRAM.splitlines()[1:]) + "\n}\n")
        for args in self.consumers():
            self.server.requests.clear()
            self.server.actions = [["mismatch"], ["stale"], ["stratum"], ["valid"]]
            lines = self.command(*args)
            self.fallback(lines[:5], 1, "time response does not match the request")
            self.fallback(lines[5:10], 1, "time response is stale or out of order")
            self.fallback(lines[10:15], 1, "time server reported invalid quality")
            self.assertEqual(len(self.server.requests), 4)
            self.server.requests[:] = self.server.requests[-1:]
            self.accepted(lines[15:], 1)

    def traced(self, args):
        trace = self.directory / "calls"
        calls = "socket,connect,close,clock_settime,settimeofday,adjtimex,clock_adjtime"
        output = self.command("strace", "-f", "-qq", "-e", "trace=" + calls,
                              "-o", str(trace), *args)
        log = trace.read_text()
        self.assertNotRegex(log, r"(?:clock_settime|settimeofday|adjtimex|clock_adjtime)\(")
        return output, log

    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("strace"), "Linux strace")
    def test_system_calls(self):
        for permit in [False, True]:
            self.server.requests.clear()
            self.configure(permit=permit, host="127.0.0.1" if permit else "unresolved.invalid",
                           deadline=160, retries=0)
            for args in self.consumers():
                self.server.requests.clear()
                if not permit:
                    lines, log = self.traced(args)
                    self.fallback(lines, 0, "network time requires the net capability")
                    self.assertNotIn("socket(", log)
                    continue
                for action in [[], ["valid"]]:
                    self.server.requests.clear()
                    self.server.actions = [action]
                    lines, log = self.traced(args)
                    opened = re.findall(r"socket\(AF_INET, SOCK_DGRAM[^\n]*?= (\d+)", log)
                    self.assertEqual(len(opened), 1, log)
                    self.assertRegex(log.split("socket(AF_INET, SOCK_DGRAM")[-1],
                                     rf"close\({opened[0]}\)\s+= 0")
                    if action:
                        self.accepted(lines, 1)
                    else:
                        self.fallback(lines, 1, "time server deadline expired")
        self.server.requests.clear()
        self.manifest.write_text(CONFIG.format(permit="true"))
        self.source.write_text(OFFLINE)
        for args in self.consumers():
            lines, log = self.traced(args)
            self.assertEqual(lines, ["host local 0"])
            self.assertNotIn("socket(", log)

    def test_documented_results(self):
        root = Path(__file__).resolve().parents[2]
        source = (root / "tests/language/clock_sample.prpl").read_text()
        guide = (root / "docs/guides/stdlib-reference.md").read_text().split("## Read the clock\n")[1]
        example = guide.split("```prpl\n")[1].split("\n```")[0]
        self.assertEqual(source.split("// expect:")[0].strip(), example)
        settings = guide.split("```toml\n")[1].split("\n```")[0]
        outputs = [part.split("\n```")[0].splitlines() for part in guide.split("```text\n")[1:3]]
        self.source.write_text(example + "\n")
        for configured in [False, True]:
            self.server.requests.clear()
            base = CONFIG.split("[capabilities]")[0]
            endpoint = settings.replace("port = 123", f"port = {self.server.port}")
            self.manifest.write_text(base + (endpoint if configured else ""))
            for args in self.consumers():
                self.server.requests.clear()
                self.server.actions = [["valid"]]
                self.assertEqual(self.command(*args), outputs[int(configured)])
                self.assertEqual(len(self.server.requests), int(configured))

    def test_deadline(self):
        self.configure(deadline=160, retries=3)
        for args in self.consumers():
            self.server.requests.clear()
            start = time.monotonic()
            self.fallback(self.command(*args), 4, "time server deadline expired")
            elapsed = time.monotonic() - start
            self.assertTrue(0.14 <= elapsed < 1.0, elapsed)
            self.assertEqual(len(self.server.requests), 4)

    def test_legacy_scalars(self):
        self.source.write_text("""use `std/time`
let start = time.monotonic_ns()
print(time.utc_now_ms())
print(time.utc_now_ns())
assert(time.monotonic_ns() >= start)
""")
        for args in self.consumers():
            self.server.requests.clear()
            self.server.actions = [["valid"], ["valid"]]
            result = self.command(*args)
            self.assertEqual(len(self.server.requests), 2)
            for value, divisor, request in zip(result, [1, 1000000], self.server.requests):
                self.assertAlmostEqual(int(value) // divisor, request[1] // 1000000 + 250, delta=50)


if __name__ == "__main__":
    Clock.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
