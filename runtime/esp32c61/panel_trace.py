"""Replay a finite GPIO9 trace, deriving debounce transitions independently of PRPL."""
import argparse
import json
from pathlib import Path
import re

from board import require


def samples(lines, elf):
    require(len(lines) == 6002, "Incomplete panel trace")
    require(re.fullmatch(r"[a-f0-9]{64}", elf) and lines[0] == "PRPL_PANEL elf=" + elf,
            "Unexpected panel image")
    require(lines[-1] == "PANEL_DONE", "Panel did not end with a successful LED clear")
    for number, line in enumerate(lines[1:-1]):
        require(re.fullmatch(r"P (?:[0-9]{1,6} ){6}[0-9]", line), "Malformed panel sample")
        seq, now, raw, stable, candidate, left, lamp = map(int, line.split()[1:])
        require(seq == number and abs(now - 10 * seq) <= 9, "Panel sample out of order or late")
        require(raw in (0, 1), "Invalid button input")
        yield now, raw, stable, candidate, left, lamp


def verify(lines, elf):
    previous, changed, stable, last = 0, -30, 0, -1
    edges, lamps = [], []
    for now, raw, actual, candidate, left, lamp in samples(lines, elf):
        require(now > last, "Non-increasing panel clock")
        last = now
        if raw != previous:
            previous, changed = raw, now
        remaining = max(0, 30 - (now - changed))
        if remaining == 0 and stable != raw:
            stable = raw
            edges.append({"ms": now, "pressed": bool(stable)})
        require((actual, candidate, left) == (stable, raw, remaining),
                f"Button debounce mismatch at {now} ms")
        expected = 1 + now // 1500 if now < 4500 else 4 * stable
        require(lamp == expected, f"Unexpected LED request at {now} ms")
        if not lamps or lamps[-1]["lamp"] != lamp:
            lamps.append({"ms": now, "lamp": lamp})
    require(any(e["pressed"] and e["ms"] >= 4500 for e in edges) and stable == 0,
            "Need a press and release after the colour sequence")
    return {"samples": 6000, "button_edges": edges, "lamp_requests": lamps}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_bytes())
    require(manifest["profile"] == "button-lamp", "Expected a panel build")
    result = verify(args.trace.read_text(encoding="ascii").splitlines(), manifest["image"]["elf_sha256"])
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
