"""Generate the shared byte tokenizer tables with Python's Unicode 15.0 database."""
from pathlib import Path
import sys
import unicodedata as u

ROOT = Path(__file__).resolve().parents[1] / "crates/prpl-stdlib/src/bpe/data"


def generate():
    if u.unidata_version != "15.0.0":
        raise RuntimeError("Run with Python using Unicode 15.0.0")
    previous = None
    classes, expanded, pairs = [], [], []
    for cp in range(0x110000):
        char = chr(cp)
        kind = {"L": 1, "N": 2}.get(u.category(char)[0], 3)
        if char.isspace() and not 28 <= cp <= 31:
            kind = 4
        key = kind, u.combining(char)
        if key != previous:
            classes.append((cp, *key))
            previous = key
        raw = u.decomposition(char)
        if not raw or raw.startswith("<"):
            continue
        decomposed = list(map(ord, u.normalize("NFD", char)))
        assert len(decomposed) <= 4
        expanded.append((cp, *decomposed, *([0] * (4 - len(decomposed)))))
        parts = [int(x, 16) for x in raw.split()]
        if len(parts) == 2 and u.normalize("NFC", "".join(map(chr, parts))) == char:
            pairs.append((*parts, cp))
    return {"classes": classes, "expanded": expanded, "pairs": sorted(pairs)}


if __name__ == "__main__":
    ROOT.mkdir(exist_ok=True)
    for name, entries in generate().items():
        text = "".join(",".join(map(str, row)) + "\n" for row in entries)
        path = ROOT / f"{name}.csv"
        if "--write" in sys.argv:
            path.write_text(text)
        if path.read_text() != text:
            raise RuntimeError(f"Stale Unicode table {name}")
        print(name, len(entries))
