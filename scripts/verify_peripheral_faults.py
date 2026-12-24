"""Inject one fault at a time in a private copy and require the expected VM test to fail."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FAULTS = {
    "streams": [
        ("carry + area", "area", "PDM preserves"),
        ("rate * total - area", "area", "PDM preserves"),
        ("data > 255", "data > 256", "PDM checks"),
        ("low_first? 1: 128", "low_first? 128: 1", "PDM preserves"),
        ("source.height - 1 <=", "source.height - 1 <", "display counts"),
        ("row * source.stride", "row * source.width", "display counts"),
        ("send(x, y, div(pixel, 256))", "send(x, y, pixel % 256)", "display counts"),
        ("source.width <= panel.width - panel.x", "source.width <= panel.width", "display rejects"),
    ],
    "handles": [
        ("defer port_release(handle)", "port_release(handle)", "port scopes return ownership"),
        ("== handle.generation", "> 0", "port rejects stale copies"),
        ("last <= -9223372036854775807", "last < -9223372036854775807", "port generations retire"),
    ],
    "media": [
        ("span.length <= size - span.start", "span.length <= size - span.start + 1", "media validates geometry"),
        ("let unit = div(address, span.unit_bytes)", "let unit = div(address, span.unit_bytes) + 1", "media checks the last full sector"),
        ("let count = op is MediaOp.CheckPage? 0: done", "let count = done", "QSPI checks every page"),
        ("completed: done + result", "completed: done", "SDMMC reports only confirmed bytes"),
        ("size, done)", "size, 0)", "QSPI checks every page"),
    ],
    "storage": [
        ("words[5] != 0", "words[5] == 0", "storage rejects unknown generations"),
        ("if !nv_retained(history.current, verified.previous)", "if false", "storage reports uncertain"),
        ("if left.status is NvStatus.ReadFault", "if false", "storage rejects unknown generations"),
        ("if right.status is NvStatus.ReadFault", "if false", "storage rejects unknown generations"),
        ("!= words[i]", "== words[i]", "storage reports uncertain"),
    ],
    "power": [
        ("if expired ||", "if !expired ||", "watchdog rejects invalid starts"),
        ("elapsed < delay_ms", "elapsed <= delay_ms", "timed wake measures"),
        ("code > 65535", "code >= 65535", "boot causes distinguish"),
    ],
    "usb_routes": [
        ("if other.address == route.address", "if false", "USB configuration rejects"),
        ("data[pos + 2] != owner", "data[pos + 2] > owner", "USB configuration rejects"),
        ("interval != 0", "interval >= 0", "USB endpoint directions"),
        ("size <= 64", "size < 64", "USB endpoint directions"),
    ],
    "targets": [
        ("elapsed >= state.limit_us", "elapsed > state.limit_us", "I2C stretching"),
        ("if mode != target.mode", "if mode == target.mode", "SPI target rejects"),
    ],
    "uart_dma": [
        ("lost > 0 || cursor.gap", "lost > 0 && cursor.gap", "UART counts overwritten"),
        ("count == waiting", "count != waiting", "UART handles a full DMA"),
        ("sample.next + size - waiting", "sample.next + size - waiting + 1", "UART rejects impossible"),
    ],
}


def run(cli, suite, expected=None):
    child = subprocess.run([cli, "test", "--vm", suite], cwd=suite.parent,
                           timeout=45, capture_output=True, text=True)
    output = child.stdout + child.stderr
    failures = [line for line in output.splitlines() if line.startswith("FAIL ")]
    if expected is None:
        if child.returncode != 0 or failures or "0 failed" not in output:
            raise RuntimeError(f"Original test suite failed for {suite.name}\n{output}")
    elif child.returncode <= 0 or not any(line.startswith("FAIL " + expected) for line in failures):
        raise RuntimeError(f"Expected a failed {expected!r} test in {suite.name}\n{output}")


def verify(cli, package):
    for name, changes in FAULTS.items():
        path = package / f"{name}.prpl"
        suite = package / f"{name}_test.prpl"
        source = path.read_text()
        run(cli, suite)
        for before, after, expected in changes:
            if source.count(before) != 1:
                raise RuntimeError(f"Check the fault location in {name} for {before!r}")
            path.write_text(source.replace(before, after))
            run(cli, suite, expected)
        path.write_text(source)
        run(cli, suite)
        print(f"{name} detected {len(changes)} selected faults and passed after restoration.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        copy = shutil.copytree(ROOT / "runtime/embedded", Path(work) / "embedded")
        verify(Path(sys.argv[1]).resolve(strict=True), copy)
