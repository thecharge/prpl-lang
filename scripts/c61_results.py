"""Bind two recorded UART runs to their physical console image. Always offline."""
import gzip
from hashlib import sha256
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
DATA = Path("benchmarks/embedded/c61")
SDK = Path("runtime/esp32c61")
sys.path.insert(0, str(ROOT / SDK))
from board import digest, require
from uart_replay import verify

MANIFEST = "c9bfe17feeba93733e1ee9268ed5394ac4898a0d3317b102b20ad501182309ba"
REVIEWED = "5d052152fc3918b968520a7af3ce61a4c007edc896fddc352e2edb4a4ee3a664"
RUNS = (("boot1.jsonl.gz", 6000), ("boot2.jsonl.gz", 70000))


def inspect(root, index):
    name, count = RUNS[index]
    descriptor = root / DATA / "console.json"
    require(digest(descriptor) == MANIFEST, "Different console manifest")
    firmware = json.loads(descriptor.read_bytes())
    require(firmware["target"]["chip"] == "esp32c61", "Wrong chip")
    require(firmware["board_sha256"] == digest(root / "boards/esp32c61_devkitc1_v2.toml"),
            "Board differs from captured console")
    require(firmware["sdk_sha256"] == digest(root / SDK / "sdk.toml"), "Different SDK")
    trace = root / DATA / name
    with gzip.open(trace) as stream:
        raw = stream.read(20_000_001)
    require(len(raw) <= 20_000_000, "Oversize UART capture")
    report = verify(raw.splitlines(), firmware["image"]["elf_sha256"], count)
    require(report["psram"] == 2**21 and report["zero_octets"] > count, "Module or data mismatch")
    require(report["missed_before_window"] == 0, "Missed a deadline during setup")
    return dict(report, path=name, trace_sha256=sha256(raw).hexdigest(), archive_sha256=digest(trace))


def collect(root):
    reports = [inspect(root, i) for i in range(len(RUNS))]
    require(len({row["boot"] for row in reports}) == len(RUNS), "Missing independent reset")
    return {"kind": "physical-uart", "manifest_sha256": MANIFEST, "runs": reports}


def read(root):
    raw = (root / DATA / "uart.json").read_bytes()
    require(sha256(raw).hexdigest() == REVIEWED, "Unreviewed C61 report")
    record = json.loads(raw)
    require(record == collect(root), "C61 report differs from original UART capture")
    return record


def section(root):
    stats = read(root)["runs"][-1]
    return f"""<h3 id="c61-uart">Physical UART on an ESP32-C61-DevKitC-1 v2.0</h3>
      <p>The console sent uptime every {stats['period_ms']} ms at {stats['baud']:,} baud.
      The host received {stats['samples']:,} readings and the same number of health frames.
      The device reported {stats['missed_in_window']} missed deadlines.
      The host counted {stats['sequence_gaps']} gaps.</p>
      <table><thead><tr><th>Linux receiver</th><th>Board heap free, minimum</th>
      <th>Main stack free, minimum</th></tr></thead>
      <tbody><tr><td>{stats['host_bytes_per_second']:,.2f} bytes/s</td>
      <td>{stats['heap_low']:,} bytes</td><td>{stats['stack_low']:,} bytes</td></tr></tbody></table>
      <p>The 99th percentile of absolute arrival jitter was {stats['host_abs_jitter_ns']['p99']/1e6:.3f} ms.
      That includes USB and host scheduling. The board clock resolves 1 ms.
      The sample source was the board timer. The filter ran separately in RV32 emulation.</p>
      <p><a href="{DATA.as_posix()}/uart.json" download>Two captures and their hashes</a> ·
      <a href="{DATA.as_posix()}/console.json" download>Tested firmware manifest</a> ·
      <a href="{DATA.as_posix()}/boot1.jsonl.gz" download>6,000 readings</a> ·
      <a href="{DATA.as_posix()}/boot2.jsonl.gz" download>70,000 readings</a></p>"""


def copy_results(root, out):
    read(root)
    destination = out / DATA
    destination.mkdir(parents=True, exist_ok=True)
    for name in ("console.json", "uart.json", *(n for n, _ in RUNS)):
        (destination / name).write_bytes((root / DATA / name).read_bytes())


if __name__ == "__main__":
    print(json.dumps(read(ROOT), sort_keys=True, indent=2))
