"""Bind the Linux replay and the example archive to one reviewed synthetic input."""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile
import zipfile

import c61_results

ROOT = Path(__file__).resolve().parents[1]
DEMO = Path("examples/embedded_mcu/telemetry_replay")
RECEIPT = Path("benchmarks/embedded/telemetry.json")
REVIEWED = "35e7f7fb505b1b82ba7282ad2e7287f0f59532568363ff0cf62c53a389572b8d"
sys.path.insert(0, str(ROOT/DEMO))
import replay


def sources(root):
    paths = [DEMO/name for name in ("main.prpl", "filter.prpl", "pkg.toml", "measure.c", "replay.py", "README.md")]
    paths.extend([Path("LICENSE"), Path("runtime/embedded/pkg.toml"), Path("boards/esp32c61_devkitc1_v2.toml")])
    paths.extend(p.relative_to(root) for p in (root/"runtime/embedded").glob("*.prpl")
                 if not p.name.endswith("_test.prpl"))
    for name in ("uart_console", "streams"):
        paths.extend(DEMO.parent/name/file for file in ("host.c", "main.prpl", "pkg.toml"))
    paths.extend(Path("tests/hooks")/f"test_embedded_{test}.py" for test in ("uart", "streams"))
    return {str(path): replay.digest(root/path) for path in sorted(paths)}


def collect(cli, destination):
    before = sources(ROOT)
    with tempfile.TemporaryDirectory() as work:
        result = replay.run_project(cli.resolve(strict=True), Path(work), emulate=True)
    replay.require(before == sources(ROOT), "Source changed during replay")
    result["sources"] = before
    with destination.open("x") as stream:
        json.dump(result, stream, sort_keys=True, separators=(",", ":"))
        stream.write("\n")


def validate(root, record):
    replay.require(record["sources"] == sources(root), "Different embedded replay sources")
    program = (root/DEMO/"main.prpl").read_text()
    for source, output, filters in [(program, "output", "filtered"),
                                    (program.replace("132, 3, 226]", "132, 3, 225]"), "repaired", "corrected")]:
        expected, values = replay.oracle(replay.recording(source))
        replay.require(record[output] == expected and record[filters] == values, "Incorrect replay")
    replay.require(len(record["filtered"]) == 5 and len(record["corrected"]) == 6, "Missing repair")
    replay.require(record["kind"] == "synthetic" and record["target"] == "esp32c61", "Wrong input or preset")
    replay.require(record["system"] == "Linux" and record["host"] == "x86_64", "Wrong host")
    samples = record["samples"]
    replay.require(len(samples) == 1000 and all(ns > 0 and 0 < used <= replay.SLAB for ns, used in samples),
                   "Missing or invalid timing")
    a, b = record["rv32"]
    replay.require(a == b and a[:5] == [1, 0, 0, 2, 1] and 0 < a[5] <= replay.SLAB, "Invalid RV32 events")


def read(root):
    raw = (root/RECEIPT).read_bytes()
    replay.require(sha256(raw).hexdigest() == REVIEWED, "Unreviewed embedded replay")
    record = json.loads(raw)
    validate(root, record)
    return record


def copy_results(root, out):
    record = read(root)
    c61_results.copy_results(root, out)
    directory = out/"benchmarks"
    (directory/"telemetry.json").write_bytes((root/RECEIPT).read_bytes())
    with zipfile.ZipFile(directory/"peripherals.zip", "w") as archive:
        for path, digest in record["sources"].items():
            data = (root/path).read_bytes()
            replay.require(sha256(data).hexdigest() == digest, "Changed archive member")
            entry = zipfile.ZipInfo(path)
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)


def section(root):
    record = read(root)
    samples = sorted(t for t, _ in record["samples"])
    used = max(size for _, size in record["samples"])
    return f"""<section class="bench-panel" id="embedded-replay">
      <h2>Which readings survived a disconnect?</h2>
      <p>Five of eight synthetic readings passed. The receiver skipped a duplicate, a stale reading and a damaged frame.
      Repairing one check byte recovered the sixth reading. One missing sequence number remained.</p>
      <table><thead><tr><th>Eight frames per run</th><th>Time per run</th><th>Slab bytes at exit</th></tr></thead>
      <tbody><tr><td>Linux x86-64, GCC {record['gcc']}</td>
      <td>{samples[499]/1000:.3f} µs p50 · {samples[989]/1000:.3f} µs p99</td><td>{used:,}</td></tr>
      <tr><td>Simulated RV32, two runs</td><td>Untimed</td><td>{record['rv32'][0][5]:,}</td></tr></tbody></table>
      <p>Host times cover 1,000 calls to the generated C function after one warmup, including filtering and formatting.
      Both runs used a 65,536-byte slab. Exit counts do not measure peak usage.
      The ESP32-C61 preset supplied the target for this synthetic example.</p>
      <p><a href="examples/README.html#embedded-replay">Replay the failure and repair</a> ·
      <a href="benchmarks/peripherals.zip" download>Example workspace</a> ·
      <a href="benchmarks/telemetry.json" download>Samples, output and file hashes</a></p>
      {c61_results.section(root)}</section>"""


if __name__ == "__main__":
    collect(Path(sys.argv[1]), Path(sys.argv[2]))
