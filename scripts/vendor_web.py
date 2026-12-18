"""Verify embedded sanitizer factories in pinned Monaco and Mermaid distributions."""

import hashlib
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEST = ROOT / "web/vendor"
INPUTS = tomllib.loads((ROOT / "web/vendor-inputs.toml").read_text())["bundle"]


def main():
    # Keep the UMD module private so it cannot register itself with Monaco's AMD loader.
    module = (ROOT / "web/node_modules/dompurify/dist/purify.min.js").read_text().split("//# sourceMappingURL=")[0]
    if "DOMPurify 3.5.1 " not in module:
        raise ValueError("Unexpected DOMPurify distribution. Run npm ci in web/.")
    for bundle in INPUTS:
        name, digest = bundle["file"], bundle["sha256"]
        factory, end = bundle["factory"], bundle["boundary"]
        raw = (DEST / name).read_bytes()
        if hashlib.sha256(raw).hexdigest() != digest:
            raise ValueError(f"Recheck upstream sanitizer integration in {name}")
        src = raw.decode()
        start = src.index(f"function {factory}()")
        stop = src.index(end, start)
        replacement = f"function {factory}(){{const exports={{}},module={{exports}};\n{module}\nreturn module.exports;}}"
        if src[start:stop] != replacement or '.version="3.4.17"' in src:
            raise ValueError(f"Sanitizer differs from the locked DOMPurify module in {name}")


if __name__ == "__main__":
    main()
