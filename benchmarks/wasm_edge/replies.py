"""Check a single C11 process, a single CLI VM and a single Chromium module on Linux."""
import json
from pathlib import Path
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from qualification_identity import identity
from release_receipts import digest

HERE = Path("benchmarks/wasm_edge")
PROGRAM = HERE / "replies.prpl"
BROWSER = HERE / "replies.mjs"
MIB = 1024 * 1024
TICKETS = [f"{i:03d}" for i in range(1, 101)]


def stable(samples, peak):
    if len(samples) != 100 or min(samples) <= 0 or peak >= 64 * 1024 or max(samples) >= 64 * 1024:
        raise ValueError("VM RSS outside budget or incomplete")
    # Exclude warmup. Compare ten-reply medians to tolerate allocator reuse.
    medians = [statistics.median(samples[i:i+10]) for i in range(10, 100, 10)]
    if medians[-1] > medians[0] + 1024 or all(a < b for a, b in zip(medians, medians[1:])):
        raise ValueError(f"Sustained VM RSS growth in KiB {medians}")


def check_limits():
    for series in ([1024] * 99, [65536] * 100, range(1, 101), [1000] * 80 + [5000] * 20):
        try:
            stable(series, max(series))
        except ValueError:
            continue
        raise AssertionError("Invalid memory series accepted")


def measure(command):
    samples = []
    peak = 0
    padding = b"." * (MIB - 4) + b"\n"
    with subprocess.Popen([*command, *TICKETS], stdout=subprocess.PIPE) as process:
        status = Path(f"/proc/{process.pid}/status")
        for ticket in TICKETS:
            # Leave half a reply pending on the pipe while sampling the producing process.
            first = process.stdout.read(MIB // 2)
            fields = dict(line.split(":", 1) for line in status.read_text().splitlines())
            samples.append(int(fields["VmRSS"].split()[0]))
            peak = max(peak, int(fields["VmHWM"].split()[0]))
            second = process.stdout.read(MIB // 2)
            if first + second != ticket.encode() + padding:
                raise ValueError(f"Incorrect bytes for reply {ticket}")
        if process.stdout.read(1) or process.wait(timeout=10) != 0:
            raise ValueError("Unexpected output or exit")
    return {"rss_kib": samples, "high_water_kib": peak}


def main(compiler, work):
    check_limits()
    files = [PROGRAM, BROWSER, HERE / "replies.py", Path("site/ide/pkg/prpl_wasm_web_bg.wasm"),
             Path("site/ide/pkg/prpl_wasm_web.js")]
    report = identity(compiler, {str(path): digest(path) for path in files})
    for args in (["check", "--level", "2"], ["fmt", "--check"], ["spell", "--check"]):
        subprocess.run([compiler, *args, PROGRAM], check=True)
    native = work / "replies"
    subprocess.run([compiler, "build", "--level", "2", "--backend", "c11", PROGRAM, "-o", native],
                   check=True)
    report["c11"] = measure([native])
    report["vm"] = measure([compiler, "run", "--level", "2", "--vm", PROGRAM, "--"])
    for name in ("c11", "vm"):
        print(name, "matched 100 MiB, peak KiB", report[name]["high_water_kib"], flush=True)
    stable(report["vm"]["rss_kib"], report["vm"]["high_water_kib"])
    subprocess.run(["node", BROWSER, work], check=True, timeout=120)
    report["browser"] = json.loads((work / "browser.json").read_text())
    (work / "replies.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
