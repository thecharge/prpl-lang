"""C61 board selection, image guards and exact binary telemetry, without a serial port."""
import gzip
import hashlib
import io
import json
import re
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).resolve()
SDK = ROOT / "runtime/esp32c61"
sys.path.insert(0, str(SDK))
import board
import build
import capture
import image
import reconnect
import uart_replay as replay
sys.path.insert(0, str(ROOT / "scripts"))
import c61_results as results


def synthetic(chip=20, minimum=100):
    data = bytearray(48)
    data[0] = 0xE9
    struct.pack_into("<I", data, 4, 0x4080060E)
    struct.pack_into("<H", data, 12, chip)
    struct.pack_into("<HH", data, 15, minimum, 199)
    data[23] = 1
    return bytes(data) + hashlib.sha256(data).digest()


class Board(unittest.TestCase):
    def test_schematic(self):
        report = json.loads(image.output(CLI, "config", "--board", board.BOARD, "--json"))
        board.check_board(report)
        self.assertEqual(report["board"]["mcu"], "esp32c61")
        self.assertEqual(report["board"]["ram_bytes"], 320 * 1024)
        self.assertEqual(report["board"]["flash_bytes"], 8 * 1024 * 1024)
        self.assertEqual(report["ports"]["uart0"]["signals"], {"tx": 11, "rx": 10})
        self.assertEqual(report["ports"]["usb"]["signals"], {"dm": 12, "dp": 13})
        report["ports"]["uart0"]["signals"]["tx"] = 16
        with self.assertRaisesRegex(ValueError, "wiring"):
            board.check_board(report)
        report["ports"]["uart0"]["signals"]["tx"] = 11
        board.check_board(report)

    def test_c6_cannot_replace_c61(self):
        with tempfile.TemporaryDirectory() as name:
            obj = Path(name) / "console.o"
            cmd = [CLI, "build", "--mcu", "esp32c6", board.DEMO / "main.prpl", "-o", obj]
            bad = subprocess.run(cmd, capture_output=True, timeout=60, text=True)
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("esp32c61", bad.stderr)
            self.assertFalse(obj.exists())
            cmd[3] = "esp32c61"
            subprocess.run(cmd, check=True, timeout=60)
            self.assertEqual(obj.read_bytes()[18:20], b"\xf3\x00")
            self.assertIn("#define PRPL_BOARD_STACK_BYTES 24576", obj.with_suffix(".h").read_text())

    def test_reserved_pins_and_repair(self):
        source = board.BOARD.read_text()
        with tempfile.TemporaryDirectory() as name:
            local = Path(name) / "board.toml"
            command = [CLI, "config", "--board", local, "--json"]
            for pin in (7, 8, 9, *range(14, 22)):
                for edit in (source.replace("tx = 11", f"tx = {pin}"),
                             source + f"\n[pins.aux]\nmode='input'\npin={pin}\n"):
                    with self.subTest(pin=pin, direct=edit.endswith(f"pin={pin}\n")):
                        local.write_text(edit)
                        failed = subprocess.run(command, capture_output=True, timeout=20, text=True)
                        self.assertNotEqual(failed.returncode, 0)
                        self.assertIn(f"GPIO{pin}", failed.stderr)
                        self.assertIn("strapping" if pin <= 9 else "memory", failed.stderr)
            local.write_text(source)
            board.check_board(json.loads(image.output(*command)))

    def test_wrong_target_config(self):
        with self.assertRaisesRegex(ValueError, "CONFIG_IDF_TARGET"):
            build.check_config({"IDF_TARGET": "esp32c6"})

    def test_disabled_radios(self):
        baseline = ["esp_system", "esp_driver_uart"]
        link = "Archive member included to satisfy reference\nlibesp_driver_uart.a(uart.c.obj)"
        addresses = "40000a84 A esp_wifi_internal_tx\n40001120 A ble_rom\n40812345 T app_main"
        image.radio_free(baseline, link, addresses)
        for driver in ("esp_wifi", "bt", "nimble", "net80211"):
            with self.subTest(driver=driver):
                with self.assertRaisesRegex(ValueError, "Radio component"):
                    image.radio_free(baseline + [driver], link, addresses)
                with self.assertRaisesRegex(ValueError, "Radio component"):
                    image.radio_free(baseline, link + f"\nlib{driver}.a(tx.c.obj)", addresses)
        for symbol in ("T esp_wifi_start", "t esp_bt_controller_init", "D ble_gatt_context"):
            with self.subTest(symbol=symbol), self.assertRaisesRegex(ValueError, "Radio symbol"):
                image.radio_free(baseline, link, addresses + "\n40880000 " + symbol)
        image.radio_free(baseline, link, addresses)

    def test_c6_header_and_revision(self):
        with self.assertRaisesRegex(ValueError, "ESP32-C61"):
            image.header(synthetic(chip=13))
        with self.assertRaisesRegex(ValueError, "revision"):
            image.header(synthetic(minimum=101))
        with self.assertRaisesRegex(ValueError, "digest"):
            image.header(synthetic()[:-2] + b"xx")
        self.assertEqual(image.header(synthetic()), 0x4080060E)

    def test_unexpected_and_oversized_images(self):
        settings = {"extra_esptool_args": {"chip": "esp32c61"},
                    "flash_settings": {"flash_mode": "dio", "flash_freq": "80m", "flash_size": "8MB"},
                    "app": {"offset": "0x10000"},
                    "flash_files": {"0x0": "bootloader/bootloader.bin",
                                    "0x8000": "partition_table/partition-table.bin",
                                    "0x10000": "prpl_console.bin"}}
        sizes = {image.BOOT: 0x8000, image.TABLE: 4096, image.APP: 1048576}
        for name, limit in sizes.items():
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "oversized"):
                image.check_layout(settings, sizes | {name: limit + 1})
        files = settings["flash_files"] | {"0x9000": "nvs.bin"}
        with self.assertRaisesRegex(ValueError, "offsets"):
            image.check_layout(settings | {"flash_files": files}, sizes)
        image.check_layout(settings, sizes)

    def test_size_counts_padding_and_stack(self):
        layout = [{"name": "DIRAM", "total": 256624, "used": 92000, "free": 164624}]
        symbols = {"_iram_start": 0x40800000, "_heap_start": 0x40800000 + 256624 - 24576}
        with self.assertRaisesRegex(ValueError, "stack"):
            image.budget(layout, symbols)
        symbols["_heap_start"] = 0x40800000 + 92008
        self.assertEqual(image.budget(layout, symbols)["remaining_before_runtime"], 140040)


def frame(kind, *fields):
    body = bytes([len(fields) + 1, kind, *fields])
    return b"\x7e" + body + bytes([-sum(body) % 256])


class Packets(unittest.TestCase):
    def test_schedule_and_frames(self):
        with tempfile.TemporaryDirectory() as name:
            tool = Path(name) / "check"
            subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Wconversion", "-Werror",
                            "-I", SDK / "main", SDK / "main/telemetry.c",
                            ROOT / "tests/hooks/c61_packets.c", "-o", tool], check=True, timeout=30)
            result = subprocess.check_output([tool], timeout=10)
        sample = struct.pack("<IHH", 0xFE010002, 65535, 1000)
        after_gap = struct.pack("<IHH", 0xFE010002, 2, 4030)
        status = struct.pack("<IHIHIII", 0xFE010002, 3, 4030, 1000, 2, 64000, 256)
        self.assertEqual(result, frame(130, *sample) + frame(130, *after_gap) + frame(131, *status))


class Capture(unittest.TestCase):
    def test_require_boot_identity_before_commands(self):
        digest = "f1" * 32
        banner = (f"PRPL_BOOT target=esp32c61 boot=89 elf={digest} psram=2097152 "
                  "period_ms=1000 sample=uptime_ms_low16\r\n").encode()

        class Banner:
            def read_until(self, sep, size):
                return banner

        with self.assertRaisesRegex(ValueError, "ELF digest"):
            capture.identify(Banner(), "aa" * 32)
        report = capture.identify(Banner(), digest)
        self.assertEqual((report["psram"], report["boot"]), (2097152, 89))

    def test_incomplete_or_corrupt_data(self):
        raw = frame(129, 0, 0, 1)
        for data in (raw[:-1], raw[:-1] + b"\x00", raw[1:], b"\x7e\xff"):
            with self.subTest(data=data), self.assertRaises(ValueError):
                capture.receive(io.BytesIO(data), float("inf"))
        self.assertEqual(capture.receive(io.BytesIO(raw), float("inf"))[0], raw)

    def test_timing_and_gaps(self):
        def pair(seq, boot=4):
            data = struct.pack("<IHH", boot, seq, 112)
            status = struct.pack("<IHIHIII", boot, (seq + 1) & 65535, 112, 10, 0, 5123, 812)
            return frame(130, *data) + frame(131, *status)

        def stats(data):
            return capture.sample(io.BytesIO(data), 4, 2, lambda *args: None)

        for following in (pair(1), pair(0, 8), pair(65535)):
            with self.assertRaises(ValueError):
                stats(pair(65535) + following)
        good = stats(pair(65535) + pair(0))
        self.assertEqual((good["samples"], good["heap_low"], good["stack_low"]), (2, 5123, 812))


class Replay(unittest.TestCase):
    def test_disconnect_over_rollover(self):
        first = {"seq": 65535, "uptime_ms": 2**32 - 700, "missed": 2}
        resumed = {"seq": 1, "uptime_ms": 1300, "missed": 2}
        self.assertEqual(reconnect.compare(first, resumed), 1)
        for changed in ({"seq": 65535}, {"missed": 3}, {"uptime_ms": 9300}):
            with self.assertRaises(ValueError):
                reconnect.compare(first, {**resumed, **changed})
        with self.assertRaisesRegex(ValueError, "New boot"):
            reconnect.compare({**first, "boot": 7}, {**resumed, "boot": 8})
        elf = "a7" * 32
        banner = (f"PRPL_BOOT target=esp32c61 boot=15 elf={elf} psram=2097152 "
                  "period_ms=1000 sample=uptime_ms_low16\r\n").encode()
        frame_bytes = frame(130, *struct.pack("<IHH", 15, 0, 1000))
        for before, boot in ((b"tail", None), (b"ROM\n" + banner, 15)):
            data = io.BytesIO(before + frame_bytes)
            self.assertEqual(reconnect.align(data, float("inf"), elf), (frame_bytes, boot))
        with self.assertRaisesRegex(ValueError, "ELF"):
            reconnect.align(io.BytesIO(banner + frame_bytes), float("inf"), "ab" * 32)

    def trace(self, second=4, heap=1234):
        elf = "ab" * 32
        banner = (f"PRPL_BOOT target=esp32c61 boot=7 elf={elf} "
                  "psram=2097152 period_ms=1000 sample=uptime_ms_low16")
        lines = [dict(boot=7, elf_sha256=elf, psram=2097152, banner=banner)]

        def exchange(which, when):
            request, response = replay.EXCHANGES[which]
            lines.extend([["command", when, request], ["input", when + 1, response]])

        for pos in range(11):
            exchange(pos, 10 + 3 * pos)
        for i, now in enumerate([2**32 - 6, second]):
            seq = (65535 + i) % 65536
            data = struct.pack("<IHH", 7, seq, now % 65536)
            status = struct.pack("<IHIHIII", 7, i, now, 10, 0, heap if i else 1500, 512)
            when = 100 + i * 10_000_000
            lines.append(["sample", when, frame(130, *data).hex()])
            lines.append(["health", when + 10, frame(131, *status).hex()])
        exchange(-1, 15_000_000)
        lines.append(dict(samples=2, sequence_gaps=0, period_ms=10, stack_low=512, heap_low=heap,
                          missed_before_window=0, host_interval_min_ns=10_000_000,
                          host_interval_max_ns=10_000_000, host_elapsed_ns=10_000_000,
                          host_bytes_per_second=4000))
        return lines

    def replay(self, rows):
        return replay.verify(map(json.dumps, rows), "ab" * 32, 2)

    def test_validate_clock_wrap_and_full_trace(self):
        result = self.replay(self.trace())
        self.assertEqual(result["board_interval_ms"]["p99"], 10)
        self.assertEqual(result["host_minus_board_ns"], 0)
        self.assertGreater(result["zero_octets"], 0)
        self.assertEqual(result["host_bytes_per_second"], 4000)

    def test_reject_incomplete_or_inconsistent(self):
        for rows in (self.trace()[:-1], self.trace() + [[]],
                     self.trace(second=100), self.trace(heap=2000)):
            with self.assertRaises(ValueError):
                self.replay(rows)
        for pos, key, wrong in ((0, "psram", 0), (1, 2, "7e010100"), (2, 2, "7e04"),
                                (23, 1, 1), (24, 2, "ff"), (-1, "stack_low", 1024)):
            with self.subTest(pos=pos), self.assertRaises(ValueError):
                rows = self.trace()
                rows[pos][key] = wrong
                self.replay(rows)


class PublishedCaptures(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.data = self.root / results.DATA
        self.data.mkdir(parents=True)
        for group in (results.SDK / "sdk.toml", Path("boards/esp32c61_devkitc1_v2.toml")):
            (self.root / group).parent.mkdir(parents=True)
            (self.root / group).write_bytes((ROOT / group).read_bytes())
        for name in ("console.json", "uart.json", "boot1.jsonl.gz", "boot2.jsonl.gz"):
            source = ROOT / results.DATA / name
            payload = (ROOT / "site" / results.DATA / name).read_bytes()
            self.assertEqual(hashlib.sha256(payload).hexdigest(), board.digest(source))
            (self.data / name).write_bytes(payload)

    def test_published_links(self):
        html = results.section(ROOT)
        self.assertIn('id="c61-uart"', html)
        links = re.findall(r'href="([^"]+)" download', html)
        self.assertCountEqual([self.root / link for link in links], self.data.iterdir())

    def test_bound_report_and_firmware(self):
        for name, reason in (("uart.json", "Unreviewed"), ("console.json", "Different console")):
            with self.subTest(name=name):
                path = self.data / name
                original = path.read_bytes()
                path.write_bytes(original + b" ")
                with self.assertRaisesRegex(ValueError, reason):
                    results.read(self.root)
                path.write_bytes(original)
        self.assertEqual([run["samples"] for run in results.read(self.root)["runs"]], [6000, 70000])

    def test_changed_and_missing_data(self):
        path = self.data / "boot1.jsonl.gz"
        original = path.read_bytes()
        raw = gzip.decompress(original)
        path.write_bytes(gzip.compress(raw, mtime=1))
        with self.assertRaisesRegex(ValueError, "differs from original"):
            results.read(self.root)
        path.write_bytes(gzip.compress(raw[:len(raw)//2]))
        with self.assertRaises(ValueError):
            results.read(self.root)
        path.write_bytes(original)
        self.assertEqual(results.read(self.root)["kind"], "physical-uart")


if __name__ == "__main__":
    unittest.main()
