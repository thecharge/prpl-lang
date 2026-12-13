"""Replace embedded sanitizer factories in pinned Monaco and Mermaid distributions."""

import hashlib
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "prototype/PRPL-Draft-6-E2E-v7/PRPL/ide/web/static/vendor"
DEST = ROOT / "web/vendor"
# Both upstream releases prebundle DOMPurify. An npm override alone cannot update them.
INPUTS = [
    ("mermaid.min.js", "9b5293fd4b93ee841010d1089147c585d2a29a7f9605070d2a0d8d3c32f90820", "Fhr", "var Dhr,vhr"),
    ("vs/editor-CG9c2pE-.js", "bc34aecdb29d5f51297784776a071dc9627c63b91f9e421d0c50d601f038227a", "P9", "var f_=P9()"),
]


def main():
    # Keep the UMD module private so it cannot register itself with Monaco's AMD loader.
    module = (ROOT / "web/node_modules/dompurify/dist/purify.min.js").read_text().split("//# sourceMappingURL=")[0]
    if "DOMPurify 3.5.1 " not in module:
        raise ValueError("Unexpected DOMPurify distribution. Run npm ci in web/.")
    outputs = {}
    for name, digest, factory, end in INPUTS:
        raw = (SOURCE / name).read_bytes()
        if hashlib.sha256(raw).hexdigest() != digest:
            raise ValueError(f"Recheck upstream sanitizer integration in {name}")
        src = raw.decode()
        start = src.index(f"function {factory}()")
        stop = src.index(end, start)
        replacement = f"function {factory}(){{const exports={{}},module={{exports}};\n{module}\nreturn module.exports;}}"
        outputs[name] = src[:start] + replacement + src[stop:]
        if '.version="3.4.17"' in outputs[name]:
            raise ValueError(f"Outdated sanitizer in {name}")
    shutil.copytree(SOURCE, DEST, dirs_exist_ok=True)
    for name, contents in outputs.items():
        (DEST / name).write_text(contents)


if __name__ == "__main__":
    main()
